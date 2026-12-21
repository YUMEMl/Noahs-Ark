use super::{AppState, MAX_IMPORT_MESSAGE_CHARS, MAX_IMPORT_NODES};
use crate::config::{
    ChatMessage, ModelParams, Session, SessionSummary, MAX_IMAGE_PAYLOADS_PER_MESSAGE,
};
use crate::rfc3339::{now_rfc3339, Rfc3339};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// 取り込む会話の時刻を検証する。RFC3339 として読めて、今より先でなければ整えて返す。それ以外は今の時刻。
fn sane_import_timestamp(raw: &str, now: Rfc3339) -> String {
    let limit = now.instant() + jiff::SignedDuration::from_mins(1);
    match Rfc3339::parse(raw.trim()) {
        Some(t) if t.instant() <= limit => t.to_string(),
        _ => now.to_string(),
    }
}

impl AppState {
    pub fn create_session(&mut self) -> Session {
        self.create_session_internal(false)
    }

    pub fn create_temporary_session(&mut self) -> Session {
        self.create_session_internal(true)
    }

    fn create_session_internal(&mut self, temporary: bool) -> Session {
        let id = Uuid::new_v4().to_string();
        let session = Session {
            id: id.clone(),
            title: if temporary {
                if self.config.ui.language == "en" {
                    "Temporary Chat".to_string()
                } else {
                    "一時チャット".to_string()
                }
            } else {
                "New Chat".to_string()
            },
            model: self.config.default_model.clone(),
            params: self.config.default_params.clone(),
            messages: Vec::new(),
            nodes: Vec::new(),
            active_leaf_id: None,
            is_streaming: false,
            pinned: false,
            archived: false,
            temporary,
            created_at: now_rfc3339(),
        };
        self.sessions.insert(id.clone(), session.clone());
        self.session_order.insert(0, id.clone());
        self.current_session_id = id.clone();
        self.persist_session(&id);
        session
    }

