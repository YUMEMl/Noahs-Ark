use crate::config::{
    extract_url_origin, validate_and_normalize_api_url, AppConfig, CompareSlotConfig,
    ConnectionCheckResult, DbStats, DiscoveredServer, EndpointProfile, GgufModelEntry,
    GpuTelemetry, ImageAttachment, MemoryItem, ModelParams, PermissionLevel, RagConfig,
    RagIndexReport, RagSourceHit, RagSourceSummary, ServerLaunchConfig, ServerStatus, Session,
    SessionSummary, SystemPromptPreset, UiPreferences, MAX_IMAGE_PAYLOADS_PER_MESSAGE,
};
use crate::metrics::query_gpu_telemetry;
use crate::rag::{build_rag_augmented_system_prompt, prepare_rag_documents};
use crate::router::{
    apply_route_overrides, classify_intent, run_router_connection_test, AutoRouterConfig,
    RouteDecision, RouterTestResult,
};
use crate::secret::{is_redacted_sentinel, parse_redacted_profile_id};
use crate::server::{scan_gguf_models as scan_gguf_impl, SharedServer};
use crate::shell::{
    classify_command_risk_with_extra, execute_command_with_policy_and_extra, CommandRisk,
    ShellExecResult,
};
use crate::state::{SharedState, TurnPreparation};
use crate::stream::{
    discover_local_servers as discover_servers_impl, fetch_models, stream_chat_completion,
    stream_compare_slot, test_connection,
};
use crate::tools::{
    list_workspace_files as list_ws_files_impl, read_workspace_file as read_ws_file_impl,
    resolve_safe_workspace_path,
};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{Emitter, Manager};
use tokio::sync::oneshot;

#[tauri::command]
pub async fn get_config(state: tauri::State<'_, SharedState>) -> Result<AppConfig, String> {
    let guard = state.lock().await;
    Ok(guard.config.redacted_for_ipc())
}

#[tauri::command]
pub async fn set_api_url(
    state: tauri::State<'_, SharedState>,
    api_url: String,
) -> Result<AppConfig, String> {
    let normalized = validate_and_normalize_api_url(&api_url)?;
    let mut guard = state.lock().await;
    if guard.config.apply_normalized_api_url(normalized) {
        guard.detected_server_ctx = None;
    }
    guard.try_persist_config()?;
    Ok(guard.config.redacted_for_ipc())
}

#[tauri::command]
pub async fn set_api_key(
    state: tauri::State<'_, SharedState>,
    api_key: String,
) -> Result<AppConfig, String> {
    let mut guard = state.lock().await;
    // 今の接続先に対してだけマスク値を実キーに戻す
    let target_url = guard.config.api_url.clone();
    let resolved = guard.config.resolve_api_key_input(&api_key, &target_url);
    guard.config.api_key = resolved;
    guard.try_persist_config()?;
    Ok(guard.config.redacted_for_ipc())
}

#[tauri::command]
pub async fn get_models(state: tauri::State<'_, SharedState>) -> Result<Vec<String>, String> {
    let (client, api_url, api_key, network, is_en) = {
        let guard = state.lock().await;
        (
            guard.http_client.clone(),
            guard.config.api_url.clone(),
            guard.config.api_key.clone(),
            guard.config.network_policy(),
            guard.config.ui.language.eq_ignore_ascii_case("en"),
        )
    };
    if !network.allows(&api_url) {
        return Err(if is_en {
            "[OFFLINE_MODE] Cannot fetch non-local model lists while Offline Lock is on."
                .to_string()
        } else {
            "[OFFLINE_MODE] オフラインロック中はローカル以外のモデル一覧を取得できません。"
                .to_string()
        });
    }
    fetch_models(&client, &api_url, &api_key).await
}

#[tauri::command]
pub async fn check_connection(
    state: tauri::State<'_, SharedState>,
    api_url: Option<String>,
    api_key: Option<String>,
) -> Result<ConnectionCheckResult, String> {
    let (client, cfg_snapshot) = {
        let guard = state.lock().await;
        (guard.http_client.clone(), guard.config.clone())
    };
    let is_en = cfg_snapshot.ui.language.eq_ignore_ascii_case("en");

    let target_url = match api_url {
        Some(u) => validate_and_normalize_api_url(&u)?,
        None => cfg_snapshot.api_url.clone(),
    };
    if !cfg_snapshot.network_policy().allows(&target_url) {
        return Ok(ConnectionCheckResult {
            ok: false,
            latency_ms: 0,
            model_count: 0,
            models: Vec::new(),
            error: Some(if is_en {
                "[OFFLINE_MODE] Cannot connect to non-local APIs while Offline Lock is on."
                    .to_string()
            } else {
                "[OFFLINE_MODE] オフラインロック中はローカル以外の API へ接続できません。"
                    .to_string()
            }),
            server_ctx_size: None,
            supports_vision: None,
            is_sleeping: None,
        });
    }
    // 別オリジンの URL テスト時に保存済み API キーを誤転送しない
    let target_key = match api_key {
        Some(ref k) if is_redacted_sentinel(k) => {
            if extract_url_origin(&target_url) == extract_url_origin(&cfg_snapshot.api_url) {
                cfg_snapshot.api_key.clone()
            } else {
                String::new()
            }
        }
        Some(ref k) if parse_redacted_profile_id(k).is_some() => {
            let pid = parse_redacted_profile_id(k).unwrap_or("");
            cfg_snapshot
                .profiles
                .iter()
                .find(|p| {
                    p.id == pid
                        && extract_url_origin(&target_url) == extract_url_origin(&p.api_url)
                })
                .map(|p| p.api_key.clone())
                .unwrap_or_default()
        }
        Some(k) => k,
        None if extract_url_origin(&target_url) == extract_url_origin(&cfg_snapshot.api_url) => {
            cfg_snapshot.api_key.clone()
        }
        None => String::new(),
    };

    let mut res = test_connection(&client, &target_url, &target_key).await;
    if !res.ok && crate::secret::is_unreadable_secret(&target_key) {
        // The saved key could not be decrypted (for example after the Windows user changed),
        // so it was not sent. Say that instead of showing a bare 401.
        res.error = Some(crate::i18n::pick(
            "保存されている API キーを読めません（Windows のユーザーや PC が変わった可能性があります）。キーを入れ直してください。",
            "The saved API key can't be read (the Windows user or PC may have changed). Enter the key again.",
        ).to_string());
    }
    if res.ok && extract_url_origin(&target_url) == extract_url_origin(&cfg_snapshot.api_url) {
        let mut guard = state.lock().await;
        guard.detected_server_ctx = res.server_ctx_size;
    }
    Ok(res)
}

#[tauri::command]
pub async fn list_sessions(
    state: tauri::State<'_, SharedState>,
) -> Result<Vec<SessionSummary>, String> {
    let guard = state.lock().await;
    Ok(guard.list_sessions())
}

#[tauri::command]
pub async fn list_archived_sessions(
    state: tauri::State<'_, SharedState>,
) -> Result<Vec<SessionSummary>, String> {
    let guard = state.lock().await;
    Ok(guard.list_archived_sessions())
}

#[tauri::command]
pub async fn archive_session(
    state: tauri::State<'_, SharedState>,
    session_id: String,
    archived: bool,
) -> Result<String, String> {
    let mut guard = state.lock().await;
    guard.archive_session(&session_id, archived)
}

#[tauri::command]
pub async fn search_sessions(
    state: tauri::State<'_, SharedState>,
    query: String,
) -> Result<Vec<SessionSummary>, String> {
    let guard = state.lock().await;
    Ok(guard.search_sessions(&query))
}

#[tauri::command]
pub async fn get_session(
    state: tauri::State<'_, SharedState>,
    session_id: String,
) -> Result<Session, String> {
    let guard = state.lock().await;
    guard
        .get_session(&session_id)
        .ok_or_else(|| format!("Session not found: {}", session_id))
}

#[tauri::command]
pub async fn create_session(state: tauri::State<'_, SharedState>) -> Result<Session, String> {
    let mut guard = state.lock().await;
    Ok(guard.create_session())
}

#[tauri::command]
pub async fn create_temporary_session(
    state: tauri::State<'_, SharedState>,
) -> Result<Session, String> {
    let mut guard = state.lock().await;
    Ok(guard.create_temporary_session())
}

#[tauri::command]
pub async fn import_session(
    state: tauri::State<'_, SharedState>,
    session: Session,
) -> Result<Session, String> {
    let mut guard = state.lock().await;
    Ok(guard.import_session(session))
}

#[tauri::command]
pub async fn rename_session(
    state: tauri::State<'_, SharedState>,
    session_id: String,
    title: String,
) -> Result<Session, String> {
    let mut guard = state.lock().await;
    guard.rename_session(&session_id, title)
}

#[tauri::command]
pub async fn toggle_pin_session(
    state: tauri::State<'_, SharedState>,
    session_id: String,
) -> Result<Session, String> {
    let mut guard = state.lock().await;
    guard.toggle_pin_session(&session_id)
}

#[tauri::command]
pub async fn delete_session(
    state: tauri::State<'_, SharedState>,
    session_id: String,
) -> Result<String, String> {
    let mut guard = state.lock().await;
    guard.delete_session(&session_id)
}

#[tauri::command]
pub async fn clear_session_messages(
    state: tauri::State<'_, SharedState>,
    session_id: String,
) -> Result<Session, String> {
    let mut guard = state.lock().await;
    guard.clear_session_messages(&session_id)
}

#[tauri::command]
pub async fn delete_message(
    state: tauri::State<'_, SharedState>,
    session_id: String,
    message_id: String,
) -> Result<Session, String> {
    let mut guard = state.lock().await;
    guard.delete_message(&session_id, &message_id)
}

#[tauri::command]
pub async fn switch_session(
    state: tauri::State<'_, SharedState>,
    session_id: String,
) -> Result<Session, String> {
    let mut guard = state.lock().await;
    guard.switch_session(&session_id)
}

