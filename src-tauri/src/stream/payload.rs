use crate::config::{ImageAttachment, ModelParams};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub(super) struct ImageUrlRef<'a> {
    url: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(super) enum OpenAiContentPart<'a> {
    Text { text: &'a str },
    ImageUrl { image_url: ImageUrlRef<'a> },
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub(super) enum OpenAiMessageContent<'a> {
    Text(&'a str),
    Parts(Vec<OpenAiContentPart<'a>>),
}

#[derive(Debug, Serialize)]
pub(super) struct OpenAiMessage<'a> {
    role: &'a str,
    content: OpenAiMessageContent<'a>,
}

pub(super) fn apply_model_params_to_payload(
    obj: &mut serde_json::Map<String, serde_json::Value>,
    params: &ModelParams,
    grammar: Option<&str>,
    include_local_extensions: bool,
) {
    // OpenAI 標準互換フィールド（ローカル・クラウド共通）
    if let Some(v) = params.presence_penalty {
        obj.insert("presence_penalty".to_string(), serde_json::json!(v));
    }
    if let Some(v) = params.frequency_penalty {
        obj.insert("frequency_penalty".to_string(), serde_json::json!(v));
    }
    if let Some(v) = params.max_tokens {
        obj.insert("max_tokens".to_string(), serde_json::json!(v));
    }
    if let Some(v) = params.seed {
        obj.insert("seed".to_string(), serde_json::json!(v));
    }
    let clean_stops: Vec<&str> = params
        .stop
        .iter()
        .map(String::as_str)
        .filter(|s| !s.is_empty())
        .collect();
    if !clean_stops.is_empty() {
        obj.insert("stop".to_string(), serde_json::json!(clean_stops));
    }
    if let Some(ref effort) = params.reasoning_effort {
        let trimmed = effort.trim();
        if !trimmed.is_empty() {
            obj.insert("reasoning_effort".to_string(), serde_json::json!(trimmed));
        }
    }
    // OpenAI 互換 Structured Outputs (JSON Schema) — GBNF grammar 未指定時のみ付与（ローカル・クラウド共通）
    if grammar.is_none() {
        if let Some(ref schema_raw) = params.response_format_json_schema {
            let trimmed = schema_raw.trim();
            if !trimmed.is_empty() {
                if let Ok(schema_val) = serde_json::from_str::<serde_json::Value>(trimmed) {
                    if schema_val.is_object() {
                        obj.insert(
                            "response_format".to_string(),
                            serde_json::json!({
                                "type": "json_schema",
                                "json_schema": {
                                    "name": "structured_output",
                                    "strict": true,
                                    "schema": schema_val,
                                }
                            }),
                        );
                    }
                }
            }
        }
    }

    // llama.cpp / ローカルサーバー固有の拡張サンプラーは、ローカル／LAN 接続時のみ送信
    // （OpenAI / Gemini / Groq 等の厳格なクラウド API で HTTP 400 Unknown parameter を防ぐ）
    if include_local_extensions {
        if let Some(enabled) = params.enable_thinking {
            obj.insert(
                "chat_template_kwargs".to_string(),
                serde_json::json!({ "enable_thinking": enabled }),
            );
        }
        if let Some(v) = params.top_k {
            obj.insert("top_k".to_string(), serde_json::json!(v));
        }
        if let Some(v) = params.min_p {
            obj.insert("min_p".to_string(), serde_json::json!(v));
        }
        if let Some(v) = params.typical_p {
            obj.insert("typical_p".to_string(), serde_json::json!(v));
        }
        if let Some(v) = params.repeat_penalty {
            obj.insert("repeat_penalty".to_string(), serde_json::json!(v));
        }
        if let Some(v) = params.repeat_last_n {
            obj.insert("repeat_last_n".to_string(), serde_json::json!(v));
        }
        if let Some(v) = params.mirostat {
            obj.insert("mirostat".to_string(), serde_json::json!(v));
        }
        if let Some(v) = params.mirostat_tau {
            obj.insert("mirostat_tau".to_string(), serde_json::json!(v));
        }
        if let Some(v) = params.mirostat_eta {
            obj.insert("mirostat_eta".to_string(), serde_json::json!(v));
        }
        if let Some(v) = params.dry_multiplier {
            obj.insert("dry_multiplier".to_string(), serde_json::json!(v));
        }
        if let Some(v) = params.dry_base {
            obj.insert("dry_base".to_string(), serde_json::json!(v));
        }
        if let Some(v) = params.dry_allowed_length {
            obj.insert("dry_allowed_length".to_string(), serde_json::json!(v));
        }
        if let Some(v) = params.xtc_probability {
            obj.insert("xtc_probability".to_string(), serde_json::json!(v));
        }
        if let Some(v) = params.xtc_threshold {
            obj.insert("xtc_threshold".to_string(), serde_json::json!(v));
        }
        if let Some(g) = grammar {
            obj.insert("grammar".to_string(), serde_json::json!(g));
        }
    }
}

pub(super) fn build_openai_message<'a>(
    role: &'a str,
    text: &'a str,
    images: &'a [ImageAttachment],
) -> OpenAiMessage<'a> {
    // 画像がない通常メッセージは純粋文字列で送信（テキスト専用サーバーとの完全互換）
    if images.is_empty() {
        return OpenAiMessage {
            role,
            content: OpenAiMessageContent::Text(text),
        };
    }

    let mut parts = Vec::with_capacity(images.len() + 1);
    if !text.is_empty() {
        parts.push(OpenAiContentPart::Text { text });
    }
    for img in images {
        parts.push(OpenAiContentPart::ImageUrl {
            image_url: ImageUrlRef {
                url: &img.data_url,
            },
        });
    }
    OpenAiMessage {
        role,
        content: OpenAiMessageContent::Parts(parts),
    }
}

/// ローカル推論サーバーが `tools`（例: llama-server で `--jinja` 未指定）を HTTP 400/422/501 で拒否したか判定する
pub fn should_fallback_without_tools(status: u16, body: &str) -> bool {
    if !matches!(status, 400 | 422 | 501) {
        return false;
    }
    let lower = body.to_lowercase();
    ["tool", "jinja", "function", "unsupported", "not support"]
        .iter()
        .any(|kw| lower.contains(kw))
}
