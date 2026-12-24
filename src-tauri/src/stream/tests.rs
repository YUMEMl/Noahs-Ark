use super::*;

#[test]
fn multimodal_payload_uses_string_without_images_and_parts_with_images() {
    let plain = build_openai_message("user", "hello", &[]);
    let plain_json = serde_json::to_value(&plain).unwrap();
    assert_eq!(plain_json["content"], "hello");

    let imgs = vec![ImageAttachment {
        name: "test.png".to_string(),
        mime_type: "image/png".to_string(),
        data_url: "data:image/png;base64,AAAA".to_string(),
    }];
    let vision = build_openai_message("user", "what is this?", &imgs);
    let vision_json = serde_json::to_value(&vision).unwrap();
    assert_eq!(vision_json["content"][0]["type"], "image_url");
    assert_eq!(
        vision_json["content"][0]["image_url"]["url"],
        "data:image/png;base64,AAAA"
    );
    assert_eq!(vision_json["content"][1]["type"], "text");
    assert_eq!(vision_json["content"][1]["text"], "what is this?");
}

#[test]
fn sse_parser_handles_multibyte_japanese_split_across_chunks() {
    let mut parser = SseLineParser::new();
    let line = "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"思考中\",\"content\":\"こんにちは\"}}]}\n\n";
    let raw = line.as_bytes();
    let split_idx = raw.len() - 12;
    let out1 = parser.push_bytes(&raw[..split_idx]);
    assert!(out1.is_empty());

    let out2 = parser.push_bytes(&raw[split_idx..]);
    assert_eq!(
        out2,
        vec![
            SseDelta::Reasoning("思考中".to_string()),
            SseDelta::Content("こんにちは".to_string()),
        ]
    );
}

#[test]
fn sse_parser_extracts_usage_and_llama_timings() {
    let mut parser = SseLineParser::new();
    let payload = concat!(
        "data: {\"choices\":[{\"delta\":{\"content\":\"OK\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":120,\"completion_tokens\":45},\"timings\":{\"predicted_per_second\":38.5}}\n",
        "data: [DONE]\n"
    );
    let deltas = parser.push_bytes(payload.as_bytes());
    assert_eq!(
        deltas,
        vec![
            SseDelta::Usage {
                prompt_tokens: Some(120),
                completion_tokens: Some(45),
                tokens_per_second: Some(38.5),
                cached_tokens: None,
            },
            SseDelta::Content("OK".to_string()),
            SseDelta::FinishReason("stop".to_string()),
            SseDelta::Done,
        ]
    );
}

#[test]
fn sse_parser_handles_done_and_finish_reason_and_ignores_comments() {
    let mut parser = SseLineParser::new();
    let payload = concat!(
        ": keep-alive\n",
        "event: message\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"OK\"},\"finish_reason\":\"stop\"}]}\r\n",
        "data: [DONE]\r\n"
    );
    let deltas = parser.push_bytes(payload.as_bytes());
    assert_eq!(
        deltas,
        vec![
            SseDelta::Content("OK".to_string()),
            SseDelta::FinishReason("stop".to_string()),
            SseDelta::Done,
        ]
    );
}

#[tokio::test]
async fn e2e_fetch_models_and_connection_check_against_real_http_server() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut req_buf = vec![0u8; 2048];
        let n = socket.read(&mut req_buf).await.unwrap();
        let req_text = String::from_utf8_lossy(&req_buf[..n]);
        assert!(req_text.contains("GET /v1/models"));
        assert!(req_text
            .to_lowercase()
            .contains("authorization: bearer secret-test-key"));

        let body = r#"{"object":"list","data":[{"id":"qwen3.6-35b"},{"id":"gemma-3-27b"}]}"#;
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        socket.write_all(resp.as_bytes()).await.unwrap();
    });

    let client = crate::state::build_app_http_client();
    let url = format!("http://{}", addr);
    let result = test_connection(&client, &url, "secret-test-key").await;
    server.await.unwrap();

    assert!(result.ok);
    assert_eq!(result.model_count, 2);
    assert_eq!(result.models, vec!["qwen3.6-35b", "gemma-3-27b"]);
}

#[tokio::test]
async fn e2e_sse_streaming_over_real_tcp_with_split_utf8_chunks() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let sse_body = concat!(
        "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"検証中\",\"content\":\"日本語テスト\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"完了\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":6},\"timings\":{\"predicted_per_second\":55.5}}\n\n",
        "data: [DONE]\n\n"
    );
    let raw_bytes = sse_body.as_bytes().to_vec();

    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut req_buf = vec![0u8; 4096];
        let _ = socket.read(&mut req_buf).await.unwrap();

        let headers = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
        socket.write_all(headers.as_bytes()).await.unwrap();
        // マルチバイト文字の真ん中で分割して flush 送信
        let mid = 62.min(raw_bytes.len());
        socket.write_all(&raw_bytes[..mid]).await.unwrap();
        socket.flush().await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(15)).await;
        socket.write_all(&raw_bytes[mid..]).await.unwrap();
        socket.flush().await.unwrap();
    });

    let client = crate::state::build_app_http_client();
    let resp = client
        .post(format!("http://{}/v1/chat/completions", addr))
        .json(&serde_json::json!({"model":"test","messages":[],"stream":true}))
        .send()
        .await
        .unwrap();

    let mut stream = resp.bytes_stream();
    let mut parser = SseLineParser::new();
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut tps = None;

    while let Some(chunk) = stream.next().await {
        for delta in parser.push_bytes(&chunk.unwrap()) {
            match delta {
                SseDelta::Content(s) => content.push_str(&s),
                SseDelta::Reasoning(s) => reasoning.push_str(&s),
                SseDelta::Usage { tokens_per_second, .. } => tps = tokens_per_second,
                _ => {}
            }
        }
    }
    server.await.unwrap();

    assert_eq!(reasoning, "検証中");
    assert_eq!(content, "日本語テスト完了");
    assert_eq!(tps, Some(55.5));
}