#[tauri::command]
pub async fn switch_branch(
    state: tauri::State<'_, SharedState>,
    session_id: String,
    target_message_id: String,
) -> Result<Session, String> {
    let mut guard = state.lock().await;
    guard.switch_branch(&session_id, &target_message_id)
}

#[tauri::command]
pub async fn set_model(
    state: tauri::State<'_, SharedState>,
    model_name: String,
) -> Result<(), String> {
    let mut guard = state.lock().await;
    guard.set_model(model_name);
    Ok(())
}

#[tauri::command]
pub async fn update_params(
    state: tauri::State<'_, SharedState>,
    params: ModelParams,
    session_id: Option<String>,
) -> Result<(), String> {
    params.validate()?;
    let mut guard = state.lock().await;
    // Undo passes the chat it was started from, so switching chats first can't move the
    // old parameters onto a different chat.
    match session_id {
        Some(sid) => guard.set_params_for(&sid, params),
        None => guard.set_params(params),
    }
    Ok(())
}

#[tauri::command]
pub async fn set_system_prompt(
    state: tauri::State<'_, SharedState>,
    system_prompt: String,
) -> Result<(), String> {
    let mut guard = state.lock().await;
    guard.config.system_prompt = system_prompt;
    guard.persist_config();
    Ok(())
}

#[tauri::command]
pub async fn update_prompt_presets(
    state: tauri::State<'_, SharedState>,
    presets: Vec<SystemPromptPreset>,
) -> Result<AppConfig, String> {
    let mut guard = state.lock().await;
    guard.set_prompt_presets(presets);
    Ok(guard.config.redacted_for_ipc())
}

#[tauri::command]
pub async fn update_param_presets(
    state: tauri::State<'_, SharedState>,
    presets: Vec<crate::config::ParamPreset>,
) -> Result<AppConfig, String> {
    let mut guard = state.lock().await;
    guard.set_param_presets(presets)?;
    Ok(guard.config.redacted_for_ipc())
}

#[tauri::command]
pub async fn update_profiles(
    state: tauri::State<'_, SharedState>,
    mut profiles: Vec<EndpointProfile>,
) -> Result<AppConfig, String> {
    for p in &profiles {
        validate_and_normalize_api_url(&p.api_url)?;
    }
    let mut guard = state.lock().await;
    // マスクセンチネル（既存アクティブキー / 既存プロファイルキー）を安全に実キーへ解決してから保存
    for p in &mut profiles {
        p.api_key = guard.config.resolve_api_key_input(&p.api_key, &p.api_url);
    }
    guard.set_profiles(profiles)?;
    Ok(guard.config.redacted_for_ipc())
}

#[tauri::command]
pub async fn scan_gguf_models(dir: Option<String>) -> Vec<GgufModelEntry> {
    tokio::task::spawn_blocking(move || scan_gguf_impl(dir.as_deref()))
        .await
        .unwrap_or_default()
}

#[tauri::command]
pub async fn update_ui_preferences(
    state: tauri::State<'_, SharedState>,
    ui: UiPreferences,
) -> Result<AppConfig, String> {
    let mut guard = state.lock().await;
    guard.set_ui_preferences(ui)?;
    Ok(guard.config.redacted_for_ipc())
}

#[tauri::command]
pub async fn update_rag_config(
    state: tauri::State<'_, SharedState>,
    rag: RagConfig,
) -> Result<AppConfig, String> {
    let mut guard = state.lock().await;
    guard.set_rag_config(rag)?;
    Ok(guard.config.redacted_for_ipc())
}

#[tauri::command]
pub async fn rag_index_path(
    state: tauri::State<'_, SharedState>,
    path: String,
) -> Result<RagIndexReport, String> {
    // ファイル走査・読み込み・チャンキングはロック外かつブロッキングスレッドで実行する
    let target = PathBuf::from(path.trim());
    let (docs, skipped) = tokio::task::spawn_blocking(move || prepare_rag_documents(&target))
        .await
        .map_err(|e| format!("RAG background task error: {}", e))??;

    let mut guard = state.lock().await;
    guard.rag_store_prepared_documents(docs, skipped)
}

#[tauri::command]
pub async fn rag_list_sources(
    state: tauri::State<'_, SharedState>,
) -> Result<Vec<RagSourceSummary>, String> {
    let guard = state.lock().await;
    guard.rag_list_sources()
}

#[tauri::command]
pub async fn rag_delete_source(
    state: tauri::State<'_, SharedState>,
    doc_path: String,
) -> Result<(), String> {
    let guard = state.lock().await;
    guard.rag_delete_source(&doc_path)
}

#[tauri::command]
pub async fn rag_clear_index(state: tauri::State<'_, SharedState>) -> Result<(), String> {
    let guard = state.lock().await;
    guard.rag_clear_index()
}

#[tauri::command]
pub async fn rag_search(
    state: tauri::State<'_, SharedState>,
    query: String,
    top_k: Option<usize>,
) -> Result<Vec<RagSourceHit>, String> {
    let guard = state.lock().await;
    guard.rag_search(&query, top_k)
}

#[tauri::command]
pub async fn update_server_config(
    state: tauri::State<'_, SharedState>,
    server_mgr: tauri::State<'_, SharedServer>,
    server: ServerLaunchConfig,
) -> Result<AppConfig, String> {
    let auto_stop = server.auto_stop_on_exit;
    let out = {
        let mut guard = state.lock().await;
        guard.set_server_config(server);
        guard.config.redacted_for_ipc()
    };
    {
        let mgr = server_mgr.lock().await;
        mgr.set_auto_stop_on_exit(auto_stop);
    }
    Ok(out)
}

#[tauri::command]
pub async fn detect_three_tier_preset() -> Option<ServerLaunchConfig> {
    crate::server::detect_three_tier_preset()
}

#[tauri::command]
pub async fn start_local_server(
    app: tauri::AppHandle,
    state: tauri::State<'_, SharedState>,
    server_mgr: tauri::State<'_, SharedServer>,
    config: Option<ServerLaunchConfig>,
) -> Result<ServerStatus, String> {
    let (launch_cfg, http_client) = match config {
        Some(c) => {
            let mut guard = state.lock().await;
            guard.set_server_config(c.clone());
            (c, guard.http_client.clone())
        }
        None => {
            let guard = state.lock().await;
            (guard.config.server.clone(), guard.http_client.clone())
        }
    };

    crate::server::ServerManager::start_managed(
        server_mgr.inner(),
        &app,
        &http_client,
        &launch_cfg,
    )
    .await
}

#[tauri::command]
pub async fn stop_local_server(
    app: tauri::AppHandle,
    server_mgr: tauri::State<'_, SharedServer>,
) -> Result<ServerStatus, String> {
    let mut mgr = server_mgr.lock().await;
    mgr.stop(Some(&app)).await
}

/// 保存済みのサーバー設定が、動いているサーバーにまだ反映されていないか。
#[tauri::command]
pub async fn get_server_restart_pending(
    state: tauri::State<'_, SharedState>,
    server_mgr: tauri::State<'_, SharedServer>,
) -> Result<bool, String> {
    let cfg = state.lock().await.config.server.clone();
    let mut mgr = server_mgr.lock().await;
    Ok(mgr.restart_pending(&cfg))
}

#[tauri::command]
pub async fn get_server_status(
    server_mgr: tauri::State<'_, SharedServer>,
) -> Result<ServerStatus, String> {
    let mut mgr = server_mgr.lock().await;
    Ok(mgr.status().await)
}

fn spawn_stream_task(
    app: tauri::AppHandle,
    shared_state: SharedState,
    session_id: String,
    prep: TurnPreparation,
) {
    tauri::async_runtime::spawn(async move {
        let mut system_prompt = prep.system_prompt;
        let mut params = prep.params;
        let mut agent_mode = prep.agent_mode;
        let mut rag_sources = prep.rag_sources;
        let mut abort_rx = prep.abort_rx;
        let mut route_decision: Option<RouteDecision> = None;

        // Auto-Router が ON の場合、メイン 9B 呼び出し直前に Abort 対応の意図分類を実行し
        // 「その 1 ターン限りの実効設定」へ反映する（画像のみ送信時は無駄なルーター呼び出しをスキップ）
        if prep.router_config.enabled
            && crate::router::has_meaningful_router_text(
                &prep.last_user_query,
                prep.last_user_has_images,
            )
        {
            let outcome_or_aborted = tokio::select! {
                biased;
                _ = &mut abort_rx => None,
                outcome = classify_intent(&prep.http_client, &prep.router_config, &prep.last_user_query) => Some(outcome),
            };

            let Some(outcome) = outcome_or_aborted else {
                {
                    let mut guard = shared_state.lock().await;
                    guard.finish_assistant_turn_full(
                        &session_id,
                        prep.assistant_message_id.clone(),
                        prep.assistant_parent_id,
                        String::new(),
                        String::new(),
                        None,
                        rag_sources,
                        Vec::new(),
                        None,
                        None,
                    );
                }
                let _ = app.emit(
                    crate::stream::STREAM_EVENT_NAME,
                    &crate::config::StreamEvent::Aborted {
                        session_id,
                        message_id: prep.assistant_message_id,
                    },
                );
                return;
            };

            let (mut decision, actions) = apply_route_overrides(
                &prep.router_config,
                &outcome,
                &mut params,
                &mut agent_mode,
                prep.rag_already_enabled,
                prep.has_rag_chunks,
                &prep.workspace_dir,
                prep.permission_level,
            );

            if actions.trigger_rag_search {
                let rag_query = crate::router::extract_router_query(&prep.last_user_query);
                let hits = {
                    let guard = shared_state.lock().await;
                    guard.rag_search(&rag_query, None).unwrap_or_default()
                };
                if !hits.is_empty() {
                    system_prompt = build_rag_augmented_system_prompt(&system_prompt, &hits);
                    rag_sources = hits;
                } else {
                    decision.applied_overrides.retain(|x| x != "RAG");
                }
            }

            if actions.inject_agent_prompt {
                crate::state::append_agent_mode_prompt(&mut system_prompt, &prep.workspace_dir);
            }

            let _ = app.emit(
                crate::stream::STREAM_EVENT_NAME,
                &crate::config::StreamEvent::RouteDecision {
                    session_id: session_id.clone(),
                    message_id: prep.assistant_message_id.clone(),
                    route: decision.route,
                    latency_ms: decision.latency_ms,
                    applied_overrides: decision.applied_overrides.clone(),
                    fallback_reason: decision.fallback_reason.clone(),
                },
            );
            route_decision = Some(decision);
        }

        let outcome = stream_chat_completion(
            &app,
            &prep.http_client,
            &prep.api_url,
            &prep.api_key,
            &prep.model,
            &system_prompt,
            &prep.history,
            &prep.last_user_query,
            &params,
            prep.effective_ctx_size,
            agent_mode,
            prep.web_search_enabled,
            &prep.workspace_dir,
            prep.permission_level,
            &prep.auto_review_extra_readonly_prefixes,
            rag_sources.len(),
            &prep.ui_language,
            &session_id,
            &prep.assistant_message_id,
            abort_rx,
        )
        .await;

        let terminal_event = outcome.terminal_event;
        {
            let mut guard = shared_state.lock().await;
            if !outcome.file_checkpoints.is_empty() {
                guard.save_file_checkpoints(outcome.file_checkpoints);
            }
            guard.finish_assistant_turn_full(
                &session_id,
                prep.assistant_message_id,
                prep.assistant_parent_id,
                outcome.content,
                outcome.reasoning,
                outcome.metrics,
                rag_sources,
                outcome.tool_calls,
                outcome.task_progress,
                route_decision,
            );
        }
        // Emit terminal event (Done/Aborted/Error) strictly AFTER AppState + SQLite commit so get_session never races
        let _ = app.emit(crate::stream::STREAM_EVENT_NAME, &terminal_event);
    });
}

