//! Approval window: confirmations that the web page cannot answer.
//!
//! Approvals for running shell commands, switching to "allow all" and launching an MCP
//! server come from a small window of their own, never from the main page. Each request
//! opens a window labelled `approval-<n>` that shows the bundled `approval.html`. The
//! request's details and a one-time nonce reach that window through its initialization
//! script, which the main page never sees.
//!
//! A script injected into the main page can call any Tauri command, but:
//! - `approval_respond` only counts when it comes from the approval window's own webview
//!   (Tauri sets the caller's label; a page cannot pick it) and carries that window's nonce;
//! - a page cannot click inside another webview, and the main window has no permission to
//!   create windows or webviews;
//! - the approval window is owned by the main window, so the main window cannot cover it.
//!
//! Closing the window, pressing Esc, a timeout or any failure counts as "no". The window
//! plays no sound: it is an ordinary app window, not a Windows message box.

use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Manager, Runtime, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::oneshot;

/// Longest command or argument text shown before it is cut.
pub const MAX_DIALOG_TEXT_CHARS: usize = 1200;

/// Label prefix of approval windows. Only webviews with this label may answer.
pub const APPROVAL_LABEL_PREFIX: &str = "approval-";

/// The bundled page the approval window shows.
const APPROVAL_PAGE: &str = "approval.html";

/// Size limits of the approval window (logical pixels). It takes the composer's width and
/// the page reports its own height.
const DEFAULT_WIDTH: f64 = 560.0;
const MIN_WIDTH: f64 = 380.0;
const MAX_WIDTH: f64 = 820.0;
const INITIAL_HEIGHT: f64 = 200.0;
const MIN_HEIGHT: f64 = 80.0;
const MAX_HEIGHT: f64 = 620.0;
/// Gap between the approval window and the composer below it, and the margin kept inside
/// the main window.
const GAP_ABOVE_COMPOSER: f64 = 10.0;
const EDGE_MARGIN: f64 = 8.0;

/// An unanswered approval counts as "no" after this long.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(300);

/// If the page has not reported its size by then, show the window anyway.
const SHOW_FALLBACK_DELAY: Duration = Duration::from_millis(1500);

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

/// Text that is safe to show: hidden and reordering characters are shown as `<U+XXXX>` so
/// what the user approves is what will run, and very long text is cut.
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    /// An ordinary question.
    Calm,
    /// A command judged high-risk: a warning line, and Allow needs a click.
    Caution,
}

/// Which icon the window shows next to the heading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ConfirmKind {
    Command,
    Permission,
    Mcp,
}

/// One labelled line under the main text, such as the working folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Fact {
    pub label: String,
    pub value: String,
}

/// What an approval window says.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmSpec {
    pub kind: ConfirmKind,
    pub heading: String,
    /// Shown in a monospace box (the command line). Already made display-safe.
    pub code: Option<String>,
    /// A plain sentence under the heading.
    pub message: Option<String>,
    pub facts: Vec<Fact>,
    /// A one-line note shown for high-risk commands.
    pub warning: Option<String>,
    pub ok_label: String,
    pub cancel_label: String,
    pub tone: Tone,
    /// Whether Ctrl+Enter answers yes (shown on the button). Off for anything hard to
    /// undo, which then needs a click.
    pub default_ok: bool,
}

/// What the approval page receives. Only its own webview sees it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ApprovalPayload<'a> {
    nonce: &'a str,
    theme: &'a str,
    lang: &'a str,
    #[serde(flatten)]
    spec: &'a ConfirmSpec,
}

struct Pending {
    nonce: String,
    reply: oneshot::Sender<bool>,
    /// The window's size (logical px), kept so it can follow the main window.
    width: f64,
    height: f64,
}

/// Where the composer is in the main window (CSS px from the top-left of its page).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ComposerAnchor {
    pub left: f64,
    pub top: f64,
    pub width: f64,
}

/// A rectangle in logical screen pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

static ANCHOR: Mutex<Option<ComposerAnchor>> = Mutex::new(None);

static PENDING: LazyLock<Mutex<HashMap<String, Pending>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn pending() -> std::sync::MutexGuard<'static, HashMap<String, Pending>> {
    PENDING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A fresh one-time secret for one approval window (two v4 UUIDs, 244 random bits).
fn new_nonce() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

