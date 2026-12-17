use super::payload::{
    apply_model_params_to_payload, build_openai_message, default_image_only_prompt,
};
use super::sse::{build_metrics, truncate_chars, SseDelta, SseLineParser, MAX_ERROR_BODY_CHARS};
use super::COMPARE_STREAM_EVENT_NAME;
use crate::config::{CompareStreamEvent, ImageAttachment, ModelParams};
use futures::StreamExt;
use std::time::Instant;
use tauri::Emitter;
use tokio::sync::oneshot;

/// 並列比較モード 1 スロット分の SSE ストリーミング実行（`llm:compare-stream` emit）
#[allow(clippy::too_many_arguments)]
pub async fn stream_compare_slot(
    app: tauri::AppHandle,
    client: reqwest::Client,
    api_url: String,
    api_key: String,
    slot: String,
    model: String,
    system_prompt: String,
    prompt: String,
    images: Vec<ImageAttachment>,
    params: ModelParams,
    mut abort_rx: oneshot::Receiver<()>,
) {
    let started_at = Instant::now();
    let url = crate::config::build_openai_endpoint(&api_url, "chat/completions");
    let include_local_extensions = crate::config::is_local_llm_endpoint(&api_url);

    let mut messages = Vec::new();
    if !system_prompt.trim().is_empty() {
        messages.push(build_openai_message("system", &system_prompt, &[]));
    }
    let user_text = if prompt.trim().is_empty() && !images.is_empty() {
        default_image_only_prompt(crate::i18n::pick("ja", "en"), images.len())
    } else {
        prompt.as_str()
    };
    messages.push(build_openai_message("user", user_text, &images));

    let grammar = params
        .grammar
        .as_deref()
        .map(str::trim)
        .filter(|g| !g.is_empty());

    let mut payload = serde_json::json!({
        "model": model,
        "messages": messages,
        "stream": true,
        "stream_options": { "include_usage": true },
        "temperature": params.temperature,
        "top_p": params.top_p,
    });
    if let Some(obj) = payload.as_object_mut() {
        apply_model_params_to_payload(obj, &params, grammar, include_local_extensions);
    }

    let mut req = client.post(&url).json(&payload);
    if crate::config::should_attach_bearer_auth(&api_url, &api_key) {
        req = req.bearer_auth(api_key.trim());
    }

    let response = tokio::select! {
        _ = &mut abort_rx => {
            let _ = app.emit(COMPARE_STREAM_EVENT_NAME, &CompareStreamEvent::Aborted { slot });
            return;
        }
        res = req.send() => {
            match res {
                Ok(r) => r,
                Err(e) => {
                    let _ = app.emit(COMPARE_STREAM_EVENT_NAME, &CompareStreamEvent::Error {
                        slot,
                        message: format!("Connection error: {}", e),
                    });
                    return;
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
        let _ = app.emit(
            COMPARE_STREAM_EVENT_NAME,
            &CompareStreamEvent::Error {
                slot,
                message: format!("API error ({}): {}", status, body),
            },
        );
        return;
    }

    let mut stream = response.bytes_stream();
    let mut parser = SseLineParser::new();
    let mut ttft_ms: Option<u64> = None;
    let mut prompt_tokens: Option<u32> = None;
    let mut completion_tokens: Option<u32> = None;
    let mut server_tps: Option<f64> = None;
    let mut cached_tokens: Option<u32> = None;
    let mut thinking_started_at: Option<Instant> = None;
    let mut thinking_ended_at: Option<Instant> = None;
    let mut received_done = false;

    loop {
        tokio::select! {
            _ = &mut abort_rx => {
                let _ = app.emit(COMPARE_STREAM_EVENT_NAME, &CompareStreamEvent::Aborted { slot });
                return;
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
                                    let _ = app.emit(COMPARE_STREAM_EVENT_NAME, &CompareStreamEvent::Chunk {
                                        slot: slot.clone(),
                                        delta: text,
                                    });
                                }
                                SseDelta::Reasoning(text) => {
                                    if ttft_ms.is_none() {
                                        ttft_ms = Some(started_at.elapsed().as_millis() as u64);
                                    }
                                    if thinking_started_at.is_none() {
                                        thinking_started_at = Some(Instant::now());
                                    }
                                    let _ = app.emit(COMPARE_STREAM_EVENT_NAME, &CompareStreamEvent::Reasoning {
                                        slot: slot.clone(),
                                        delta: text,
                                    });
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
                                SseDelta::FinishReason(_) | SseDelta::ToolCallChunk { .. } => {}
                            }
                        }
                        if received_done {
                            break;
                        }
                    }
                    Some(Err(e)) => {
                        let _ = app.emit(COMPARE_STREAM_EVENT_NAME, &CompareStreamEvent::Error {
                            slot,
                            message: format!("Stream error: {}", e),
                        });
                        return;
                    }
                    None => {
                        for delta in parser.finish() {
                            match delta {
                                SseDelta::Content(text) => {
                                    if ttft_ms.is_none() {
                                        ttft_ms = Some(started_at.elapsed().as_millis() as u64);
                                    }
                                    let _ = app.emit(
                                        COMPARE_STREAM_EVENT_NAME,
                                        &CompareStreamEvent::Chunk {
                                            slot: slot.clone(),
                                            delta: text,
                                        },
                                    );
                                }
                                SseDelta::Reasoning(text) => {
                                    if ttft_ms.is_none() {
                                        ttft_ms = Some(started_at.elapsed().as_millis() as u64);
                                    }
                                    let _ = app.emit(
                                        COMPARE_STREAM_EVENT_NAME,
                                        &CompareStreamEvent::Reasoning {
                                            slot: slot.clone(),
                                            delta: text,
                                        },
                                    );
                                }
                                SseDelta::Usage {
                                    prompt_tokens: pt,
                                    completion_tokens: ct,
                                    tokens_per_second: tps,
                                    cached_tokens: cached,
                                } => {
                                    if pt.is_some() {
                                        prompt_tokens = pt;
                                    }
                                    if ct.is_some() {
                                        completion_tokens = ct;
                                    }
                                    if tps.is_some() {
                                        server_tps = tps;
                                    }
                                    if cached.is_some() {
                                        cached_tokens = cached;
                                    }
                                }
                                SseDelta::Done
                                | SseDelta::FinishReason(_)
                                | SseDelta::ToolCallChunk { .. } => {}
                            }
                        }
                        break;
                    }
                }
            }
        }
    }

    let thinking_ms = thinking_started_at.map(|s| {
        thinking_ended_at
            .unwrap_or_else(Instant::now)
            .saturating_duration_since(s)
            .as_millis() as u64
    });
    let metrics = Some(build_metrics(
        started_at,
        ttft_ms,
        prompt_tokens,
        completion_tokens,
        server_tps,
        thinking_ms,
        cached_tokens,
    ));
    let _ = app.emit(
        COMPARE_STREAM_EVENT_NAME,
        &CompareStreamEvent::Done {
            slot,
            model,
            metrics,
        },
    );
}