#[tauri::command]
pub async fn send_message(
    app: tauri::AppHandle,
    state: tauri::State<'_, SharedState>,
    session_id: String,
    content: String,
    images: Option<Vec<ImageAttachment>>,
) -> Result<String, String> {
    let prep = {
        let mut guard = state.lock().await;
        guard.begin_user_turn(&session_id, content, images.unwrap_or_default())?
    };

    let assistant_message_id = prep.assistant_message_id.clone();
    spawn_stream_task(app, Arc::clone(state.inner()), session_id, prep);
    Ok(assistant_message_id)
}

#[tauri::command]
pub async fn run_compare(
    app: tauri::AppHandle,
    state: tauri::State<'_, SharedState>,
    prompt: String,
    images: Option<Vec<ImageAttachment>>,
    slots: Vec<CompareSlotConfig>,
) -> Result<(), String> {
    let imgs = images.unwrap_or_default();
    if imgs.len() > MAX_IMAGE_PAYLOADS_PER_MESSAGE {
        return Err(format!(
            "Maximum {} image frames",
            MAX_IMAGE_PAYLOADS_PER_MESSAGE
        ));
    }
    for img in &imgs {
        img.validate()?;
    }
    if prompt.trim().is_empty() && imgs.is_empty() {
        return Err("Prompt cannot be empty".to_string());
    }
    if slots.is_empty() || slots.len() > 2 {
        return Err("Compare mode requires 1 or 2 slots".to_string());
    }
    for slot in &slots {
        slot.params.validate()?;
    }

    let (client, api_url, api_key, default_model, network) = {
        let guard = state.lock().await;
        (
            guard.http_client.clone(),
            guard.config.api_url.clone(),
            guard.config.api_key.clone(),
            guard.config.default_model.clone(),
            guard.config.network_policy(),
        )
    };
    if !network.allows(&api_url) {
        return Err(
            crate::i18n::pick(
                "[OFFLINE_MODE] オフラインロック中はローカル以外の API で並列比較を実行できません。",
                "[OFFLINE_MODE] Offline Lock is on, so comparisons can only use local APIs.",
            )
            .to_string(),
        );
    }

    let mut senders = Vec::with_capacity(slots.len());
    let mut jobs = Vec::with_capacity(slots.len());

    for slot in slots {
        let (tx, rx) = oneshot::channel();
        senders.push(tx);
        let model = if !slot.model.trim().is_empty() {
            slot.model
        } else if !default_model.trim().is_empty() {
            default_model.clone()
        } else {
            "default".to_string()
        };
        jobs.push((slot.slot, model, slot.system_prompt, slot.params, rx));
    }

    {
        let mut guard = state.lock().await;
        guard.replace_compare_aborts(senders);
    }

    for (slot_id, model, system_prompt, params, rx) in jobs {
        tauri::async_runtime::spawn(stream_compare_slot(
            app.clone(),
            client.clone(),
            api_url.clone(),
            api_key.clone(),
            slot_id,
            model,
            system_prompt,
            prompt.clone(),
            imgs.clone(),
            params,
            rx,
        ));
    }

    Ok(())
}

#[tauri::command]
pub async fn abort_compare(state: tauri::State<'_, SharedState>) -> Result<(), String> {
    let mut guard = state.lock().await;
    guard.abort_compare();
    Ok(())
}

#[tauri::command]
pub async fn get_gpu_telemetry() -> Option<GpuTelemetry> {
    query_gpu_telemetry().await
}

#[tauri::command]
pub async fn discover_local_servers(
    state: tauri::State<'_, SharedState>,
) -> Result<Vec<DiscoveredServer>, String> {
    let client = {
        let guard = state.lock().await;
        guard.http_client.clone()
    };
    Ok(discover_servers_impl(&client).await)
}

#[tauri::command]
pub async fn get_db_stats(state: tauri::State<'_, SharedState>) -> Result<DbStats, String> {
    let guard = state.lock().await;
    guard.db_stats()
}

#[tauri::command]
pub async fn vacuum_db(state: tauri::State<'_, SharedState>) -> Result<DbStats, String> {
    let guard = state.lock().await;
    guard.vacuum_db()?;
    guard.db_stats()
}

#[tauri::command]
pub async fn update_permission_level(
    app: tauri::AppHandle,
    state: tauri::State<'_, SharedState>,
    permission_level: PermissionLevel,
) -> Result<AppConfig, String> {
    // Raising to "allow all" turns off every command approval, so it needs a native yes.
    if permission_level == PermissionLevel::AllowAll {
        let already = state.lock().await.config.permission_level == PermissionLevel::AllowAll;
        if !already && !crate::native_confirm::confirm_allow_all(&app).await {
            return Err(crate::i18n::pick(
                "[USER_DENIED] 「すべて許可」への切り替えを取り消しました。",
                "[USER_DENIED] Kept the current permission level.",
            )
            .to_string());
        }
    }
    let mut guard = state.lock().await;
    guard.set_permission_level(permission_level);
    Ok(guard.config.redacted_for_ipc())
}

#[tauri::command]
pub async fn update_auto_review_config(
    state: tauri::State<'_, SharedState>,
    custom_prompt: String,
    extra_readonly_prefixes: Vec<String>,
) -> Result<AppConfig, String> {
    let mut guard = state.lock().await;
    guard.update_auto_review_config(custom_prompt, extra_readonly_prefixes)?;
    Ok(guard.config.redacted_for_ipc())
}

#[tauri::command]
pub async fn set_vram_protection(
    state: tauri::State<'_, SharedState>,
    level: String,
) -> Result<AppConfig, String> {
    let mut guard = state.lock().await;
    guard.set_vram_protection(level)?;
    Ok(guard.config.redacted_for_ipc())
}

#[tauri::command]
pub async fn set_workspace_dir(
    state: tauri::State<'_, SharedState>,
    workspace_dir: String,
) -> Result<AppConfig, String> {
    let mut guard = state.lock().await;
    guard.set_workspace_dir(workspace_dir)?;
    Ok(guard.config.redacted_for_ipc())
}

#[tauri::command]
pub async fn set_agent_mode(
    state: tauri::State<'_, SharedState>,
    enabled: bool,
) -> Result<AppConfig, String> {
    let mut guard = state.lock().await;
    guard.set_agent_mode(enabled);
    Ok(guard.config.redacted_for_ipc())
}

#[tauri::command]
pub async fn set_web_search_enabled(
    state: tauri::State<'_, SharedState>,
    enabled: bool,
) -> Result<AppConfig, String> {
    let mut guard = state.lock().await;
    guard.set_web_search_enabled(enabled);
    Ok(guard.config.redacted_for_ipc())
}

#[tauri::command]
pub async fn set_offline_allow_lan(
    state: tauri::State<'_, SharedState>,
    allowed: bool,
) -> Result<AppConfig, String> {
    let mut guard = state.lock().await;
    guard.set_offline_allow_lan(allowed);
    Ok(guard.config.redacted_for_ipc())
}

#[tauri::command]
pub async fn set_offline_mode(
    state: tauri::State<'_, SharedState>,
    enabled: bool,
) -> Result<AppConfig, String> {
    let mut guard = state.lock().await;
    guard.set_offline_mode(enabled);
    Ok(guard.config.redacted_for_ipc())
}

/// チャット入力欄への PDF / DOCX 直接ドロップ用 Pure-Rust テキスト抽出コマンド（上限 8 MiB・Zip Bomb 防御込み）
#[tauri::command]
pub async fn extract_attachment_document_text(
    filename: String,
    base64_data: String,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let bytes = crate::rag::decode_base64_bounded(
            &base64_data,
            crate::rag::MAX_RAG_BINARY_DOC_BYTES as usize,
        )?;
        crate::rag::extract_document_text_from_bytes(&filename, &bytes)
    })
    .await
    .map_err(|e| format!("Document extraction task error: {}", e))?
}

