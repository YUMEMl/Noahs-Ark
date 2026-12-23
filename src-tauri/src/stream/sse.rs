use crate::config::{FileCheckpoint, MessageMetrics, StreamEvent, TaskProgress, ToolCallRecord};
use std::time::Instant;

/// SSE 1行分から抽出したデルタ
#[derive(Debug, Clone, PartialEq)]
pub enum SseDelta {
    Content(String),
    Reasoning(String),
    ToolCallChunk {
        index: usize,
        id: Option<String>,
        name: Option<String>,
        arguments_delta: Option<String>,
    },
    FinishReason(String),
    Usage {
        prompt_tokens: Option<u32>,
        completion_tokens: Option<u32>,
        tokens_per_second: Option<f64>,
        cached_tokens: Option<u32>,
    },
    Done,
}

/// SSE 1行分の最大バッファサイズ（非改行レスポンスによる OOM 防止: 4 MiB）
pub(super) const MAX_SSE_LINE_BYTES: usize = 4 * 1024 * 1024;
/// IPC で返す HTTP エラー本文の最大文字数
pub(super) const MAX_ERROR_BODY_CHARS: usize = 2048;

pub(super) fn truncate_chars(input: &str, max_chars: usize) -> String {
    let mut chars = input.chars();
    let taken: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}... (truncated)", taken)
    } else {
        taken
    }
}

/// UTF-8 マルチバイト文字や JSON の TCP チャンク分断に安全な SSE 行パーサー
#[derive(Default)]
pub struct SseLineParser {
    buffer: Vec<u8>,
}

impl SseLineParser {
    pub fn new() -> Self {
        Self { buffer: Vec::new() }
    }

    pub fn push_bytes(&mut self, bytes: &[u8]) -> Vec<SseDelta> {
        self.buffer.extend_from_slice(bytes);
        let mut out = Vec::new();

        while let Some(pos) = self.buffer.iter().position(|&b| b == b'\n') {
            let mut line_bytes: Vec<u8> = self.buffer.drain(..=pos).collect();
            while matches!(line_bytes.last(), Some(b'\n' | b'\r')) {
                line_bytes.pop();
            }
            if !line_bytes.is_empty() {
                let line = String::from_utf8_lossy(&line_bytes);
                Self::parse_line(&line, &mut out);
            }
        }

        // 改行を含まない異常レスポンスによる無制限メモリ膨張を防止
        if self.buffer.len() > MAX_SSE_LINE_BYTES {
            self.buffer.clear();
        }
        out
    }

    pub fn finish(&mut self) -> Vec<SseDelta> {
        let mut out = Vec::new();
        if !self.buffer.is_empty() {
            while matches!(self.buffer.last(), Some(b'\n' | b'\r')) {
                self.buffer.pop();
            }
            if !self.buffer.is_empty() {
                let line = String::from_utf8_lossy(&self.buffer);
                Self::parse_line(&line, &mut out);
            }
            self.buffer.clear();
        }
        out
    }

    fn parse_line(line: &str, out: &mut Vec<SseDelta>) {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(':') {
            return;
        }

        let payload = match trimmed.strip_prefix("data:") {
            Some(rest) => rest.trim(),
            None => return,
        };

        if payload == "[DONE]" {
            out.push(SseDelta::Done);
            return;
        }

        let Ok(value) = serde_json::from_str::<serde_json::Value>(payload) else {
            return;
        };

        let usage = value.get("usage");
        let timings = value.get("timings");
        let stats = value.get("stats");
        if usage.is_some() || timings.is_some() || stats.is_some() {
            let prompt_tokens = usage
                .and_then(|u| u.get("prompt_tokens"))
                .or_else(|| timings.and_then(|t| t.get("prompt_n")))
                .or_else(|| stats.and_then(|s| s.get("prompt_tokens_count")))
                .and_then(|v| v.as_u64())
                .map(|n| n as u32);
            let completion_tokens = usage
                .and_then(|u| u.get("completion_tokens"))
                .or_else(|| timings.and_then(|t| t.get("predicted_n")))
                .or_else(|| stats.and_then(|s| s.get("predicted_tokens_count")))
                .and_then(|v| v.as_u64())
                .map(|n| n as u32);
            let tokens_per_second = timings
                .and_then(|t| t.get("predicted_per_second"))
                .or_else(|| stats.and_then(|s| s.get("tokens_per_second")))
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite() && *v > 0.0);
            let cached_tokens = timings
                .and_then(|t| t.get("cache_n"))
                .or_else(|| {
                    usage
                        .and_then(|u| u.get("prompt_tokens_details"))
                        .and_then(|d| d.get("cached_tokens"))
                })
                .and_then(|v| v.as_u64())
                .map(|n| n as u32);

            if prompt_tokens.is_some()
                || completion_tokens.is_some()
                || tokens_per_second.is_some()
                || cached_tokens.is_some()
            {
                out.push(SseDelta::Usage {
                    prompt_tokens,
                    completion_tokens,
                    tokens_per_second,
                    cached_tokens,
                });
            }
        }