    pub fn import_session(&mut self, mut imported: Session) -> Session {
        let new_id = Uuid::new_v4().to_string();
        imported.id = new_id.clone();
        imported.is_streaming = false;
        imported.archived = false;
        imported.temporary = false;
        if imported.title.trim().is_empty() {
            imported.title = "Imported Chat".to_string();
        } else {
            imported.title = imported.title.trim().chars().take(80).collect();
        }
        // 読めない時刻・未来の時刻は今の時刻に置き換える（未来の時刻だと一覧の先頭に居座る）
        let now = Rfc3339::now();
        imported.created_at = sane_import_timestamp(&imported.created_at, now);
        if imported.params.validate().is_err() {
            imported.params = ModelParams::default();
        }

        // 旧形式（messages のみ）と新形式（nodes あり）の両方に対応（巨大 JSON による OOM DoS を上限で防止）
        let from_legacy_flat = imported.nodes.is_empty();
        let mut raw_nodes = if !from_legacy_flat {
            imported.nodes.clone()
        } else {
            imported.messages.clone()
        };
        raw_nodes.truncate(MAX_IMPORT_NODES);
        for msg in &mut raw_nodes {
            if msg.content.len() > MAX_IMPORT_MESSAGE_CHARS {
                msg.content = msg.content.chars().take(MAX_IMPORT_MESSAGE_CHARS).collect();
            }
            if let Some(ref mut reasoning) = msg.reasoning {
                if reasoning.len() > MAX_IMPORT_MESSAGE_CHARS {
                    *reasoning = reasoning.chars().take(MAX_IMPORT_MESSAGE_CHARS).collect();
                }
            }
            msg.created_at = sane_import_timestamp(&msg.created_at, now);
        }

        // 同一 JSON の再インポートや重複 ID を含む不正 JSON でも SQLite PRIMARY KEY 衝突を起こさないよう全ノードへ必ず一意な UUID を採番
        let mut id_map: HashMap<String, String> = HashMap::with_capacity(raw_nodes.len());
        let mut fresh_ids: Vec<String> = Vec::with_capacity(raw_nodes.len());
        for msg in &raw_nodes {
            let fresh_id = Uuid::new_v4().to_string();
            let old_id = msg.id.trim();
            if !old_id.is_empty() {
                id_map
                    .entry(old_id.to_string())
                    .or_insert_with(|| fresh_id.clone());
            }
            fresh_ids.push(fresh_id);
        }

        let mut prev_new_id: Option<String> = None;
        for (msg, fresh_id) in raw_nodes.iter_mut().zip(fresh_ids.iter()) {
            msg.id = fresh_id.clone();
            if from_legacy_flat && msg.parent_id.is_none() {
                msg.parent_id = prev_new_id.clone();
            } else {
                msg.parent_id = msg
                    .parent_id
                    .as_ref()
                    .and_then(|pid| id_map.get(pid.trim()).cloned())
                    .filter(|mapped| mapped != fresh_id);
            }
            if !matches!(msg.role.as_str(), "user" | "assistant") {
                msg.role = "user".to_string();
            }
            msg.images.retain(|img| img.validate().is_ok());
            msg.images.truncate(MAX_IMAGE_PAYLOADS_PER_MESSAGE);
            if let Some(ref mut rd) = msg.route_decision {
                rd.applied_overrides.truncate(8);
                for ov in &mut rd.applied_overrides {
                    *ov = ov.chars().take(64).collect();
                }
                if let Some(ref mut reason) = rd.fallback_reason {
                    *reason = reason.chars().take(256).collect();
                }
            }
            if let Some(ref mut tp) = msg.task_progress {
                tp.focus = tp.focus.chars().take(200).collect();
                tp.steps.truncate(12);
                for st in &mut tp.steps {
                    st.title = st.title.chars().take(160).collect();
                }
            }
            prev_new_id = Some(fresh_id.clone());
        }

        imported.nodes = raw_nodes;
        imported.active_leaf_id = imported
            .active_leaf_id
            .as_ref()
            .and_then(|lid| id_map.get(lid).cloned())
            .or(prev_new_id);

        let resolved = resolve_session_view(&imported);
        self.sessions.insert(new_id.clone(), resolved.clone());
        self.session_order.insert(0, new_id.clone());
        self.current_session_id = new_id.clone();
        self.persist_session(&new_id);
        resolved
    }

    /// ピン留めを上位に保ちつつ非アーカイブのセッション一覧を返す
    pub fn list_sessions(&self) -> Vec<SessionSummary> {
        let mut pinned = Vec::new();
        let mut normal = Vec::new();
        for id in &self.session_order {
            if let Some(s) = self.sessions.get(id) {
                if s.archived {
                    continue;
                }
                let summary = SessionSummary::from(s);
                if summary.pinned {
                    pinned.push(summary);
                } else {
                    normal.push(summary);
                }
            }
        }
        pinned.extend(normal);
        pinned
    }

    /// アーカイブ済みセッション一覧を返す
    pub fn list_archived_sessions(&self) -> Vec<SessionSummary> {
        let mut out = Vec::new();
        for id in &self.session_order {
            if let Some(s) = self.sessions.get(id) {
                if s.archived {
                    out.push(SessionSummary::from(s));
                }
            }
        }
        out
    }

    /// セッションのアーカイブ状態を切り替え、アクティブセッション ID を返す
    pub fn archive_session(&mut self, session_id: &str, archived: bool) -> Result<String, String> {
        {
            let session = self
                .sessions
                .get_mut(session_id)
                .ok_or_else(|| format!("Session not found: {}", session_id))?;
            if session.is_streaming {
                return Err("生成中のチャットはアーカイブできません".to_string());
            }
            if session.temporary {
                return Err("一時チャットはアーカイブできません".to_string());
            }
            session.archived = archived;
        }
        self.persist_session(session_id);

        if archived && self.current_session_id == session_id {
            if let Some(next_active) = self
                .session_order
                .iter()
                .find(|id| self.sessions.get(*id).map(|s| !s.archived).unwrap_or(false))
                .cloned()
            {
                self.current_session_id = next_active;
            } else {
                let fresh = self.create_session();
                self.current_session_id = fresh.id;
            }
            self.persist_config();
        }

        Ok(self.current_session_id.clone())
    }