/// Compare without stopping at the first different byte.
fn same_secret(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Why an answer was refused.
#[derive(Debug, PartialEq, Eq)]
pub enum AnswerError {
    /// The caller is not an approval window.
    NotApprovalWindow,
    /// No open request for this window (already answered, timed out or closed).
    NoSuchRequest,
    /// The nonce does not match the window's request.
    WrongNonce,
}

impl AnswerError {
    pub fn message(&self) -> String {
        match self {
            AnswerError::NotApprovalWindow => {
                "[APPROVAL_WINDOW_ONLY] Only the approval window can answer."
            }
            AnswerError::NoSuchRequest => "[APPROVAL_GONE] This approval is no longer open.",
            AnswerError::WrongNonce => "[APPROVAL_REJECTED] The approval did not match.",
        }
        .to_string()
    }
}

/// Check an answer against the open requests and take the reply channel if it matches.
/// A wrong nonce leaves the request open, so a bad guess cannot cancel it.
fn take_reply(
    map: &mut HashMap<String, Pending>,
    caller_label: &str,
    nonce: &str,
) -> Result<oneshot::Sender<bool>, AnswerError> {
    if !caller_label.starts_with(APPROVAL_LABEL_PREFIX) {
        return Err(AnswerError::NotApprovalWindow);
    }
    let entry = map.get(caller_label).ok_or(AnswerError::NoSuchRequest)?;
    if !same_secret(&entry.nonce, nonce) {
        return Err(AnswerError::WrongNonce);
    }
    map.remove(caller_label)
        .map(|entry| entry.reply)
        .ok_or(AnswerError::NoSuchRequest)
}

/// Whether `caller_label` is an open approval window holding `nonce`.
fn is_open_request(caller_label: &str, nonce: &str) -> bool {
    caller_label.starts_with(APPROVAL_LABEL_PREFIX)
        && pending()
            .get(caller_label)
            .is_some_and(|entry| same_secret(&entry.nonce, nonce))
}

/// The answer from an approval window (`approval_respond`).
pub fn answer(caller_label: &str, nonce: &str, approved: bool) -> Result<(), AnswerError> {
    let reply = take_reply(&mut pending(), caller_label, nonce)?;
    let _ = reply.send(approved);
    Ok(())
}

/// The main page reports where its composer is. Only the main window may set it, and it only
/// decides where approval windows appear (always kept inside the main window).
pub fn set_composer_anchor<R: Runtime>(
    app: &AppHandle<R>,
    caller_label: &str,
    anchor: ComposerAnchor,
) -> Result<(), String> {
    if caller_label != "main" {
        return Err("[ANCHOR_MAIN_ONLY] Only the main window reports the composer.".to_string());
    }
    let valid = [anchor.left, anchor.top, anchor.width]
        .iter()
        .all(|v| v.is_finite() && (-10_000.0..=100_000.0).contains(v))
        && anchor.width > 0.0;
    if !valid {
        return Err("[ANCHOR_INVALID] The composer position is out of range.".to_string());
    }
    *ANCHOR.lock().unwrap_or_else(|p| p.into_inner()) = Some(anchor);
    reposition_all(app);
    Ok(())
}

fn current_anchor() -> Option<ComposerAnchor> {
    *ANCHOR.lock().unwrap_or_else(|p| p.into_inner())
}

/// The approval window's width: the composer's, within limits.
fn width_for(anchor: Option<ComposerAnchor>) -> f64 {
    anchor
        .map(|a| a.width.clamp(MIN_WIDTH, MAX_WIDTH))
        .unwrap_or(DEFAULT_WIDTH)
}

/// Where the approval window goes: just above the composer, kept inside the main window.
/// Without an anchor it sits centred near the bottom of the main window.
fn placement(main: Rect, anchor: Option<ComposerAnchor>, width: f64, height: f64) -> (f64, f64) {
    let (x, y) = match anchor {
        Some(a) => (
            main.x + a.left + (a.width - width) / 2.0,
            main.y + a.top - height - GAP_ABOVE_COMPOSER,
        ),
        None => (
            main.x + (main.width - width) / 2.0,
            main.y + main.height - height - 140.0,
        ),
    };
    let max_x = (main.x + main.width - width - EDGE_MARGIN).max(main.x + EDGE_MARGIN);
    let max_y = (main.y + main.height - height - EDGE_MARGIN).max(main.y + EDGE_MARGIN);
    (
        x.clamp(main.x + EDGE_MARGIN, max_x),
        y.clamp(main.y + EDGE_MARGIN, max_y),
    )
}

/// The main window's page area in logical screen pixels, if it is on screen.
fn main_rect<R: Runtime>(app: &AppHandle<R>) -> Option<Rect> {
    let main = app.get_webview_window("main")?;
    if !main.is_visible().unwrap_or(false) || main.is_minimized().unwrap_or(false) {
        return None;
    }
    let scale = main.scale_factor().ok()?;
    let pos = main.inner_position().ok()?.to_logical::<f64>(scale);
    let size = main.inner_size().ok()?.to_logical::<f64>(scale);
    Some(Rect {
        x: pos.x,
        y: pos.y,
        width: size.width,
        height: size.height,
    })
}

/// Size the approval window and put it above the composer (or centre it on screen).
fn place<R: Runtime>(window: &tauri::WebviewWindow<R>, width: f64, height: f64) {
    let _ = window.set_size(tauri::LogicalSize::new(width, height));
    match main_rect(window.app_handle()) {
        Some(main) => {
            let (x, y) = placement(main, current_anchor(), width, height);
            let _ = window.set_position(tauri::LogicalPosition::new(x, y));
        }
        None => {
            let _ = window.center();
        }
    }
}

/// Move every open approval window back above the composer (the main window moved or
/// resized, or the composer moved).
fn reposition_all<R: Runtime>(app: &AppHandle<R>) {
    let open: Vec<(String, f64, f64)> = pending()
        .iter()
        .map(|(label, p)| (label.clone(), p.width, p.height))
        .collect();
    for (label, width, height) in open {
        if let Some(window) = app.get_webview_window(&label) {
            place(&window, width, height);
        }
    }
}

/// Keep approval windows above the composer when the main window moves. Installed once.
fn follow_main_window(app: &AppHandle) {
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    let Some(main) = app.get_webview_window("main") else {
        return;
    };
    INSTALLED.call_once(|| {
        let handle = app.clone();
        main.on_window_event(move |event| {
            if matches!(
                event,
                tauri::WindowEvent::Moved(_)
                    | tauri::WindowEvent::Resized(_)
                    | tauri::WindowEvent::ScaleFactorChanged { .. }
            ) {
                reposition_all(&handle);
            }
        });
    });
}

/// The approval page reports how tall its content is; size, place and show the window.
pub fn fit_and_show<R: Runtime>(
    window: &tauri::WebviewWindow<R>,
    nonce: &str,
    content_height: f64,
) -> Result<(), AnswerError> {
    if !window.label().starts_with(APPROVAL_LABEL_PREFIX) {
        return Err(AnswerError::NotApprovalWindow);
    }
    if !is_open_request(window.label(), nonce) {
        return Err(AnswerError::WrongNonce);
    }
    let height = if content_height.is_finite() {
        content_height.clamp(MIN_HEIGHT, MAX_HEIGHT)
    } else {
        MIN_HEIGHT
    };
    let width = {
        let mut map = pending();
        match map.get_mut(window.label()) {
            Some(entry) => {
                entry.height = height;
                entry.width
            }
            None => return Err(AnswerError::NoSuchRequest),
        }
    };
    place(window, width, height);
    let _ = window.show();
    let _ = window.set_focus();
    Ok(())
}

/// Whether the approval window may load `url`: only the bundled approval page.
pub fn is_approval_page_url(url: &tauri::Url) -> bool {
    crate::native_webview::is_app_page_uri(url.as_str()) && url.path() == "/approval.html"
}

/// The theme name the page should use, from the user's settings.
fn current_theme<R: Runtime>(app: &AppHandle<R>) -> String {
    app.try_state::<crate::state::SharedState>()
        .and_then(|state| state.try_lock().ok().map(|g| g.config.ui.theme.clone()))
        .filter(|t| matches!(t.as_str(), "light" | "dark" | "midnight"))
        .unwrap_or_else(|| "dark".to_string())
}

fn background_for(theme: &str) -> tauri::window::Color {
    match theme {
        "light" => tauri::window::Color(255, 255, 255, 255),
        "midnight" => tauri::window::Color(21, 24, 32, 255),
        _ => tauri::window::Color(39, 39, 39, 255),
    }
}

/// The script that hands the request to the page. JSON is a valid JS expression, and the
/// object is frozen so later scripts in that page cannot change what is shown.
fn payload_script(payload_json: &str) -> String {
    format!(
        "Object.defineProperty(window, '__NOAHS_APPROVAL__', {{ value: Object.freeze({payload_json}), writable: false, configurable: false }});"
    )
}

/// Closes the window and forgets the request when the wait ends for any reason
/// (answer, timeout, the caller giving up).
struct RequestGuard<R: Runtime> {
    app: AppHandle<R>,
    label: String,
}

impl<R: Runtime> Drop for RequestGuard<R> {
    fn drop(&mut self) {
        pending().remove(&self.label);
        if let Some(window) = self.app.get_webview_window(&self.label) {
            let _ = window.destroy();
        }
    }
}

/// Open an approval window and wait for the answer.
/// Returns `false` when the user says no, closes the window, the wait times out, or no
/// window could be opened.
pub async fn confirm(app: &AppHandle, spec: ConfirmSpec) -> bool {
    let label = format!(
        "{APPROVAL_LABEL_PREFIX}{}",
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    );
    let nonce = new_nonce();
    let theme = current_theme(app);
    let payload = ApprovalPayload {
        nonce: &nonce,
        theme: &theme,
        lang: crate::i18n::pick("ja", "en"),
        spec: &spec,
    };
    let Ok(payload_json) = serde_json::to_string(&payload) else {
        return false;
    };

    let width = width_for(current_anchor());
    let (tx, rx) = oneshot::channel();
    pending().insert(
        label.clone(),
        Pending {
            nonce: nonce.clone(),
            reply: tx,
            width,
            height: INITIAL_HEIGHT,
        },
    );
    follow_main_window(app);
    let _guard = RequestGuard {
        app: app.clone(),
        label: label.clone(),
    };

    let mut builder =
        WebviewWindowBuilder::new(app, &label, WebviewUrl::App(APPROVAL_PAGE.into()))
            .title(crate::i18n::pick("Noah's Ark — 確認", "Noah's Ark — Confirm"))
            .inner_size(width, INITIAL_HEIGHT)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .decorations(false)
            .shadow(true)
            .skip_taskbar(true)
            .visible(false)
            .focused(true)
            .background_color(background_for(&theme))
            .initialization_script(payload_script(&payload_json))
            .on_navigation(is_approval_page_url);
    if let Some(main) = app.get_webview_window("main") {
        builder = match builder.parent(&main) {
            Ok(owned) => owned,
            Err(err) => {
                eprintln!("[noahs-ark] approval window could not be owned by main: {err}");
                return false;
            }
        };
    }
    let window = match builder.build() {
        Ok(window) => window,
        Err(err) => {
            eprintln!("[noahs-ark] approval window could not open: {err}");
            return false;
        }
    };
    crate::native_webview::apply(&window);
    let closed_label = label.clone();
    window.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed) {
            // Dropping the reply channel resolves the wait as "no".
            pending().remove(&closed_label);
        }
    });
    let fallback = window.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(SHOW_FALLBACK_DELAY).await;
        if fallback.is_visible().ok() == Some(false) {
            place(&fallback, width, INITIAL_HEIGHT);
            let _ = fallback.show();
            let _ = fallback.set_focus();
        }
    });

    matches!(tokio::time::timeout(ANSWER_TIMEOUT, rx).await, Ok(Ok(true)))
}

