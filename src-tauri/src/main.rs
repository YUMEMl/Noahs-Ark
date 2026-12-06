#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

pub mod commands;
pub mod config;
pub mod db;
pub mod metrics;
pub mod rag;
pub mod router;
pub mod secret;
pub mod server;
pub mod shell;
pub mod state;
pub mod storage;
pub mod stream;
pub mod tools;
#[cfg(test)]
mod stress_tests;

use server::{ServerManager, SharedServer};
use state::{AppState, SharedState};
use std::sync::Arc;
use tauri::{Emitter, Manager};
use tokio::sync::Mutex;

fn main() {
    let server_manager = ServerManager::new();
    let exit_handles = server_manager.exit_cleanup_handles();
    let shared_server: SharedServer = Arc::new(Mutex::new(server_manager));
    let shared_server_setup = Arc::clone(&shared_server);

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(shared_server)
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
            app.manage(shared_state);

            if let Some(window) = app.get_webview_window("main") {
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
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(move |_app_handle, event| {
        if matches!(event, tauri::RunEvent::Exit | tauri::RunEvent::ExitRequested { .. }) {
            exit_handles.cleanup_on_exit();
        }
    });
}