#[test]
fn sse_parser_parses_streaming_tool_call_chunks() {
    let mut parser = SseLineParser::new();
    let payload = concat!(
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_abc\",\"function\":{\"name\":\"read_file\",\"arguments\":\"{\\\"path\\\":\"}}]}}]}\n",
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"Cargo.toml\\\"}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n"
    );
    let deltas = parser.push_bytes(payload.as_bytes());
    assert_eq!(
        deltas,
        vec![
            SseDelta::ToolCallChunk {
                index: 0,
                id: Some("call_abc".to_string()),
                name: Some("read_file".to_string()),
                arguments_delta: Some("{\"path\":".to_string()),
            },
            SseDelta::ToolCallChunk {
                index: 0,
                id: None,
                name: None,
                arguments_delta: Some("\"Cargo.toml\"}".to_string()),
            },
            SseDelta::FinishReason("tool_calls".to_string()),
        ]
    );
}

#[test]
fn sse_parser_handles_ollama_object_arguments_and_missing_indices() {
    let mut parser = SseLineParser::new();
    let payload = concat!(
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"id\":\"c1\",\"function\":{\"name\":\"list_files\",\"arguments\":{}}},{\"id\":\"c2\",\"function\":{\"name\":\"read_file\",\"arguments\":{\"path\":\"README.md\"}}}]}}]}\n",
        "data: {\"choices\":[{\"message\":{\"tool_calls\":[{\"id\":\"c3\",\"function\":{\"name\":\"web_search\",\"arguments\":{\"query\":\"rust\"}}}]}}]}\n"
    );
    let deltas = parser.push_bytes(payload.as_bytes());
    assert_eq!(deltas.len(), 3);
    assert_eq!(
        deltas[0],
        SseDelta::ToolCallChunk {
            index: 0,
            id: Some("c1".to_string()),
            name: Some("list_files".to_string()),
            arguments_delta: Some("{}".to_string()),
        }
    );
    assert_eq!(
        deltas[1],
        SseDelta::ToolCallChunk {
            index: 1,
            id: Some("c2".to_string()),
            name: Some("read_file".to_string()),
            arguments_delta: Some("{\"path\":\"README.md\"}".to_string()),
        }
    );
    assert_eq!(
        deltas[2],
        SseDelta::ToolCallChunk {
            index: 0,
            id: Some("c3".to_string()),
            name: Some("web_search".to_string()),
            arguments_delta: Some("{\"query\":\"rust\"}".to_string()),
        }
    );
}

#[test]
fn tools_fallback_classifier_detects_jinja_and_tool_rejection_only() {
    assert!(should_fallback_without_tools(
        400,
        "error: tools require --jinja flag in llama-server"
    ));
    assert!(should_fallback_without_tools(
        422,
        "model does not support function calling"
    ));
    assert!(!should_fallback_without_tools(500, "internal server error"));
    assert!(!should_fallback_without_tools(400, "invalid temperature"));
    assert!(!should_fallback_without_tools(401, "unauthorized"));
}

#[test]
fn intermediate_layers_strip_think_parse_message_and_stats() {
    // 1) Outbound multi-turn history strips inline <think>, <thought>, and orphan leading </think>
    assert_eq!(
        strip_think_blocks_for_history("<think>hidden chain of thought</think>\n\nFinal answer."),
        "Final answer."
    );
    assert_eq!(
        strip_think_blocks_for_history("pre-injected reasoning\n</think>\nClean answer"),
        "Clean answer"
    );
    assert_eq!(
        strip_think_blocks_for_history("<thought>gemma</thought>Hello"),
        "Hello"
    );
    assert_eq!(
        strip_think_blocks_for_history("Plain message without tags"),
        "Plain message without tags"
    );

    // 2) SSE parser extracts choice.message content/reasoning and LM Studio stats telemetry
    let mut parser = SseLineParser::new();
    let line = concat!(
        "data: {\"choices\":[{\"message\":{\"reasoning_content\":\"plan\",\"content\":\"ok\"}}],",
        "\"stats\":{\"prompt_tokens_count\":42,\"predicted_tokens_count\":12,\"tokens_per_second\":68.4}}\n"
    );
    let deltas = parser.push_bytes(line.as_bytes());
    assert!(deltas.contains(&SseDelta::Reasoning("plan".to_string())));
    assert!(deltas.contains(&SseDelta::Content("ok".to_string())));
    assert!(deltas.contains(&SseDelta::Usage {
        prompt_tokens: Some(42),
        completion_tokens: Some(12),
        tokens_per_second: Some(68.4),
        cached_tokens: None,
    }));
}

#[tokio::test]
async fn e2e_test_connection_syncs_n_ctx_from_llama_server_props() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        for _ in 0..2 {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut req_buf = vec![0u8; 2048];
            let n = socket.read(&mut req_buf).await.unwrap();
            let req_text = String::from_utf8_lossy(&req_buf[..n]);
            let body = if req_text.contains("GET /props") {
                r#"{"total_slots":1,"default_generation_settings":{"n_ctx":32768}}"#
            } else {
                r#"{"object":"list","data":[{"id":"mimo-9b-orpo"}]}"#
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(resp.as_bytes()).await.unwrap();
        }
    });

    let client = crate::state::build_app_http_client();
    let url = format!("http://{}/v1", addr);
    let result = test_connection(&client, &url, "").await;
    server.await.unwrap();

    assert!(result.ok);
    assert_eq!(result.models, vec!["mimo-9b-orpo"]);
    assert_eq!(result.server_ctx_size, Some(32768));
}

