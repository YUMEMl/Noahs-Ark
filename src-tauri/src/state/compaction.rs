use super::{resolve_session_view, AppState};
use crate::config::{ChatMessage, FileCheckpoint, Session};
use crate::rfc3339::now_rfc3339;
use uuid::Uuid;

const MAX_IN_MEMORY_CHECKPOINTS: usize = 100;

impl AppState {
    /// エージェント `write_file` チェックポイントをメモリ＋SQLite へ保存する（オンメモリも最新 100 件に制限）
    pub fn save_file_checkpoints(&mut self, cps: Vec<FileCheckpoint>) {
        for cp in cps {
            if let Some(ref db) = self.db {
                if let Err(err) = db.save_file_checkpoint(&cp) {
                    eprintln!("[noahs-ark] save_file_checkpoint error: {}", err);
                }
            }
            self.checkpoints.insert(cp.id.clone(), cp);
        }
        self.prune_in_memory_checkpoints();
    }

    fn prune_in_memory_checkpoints(&mut self) {
        if self.checkpoints.len() <= MAX_IN_MEMORY_CHECKPOINTS {
            return;
        }
        let mut by_time: Vec<(String, String)> = self
            .checkpoints
            .iter()
            .map(|(id, cp)| (id.clone(), cp.created_at.clone()))
            .collect();
        // 新しい順に並べて上限超過分を削除（SQLite の ORDER BY created_at DESC LIMIT 100 と一致）
        by_time.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
        for (evict_id, _) in by_time.into_iter().skip(MAX_IN_MEMORY_CHECKPOINTS) {
            self.checkpoints.remove(&evict_id);
        }
    }

    #[cfg(test)]
    pub fn in_memory_checkpoint_count(&self) -> usize {
        self.checkpoints.len()
    }

    /// 保存済みチェックポイントからファイルを安全に元へ戻し、該当メッセージの ToolCallRecord を更新する
    pub fn revert_file_checkpoint(&mut self, checkpoint_id: &str) -> Result<String, String> {
        let cp = if let Some(found) = self.checkpoints.get(checkpoint_id).cloned() {
            found
        } else if let Some(ref db) = self.db {
            db.get_file_checkpoint(checkpoint_id)?
                .ok_or_else(|| format!("Checkpoint not found: {}", checkpoint_id))?
        } else {
            return Err(format!("Checkpoint not found: {}", checkpoint_id));
        };

        let msg = crate::tools::revert_workspace_checkpoint(
            &cp,
            &self.config.workspace_dir,
            self.config.permission_level,
        )?;

        if let Some(ref db) = self.db {
            db.mark_file_checkpoint_reverted(checkpoint_id)?;
        }
        let mut updated_cp = cp;
        updated_cp.reverted = true;
        self.checkpoints
            .insert(checkpoint_id.to_string(), updated_cp);

        let mut dirty_sessions = Vec::new();
        for (sid, sess) in self.sessions.iter_mut() {
            let mut changed = false;
            for node in &mut sess.nodes {
                for tc in &mut node.tool_calls {
                    if tc.checkpoint_id.as_deref() == Some(checkpoint_id) {
                        tc.reverted = true;
                        changed = true;
                    }
                }
            }
            if changed {
                *sess = resolve_session_view(sess);
                dirty_sessions.push(sid.clone());
            }
        }
        for sid in dirty_sessions {
            self.persist_session(&sid);
        }
        Ok(msg)
    }

    /// コンテキスト圧縮を開始し、排他ロック＋楽観的並行性スナップショットを安全に取得する
    pub fn begin_compaction(
        &mut self,
        session_id: &str,
        keep_recent: usize,
    ) -> Result<CompactionPreparation, String> {
        if self.compacting_sessions.contains(session_id) {
            return Err("Context compaction is already in progress for this session.".to_string());
        }
        let session = self
            .sessions
            .get(session_id)
            .ok_or_else(|| format!("Session not found: {}", session_id))?;
        if session.is_streaming {
            return Err("Cannot compact while streaming is in progress.".to_string());
        }
        let keep = keep_recent.clamp(2, 12);
        if session.messages.len() <= keep + 1 {
            return Err(format!(
                "Not enough messages to compact (current: {}, need at least {}).",
                session.messages.len(),
                keep + 2
            ));
        }

        // 直近ターン列が必ず user メッセージから始まるように分割位置を微調整する
        let mut split_idx = session.messages.len() - keep;
        while split_idx > 1 && session.messages[split_idx].role != "user" {
            split_idx -= 1;
        }
        if split_idx < 2 || session.messages[split_idx].role != "user" {
            return Err("Not enough earlier turns to compact cleanly.".to_string());
        }

        let older = session.messages[..split_idx].to_vec();
        let model = if session.model.trim().is_empty() {
            self.config.default_model.clone()
        } else {
            session.model.clone()
        };
        let effective_ctx_size = session
            .params
            .context_limit
            .or(self.detected_server_ctx)
            .unwrap_or(self.config.server.ctx_size)
            .max(512);
        let expected_leaf_id = session.active_leaf_id.clone();
        let expected_msg_count = session.messages.len();

        self.compacting_sessions.insert(session_id.to_string());

        Ok(CompactionPreparation {
            api_url: self.config.api_url.clone(),
            api_key: self.config.api_key.clone(),
            model,
            language: self.config.ui.language.clone(),
            effective_ctx_size,
            older_messages: older,
            split_idx,
            expected_leaf_id,
            expected_msg_count,
            http_client: self.http_client.clone(),
        })
    }

