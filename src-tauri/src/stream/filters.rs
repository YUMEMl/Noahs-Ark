use crate::config::{PlanStep, PlanStepStatus, TaskProgress};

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

    let (visible, _) = split_visible_answer(raw);
    let cleaned_think = visible.trim();
    let base = if cleaned_think.is_empty() {
        raw.trim()
    } else {
        cleaned_think
    };
    strip_raw_tool_call_tags(base)
}

/// Text outside inline think blocks, plus the closing tag still missing if the last block never closed.
pub(super) fn split_visible_answer(raw: &str) -> (String, Option<&'static str>) {
    let lower = raw.to_ascii_lowercase();
    let mut cursor = 0usize;
    let mut unclosed = None;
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
            // Unclosed trailing think block: not part of the visible answer
            unclosed = Some(close_tag);
            break;
        }
    }

    (out, unclosed)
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
pub(super) struct ToolCallStreamFilter {
    buf: String,
    in_tag: bool,
    pub saw_tool_call_tag: bool,
}

impl ToolCallStreamFilter {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn push(&mut self, delta: &str) -> String {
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
                    if open_idx.is_none_or(|open| close_idx < open) {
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

    pub(super) fn finish(&mut self) -> String {
        if self.in_tag {
            self.buf.clear();
            return String::new();
        }
        let rest = std::mem::take(&mut self.buf);
        strip_raw_tool_call_tags(&rest)
    }
}

/// 実行中ターンのライブ作業計画＆自動フェーズ要約トラッカー
/// 単純な 1 問 1 答では一切表示せず、モデル判断 (`update_plan`) または実作業フェーズ（RAG/Web/ツール/本格推論）発生時のみ有効化する
#[derive(Debug, Clone)]
pub struct ProgressTracker {
    manual_plan_active: bool,
    has_work_phase: bool,
    is_en: bool,
    progress: TaskProgress,
}

impl ProgressTracker {
    pub fn new(rag_source_count: usize) -> Self {
        Self::new_with_lang(rag_source_count, "ja")
    }

    pub fn new_with_lang(rag_source_count: usize, language: &str) -> Self {
        let is_en = language.trim().eq_ignore_ascii_case("en");
        let mut steps = Vec::new();
        let mut focus = String::new();
        let has_work_phase = rag_source_count > 0;
        if has_work_phase {
            let label = if is_en {
                format!(
                    "Retrieved {} local RAG source{}",
                    rag_source_count,
                    if rag_source_count == 1 { "" } else { "s" }
                )
            } else {
                format!("ローカル RAG から関連知識を検索 ({}件)", rag_source_count)
            };
            focus = label.clone();
            steps.push(PlanStep {
                title: label,
                status: PlanStepStatus::Done,
            });
        }
        Self {
            manual_plan_active: false,
            has_work_phase,
            is_en,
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
        let (title, focus) = if self.is_en {
            ("Generate response".to_string(), "Drafting response...".to_string())
        } else {
            ("回答を生成".to_string(), "回答を作成中...".to_string())
        };
        self.start_auto_step_with_flag(title, focus, false)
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
        self.progress.focus = if self.is_en {
            if done_cnt == total {
                format!(
                    "Completed ({}/{} {})",
                    done_cnt,
                    total,
                    if total == 1 { "step" } else { "steps" }
                )
            } else {
                format!("Finished ({}/{} completed)", done_cnt, total)
            }
        } else if done_cnt == total {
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
