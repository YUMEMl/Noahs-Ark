#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

pub mod capture;
pub mod commands;
pub mod config;
pub mod db;
pub mod gguf;
pub mod hub;
pub mod i18n;
pub mod mcp;
pub mod metrics;
pub mod native_confirm;
pub mod native_webview;
pub mod rag;
pub mod rfc3339;
pub mod router;
pub mod runtime_hub;
pub mod secret;
pub mod server;
pub mod shell;
pub mod state;
pub mod storage;
pub mod stream;
pub mod tools;
pub mod updater;
#[cfg(test)]
mod stress_tests;

use hub::{DownloadManager, SharedDownloads};
use server::{ServerManager, SharedServer};
use state::{AppState, SharedState};
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Mutex;

pub const QUICK_ASK_EVENT_NAME: &str = "llm:quick-ask";

fn reveal_main_window(app: &AppHandle, emit_quick_ask: bool) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    if emit_quick_ask {
        let _ = app.emit(QUICK_ASK_EVENT_NAME, serde_json::json!({ "open": true }));
    }
}

/// Windows ネイティブ Global Hotkey (`Alt+Shift+Space`) リスナー（外部プラグイン不要・IME 競合ゼロ）
#[cfg(windows)]
fn spawn_global_hotkey_listener(app: AppHandle) {
    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    struct Msg {
        hwnd: *mut core::ffi::c_void,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        pt: Point,
    }
    #[link(name = "user32")]
    extern "system" {
        fn RegisterHotKey(
            hwnd: *mut core::ffi::c_void,
            id: i32,
            fs_modifiers: u32,
            vk: u32,
        ) -> i32;
        fn UnregisterHotKey(hwnd: *mut core::ffi::c_void, id: i32) -> i32;
        fn GetMessageW(
            lp_msg: *mut Msg,
            hwnd: *mut core::ffi::c_void,
            w_msg_filter_min: u32,
            w_msg_filter_max: u32,
        ) -> i32;
    }

    const MOD_ALT: u32 = 0x0001;
    const MOD_SHIFT: u32 = 0x0004;
    const MOD_NOREPEAT: u32 = 0x4000;
    const VK_SPACE: u32 = 0x20;
    const WM_HOTKEY: u32 = 0x0312;
    const HOTKEY_ID: i32 = 0x4E41; // 'NA'

    std::thread::spawn(move || unsafe {
        if RegisterHotKey(
            std::ptr::null_mut(),
            HOTKEY_ID,
            MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
            VK_SPACE,
        ) == 0
        {
            return;
        }
        let mut msg = Msg {
            hwnd: std::ptr::null_mut(),
            message: 0,
            wparam: 0,
            lparam: 0,
            time: 0,
            pt: Point { x: 0, y: 0 },
        };
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_HOTKEY && msg.wparam == HOTKEY_ID as usize {
                reveal_main_window(&app, true);
            }
        }
        let _ = UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID);
    });
}

#[cfg(not(windows))]
fn spawn_global_hotkey_listener(_app: AppHandle) {}