    /// SQLite 全文検索（DB 未接続時はインメモリ検索）で一致するセッション一覧を返す
    pub fn search_sessions(&self, query: &str) -> Vec<SessionSummary> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return self.list_sessions();
        }

        if let Some(ref db) = self.db {
            if let Ok(ids) = db.search_session_ids(trimmed) {
                let id_set: HashSet<&str> = ids.iter().map(String::as_str).collect();
                return self
                    .list_sessions()
                    .into_iter()
                    .filter(|s| id_set.contains(s.id.as_str()))
                    .collect();
            }
        }

        let q = trimmed.to_lowercase();
        self.list_sessions()
            .into_iter()
            .filter(|s| {
                s.title.to_lowercase().contains(&q)
                    || s.preview.to_lowercase().contains(&q)
                    || self
                        .sessions
                        .get(&s.id)
                        .map(|full| {
                            full.nodes
                                .iter()
                                .any(|m| m.content.to_lowercase().contains(&q))
                        })
                        .unwrap_or(false)
            })
            .collect()
    }

    pub fn get_session(&self, session_id: &str) -> Option<Session> {
        self.sessions.get(session_id).map(resolve_session_view)
    }

    pub fn switch_session(&mut self, session_id: &str) -> Result<Session, String> {
        let session = self
            .sessions
            .get(session_id)
            .map(resolve_session_view)
            .ok_or_else(|| format!("Session not found: {}", session_id))?;
        self.current_session_id = session_id.to_string();
        self.persist_config();
        Ok(session)
    }

    /// ツリー会話のブランチ（兄弟ノード）を切り替え、その配下の最新リーフをアクティブにする
    pub fn switch_branch(
        &mut self,
        session_id: &str,
        target_message_id: &str,
    ) -> Result<Session, String> {
        let session = self
            .sessions
            .get_mut(session_id)
            .ok_or_else(|| format!("Session not found: {}", session_id))?;
        if session.is_streaming {
            return Err("Cannot switch branch while streaming".to_string());
        }
        if !session.nodes.iter().any(|n| n.id == target_message_id) {
            return Err(format!("Message not found: {}", target_message_id));
        }

        let leaf = find_latest_descendant(&session.nodes, target_message_id);
        session.active_leaf_id = Some(leaf);
        let resolved = resolve_session_view(session);
        *session = resolved.clone();
        self.persist_session(session_id);
        Ok(resolved)
    }

    pub fn rename_session(&mut self, session_id: &str, title: String) -> Result<Session, String> {
        let trimmed = title.trim();
        if trimmed.is_empty() {
            return Err("Session title cannot be empty".to_string());
        }
        let session = self
            .sessions
            .get_mut(session_id)
            .ok_or_else(|| format!("Session not found: {}", session_id))?;
        session.title = trimmed.chars().take(80).collect();
        let updated = session.clone();
        self.persist_session(session_id);
        Ok(updated)
    }

    pub fn toggle_pin_session(&mut self, session_id: &str) -> Result<Session, String> {
        let session = self
            .sessions
            .get_mut(session_id)
            .ok_or_else(|| format!("Session not found: {}", session_id))?;
        session.pinned = !session.pinned;
        let updated = session.clone();
        self.persist_session(session_id);
        Ok(updated)
    }

    pub fn delete_session(&mut self, session_id: &str) -> Result<String, String> {
        if !self.sessions.contains_key(session_id) {
            return Err(format!("Session not found: {}", session_id));
        }

        self.active_stream_ids.remove(session_id);
        if let Some((_, tx)) = self.abort_senders.remove(session_id) {
            let _ = tx.send(());
        }

        self.sessions.remove(session_id);
        self.session_order.retain(|id| id != session_id);
        if let Some(ref db) = self.db {
            let _ = db.delete_session(session_id);
        }

        if self.current_session_id == session_id {
            if let Some(next_active) = self
                .session_order
                .iter()
                .find(|id| self.sessions.get(*id).map(|s| !s.archived).unwrap_or(false))
                .cloned()
            {
                self.current_session_id = next_active;
            } else {
                let new_session = self.create_session();
                return Ok(new_session.id);
            }
        }
        self.persist_config();

        Ok(self.current_session_id.clone())
    }

    pub fn clear_session_messages(&mut self, session_id: &str) -> Result<Session, String> {
        if self.compacting_sessions.contains(session_id) {
            return Err("Cannot clear messages while context compaction is running.".to_string());
        }
        self.active_stream_ids.remove(session_id);
        if let Some((_, tx)) = self.abort_senders.remove(session_id) {
            let _ = tx.send(());
        }
        let is_en = self.config.ui.language == "en";
        let session = self
            .sessions
            .get_mut(session_id)
            .ok_or_else(|| format!("Session not found: {}", session_id))?;
        session.is_streaming = false;
        session.messages.clear();
        session.nodes.clear();
        session.active_leaf_id = None;
        session.title = if session.temporary {
            if is_en {
                "Temporary Chat".to_string()
            } else {
                "一時チャット".to_string()
            }
        } else {
            "New Chat".to_string()
        };
        let updated = session.clone();
        self.persist_session(session_id);
        Ok(updated)
    }

    /// 該当ノードとその子孫サブツリーを削除し、親ノード（または最新兄弟）へ戻す
    pub fn delete_message(
        &mut self,
        session_id: &str,
        message_id: &str,
    ) -> Result<Session, String> {
        if self.compacting_sessions.contains(session_id) {
            return Err("Cannot delete message while context compaction is running.".to_string());
        }
        let session = self
            .sessions
            .get_mut(session_id)
            .ok_or_else(|| format!("Session not found: {}", session_id))?;
        if session.is_streaming {
            return Err("Cannot delete message while streaming".to_string());
        }
        let Some(target) = session.nodes.iter().find(|m| m.id == message_id) else {
            return Err(format!("Message not found: {}", message_id));
        };
        let fallback_parent = target.parent_id.clone();

        // 削除対象とその全子孫を収集
        let mut to_remove: HashSet<String> = HashSet::new();
        to_remove.insert(message_id.to_string());
        loop {
            let mut added = false;
            for node in &session.nodes {
                if !to_remove.contains(&node.id) {
                    if let Some(ref pid) = node.parent_id {
                        if to_remove.contains(pid) {
                            to_remove.insert(node.id.clone());
                            added = true;
                        }
                    }
                }
            }
            if !added {
                break;
            }
        }

        session.nodes.retain(|m| !to_remove.contains(&m.id));
        if session
            .active_leaf_id
            .as_ref()
            .map(|id| to_remove.contains(id))
            .unwrap_or(false)
        {
            session.active_leaf_id = fallback_parent.or_else(|| session.nodes.last().map(|m| m.id.clone()));
        }

        let resolved = resolve_session_view(session);
        *session = resolved.clone();
        self.persist_session(session_id);
        Ok(resolved)
    }

    /// 指定メッセージまでのアクティブ経路を新規セッションとして複製（フォーク）する
    pub fn fork_session_from_message(
        &mut self,
        session_id: &str,
        message_id: &str,
    ) -> Result<Session, String> {
        let source = self
            .sessions
            .get(session_id)
            .map(resolve_session_view)
            .ok_or_else(|| format!("Session not found: {}", session_id))?;

        let Some(pos) = source.messages.iter().position(|m| m.id == message_id) else {
            return Err(format!("Message not found in active branch: {}", message_id));
        };

        let slice = &source.messages[..=pos];
        let new_session_id = Uuid::new_v4().to_string();
        let mut new_nodes = Vec::with_capacity(slice.len());
        let mut prev_id: Option<String> = None;

        for msg in slice {
            let fresh_id = Uuid::new_v4().to_string();
            let mut cloned = msg.clone();
            cloned.id = fresh_id.clone();
            cloned.parent_id = prev_id.clone();
            cloned.sibling_index = 0;
            cloned.sibling_count = 1;
            cloned.sibling_ids = Vec::new();
            new_nodes.push(cloned);
            prev_id = Some(fresh_id);
        }

        let forked_title = {
            let base = source.title.trim();
            let prefix = format!("{} (Fork)", base);
            prefix.chars().take(80).collect()
        };

        let raw = Session {
            id: new_session_id.clone(),
            title: forked_title,
            model: source.model.clone(),
            params: source.params.clone(),
            messages: Vec::new(),
            nodes: new_nodes,
            active_leaf_id: prev_id,
            is_streaming: false,
            pinned: false,
            archived: false,
            temporary: source.temporary,
            created_at: now_rfc3339(),
        };

        let resolved = resolve_session_view(&raw);
        self.sessions.insert(new_session_id.clone(), resolved.clone());
        self.session_order.insert(0, new_session_id.clone());
        self.current_session_id = new_session_id.clone();
        self.persist_session(&new_session_id);
        Ok(resolved)
    }
}