#[tokio::test]
async fn abrupt_tcp_disconnect_mid_stream_releases_streaming_and_preserves_partial_content() {
    use crate::state::AppState;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    // モックサーバー: SSE チャンクを 1 件送った直後に `[DONE]` や `finish_reason` を送らず強制切断
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut req_buf = vec![0u8; 4096];
        let _ = socket.read(&mut req_buf).await.unwrap();
        let headers = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
        socket.write_all(headers.as_bytes()).await.unwrap();
        let partial = "data: {\"choices\":[{\"delta\":{\"content\":\"途中までの応答\"}}]}\n\n";
        socket.write_all(partial.as_bytes()).await.unwrap();
        socket.flush().await.unwrap();
        // `[DONE]` を送らず即座に drop して突然死を再現
    });

    let mut state = AppState::with_in_memory_db();
    state.config.api_url = format!("http://{}", addr);
    let sid = state.current_session_id.clone();
    let prep = state
        .begin_user_turn(&sid, "質問テスト".to_string(), vec![])
        .unwrap();
    assert!(state.get_session(&sid).unwrap().is_streaming);

    let emitted: Arc<Mutex<Vec<StreamEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let emitted_ref = Arc::clone(&emitted);
    let outcome = stream_chat_completion_with_sink(
        |ev| emitted_ref.lock().unwrap().push(ev),
        &prep.http_client,
        &prep.api_url,
        &prep.api_key,
        &prep.model,
        &prep.system_prompt,
        &prep.history,
        &prep.last_user_query,
        &prep.params,
        8192,
        false,
        false,
        "",
        PermissionLevel::Off,
        &[],
        0,
        &sid,
        &prep.assistant_message_id,
        prep.abort_rx,
    )
    .await;
    server.await.unwrap();

    assert!(
        matches!(outcome.terminal_event, StreamEvent::Error { .. }),
        "Expected StreamEvent::Error on abrupt mid-stream disconnect, got {:?}",
        outcome.terminal_event
    );
    assert_eq!(outcome.content, "途中までの応答");

    state.finish_assistant_turn_full(
        &sid,
        prep.assistant_message_id,
        prep.assistant_parent_id,
        outcome.content,
        outcome.reasoning,
        outcome.metrics,
        prep.rag_sources,
        outcome.tool_calls,
        outcome.task_progress,
        None,
    );

    let after = state.get_session(&sid).unwrap();
    assert!(!after.is_streaming, "is_streaming MUST be released to false");
    assert_eq!(after.messages.len(), 2);
    assert_eq!(after.messages[1].content, "途中までの応答");
}

#[test]
fn strip_raw_tool_call_tags_and_stream_filter_remove_closed_unclosed_and_split_tags() {
    let raw = "結果です。\n<tool_call><function=run_command><parameter=command>dir</parameter></function></tool_call>\n完了しました。";
    let cleaned = strip_raw_tool_call_tags(raw);
    assert!(!cleaned.contains("<tool_call"));
    assert!(!cleaned.contains("run_command"));
    assert!(cleaned.contains("結果です。"));
    assert!(cleaned.contains("完了しました。"));

    let unclosed = "先頭<tool_call><function=read_file>";
    assert_eq!(strip_raw_tool_call_tags(unclosed), "先頭");

    // チャンク境界を跨ぐ `<tool_` + `call>...` もリアルタイム遮断
    let mut filter = ToolCallStreamFilter::new();
    let mut out = String::new();
    for chunk in [
        "確認しました。",
        "<tool_",
        "call><function=run_command>ls</tool_",
        "call>以上です。",
    ] {
        out.push_str(&filter.push(chunk));
    }
    out.push_str(&filter.finish());
    assert!(filter.saw_tool_call_tag);
    assert_eq!(out, "確認しました。以上です。");
}

#[tokio::test]
async fn e2e_raw_tool_call_only_response_falls_back_to_plain_answer_without_leaking_tags() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        for attempt in 0..2 {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 8192];
            let n = socket.read(&mut buf).await.unwrap();
            let req_str = String::from_utf8_lossy(&buf[..n]).to_string();
            let body = if attempt == 0 {
                "data: {\"choices\":[{\"delta\":{\"content\":\"<tool_call><function=run_command><parameter=command>dir</parameter></function></tool_call>\"}}]}\n\n\
                 data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n\
                 data: [DONE]\n\n"
            } else {
                assert!(
                    !req_str.contains("\"tools\""),
                    "fallback retry must omit tools"
                );
                "data: {\"choices\":[{\"delta\":{\"content\":\"作業フォルダの構成を要約しました。\"}}]}\n\n\
                 data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n\
                 data: [DONE]\n\n"
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = socket.write_all(resp.as_bytes()).await;
        }
    });

    let client = crate::state::build_app_http_client();
    let (_tx, rx) = oneshot::channel();
    let emitted: std::sync::Arc<std::sync::Mutex<Vec<StreamEvent>>> =
        std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let emitted_ref = std::sync::Arc::clone(&emitted);

    let outcome = stream_chat_completion_with_sink(
        |ev| emitted_ref.lock().unwrap().push(ev),
        &client,
        &format!("http://{}", addr),
        "",
        "mimo-9b",
        "sys",
        &[],
        "構成を教えて",
        &ModelParams::default(),
        32768,
        false,
        false,
        "",
        PermissionLevel::Off,
        &[],
        0,
        "s-tc",
        "m-tc",
        rx,
    )
    .await;
    server.await.unwrap();

    assert!(!outcome.content.contains("<tool_call"));
    assert_eq!(outcome.content, "作業フォルダの構成を要約しました。");
    assert!(matches!(outcome.terminal_event, StreamEvent::Done { .. }));
    let streamed_text: String = emitted
        .lock()
        .unwrap()
        .iter()
        .filter_map(|ev| match ev {
            StreamEvent::Chunk { delta, .. } => Some(delta.as_str()),
            _ => None,
        })
        .collect();
    assert!(!streamed_text.contains("<tool_call"));
    assert_eq!(streamed_text, "作業フォルダの構成を要約しました。");
}