#[tauri::command]
pub async fn list_workspace_files(
    state: tauri::State<'_, SharedState>,
) -> Result<Vec<String>, String> {
    let ws = {
        let guard = state.lock().await;
        guard.config.workspace_dir.clone()
    };
    if ws.trim().is_empty() {
        return Ok(Vec::new());
    }
    tokio::task::spawn_blocking(move || list_ws_files_impl(&ws))
        .await
        .map_err(|e| format!("Workspace scan task error: {}", e))?
}

#[tauri::command]
pub async fn read_workspace_file(
    state: tauri::State<'_, SharedState>,
    path: String,
) -> Result<String, String> {
    let ws = {
        let guard = state.lock().await;
        guard.config.workspace_dir.clone()
    };
    tokio::task::spawn_blocking(move || read_ws_file_impl(&ws, &path))
        .await
        .map_err(|e| format!("Workspace read task error: {}", e))?
}

#[tauri::command]
pub async fn list_memories(
    state: tauri::State<'_, SharedState>,
) -> Result<Vec<MemoryItem>, String> {
    let guard = state.lock().await;
    guard.list_memories()
}

#[tauri::command]
pub async fn add_memory(
    state: tauri::State<'_, SharedState>,
    content: String,
) -> Result<MemoryItem, String> {
    let guard = state.lock().await;
    guard.add_memory(content)
}

#[tauri::command]
pub async fn delete_memory(
    state: tauri::State<'_, SharedState>,
    id: String,
) -> Result<(), String> {
    let guard = state.lock().await;
    guard.delete_memory(&id)
}

#[tauri::command]
pub async fn clear_memories(state: tauri::State<'_, SharedState>) -> Result<(), String> {
    let guard = state.lock().await;
    guard.clear_memories()
}

#[tauri::command]
pub async fn fork_session_from_message(
    state: tauri::State<'_, SharedState>,
    session_id: String,
    message_id: String,
) -> Result<Session, String> {
    let mut guard = state.lock().await;
    guard.fork_session_from_message(&session_id, &message_id)
}

#[tauri::command]
pub async fn classify_shell_command(
    state: tauri::State<'_, SharedState>,
    command: String,
) -> Result<CommandRisk, String> {
    let extra = {
        let guard = state.lock().await;
        guard.config.auto_review_extra_readonly_prefixes.clone()
    };
    Ok(classify_command_risk_with_extra(&command, &extra))
}

#[tauri::command]
pub async fn execute_shell_command(
    app: tauri::AppHandle,
    state: tauri::State<'_, SharedState>,
    command: String,
    cwd: Option<String>,
) -> Result<ShellExecResult, String> {
    let (permission, default_cwd, extra_prefixes) = {
        let guard = state.lock().await;
        (
            guard.config.permission_level,
            guard.config.workspace_dir.clone(),
            guard.config.auto_review_extra_readonly_prefixes.clone(),
        )
    };
    let effective_cwd = match cwd.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        Some(custom) => {
            if !default_cwd.trim().is_empty() {
                // Workspace が紐付いている場合は任意 cwd によるワークスペース外脱出を禁止
                let safe = resolve_safe_workspace_path(&default_cwd, &custom, false)?;
                if !safe.is_dir() {
                    return Err(crate::i18n::pick(
                        "指定された作業フォルダが見つかりません",
                        "The specified working folder doesn't exist",
                    )
                    .to_string());
                }
                Some(safe.to_string_lossy().to_string())
            } else {
                let canon = std::fs::canonicalize(&custom)
                    .map_err(|e| {
                        crate::i18n::tr_fmt!(
                            "作業フォルダのパスを解決できませんでした: {}",
                            "Couldn't resolve the working folder: {}",
                            e
                        )
                    })?;
                if !canon.is_dir() {
                    return Err(crate::i18n::pick(
                        "指定された作業フォルダが見つかりません",
                        "The specified working folder doesn't exist",
                    )
                    .to_string());
                }
                Some(canon.to_string_lossy().to_string())
            }
        }
        None => {
            let t = default_cwd.trim();
            if t.is_empty() {
                None
            } else {
                Some(
                    std::fs::canonicalize(t)
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_else(|_| t.to_string()),
                )
            }
        }
    };
    // The page cannot approve a command: when the policy asks for approval, Rust shows
    // the command in the approval window and only its answer counts.
    let risk = classify_command_risk_with_extra(command.trim(), &extra_prefixes);
    let approved = if crate::shell::requires_user_approval(permission, risk) {
        if !crate::native_confirm::confirm_shell_command(
            &app,
            command.trim(),
            effective_cwd.as_deref(),
            risk,
        )
        .await
        {
            return Err(crate::i18n::pick(
                "[USER_DENIED] コマンドの実行を取り消しました。",
                "[USER_DENIED] The command was not run.",
            )
            .to_string());
        }
        true
    } else {
        false
    };
    execute_command_with_policy_and_extra(
        permission,
        &command,
        approved,
        effective_cwd.as_deref(),
        &extra_prefixes,
    )
    .await
}

#[tauri::command]
pub async fn edit_message_and_resend(
    app: tauri::AppHandle,
    state: tauri::State<'_, SharedState>,
    session_id: String,
    message_id: String,
    content: String,
) -> Result<String, String> {
    let prep = {
        let mut guard = state.lock().await;
        guard.begin_edit_and_resend(&session_id, &message_id, content)?
    };

    let assistant_message_id = prep.assistant_message_id.clone();
    spawn_stream_task(app, Arc::clone(state.inner()), session_id, prep);
    Ok(assistant_message_id)
}

#[tauri::command]
pub async fn regenerate_last_response(
    app: tauri::AppHandle,
    state: tauri::State<'_, SharedState>,
    session_id: String,
) -> Result<String, String> {
    let prep = {
        let mut guard = state.lock().await;
        guard.begin_regenerate(&session_id)?
    };

    let assistant_message_id = prep.assistant_message_id.clone();
    spawn_stream_task(app, Arc::clone(state.inner()), session_id, prep);
    Ok(assistant_message_id)
}

#[tauri::command]
pub async fn abort_session(
    state: tauri::State<'_, SharedState>,
    session_id: String,
) -> Result<(), String> {
    let mut guard = state.lock().await;
    guard.abort_session(&session_id);
    Ok(())
}

#[tauri::command]
pub async fn set_router_config(
    state: tauri::State<'_, SharedState>,
    router: AutoRouterConfig,
) -> Result<AppConfig, String> {
    let mut guard = state.lock().await;
    guard.set_router_config(router)?;
    Ok(guard.config.redacted_for_ipc())
}

#[tauri::command]
pub async fn test_router_connection(
    state: tauri::State<'_, SharedState>,
    router: Option<AutoRouterConfig>,
    sample_prompt: Option<String>,
) -> Result<RouterTestResult, String> {
    let (client, cfg, network, is_en) = {
        let guard = state.lock().await;
        (
            guard.http_client.clone(),
            router.unwrap_or_else(|| guard.config.router.clone()),
            guard.config.network_policy(),
            guard.config.ui.language.eq_ignore_ascii_case("en"),
        )
    };
    if !network.allows(&cfg.api_url) {
        return Err(if is_en {
            "[OFFLINE_MODE] Cannot test a non-local Auto-Router endpoint while Offline Lock is on."
                .to_string()
        } else {
            "[OFFLINE_MODE] オフラインロック中はローカル以外の Auto-Router へ接続テストできません。"
                .to_string()
        });
    }
    let prompt = sample_prompt.unwrap_or_default();
    Ok(run_router_connection_test(&client, &cfg, &prompt).await)
}

#[tauri::command]
pub async fn revert_file_checkpoint(
    state: tauri::State<'_, SharedState>,
    checkpoint_id: String,
) -> Result<String, String> {
    let mut guard = state.lock().await;
    guard.revert_file_checkpoint(&checkpoint_id)
}

/// `effective_ctx_size` に応じて安全に収まる要約入力文字数・出力トークン上限を計算し、
/// 可能な限り直近の過去ターンを優先してトランスクリプトを組み立てる
pub fn build_compaction_transcript(
    older_messages: &[crate::config::ChatMessage],
    effective_ctx_size: u32,
) -> (String, u32) {
    let ctx = effective_ctx_size.max(512);
    let summary_max_tokens = (ctx / 4).clamp(256, 1536);
    // システムプロンプト＋フォーマット＋安全マージンを差し引いた入力トークン予算
    let reserved_tokens = summary_max_tokens + 512;
    let avail_input_tokens = ctx.saturating_sub(reserved_tokens).max(320);
    // 日本語混在 (~1.15〜1.2 chars/tok) でも n_ctx を絶対に超過しない安全文字上限
    let max_chars = ((avail_input_tokens as f64) * 1.15)
        .round()
        .clamp(400.0, 36_000.0) as usize;

    let mut selected_rev: Vec<String> = Vec::new();
    let mut used_chars = 0usize;
    let mut truncated_earlier = false;

    for msg in older_messages.iter().rev() {
        let cleaned = crate::stream::strip_think_blocks_for_history(&msg.content);
        if cleaned.trim().is_empty() {
            continue;
        }
        let role_label = if msg.role == "user" {
            "User"
        } else {
            "Assistant"
        };
        let piece = format!("### {}\n{}\n\n", role_label, cleaned.trim());
        let piece_chars = piece.chars().count();
        if used_chars + piece_chars > max_chars {
            let remaining = max_chars.saturating_sub(used_chars);
            if selected_rev.is_empty() && remaining > 40 {
                let clipped: String = piece.chars().take(remaining).collect();
                selected_rev.push(clipped);
            }
            truncated_earlier = true;
            break;
        }
        used_chars += piece_chars;
        selected_rev.push(piece);
    }

    selected_rev.reverse();
    let mut transcript = String::new();
    if truncated_earlier {
        transcript.push_str("...(earlier turns omitted to fit context window)...\n\n");
    }
    for part in selected_rev {
        transcript.push_str(&part);
    }
    (transcript, summary_max_tokens)
}