/// ツリー全ノードと `active_leaf_id` からアクティブ経路（ルート→リーフ）と各ノードの兄弟情報を計算する
pub fn resolve_session_view(session: &Session) -> Session {
    let mut out = session.clone();
    if out.nodes.is_empty() {
        out.messages = Vec::new();
        return out;
    }

    let node_map: HashMap<&str, &ChatMessage> =
        out.nodes.iter().map(|n| (n.id.as_str(), n)).collect();

    // parent_id -> 兄弟 ID 列（作成順）
    let mut children_map: HashMap<Option<&str>, Vec<String>> = HashMap::new();
    for node in &out.nodes {
        children_map
            .entry(node.parent_id.as_deref())
            .or_default()
            .push(node.id.clone());
    }

    let leaf_id = out
        .active_leaf_id
        .as_deref()
        .filter(|id| node_map.contains_key(id))
        .map(String::from)
        .or_else(|| out.nodes.last().map(|n| n.id.clone()));

    let mut path = Vec::new();
    let mut visited: HashSet<&str> = HashSet::new();
    let mut curr = leaf_id.as_deref();
    while let Some(id) = curr {
        if !visited.insert(id) {
            break; // 循環参照安全ガード
        }
        if let Some(node) = node_map.get(id) {
            let mut item = (*node).clone();
            let sibs = children_map
                .get(&node.parent_id.as_deref())
                .cloned()
                .unwrap_or_else(|| vec![node.id.clone()]);
            item.sibling_index = sibs.iter().position(|s| s == &node.id).unwrap_or(0);
            item.sibling_count = sibs.len().max(1);
            item.sibling_ids = sibs;
            path.push(item);
            curr = node.parent_id.as_deref();
        } else {
            break;
        }
    }

    path.reverse();
    out.active_leaf_id = leaf_id;
    out.messages = path;
    out
}

/// 指定ノードを起点に最新の子孫リーフまで辿る
fn find_latest_descendant(nodes: &[ChatMessage], start_id: &str) -> String {
    let mut current = start_id.to_string();
    let mut visited: HashSet<String> = HashSet::new();
    visited.insert(current.clone());

    loop {
        let next = nodes
            .iter()
            .rev()
            .find(|n| n.parent_id.as_deref() == Some(current.as_str()))
            .map(|n| n.id.clone());
        match next {
            Some(child_id) if visited.insert(child_id.clone()) => {
                current = child_id;
            }
            _ => break,
        }
    }
    current
}