#[tokio::test]
async fn e2e_simple_qa_with_short_reasoning_never_emits_progress_tracker() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let short_reasoning = "Javaはオブジェクト指向言語、HTMLはWebページ構造を記述するマークアップ言語。簡潔かつ正確に両者の定義と役割の違いを2段落で説明しよう。";
    assert!(short_reasoning.chars().count() < MIN_PROGRESS_REASONING_CHARS);
    assert!(short_reasoning.chars().count() >= 60);

    let body = format!(
        "data: {{\"choices\":[{{\"delta\":{{\"reasoning_content\":\"{}\"}}}}]}}\n\n\
         data: {{\"choices\":[{{\"delta\":{{\"content\":\"JavaとHTMLの定義です。\"}}}}]}}\n\n\
         data: {{\"choices\":[{{\"delta\":{{}},\"finish_reason\":\"stop\"}}]}}\n\n\
         data: [DONE]\n\n",
        short_reasoning
    );

    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 4096];
        let _ = socket.read(&mut buf).await;
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = socket.write_all(resp.as_bytes()).await;
    });

    let client = crate::state::build_app_http_client();
    let (_tx, rx) = oneshot::channel();
    let emitted: std::sync::Arc<std::sync::Mutex<Vec<StreamEvent>>> =
        std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let emitted_ref = std::sync::Arc::clone(&emitted);

    let outcome = stream_chat_completion_with_sink(
        |ev| emitted_ref.lock().unwrap().push(ev),
        &client,
        &format!("http://{}", addr),
        "",
        "mimo-9b",
        "sys",
        &[],
        "JAVAとHTMLの定義を教えてください",
        &ModelParams::default(),
        32768,
        false,
        false,
        "",
        PermissionLevel::Off,
        &[],
        0,
        "s-qa",
        "m-qa",
        rx,
    )
    .await;
    server.await.unwrap();

    assert!(
        outcome.task_progress.is_none(),
        "simple QA with short reasoning must NOT persist TaskProgress, got {:?}",
        outcome.task_progress
    );
    let plan_events = emitted
        .lock()
        .unwrap()
        .iter()
        .filter(|ev| matches!(ev, StreamEvent::PlanUpdate { .. }))
        .count();
    assert_eq!(plan_events, 0, "simple QA must emit zero PlanUpdate events");
}

#[test]
fn cloud_payload_strips_local_llamacpp_extensions_while_local_keeps_them() {
    let params = ModelParams {
        temperature: 0.2,
        top_p: 0.9,
        enable_thinking: Some(false),
        top_k: Some(40),
        min_p: Some(0.05),
        repeat_penalty: Some(1.06),
        presence_penalty: Some(0.1),
        frequency_penalty: Some(0.2),
        dry_multiplier: Some(0.8),
        mirostat: Some(2),
        xtc_probability: Some(0.1),
        max_tokens: Some(4096),
        reasoning_effort: Some("medium".to_string()),
        ..ModelParams::default()
    };

    let mut cloud_obj = serde_json::Map::new();
    apply_model_params_to_payload(&mut cloud_obj, &params, Some("root ::= \"ok\""), false);
    assert!(cloud_obj.contains_key("max_tokens"));
    assert!(cloud_obj.contains_key("presence_penalty"));
    assert!(cloud_obj.contains_key("frequency_penalty"));
    assert!(cloud_obj.contains_key("reasoning_effort"));
    for local_only in [
        "chat_template_kwargs",
        "top_k",
        "min_p",
        "repeat_penalty",
        "dry_multiplier",
        "mirostat",
        "xtc_probability",
        "grammar",
    ] {
        assert!(
            !cloud_obj.contains_key(local_only),
            "cloud payload must not include llama.cpp extension '{}'",
            local_only
        );
    }

    let mut local_obj = serde_json::Map::new();
    apply_model_params_to_payload(&mut local_obj, &params, Some("root ::= \"ok\""), true);
    for local_only in [
        "chat_template_kwargs",
        "top_k",
        "min_p",
        "repeat_penalty",
        "dry_multiplier",
        "mirostat",
        "xtc_probability",
        "grammar",
    ] {
        assert!(
            local_obj.contains_key(local_only),
            "local payload must preserve llama.cpp extension '{}'",
            local_only
        );
    }
    assert_eq!(
        local_obj["chat_template_kwargs"]["enable_thinking"],
        serde_json::Value::Bool(false)
    );
}

#[tokio::test]
async fn e2e_versioned_openai_endpoint_avoids_duplicate_v1_and_streams_over_real_http() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (req_tx, req_rx) = tokio::sync::oneshot::channel::<String>();

    let srv = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 4096];
        let n = sock.read(&mut buf).await.unwrap();
        let raw_req = String::from_utf8_lossy(&buf[..n]).to_string();
        let _ = req_tx.send(raw_req);

        let body = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"Gemini\"}}],\"usage\":{\"prompt_tokens\":12,\"completion_tokens\":2}}\n\n",
            "data: [DONE]\n\n"
        );
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        sock.write_all(resp.as_bytes()).await.unwrap();
    });

    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let (_abort_tx, abort_rx) = oneshot::channel();
    let events = std::sync::Mutex::new(Vec::new());
    let history = vec![ChatMessage {
        id: "u1".to_string(),
        role: "user".to_string(),
        content: "Say hello".to_string(),
        reasoning: None,
        created_at: "2026-12-08T00:00:00Z".to_string(),
        metrics: None,
        parent_id: None,
        sibling_index: 0,
        sibling_count: 1,
        sibling_ids: vec!["u1".to_string()],
        images: vec![],
        rag_sources: vec![],
        tool_calls: vec![],
        task_progress: None,
        route_decision: None,
    }];
    let outcome = stream_chat_completion_with_sink(
        |ev| events.lock().unwrap().push(ev),
        &client,
        &format!("http://127.0.0.1:{}/v1beta/openai", port),
        "test-api-key",
        "gemini-2.5-flash",
        "You are helpful.",
        &history,
        "Say hello",
        &ModelParams::default(),
        32768,
        false,
        false,
        "",
        PermissionLevel::Off,
        &[],
        0,
        "sess-1",
        "msg-1",
        abort_rx,
    )
    .await;

    srv.await.unwrap();
    let raw_req = req_rx.await.unwrap();
    let first_line = raw_req.lines().next().unwrap_or("");
    assert!(
        first_line.starts_with("POST /v1beta/openai/chat/completions "),
        "expected versioned path without duplicate /v1, got: {}",
        first_line
    );
    assert!(
        raw_req.contains("authorization: Bearer test-api-key")
            || raw_req.contains("Authorization: Bearer test-api-key"),
        "expected Bearer auth header"
    );
    assert_eq!(outcome.content, "Hello Gemini");
}