/// 要約応答から思考タグを厳格除去する。
/// 未閉じの `<think>` / `<thought>` だけで出力枠を使い切った場合は生思考を履歴へ漏らさずエラーを返す。
pub fn extract_clean_compaction_summary(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Model returned an empty compaction summary.".to_string());
    }

    let lower = trimmed.to_ascii_lowercase();
    let mut out = String::with_capacity(trimmed.len());
    let mut cursor = 0usize;
    let mut saw_unclosed_think = false;

    // 孤立閉じタグ (</think>, </thought>) が先頭側にある場合はその手前を思考として除外
    for close_tag in ["</think>", "</thought>"] {
        let open_tag = if close_tag == "</think>" {
            "<think>"
        } else {
            "<thought>"
        };
        if let Some(close_idx) = lower[cursor..].find(close_tag).map(|i| cursor + i) {
            if !lower[cursor..close_idx].contains(open_tag) {
                cursor = close_idx + close_tag.len();
            }
        }
    }

    while cursor < trimmed.len() {
        let next_think = lower[cursor..]
            .find("<think>")
            .map(|i| (cursor + i, 7usize, "</think>"));
        let next_thought = lower[cursor..]
            .find("<thought>")
            .map(|i| (cursor + i, 9usize, "</thought>"));
        let next = match (next_think, next_thought) {
            (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
            (a, b) => a.or(b),
        };
        let Some((start, open_len, close_tag)) = next else {
            out.push_str(&trimmed[cursor..]);
            break;
        };
        out.push_str(&trimmed[cursor..start]);
        let body_start = start + open_len;
        if let Some(rel_end) = lower[body_start..].find(close_tag) {
            cursor = body_start + rel_end + close_tag.len();
        } else {
            saw_unclosed_think = true;
            break;
        }
    }

    let cleaned = crate::stream::strip_raw_tool_call_tags(out.trim());
    if cleaned.trim().is_empty() {
        if saw_unclosed_think {
            return Err(
                "Compaction model exhausted max_tokens inside an unclosed <think> block without emitting a summary."
                    .to_string(),
            );
        }
        return Err("Model returned an empty compaction summary.".to_string());
    }
    Ok(cleaned.trim().to_string())
}

pub async fn execute_compaction_request(
    prep: &crate::state::CompactionPreparation,
) -> Result<String, String> {
    let (transcript, summary_max_tokens) =
        build_compaction_transcript(&prep.older_messages, prep.effective_ctx_size);
    if transcript.trim().is_empty() {
        return Err("No non-empty messages available to compact.".to_string());
    }

    let is_en = prep.language == "en";
    let sys_prompt = if is_en {
        "You are a conversation context compactor. Summarize the conversation below into concise bullet points preserving: (1) user goals & preferences, (2) confirmed facts & decisions, (3) exact file paths, identifiers, and code changes, and (4) unresolved tasks. Output ONLY the bullet-point summary without reasoning."
    } else {
        "あなたは会話コンテキスト圧縮アシスタントです。以下の会話履歴を簡潔な箇条書きに要約してください。(1) ユーザーの目的・制約、(2) 確定した事実・決定事項、(3) ファイルパス・識別子・コード変更点、(4) 未完了タスク を漏れなく残し、推測や長い思考文は出力しないでください。"
    };

    let endpoint = crate::config::build_openai_endpoint(&prep.api_url, "chat/completions");
    let payload = serde_json::json!({
        "model": prep.model,
        "stream": false,
        "temperature": 0.2,
        "max_tokens": summary_max_tokens,
        "reasoning_effort": "low",
        "messages": [
            { "role": "system", "content": sys_prompt },
            { "role": "user", "content": transcript }
        ]
    });

    let mut req = prep
        .http_client
        .post(&endpoint)
        .timeout(std::time::Duration::from_secs(90))
        .json(&payload);
    if crate::config::should_attach_bearer_auth(&prep.api_url, &prep.api_key) {
        req = req.bearer_auth(prep.api_key.trim());
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("Compaction request failed: {}", e))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Compaction API error ({}): {}", status, body));
    }

    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("Failed to parse compaction response: {}", e))?;
    let raw_summary = json
        .pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    extract_clean_compaction_summary(raw_summary)
}

#[tauri::command]
pub async fn compact_session(
    state: tauri::State<'_, SharedState>,
    session_id: String,
    keep_recent: Option<usize>,
) -> Result<Session, String> {
    let prep = {
        let mut guard = state.lock().await;
        if !guard.config.network_policy().allows(&guard.config.api_url) {
            return Err(
                crate::i18n::pick(
                "[OFFLINE_MODE] オフラインロック中はローカル以外の API で圧縮要約を実行できません。",
                "[OFFLINE_MODE] Offline Lock is on, so the conversation can only be compacted with a local API.",
            )
            .to_string(),
            );
        }
        guard.begin_compaction(&session_id, keep_recent.unwrap_or(4))?
    };

    let summary_res = execute_compaction_request(&prep).await;

    let mut guard = state.lock().await;
    match summary_res {
        Ok(cleaned_summary) => guard.apply_compacted_history(
            &session_id,
            cleaned_summary,
            prep.split_idx,
            prep.expected_leaf_id.as_deref(),
            prep.expected_msg_count,
        ),
        Err(err) => {
            guard.abort_compaction(&session_id);
            Err(err)
        }
    }
}

// =========================================================================
// v3.0.0 Commands: GGUF VRAM Fit, Model Hub Downloader, Native MCP Client
// =========================================================================

#[tauri::command]
pub async fn inspect_gguf(
    state: tauri::State<'_, SharedState>,
    target: String,
    requested_ctx: Option<u32>,
    kv_cache_type: Option<String>,
    available_vram_gb: Option<f64>,
) -> Result<crate::gguf::VramFitReport, String> {
    let trimmed = target.trim().to_string();
    if trimmed.is_empty() {
        return Err("Specify a local .gguf file path or Hugging Face GGUF URL.".to_string());
    }

    let metadata = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let offline = state.lock().await.config.offline_mode;
        if offline {
            return Err(
                crate::i18n::pick(
                "[OFFLINE_MODE] オフラインロック中はリモート GGUF URL を検査できません。",
                "[OFFLINE_MODE] Offline Lock is on, so remote GGUF URLs can't be checked.",
            )
            .to_string(),
            );
        }
        let client = crate::hub::build_hub_http_client();
        crate::gguf::inspect_remote_gguf(&client, &trimmed).await?
    } else {
        let path_buf = std::path::PathBuf::from(&trimmed);
        tokio::task::spawn_blocking(move || crate::gguf::inspect_local_gguf(&path_buf))
            .await
            .map_err(|e| format!("GGUF inspect task failed: {}", e))??
    };

    let detected_vram_gb = match available_vram_gb {
        Some(v) if v.is_finite() && v > 0.0 => v,
        _ => match query_gpu_telemetry().await {
            Some(gpu) if gpu.vram_total_mb > 0 => (gpu.vram_total_mb as f64) / 1024.0,
            _ => 12.0,
        },
    };
    let ctx = requested_ctx.unwrap_or(16384);
    let kv = kv_cache_type.unwrap_or_else(|| "q8_0".to_string());
    Ok(crate::gguf::estimate_vram_fit(
        metadata,
        ctx,
        &kv,
        detected_vram_gb,
    ))
}

/// 外部ブラウザで開く URL を厳格検証する（`http://` / `https://` のみ許可・制御文字や任意スキーム `file:`/`ms-msdt:` 等を完全遮断）
pub fn validate_external_browser_url(raw: &str) -> Result<String, String> {
    if raw.chars().any(|c| c.is_control()) {
        return Err("URL contains disallowed control characters.".to_string());
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return Err("URL is empty or exceeds 2048 characters.".to_string());
    }
    if trimmed
        .chars()
        .any(|c| matches!(c, '"' | '\'' | '`' | ' '))
    {
        return Err("URL contains disallowed whitespace or quote characters.".to_string());
    }
    let parsed =
        reqwest::Url::parse(trimmed).map_err(|e| format!("Invalid external URL: {}", e))?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err(format!(
            "[SECURITY_BLOCKED] Only http:// and https:// URLs can be opened externally (got '{}').",
            parsed.scheme()
        ));
    }
    if parsed.host_str().unwrap_or_default().is_empty() {
        return Err("External URL is missing a valid host.".to_string());
    }
    Ok(parsed.to_string())
}

#[cfg(windows)]
pub(crate) fn open_url_in_os_browser(validated_url: &str) -> Result<(), String> {
    use core::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut c_void,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> *mut c_void;
    }

    const SW_SHOWNORMAL: i32 = 1;
    let op_wide: Vec<u16> = std::ffi::OsStr::new("open")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let url_wide: Vec<u16> = std::ffi::OsStr::new(validated_url)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let rc = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op_wide.as_ptr(),
            url_wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        ) as isize
    };
    if rc > 32 {
        Ok(())
    } else {
        Err(format!("Failed to launch default browser (code {}).", rc))
    }
}

#[cfg(target_os = "macos")]
fn open_url_in_os_browser(validated_url: &str) -> Result<(), String> {
    std::process::Command::new("open")
        .arg(validated_url)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to open browser: {}", e))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_url_in_os_browser(validated_url: &str) -> Result<(), String> {
    std::process::Command::new("xdg-open")
        .arg(validated_url)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to open browser: {}", e))
}

/// Offline Lock 中に止める操作の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfflineBlocked {
    ExternalBrowser,
    Mcp,
}