fn cancel_label() -> String {
    crate::i18n::pick("キャンセル", "Cancel").to_string()
}

/// What the run-command window says. Kept apart from showing it so it can be tested.
pub fn shell_command_spec(
    command: &str,
    cwd: Option<&str>,
    risk: crate::shell::CommandRisk,
) -> ConfirmSpec {
    use crate::shell::CommandRisk;
    let high = risk == CommandRisk::HighRisk;
    let folder = cwd
        .map(|c| display_safe(c, 400))
        .unwrap_or_else(|| crate::i18n::pick("（未設定）", "(not set)").to_string());
    let mut facts = vec![Fact {
        label: crate::i18n::pick("作業フォルダ", "Working folder").to_string(),
        value: folder,
    }];
    if !high {
        facts.push(Fact {
            label: crate::i18n::pick("判定", "Check").to_string(),
            value: match risk {
                CommandRisk::NeedsApproval => {
                    crate::i18n::pick("変更を加える可能性があります", "May change something")
                }
                _ => crate::i18n::pick("読み取りのみ", "Read-only"),
            }
            .to_string(),
        });
    }
    ConfirmSpec {
        kind: ConfirmKind::Command,
        heading: crate::i18n::pick("このコマンドを実行しますか？", "Run this command?").to_string(),
        code: Some(display_safe(command, MAX_DIALOG_TEXT_CHARS)),
        message: None,
        facts,
        warning: high.then(|| {
            crate::i18n::pick(
                "高リスク：ファイルの削除や設定の変更を含む可能性があります。内容を確かめてから許可してください。",
                "High risk: this may delete files or change settings. Check it before you allow it.",
            )
            .to_string()
        }),
        ok_label: crate::i18n::pick("許可して実行", "Allow & Run").to_string(),
        cancel_label: crate::i18n::pick("拒否", "Deny").to_string(),
        tone: if high { Tone::Caution } else { Tone::Calm },
        default_ok: !high,
    }
}

