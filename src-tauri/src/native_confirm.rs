//! Native (OS) confirmation dialogs.
//!
//! Approvals for running shell commands, switching to "allow all" and launching an MCP
//! server come from these dialogs, never from the web page. A script injected into the
//! page can call any Tauri command, but it cannot click a button in a Windows dialog, so
//! these actions stay behind a real user decision even if the page is compromised.

use tauri::{AppHandle, Manager, Runtime};
#[cfg(not(windows))]
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

/// Longest command or argument text shown in a dialog before it is cut.
pub const MAX_DIALOG_TEXT_CHARS: usize = 1200;

/// Characters that can hide or reorder text (BiDi controls, zero-width and other invisible
/// characters). Kept in step with `shell::contains_bidi_or_invisible_control`.
fn is_hidden_or_reordering(c: char) -> bool {
    matches!(
        c,
        '\u{0085}'
            | '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{115F}'..='\u{1160}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FEFF}'
            | '\u{FFA0}'
    ) || (c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
}

/// Text that is safe to show in a dialog: hidden and reordering characters are shown as
/// `<U+XXXX>` so what the user approves is what will run, and very long text is cut.
pub fn display_safe(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (count, c) in text.chars().enumerate() {
        if count >= max_chars {
            out.push_str(crate::i18n::pick(" …（以下省略）", " … (cut)"));
            break;
        }
        if is_hidden_or_reordering(c) {
            out.push_str(&format!("<U+{:04X}>", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

/// How strongly a confirmation should stand out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// An ordinary question: no icon and no sound.
    Calm,
    /// A command judged high-risk: the Windows warning icon (and its sound).
    Caution,
}

/// What a confirmation dialog says. The heading is a plain question; the details go below.
#[derive(Clone, Debug)]
pub struct ConfirmSpec {
    pub heading: String,
    pub details: String,
    pub ok_label: String,
    pub cancel_label: String,
    pub tone: Tone,
    /// Whether Enter means "yes". Off for anything that is hard to undo.
    pub default_ok: bool,
}

/// Show the dialog and wait for the answer.
/// Returns `false` when the user cancels, closes the dialog, or no dialog could be shown.
pub async fn confirm<R: Runtime>(app: &AppHandle<R>, spec: ConfirmSpec) -> bool {
    #[cfg(windows)]
    {
        // A Task Dialog with no main icon plays no sound, unlike a message box.
        let parent = app
            .get_webview_window("main")
            .and_then(|w| w.hwnd().ok())
            .map(|h| h.0 as isize)
            .unwrap_or(0);
        let (tx, rx) = tokio::sync::oneshot::channel();
        let shown = app.run_on_main_thread(move || {
            let _ = tx.send(win_task_dialog::show(parent, &spec));
        });
        if shown.is_err() {
            return false;
        }
        rx.await.unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let mut builder = app
            .dialog()
            .message(format!("{}\n\n{}", spec.heading, spec.details))
            .title("Noah's Ark")
            .kind(match spec.tone {
                Tone::Calm => MessageDialogKind::Info,
                Tone::Caution => MessageDialogKind::Warning,
            })
            .buttons(MessageDialogButtons::OkCancelCustom(
                spec.ok_label,
                spec.cancel_label,
            ));
        if let Some(window) = app.get_webview_window("main") {
            builder = builder.parent(&window);
        }
        builder.show(move |ok| {
            let _ = tx.send(ok);
        });
        rx.await.unwrap_or(false)
    }
}

#[cfg(windows)]
mod win_task_dialog {
    use super::{ConfirmSpec, Tone};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Controls::{
        TaskDialogIndirect, TASKDIALOGCONFIG, TASKDIALOGCONFIG_0, TASKDIALOG_BUTTON,
        TDF_ALLOW_DIALOG_CANCELLATION, TDF_POSITION_RELATIVE_TO_WINDOW, TD_WARNING_ICON,
    };

    const ID_OK: i32 = 100;
    /// IDCANCEL, so Esc and the close button count as Cancel.
    const ID_CANCEL: i32 = 2;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Show a modal Task Dialog over `parent` (0 = no owner). Must run on the UI thread.
    pub fn show(parent: isize, spec: &ConfirmSpec) -> bool {
        let title = wide("Noah's Ark");
        let heading = wide(&spec.heading);
        let details = wide(&spec.details);
        let ok = wide(&spec.ok_label);
        let cancel = wide(&spec.cancel_label);
        let buttons = [
            TASKDIALOG_BUTTON {
                nButtonID: ID_OK,
                pszButtonText: PCWSTR(ok.as_ptr()),
            },
            TASKDIALOG_BUTTON {
                nButtonID: ID_CANCEL,
                pszButtonText: PCWSTR(cancel.as_ptr()),
            },
        ];
        let mut config = TASKDIALOGCONFIG {
            cbSize: std::mem::size_of::<TASKDIALOGCONFIG>() as u32,
            hwndParent: HWND(parent as *mut core::ffi::c_void),
            dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW,
            pszWindowTitle: PCWSTR(title.as_ptr()),
            pszMainInstruction: PCWSTR(heading.as_ptr()),
            pszContent: PCWSTR(details.as_ptr()),
            cButtons: buttons.len() as u32,
            pButtons: buttons.as_ptr(),
            nDefaultButton: if spec.default_ok { ID_OK } else { ID_CANCEL },
            ..Default::default()
        };
        if spec.tone == Tone::Caution {
            config.Anonymous1 = TASKDIALOGCONFIG_0 {
                pszMainIcon: TD_WARNING_ICON,
            };
        }
        let mut pressed = 0i32;
        // SAFETY: every string and the button array outlive the call; `config` is fully
        // initialised and `cbSize` matches the struct this crate was built against.
        let result = unsafe { TaskDialogIndirect(&config, Some(&mut pressed), None, None) };
        result.is_ok() && pressed == ID_OK
    }
}

/// What the run-command dialog says. Kept apart from showing it so it can be tested.
pub fn shell_command_spec(
    command: &str,
    cwd: Option<&str>,
    risk: crate::shell::CommandRisk,
) -> ConfirmSpec {
    use crate::shell::CommandRisk;
    let risk_text = match risk {
        CommandRisk::HighRisk => crate::i18n::pick(
            "危険（ファイルの削除や設定の変更などを含む可能性があります）",
            "High risk (may delete files or change settings)",
        ),
        CommandRisk::NeedsApproval => crate::i18n::pick(
            "変更を加える可能性があります",
            "May change something",
        ),
        CommandRisk::SafeReadOnly => crate::i18n::pick("読み取りのみ", "Read-only"),
    };
    let folder = cwd
        .map(|c| display_safe(c, 400))
        .unwrap_or_else(|| crate::i18n::pick("（未設定）", "(not set)").to_string());
    let high = risk == CommandRisk::HighRisk;
    ConfirmSpec {
        heading: crate::i18n::pick("このコマンドを実行しますか？", "Run this command?").to_string(),
        details: crate::i18n::tr_fmt!(
            "{}\n\n作業フォルダ: {}\n判定: {}",
            "{}\n\nWorking folder: {}\nCheck: {}",
            display_safe(command, MAX_DIALOG_TEXT_CHARS),
            folder,
            risk_text
        ),
        ok_label: crate::i18n::pick("実行する", "Run").to_string(),
        cancel_label: crate::i18n::pick("キャンセル", "Cancel").to_string(),
        tone: if high { Tone::Caution } else { Tone::Calm },
        default_ok: !high,
    }
}

/// Ask before running a shell command that the permission policy does not run on its own.
pub async fn confirm_shell_command<R: Runtime>(
    app: &AppHandle<R>,
    command: &str,
    cwd: Option<&str>,
    risk: crate::shell::CommandRisk,
) -> bool {
    confirm(app, shell_command_spec(command, cwd, risk)).await
}

/// Ask before switching the permission level to "allow all".
pub async fn confirm_allow_all<R: Runtime>(app: &AppHandle<R>) -> bool {
    confirm(
        app,
        ConfirmSpec {
            heading: crate::i18n::pick("「すべて許可」に切り替えますか？", "Switch to \"Allow all\"?")
                .to_string(),
            details: crate::i18n::pick(
                "エージェントとコードブロックのコマンドが、確認なしで実行されるようになります。この PC のファイルを変更・削除するコマンドも含みます。",
                "Commands from the agent and from code blocks will run without asking, including ones that change or delete files on this PC.",
            )
            .to_string(),
            ok_label: crate::i18n::pick("切り替える", "Switch").to_string(),
            cancel_label: crate::i18n::pick("キャンセル", "Cancel").to_string(),
            tone: Tone::Calm,
            default_ok: false,
        },
    )
    .await
}

/// Ask before starting an MCP server whose command, arguments or environment have not
/// been approved yet.
pub async fn confirm_mcp_launch<R: Runtime>(
    app: &AppHandle<R>,
    server: &crate::config::McpServerConfig,
) -> bool {
    let mut line = server.command.trim().to_string();
    for arg in &server.args {
        line.push(' ');
        line.push_str(arg);
    }
    let mut env_keys: Vec<&str> = server.env.keys().map(|k| k.as_str()).collect();
    env_keys.sort_unstable();
    let env_text = if env_keys.is_empty() {
        crate::i18n::pick("なし", "none").to_string()
    } else {
        display_safe(&env_keys.join(", "), 400)
    };
    confirm(
        app,
        ConfirmSpec {
            heading: crate::i18n::tr_fmt!(
                "MCP サーバー「{}」を起動しますか？",
                "Start the MCP server \"{}\"?",
                display_safe(&server.name, 120)
            ),
            details: crate::i18n::tr_fmt!(
                "次のプログラムがこの PC で実行されます。\n\n{}\n\n環境変数: {}\n\n許可すると、設定を変えるまでは次回から確認しません。",
                "This program will run on this PC:\n\n{}\n\nEnvironment variables: {}\n\nIf you allow it, you won't be asked again until its settings change.",
                display_safe(&line, MAX_DIALOG_TEXT_CHARS),
                env_text
            ),
            ok_label: crate::i18n::pick("起動を許可", "Allow").to_string(),
            cancel_label: crate::i18n::pick("キャンセル", "Cancel").to_string(),
            tone: Tone::Calm,
            default_ok: false,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_and_reordering_characters_are_shown_as_code_points() {
        let shown = display_safe("rm\u{202E}fdp.exe\u{200B}", 100);
        assert_eq!(shown, "rm<U+202E>fdp.exe<U+200B>");
        assert_eq!(display_safe("dir\tC:\\", 100), "dir\tC:\\");
    }

    #[test]
    fn long_text_is_cut() {
        let shown = display_safe(&"a".repeat(50), 10);
        assert!(shown.starts_with("aaaaaaaaaa"));
        assert!(!shown.starts_with(&"a".repeat(11)));
    }

    #[test]
    fn only_high_risk_commands_get_the_warning_icon_and_enter_never_runs_them() {
        use crate::shell::CommandRisk;
        let calm = shell_command_spec("Get-Date", None, CommandRisk::SafeReadOnly);
        assert_eq!(calm.tone, Tone::Calm);
        assert!(calm.default_ok);
        let change = shell_command_spec("New-Item a.txt", None, CommandRisk::NeedsApproval);
        assert_eq!(change.tone, Tone::Calm);
        let risky = shell_command_spec("Remove-Item -Recurse C:\\x", None, CommandRisk::HighRisk);
        assert_eq!(risky.tone, Tone::Caution);
        assert!(!risky.default_ok, "Enter must not run a high-risk command");
        assert!(risky.details.contains("Remove-Item"));
    }
}