/// Offline Lock がオンなら、その操作を `[OFFLINE_MODE]` エラーで止める。
pub fn ensure_allowed_offline(offline_mode: bool, what: OfflineBlocked) -> Result<(), String> {
    if !offline_mode {
        return Ok(());
    }
    Err(match what {
        OfflineBlocked::ExternalBrowser => crate::i18n::pick(
            "[OFFLINE_MODE] オフラインロック中はリンクをブラウザで開けません。",
            "[OFFLINE_MODE] Links can't be opened in the browser while Offline Lock is on.",
        ),
        OfflineBlocked::Mcp => crate::i18n::pick(
            "[OFFLINE_MODE] オフラインロック中は MCP サーバーを使えません。",
            "[OFFLINE_MODE] MCP servers can't be used while Offline Lock is on.",
        ),
    }
    .to_string())
}

/// WebView2 の新規ウィンドウ要求（中クリックなど）から呼ぶ。状態ロックを取れないので写しを見る。
pub fn open_url_in_os_browser_unless_offline(validated_url: &str) -> Result<(), String> {
    ensure_allowed_offline(crate::config::offline_lock_mirror(), OfflineBlocked::ExternalBrowser)?;
    open_url_in_os_browser(validated_url)
}

#[tauri::command]
pub async fn open_external_url(
    state: tauri::State<'_, SharedState>,
    url: String,
) -> Result<(), String> {
    ensure_allowed_offline(state.lock().await.config.offline_mode, OfflineBlocked::ExternalBrowser)?;
    let validated = validate_external_browser_url(&url)?;
    tokio::task::spawn_blocking(move || open_url_in_os_browser(&validated))
        .await
        .map_err(|e| format!("External browser task error: {}", e))?
}

const MAX_SAVED_IMAGE_BYTES: usize = 64 * 1024 * 1024;
/// The JSON fallback carries one JSON number per byte, so it costs far more memory than the
/// image itself; keep it for small images only.
const MAX_SAVED_IMAGE_BYTES_JSON: usize = 8 * 1024 * 1024;
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Reads the PNG the page sent: a raw body over the custom-protocol IPC, or a JSON number
/// array when Tauri falls back to postMessage (which cannot carry binary). Sizes are checked
/// before anything is copied.
pub fn decode_png_body(body: &tauri::ipc::InvokeBody) -> Result<Vec<u8>, String> {
    let bytes: Vec<u8> = match body {
        tauri::ipc::InvokeBody::Raw(bytes) => {
            if bytes.len() > MAX_SAVED_IMAGE_BYTES {
                return Err("Image is larger than 64 MiB".to_string());
            }
            if !bytes.starts_with(PNG_SIGNATURE) {
                return Err("Only PNG images can be saved".to_string());
            }
            bytes.clone()
        }
        tauri::ipc::InvokeBody::Json(serde_json::Value::Array(items)) => {
            if items.len() > MAX_SAVED_IMAGE_BYTES_JSON {
                return Err("Image is too large to save".to_string());
            }
            items
                .iter()
                .map(|v| v.as_u64().and_then(|n| u8::try_from(n).ok()))
                .collect::<Option<Vec<u8>>>()
                .ok_or_else(|| "Image data is not a byte array".to_string())?
        }
        _ => return Err("Expected PNG bytes".to_string()),
    };
    if !bytes.starts_with(PNG_SIGNATURE) {
        return Err("Only PNG images can be saved".to_string());
    }
    Ok(bytes)
}

/// Writes to a temporary file next to the destination, then renames it over the destination,
/// so a failed write (disk full, …) never leaves a truncated file where a good one was.
pub fn write_file_atomically(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    let file_name = path
        .file_name()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "no file name"))?;
    let mut tmp_name = std::ffi::OsString::from(".");
    tmp_name.push(file_name);
    tmp_name.push(format!(".{}.tmp", uuid::Uuid::new_v4().simple()));
    let tmp_path = path.with_file_name(tmp_name);
    let result = std::fs::write(&tmp_path, data).and_then(|_| std::fs::rename(&tmp_path, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp_path);
    }
    result
}

/// Turn the page's suggested name (percent-encoded in a header) into a safe Windows
/// file name ending in `.png`. Only a suggestion: the user picks the folder and can rename.
pub fn sanitize_image_file_name(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                decoded.push(v);
                i += 3;
                continue;
            }
        }
        decoded.push(bytes[i]);
        i += 1;
    }
    let text = String::from_utf8_lossy(&decoded);
    let cleaned: String = text
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
        .take(100)
        .collect();
    let stem = cleaned.trim().trim_matches('.').trim();
    let stem = stem
        .strip_suffix(".png")
        .or_else(|| stem.strip_suffix(".PNG"))
        .unwrap_or(stem)
        .trim();
    if stem.is_empty() {
        "image.png".to_string()
    } else {
        format!("{}.png", stem)
    }
}

/// Save a chat image. The page sends PNG bytes as the raw body; the path comes only from
/// the native Save dialog shown here, so the page can never choose where a file is written.
/// Returns false when the user cancels.
#[tauri::command]
pub async fn save_image_file(
    window: tauri::WebviewWindow,
    request: tauri::ipc::Request<'_>,
) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;

    // Raw body over the custom-protocol IPC; a JSON number array when Tauri falls back
    // to postMessage (which cannot carry binary).
    let bytes = decode_png_body(request.body())?;
    let name = sanitize_image_file_name(
        request
            .headers()
            .get("x-file-name")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("image.png"),
    );
    let data = bytes;

    let (tx, rx) = tokio::sync::oneshot::channel();
    window
        .dialog()
        .file()
        .set_parent(&window)
        .set_file_name(name)
        .add_filter("PNG", &["png"])
        .save_file(move |path| {
            let _ = tx.send(path);
        });
    let Some(path) = rx.await.map_err(|_| "Save dialog closed unexpectedly".to_string())? else {
        return Ok(false);
    };
    let path = path.into_path().map_err(|e| format!("Invalid save path: {}", e))?;
    tokio::task::spawn_blocking(move || write_file_atomically(&path, &data))
        .await
        .map_err(|e| format!("Save task error: {}", e))?
        .map_err(|e| format!("Could not save the image: {}", e))?;
    Ok(true)
}

#[tauri::command]
pub async fn get_hub_catalog() -> Vec<crate::hub::HubCatalogItem> {
    crate::hub::default_hub_catalog()
}

#[tauri::command]
pub async fn search_hf_gguf_models(
    state: tauri::State<'_, SharedState>,
    query: String,
    limit: Option<usize>,
) -> Result<Vec<crate::hub::HfGgufRepoResult>, String> {
    if state.lock().await.config.offline_mode {
        return Err(
            crate::i18n::pick(
                "[OFFLINE_MODE] オフラインロック中は Hugging Face GGUF 検索を実行できません。",
                "[OFFLINE_MODE] Offline Lock is on, so Hugging Face search is unavailable.",
            )
            .to_string(),
        );
    }
    crate::hub::search_huggingface_gguf_models(
        crate::hub::HF_MODELS_API_BASE,
        &query,
        limit.unwrap_or(6),
    )
    .await
}