#[test]
fn sse_parser_extracts_cached_tokens_from_llama_and_openai() {
    let mut parser = SseLineParser::new();
    let llama_line = concat!(
        "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}],",
        "\"usage\":{\"prompt_tokens\":1000,\"completion_tokens\":20},",
        "\"timings\":{\"cache_n\":880,\"predicted_per_second\":52.1}}\n"
    );
    let deltas = parser.push_bytes(llama_line.as_bytes());
    assert!(deltas.contains(&SseDelta::Usage {
        prompt_tokens: Some(1000),
        completion_tokens: Some(20),
        tokens_per_second: Some(52.1),
        cached_tokens: Some(880),
    }));

    let mut parser2 = SseLineParser::new();
    let openai_line = concat!(
        "data: {\"choices\":[{\"delta\":{}}],",
        "\"usage\":{\"prompt_tokens\":500,\"completion_tokens\":10,\"prompt_tokens_details\":{\"cached_tokens\":400}}}\n"
    );
    let deltas2 = parser2.push_bytes(openai_line.as_bytes());
    assert!(deltas2.contains(&SseDelta::Usage {
        prompt_tokens: Some(500),
        completion_tokens: Some(10),
        tokens_per_second: None,
        cached_tokens: Some(400),
    }));
}

#[tokio::test]
async fn e2e_probe_server_props_extracts_vision_sleeping_and_n_ctx() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        for _ in 0..2 {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut req_buf = vec![0u8; 2048];
            let n = socket.read(&mut req_buf).await.unwrap();
            let req_text = String::from_utf8_lossy(&req_buf[..n]);
            let body = if req_text.contains("GET /props") {
                r#"{"is_sleeping":true,"modalities":{"vision":true,"audio":false},"default_generation_settings":{"n_ctx":65536}}"#
            } else {
                r#"{"object":"list","data":[{"id":"noahs-ark-9b"}]}"#
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(resp.as_bytes()).await.unwrap();
        }
    });

    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let res = test_connection(&client, &format!("http://{}", addr), "").await;
    server.await.unwrap();

    assert!(res.ok);
    assert_eq!(res.server_ctx_size, Some(65536));
    assert_eq!(res.supports_vision, Some(true));
    assert_eq!(res.is_sleeping, Some(true));
}

#[test]
fn v320_sleep_idle_json_schema_offline_mode_router_sha256_and_doc_extract() {
    use crate::config::{ModelParams, ServerLaunchConfig};
    use crate::hub::default_hub_catalog;
    use crate::rag::{decode_base64_bounded, extract_document_text_from_bytes};
    use crate::server::build_main_server_args;
    use crate::state::AppState;

    // 1) --sleep-idle-seconds
    let srv_cfg = ServerLaunchConfig {
        binary_path: "llama-server.exe".to_string(),
        model_path: "model.gguf".to_string(),
        sleep_idle_seconds: 300,
        ..Default::default()
    };
    assert!(srv_cfg.validate().is_ok());
    let args = build_main_server_args(&srv_cfg);
    assert!(args.windows(2).any(|w| w == ["--sleep-idle-seconds", "300"]));
    assert!(ServerLaunchConfig {
        sleep_idle_seconds: 99_999,
        ..srv_cfg
    }
    .validate()
    .is_err());

    // 2) JSON Schema Structured Output validation & payload generation
    let valid_params = ModelParams {
        response_format_json_schema: Some(
            r#"{"type":"object","properties":{"ok":{"type":"boolean"}},"required":["ok"]}"#
                .to_string(),
        ),
        ..Default::default()
    };
    assert!(valid_params.validate().is_ok());
    let mut obj = serde_json::Map::new();
    apply_model_params_to_payload(&mut obj, &valid_params, None, false);
    assert_eq!(
        obj.get("response_format")
            .and_then(|v| v.pointer("/json_schema/strict")),
        Some(&serde_json::json!(true))
    );
    assert!(ModelParams {
        response_format_json_schema: Some("[1,2,3]".to_string()),
        ..Default::default()
    }
    .validate()
    .is_err());

    // 3) Offline Mode blocks non-local endpoints and disables web search
    let mut state = AppState::with_in_memory_db();
    state.config.api_url = "https://api.openai.com/v1".to_string();
    state.set_web_search_enabled(true);
    assert!(state.config.web_search_enabled);
    state.set_offline_mode(true);
    assert!(state.config.offline_mode);
    assert!(!state.config.web_search_enabled);
    let sid = state.current_session_id.clone();
    let err = state
        .begin_user_turn(&sid, "hello".to_string(), vec![])
        .err()
        .unwrap_or_default();
    assert!(err.contains("OFFLINE_MODE"));

    // 4) All default Model Hub catalog entries now have verified 64-hex SHA-256 hashes
    let catalog = default_hub_catalog();
    assert_eq!(catalog.len(), 8);
    for item in &catalog {
        let sha = item
            .sha256
            .as_deref()
            .expect("every catalog item must pin sha256");
        assert_eq!(sha.len(), 64, "invalid sha256 length for {}", item.id);
    }

    // 5) Base64 decoder & PDF text extraction roundtrip
    let sample_pdf = b"%PDF-1.4\n1 0 obj << /Length 36 >> stream\nBT /F1 12 Tf (Hello Noah PDF) Tj ET\nendstream endobj\n%%EOF";
    let extracted = extract_document_text_from_bytes("spec.pdf", sample_pdf).unwrap();
    assert!(extracted.contains("Hello Noah PDF"));
    let decoded = decode_base64_bounded("SGVsbG8gTm9haA==", 1024).unwrap();
    assert_eq!(decoded, b"Hello Noah");
}