/// Ask before running a shell command that the permission policy does not run on its own.
pub async fn confirm_shell_command(
    app: &AppHandle,
    command: &str,
    cwd: Option<&str>,
    risk: crate::shell::CommandRisk,
) -> bool {
    confirm(app, shell_command_spec(command, cwd, risk)).await
}

/// What the "allow all" window says.
pub fn allow_all_spec() -> ConfirmSpec {
    ConfirmSpec {
        kind: ConfirmKind::Permission,
        heading: crate::i18n::pick("「すべて許可」に切り替えますか？", "Switch to \"Allow all\"?")
            .to_string(),
        code: None,
        message: Some(
            crate::i18n::pick(
                "エージェントとコードブロックのコマンドが、確認なしで実行されるようになります。この PC のファイルを変更・削除するコマンドも含みます。",
                "Commands from the agent and from code blocks will run without asking, including ones that change or delete files on this PC.",
            )
            .to_string(),
        ),
        facts: Vec::new(),
        warning: None,
        ok_label: crate::i18n::pick("切り替える", "Switch").to_string(),
        cancel_label: cancel_label(),
        tone: Tone::Calm,
        default_ok: false,
    }
}

/// Ask before switching the permission level to "allow all".
pub async fn confirm_allow_all(app: &AppHandle) -> bool {
    confirm(app, allow_all_spec()).await
}