fn main() {
    if let Ok(cur_exe) = std::env::current_exe() {
        updater::cleanup_stale_portable_backup(&cur_exe);
    }
    let server_manager = ServerManager::new();
    let exit_handles = server_manager.exit_cleanup_handles();
    let shared_server: SharedServer = Arc::new(Mutex::new(server_manager));
    let shared_server_setup = Arc::clone(&shared_server);
    let shared_downloads: SharedDownloads = Arc::new(Mutex::new(DownloadManager::new()));
    let shared_approvals: shell::SharedCommandApprovals =
        Arc::new(Mutex::new(shell::CommandApprovalBroker::new()));

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(shared_server)
        .manage(shared_downloads)
        .manage(shared_approvals)
        .setup(move |app| {
            let app_state = match app.path().app_data_dir() {
                Ok(dir) => {
                    if let Err(err) = storage::migrate_legacy_app_data_dir(
                        &dir,
                        storage::LEGACY_APP_IDENTIFIERS,
                    ) {
                        eprintln!("[noahs-ark] legacy app data migration warning: {}", err);
                    }
                    AppState::with_sqlite(
                        dir.join("llm_desktop.db"),
                        Some(dir.join("state.json")),
                    )
                }
                Err(_) => AppState::new(),
            };
            let startup_server_cfg = app_state.config.server.clone();
            let startup_http_client = app_state.http_client.clone();

            let shared_state: SharedState = Arc::new(Mutex::new(app_state));
            let close_state = Arc::clone(&shared_state);
            app.manage(shared_state);

            // v3.0.0: ネイティブシステムトレイ常駐メニュー（Show/Hide, Quick Ask, Quit）
            if let (Ok(show_item), Ok(quick_item), Ok(quit_item)) = (
                MenuItem::with_id(app, "tray_show", "Show / Hide Noah's Ark", true, None::<&str>),
                MenuItem::with_id(app, "tray_quick_ask", "Quick Ask (Alt+Shift+Space)", true, None::<&str>),
                MenuItem::with_id(app, "tray_quit", "Quit & Release VRAM", true, None::<&str>),
            ) {
                if let Ok(tray_menu) = Menu::with_items(app, &[&show_item, &quick_item, &quit_item]) {
                    let mut builder = TrayIconBuilder::new()
                        .tooltip("Noah's Ark")
                        .menu(&tray_menu)
                        .show_menu_on_left_click(false)
                        .on_menu_event(|app_handle, event| match event.id().as_ref() {
                            "tray_show" => {
                                if let Some(win) = app_handle.get_webview_window("main") {
                                    if win.is_visible().unwrap_or(false) {
                                        let _ = win.hide();
                                    } else {
                                        reveal_main_window(app_handle, false);
                                    }
                                }
                            }
                            "tray_quick_ask" => reveal_main_window(app_handle, true),
                            "tray_quit" => app_handle.exit(0),
                            _ => {}
                        })
                        .on_tray_icon_event(|tray, event| {
                            if let TrayIconEvent::Click {
                                button: MouseButton::Left,
                                button_state: MouseButtonState::Up,
                                ..
                            } = event
                            {
                                reveal_main_window(tray.app_handle(), false);
                            }
                        });
                    if let Some(icon) = app.default_window_icon() {
                        builder = builder.icon(icon.clone());
                    }
                    let _ = builder.build(app);
                }
            }

            // v3.0.0: グローバルホットキー (Alt+Shift+Space) で OS どこからでも Quick Ask 起動
            spawn_global_hotkey_listener(app.handle().clone());

            if let Some(window) = app.get_webview_window("main") {
                native_webview::apply(&window);
                let win_clone = window.clone();
                window.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        let hide_to_tray = close_state
                            .try_lock()
                            .map(|g| g.config.ui.minimize_to_tray)
                            .unwrap_or(false);
                        if hide_to_tray {
                            api.prevent_close();
                            let _ = win_clone.hide();
                        }
                    }
                });
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }

            // v2.9.0: ウィンドウ表示を一切ブロックせず、auto_start 有効時に裏で 3-Tier サーバーを自動起動する
            if startup_server_cfg.auto_start {
                let app_handle = app.handle().clone();
                let server_arc = Arc::clone(&shared_server_setup);
                tauri::async_runtime::spawn(async move {
                    if let Err(err) = ServerManager::start_managed(
                        &server_arc,
                        &app_handle,
                        &startup_http_client,
                        &startup_server_cfg,
                    )
                    .await
                    {
                        let mut st = server_arc.lock().await.status().await;
                        st.phase = "error".to_string();
                        st.last_error = Some(err);
                        let _ = app_handle.emit(server::SERVER_STATUS_EVENT_NAME, &st);
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::set_api_url,
            commands::set_api_key,
            commands::get_models,
            commands::check_connection,
            commands::list_sessions,
            commands::list_archived_sessions,
            commands::archive_session,
            commands::search_sessions,
            commands::get_session,
            commands::create_session,
            commands::create_temporary_session,
            commands::import_session,
            commands::rename_session,
            commands::toggle_pin_session,
            commands::delete_session,
            commands::clear_session_messages,
            commands::delete_message,
            commands::switch_session,
            commands::switch_branch,
            commands::set_model,
            commands::update_params,
            commands::set_system_prompt,
            commands::update_prompt_presets,
            commands::update_param_presets,
            commands::update_profiles,
            commands::scan_gguf_models,
            commands::update_ui_preferences,
            commands::update_rag_config,
            commands::rag_index_path,
            commands::rag_list_sources,
            commands::rag_delete_source,
            commands::rag_clear_index,
            commands::rag_search,
            commands::update_server_config,
            commands::detect_three_tier_preset,
            commands::start_local_server,
            commands::stop_local_server,
            commands::get_server_status,
            commands::get_server_restart_pending,
            commands::send_message,
            commands::run_compare,
            commands::abort_compare,
            commands::get_gpu_telemetry,
            commands::discover_local_servers,
            commands::get_db_stats,
            commands::vacuum_db,
            commands::update_permission_level,
            commands::update_auto_review_config,
            commands::set_vram_protection,
            commands::set_workspace_dir,
            commands::set_agent_mode,
            commands::set_web_search_enabled,
            commands::set_offline_mode,
            commands::set_offline_allow_lan,
            commands::extract_attachment_document_text,
            commands::set_router_config,
            commands::test_router_connection,
            commands::list_workspace_files,
            commands::read_workspace_file,
            commands::list_memories,
            commands::add_memory,
            commands::delete_memory,
            commands::clear_memories,
            commands::fork_session_from_message,
            commands::classify_shell_command,
            commands::execute_shell_command,
            commands::edit_message_and_resend,
            commands::regenerate_last_response,
            commands::abort_session,
            commands::revert_file_checkpoint,
            commands::compact_session,
            commands::inspect_gguf,
            commands::open_external_url,
            commands::save_image_file,
            commands::get_hub_catalog,
            commands::search_hf_gguf_models,
            commands::capture_screen_image,
            commands::download_hub_model,
            commands::cancel_hub_download,
            commands::check_llama_runtime_release,
            commands::install_llama_runtime,
            commands::check_app_update,
            commands::install_app_update,
            commands::update_mcp_servers,
            commands::mcp_list_tools,
            commands::mcp_call_tool,
            commands::respond_command_approval,
            commands::approval_respond,
            commands::approval_fit,
            commands::set_composer_anchor,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(move |_app_handle, event| {
        if matches!(event, tauri::RunEvent::Exit | tauri::RunEvent::ExitRequested { .. }) {
            exit_handles.cleanup_on_exit();
        }
    });
}