#[test]
fn stream_event_coalescer_preserves_ttft_batches_bursts_and_orders_flushes() {
    use super::StreamEventCoalescer;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    let emitted = Rc::new(RefCell::new(Vec::<StreamEvent>::new()));
    let sink = Rc::clone(&emitted);
    let mut coalescer = StreamEventCoalescer::new(
        move |ev| sink.borrow_mut().push(ev),
        Duration::from_secs(60),
        512,
    );

    // 1) First token emits immediately (0 ms TTFT overhead)
    coalescer.push(StreamEvent::Reasoning {
        session_id: "s1".to_string(),
        message_id: "m1".to_string(),
        delta: "think-1 ".to_string(),
    });
    assert_eq!(emitted.borrow().len(), 1);

    // 2) Rapid burst of Reasoning deltas coalesces into 1 pending event
    coalescer.push(StreamEvent::Reasoning {
        session_id: "s1".to_string(),
        message_id: "m1".to_string(),
        delta: "think-2 ".to_string(),
    });
    coalescer.push(StreamEvent::Reasoning {
        session_id: "s1".to_string(),
        message_id: "m1".to_string(),
        delta: "think-3".to_string(),
    });
    assert_eq!(emitted.borrow().len(), 1);

    // 3) Switching to Chunk flushes pending Reasoning first, then buffers rapid Chunks
    coalescer.push(StreamEvent::Chunk {
        session_id: "s1".to_string(),
        message_id: "m1".to_string(),
        delta: "Hello ".to_string(),
    });
    coalescer.push(StreamEvent::Chunk {
        session_id: "s1".to_string(),
        message_id: "m1".to_string(),
        delta: "World".to_string(),
    });
    assert_eq!(emitted.borrow().len(), 2);

    // 4) Terminal Done flushes pending Chunk before emitting Done
    coalescer.push(StreamEvent::Done {
        session_id: "s1".to_string(),
        message_id: "m1".to_string(),
        model: "noahs-ark-9b".to_string(),
        finish_reason: Some("stop".to_string()),
        metrics: None,
    });
    let events = emitted.borrow();
    assert_eq!(events.len(), 4);
    assert!(matches!(&events[0], StreamEvent::Reasoning { delta, .. } if delta == "think-1 "));
    assert!(matches!(&events[1], StreamEvent::Reasoning { delta, .. } if delta == "think-2 think-3"));
    assert!(matches!(&events[2], StreamEvent::Chunk { delta, .. } if delta == "Hello World"));
    assert!(matches!(&events[3], StreamEvent::Done { .. }));
}

#[test]
fn in_memory_file_checkpoints_are_bounded_to_100_newest() {
    use crate::config::FileCheckpoint;
    use crate::state::AppState;

    let mut state = AppState::new();
    let cps: Vec<FileCheckpoint> = (0..125)
        .map(|i| FileCheckpoint {
            id: format!("cp-{:03}", i),
            workspace_dir: "C:/ws".to_string(),
            relative_path: format!("file_{}.rs", i),
            existed_before: true,
            previous_content: Some("old".to_string()),
            diff: "+new".to_string(),
            reverted: false,
            created_at: format!("2026-12-16T00:{:02}:{:02}Z", i / 60, i % 60),
        })
        .collect();
    state.save_file_checkpoints(cps);
    assert_eq!(state.in_memory_checkpoint_count(), 100);
}

#[test]
fn stream_event_coalescer_flush_if_expired_releases_trailing_token_after_pause() {
    use super::StreamEventCoalescer;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    let emitted = Rc::new(RefCell::new(Vec::<StreamEvent>::new()));
    let sink = Rc::clone(&emitted);
    let interval = Duration::from_millis(32);
    let mut coalescer = StreamEventCoalescer::new(move |ev| sink.borrow_mut().push(ev), interval, 512);

    // Token 1 emits immediately
    coalescer.push(StreamEvent::Chunk {
        session_id: "s1".to_string(),
        message_id: "m1".to_string(),
        delta: "First ".to_string(),
    });
    assert_eq!(emitted.borrow().len(), 1);

    // Token 2 arrives immediately after and buffers
    coalescer.push(StreamEvent::Chunk {
        session_id: "s1".to_string(),
        message_id: "m1".to_string(),
        delta: "Second".to_string(),
    });
    assert_eq!(emitted.borrow().len(), 1);

    // Before interval expiry, pending stays buffered
    coalescer.flush_if_expired(Instant::now());
    assert_eq!(emitted.borrow().len(), 1);

    // After interval expiry, trailing token flushes without needing a 3rd token
    coalescer.flush_if_expired(Instant::now() + Duration::from_millis(40));
    assert_eq!(emitted.borrow().len(), 2);
    assert!(matches!(&emitted.borrow()[1], StreamEvent::Chunk { delta, .. } if delta == "Second"));
}

fn make_test_msg(role: &str, content: &str, images: Vec<ImageAttachment>) -> ChatMessage {
    ChatMessage {
        id: format!("msg-{}", role),
        parent_id: None,
        role: role.to_string(),
        content: content.to_string(),
        reasoning: None,
        images,
        metrics: None,
        rag_sources: Vec::new(),
        tool_calls: Vec::new(),
        task_progress: None,
        route_decision: None,
        created_at: "2026-12-17T00:00:00Z".to_string(),
        sibling_index: 0,
        sibling_count: 1,
        sibling_ids: Vec::new(),
    }
}

fn make_test_image(name: &str) -> ImageAttachment {
    ImageAttachment {
        name: name.to_string(),
        mime_type: "image/png".to_string(),
        data_url: format!("data:image/png;base64,IMG_{}", name),
    }
}