/// What the MCP launch window says.
pub fn mcp_launch_spec(server: &crate::config::McpServerConfig) -> ConfirmSpec {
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
    ConfirmSpec {
        kind: ConfirmKind::Mcp,
        heading: crate::i18n::tr_fmt!(
            "MCP サーバー「{}」を起動しますか？",
            "Start the MCP server \"{}\"?",
            display_safe(&server.name, 120)
        ),
        code: Some(display_safe(&line, MAX_DIALOG_TEXT_CHARS)),
        message: Some(
            crate::i18n::pick(
                "このプログラムがこの PC で実行されます。許可すると、設定を変えるまでは次回から確認しません。",
                "This program will run on this PC. If you allow it, you won't be asked again until its settings change.",
            )
            .to_string(),
        ),
        facts: vec![Fact {
            label: crate::i18n::pick("環境変数", "Environment variables").to_string(),
            value: env_text,
        }],
        warning: None,
        ok_label: crate::i18n::pick("起動を許可", "Allow").to_string(),
        cancel_label: cancel_label(),
        tone: Tone::Calm,
        default_ok: false,
    }
}

/// Ask before starting an MCP server whose command, arguments or environment have not
/// been approved yet.
pub async fn confirm_mcp_launch(
    app: &AppHandle,
    server: &crate::config::McpServerConfig,
) -> bool {
    confirm(app, mcp_launch_spec(server)).await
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
    fn only_high_risk_commands_get_the_warning_and_enter_never_runs_them() {
        use crate::shell::CommandRisk;
        let calm = shell_command_spec("Get-Date", None, CommandRisk::SafeReadOnly);
        assert_eq!(calm.tone, Tone::Calm);
        assert!(calm.default_ok);
        assert!(calm.warning.is_none());
        let change = shell_command_spec("New-Item a.txt", None, CommandRisk::NeedsApproval);
        assert_eq!(change.tone, Tone::Calm);
        let risky = shell_command_spec("Remove-Item -Recurse C:\\x", None, CommandRisk::HighRisk);
        assert_eq!(risky.tone, Tone::Caution);
        assert!(!risky.default_ok, "Enter must not run a high-risk command");
        assert!(risky.warning.is_some());
        assert!(risky.code.as_deref().unwrap_or("").contains("Remove-Item"));
    }

    #[test]
    fn allow_all_and_mcp_never_default_to_yes() {
        assert!(!allow_all_spec().default_ok);
        let server = crate::config::McpServerConfig {
            id: "x".into(),
            name: "x".into(),
            command: "node".into(),
            args: vec!["server.js".into()],
            env: HashMap::new(),
            enabled: true,
        };
        let spec = mcp_launch_spec(&server);
        assert!(!spec.default_ok);
        assert_eq!(spec.code.as_deref(), Some("node server.js"));
    }

    fn open(
        map: &mut HashMap<String, Pending>,
        label: &str,
        nonce: &str,
    ) -> oneshot::Receiver<bool> {
        let (tx, rx) = oneshot::channel();
        map.insert(
            label.to_string(),
            Pending {
                nonce: nonce.to_string(),
                reply: tx,
                width: DEFAULT_WIDTH,
                height: INITIAL_HEIGHT,
            },
        );
        rx
    }

    #[test]
    fn only_the_approval_window_with_its_nonce_can_answer() {
        let mut map = HashMap::new();
        let mut rx = open(&mut map, "approval-7", "secret-7");

        // The main page cannot answer, even with the right nonce.
        assert_eq!(
            take_reply(&mut map, "main", "secret-7").unwrap_err(),
            AnswerError::NotApprovalWindow
        );
        // Another approval window cannot answer this one.
        assert_eq!(
            take_reply(&mut map, "approval-8", "secret-7").unwrap_err(),
            AnswerError::NoSuchRequest
        );
        // A wrong guess is refused and does not cancel the request.
        assert_eq!(
            take_reply(&mut map, "approval-7", "guess").unwrap_err(),
            AnswerError::WrongNonce
        );
        assert!(map.contains_key("approval-7"));
        assert!(rx.try_recv().is_err(), "nothing answered yet");

        // The right window with the right nonce answers once.
        take_reply(&mut map, "approval-7", "secret-7")
            .expect("own window answers")
            .send(true)
            .expect("receiver alive");
        assert_eq!(rx.try_recv(), Ok(true));
        assert_eq!(
            take_reply(&mut map, "approval-7", "secret-7").unwrap_err(),
            AnswerError::NoSuchRequest
        );
    }

    #[test]
    fn nonces_are_long_and_fresh() {
        let a = new_nonce();
        let b = new_nonce();
        assert_eq!(a.len(), 64);
        assert_ne!(a, b);
        assert!(same_secret(&a, &a.clone()));
        assert!(!same_secret(&a, &b));
        assert!(!same_secret(&a, &a[..63]));
    }

    #[test]
    fn the_window_only_loads_the_bundled_approval_page() {
        let ok = tauri::Url::parse("http://tauri.localhost/approval.html").expect("url");
        assert!(is_approval_page_url(&ok));
        for bad in [
            "http://tauri.localhost/index.html",
            "https://example.com/approval.html",
            "data:text/html,<button>ok</button>",
        ] {
            let url = tauri::Url::parse(bad).expect("url");
            assert!(!is_approval_page_url(&url), "{bad}");
        }
    }

    #[test]
    fn the_window_sits_just_above_the_composer_and_stays_inside_the_main_window() {
        let main = Rect {
            x: 100.0,
            y: 50.0,
            width: 1200.0,
            height: 800.0,
        };
        let anchor = ComposerAnchor {
            left: 400.0,
            top: 680.0,
            width: 700.0,
        };
        let width = width_for(Some(anchor));
        assert_eq!(width, 700.0);
        let (x, y) = placement(main, Some(anchor), width, 150.0);
        assert_eq!(x, 100.0 + 400.0);
        assert_eq!(y, 50.0 + 680.0 - 150.0 - GAP_ABOVE_COMPOSER);

        // A composer reported far outside the window still keeps the window inside it.
        let wild = ComposerAnchor {
            left: 5000.0,
            top: -900.0,
            width: 700.0,
        };
        let (x, y) = placement(main, Some(wild), 700.0, 150.0);
        assert_eq!(x, 100.0 + 1200.0 - 700.0 - EDGE_MARGIN);
        assert_eq!(y, 50.0 + EDGE_MARGIN);

        // Without an anchor: centred near the bottom.
        let (x, _) = placement(main, None, DEFAULT_WIDTH, 150.0);
        assert_eq!(x, 100.0 + (1200.0 - DEFAULT_WIDTH) / 2.0);
        assert_eq!(width_for(Some(ComposerAnchor { width: 90.0, ..anchor })), MIN_WIDTH);
    }

    #[test]
    fn the_payload_script_freezes_the_request() {
        let script = payload_script(r#"{"nonce":"n"}"#);
        assert!(script.contains("Object.freeze({\"nonce\":\"n\"})"));
        assert!(script.contains("writable: false"));
    }
}
