use super::filters::strip_think_blocks_for_history;
use crate::config::{ChatMessage, ImageAttachment, ModelParams};
use serde::Serialize;
use std::collections::HashSet;

/// Default local `repeat_last_n` window when `repeat_penalty` is active without an explicit
/// window. `llama.cpp` defaults to 64 tokens, which misses cross-turn copy loops.
pub(super) const DEFAULT_LOCAL_REPEAT_LAST_N: i32 = 512;

/// Keep raw base64 image payloads only for image-bearing turns inside the most recent N
/// normalized user turns (and at most K such turns), preventing stale images from burning
/// thousands of vision tokens across long chats while keeping multi-turn follow-ups working.
const MAX_HISTORY_IMAGE_USER_TURNS: usize = 4;
const MAX_HISTORY_IMAGE_TURNS: usize = 2;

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

/// Whether a step that ended with reasoning but no answer should be retried once with thinking off.
/// Local servers only: `enable_thinking` is a llama.cpp extension, and a silent second request to a
/// cloud API would be billed.
pub(super) fn should_retry_without_thinking(
    is_local: bool,
    already_retried: bool,
    enable_thinking: Option<bool>,
    visible_answer: &str,
    step_has_reasoning: bool,
) -> bool {
    is_local
        && !already_retried
        && enable_thinking != Some(false)
        && step_has_reasoning
        && visible_answer.trim().is_empty()
}

/// Force thinking off for the retry. `reasoning_effort` is dropped because it could turn it back on.
pub(super) fn disable_thinking_in_payload(obj: &mut serde_json::Map<String, serde_json::Value>) {
    obj.remove("reasoning_effort");
    obj.insert(
        "chat_template_kwargs".to_string(),
        serde_json::json!({ "enable_thinking": false }),
    );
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
        } else if params
            .repeat_penalty
            .is_some_and(|rp| (rp - 1.0).abs() > f64::EPSILON)
        {
            obj.insert(
                "repeat_last_n".to_string(),
                serde_json::json!(DEFAULT_LOCAL_REPEAT_LAST_N),
            );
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

    // Causal decoder-only VLMs (Qwen-VL / MiMo-VL / Gemma-3) require image tokens BEFORE prompt
    // text tokens so every token of the user's question can attend directly to the visual patches.
    let mut parts = Vec::with_capacity(images.len() + 1);
    for img in images {
        parts.push(OpenAiContentPart::ImageUrl {
            image_url: ImageUrlRef {
                url: &img.data_url,
            },
        });
    }
    if !text.is_empty() {
        parts.push(OpenAiContentPart::Text { text });
    }
    OpenAiMessage {
        role,
        content: OpenAiMessageContent::Parts(parts),
    }
}

/// Fallback text instruction sent in the outbound payload when the user submits images
/// without text, anchoring the model's reply language to the active UI language.
pub(super) fn default_image_only_prompt(ui_language: &str, image_count: usize) -> &'static str {
    let is_en = ui_language.trim().eq_ignore_ascii_case("en");
    if is_en {
        if image_count <= 1 {
            "Describe this image."
        } else {
            "Describe these images."
        }
    } else if image_count <= 1 {
        "この画像について日本語で簡潔に説明してください。"
    } else {
        "これらの画像について日本語で簡潔に説明してください。"
    }
}

fn omitted_images_placeholder(ui_language: &str, image_count: usize) -> String {
    let is_en = ui_language.trim().eq_ignore_ascii_case("en");
    if is_en {
        if image_count <= 1 {
            "[1 earlier image omitted]".to_string()
        } else {
            format!("[{} earlier images omitted]", image_count)
        }
    } else {
        format!("[以前の添付画像 {} 枚を省略]", image_count)
    }
}

struct NormalizedTurn {
    role: String,
    text: String,
    images: Vec<ImageAttachment>,
}

/// Build the outbound OpenAI `/v1/chat/completions` `messages` list from stored history:
/// 1. Drops empty assistant placeholders and merges consecutive same-role turns (such as
///    `user` -> `user` after an interrupted request) so strict chat templates stay balanced.
/// 2. Retains raw image payloads for up to 2 recent image-bearing turns within the last
///    4 normalized user turns (older images become compact text placeholders so DB/UI stay
///    intact while multi-turn follow-up questions on an image still see the image).
/// 3. Adds a UI-language prompt when a `user` turn contains images with empty text.
pub(super) fn build_conversation_messages(
    effective_system: &str,
    history: &[ChatMessage],
    ui_language: &str,
) -> Vec<serde_json::Value> {
    let mut turns: Vec<NormalizedTurn> = Vec::with_capacity(history.len());
    for msg in history {
        let text = if msg.role == "assistant" {
            strip_think_blocks_for_history(&msg.content)
        } else {
            msg.content.clone()
        };

        if msg.role == "assistant" && text.trim().is_empty() && msg.images.is_empty() {
            continue;
        }
        if msg.role == "user" && text.trim().is_empty() && msg.images.is_empty() {
            continue;
        }

        if let Some(prev) = turns.last_mut().filter(|prev| prev.role == msg.role) {
            if !text.trim().is_empty() {
                if !prev.text.trim().is_empty() {
                    prev.text.push_str("\n\n");
                }
                prev.text.push_str(&text);
            }
            prev.images.extend(msg.images.iter().cloned());
        } else {
            turns.push(NormalizedTurn {
                role: msg.role.clone(),
                text,
                images: msg.images.clone(),
            });
        }
    }

    let mut keep_images_at: HashSet<usize> = HashSet::new();
    let mut user_turns_seen = 0usize;
    for (idx, turn) in turns.iter().enumerate().rev() {
        if turn.role == "user" {
            user_turns_seen += 1;
            if user_turns_seen > MAX_HISTORY_IMAGE_USER_TURNS {
                break;
            }
        }
        if !turn.images.is_empty() && keep_images_at.len() < MAX_HISTORY_IMAGE_TURNS {
            keep_images_at.insert(idx);
        }
    }

    let mut conversation: Vec<serde_json::Value> = Vec::with_capacity(turns.len() + 4);
    if !effective_system.trim().is_empty() {
        conversation.push(
            serde_json::to_value(build_openai_message("system", effective_system, &[]))
                .unwrap_or_default(),
        );
    }
    for (idx, mut turn) in turns.into_iter().enumerate() {
        if !turn.images.is_empty() && !keep_images_at.contains(&idx) {
            let note = omitted_images_placeholder(ui_language, turn.images.len());
            if turn.text.trim().is_empty() {
                turn.text = note;
            } else {
                turn.text.push('\n');
                turn.text.push_str(&note);
            }
            turn.images.clear();
        }
        if turn.role == "user" && !turn.images.is_empty() && turn.text.trim().is_empty() {
            turn.text = default_image_only_prompt(ui_language, turn.images.len()).to_string();
        }
        conversation.push(
            serde_json::to_value(build_openai_message(&turn.role, &turn.text, &turn.images))
                .unwrap_or_default(),
        );
    }
    conversation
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