#[test]
fn local_repeat_penalty_widens_repeat_last_n_when_unset_without_touching_cloud_or_explicit() {
    let active_unset = ModelParams {
        repeat_penalty: Some(1.06),
        repeat_last_n: None,
        ..ModelParams::default()
    };
    let mut local_obj = serde_json::Map::new();
    apply_model_params_to_payload(&mut local_obj, &active_unset, None, true);
    assert_eq!(
        local_obj.get("repeat_last_n"),
        Some(&serde_json::json!(DEFAULT_LOCAL_REPEAT_LAST_N))
    );

    let mut cloud_obj = serde_json::Map::new();
    apply_model_params_to_payload(&mut cloud_obj, &active_unset, None, false);
    assert!(!cloud_obj.contains_key("repeat_last_n"));

    let explicit = ModelParams {
        repeat_penalty: Some(1.06),
        repeat_last_n: Some(64),
        ..ModelParams::default()
    };
    let mut explicit_obj = serde_json::Map::new();
    apply_model_params_to_payload(&mut explicit_obj, &explicit, None, true);
    assert_eq!(explicit_obj.get("repeat_last_n"), Some(&serde_json::json!(64)));

    let neutral = ModelParams {
        repeat_penalty: Some(1.0),
        repeat_last_n: None,
        ..ModelParams::default()
    };
    let mut neutral_obj = serde_json::Map::new();
    apply_model_params_to_payload(&mut neutral_obj, &neutral, None, true);
    assert!(!neutral_obj.contains_key("repeat_last_n"));
}

#[test]
fn conversation_builder_omits_stale_images_and_keeps_recent_ones() {
    // 5 normalized user turns: turn 1 ("old photo") is 5 user turns back (> 4) so its image is
    // omitted, while turn 3 ("recent photo") is 3 user turns back (<= 4) so it stays visible
    // across 2 consecutive follow-up questions!
    let history = vec![
        make_test_msg("user", "old photo", vec![make_test_image("old.png")]),
        make_test_msg("assistant", "old answer", Vec::new()),
        make_test_msg("user", "topic 2", Vec::new()),
        make_test_msg("assistant", "answer 2", Vec::new()),
        make_test_msg("user", "recent photo", vec![make_test_image("new.png")]),
        make_test_msg("assistant", "new answer", Vec::new()),
        make_test_msg("user", "follow-up 1", Vec::new()),
        make_test_msg("assistant", "follow-up 1 answer", Vec::new()),
        make_test_msg("user", "follow-up 2", Vec::new()),
    ];
    let msgs = build_conversation_messages("sys", &history, "ja");
    assert_eq!(msgs[0]["role"], "system");
    // Index 1 in `msgs` is the old photo turn (5 user turns back): omitted as text placeholder
    assert!(msgs[1]["content"].is_string());
    let old_text = msgs[1]["content"].as_str().unwrap();
    assert!(old_text.contains("old photo"));
    assert!(old_text.contains("以前の添付画像 1 枚を省略"));
    // Index 5 in `msgs` is the recent photo turn (3 user turns back): image payload kept BEFORE text!
    assert!(msgs[5]["content"].is_array());
    assert_eq!(msgs[5]["content"][0]["type"], "image_url");
    assert_eq!(
        msgs[5]["content"][0]["image_url"]["url"],
        "data:image/png;base64,IMG_new.png"
    );
    assert_eq!(msgs[5]["content"][1]["type"], "text");
    assert_eq!(msgs[5]["content"][1]["text"], "recent photo");
}

#[test]
fn conversation_builder_adds_ui_language_prompt_for_image_only_turn() {
    let history = vec![make_test_msg("user", "", vec![make_test_image("tetris.png")])];

    let ja_msgs = build_conversation_messages("", &history, "ja");
    assert_eq!(ja_msgs.len(), 1);
    assert_eq!(ja_msgs[0]["content"][0]["type"], "image_url");
    assert_eq!(ja_msgs[0]["content"][1]["type"], "text");
    assert_eq!(
        ja_msgs[0]["content"][1]["text"],
        default_image_only_prompt("ja", 1)
    );

    let en_msgs = build_conversation_messages("", &history, "en");
    assert_eq!(
        en_msgs[0]["content"][1]["text"],
        default_image_only_prompt("en", 1)
    );
}

#[test]
fn conversation_builder_merges_consecutive_user_turns_and_skips_empty_assistant() {
    let history = vec![
        make_test_msg("user", "first part", Vec::new()),
        make_test_msg("assistant", "   ", Vec::new()),
        make_test_msg("user", "second part", Vec::new()),
        make_test_msg("user", "third part", Vec::new()),
        make_test_msg("assistant", "answer", Vec::new()),
    ];
    let msgs = build_conversation_messages("", &history, "ja");
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0]["role"], "user");
    assert_eq!(msgs[0]["content"], "first part\n\nsecond part\n\nthird part");
    assert_eq!(msgs[1]["role"], "assistant");
    assert_eq!(msgs[1]["content"], "answer");
}

/// Serves one SSE body per connection and returns the outcome plus every request body received.
async fn run_against_sse_bodies(
    bodies: Vec<&'static str>,
    params: ModelParams,
) -> (StreamOutcome, Vec<serde_json::Value>) {
    run_against_sse_bodies_in_mode(bodies, params, false).await
}

async fn run_against_sse_bodies_in_mode(
    bodies: Vec<&'static str>,
    params: ModelParams,
    agent_mode: bool,
) -> (StreamOutcome, Vec<serde_json::Value>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let requests_ref = std::sync::Arc::clone(&requests);
    let server = tokio::spawn(async move {
        for body in bodies {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 8192];
            let json = loop {
                let n = socket.read(&mut buf).await.unwrap();
                assert!(n > 0, "request ended early");
                raw.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&raw);
                if let Some((_, payload)) = text.split_once("\r\n\r\n") {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(payload) {
                        break v;
                    }
                }
            };
            requests_ref.lock().unwrap().push(json);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(resp.as_bytes()).await.unwrap();
        }
    });

    let client = crate::state::build_app_http_client();
    let (_tx, rx) = oneshot::channel();
    let outcome = stream_chat_completion_with_sink(
        |_| {},
        &client,
        &format!("http://{}", addr),
        "",
        "noahs-ark-9b",
        "sys",
        &[],
        "質問",
        &params,
        32768,
        agent_mode,
        false,
        "",
        PermissionLevel::Off,
        &[],
        0,
        "s-empty",
        "m-empty",
        rx,
    )
    .await;
    // An unexpected extra request hits the closed listener and turns the outcome into an Error;
    // a missing one leaves the server waiting, so fail instead of hanging.
    tokio::time::timeout(std::time::Duration::from_secs(5), server)
        .await
        .expect("fewer requests than expected")
        .unwrap();
    let seen = requests.lock().unwrap().clone();
    (outcome, seen)
}

