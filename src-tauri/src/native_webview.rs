//! Make the main WebView2 behave like a native window instead of a browser tab.
//!
//! Tauri exposes only part of WebView2's settings, so this reaches the
//! controller directly (Windows only):
//! - browser accelerator keys off: Ctrl+R / F5 reload, Ctrl+P print, Ctrl+F find,
//!   Ctrl+S save page, Alt+Left back, zoom keys. Editing keys (Ctrl+C/V/X/Z/A) and
//!   every key the page handles itself keep working.
//! - the browser's default context menu off: the frontend draws its own
//!   (`NativeContextMenu.tsx`).
//! - autofill suggestions and password saving off.
//! - new-window requests (middle-click, Shift/Ctrl+click, `window.open`) never open a
//!   bare browser window; a user-initiated http(s) link goes to the default browser.
//! - permissions: anything that is not the app's own page (sandboxed artifact previews)
//!   is denied everything. The app page may read the clipboard without a prompt (the custom
//!   "Paste" item and Quick Ask), keeps the normal microphone prompt for voice input, and is
//!   denied the rest. The handlers are registered before the cosmetic settings so a failing
//!   setting cannot leave them out.

/// Origins of the app's own page (the production custom protocol).
const APP_ORIGINS: &[&str] = &[
    "http://tauri.localhost/",
    "https://tauri.localhost/",
    "tauri://localhost/",
];

/// The Vite dev server, trusted only in debug builds.
const DEV_ORIGIN: &str = "http://localhost:1420/";

/// Whether a permission request comes from the app's own page (not an iframe or other origin).
pub fn is_app_page_uri(uri: &str) -> bool {
    APP_ORIGINS.iter().any(|origin| uri.starts_with(origin))
        || (cfg!(debug_assertions) && uri.starts_with(DEV_ORIGIN))
}

/// The permission kinds this app tells apart; everything else is `Other`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionKind {
    ClipboardRead,
    Microphone,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionDecision {
    Allow,
    Deny,
    /// Leave WebView2's own prompt in place (voice input asks for the microphone this way).
    Prompt,
}

/// Decides a WebView2 permission request. Anything that is not the app's own page (sandboxed
/// artifact previews, other origins) is always denied. The app page may read the clipboard,
/// keeps the normal microphone prompt, and is denied everything else (camera, location,
/// notifications, …), which the app does not use.
pub fn permission_decision(kind: PermissionKind, uri: &str) -> PermissionDecision {
    if !is_app_page_uri(uri) {
        return PermissionDecision::Deny;
    }
    match kind {
        PermissionKind::ClipboardRead => PermissionDecision::Allow,
        PermissionKind::Microphone => PermissionDecision::Prompt,
        PermissionKind::Other => PermissionDecision::Deny,
    }
}

#[cfg(windows)]
pub fn apply(window: &tauri::WebviewWindow) {
    let result = window.with_webview(|webview| {
        // SAFETY: `with_webview` runs this on the UI thread that owns the controller.
        if let Err(err) = unsafe { windows_impl::configure(&webview.controller()) } {
            eprintln!("[noahs-ark] WebView2 native settings warning: {err}");
        }
    });
    if let Err(err) = result {
        eprintln!("[noahs-ark] WebView2 native settings unavailable: {err}");
    }
}

#[cfg(not(windows))]
pub fn apply(_window: &tauri::WebviewWindow) {}