    /// 圧縮が失敗・中断された際に排他ロックを確実に解放する
    pub fn abort_compaction(&mut self, session_id: &str) {
        self.compacting_sessions.remove(session_id);
    }

    /// 要約済みコンテキスト＋直近ターンでセッションのアクティブ履歴をクリーンに置き換える
    pub fn apply_compacted_history(
        &mut self,
        session_id: &str,
        summary_text: String,
        split_idx: usize,
        expected_leaf_id: Option<&str>,
        expected_msg_count: usize,
    ) -> Result<Session, String> {
        self.compacting_sessions.remove(session_id);

        let clean_summary = summary_text.trim().to_string();
        if clean_summary.is_empty() {
            return Err("Compaction summary was empty.".to_string());
        }

        let session = self
            .sessions
            .get_mut(session_id)
            .ok_or_else(|| format!("Session not found: {}", session_id))?;
        if session.is_streaming {
            return Err("Cannot apply compaction while streaming is active.".to_string());
        }
        if session.active_leaf_id.as_deref() != expected_leaf_id
            || session.messages.len() != expected_msg_count
            || split_idx == 0
            || split_idx >= session.messages.len()
            || session.messages[split_idx].role != "user"
        {
            return Err("Conversation changed during compaction; please retry.".to_string());
        }

        let recent: Vec<ChatMessage> = session.messages[split_idx..].to_vec();
        let now = now_rfc3339();
        let is_en = self.config.ui.language == "en";

        let summary_user_id = Uuid::new_v4().to_string();
        let summary_ack_id = Uuid::new_v4().to_string();

        let summary_header = if is_en {
            format!(
                "[Compacted Context — summarized {} earlier messages]\n\n{}",
                split_idx, clean_summary
            )
        } else {
            format!(
                "[コンテキスト圧縮 — 過去の {} メッセージを要約]\n\n{}",
                split_idx, clean_summary
            )
        };
        let ack_text = if is_en {
            "Understood. I have the compacted conversation context and will continue from here."
                .to_string()
        } else {
            "了解しました。圧縮されたこれまでの文脈を引き継いで続行します。".to_string()
        };

        let mut new_nodes: Vec<ChatMessage> = Vec::with_capacity(recent.len() + 2);
        new_nodes.push(ChatMessage {
            id: summary_user_id.clone(),
            parent_id: None,
            role: "user".to_string(),
            content: summary_header,
            reasoning: None,
            images: Vec::new(),
            metrics: None,
            rag_sources: Vec::new(),
            tool_calls: Vec::new(),
            task_progress: None,
            route_decision: None,
            sibling_index: 0,
            sibling_count: 1,
            sibling_ids: vec![summary_user_id.clone()],
            created_at: now.clone(),
        });
        new_nodes.push(ChatMessage {
            id: summary_ack_id.clone(),
            parent_id: Some(summary_user_id),
            role: "assistant".to_string(),
            content: ack_text,
            reasoning: None,
            images: Vec::new(),
            metrics: None,
            rag_sources: Vec::new(),
            tool_calls: Vec::new(),
            task_progress: None,
            route_decision: None,
            sibling_index: 0,
            sibling_count: 1,
            sibling_ids: vec![summary_ack_id.clone()],
            created_at: now,
        });

        let mut prev_id = summary_ack_id;
        for mut msg in recent {
            msg.parent_id = Some(prev_id);
            prev_id = msg.id.clone();
            new_nodes.push(msg);
        }

        session.nodes = new_nodes;
        session.active_leaf_id = Some(prev_id);
        let resolved = resolve_session_view(session);
        *session = resolved.clone();
        self.persist_session(session_id);
        Ok(resolved)
    }
}

pub struct CompactionPreparation {
    pub api_url: String,
    pub api_key: String,
    pub model: String,
    pub language: String,
    pub effective_ctx_size: u32,
    pub older_messages: Vec<ChatMessage>,
    pub split_idx: usize,
    pub expected_leaf_id: Option<String>,
    pub expected_msg_count: usize,
    pub http_client: reqwest::Client,
}
