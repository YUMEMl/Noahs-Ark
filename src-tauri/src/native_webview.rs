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
//! - clipboard read is granted to the app's own page and denied to anything else
//!   (sandboxed artifact previews), so the custom "Paste" item and Quick Ask read the
//!   clipboard without a browser permission prompt.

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
        COREWEBVIEW2_PERMISSION_STATE_ALLOW, COREWEBVIEW2_PERMISSION_STATE_DENY,
    };
    use webview2_com::{take_pwstr, NewWindowRequestedEventHandler, PermissionRequestedEventHandler};
    use windows_core::{Interface, Result, BOOL, PWSTR};

    pub unsafe fn configure(controller: &ICoreWebView2Controller) -> Result<()> {
        let core = controller.CoreWebView2()?;
        let settings = core.Settings()?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        if let Ok(settings3) = settings.cast::<ICoreWebView2Settings3>() {
            settings3.SetAreBrowserAcceleratorKeysEnabled(false)?;
        }
        if let Ok(settings4) = settings.cast::<ICoreWebView2Settings4>() {
            settings4.SetIsGeneralAutofillEnabled(false)?;
            settings4.SetIsPasswordAutosaveEnabled(false)?;
        }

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
                            let _ = crate::commands::open_url_in_os_browser(&url);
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
                let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                args.PermissionKind(&mut kind)?;
                if kind == COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ {
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let state = if super::is_app_page_uri(&take_pwstr(uri)) {
                        COREWEBVIEW2_PERMISSION_STATE_ALLOW
                    } else {
                        COREWEBVIEW2_PERMISSION_STATE_DENY
                    };
                    args.SetState(state)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::is_app_page_uri;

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