#[cfg(windows)]
mod windows_impl {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2Controller, ICoreWebView2Settings3, ICoreWebView2Settings4,
        COREWEBVIEW2_PERMISSION_KIND, COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ,
        COREWEBVIEW2_PERMISSION_KIND_MICROPHONE, COREWEBVIEW2_PERMISSION_STATE_ALLOW,
        COREWEBVIEW2_PERMISSION_STATE_DENY,
    };
    use super::{permission_decision, PermissionDecision, PermissionKind};
    use webview2_com::{take_pwstr, NewWindowRequestedEventHandler, PermissionRequestedEventHandler};
    use windows_core::{Interface, Result, BOOL, PWSTR};

    pub unsafe fn configure(controller: &ICoreWebView2Controller) -> Result<()> {
        let core = controller.CoreWebView2()?;

        // Security handlers first: a failing cosmetic setting below must never leave them unregistered.
        let mut token = 0i64;
        core.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                let Some(args) = args else { return Ok(()) };
                args.SetHandled(true)?;
                let mut user_initiated = BOOL::default();
                args.IsUserInitiated(&mut user_initiated)?;
                if user_initiated.as_bool() {
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let uri = take_pwstr(uri);
                    if let Ok(url) = crate::commands::validate_external_browser_url(&uri) {
                        std::thread::spawn(move || {
                            // Offline Lock is checked there, off the UI thread.
                            let _ = crate::commands::open_url_in_os_browser_unless_offline(&url);
                        });
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;

        core.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                let Some(args) = args else { return Ok(()) };
                // If the kind or the origin cannot be read, deny.
                let decision = (|| -> Result<PermissionDecision> {
                    let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                    args.PermissionKind(&mut kind)?;
                    let kind = if kind == COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ {
                        PermissionKind::ClipboardRead
                    } else if kind == COREWEBVIEW2_PERMISSION_KIND_MICROPHONE {
                        PermissionKind::Microphone
                    } else {
                        PermissionKind::Other
                    };
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    Ok(permission_decision(kind, &take_pwstr(uri)))
                })()
                .unwrap_or(PermissionDecision::Deny);
                match decision {
                    PermissionDecision::Allow => args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW)?,
                    PermissionDecision::Deny => args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?,
                    PermissionDecision::Prompt => {}
                }
                Ok(())
            })),
            &mut token,
        )?;

        // Look-and-feel settings: apply each one independently and report the first failure.
        let settings = core.Settings()?;
        let mut first_error = settings.SetAreDefaultContextMenusEnabled(false).err();
        if let Ok(settings3) = settings.cast::<ICoreWebView2Settings3>() {
            let result = settings3.SetAreBrowserAcceleratorKeysEnabled(false);
            first_error = first_error.or(result.err());
        }
        if let Ok(settings4) = settings.cast::<ICoreWebView2Settings4>() {
            let result = settings4.SetIsGeneralAutofillEnabled(false);
            first_error = first_error.or(result.err());
            let result = settings4.SetIsPasswordAutosaveEnabled(false);
            first_error = first_error.or(result.err());
        }
        match first_error {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{is_app_page_uri, permission_decision, PermissionDecision, PermissionKind};

    #[test]
    fn permissions_are_denied_outside_the_app_page_and_narrow_inside_it() {
        use PermissionDecision::{Allow, Deny, Prompt};
        let kinds = [PermissionKind::ClipboardRead, PermissionKind::Microphone, PermissionKind::Other];
        for uri in ["about:srcdoc", "data:text/html,x", "https://example.com/", "http://tauri.localhost.evil.example/", ""] {
            for kind in kinds {
                assert_eq!(permission_decision(kind, uri), Deny, "{kind:?} {uri}");
            }
        }
        let app = "http://tauri.localhost/index.html";
        assert_eq!(permission_decision(PermissionKind::ClipboardRead, app), Allow);
        // Voice input keeps WebView2's own microphone prompt
        assert_eq!(permission_decision(PermissionKind::Microphone, app), Prompt);
        // Camera, location, notifications and anything else the app does not use
        assert_eq!(permission_decision(PermissionKind::Other, app), Deny);
    }

    #[test]
    fn security_handlers_are_registered_before_cosmetic_settings() {
        let source = include_str!("native_webview.rs");
        let configure = &source[source.find("pub unsafe fn configure").unwrap()..];
        let first_setting = configure.find("SetAreDefaultContextMenusEnabled").unwrap();
        assert!(configure.find("add_NewWindowRequested").unwrap() < first_setting);
        assert!(configure.find("add_PermissionRequested").unwrap() < first_setting);
    }

    #[test]
    fn clipboard_read_is_limited_to_the_app_page() {
        assert!(is_app_page_uri("http://tauri.localhost/"));
        assert!(is_app_page_uri("http://tauri.localhost/index.html"));
        assert_eq!(is_app_page_uri("http://localhost:1420/"), cfg!(debug_assertions));
        assert!(!is_app_page_uri("http://tauri.localhost.evil.example/"));
        assert!(!is_app_page_uri("https://example.com/"));
        assert!(!is_app_page_uri("data:text/html,<p>x</p>"));
        assert!(!is_app_page_uri("about:srcdoc"));
        assert!(!is_app_page_uri(""));
    }
}
