use crate::config::{
    ChatMessage, CompareStreamEvent, ConnectionCheckResult, DiscoveredServer, FileCheckpoint,
    ImageAttachment, MessageMetrics, ModelParams, PermissionLevel, PlanStep, PlanStepStatus,
    StreamEvent, TaskProgress, ToolCallRecord,
};
use crate::shell::{
    classify_command_risk_with_extra, CommandApprovalRequest, CommandRisk, SharedCommandApprovals,
    COMMAND_APPROVAL_EVENT_NAME,
};
use crate::tools::{
    build_openai_tool_schemas, dispatch_agent_tool_detailed_with_approval,
    format_web_results_for_prompt, parse_update_plan_args, search_web_ddg, summarize_tool_activity,
};
use futures::StreamExt;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;
use tauri::{Emitter, Manager};
use tokio::sync::oneshot;

const MAX_AGENT_STEPS: usize = 8;

/// フロントエンドが購読するイベント名
pub const STREAM_EVENT_NAME: &str = "llm:stream";
pub const COMPARE_STREAM_EVENT_NAME: &str = "llm:compare-stream";

#[derive(Debug, Serialize)]
struct ImageUrlRef<'a> {
    url: &'a str,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum OpenAiContentPart<'a> {
    Text { text: &'a str },
    ImageUrl { image_url: ImageUrlRef<'a> },
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum OpenAiMessageContent<'a> {
    Text(&'a str),
    Parts(Vec<OpenAiContentPart<'a>>),
}

#[derive(Debug, Serialize)]
struct OpenAiMessage<'a> {
    role: &'a str,
    content: OpenAiMessageContent<'a>,
}

fn apply_model_params_to_payload(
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

    // llama.cpp / ローカルサーバー固有の拡張サンプラーは、ローカル／LAN 接続時のみ送信
    // （OpenAI / Gemini / Groq 等の厳格なクラウド API で HTTP 400 Unknown parameter を防ぐ）
    if include_local_extensions {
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

/// Strip inline `<think>...</think>`, `<thought>...</thought>`, and orphan leading `...</think>` blocks
/// from past assistant turns before sending multi-turn history back to the LLM (keeps SQLite intact for UI).
pub fn strip_think_blocks_for_history(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let lower = raw.to_ascii_lowercase();
    if !lower.contains("<think>")
        && !lower.contains("</think>")
        && !lower.contains("<thought>")
        && !lower.contains("</thought>")
    {
        return raw.to_string();
    }

    let mut cursor = 0usize;
    // Handle orphan leading closing tag (common when chat template injects `<think>\n` in generation prompt)
    for close_tag in ["</think>", "</thought>"] {
        let open_tag = if close_tag == "</think>" {
            "<think>"
        } else {
            "<thought>"
        };
        if let Some(close_idx) = lower[cursor..].find(close_tag).map(|i| cursor + i) {
            let open_before = lower[cursor..close_idx].contains(open_tag);
            if !open_before {
                cursor = close_idx + close_tag.len();
            }
        }
    }

    let mut out = String::with_capacity(raw.len());
    while cursor < raw.len() {
        let next_think = lower[cursor..].find("<think>").map(|i| (cursor + i, 7usize, "</think>"));
        let next_thought = lower[cursor..]
            .find("<thought>")
            .map(|i| (cursor + i, 9usize, "</thought>"));
        let next = match (next_think, next_thought) {
            (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
            (a, b) => a.or(b),
        };
        let Some((start, open_len, close_tag)) = next else {
            out.push_str(&raw[cursor..]);
            break;
        };
        out.push_str(&raw[cursor..start]);
        let body_start = start + open_len;
        if let Some(rel_end) = lower[body_start..].find(close_tag) {
            cursor = body_start + rel_end + close_tag.len();
        } else {
            // Unclosed trailing think block: omit from outbound history
            break;
        }
    }

    let cleaned_think = out.trim();
    let base = if cleaned_think.is_empty() {
        raw.trim()
    } else {
        cleaned_think
    };
    strip_raw_tool_call_tags(base)
}

/// 単純質問で進捗カードが誤爆しないための本格推論文字数しきい値
pub const MIN_PROGRESS_REASONING_CHARS: usize = 300;

/// 本文に紛れ込んだ生の `<tool_call>...</tool_call>`（未閉じ・孤立閉じタグ含む）を UTF-8 安全に完全除去する
pub fn strip_raw_tool_call_tags(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let lower = raw.to_ascii_lowercase();
    if !lower.contains("<tool_call") && !lower.contains("</tool_call>") {
        return raw.to_string();
    }

    let mut out = String::with_capacity(raw.len());
    let mut cursor = 0usize;
    while cursor < raw.len() {
        let next_open = lower[cursor..].find("<tool_call").map(|i| cursor + i);
        let next_orphan_close = lower[cursor..].find("</tool_call>").map(|i| cursor + i);

        match (next_open, next_orphan_close) {
            (None, None) => {
                out.push_str(&raw[cursor..]);
                break;
            }
            (None, Some(close_idx)) => {
                out.push_str(&raw[cursor..close_idx]);
                cursor = close_idx + "</tool_call>".len();
            }
            (Some(open_idx), Some(close_idx)) if close_idx < open_idx => {
                out.push_str(&raw[cursor..close_idx]);
                cursor = close_idx + "</tool_call>".len();
            }
            (Some(open_idx), _) => {
                out.push_str(&raw[cursor..open_idx]);
                // `<tool_call ...>` の閉じ `>` を確認
                let after_open = open_idx + "<tool_call".len();
                let Some(gt_rel) = lower[after_open..].find('>') else {
                    // 未完の開始タグ以降は末尾まで破棄
                    break;
                };
                let body_start = after_open + gt_rel + 1;
                if let Some(close_rel) = lower[body_start..].find("</tool_call>") {
                    cursor = body_start + close_rel + "</tool_call>".len();
                } else {
                    // 未閉じの `<tool_call>...` は末尾まで破棄
                    break;
                }
            }
        }
    }
    out.trim().to_string()
}

/// SSE ストリーム途中でチャンク境界を跨ぐ `<tool_call>...</tool_call>` をリアルタイム遮断するフィルタ
#[derive(Debug, Default)]
struct ToolCallStreamFilter {
    buf: String,
    in_tag: bool,
    pub saw_tool_call_tag: bool,
}

impl ToolCallStreamFilter {
    fn new() -> Self {
        Self::default()
    }

    fn push(&mut self, delta: &str) -> String {
        if delta.is_empty() {
            return String::new();
        }
        self.buf.push_str(delta);
        let mut emit = String::new();

        loop {
            let lower = self.buf.to_ascii_lowercase();
            if self.in_tag {
                if let Some(close_idx) = lower.find("</tool_call>") {
                    let end = close_idx + "</tool_call>".len();
                    self.buf.drain(..end);
                    self.in_tag = false;
                    continue;
                }
                // `</tool_call>` の途中一致に備えて末尾 12 バイトだけ保持
                if self.buf.len() > 16 {
                    let mut cut = self.buf.len() - 12;
                    while cut < self.buf.len() && !self.buf.is_char_boundary(cut) {
                        cut += 1;
                    }
                    self.buf.drain(..cut);
                }
                break;
            } else {
                // 孤立 `</tool_call>` を除去
                if let Some(close_idx) = lower.find("</tool_call>") {
                    let open_idx = lower.find("<tool_call");
                    if open_idx.is_none() || close_idx < open_idx.unwrap() {
                        emit.push_str(&self.buf[..close_idx]);
                        self.buf.drain(..close_idx + "</tool_call>".len());
                        self.saw_tool_call_tag = true;
                        continue;
                    }
                }
                if let Some(open_idx) = lower.find("<tool_call") {
                    emit.push_str(&self.buf[..open_idx]);
                    self.buf.drain(..open_idx);
                    self.in_tag = true;
                    self.saw_tool_call_tag = true;
                    continue;
                }
                // チャンク末尾に `<` から始まる未完タグ断片がある場合は次チャンクまで保留
                if let Some(lt_idx) = self.buf.rfind('<') {
                    let tail = &lower[lt_idx..];
                    let maybe_open = "<tool_call".starts_with(tail) || tail.starts_with("<tool_call");
                    let maybe_close = "</tool_call>".starts_with(tail);
                    if maybe_open || maybe_close {
                        emit.push_str(&self.buf[..lt_idx]);
                        self.buf.drain(..lt_idx);
                        break;
                    }
                }
                emit.push_str(&self.buf);
                self.buf.clear();
                break;
            }
        }
        emit
    }

    fn finish(&mut self) -> String {
        if self.in_tag {
            self.buf.clear();
            return String::new();
        }
        let rest = std::mem::take(&mut self.buf);
        strip_raw_tool_call_tags(&rest)
    }
}

fn build_openai_message<'a>(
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
    },
    Done,
}

/// SSE 1行分の最大バッファサイズ（非改行レスポンスによる OOM 防止: 4 MiB）
const MAX_SSE_LINE_BYTES: usize = 4 * 1024 * 1024;
/// IPC で返す HTTP エラー本文の最大文字数
const MAX_ERROR_BODY_CHARS: usize = 2048;

fn truncate_chars(input: &str, max_chars: usize) -> String {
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

            if prompt_tokens.is_some() || completion_tokens.is_some() || tokens_per_second.is_some()
            {
                out.push(SseDelta::Usage {
                    prompt_tokens,
                    completion_tokens,
                    tokens_per_second,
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

/// 実行中ターンのライブ作業計画＆自動フェーズ要約トラッカー
/// 単純な 1 問 1 答では一切表示せず、モデル判断 (`update_plan`) または実作業フェーズ（RAG/Web/ツール/本格推論）発生時のみ有効化する
#[derive(Debug, Clone)]
pub struct ProgressTracker {
    manual_plan_active: bool,
    has_work_phase: bool,
    progress: TaskProgress,
}

impl ProgressTracker {
    pub fn new(rag_source_count: usize) -> Self {
        let mut steps = Vec::new();
        let mut focus = String::new();
        let has_work_phase = rag_source_count > 0;
        if has_work_phase {
            let label = format!("ローカル RAG から関連知識を検索 ({}件)", rag_source_count);
            focus = label.clone();
            steps.push(PlanStep {
                title: label,
                status: PlanStepStatus::Done,
            });
        }
        Self {
            manual_plan_active: false,
            has_work_phase,
            progress: TaskProgress {
                focus,
                steps,
                auto_generated: true,
            },
        }
    }

    pub fn is_manual(&self) -> bool {
        self.manual_plan_active
    }

    pub fn is_active(&self) -> bool {
        self.manual_plan_active || self.has_work_phase
    }

    pub fn snapshot(&self) -> Option<TaskProgress> {
        if !self.is_active() || (self.progress.steps.is_empty() && self.progress.focus.is_empty()) {
            None
        } else {
            Some(self.progress.clone())
        }
    }

    /// モデル明示呼び出し (`update_plan`) で計画全体を上書き反映
    pub fn apply_manual_plan(&mut self, plan: TaskProgress) {
        self.manual_plan_active = true;
        self.has_work_phase = true;
        self.progress = plan;
    }

    /// 自動要約モード時に新しい実行ステップを開始（`is_work_phase = true` で RAG/Web/ツール/推論等の実作業として表示を有効化）
    pub fn start_auto_step_with_flag(
        &mut self,
        title: String,
        focus: String,
        is_work_phase: bool,
    ) -> Option<usize> {
        if self.manual_plan_active {
            return None;
        }
        if is_work_phase {
            self.has_work_phase = true;
        }
        if !self.has_work_phase {
            return None;
        }
        // 直近の同名ステップが既に進行中なら重複追加しない
        if let Some((idx, last)) = self.progress.steps.iter().enumerate().next_back() {
            if last.title == title && last.status == PlanStepStatus::InProgress {
                self.progress.focus = focus;
                return Some(idx);
            }
        }
        for s in &mut self.progress.steps {
            if s.status == PlanStepStatus::InProgress {
                s.status = PlanStepStatus::Done;
            }
        }
        self.progress.focus = focus;
        if self.progress.steps.len() >= 12 {
            if let Some(last) = self.progress.steps.last_mut() {
                last.title = title;
                last.status = PlanStepStatus::InProgress;
                return Some(self.progress.steps.len() - 1);
            }
        }
        self.progress.steps.push(PlanStep {
            title,
            status: PlanStepStatus::InProgress,
        });
        Some(self.progress.steps.len() - 1)
    }

    /// 実作業ステップ（ツール・Web検索・推論等）を開始する簡易ラッパー
    pub fn start_auto_step(&mut self, title: String, focus: String) -> Option<usize> {
        self.start_auto_step_with_flag(title, focus, true)
    }

    /// 既に実作業フェーズが発動している場合のみ最終回答ステップを追記する（単純な雑談・1問1答では発動しない）
    pub fn start_answer_if_active(&mut self) -> Option<usize> {
        self.start_auto_step_with_flag("回答を生成".to_string(), "回答を作成中...".to_string(), false)
    }

    pub fn finish_auto_step(&mut self, idx: Option<usize>, ok: bool) {
        if self.manual_plan_active {
            return;
        }
        if let Some(i) = idx {
            if let Some(step) = self.progress.steps.get_mut(i) {
                step.status = if ok {
                    PlanStepStatus::Done
                } else {
                    PlanStepStatus::Failed
                };
            }
        }
    }

    pub fn finalize_done(&mut self) {
        self.finalize_with_outcome(false);
    }

    pub fn finalize_with_outcome(&mut self, all_tools_failed: bool) {
        if !self.is_active() || self.progress.steps.is_empty() {
            return;
        }
        // Resolve any leftover InProgress steps so a finished turn never stays stuck spinning
        for s in &mut self.progress.steps {
            if s.status == PlanStepStatus::InProgress {
                s.status = if all_tools_failed {
                    PlanStepStatus::Failed
                } else {
                    PlanStepStatus::Done
                };
            }
        }
        let done_cnt = self
            .progress
            .steps
            .iter()
            .filter(|s| s.status == PlanStepStatus::Done)
            .count();
        let total = self.progress.steps.len();
        self.progress.focus = if done_cnt == total {
            format!("完了 ({}/{} ステップ)", done_cnt, total)
        } else {
            format!("終了 ({}/{} 完了)", done_cnt, total)
        };
    }

    pub fn into_option(self) -> Option<TaskProgress> {
        if !self.is_active() || self.progress.steps.is_empty() {
            None
        } else {
            Some(self.progress)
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

fn build_metrics(
    started_at: Instant,
    ttft_ms: Option<u64>,
    prompt_tokens: Option<u32>,
    completion_tokens: Option<u32>,
    server_tps: Option<f64>,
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
    session_id: &str,
    message_id: &str,
    abort_rx: oneshot::Receiver<()>,
) -> StreamOutcome {
    let approvals = app
        .try_state::<SharedCommandApprovals>()
        .map(|s| Arc::clone(s.inner()));
    let app_for_approval = app.clone();
    stream_chat_completion_with_sink_and_approval(
        |ev| {
            let _ = app.emit(STREAM_EVENT_NAME, &ev);
        },
        approvals,
        move |req| {
            let _ = app_for_approval.emit(COMMAND_APPROVAL_EVENT_NAME, &req);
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
        session_id,
        message_id,
        abort_rx,
    )
    .await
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
    mut abort_rx: oneshot::Receiver<()>,
) -> StreamOutcome
where
    F: Fn(StreamEvent),
    A: Fn(CommandApprovalRequest),
{
    let started_at = Instant::now();
    let url = crate::config::build_openai_endpoint(api_url, "chat/completions");
    let include_local_extensions = crate::config::is_local_llm_endpoint(api_url);

    let mut content_acc = String::new();
    let mut reasoning_acc = String::new();
    let mut tool_records: Vec<ToolCallRecord> = Vec::new();
    let mut file_checkpoints: Vec<FileCheckpoint> = Vec::new();
    let mut tracker = ProgressTracker::new(rag_source_count);
    let mut ttft_ms: Option<u64> = None;
    let mut prompt_tokens: Option<u32> = None;
    let mut completion_tokens: Option<u32> = None;
    let mut server_tps: Option<f64> = None;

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
            summarize_tool_activity(
                "web_search",
                &serde_json::json!({ "query": last_user_query }),
            ),
            "Web 検索で最新情報を収集中...".to_string(),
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
                        "検索結果なし".to_string()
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
    let mut conversation: Vec<serde_json::Value> = Vec::with_capacity(history.len() + 4);
    if !effective_system.trim().is_empty() {
        conversation.push(
            serde_json::to_value(build_openai_message("system", &effective_system, &[]))
                .unwrap_or_default(),
        );
    }
    for msg in history {
        if msg.role == "assistant" {
            let cleaned = strip_think_blocks_for_history(&msg.content);
            conversation.push(
                serde_json::to_value(build_openai_message(&msg.role, &cleaned, &msg.images))
                    .unwrap_or_default(),
            );
        } else {
            conversation.push(
                serde_json::to_value(build_openai_message(&msg.role, &msg.content, &msg.images))
                    .unwrap_or_default(),
            );
        }
    }

    let grammar = params
        .grammar
        .as_deref()
        .map(str::trim)
        .filter(|g| !g.is_empty());

    // GBNF grammar 明示時は llama-server の grammar+tools 競合 (HTTP 400) を防ぐため tools を付与しない
    let tools_schema = if agent_mode && grammar.is_none() {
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
            if allow_tools_this_step {
                obj.insert("tools".to_string(), serde_json::json!(tools_schema));
                obj.insert("tool_choice".to_string(), serde_json::json!("auto"));
            }
        }

        let mut req = client.post(&url).json(&payload);
        if !api_key.trim().is_empty() {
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
        let mut step_content = String::new();
        let mut step_reasoning_notified = false;
        let mut step_answer_notified = false;
        let mut pending_tools: BTreeMap<usize, (String, String, String)> = BTreeMap::new();

        loop {
            tokio::select! {
                _ = &mut abort_rx => {
                    let metrics = if !content_acc.is_empty() || !reasoning_acc.is_empty() {
                        Some(build_metrics(started_at, ttft_ms, prompt_tokens, completion_tokens, server_tps))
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
                                        reasoning_acc.push_str(&text);
                                        // 本格推論（300文字以上）のみ進捗カードへ推論フェーズを表示（単純 1 問 1 答の短思考では出さない）
                                        if !step_reasoning_notified
                                            && reasoning_acc.chars().count() >= MIN_PROGRESS_REASONING_CHARS
                                        {
                                            step_reasoning_notified = true;
                                            if tracker.start_auto_step(
                                                "推論・方針を整理".to_string(),
                                                "思考プロセスを推論中...".to_string(),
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
                                    SseDelta::Usage { prompt_tokens: pt, completion_tokens: ct, tokens_per_second: tps } => {
                                        if pt.is_some() { prompt_tokens = pt; }
                                        if ct.is_some() { completion_tokens = ct; }
                                        if tps.is_some() { server_tps = tps; }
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
                                        reasoning_acc.push_str(&text);
                                        emit_event(StreamEvent::Reasoning {
                                            session_id: session_id.to_string(),
                                            message_id: message_id.to_string(),
                                            delta: text,
                                        });
                                    }
                                    SseDelta::ToolCallChunk { index, id, name, arguments_delta } => {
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
                                    SseDelta::Usage { prompt_tokens: pt, completion_tokens: ct, tokens_per_second: tps } => {
                                        if pt.is_some() { prompt_tokens = pt; }
                                        if ct.is_some() { completion_tokens = ct; }
                                        if tps.is_some() { server_tps = tps; }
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
                let result_msg = match parse_update_plan_args(&parsed_args) {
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

            let auto_label = summarize_tool_activity(&tool_name, &parsed_args);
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

    let metrics = Some(build_metrics(
        started_at,
        ttft_ms,
        prompt_tokens,
        completion_tokens,
        server_tps,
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
    messages.push(build_openai_message("user", &prompt, &images));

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
    if !api_key.trim().is_empty() {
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
                                    let _ = app.emit(COMPARE_STREAM_EVENT_NAME, &CompareStreamEvent::Chunk {
                                        slot: slot.clone(),
                                        delta: text,
                                    });
                                }
                                SseDelta::Reasoning(text) => {
                                    if ttft_ms.is_none() {
                                        ttft_ms = Some(started_at.elapsed().as_millis() as u64);
                                    }
                                    let _ = app.emit(COMPARE_STREAM_EVENT_NAME, &CompareStreamEvent::Reasoning {
                                        slot: slot.clone(),
                                        delta: text,
                                    });
                                }
                                SseDelta::Usage { prompt_tokens: pt, completion_tokens: ct, tokens_per_second: tps } => {
                                    if pt.is_some() { prompt_tokens = pt; }
                                    if ct.is_some() { completion_tokens = ct; }
                                    if tps.is_some() { server_tps = tps; }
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

    let metrics = Some(build_metrics(
        started_at,
        ttft_ms,
        prompt_tokens,
        completion_tokens,
        server_tps,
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

pub async fn fetch_models(
    client: &reqwest::Client,
    api_url: &str,
    api_key: &str,
) -> Result<Vec<String>, String> {
    let url = crate::config::build_openai_endpoint(api_url, "models");
    let mut req = client.get(&url).timeout(std::time::Duration::from_secs(10));
    if !api_key.trim().is_empty() {
        req = req.bearer_auth(api_key.trim());
    }

    let response = req
        .send()
        .await
        .map_err(|e| format!("Failed to fetch models from {}: {}", url, e))?;

    if !response.status().is_success() {
        return Err(format!("Model list API error: {}", response.status()));
    }

    let json = response
        .json::<serde_json::Value>()
        .await
        .map_err(|e| format!("Invalid JSON from /v1/models: {}", e))?;

    let models = json
        .get("data")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m.get("id").and_then(|id| id.as_str()))
                .map(String::from)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Ok(models)
}

/// `llama-server` 等の `/props` エンドポイントから実効 `n_ctx` を安全にプローブする
/// （非対応の LM Studio / OpenAI 互換 API では無音で `None` を返す）
pub async fn probe_server_props_ctx(
    client: &reqwest::Client,
    api_url: &str,
    api_key: &str,
) -> Option<u32> {
    let url = format!("{}/props", crate::config::strip_trailing_v1(api_url));
    let mut req = client
        .get(&url)
        .timeout(std::time::Duration::from_millis(1200));
    if !api_key.trim().is_empty() {
        req = req.bearer_auth(api_key.trim());
    }
    let resp = req.send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json = resp.json::<serde_json::Value>().await.ok()?;
    let n_ctx = json
        .get("default_generation_settings")
        .and_then(|s| s.get("n_ctx"))
        .or_else(|| json.get("n_ctx"))
        .and_then(|v| v.as_u64())?;
    if (256..=2_097_152).contains(&n_ctx) {
        Some(n_ctx as u32)
    } else {
        None
    }
}

pub async fn test_connection(
    client: &reqwest::Client,
    api_url: &str,
    api_key: &str,
) -> ConnectionCheckResult {
    let start = Instant::now();
    match fetch_models(client, api_url, api_key).await {
        Ok(models) => {
            let latency_ms = start.elapsed().as_millis() as u64;
            let server_ctx_size = probe_server_props_ctx(client, api_url, api_key).await;
            ConnectionCheckResult {
                ok: true,
                latency_ms,
                model_count: models.len(),
                models,
                error: None,
                server_ctx_size,
            }
        }
        Err(err) => ConnectionCheckResult {
            ok: false,
            latency_ms: start.elapsed().as_millis() as u64,
            model_count: 0,
            models: Vec::new(),
            error: Some(err),
            server_ctx_size: None,
        },
    }
}

/// 標準公開ポート（3-Tier 9B:1235 / llama-server:8080 / LM Studio:1234 / Ollama:11434）を並列チェックし、稼働中のローカル推論サーバーを自動検出する
/// （1236 は 126M 意図ルーター専用のためメイン候補から意図的に除外）
pub async fn discover_local_servers(client: &reqwest::Client) -> Vec<DiscoveredServer> {
    let candidates = [
        ("3-Tier 9B (1235)", "http://127.0.0.1:1235"),
        ("llama-server", "http://127.0.0.1:8080"),
        ("LM Studio", "http://127.0.0.1:1234"),
        ("Ollama", "http://127.0.0.1:11434"),
    ];

    let probe = |label: &'static str, url: &'static str| async move {
        let start = Instant::now();
        let target = format!("{}/v1/models", url);
        let resp = tokio::time::timeout(
            std::time::Duration::from_millis(1200),
            client.get(&target).send(),
        )
        .await
        .ok()?
        .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let latency_ms = start.elapsed().as_millis() as u64;
        let json = resp.json::<serde_json::Value>().await.ok()?;
        let models = json
            .get("data")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|m| m.get("id").and_then(|id| id.as_str()))
                    .map(String::from)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let server_ctx_size = probe_server_props_ctx(client, url, "").await;

        Some(DiscoveredServer {
            label: label.to_string(),
            api_url: url.to_string(),
            latency_ms,
            models,
            server_ctx_size,
        })
    };

    let (r0, r1, r2, r3) = tokio::join!(
        probe(candidates[0].0, candidates[0].1),
        probe(candidates[1].0, candidates[1].1),
        probe(candidates[2].0, candidates[2].1),
        probe(candidates[3].0, candidates[3].1),
    );

    [r0, r1, r2, r3].into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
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
        assert_eq!(vision_json["content"][0]["type"], "text");
        assert_eq!(vision_json["content"][1]["type"], "image_url");
        assert_eq!(
            vision_json["content"][1]["image_url"]["url"],
            "data:image/png;base64,AAAA"
        );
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
    }
}
