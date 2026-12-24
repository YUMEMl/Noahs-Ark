mod compare;
mod discovery;
mod filters;
mod payload;
mod sse;
#[cfg(test)]
mod tests;

pub use compare::stream_compare_slot;
pub use discovery::{
    discover_local_servers, fetch_models, probe_server_props, probe_server_props_ctx,
    test_connection, ServerPropsInfo,
};
pub use filters::{
    strip_raw_tool_call_tags, strip_think_blocks_for_history, ProgressTracker,
    MIN_PROGRESS_REASONING_CHARS,
};
pub use payload::should_fallback_without_tools;
pub use sse::{SseDelta, SseLineParser, StreamOutcome};

use filters::{split_visible_answer, ToolCallStreamFilter};
use payload::{
    apply_model_params_to_payload, build_conversation_messages, disable_thinking_in_payload,
    should_retry_without_thinking,
};
#[cfg(test)]
use payload::{build_openai_message, default_image_only_prompt, DEFAULT_LOCAL_REPEAT_LAST_N};
use sse::{add_token_counts, build_metrics, truncate_chars, MAX_ERROR_BODY_CHARS};
use crate::config::{
    ChatMessage, FileCheckpoint, ModelParams, PermissionLevel, StreamEvent, ToolCallRecord,
};
#[cfg(test)]
use crate::config::ImageAttachment;
use crate::shell::{
    classify_command_risk_with_extra, CommandApprovalRequest, CommandRisk, SharedCommandApprovals,
    COMMAND_APPROVAL_EVENT_NAME,
};
use crate::tools::{
    build_openai_tool_schemas, dispatch_agent_tool_detailed_with_approval,
    format_web_results_for_prompt, parse_update_plan_args_localized, search_web_ddg,
    summarize_tool_activity_localized,
};
use futures::StreamExt;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;
use tauri::{Emitter, Manager};
use tokio::sync::oneshot;

const MAX_AGENT_STEPS: usize = 8;

/// フロントエンドが購読するイベント名
pub const STREAM_EVENT_NAME: &str = "llm:stream";
pub const COMPARE_STREAM_EVENT_NAME: &str = "llm:compare-stream";

/// 高速トークン生成時（100+ tok/s）の IPC・React 再描画負荷を抑えるための SSE イベント統合器
///
/// - 初回トークン（TTFT）と非デルタイベント（Done / Error / ToolActivity 等）は遅延ゼロで即送信
/// - 連続する同一種別の Chunk / Reasoning デルタを最大 32ms（約 30fps）または 512 バイト単位で統合
pub(crate) struct StreamEventCoalescer<F: FnMut(StreamEvent)> {
    emit: F,
    min_interval: std::time::Duration,
    max_buffer_bytes: usize,
    pending: Option<StreamEvent>,
    last_emit: Option<Instant>,
}

impl<F: FnMut(StreamEvent)> StreamEventCoalescer<F> {
    pub(crate) fn new(emit: F, min_interval: std::time::Duration, max_buffer_bytes: usize) -> Self {
        Self {
            emit,
            min_interval,
            max_buffer_bytes: max_buffer_bytes.max(1),
            pending: None,
            last_emit: None,
        }
    }

    pub(crate) fn push(&mut self, ev: StreamEvent) {
        let now = Instant::now();
        match ev {
            StreamEvent::Chunk {
                session_id,
                message_id,
                delta,
            } => {
                if let Some(StreamEvent::Chunk {
                    session_id: ref ps,
                    message_id: ref pm,
                    delta: ref mut pd,
                }) = self.pending
                {
                    if *ps == session_id && *pm == message_id {
                        pd.push_str(&delta);
                        let should_flush = pd.len() >= self.max_buffer_bytes
                            || self
                                .last_emit
                                .is_none_or(|t| now.duration_since(t) >= self.min_interval);
                        if should_flush {
                            self.flush_at(now);
                        }
                        return;
                    }
                }
                self.flush_at(now);
                let immediate = self.last_emit.is_none()
                    || delta.len() >= self.max_buffer_bytes
                    || self
                        .last_emit
                        .is_some_and(|t| now.duration_since(t) >= self.min_interval);
                let item = StreamEvent::Chunk {
                    session_id,
                    message_id,
                    delta,
                };
                if immediate {
                    (self.emit)(item);
                    self.last_emit = Some(now);
                } else {
                    self.pending = Some(item);
                }
            }
            StreamEvent::Reasoning {
                session_id,
                message_id,
                delta,
            } => {
                if let Some(StreamEvent::Reasoning {
                    session_id: ref ps,
                    message_id: ref pm,
                    delta: ref mut pd,
                }) = self.pending
                {
                    if *ps == session_id && *pm == message_id {
                        pd.push_str(&delta);
                        let should_flush = pd.len() >= self.max_buffer_bytes
                            || self
                                .last_emit
                                .is_none_or(|t| now.duration_since(t) >= self.min_interval);
                        if should_flush {
                            self.flush_at(now);
                        }
                        return;
                    }
                }
                self.flush_at(now);
                let immediate = self.last_emit.is_none()
                    || delta.len() >= self.max_buffer_bytes
                    || self
                        .last_emit
                        .is_some_and(|t| now.duration_since(t) >= self.min_interval);
                let item = StreamEvent::Reasoning {
                    session_id,
                    message_id,
                    delta,
                };
                if immediate {
                    (self.emit)(item);
                    self.last_emit = Some(now);
                } else {
                    self.pending = Some(item);
                }
            }
            other => {
                self.flush_at(now);
                (self.emit)(other);
                self.last_emit = Some(now);
            }
        }
    }