        let Some(choice) = value
            .get("choices")
            .and_then(|c| c.as_array())
            .and_then(|arr| arr.first())
        else {
            return;
        };

        if let Some(delta) = choice.get("delta") {
            if let Some(reasoning) = delta
                .get("reasoning_content")
                .or_else(|| delta.get("reasoning"))
                .and_then(|v| v.as_str())
            {
                if !reasoning.is_empty() {
                    out.push(SseDelta::Reasoning(reasoning.to_string()));
                }
            }
            if let Some(content) = delta.get("content").and_then(|v| v.as_str()) {
                if !content.is_empty() {
                    out.push(SseDelta::Content(content.to_string()));
                }
            }
            if let Some(tc_arr) = delta.get("tool_calls").and_then(|v| v.as_array()) {
                Self::extract_tool_call_chunks(tc_arr, out);
            }
        } else if let Some(msg) = choice.get("message") {
            if let Some(reasoning) = msg
                .get("reasoning_content")
                .or_else(|| msg.get("reasoning"))
                .and_then(|v| v.as_str())
            {
                if !reasoning.is_empty() {
                    out.push(SseDelta::Reasoning(reasoning.to_string()));
                }
            }
            if let Some(content) = msg.get("content").and_then(|v| v.as_str()) {
                if !content.is_empty() {
                    out.push(SseDelta::Content(content.to_string()));
                }
            }
            if let Some(tc_arr) = msg.get("tool_calls").and_then(|v| v.as_array()) {
                Self::extract_tool_call_chunks(tc_arr, out);
            }
        }

        if let Some(reason) = choice.get("finish_reason").and_then(|v| v.as_str()) {
            if !reason.is_empty() {
                out.push(SseDelta::FinishReason(reason.to_string()));
            }
        }
    }

    fn extract_tool_call_chunks(tc_arr: &[serde_json::Value], out: &mut Vec<SseDelta>) {
        for (arr_idx, tc) in tc_arr.iter().enumerate() {
            let index = tc
                .get("index")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize)
                .unwrap_or(arr_idx);
            let id = tc.get("id").and_then(|v| v.as_str()).map(String::from);
            let func = tc.get("function");
            let name = func
                .and_then(|f| f.get("name"))
                .and_then(|v| v.as_str())
                .map(String::from);
            // OpenAI 文字列形式に加えて Ollama 等の JSON オブジェクト形式 arguments にも対応
            let arguments_delta = func.and_then(|f| f.get("arguments")).and_then(|v| {
                if let Some(s) = v.as_str() {
                    Some(s.to_string())
                } else if v.is_object() || v.is_array() {
                    Some(v.to_string())
                } else {
                    None
                }
            });
            if id.is_some() || name.is_some() || arguments_delta.is_some() {
                out.push(SseDelta::ToolCallChunk {
                    index,
                    id,
                    name,
                    arguments_delta,
                });
            }
        }
    }
}

pub struct StreamOutcome {
    pub content: String,
    pub reasoning: String,
    pub metrics: Option<MessageMetrics>,
    pub tool_calls: Vec<ToolCallRecord>,
    pub file_checkpoints: Vec<FileCheckpoint>,
    pub task_progress: Option<TaskProgress>,
    /// Terminal IPC event (Done / Aborted / Error) emitted strictly AFTER AppState + SQLite commit.
    pub terminal_event: StreamEvent,
}

/// Sum two optional token counts, keeping `None` only when neither attempt reported one.
pub(super) fn add_token_counts(a: Option<u32>, b: Option<u32>) -> Option<u32> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.saturating_add(y)),
        (x, y) => x.or(y),
    }
}

pub(super) fn build_metrics(
    started_at: Instant,
    ttft_ms: Option<u64>,
    prompt_tokens: Option<u32>,
    completion_tokens: Option<u32>,
    server_tps: Option<f64>,
    thinking_ms: Option<u64>,
    cached_tokens: Option<u32>,
) -> MessageMetrics {
    let duration_ms = started_at.elapsed().as_millis() as u64;
    let tokens_per_second = server_tps.or_else(|| {
        let comp = completion_tokens?;
        let gen_ms = duration_ms.saturating_sub(ttft_ms.unwrap_or(0)).max(1);
        let tps = (comp as f64) / (gen_ms as f64 / 1000.0);
        if tps.is_finite() && tps > 0.0 {
            Some((tps * 10.0).round() / 10.0)
        } else {
            None
        }
    });

    MessageMetrics {
        ttft_ms,
        duration_ms,
        prompt_tokens,
        completion_tokens,
        tokens_per_second,
        thinking_ms,
        cached_tokens,
    }
}