#[tauri::command]
pub async fn capture_screen_image(
    app: tauri::AppHandle,
    hide_window: Option<bool>,
) -> Result<ImageAttachment, String> {
    let should_hide = hide_window.unwrap_or(true);
    let mut restored_win = None;
    if should_hide {
        if let Some(win) = app.get_webview_window("main") {
            let visible = win.is_visible().unwrap_or(false);
            let minimized = win.is_minimized().unwrap_or(false);
            if visible && !minimized {
                let _ = win.hide();
                restored_win = Some(win);
                tokio::time::sleep(std::time::Duration::from_millis(180)).await;
            }
        }
    }

    let result = tokio::task::spawn_blocking(crate::capture::capture_active_screen_attachment)
        .await
        .map_err(|e| format!("Screen capture task error: {}", e))?;

    if let Some(win) = restored_win {
        let _ = win.show();
        let _ = win.set_focus();
    }

    result
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn download_hub_model(
    app: tauri::AppHandle,
    state: tauri::State<'_, SharedState>,
    downloads: tauri::State<'_, crate::hub::SharedDownloads>,
    id: String,
    url: String,
    filename: String,
    dest_dir: Option<String>,
    expected_sha256: Option<String>,
) -> Result<String, String> {
    if state.lock().await.config.offline_mode {
        return Err(
            crate::i18n::pick(
                "[OFFLINE_MODE] オフラインロック中は Model Hub ダウンロードを実行できません。",
                "[OFFLINE_MODE] Offline Lock is on, so models can't be downloaded.",
            )
            .to_string(),
        );
    }
    let cancel_rx = {
        let mut mgr = downloads.lock().await;
        mgr.register(&id)?
    };
    let client = crate::hub::build_hub_http_client();

    let target_dir = if let Some(dir) = dest_dir.filter(|d| !d.trim().is_empty()) {
        std::path::PathBuf::from(dir.trim())
    } else {
        app.path()
            .app_data_dir()
            .map(|d| d.join("models"))
            .unwrap_or_else(|_| std::env::temp_dir().join("noahs-ark-models"))
    };

    let app_clone = app.clone();
    let res = crate::hub::download_file_resumable(
        &client,
        &id,
        &url,
        &target_dir,
        &filename,
        expected_sha256.as_deref(),
        cancel_rx,
        move |ev| crate::hub::emit_download_progress(&app_clone, ev),
    )
    .await;

    {
        let mut mgr = downloads.lock().await;
        mgr.finish(&id);
    }

    match res {
        Ok((saved_path, _sha)) => Ok(saved_path.to_string_lossy().to_string()),
        Err(err) => {
            crate::hub::emit_download_progress(
                &app,
                crate::hub::DownloadProgressEvent {
                    id,
                    filename,
                    downloaded_bytes: 0,
                    total_bytes: 0,
                    percent: 0.0,
                    phase: "error".to_string(),
                    saved_path: None,
                    sha256: None,
                    error: Some(err.clone()),
                },
            );
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn cancel_hub_download(
    downloads: tauri::State<'_, crate::hub::SharedDownloads>,
    id: String,
) -> Result<bool, String> {
    let mut mgr = downloads.lock().await;
    Ok(mgr.cancel(&id))
}

#[tauri::command]
pub async fn check_llama_runtime_release(
    state: tauri::State<'_, SharedState>,
    backend: String,
) -> Result<crate::runtime_hub::RuntimeReleaseInfo, String> {
    if state.lock().await.config.offline_mode {
        return Err(
            crate::i18n::pick(
                "[OFFLINE_MODE] オフラインロック中は最新ランタイム確認を実行できません。",
                "[OFFLINE_MODE] Offline Lock is on, so the latest runtime can't be checked.",
            )
            .to_string(),
        );
    }
    crate::runtime_hub::fetch_latest_llama_cpp_release(
        crate::runtime_hub::LLAMA_CPP_LATEST_RELEASE_API,
        &backend,
    )
    .await
}

#[tauri::command]
pub async fn install_llama_runtime(
    app: tauri::AppHandle,
    state: tauri::State<'_, SharedState>,
    downloads: tauri::State<'_, crate::hub::SharedDownloads>,
    backend: String,
) -> Result<crate::runtime_hub::RuntimeInstallResult, String> {
    if state.lock().await.config.offline_mode {
        return Err(
            crate::i18n::pick(
                "[OFFLINE_MODE] オフラインロック中はランタイム自動導入を実行できません。",
                "[OFFLINE_MODE] Offline Lock is on, so the runtime can't be installed.",
            )
            .to_string(),
        );
    }
    let dl_id = crate::runtime_hub::RUNTIME_DOWNLOAD_ID.to_string();
    let cancel_rx = {
        let mut mgr = downloads.lock().await;
        mgr.register(&dl_id)?
    };

    let runtime_root = app
        .path()
        .app_data_dir()
        .map(|d| d.join("runtime").join("llama-cpp"))
        .unwrap_or_else(|_| std::env::temp_dir().join("noahs-ark-runtime"));

    let app_clone = app.clone();
    let res = crate::runtime_hub::install_llama_runtime_from_api(
        crate::runtime_hub::LLAMA_CPP_LATEST_RELEASE_API,
        &backend,
        &runtime_root,
        cancel_rx,
        move |ev| crate::hub::emit_download_progress(&app_clone, ev),
    )
    .await;

    {
        let mut mgr = downloads.lock().await;
        mgr.finish(&dl_id);
    }

    match res {
        Ok(installed) => Ok(installed),
        Err(err) => {
            crate::hub::emit_download_progress(
                &app,
                crate::hub::DownloadProgressEvent {
                    id: dl_id,
                    filename: format!("llama.cpp ({})", backend),
                    downloaded_bytes: 0,
                    total_bytes: 0,
                    percent: 0.0,
                    phase: "error".to_string(),
                    saved_path: None,
                    sha256: None,
                    error: Some(err.clone()),
                },
            );
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn update_mcp_servers(
    state: tauri::State<'_, SharedState>,
    servers: Vec<crate::config::McpServerConfig>,
) -> Result<AppConfig, String> {
    let mut guard = state.lock().await;
    guard.set_mcp_servers(servers)
}

/// Start an MCP server only after the user allowed this exact launch in the approval window.
/// The approval is remembered by fingerprint, so it is asked again when the command,
/// arguments or environment change. Under `Off` nothing is asked: the launch is refused later.
async fn ensure_mcp_launch_approved(
    app: &tauri::AppHandle,
    state: &tauri::State<'_, SharedState>,
    srv: &crate::config::McpServerConfig,
    permission: PermissionLevel,
) -> Result<(), String> {
    if permission == PermissionLevel::Off {
        return Ok(());
    }
    let fingerprint = crate::mcp::mcp_launch_fingerprint(srv);
    if state
        .lock()
        .await
        .config
        .mcp_approved_launches
        .contains(&fingerprint)
    {
        return Ok(());
    }
    if !crate::native_confirm::confirm_mcp_launch(app, srv).await {
        return Err(crate::i18n::tr_fmt!(
            "[USER_DENIED] MCP サーバー「{}」の起動を取り消しました。",
            "[USER_DENIED] The MCP server \"{}\" was not started.",
            srv.name
        ));
    }
    let mut guard = state.lock().await;
    let approved = &mut guard.config.mcp_approved_launches;
    if !approved.contains(&fingerprint) {
        approved.push(fingerprint);
        if approved.len() > crate::mcp::MAX_APPROVED_MCP_LAUNCHES {
            let excess = approved.len() - crate::mcp::MAX_APPROVED_MCP_LAUNCHES;
            approved.drain(..excess);
        }
        guard.persist_config();
    }
    Ok(())
}

#[tauri::command]
pub async fn mcp_list_tools(
    app: tauri::AppHandle,
    state: tauri::State<'_, SharedState>,
    server_id: String,
) -> Result<Vec<crate::mcp::McpToolInfo>, String> {
    let (srv, permission) = {
        let guard = state.lock().await;
        ensure_allowed_offline(guard.config.offline_mode, OfflineBlocked::Mcp)?;
        let found = guard
            .config
            .mcp_servers
            .iter()
            .find(|s| s.id == server_id)
            .cloned()
            .ok_or_else(|| format!("MCP server not found: {}", server_id))?;
        (found, guard.config.permission_level)
    };
    ensure_mcp_launch_approved(&app, &state, &srv, permission).await?;
    crate::mcp::list_mcp_server_tools(&srv, permission).await
}

#[tauri::command]
pub async fn mcp_call_tool(
    app: tauri::AppHandle,
    state: tauri::State<'_, SharedState>,
    server_id: String,
    tool_name: String,
    arguments: serde_json::Value,
) -> Result<String, String> {
    let (srv, permission) = {
        let guard = state.lock().await;
        ensure_allowed_offline(guard.config.offline_mode, OfflineBlocked::Mcp)?;
        let found = guard
            .config
            .mcp_servers
            .iter()
            .find(|s| s.id == server_id)
            .cloned()
            .ok_or_else(|| format!("MCP server not found: {}", server_id))?;
        (found, guard.config.permission_level)
    };
    ensure_mcp_launch_approved(&app, &state, &srv, permission).await?;
    crate::mcp::call_mcp_server_tool(&srv, &tool_name, arguments, permission).await
}

#[tauri::command]
pub async fn respond_command_approval(
    approvals: tauri::State<'_, crate::shell::SharedCommandApprovals>,
    request_id: String,
    approved: bool,
) -> Result<bool, String> {
    // The page may only decline. Approval comes from the approval window that the agent loop
    // opens for the same request (`stream::run_stream`), so an injected script cannot approve.
    if approved {
        return Err(
            "[APPROVAL_NATIVE_ONLY] Commands are approved in the approval window, not from the page."
                .to_string(),
        );
    }
    let mut guard = approvals.lock().await;
    Ok(guard.resolve(&request_id, false))
}

/// The answer from an approval window. Tauri passes the calling webview, so only the
/// approval window that holds this request's nonce can answer it (see `native_confirm`).
#[tauri::command]
pub fn approval_respond(
    window: tauri::WebviewWindow,
    nonce: String,
    approved: bool,
) -> Result<(), String> {
    crate::native_confirm::answer(window.label(), &nonce, approved).map_err(|e| e.message())
}

/// The main page reports where its composer is, so approval windows open right above it.
/// Placement only: this cannot answer an approval, and only the main window may call it.
#[tauri::command]
pub fn set_composer_anchor(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    left: f64,
    top: f64,
    width: f64,
) -> Result<(), String> {
    crate::native_confirm::set_composer_anchor(
        &app,
        window.label(),
        crate::native_confirm::ComposerAnchor { left, top, width },
    )
}

/// The approval page reports its content height so the window fits it, then is shown.
#[tauri::command]
pub fn approval_fit(window: tauri::WebviewWindow, nonce: String, height: f64) -> Result<(), String> {
    crate::native_confirm::fit_and_show(&window, &nonce, height).map_err(|e| e.message())
}

#[tauri::command]
pub async fn check_app_update(
    state: tauri::State<'_, SharedState>,
) -> Result<crate::updater::AppUpdateInfo, String> {
    if state.lock().await.config.offline_mode {
        return Err(
            crate::i18n::pick(
                "[OFFLINE_MODE] オフラインロック中は更新確認を実行できません。",
                "[OFFLINE_MODE] Offline Lock is on, so updates can't be checked.",
            )
            .to_string(),
        );
    }
    let current_exe = std::env::current_exe()
        .map_err(|e| format!("Failed to locate current executable: {}", e))?;
    let install_mode = crate::updater::detect_install_mode(&current_exe);
    crate::updater::check_latest_app_release(
        crate::updater::APP_LATEST_RELEASE_API,
        crate::updater::CURRENT_APP_VERSION,
        install_mode,
    )
    .await
}

#[tauri::command]
pub async fn install_app_update(
    app: tauri::AppHandle,
    state: tauri::State<'_, SharedState>,
    server_mgr: tauri::State<'_, SharedServer>,
    downloads: tauri::State<'_, crate::hub::SharedDownloads>,
) -> Result<crate::updater::AppUpdateInstallResult, String> {
    let (offline_mode, is_en) = {
        let guard = state.lock().await;
        (
            guard.config.offline_mode,
            guard.config.ui.language.eq_ignore_ascii_case("en"),
        )
    };
    if offline_mode {
        return Err(if is_en {
            "[OFFLINE_MODE] Cannot install app updates while Offline Lock is on.".to_string()
        } else {
            "[OFFLINE_MODE] オフラインロック中はアプリ更新を実行できません。".to_string()
        });
    }

    let emit_progress = |phase: &str, percent: f64, message: &str, error: Option<String>| {
        let _ = app.emit(
            crate::updater::APP_UPDATE_PROGRESS_EVENT_NAME,
            crate::updater::AppUpdateProgressEvent {
                phase: phase.to_string(),
                downloaded_bytes: 0,
                total_bytes: 0,
                percent,
                message: message.to_string(),
                error,
            },
        );
    };

    let dl_id = crate::updater::APP_UPDATE_DOWNLOAD_ID.to_string();
    {
        let mut mgr = downloads.lock().await;
        let _rx = mgr.register(&dl_id)?;
    }

    let run_result: Result<crate::updater::AppUpdateInstallResult, String> = async {
        emit_progress("checking", 0.0, "GitHub Releases", None);

        let current_exe = std::env::current_exe()
            .map_err(|e| format!("Failed to locate current executable: {}", e))?;
        let install_mode = crate::updater::detect_install_mode(&current_exe);

        let info = crate::updater::check_latest_app_release(
            crate::updater::APP_LATEST_RELEASE_API,
            crate::updater::CURRENT_APP_VERSION,
            install_mode,
        )
        .await?;

        if !info.update_available {
            return Err(format!(
                "Already on the latest version (v{}).",
                info.current_version
            ));
        }

        let asset_name = info
            .asset_name
            .clone()
            .ok_or_else(|| "No matching Windows x64 update asset found in this release.".to_string())?;
        let asset_url = info
            .asset_url
            .clone()
            .ok_or_else(|| "Update asset download URL is missing.".to_string())?;
        let expected_sha256 = info.asset_sha256.clone().ok_or_else(|| {
            "[SECURITY_BLOCKED] Release SHA256SUMS.txt / digest is missing; aborting unverified update."
                .to_string()
        })?;

        let updates_dir = app
            .path()
            .app_data_dir()
            .map_err(|e| format!("Failed to resolve AppData directory: {}", e))?
            .join("updates");

        let app_for_dl = app.clone();
        let (downloaded_path, verified_sha256) = crate::updater::download_and_verify_update_asset(
            &asset_url,
            &updates_dir,
            &asset_name,
            &expected_sha256,
            info.asset_size_bytes,
            move |ev| {
                let _ = app_for_dl.emit(crate::updater::APP_UPDATE_PROGRESS_EVENT_NAME, ev);
            },
        )
        .await?;

        // Portable 版は先に新 EXE を同一フォルダへ安全展開・PE 検証まで完了させてから DB を閉じる
        let staged_portable_exe = if install_mode == "portable" {
            let exe_dir = current_exe
                .parent()
                .ok_or_else(|| "Current executable missing parent directory.".to_string())?;
            let exe_name = current_exe
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or_else(|| "Invalid current executable filename.".to_string())?;
            let staged = exe_dir.join(format!("{}.update.new", exe_name));
            emit_progress("installing", 100.0, "Extracting executable", None);
            crate::updater::extract_portable_exe_from_zip(
                &downloaded_path,
                &["Noahs.exe", "llm-desktop.exe"],
                &staged,
            )?;
            Some(staged)
        } else {
            None
        };

        // 更新適用前に管理サーバーを停止し、SQLite WAL フラッシュ＋設定バックアップ＋ロック完全解放を実行
        emit_progress("backing_up", 100.0, "Backing up settings & database", None);
        {
            let mut mgr = server_mgr.lock().await;
            let _ = mgr.stop(Some(&app)).await;
        }
        let backup_path = {
            let mut guard = state.lock().await;
            guard.prepare_for_update_exit(&info.latest_tag)?
        };

        emit_progress("restarting", 100.0, &info.latest_tag, None);
        let launch_result: Result<(), String> = (|| {
            if install_mode == "nsis" {
                crate::updater::launch_nsis_updater(&downloaded_path)?;
            } else if let Some(ref staged) = staged_portable_exe {
                let backup_exe =
                    crate::updater::swap_portable_executable_atomically(&current_exe, staged)?;
                if let Err(relaunch_err) = crate::updater::relaunch_executable(&current_exe) {
                    if let Err(rb_err) =
                        crate::updater::rollback_portable_executable(&current_exe, &backup_exe)
                    {
                        return Err(format!("{} / [EXE_ROLLBACK_FAILED] {}", relaunch_err, rb_err));
                    }
                    return Err(relaunch_err);
                }
            }
            Ok(())
        })();

        // 起動に失敗したらプロセスは終了しないため、閉じた DB を必ず復旧してから失敗を返す
        if let Err(launch_err) = launch_result {
            let recovery = state.lock().await.reopen_db_after_failed_update();
            return Err(match recovery {
                Ok(()) => {
                    if is_en {
                        format!(
                            "{} (Your chats and settings are safe: the database was reopened and the app keeps running on the current version.)",
                            launch_err
                        )
                    } else {
                        format!(
                            "{}（データベースと実行ファイルを復旧しました。チャット履歴と設定は安全に保持され、現在のバージョンでそのまま動作します）",
                            launch_err
                        )
                    }
                }
                Err(db_err) => {
                    if is_en {
                        format!(
                            "{} / [DB_RECOVERY_FAILED] {} (Please restart the app now; changes made before restarting may not be saved.)",
                            launch_err, db_err
                        )
                    } else {
                        format!(
                            "{} / [DB_RECOVERY_FAILED] {}（直ちにアプリを再起動してください。再起動前の変更は保存されない可能性があります）",
                            launch_err, db_err
                        )
                    }
                }
            });
        }

        // UI へ正常応答を返した直後にプロセスをクリーン終了する
        let app_exit = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            app_exit.exit(0);
        });

        Ok(crate::updater::AppUpdateInstallResult {
            installed_version: info.latest_version,
            install_mode: install_mode.to_string(),
            backup_path: backup_path.map(|p| p.to_string_lossy().to_string()),
            sha256: verified_sha256,
            restarting: true,
        })
    }
    .await;

    {
        let mut mgr = downloads.lock().await;
        mgr.finish(&dl_id);
    }

    if let Err(ref err) = run_result {
        emit_progress("error", 0.0, "Update failed", Some(err.clone()));
    }

    run_result
}

#[cfg(test)]
mod save_image_tests {
    use super::{
        decode_png_body, ensure_allowed_offline, sanitize_image_file_name, write_file_atomically,
        OfflineBlocked, MAX_SAVED_IMAGE_BYTES, MAX_SAVED_IMAGE_BYTES_JSON, PNG_SIGNATURE,
    };
    use tauri::ipc::InvokeBody;

    #[test]
    fn png_body_must_be_a_png_within_the_size_limit() {
        let png = [PNG_SIGNATURE, b"rest"].concat();
        assert_eq!(decode_png_body(&InvokeBody::Raw(png.clone())).unwrap(), png);
        assert!(decode_png_body(&InvokeBody::Raw(b"GIF89a".to_vec())).is_err());
        assert!(decode_png_body(&InvokeBody::Raw(Vec::new())).is_err());
        let mut too_big = png.clone();
        too_big.resize(MAX_SAVED_IMAGE_BYTES + 1, 0);
        assert!(decode_png_body(&InvokeBody::Raw(too_big)).is_err());

        // JSON fallback: a number array of bytes only, with a smaller limit
        let as_json = |bytes: &[u8]| InvokeBody::Json(serde_json::json!(bytes));
        assert_eq!(decode_png_body(&as_json(&png)).unwrap(), png);
        assert!(decode_png_body(&as_json(b"GIF89a")).is_err());
        assert!(decode_png_body(&InvokeBody::Json(serde_json::json!([137, 80, 256]))).is_err());
        assert!(decode_png_body(&InvokeBody::Json(serde_json::json!([137, "P"]))).is_err());
        assert!(decode_png_body(&InvokeBody::Json(serde_json::json!({"data": [137]}))).is_err());
        let huge = serde_json::Value::Array(vec![serde_json::json!(0); MAX_SAVED_IMAGE_BYTES_JSON + 1]);
        assert!(decode_png_body(&InvokeBody::Json(huge)).is_err());
    }

    #[test]
    fn atomic_write_replaces_the_file_and_leaves_no_temp_file() {
        let dir = std::env::temp_dir().join(format!("noahs_ark_save_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("image.png");
        std::fs::write(&target, b"old").unwrap();
        write_file_atomically(&target, b"new").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);

        // A failed write keeps the existing file untouched
        let missing = dir.join("no-such-folder").join("image.png");
        assert!(write_file_atomically(&missing, b"x").is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn offline_lock_blocks_the_browser_and_mcp() {
        for what in [OfflineBlocked::ExternalBrowser, OfflineBlocked::Mcp] {
            assert!(ensure_allowed_offline(false, what).is_ok());
            assert!(ensure_allowed_offline(true, what).unwrap_err().starts_with("[OFFLINE_MODE]"));
        }
    }

    #[test]
    fn keeps_the_attachment_name_with_a_png_extension() {
        assert_eq!(sanitize_image_file_name("screenshot.png"), "screenshot.png");
        assert_eq!(sanitize_image_file_name("chart"), "chart.png");
        // Percent-encoded Japanese from encodeURIComponent.
        assert_eq!(
            sanitize_image_file_name("%E5%86%99%E7%9C%9F.png"),
            "写真.png"
        );
    }

    #[test]
    fn strips_path_separators_and_reserved_characters() {
        assert_eq!(sanitize_image_file_name("..%2F..%2Fevil.png"), "evil.png");
        assert_eq!(sanitize_image_file_name("C:%5Ctemp%5Ca*b?.png"), "Ctempab.png");
        assert_eq!(sanitize_image_file_name("a%0Ab"), "ab.png");
    }

    #[test]
    fn falls_back_to_image_png() {
        assert_eq!(sanitize_image_file_name(""), "image.png");
        assert_eq!(sanitize_image_file_name("..."), "image.png");
        assert_eq!(sanitize_image_file_name("%ZZ"), "%ZZ.png");
    }
}