    pub(crate) fn flush(&mut self) {
        self.flush_at(Instant::now());
    }

    /// 次のトークン到着が途切れた場合でも、最小間隔を超えた保留中デルタを遅延なく排出する
    pub(crate) fn flush_if_expired(&mut self, now: Instant) {
        if self.pending.is_some()
            && self
                .last_emit
                .is_none_or(|t| now.duration_since(t) >= self.min_interval)
        {
            self.flush_at(now);
        }
    }

    fn flush_at(&mut self, now: Instant) {
        if let Some(ev) = self.pending.take() {
            (self.emit)(ev);
            self.last_emit = Some(now);
        }
    }
}

impl<F: FnMut(StreamEvent)> Drop for StreamEventCoalescer<F> {
    fn drop(&mut self) {
        self.flush();
    }
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// 通常チャット＋エージェント Tool Calling ループ＋オプトイン Web 検索対応 SSE ストリーミング
#[allow(clippy::too_many_arguments)]
pub async fn stream_chat_completion(
    app: &tauri::AppHandle,
    client: &reqwest::Client,
    api_url: &str,
    api_key: &str,
    model: &str,
    system_prompt: &str,
    history: &[ChatMessage],
    last_user_query: &str,
    params: &ModelParams,
    effective_ctx_size: u32,
    agent_mode: bool,
    web_search_enabled: bool,
    workspace_dir: &str,
    permission_level: PermissionLevel,
    extra_readonly_prefixes: &[String],
    rag_source_count: usize,
    ui_language: &str,
    session_id: &str,
    message_id: &str,
    abort_rx: oneshot::Receiver<()>,
) -> StreamOutcome {
    let approvals = app
        .try_state::<SharedCommandApprovals>()
        .map(|s| Arc::clone(s.inner()));
    let app_for_approval = app.clone();
    let approvals_for_dialog = approvals.clone();
    let app_for_stream = app.clone();
    let flush_interval = std::time::Duration::from_millis(32);
    let coalescer = Arc::new(std::sync::Mutex::new(StreamEventCoalescer::new(
        move |ev| {
            let _ = app_for_stream.emit(STREAM_EVENT_NAME, &ev);
        },
        flush_interval,
        512,
    )));
    let coalescer_for_tick = Arc::clone(&coalescer);
    let _ticker_guard = AbortOnDrop(tokio::spawn(async move {
        let mut ticker = tokio::time::interval(flush_interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            ticker.tick().await;
            if let Ok(mut guard) = coalescer_for_tick.lock() {
                guard.flush_if_expired(Instant::now());
            }
        }
    }));
    let outcome = stream_chat_completion_with_sink_and_approval_localized(
        |ev| {
            if let Ok(mut guard) = coalescer.lock() {
                guard.push(ev);
            }
        },
        approvals,
        move |req: CommandApprovalRequest| {
            // The card in the page only shows what is being asked. The decision comes from the
            // approval window, so a script in the page cannot approve a command for the agent.
            let _ = app_for_approval.emit(COMMAND_APPROVAL_EVENT_NAME, &req);
            let app_for_dialog = app_for_approval.clone();
            let broker = approvals_for_dialog.clone();
            tauri::async_runtime::spawn(async move {
                let ask = crate::native_confirm::confirm_shell_command(
                    &app_for_dialog,
                    &req.command,
                    req.cwd.as_deref(),
                    req.risk,
                );
                // When the request ends some other way (declined on the card, timed out,
                // generation stopped), stop asking: dropping `ask` closes the window.
                let ended_elsewhere = async {
                    loop {
                        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                        match &broker {
                            Some(b) if b.lock().await.is_pending(&req.request_id) => {}
                            _ => break,
                        }
                    }
                };
                let answer = tokio::select! {
                    ok = ask => Some(ok),
                    _ = ended_elsewhere => None,
                };
                if let (Some(ok), Some(broker)) = (answer, broker) {
                    broker.lock().await.resolve(&req.request_id, ok);
                }
                let _ = app_for_dialog.emit(
                    crate::shell::COMMAND_APPROVAL_RESOLVED_EVENT_NAME,
                    &req.request_id,
                );
            });
        },
        client,
        api_url,
        api_key,
        model,
        system_prompt,
        history,
        last_user_query,
        params,
        effective_ctx_size,
        agent_mode,
        web_search_enabled,
        workspace_dir,
        permission_level,
        extra_readonly_prefixes,
        rag_source_count,
        ui_language,
        session_id,
        message_id,
        abort_rx,
    )
    .await;
    if let Ok(mut guard) = coalescer.lock() {
        guard.flush();
    }
    outcome
}

/// イベントシンク抽象化付き SSE ストリーミング本体（実 TCP 切断テストからも直接検証可能）
#[allow(clippy::too_many_arguments)]
pub async fn stream_chat_completion_with_sink<F>(
    emit_event: F,
    client: &reqwest::Client,
    api_url: &str,
    api_key: &str,
    model: &str,
    system_prompt: &str,
    history: &[ChatMessage],
    last_user_query: &str,
    params: &ModelParams,
    effective_ctx_size: u32,
    agent_mode: bool,
    web_search_enabled: bool,
    workspace_dir: &str,
    permission_level: PermissionLevel,
    extra_readonly_prefixes: &[String],
    rag_source_count: usize,
    session_id: &str,
    message_id: &str,
    abort_rx: oneshot::Receiver<()>,
) -> StreamOutcome
where
    F: Fn(StreamEvent),
{
    stream_chat_completion_with_sink_and_approval(
        emit_event,
        None,
        |_| {},
        client,
        api_url,
        api_key,
        model,
        system_prompt,
        history,
        last_user_query,
        params,
        effective_ctx_size,
        agent_mode,
        web_search_enabled,
        workspace_dir,
        permission_level,
        extra_readonly_prefixes,
        rag_source_count,
        session_id,
        message_id,
        abort_rx,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn stream_chat_completion_with_sink_and_approval<F, A>(
    emit_event: F,
    approval_broker: Option<SharedCommandApprovals>,
    emit_approval: A,
    client: &reqwest::Client,
    api_url: &str,
    api_key: &str,
    model: &str,
    system_prompt: &str,
    history: &[ChatMessage],
    last_user_query: &str,
    params: &ModelParams,
    effective_ctx_size: u32,
    agent_mode: bool,
    web_search_enabled: bool,
    workspace_dir: &str,
    permission_level: PermissionLevel,
    extra_readonly_prefixes: &[String],
    rag_source_count: usize,
    session_id: &str,
    message_id: &str,
    abort_rx: oneshot::Receiver<()>,
) -> StreamOutcome
where
    F: Fn(StreamEvent),
    A: Fn(CommandApprovalRequest),
{
    stream_chat_completion_with_sink_and_approval_localized(
        emit_event,
        approval_broker,
        emit_approval,
        client,
        api_url,
        api_key,
        model,
        system_prompt,
        history,
        last_user_query,
        params,
        effective_ctx_size,
        agent_mode,
        web_search_enabled,
        workspace_dir,
        permission_level,
        extra_readonly_prefixes,
        rag_source_count,
        "ja",
        session_id,
        message_id,
        abort_rx,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn stream_chat_completion_with_sink_and_approval_localized<F, A>(
    emit_event: F,
    approval_broker: Option<SharedCommandApprovals>,
    emit_approval: A,
    client: &reqwest::Client,
    api_url: &str,
    api_key: &str,
    model: &str,
    system_prompt: &str,
    history: &[ChatMessage],
    last_user_query: &str,
    params: &ModelParams,
    effective_ctx_size: u32,
    agent_mode: bool,
    web_search_enabled: bool,
    workspace_dir: &str,
    permission_level: PermissionLevel,
    extra_readonly_prefixes: &[String],
    rag_source_count: usize,
    ui_language: &str,
    session_id: &str,
    message_id: &str,
    mut abort_rx: oneshot::Receiver<()>,
) -> StreamOutcome
where
    F: Fn(StreamEvent),
    A: Fn(CommandApprovalRequest),
{
    let is_en = ui_language.trim().eq_ignore_ascii_case("en");
    let started_at = Instant::now();
    let url = crate::config::build_openai_endpoint(api_url, "chat/completions");
    let include_local_extensions = crate::config::is_local_llm_endpoint(api_url);

    let mut content_acc = String::new();
    let mut reasoning_acc = String::new();
    let mut tool_records: Vec<ToolCallRecord> = Vec::new();
    let mut file_checkpoints: Vec<FileCheckpoint> = Vec::new();
    let mut tracker = ProgressTracker::new_with_lang(rag_source_count, ui_language);
    let mut ttft_ms: Option<u64> = None;
    let mut prompt_tokens: Option<u32> = None;
    let mut completion_tokens: Option<u32> = None;
    let mut server_tps: Option<f64> = None;
    let mut cached_tokens: Option<u32> = None;
    let mut thinking_started_at: Option<Instant> = None;
    let mut thinking_ended_at: Option<Instant> = None;

    let emit_plan = |tracker: &ProgressTracker| {
        if let Some(progress) = tracker.snapshot() {
            emit_event(StreamEvent::PlanUpdate {
                session_id: session_id.to_string(),
                message_id: message_id.to_string(),
                progress,
            });
        }
    };
    emit_plan(&tracker);

    // 非エージェントモードで Web 検索トグルが ON の場合、事前に検索して System Prompt へ注入
    let mut effective_system = system_prompt.to_string();
    if web_search_enabled && !agent_mode && !last_user_query.trim().is_empty() {
        let web_step_idx = tracker.start_auto_step(
            summarize_tool_activity_localized(
                "web_search",
                &serde_json::json!({ "query": last_user_query }),
                ui_language,
            ),
            if is_en {
                "Searching the web for up-to-date information...".to_string()
            } else {
                "Web 検索で最新情報を収集中...".to_string()
            },
        );
        emit_plan(&tracker);
        let search_res = tokio::select! {
            _ = &mut abort_rx => {
                return StreamOutcome {
                    content: content_acc,
                    reasoning: reasoning_acc,
                    metrics: None,
                    tool_calls: tool_records,
                    file_checkpoints,
                    task_progress: tracker.into_option(),
                    terminal_event: StreamEvent::Aborted {
                        session_id: session_id.to_string(),
                        message_id: message_id.to_string(),
                    },
                };
            }
            res = search_web_ddg(client, last_user_query, 5) => res,
        };
        let web_ok = search_res.is_ok();
        let record = match search_res {
            Ok(hits) => {
                let formatted = format_web_results_for_prompt(&hits);
                if !formatted.is_empty() {
                    if !effective_system.trim().is_empty() {
                        effective_system.push_str("\n\n");
                    }
                    effective_system.push_str(&formatted);
                }
                ToolCallRecord::simple(
                    format!("web-{}", uuid::Uuid::new_v4()),
                    "web_search".to_string(),
                    serde_json::json!({ "query": last_user_query }).to_string(),
                    if hits.is_empty() {
                        if is_en {
                            "No search results found".to_string()
                        } else {
                            "検索結果なし".to_string()
                        }
                    } else {
                        hits.iter()
                            .map(|h| format!("- {} ({})", h.title, h.url))
                            .collect::<Vec<_>>()
                            .join("\n")
                    },
                    true,
                )
            }
            Err(err) => ToolCallRecord::simple(
                format!("web-{}", uuid::Uuid::new_v4()),
                "web_search".to_string(),
                serde_json::json!({ "query": last_user_query }).to_string(),
                err,
                false,
            ),
        };
        tracker.finish_auto_step(web_step_idx, web_ok);
        emit_plan(&tracker);
        emit_event(StreamEvent::ToolActivity {
            session_id: session_id.to_string(),
            message_id: message_id.to_string(),
            record: record.clone(),
        });
        tool_records.push(record);
    }

    // 会話メッセージ列を JSON Value として構築（マルチステップ Tool Calling で role: "tool" を追記可能にする）
    let mut conversation = build_conversation_messages(&effective_system, history, ui_language);

    let grammar = params
        .grammar
        .as_deref()
        .map(str::trim)
        .filter(|g| !g.is_empty());

    let has_json_schema = params
        .response_format_json_schema
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);

    // GBNF grammar / JSON Schema 明示時は llama-server の grammar+tools 競合 (HTTP 400) を防ぐため tools を付与しない
    let tools_schema = if agent_mode && grammar.is_none() && !has_json_schema {
        build_openai_tool_schemas(
            !workspace_dir.trim().is_empty(),
            permission_level,
            web_search_enabled,
        )
    } else {
        Vec::new()
    };

    let mut finish_reason: Option<String> = None;
    let mut tools_disabled_fallback = false;
    let mut wrapup_injected = false;
    let mut empty_tool_tag_fallback_used = false;
    let mut thinking_off_retry_used = false;
    // 作り直し前の試行が使ったトークン数（prompt, completion, cached）。メトリクスの所要時間は両方の試行を含むため合算する
    let mut retried_usage: (Option<u32>, Option<u32>, Option<u32>) = (None, None, None);
    let mut failed_tool_sigs: std::collections::HashMap<(String, String), usize> =
        std::collections::HashMap::new();
    let mut repeated_fail_total: usize = 0;
    let mut max_steps = if agent_mode && !tools_schema.is_empty() {
        MAX_AGENT_STEPS
    } else {
        1
    };

    let mut step = 0usize;
    while step < max_steps {
        let allow_tools_this_step =
            !tools_disabled_fallback && !tools_schema.is_empty() && (step + 1 < max_steps);
        if (step > 0 || empty_tool_tag_fallback_used) && !allow_tools_this_step && !wrapup_injected
        {
            wrapup_injected = true;
            conversation.push(serde_json::json!({
                "role": "system",
                "content": "Tool calling is now disabled for this final step. Do NOT emit `<tool_call>` tags or function JSON. Give a concise final answer directly to the user based on the results gathered so far."
            }));
        }
        let mut payload = serde_json::json!({
            "model": model,
            "messages": conversation,
            "stream": true,
            "stream_options": { "include_usage": true },
            "temperature": params.temperature,
            "top_p": params.top_p,
        });
        if let Some(obj) = payload.as_object_mut() {
            apply_model_params_to_payload(obj, params, grammar, include_local_extensions);
            if thinking_off_retry_used {
                disable_thinking_in_payload(obj);
            }
            if allow_tools_this_step {
                obj.insert("tools".to_string(), serde_json::json!(tools_schema));
                obj.insert("tool_choice".to_string(), serde_json::json!("auto"));
            }
        }

        let mut req = client.post(&url).json(&payload);
        if crate::config::should_attach_bearer_auth(api_url, api_key) {
            req = req.bearer_auth(api_key.trim());
        }

        let response = tokio::select! {
            _ = &mut abort_rx => {
                return StreamOutcome {
                    content: content_acc,
                    reasoning: reasoning_acc,
                    metrics: None,
                    tool_calls: tool_records,
                    file_checkpoints,
                    task_progress: tracker.into_option(),
                    terminal_event: StreamEvent::Aborted {
                        session_id: session_id.to_string(),
                        message_id: message_id.to_string(),
                    },
                };
            }
            res = req.send() => {
                match res {
                    Ok(r) => r,
                    Err(e) => {
                        return StreamOutcome {
                            content: content_acc,
                            reasoning: reasoning_acc,
                            metrics: None,
                            tool_calls: tool_records,
                            file_checkpoints,
                            task_progress: tracker.into_option(),
                            terminal_event: StreamEvent::Error {
                                session_id: session_id.to_string(),
                                message_id: message_id.to_string(),
                                message: format!("Connection error: {}", e),
                            },
                        };
                    }
                }
            }
        };

        if !response.status().is_success() {
            let status = response.status().as_u16();
            let body = truncate_chars(
                &response.text().await.unwrap_or_default(),
                MAX_ERROR_BODY_CHARS,
            );
            // llama-server (--jinja 未指定) 等で tools 送信が拒否された場合、通常応答へ自動フォールバック
            if allow_tools_this_step
                && step == 0
                && !tools_disabled_fallback
                && should_fallback_without_tools(status, &body)
            {
                tools_disabled_fallback = true;
                let record = ToolCallRecord::simple(
                    format!("fallback-{}", uuid::Uuid::new_v4()),
                    "agent_fallback".to_string(),
                    "{}".to_string(),
                    format!(
                        "サーバーが tools 呼び出しを拒否 (HTTP {}) したため、ツールなしで自動再試行します（llama-server 利用時は --jinja オプションが必要です）。",
                        status
                    ),
                    false,
                );
                emit_event(StreamEvent::ToolActivity {
                    session_id: session_id.to_string(),
                    message_id: message_id.to_string(),
                    record: record.clone(),
                });
                tool_records.push(record);
                step += 1;
                continue;
            }
            return StreamOutcome {
                content: strip_raw_tool_call_tags(&content_acc),
                reasoning: reasoning_acc,
                metrics: None,
                tool_calls: tool_records,
                file_checkpoints,
                task_progress: tracker.into_option(),
                terminal_event: StreamEvent::Error {
                    session_id: session_id.to_string(),
                    message_id: message_id.to_string(),
                    message: format!("API error ({}): {}", status, body),
                },
            };
        }

        let mut stream = response.bytes_stream();
        let mut parser = SseLineParser::new();
        let mut tool_tag_filter = ToolCallStreamFilter::new();
        let mut received_done = false;
        // 前のリクエストの終了理由が残っていると、このリクエストの途中切断を検知できない
        finish_reason = None;
        let mut step_content = String::new();
        let reasoning_len_before_step = reasoning_acc.len();
        let mut step_reasoning_notified = false;
        let mut step_answer_notified = false;
        let mut pending_tools: BTreeMap<usize, (String, String, String)> = BTreeMap::new();

        loop {
            tokio::select! {
                _ = &mut abort_rx => {
                    let thinking_ms = thinking_started_at.map(|s| {
                        thinking_ended_at
                            .unwrap_or_else(Instant::now)
                            .saturating_duration_since(s)
                            .as_millis() as u64
                    });
                    let metrics = if !content_acc.is_empty() || !reasoning_acc.is_empty() {
                        Some(build_metrics(
                            started_at,
                            ttft_ms,
                            add_token_counts(retried_usage.0, prompt_tokens),
                            add_token_counts(retried_usage.1, completion_tokens),
                            server_tps,
                            thinking_ms,
                            add_token_counts(retried_usage.2, cached_tokens),
                        ))
                    } else {
                        None
                    };
                    return StreamOutcome {
                        content: strip_raw_tool_call_tags(&content_acc),
                        reasoning: reasoning_acc,
                        metrics,
                        tool_calls: tool_records,
                        file_checkpoints,
                        task_progress: tracker.into_option(),
                        terminal_event: StreamEvent::Aborted {
                            session_id: session_id.to_string(),
                            message_id: message_id.to_string(),
                        },
                    };
                }
                next = stream.next() => {
                    match next {
                        Some(Ok(bytes)) => {
                            for delta in parser.push_bytes(&bytes) {
                                match delta {
                                    SseDelta::Content(text) => {
                                        if ttft_ms.is_none() {
                                            ttft_ms = Some(started_at.elapsed().as_millis() as u64);
                                        }
                                        if thinking_started_at.is_some() && thinking_ended_at.is_none() {
                                            thinking_ended_at = Some(Instant::now());
                                        }
                                        let visible = tool_tag_filter.push(&text);
                                        if !visible.is_empty() {
                                            if !step_answer_notified {
                                                step_answer_notified = true;
                                                if tracker.start_answer_if_active().is_some() {
                                                    emit_plan(&tracker);
                                                }
                                            }
                                            step_content.push_str(&visible);
                                            content_acc.push_str(&visible);
                                            emit_event(StreamEvent::Chunk {
                                                session_id: session_id.to_string(),
                                                message_id: message_id.to_string(),
                                                delta: visible,
                                            });
                                        }
                                    }
                                    SseDelta::Reasoning(text) => {
                                        if ttft_ms.is_none() {
                                            ttft_ms = Some(started_at.elapsed().as_millis() as u64);
                                        }
                                        if thinking_started_at.is_none() {
                                            thinking_started_at = Some(Instant::now());
                                        }
                                        reasoning_acc.push_str(&text);
                                        // 本格推論（300文字以上）のみ進捗カードへ推論フェーズを表示（単純 1 問 1 答の短思考では出さない）
                                        if !step_reasoning_notified
                                            && reasoning_acc.chars().count() >= MIN_PROGRESS_REASONING_CHARS
                                        {
                                            step_reasoning_notified = true;
                                            if tracker.start_auto_step(
                                                if is_en {
                                                    "Analyze & plan approach".to_string()
                                                } else {
                                                    "推論・方針を整理".to_string()
                                                },
                                                if is_en {
                                                    "Reasoning through the problem...".to_string()
                                                } else {
                                                    "思考プロセスを推論中...".to_string()
                                                },
                                            ).is_some() {
                                                emit_plan(&tracker);
                                            }
                                        }
                                        emit_event(StreamEvent::Reasoning {
                                            session_id: session_id.to_string(),
                                            message_id: message_id.to_string(),
                                            delta: text,
                                        });
                                    }
                                    SseDelta::ToolCallChunk { index, id, name, arguments_delta } => {
                                        if thinking_started_at.is_some() && thinking_ended_at.is_none() {
                                            thinking_ended_at = Some(Instant::now());
                                        }
                                        if pending_tools.len() < 16 || pending_tools.contains_key(&index) {
                                            let entry = pending_tools.entry(index).or_insert_with(|| {
                                                (format!("call_{}", index), String::new(), String::new())
                                            });
                                            if let Some(i) = id { if !i.is_empty() { entry.0 = i; } }
                                            if let Some(n) = name { entry.1.push_str(&n); }
                                            if let Some(a) = arguments_delta {
                                                if entry.2.len() + a.len() <= 64 * 1024 {
                                                    entry.2.push_str(&a);
                                                }
                                            }
                                        }
                                    }
                                    SseDelta::FinishReason(reason) => {
                                        finish_reason = Some(reason);
                                    }
                                    SseDelta::Usage { prompt_tokens: pt, completion_tokens: ct, tokens_per_second: tps, cached_tokens: cached } => {
                                        if pt.is_some() { prompt_tokens = pt; }
                                        if ct.is_some() { completion_tokens = ct; }
                                        if tps.is_some() { server_tps = tps; }
                                        if cached.is_some() { cached_tokens = cached; }
                                    }
                                    SseDelta::Done => {
                                        received_done = true;
                                    }
                                }
                            }
                            if received_done {
                                break;
                            }
                        }
                        Some(Err(e)) => {
                            return StreamOutcome {
                                content: content_acc,
                                reasoning: reasoning_acc,
                                metrics: None,
                                tool_calls: tool_records,
                                file_checkpoints,
                                task_progress: tracker.into_option(),
                                terminal_event: StreamEvent::Error {
                                    session_id: session_id.to_string(),
                                    message_id: message_id.to_string(),
                                    message: format!("Stream read error: {}", e),
                                },
                            };
                        }
                        None => {
                            for delta in parser.finish() {
                                match delta {
                                    SseDelta::Content(text) => {
                                        if ttft_ms.is_none() {
                                            ttft_ms = Some(started_at.elapsed().as_millis() as u64);
                                        }
                                        if thinking_started_at.is_some() && thinking_ended_at.is_none() {
                                            thinking_ended_at = Some(Instant::now());
                                        }
                                        let visible = tool_tag_filter.push(&text);
                                        if !visible.is_empty() {
                                            step_content.push_str(&visible);
                                            content_acc.push_str(&visible);
                                            emit_event(StreamEvent::Chunk {
                                                session_id: session_id.to_string(),
                                                message_id: message_id.to_string(),
                                                delta: visible,
                                            });
                                        }
                                    }
                                    SseDelta::Reasoning(text) => {
                                        if ttft_ms.is_none() {
                                            ttft_ms = Some(started_at.elapsed().as_millis() as u64);
                                        }
                                        if thinking_started_at.is_none() {
                                            thinking_started_at = Some(Instant::now());
                                        }
                                        reasoning_acc.push_str(&text);
                                        emit_event(StreamEvent::Reasoning {
                                            session_id: session_id.to_string(),
                                            message_id: message_id.to_string(),
                                            delta: text,
                                        });
                                    }
                                    SseDelta::ToolCallChunk { index, id, name, arguments_delta } => {
                                        if thinking_started_at.is_some() && thinking_ended_at.is_none() {
                                            thinking_ended_at = Some(Instant::now());
                                        }
                                        if pending_tools.len() < 16 || pending_tools.contains_key(&index) {
                                            let entry = pending_tools.entry(index).or_insert_with(|| {
                                                (format!("call_{}", index), String::new(), String::new())
                                            });
                                            if let Some(i) = id { if !i.is_empty() { entry.0 = i; } }
                                            if let Some(n) = name { entry.1.push_str(&n); }
                                            if let Some(a) = arguments_delta {
                                                if entry.2.len() + a.len() <= 64 * 1024 {
                                                    entry.2.push_str(&a);
                                                }
                                            }
                                        }
                                    }
                                    SseDelta::FinishReason(reason) => {
                                        finish_reason = Some(reason);
                                    }
                                    SseDelta::Usage { prompt_tokens: pt, completion_tokens: ct, tokens_per_second: tps, cached_tokens: cached } => {
                                        if pt.is_some() { prompt_tokens = pt; }
                                        if ct.is_some() { completion_tokens = ct; }
                                        if tps.is_some() { server_tps = tps; }
                                        if cached.is_some() { cached_tokens = cached; }
                                    }
                                    SseDelta::Done => {
                                        received_done = true;
                                    }
                                }
                            }
                            // サーバー突然死（`[DONE]` も `finish_reason` も `tool_calls` も届かずソケットが閉じた場合）を検知し、
                            // 途中までの受信テキストを保持したまま確実に Error イベントへ遷移させる
                            if !received_done && finish_reason.is_none() && pending_tools.is_empty() {
                                return StreamOutcome {
                                    content: content_acc,
                                    reasoning: reasoning_acc,
                                    metrics: None,
                                    tool_calls: tool_records,
                                    file_checkpoints,
                                    task_progress: tracker.into_option(),
                                    terminal_event: StreamEvent::Error {
                                        session_id: session_id.to_string(),
                                        message_id: message_id.to_string(),
                                        message: "Server connection closed unexpectedly mid-stream (process exited or connection dropped)".to_string(),
                                    },
                                };
                            }
                            break;
                        }
                    }
                }
            }
        }

        let flushed_tail = tool_tag_filter.finish();
        if !flushed_tail.is_empty() {
            step_content.push_str(&flushed_tail);
            content_acc.push_str(&flushed_tail);
            emit_event(StreamEvent::Chunk {
                session_id: session_id.to_string(),
                message_id: message_id.to_string(),
                delta: flushed_tail,
            });
        }

        if pending_tools.is_empty() || !allow_tools_this_step {
            // 生 `<tool_call>` タグ除去後に可視本文が空になった場合は、tools なしの最終回答生成へ 1 回だけ安全フォールバック
            if tool_tag_filter.saw_tool_call_tag
                && strip_raw_tool_call_tags(&content_acc).trim().is_empty()
                && !empty_tool_tag_fallback_used
            {
                empty_tool_tag_fallback_used = true;
                tools_disabled_fallback = true;
                wrapup_injected = false;
                if step + 1 >= max_steps {
                    max_steps = step + 2;
                }
                step += 1;
                continue;
            }
            // 思考だけで終わり回答本文が無い場合は、思考 OFF で同じステップを 1 回だけやり直す
            // （`reasoning_content` ではなく本文内の `<think>` で思考を返すサーバーも同じ扱い）
            let (visible_answer, unclosed_think) = split_visible_answer(&step_content);
            let has_inline_thinking =
                !step_content.trim().is_empty() && visible_answer.trim().is_empty();
            if should_retry_without_thinking(
                include_local_extensions,
                thinking_off_retry_used,
                params.enable_thinking,
                &visible_answer,
                has_inline_thinking || reasoning_acc.len() > reasoning_len_before_step,
            ) {
                thinking_off_retry_used = true;
                if thinking_ended_at.is_none() {
                    thinking_ended_at = Some(Instant::now());
                }
                retried_usage = (
                    prompt_tokens.take(),
                    completion_tokens.take(),
                    cached_tokens.take(),
                );
                // 未閉じのままだと、作り直した回答まで思考として隠れてしまう
                if let Some(close_tag) = unclosed_think {
                    let delta = format!("{}\n\n", close_tag);
                    content_acc.push_str(&delta);
                    emit_event(StreamEvent::Chunk {
                        session_id: session_id.to_string(),
                        message_id: message_id.to_string(),
                        delta,
                    });
                }
                continue;
            }
            break;
        }

        // 前ステップの途中本文と次ステップの回答が密着しないよう段落区切りを挿入
        if !step_content.is_empty() && !content_acc.ends_with('\n') {
            content_acc.push_str("\n\n");
            emit_event(StreamEvent::Chunk {
                session_id: session_id.to_string(),
                message_id: message_id.to_string(),
                delta: "\n\n".to_string(),
            });
        }

        // OpenAI 互換の assistant tool_calls メッセージを会話履歴へ追記
        let assistant_tool_calls: Vec<serde_json::Value> = pending_tools
            .values()
            .map(|(id, name, args)| {
                serde_json::json!({
                    "id": id,
                    "type": "function",
                    "function": { "name": name, "arguments": args }
                })
            })
            .collect();
        conversation.push(serde_json::json!({
            "role": "assistant",
            "content": if step_content.is_empty() { serde_json::Value::Null } else { serde_json::json!(step_content) },
            "tool_calls": assistant_tool_calls
        }));

        for (call_id, tool_name, args_raw) in pending_tools.into_values() {
            let trimmed_args = args_raw.trim();
            let parsed_args_res: Result<serde_json::Value, String> = if trimmed_args.is_empty() {
                Ok(serde_json::json!({}))
            } else {
                serde_json::from_str(trimmed_args)
                    .map_err(|e| format!("[INVALID_JSON_ARGUMENTS] Malformed JSON tool arguments: {}", e))
            };
            let parsed_args = match parsed_args_res {
                Ok(val) => val,
                Err(err_msg) => {
                    let record = ToolCallRecord::simple(
                        call_id.clone(),
                        tool_name,
                        truncate_chars(&args_raw, 600),
                        err_msg.clone(),
                        false,
                    );
                    emit_event(StreamEvent::ToolActivity {
                        session_id: session_id.to_string(),
                        message_id: message_id.to_string(),
                        record: record.clone(),
                    });
                    tool_records.push(record);
                    conversation.push(serde_json::json!({
                        "role": "tool",
                        "tool_call_id": call_id,
                        "content": err_msg,
                    }));
                    continue;
                }
            };

            // `update_plan` ツールはライブ作業チェックリストを直接更新して即時返却する
            if tool_name == "update_plan" {
                let result_msg = match parse_update_plan_args_localized(&parsed_args, ui_language) {
                    Ok(plan) => {
                        let summary = format!(
                            "Plan updated ({} steps, focus: {})",
                            plan.steps.len(),
                            plan.focus
                        );
                        tracker.apply_manual_plan(plan);
                        emit_plan(&tracker);
                        summary
                    }
                    Err(err) => format!("Invalid update_plan arguments: {}", err),
                };
                conversation.push(serde_json::json!({
                    "role": "tool",
                    "tool_call_id": call_id,
                    "content": result_msg,
                }));
                continue;
            }

            let sig_key = (tool_name.clone(), parsed_args.to_string());
            let prev_fail_cnt = failed_tool_sigs.get(&sig_key).copied().unwrap_or(0);

            let auto_label =
                summarize_tool_activity_localized(&tool_name, &parsed_args, ui_language);
            let step_idx =
                tracker.start_auto_step(auto_label.clone(), format!("{}...", auto_label));
            emit_plan(&tracker);

            let exec_outcome = if prev_fail_cnt > 0 {
                repeated_fail_total += 1;
                if repeated_fail_total >= 2 {
                    tools_disabled_fallback = true;
                }
                Err(
                    "[LOOP_STOPPED] You already tried this exact tool call and it failed. Do NOT call it again. Use a different tool (such as list_files, read_file, or search_files) or answer the user directly."
                        .to_string(),
                )
            } else {
                // `run_command` が要承認の場合は UI へ承認ダイアログを送り、ユーザーの「許可/拒否」を待つ
                let mut command_approved_by_user = false;
                let mut approval_denied_err: Option<String> = None;

                if tool_name == "run_command" && permission_level != PermissionLevel::Off {
                    if let Some(cmd_str) = parsed_args.get("command").and_then(|v| v.as_str()) {
                        let risk = classify_command_risk_with_extra(cmd_str, extra_readonly_prefixes);
                        let auto_ok = matches!(permission_level, PermissionLevel::AllowAll)
                            || (matches!(permission_level, PermissionLevel::AutoReview)
                                && risk == CommandRisk::SafeReadOnly);
                        if !auto_ok {
                            if let Some(ref broker) = approval_broker {
                                let req_id = uuid::Uuid::new_v4().to_string();
                                let approval_rx = {
                                    let mut guard = broker.lock().await;
                                    guard.register(req_id.clone())
                                };
                                emit_approval(CommandApprovalRequest {
                                    request_id: req_id.clone(),
                                    session_id: session_id.to_string(),
                                    command: cmd_str.to_string(),
                                    risk,
                                    cwd: if workspace_dir.trim().is_empty() {
                                        None
                                    } else {
                                        Some(workspace_dir.to_string())
                                    },
                                });
                                tokio::select! {
                                    _ = &mut abort_rx => {
                                        broker.lock().await.cancel(&req_id);
                                        return StreamOutcome {
                                            content: content_acc,
                                            reasoning: reasoning_acc,
                                            metrics: None,
                                            tool_calls: tool_records,
                                            file_checkpoints,
                                            task_progress: tracker.into_option(),
                                            terminal_event: StreamEvent::Aborted {
                                                session_id: session_id.to_string(),
                                                message_id: message_id.to_string(),
                                            },
                                        };
                                    }
                                    decision = approval_rx => {
                                        if decision.unwrap_or(false) {
                                            command_approved_by_user = true;
                                        } else {
                                            approval_denied_err = Some(
                                                "[USER_DENIED] The user declined execution of this shell command.".to_string(),
                                            );
                                        }
                                    }
                                    _ = tokio::time::sleep(std::time::Duration::from_secs(120)) => {
                                        broker.lock().await.cancel(&req_id);
                                        approval_denied_err = Some(
                                            "[USER_DENIED] Command approval timed out after 120s.".to_string(),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }

                if let Some(err_msg) = approval_denied_err {
                    Err(err_msg)
                } else {
                    tokio::select! {
                        _ = &mut abort_rx => {
                            return StreamOutcome {
                                content: content_acc,
                                reasoning: reasoning_acc,
                                metrics: None,
                                tool_calls: tool_records,
                                file_checkpoints,
                                task_progress: tracker.into_option(),
                                terminal_event: StreamEvent::Aborted {
                                    session_id: session_id.to_string(),
                                    message_id: message_id.to_string(),
                                },
                            };
                        }
                        res = dispatch_agent_tool_detailed_with_approval(
                            client,
                            workspace_dir,
                            permission_level,
                            web_search_enabled,
                            extra_readonly_prefixes,
                            &tool_name,
                            &parsed_args,
                            command_approved_by_user,
                        ) => res,
                    }
                }
            };

            let (ok, result_text, checkpoint_opt) = match exec_outcome {
                Ok(out) => (true, out.result, out.checkpoint),
                Err(err) => {
                    *failed_tool_sigs.entry(sig_key).or_insert(0) += 1;
                    (false, err, None)
                }
            };
            tracker.finish_auto_step(step_idx, ok);
            emit_plan(&tracker);

            let used_prompt_chars = effective_system.len()
                + conversation
                    .iter()
                    .map(|v| v.to_string().len())
                    .sum::<usize>();
            let clipped_result = crate::tools::cap_tool_output_for_context(
                &result_text,
                effective_ctx_size,
                used_prompt_chars,
            );
            let (diff, checkpoint_id, file_path) = if let Some(cp) = checkpoint_opt {
                let d = Some(cp.diff.clone());
                let fp = Some(cp.relative_path.clone());
                let cid = if cp.can_revert() {
                    let id = cp.id.clone();
                    file_checkpoints.push(cp);
                    Some(id)
                } else {
                    None
                };
                (d, cid, fp)
            } else {
                (None, None, None)
            };
            let record = ToolCallRecord {
                id: call_id.clone(),
                name: tool_name,
                arguments: truncate_chars(&args_raw, 600),
                result: clipped_result.clone(),
                ok,
                diff,
                checkpoint_id,
                file_path,
                reverted: false,
            };
            emit_event(StreamEvent::ToolActivity {
                session_id: session_id.to_string(),
                message_id: message_id.to_string(),
                record: record.clone(),
            });
            tool_records.push(record);

            conversation.push(serde_json::json!({
                "role": "tool",
                "tool_call_id": call_id,
                "content": clipped_result,
            }));
        }
        step += 1;
    }

    content_acc = strip_raw_tool_call_tags(&content_acc);
    let all_tools_failed = !tool_records.is_empty() && tool_records.iter().all(|r| !r.ok);
    tracker.finalize_with_outcome(all_tools_failed);
    emit_plan(&tracker);

    let thinking_ms = thinking_started_at.map(|s| {
        thinking_ended_at
            .unwrap_or_else(Instant::now)
            .saturating_duration_since(s)
            .as_millis() as u64
    });

    let metrics = Some(build_metrics(
        started_at,
        ttft_ms,
        add_token_counts(retried_usage.0, prompt_tokens),
        add_token_counts(retried_usage.1, completion_tokens),
        server_tps,
        thinking_ms,
        add_token_counts(retried_usage.2, cached_tokens),
    ));

    StreamOutcome {
        content: content_acc,
        reasoning: reasoning_acc,
        metrics: metrics.clone(),
        tool_calls: tool_records,
        file_checkpoints,
        task_progress: tracker.into_option(),
        terminal_event: StreamEvent::Done {
            session_id: session_id.to_string(),
            message_id: message_id.to_string(),
            model: model.to_string(),
            finish_reason,
            metrics,
        },
    }
}