const REASONING_ONLY_SSE: &str = "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"途中の計算\"}}]}\n\n\
     data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n\
     data: [DONE]\n\n";
const ANSWER_SSE: &str = "data: {\"choices\":[{\"delta\":{\"content\":\"回答です。\"}}]}\n\n\
     data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n\
     data: [DONE]\n\n";

#[tokio::test]
async fn e2e_reasoning_only_response_retries_once_with_thinking_off() {
    let params = ModelParams {
        reasoning_effort: Some("high".to_string()),
        ..ModelParams::default()
    };
    let (outcome, requests) =
        run_against_sse_bodies(vec![REASONING_ONLY_SSE, ANSWER_SSE], params).await;

    assert_eq!(outcome.content, "回答です。");
    assert_eq!(outcome.reasoning, "途中の計算");
    assert!(matches!(outcome.terminal_event, StreamEvent::Done { .. }));
    assert_eq!(requests.len(), 2);
    assert!(requests[0].get("chat_template_kwargs").is_none());
    assert_eq!(requests[0]["reasoning_effort"], "high");
    assert_eq!(requests[1]["chat_template_kwargs"]["enable_thinking"], false);
    assert!(requests[1].get("reasoning_effort").is_none());
    assert_eq!(requests[0]["messages"], requests[1]["messages"]);
}

#[tokio::test]
async fn e2e_reasoning_only_response_stops_after_a_single_retry() {
    let (outcome, requests) = run_against_sse_bodies(
        vec![REASONING_ONLY_SSE, REASONING_ONLY_SSE],
        ModelParams::default(),
    )
    .await;

    assert_eq!(requests.len(), 2);
    assert!(outcome.content.is_empty());
    assert!(!outcome.reasoning.is_empty());
    assert!(matches!(outcome.terminal_event, StreamEvent::Done { .. }));
}

#[test]
fn thinking_off_retry_only_applies_to_local_reasoning_without_an_answer() {
    use super::payload::should_retry_without_thinking as retry;
    assert!(retry(true, false, None, "", true));
    assert!(retry(true, false, Some(true), " \n", true));
    assert!(!retry(false, false, None, "", true), "cloud API");
    assert!(!retry(true, true, None, "", true), "already retried");
    assert!(!retry(true, false, Some(false), "", true), "already off");
    assert!(!retry(true, false, None, "回答", true), "has an answer");
    assert!(!retry(true, false, None, "", false), "no reasoning");
}

#[tokio::test]
async fn e2e_inline_think_without_an_answer_retries_and_keeps_the_answer_visible() {
    let closed = "data: {\"choices\":[{\"delta\":{\"content\":\"<think>途中の計算</think>\\n\"}}]}\n\n\
         data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n\
         data: [DONE]\n\n";
    let unclosed = "data: {\"choices\":[{\"delta\":{\"content\":\"<thought>途中の計算\"}}]}\n\n\
         data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n\n\
         data: [DONE]\n\n";
    for first in [closed, unclosed] {
        let (outcome, requests) =
            run_against_sse_bodies(vec![first, ANSWER_SSE], ModelParams::default()).await;
        assert_eq!(requests.len(), 2, "{first}");
        assert_eq!(requests[1]["chat_template_kwargs"]["enable_thinking"], false);
        assert_eq!(strip_think_blocks_for_history(&outcome.content), "回答です。");
    }

    // Inline thinking followed by an answer is complete: no second request
    let answered = "data: {\"choices\":[{\"delta\":{\"content\":\"<think>計算</think>回答です。\"}}]}\n\n\
         data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n\
         data: [DONE]\n\n";
    let (_, requests) = run_against_sse_bodies(vec![answered], ModelParams::default()).await;
    assert_eq!(requests.len(), 1);
}

#[tokio::test]
async fn e2e_thinking_off_retry_sums_token_usage_of_both_attempts() {
    let first = "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"計算\"}}]}\n\n\
         data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":40}}\n\n\
         data: [DONE]\n\n";
    let second = "data: {\"choices\":[{\"delta\":{\"content\":\"回答\"}}]}\n\n\
         data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":102,\"completion_tokens\":7}}\n\n\
         data: [DONE]\n\n";
    let (outcome, _) = run_against_sse_bodies(vec![first, second], ModelParams::default()).await;
    let metrics = outcome.metrics.expect("metrics");
    assert_eq!(metrics.prompt_tokens, Some(202));
    assert_eq!(metrics.completion_tokens, Some(47));
}

#[tokio::test]
async fn e2e_disconnect_on_a_later_request_is_an_error_despite_an_earlier_finish_reason() {
    let tool_call = "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call-1\",\"function\":{\"name\":\"update_plan\",\"arguments\":\"{}\"}}]}}]}\n\n\
         data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n\
         data: [DONE]\n\n";
    // The connection closes with neither a finish_reason nor [DONE]
    let cut_off = "data: {\"choices\":[{\"delta\":{\"content\":\"途中まで\"}}]}\n\n";
    for (first, agent_mode) in [(REASONING_ONLY_SSE, false), (tool_call, true)] {
        let (outcome, requests) = run_against_sse_bodies_in_mode(
            vec![first, cut_off],
            ModelParams::default(),
            agent_mode,
        )
        .await;
        assert_eq!(requests.len(), 2, "agent_mode={agent_mode}");
        assert!(outcome.content.contains("途中まで"));
        assert!(
            matches!(outcome.terminal_event, StreamEvent::Error { .. }),
            "agent_mode={agent_mode}: {:?}",
            outcome.terminal_event
        );
    }
}
