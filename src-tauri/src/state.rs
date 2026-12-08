use crate::config::{
    AppConfig, ChatMessage, DbStats, EndpointProfile, FileCheckpoint, ImageAttachment, MemoryItem,
    MessageMetrics, ModelParams, PermissionLevel, RagConfig, RagIndexReport, RagSourceHit,
    RagSourceSummary, ServerLaunchConfig, Session, SessionSummary, SystemPromptPreset,
    ToolCallRecord, UiPreferences, MAX_IMAGE_PAYLOADS_PER_MESSAGE,
};
use crate::db::Database;
use crate::rag::{
    build_rag_augmented_system_prompt, prepare_rag_documents, search_chunks, PreparedRagDoc,
};
use crate::tools::load_workspace_instruction_file;
use chrono::Utc;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::{oneshot, Mutex};
use uuid::Uuid;

/// 1メッセージ本文の最大バイト数（巨大入力による OOM / UI フリーズ DoS 防止: 2 MiB）
const MAX_MESSAGE_CONTENT_BYTES: usize = 2 * 1024 * 1024;
/// JSON インポート時の最大ノード数（OOM DoS 防止）
const MAX_IMPORT_NODES: usize = 5_000;
/// JSON インポート時の 1 メッセージあたり最大文字数
const MAX_IMPORT_MESSAGE_CHARS: usize = 512 * 1024;

/// 全 Tauri コマンド間で共有する非同期状態型
pub type SharedState = Arc<Mutex<AppState>>;

/// アプリ全体の共有状態（SQLite 永続化＋ツリー会話＋ローカル RAG 統合）
pub struct AppState {
    pub config: AppConfig,
    pub current_session_id: String,
    sessions: HashMap<String, Session>,
    session_order: Vec<String>,
    abort_senders: HashMap<String, (String, oneshot::Sender<()>)>,
    active_stream_ids: HashMap<String, String>,
    compare_abort_senders: Vec<oneshot::Sender<()>>,
    pub detected_server_ctx: Option<u32>,
    pub http_client: reqwest::Client,
    checkpoints: HashMap<String, FileCheckpoint>,
    compacting_sessions: HashSet<String>,
    db: Option<Database>,
    db_path: Option<PathBuf>,
}

/// リダイレクト禁止 ＋ ループバック (127.0.0.1 / localhost / ::1) プロキシバイパス付き HTTP クライアントを構築する
///
/// VPN / Clash / 企業プロキシ等で `HTTP_PROXY` / `HTTPS_PROXY` が設定されていても、
/// ローカル `llama-server` (:1235 / :1236) や LM Studio / Ollama への直結が絶対に阻害されないようにする。
pub fn build_app_http_client() -> reqwest::Client {
    let mut builder = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy();

    let env_http = std::env::var("HTTP_PROXY")
        .or_else(|_| std::env::var("http_proxy"))
        .ok()
        .filter(|s| !s.trim().is_empty());
    let env_https = std::env::var("HTTPS_PROXY")
        .or_else(|_| std::env::var("https_proxy"))
        .ok()
        .filter(|s| !s.trim().is_empty());

    if env_http.is_some() || env_https.is_some() {
        builder = builder.proxy(reqwest::Proxy::custom(move |url| {
            let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
            if matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1" | "[::1]") {
                return None;
            }
            match url.scheme() {
                "https" => env_https.clone().or_else(|| env_http.clone()),
                "http" => env_http.clone(),
                _ => None,
            }
        }));
    }

    builder.build().unwrap_or_else(|_| reqwest::Client::new())
}

impl AppState {
    pub fn new() -> Self {
        Self::build(None, None)
    }

    /// SQLite DB を開き、旧 `state.json` があれば自動マイグレーションして初期化する
    pub fn with_sqlite(db_path: PathBuf, legacy_json_path: Option<PathBuf>) -> Self {
        let mut db = match Database::open(&db_path) {
            Ok(d) => Some(d),
            Err(err) => {
                eprintln!("[llm-desktop] SQLite open failed, using memory: {}", err);
                None
            }
        };

        if let (Some(ref mut database), Some(ref legacy)) = (&mut db, &legacy_json_path) {
            if let Err(err) = database.migrate_from_legacy_json(legacy) {
                eprintln!("[llm-desktop] legacy json migration warning: {}", err);
            }
        }

        Self::build(db, Some(db_path))
    }

    #[cfg(test)]
    pub fn with_in_memory_db() -> Self {
        let db = Database::open_in_memory().expect("in-memory sqlite");
        Self::build(Some(db), None)
    }

    fn build(db: Option<Database>, db_path: Option<PathBuf>) -> Self {
        let http_client = build_app_http_client();

        if let Some(database) = db {
            let config = database.load_config().unwrap_or_default();
            let saved_current = database.load_current_session_id();
            let (loaded_sessions, loaded_order) =
                database.load_all_sessions().unwrap_or_default();

            let mut sessions = HashMap::new();
            for s in loaded_sessions {
                let resolved = resolve_session_view(&s);
                sessions.insert(resolved.id.clone(), resolved);
            }

            let mut state = Self {
                config,
                current_session_id: saved_current.unwrap_or_default(),
                sessions,
                session_order: loaded_order,
                abort_senders: HashMap::new(),
                active_stream_ids: HashMap::new(),
                compare_abort_senders: Vec::new(),
                detected_server_ctx: None,
                http_client,
                checkpoints: HashMap::new(),
                compacting_sessions: HashSet::new(),
                db: Some(database),
                db_path,
            };

            let current_valid_active = state
                .sessions
                .get(&state.current_session_id)
                .map(|s| !s.archived)
                .unwrap_or(false);
            if !current_valid_active {
                if let Some(first_active) = state
                    .session_order
                    .iter()
                    .find(|id| state.sessions.get(*id).map(|s| !s.archived).unwrap_or(false))
                    .cloned()
                {
                    state.current_session_id = first_active;
                } else {
                    let initial = state.create_session();
                    state.current_session_id = initial.id;
                    state.persist_config();
                }
            }
            return state;
        }

        let mut state = Self {
            config: AppConfig::default(),
            current_session_id: String::new(),
            sessions: HashMap::new(),
            session_order: Vec::new(),
            abort_senders: HashMap::new(),
            active_stream_ids: HashMap::new(),
            compare_abort_senders: Vec::new(),
            detected_server_ctx: None,
            http_client,
            checkpoints: HashMap::new(),
            compacting_sessions: HashSet::new(),
            db: None,
            db_path: None,
        };
        let initial = state.create_session();
        state.current_session_id = initial.id;
        state
    }

    pub fn persist_config(&self) {
        if let Some(ref db) = self.db {
            if let Err(err) = db.save_config(&self.config) {
                eprintln!("[llm-desktop] save_config error: {}", err);
            }
            let is_current_temp = self
                .sessions
                .get(&self.current_session_id)
                .map(|s| s.temporary)
                .unwrap_or(false);
            if !is_current_temp {
                if let Err(err) = db.save_current_session_id(&self.current_session_id) {
                    eprintln!("[llm-desktop] save_current_session_id error: {}", err);
                }
            }
        }
    }

    pub fn persist_session(&mut self, session_id: &str) {
        let Some(session) = self.sessions.get(session_id).cloned() else {
            return;
        };
        // 一時チャット（ChatGPT Temporary Chat 相当）は SQLite へ一切書き込まない
        if session.temporary {
            return;
        }
        if let Some(ref mut db) = self.db {
            if let Err(err) = db.upsert_session(&session) {
                eprintln!("[llm-desktop] upsert_session error: {}", err);
            }
            let _ = db.save_current_session_id(&self.current_session_id);
        }
    }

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
            created_at: Utc::now().to_rfc3339(),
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
        if imported.created_at.trim().is_empty() {
            imported.created_at = Utc::now().to_rfc3339();
        }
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

    pub fn set_model(&mut self, model: String) {
        let sid = self.current_session_id.clone();
        if let Some(session) = self.sessions.get_mut(&sid) {
            session.model = model.clone();
        }
        self.config.default_model = model;
        self.persist_config();
        self.persist_session(&sid);
    }

    pub fn set_params(&mut self, params: ModelParams) {
        let sid = self.current_session_id.clone();
        if let Some(session) = self.sessions.get_mut(&sid) {
            session.params = params.clone();
        }
        self.config.default_params = params;
        self.persist_config();
        self.persist_session(&sid);
    }

    pub fn set_prompt_presets(&mut self, presets: Vec<SystemPromptPreset>) {
        self.config.prompt_presets = presets;
        self.persist_config();
    }

    pub fn set_param_presets(
        &mut self,
        presets: Vec<crate::config::ParamPreset>,
    ) -> Result<(), String> {
        for p in &presets {
            p.params.validate()?;
        }
        self.config.param_presets = presets;
        self.persist_config();
        Ok(())
    }

    pub fn set_profiles(&mut self, profiles: Vec<EndpointProfile>) {
        self.config.profiles = profiles;
        self.persist_config();
    }

    pub fn set_ui_preferences(&mut self, ui: UiPreferences) -> Result<(), String> {
        ui.validate()?;
        self.config.ui = ui;
        self.persist_config();
        Ok(())
    }

    pub fn set_rag_config(&mut self, rag: RagConfig) -> Result<(), String> {
        if rag.top_k == 0 || rag.top_k > 20 {
            return Err("RAG topK must be between 1 and 20".to_string());
        }
        if !rag.min_score.is_finite() || !(0.0..=10.0).contains(&rag.min_score) {
            return Err("RAG minScore must be a finite number between 0.0 and 10.0".to_string());
        }
        self.config.rag = rag;
        self.persist_config();
        Ok(())
    }

    pub fn set_server_config(&mut self, server: ServerLaunchConfig) {
        self.config.server = server;
        self.persist_config();
    }

    pub fn set_permission_level(&mut self, level: PermissionLevel) {
        self.config.permission_level = level;
        self.persist_config();
    }

    pub fn update_auto_review_config(
        &mut self,
        custom_prompt: String,
        extra_prefixes: Vec<String>,
    ) -> Result<(), String> {
        let trimmed_prompt = custom_prompt.trim();
        if trimmed_prompt.chars().count() > crate::config::MAX_AUTO_REVIEW_PROMPT_CHARS {
            return Err(format!(
                "カスタムレビュー指針は最大 {} 文字以内にしてください",
                crate::config::MAX_AUTO_REVIEW_PROMPT_CHARS
            ));
        }
        let validated_prefixes =
            crate::config::sanitize_and_validate_extra_readonly_prefixes(extra_prefixes)?;
        self.config.auto_review_custom_prompt = trimmed_prompt.to_string();
        self.config.auto_review_extra_readonly_prefixes = validated_prefixes;
        self.persist_config();
        Ok(())
    }

    pub fn set_vram_protection(&mut self, level: String) -> Result<(), String> {
        let normalized = crate::config::validate_vram_protection(&level)?;
        self.config.vram_protection = normalized.clone();
        if let Some(rec_ctx) = crate::config::recommended_ctx_for_vram_protection(&normalized) {
            self.config.server.ctx_size = rec_ctx;
        }
        self.persist_config();
        Ok(())
    }

    pub fn set_workspace_dir(&mut self, dir: String) -> Result<(), String> {
        let trimmed = dir.trim();
        if !trimmed.is_empty() && !Path::new(trimmed).is_dir() {
            return Err(format!("指定されたフォルダが存在しません: {}", trimmed));
        }
        self.config.workspace_dir = trimmed.to_string();
        self.persist_config();
        Ok(())
    }

    pub fn set_agent_mode(&mut self, enabled: bool) {
        self.config.agent_mode = enabled;
        self.persist_config();
    }

    pub fn set_web_search_enabled(&mut self, enabled: bool) {
        self.config.web_search_enabled = enabled;
        self.persist_config();
    }

    pub fn set_router_config(
        &mut self,
        router: crate::router::AutoRouterConfig,
    ) -> Result<(), String> {
        let normalized = router.validate_and_normalize()?;
        self.config.router = normalized;
        self.persist_config();
        Ok(())
    }

    pub fn has_rag_chunks(&self) -> bool {
        self.db
            .as_ref()
            .map(|db| db.rag_chunk_count() > 0)
            .unwrap_or(false)
    }

    // --- 長期記憶 (ChatGPT Memory) ---

    pub fn list_memories(&self) -> Result<Vec<MemoryItem>, String> {
        match &self.db {
            Some(db) => db.list_memories(),
            None => Ok(Vec::new()),
        }
    }

    pub fn add_memory(&self, content: String) -> Result<MemoryItem, String> {
        let trimmed = content.trim();
        if trimmed.is_empty() {
            return Err("記憶内容が空です".to_string());
        }
        let item = MemoryItem {
            id: Uuid::new_v4().to_string(),
            content: trimmed.chars().take(1000).collect(),
            created_at: Utc::now().to_rfc3339(),
        };
        if let Some(ref db) = self.db {
            db.add_memory(&item)?;
        }
        Ok(item)
    }

    pub fn delete_memory(&self, id: &str) -> Result<(), String> {
        if let Some(ref db) = self.db {
            db.delete_memory(id)?;
        }
        Ok(())
    }

    pub fn clear_memories(&self) -> Result<(), String> {
        if let Some(ref db) = self.db {
            db.clear_memories()?;
        }
        Ok(())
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
            created_at: Utc::now().to_rfc3339(),
        };

        let resolved = resolve_session_view(&raw);
        self.sessions.insert(new_session_id.clone(), resolved.clone());
        self.session_order.insert(0, new_session_id.clone());
        self.current_session_id = new_session_id.clone();
        self.persist_session(&new_session_id);
        Ok(resolved)
    }

    // --- ローカル RAG インデックス管理 ---

    pub fn rag_index_path(&mut self, path_str: &str) -> Result<RagIndexReport, String> {
        let path = Path::new(path_str.trim());
        let (docs, skipped) = prepare_rag_documents(path)?;
        self.rag_store_prepared_documents(docs, skipped)
    }

    pub fn rag_store_prepared_documents(
        &mut self,
        docs: Vec<PreparedRagDoc>,
        skipped: usize,
    ) -> Result<RagIndexReport, String> {
        let mut files_indexed = 0usize;
        let mut chunks_created = 0usize;

        let db = self
            .db
            .as_mut()
            .ok_or_else(|| "SQLite database is unavailable".to_string())?;

        for doc in docs {
            chunks_created += db.replace_doc_chunks(&doc.doc_path, &doc.doc_name, &doc.chunks)?;
            files_indexed += 1;
        }

        Ok(RagIndexReport {
            files_indexed,
            chunks_created,
            skipped_files: skipped,
        })
    }

    pub fn rag_list_sources(&self) -> Result<Vec<RagSourceSummary>, String> {
        match &self.db {
            Some(db) => db.list_rag_sources(),
            None => Ok(Vec::new()),
        }
    }

    pub fn rag_delete_source(&self, doc_path: &str) -> Result<(), String> {
        if let Some(ref db) = self.db {
            db.delete_rag_source(doc_path)?;
        }
        Ok(())
    }

    pub fn rag_clear_index(&self) -> Result<(), String> {
        if let Some(ref db) = self.db {
            db.clear_rag_chunks()?;
        }
        Ok(())
    }

    pub fn rag_search(&self, query: &str, top_k: Option<usize>) -> Result<Vec<RagSourceHit>, String> {
        let Some(ref db) = self.db else {
            return Ok(Vec::new());
        };
        let chunks = db.load_all_rag_chunks()?;
        let k = top_k.unwrap_or(self.config.rag.top_k).clamp(1, 20);
        Ok(search_chunks(&chunks, query, k, self.config.rag.min_score))
    }

    // --- 会話ターン管理（ツリー非破壊ブランチ対応） ---

    pub fn begin_user_turn(
        &mut self,
        session_id: &str,
        content: String,
        images: Vec<ImageAttachment>,
    ) -> Result<TurnPreparation, String> {
        if self.compacting_sessions.contains(session_id) {
            return Err("Cannot send message while context compaction is running.".to_string());
        }
        if images.len() > MAX_IMAGE_PAYLOADS_PER_MESSAGE {
            return Err(format!(
                "Maximum {} image frames per message",
                MAX_IMAGE_PAYLOADS_PER_MESSAGE
            ));
        }
        for img in &images {
            img.validate()?;
        }

        if content.len() > MAX_MESSAGE_CONTENT_BYTES {
            return Err("メッセージ本文が上限 (2MB) を超えています".to_string());
        }
        let trimmed = content.trim();
        if trimmed.is_empty() && images.is_empty() {
            return Err("Message content cannot be empty".to_string());
        }

        let auto_title: String = if !trimmed.is_empty() {
            let first_line = trimmed.lines().next().unwrap_or(trimmed);
            let short: String = first_line.chars().take(30).collect();
            if first_line.chars().count() > 30 {
                format!("{}...", short)
            } else {
                short
            }
        } else {
            format!("Image: {}", images[0].name)
        };

        let parent_id = {
            let session = self
                .sessions
                .get_mut(session_id)
                .ok_or_else(|| format!("Session not found: {}", session_id))?;

            if session.is_streaming {
                return Err("Session is already streaming".to_string());
            }

            if session.nodes.is_empty() {
                session.title = auto_title;
            }

            let parent_id = session.active_leaf_id.clone();
            let user_id = Uuid::new_v4().to_string();
            let user_msg = ChatMessage {
                id: user_id.clone(),
                parent_id,
                role: "user".to_string(),
                content,
                reasoning: None,
                images,
                metrics: None,
                rag_sources: Vec::new(),
                tool_calls: Vec::new(),
                task_progress: None,
                route_decision: None,
                created_at: Utc::now().to_rfc3339(),
                sibling_index: 0,
                sibling_count: 1,
                sibling_ids: Vec::new(),
            };
            session.nodes.push(user_msg);
            session.active_leaf_id = Some(user_id.clone());
            *session = resolve_session_view(session);
            user_id
        };

        self.prepare_stream_for_session(session_id, Some(parent_id))
    }

    /// ツリー非破壊編集：元の user ノードを残し、同じ parent_id を持つ新しい兄弟 user ブランチを作成して再送信する
    pub fn begin_edit_and_resend(
        &mut self,
        session_id: &str,
        message_id: &str,
        new_content: String,
    ) -> Result<TurnPreparation, String> {
        if self.compacting_sessions.contains(session_id) {
            return Err("Cannot edit message while context compaction is running.".to_string());
        }
        if new_content.len() > MAX_MESSAGE_CONTENT_BYTES {
            return Err("メッセージ本文が上限 (2MB) を超えています".to_string());
        }
        let trimmed = new_content.trim();
        if trimmed.is_empty() {
            return Err("Message content cannot be empty".to_string());
        }
        let first_line = trimmed.lines().next().unwrap_or(trimmed);
        let updated_title: String = {
            let short: String = first_line.chars().take(30).collect();
            if first_line.chars().count() > 30 {
                format!("{}...", short)
            } else {
                short
            }
        };

        let new_user_id = {
            let session = self
                .sessions
                .get_mut(session_id)
                .ok_or_else(|| format!("Session not found: {}", session_id))?;

            if session.is_streaming {
                return Err("Session is already streaming".to_string());
            }

            let (target_parent, inherited_images) = session
                .nodes
                .iter()
                .find(|m| m.id == message_id && m.role == "user")
                .map(|m| (m.parent_id.clone(), m.images.clone()))
                .ok_or_else(|| format!("User message not found: {}", message_id))?;

            if target_parent.is_none() {
                session.title = updated_title;
            }

            let new_id = Uuid::new_v4().to_string();
            session.nodes.push(ChatMessage {
                id: new_id.clone(),
                parent_id: target_parent,
                role: "user".to_string(),
                content: new_content,
                reasoning: None,
                images: inherited_images,
                metrics: None,
                rag_sources: Vec::new(),
                tool_calls: Vec::new(),
                task_progress: None,
                route_decision: None,
                created_at: Utc::now().to_rfc3339(),
                sibling_index: 0,
                sibling_count: 1,
                sibling_ids: Vec::new(),
            });
            session.active_leaf_id = Some(new_id.clone());
            *session = resolve_session_view(session);
            new_id
        };

        self.prepare_stream_for_session(session_id, Some(new_user_id))
    }

    /// ツリー非破壊再生成：直前の assistant を削除せず、同じ user 親の下に新しい兄弟 assistant ブランチを作成する
    pub fn begin_regenerate(&mut self, session_id: &str) -> Result<TurnPreparation, String> {
        if self.compacting_sessions.contains(session_id) {
            return Err("Cannot regenerate while context compaction is running.".to_string());
        }
        let user_parent_id = {
            let session = self
                .sessions
                .get_mut(session_id)
                .ok_or_else(|| format!("Session not found: {}", session_id))?;

            if session.is_streaming {
                return Err("Session is already streaming".to_string());
            }

            let resolved = resolve_session_view(session);
            let target_user_id = match resolved.messages.last() {
                Some(last) if last.role == "assistant" => last.parent_id.clone(),
                Some(last) if last.role == "user" => Some(last.id.clone()),
                _ => None,
            }
            .ok_or_else(|| "No user message to regenerate from".to_string())?;

            session.active_leaf_id = Some(target_user_id.clone());
            *session = resolve_session_view(session);
            target_user_id
        };

        self.prepare_stream_for_session(session_id, Some(user_parent_id))
    }

    fn prepare_stream_for_session(
        &mut self,
        session_id: &str,
        assistant_parent_id: Option<String>,
    ) -> Result<TurnPreparation, String> {
        let default_model = self.config.default_model.clone();
        let api_url = self.config.api_url.clone();
        let api_key = self.config.api_key.clone();
        let base_system_prompt = self.config.system_prompt.clone();
        let http_client = self.http_client.clone();

        // アクティブ経路履歴を取得
        let (history, model, params, last_user_query, last_user_has_images) = {
            let session = self
                .sessions
                .get_mut(session_id)
                .ok_or_else(|| format!("Session not found: {}", session_id))?;

            session.is_streaming = true;
            let resolved = resolve_session_view(session);
            let model = if !resolved.model.trim().is_empty() {
                resolved.model.clone()
            } else if !default_model.trim().is_empty() {
                default_model
            } else {
                "default".to_string()
            };
            let (last_user_query, last_user_has_images) = resolved
                .messages
                .iter()
                .rev()
                .find(|m| m.role == "user")
                .map(|m| (m.content.clone(), !m.images.is_empty()))
                .unwrap_or_else(|| (String::new(), false));

            (
                resolved.messages,
                model,
                resolved.params,
                last_user_query,
                last_user_has_images,
            )
        };

        let effective_ctx_size = params
            .context_limit
            .or(self.detected_server_ctx)
            .unwrap_or(self.config.server.ctx_size)
            .max(512);

        // RAG が有効なら関連ナレッジを自動検索してシステムプロンプトへ注入（添付ファイル本文を除いた質問文で検索）
        let rag_sources = if self.config.rag.enabled && !last_user_query.trim().is_empty() {
            let rag_query = crate::router::extract_router_query(&last_user_query);
            self.rag_search(&rag_query, None).unwrap_or_default()
        } else {
            Vec::new()
        };
        let mut system_prompt =
            build_rag_augmented_system_prompt(&base_system_prompt, &rag_sources);
        if !self.config.workspace_dir.trim().is_empty() {
            if !system_prompt.trim().is_empty() {
                system_prompt.push_str("\n\n");
            }
            system_prompt.push_str(&format!(
                "Active Workspace Directory: {}",
                self.config.workspace_dir.trim()
            ));
            // Auto-inject workspace project instructions (AGENTS.md / CLAUDE.md / .cursorrules) inside a neutralized XML boundary
            if let Some((filename, rules_body)) =
                load_workspace_instruction_file(&self.config.workspace_dir)
            {
                let safe_file = crate::tools::sanitize_xml_attr(&filename);
                let safe_body =
                    crate::tools::neutralize_xml_delimiter(&rules_body, "workspace_instructions");
                system_prompt.push_str(&format!(
                    "\n\n### Workspace Instructions\n<workspace_instructions file=\"{}\">\n{}\n</workspace_instructions>",
                    safe_file, safe_body
                ));
            }
        }

        // ChatGPT Memory 相当の長期記憶を注入（一時チャット時はプライバシー保護のため除外）
        let is_temporary = self
            .sessions
            .get(session_id)
            .map(|s| s.temporary)
            .unwrap_or(false);
        if !is_temporary {
            if let Ok(memories) = self.list_memories() {
                if !memories.is_empty() {
                    if !system_prompt.trim().is_empty() {
                        system_prompt.push_str("\n\n");
                    }
                    system_prompt.push_str("### Saved User Memories\n");
                    for mem in memories.iter().take(25) {
                        system_prompt.push_str(&format!("- {}\n", mem.content));
                    }
                }
            }
        }

        if self.config.permission_level != PermissionLevel::Off {
            if !system_prompt.trim().is_empty() {
                system_prompt.push_str("\n\n");
            }
            system_prompt.push_str(self.config.permission_level.system_prompt_instruction());
            if self.config.permission_level == PermissionLevel::AutoReview {
                let custom = self.config.auto_review_custom_prompt.trim();
                if !custom.is_empty() {
                    system_prompt.push_str("\n\n### Auto-Review Custom Policy\n");
                    system_prompt.push_str(custom);
                }
            }
        }

        if self.config.agent_mode {
            append_agent_mode_prompt(&mut system_prompt, &self.config.workspace_dir);
        }

        let assistant_message_id = Uuid::new_v4().to_string();
        let (abort_tx, abort_rx) = oneshot::channel();
        self.active_stream_ids
            .insert(session_id.to_string(), assistant_message_id.clone());
        self.abort_senders
            .insert(session_id.to_string(), (assistant_message_id.clone(), abort_tx));
        self.persist_session(session_id);

        let has_rag_chunks = self.has_rag_chunks();

        Ok(TurnPreparation {
            assistant_message_id,
            assistant_parent_id,
            api_url,
            api_key,
            system_prompt,
            model,
            params,
            effective_ctx_size,
            history,
            last_user_query,
            last_user_has_images,
            rag_sources,
            rag_already_enabled: self.config.rag.enabled,
            has_rag_chunks,
            agent_mode: self.config.agent_mode,
            web_search_enabled: self.config.web_search_enabled,
            workspace_dir: self.config.workspace_dir.clone(),
            permission_level: self.config.permission_level,
            auto_review_extra_readonly_prefixes: self
                .config
                .auto_review_extra_readonly_prefixes
                .clone(),
            router_config: self.config.router.clone(),
            abort_rx,
            http_client,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn finish_assistant_turn(
        &mut self,
        session_id: &str,
        message_id: String,
        parent_id: Option<String>,
        content: String,
        reasoning: String,
        metrics: Option<MessageMetrics>,
        rag_sources: Vec<RagSourceHit>,
        tool_calls: Vec<ToolCallRecord>,
    ) {
        self.finish_assistant_turn_with_progress(
            session_id,
            message_id,
            parent_id,
            content,
            reasoning,
            metrics,
            rag_sources,
            tool_calls,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn finish_assistant_turn_with_progress(
        &mut self,
        session_id: &str,
        message_id: String,
        parent_id: Option<String>,
        content: String,
        reasoning: String,
        metrics: Option<MessageMetrics>,
        rag_sources: Vec<RagSourceHit>,
        tool_calls: Vec<ToolCallRecord>,
        task_progress: Option<crate::config::TaskProgress>,
    ) {
        self.finish_assistant_turn_full(
            session_id,
            message_id,
            parent_id,
            content,
            reasoning,
            metrics,
            rag_sources,
            tool_calls,
            task_progress,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn finish_assistant_turn_full(
        &mut self,
        session_id: &str,
        message_id: String,
        parent_id: Option<String>,
        content: String,
        reasoning: String,
        metrics: Option<MessageMetrics>,
        rag_sources: Vec<RagSourceHit>,
        tool_calls: Vec<ToolCallRecord>,
        task_progress: Option<crate::config::TaskProgress>,
        route_decision: Option<crate::router::RouteDecision>,
    ) {
        // クリア・削除・後続ターン開始によって既に無効化された古いストリームの遅延完了を破棄する
        let is_current_stream = self
            .active_stream_ids
            .get(session_id)
            .map(|active| active == &message_id)
            .unwrap_or(false);
        if !is_current_stream {
            return;
        }

        self.active_stream_ids.remove(session_id);
        let remove_abort = self
            .abort_senders
            .get(session_id)
            .map(|(id, _)| id == &message_id)
            .unwrap_or(false);
        if remove_abort {
            self.abort_senders.remove(session_id);
        }

        if let Some(session) = self.sessions.get_mut(session_id) {
            session.is_streaming = false;
            if !content.is_empty()
                || !reasoning.is_empty()
                || !tool_calls.is_empty()
                || task_progress.is_some()
            {
                session.nodes.push(ChatMessage {
                    id: message_id.clone(),
                    parent_id,
                    role: "assistant".to_string(),
                    content,
                    reasoning: if reasoning.is_empty() {
                        None
                    } else {
                        Some(reasoning)
                    },
                    images: Vec::new(),
                    metrics,
                    rag_sources,
                    tool_calls,
                    task_progress,
                    route_decision,
                    created_at: Utc::now().to_rfc3339(),
                    sibling_index: 0,
                    sibling_count: 1,
                    sibling_ids: Vec::new(),
                });
                session.active_leaf_id = Some(message_id);
            }
            *session = resolve_session_view(session);
        }
        self.persist_session(session_id);
    }

    pub fn abort_session(&mut self, session_id: &str) {
        if let Some((_, tx)) = self.abort_senders.remove(session_id) {
            let _ = tx.send(());
        }
        if let Some(session) = self.sessions.get_mut(session_id) {
            session.is_streaming = false;
        }
        self.persist_session(session_id);
    }

    pub fn replace_compare_aborts(&mut self, senders: Vec<oneshot::Sender<()>>) {
        for tx in self.compare_abort_senders.drain(..) {
            let _ = tx.send(());
        }
        self.compare_abort_senders = senders;
    }

    pub fn abort_compare(&mut self) {
        for tx in self.compare_abort_senders.drain(..) {
            let _ = tx.send(());
        }
    }

    pub fn db_stats(&self) -> Result<DbStats, String> {
        match &self.db {
            Some(db) => db.stats(self.db_path.as_deref()),
            None => Ok(DbStats {
                session_count: self.sessions.len(),
                message_count: self.sessions.values().map(|s| s.nodes.len()).sum(),
                rag_chunk_count: 0,
                db_size_bytes: 0,
            }),
        }
    }

    pub fn vacuum_db(&self) -> Result<(), String> {
        if let Some(ref db) = self.db {
            db.vacuum()?;
        }
        Ok(())
    }

    /// エージェント `write_file` チェックポイントをメモリ＋SQLite へ保存する
    pub fn save_file_checkpoints(&mut self, cps: Vec<FileCheckpoint>) {
        for cp in cps {
            if let Some(ref db) = self.db {
                if let Err(err) = db.save_file_checkpoint(&cp) {
                    eprintln!("[noahs-ark] save_file_checkpoint error: {}", err);
                }
            }
            self.checkpoints.insert(cp.id.clone(), cp);
        }
    }

    /// MCP 外部 stdio サーバー定義を検証・保存する（v3.0.0 / v3.0.1 シークレット保護＆危険環境変数遮断）
    pub fn set_mcp_servers(
        &mut self,
        mut servers: Vec<crate::config::McpServerConfig>,
    ) -> Result<AppConfig, String> {
        if servers.len() > 24 {
            return Err("MCP servers are limited to 24 entries.".to_string());
        }
        for srv in &mut servers {
            if srv.id.trim().is_empty() || srv.name.trim().is_empty() {
                return Err("MCP server id and name must not be empty.".to_string());
            }
            if srv.command.trim().is_empty() || srv.command.chars().any(|c| c.is_control()) {
                return Err(format!("Invalid MCP server command for '{}'", srv.name));
            }
            crate::mcp::validate_mcp_env(&srv.env)?;
            // UI からマスクセンチネルがそのまま返送された場合は既存の保存済みシークレット値を維持する
            for (k, v) in &mut srv.env {
                if let Some((orig_sid, orig_key)) =
                    crate::secret::parse_redacted_mcp_env_sentinel(v)
                {
                    let preserved = self
                        .config
                        .mcp_servers
                        .iter()
                        .find(|old| old.id == orig_sid)
                        .and_then(|old| old.env.get(orig_key))
                        .cloned()
                        .unwrap_or_default();
                    *v = preserved;
                } else {
                    let _ = k;
                }
            }
        }
        self.config.mcp_servers = servers;
        self.persist_config();
        Ok(self.config.redacted_for_ipc())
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
        let now = Utc::now().to_rfc3339();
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

impl Default for AppState {
    fn default() -> Self {
        Self::new()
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

/// Agent Mode 用のシステムプロンプト指示を追記する（通常時・Auto-Router ターン限定適用で共用）
pub fn append_agent_mode_prompt(system_prompt: &mut String, workspace_dir: &str) {
    if !system_prompt.trim().is_empty() {
        system_prompt.push_str("\n\n");
    }
    if !workspace_dir.trim().is_empty() {
        system_prompt.push_str(
            "Agent Mode is ACTIVE: you have direct workspace tools (`list_files`, `read_file`, `search_files`, and `write_file` when permitted). Always prefer `list_files`, `read_file`, and `search_files` over `run_command` for inspecting files, even if earlier turns before Agent Mode was enabled said tools were unavailable. Never repeat an identical tool call that returned an error.\n",
        );
    }
    #[cfg(windows)]
    system_prompt.push_str(
        "Runtime environment: Windows (PowerShell 5.1). When using `run_command`, always write valid Windows PowerShell cmdlets (e.g. `Get-ChildItem`, `Test-Path`, `Get-ItemProperty`); never use Linux-only flags like `ls -la` or `grep`.\n",
    );
    #[cfg(not(windows))]
    system_prompt.push_str(
        "Runtime environment: POSIX shell (`sh`).\n",
    );
    system_prompt.push_str(
        "For simple 1-step questions or casual chat, do NOT call `update_plan`. Only call `update_plan` when handling multi-step tasks (3+ steps) to share your concise checklist (statuses: pending / in_progress / done / failed / skipped) and current `focus` summary with the user.",
    );
}

pub struct TurnPreparation {
    pub assistant_message_id: String,
    pub assistant_parent_id: Option<String>,
    pub api_url: String,
    pub api_key: String,
    pub system_prompt: String,
    pub model: String,
    pub params: ModelParams,
    pub effective_ctx_size: u32,
    pub history: Vec<ChatMessage>,
    pub last_user_query: String,
    pub last_user_has_images: bool,
    pub rag_sources: Vec<RagSourceHit>,
    pub rag_already_enabled: bool,
    pub has_rag_chunks: bool,
    pub agent_mode: bool,
    pub web_search_enabled: bool,
    pub workspace_dir: String,
    pub permission_level: PermissionLevel,
    pub auto_review_extra_readonly_prefixes: Vec<String>,
    pub router_config: crate::router::AutoRouterConfig,
    pub abort_rx: oneshot::Receiver<()>,
    pub http_client: reqwest::Client,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn tree_branching_preserves_old_variants_and_switches_cleanly() {
        let mut state = AppState::with_in_memory_db();
        let sid = state.current_session_id.clone();

        // ターン1
        let p1 = state.begin_user_turn(&sid, "質問A".to_string(), vec![]).unwrap();
        let a1_id = p1.assistant_message_id.clone();
        state.finish_assistant_turn(
            &sid,
            a1_id.clone(),
            p1.assistant_parent_id,
            "回答A-1".to_string(),
            String::new(),
            None,
            vec![],
            vec![],
        );

        // 再生成 → 回答A-1を残しつつ兄弟ノード 回答A-2 が増える
        let regen = state.begin_regenerate(&sid).unwrap();
        let a2_id = regen.assistant_message_id.clone();
        state.finish_assistant_turn(
            &sid,
            a2_id.clone(),
            regen.assistant_parent_id,
            "回答A-2".to_string(),
            String::new(),
            None,
            vec![],
            vec![],
        );

        let view2 = state.get_session(&sid).unwrap();
        assert_eq!(view2.messages.len(), 2);
        assert_eq!(view2.messages[1].content, "回答A-2");
        assert_eq!(view2.messages[1].sibling_count, 2);
        assert_eq!(view2.messages[1].sibling_index, 1);

        // ブランチ切替で 回答A-1 へ戻る
        let view1 = state.switch_branch(&sid, &a1_id).unwrap();
        assert_eq!(view1.messages[1].content, "回答A-1");
        assert_eq!(view1.messages[1].sibling_index, 0);
    }

    #[test]
    fn non_destructive_edit_creates_user_sibling_branch() {
        let mut state = AppState::with_in_memory_db();
        let sid = state.current_session_id.clone();

        let p1 = state.begin_user_turn(&sid, "元の質問".to_string(), vec![]).unwrap();
        state.finish_assistant_turn(
            &sid,
            p1.assistant_message_id,
            p1.assistant_parent_id,
            "元の回答".to_string(),
            String::new(),
            None,
            vec![],
            vec![],
        );

        let orig_user_id = state.get_session(&sid).unwrap().messages[0].id.clone();
        let edited = state
            .begin_edit_and_resend(&sid, &orig_user_id, "編集後の質問".to_string())
            .unwrap();
        state.finish_assistant_turn(
            &sid,
            edited.assistant_message_id,
            edited.assistant_parent_id,
            "新しい回答".to_string(),
            String::new(),
            None,
            vec![],
            vec![],
        );

        let after = state.get_session(&sid).unwrap();
        assert_eq!(after.messages[0].content, "編集後の質問");
        assert_eq!(after.messages[0].sibling_count, 2);
        assert_eq!(after.messages[0].sibling_index, 1);

        // 元の質問ブランチへ戻ると元の回答まで復元される
        let back = state.switch_branch(&sid, &orig_user_id).unwrap();
        assert_eq!(back.messages[0].content, "元の質問");
        assert_eq!(back.messages[1].content, "元の回答");
    }

    #[test]
    fn sqlite_fulltext_search_finds_messages_across_sessions() {
        let mut state = AppState::with_in_memory_db();
        let s1 = state.current_session_id.clone();
        let p = state
            .begin_user_turn(&s1, "SQLite WALモードの最適化".to_string(), vec![])
            .unwrap();
        state.finish_assistant_turn(
            &s1,
            p.assistant_message_id,
            p.assistant_parent_id,
            "PRAGMA synchronous=NORMAL が高速です".to_string(),
            String::new(),
            None,
            vec![],
            vec![],
        );

        let _s2 = state.create_session();
        let found = state.search_sessions("synchronous=NORMAL");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, s1);
    }

    #[test]
    fn rag_auto_injection_attaches_sources_to_turn_preparation() {
        let mut state = AppState::with_in_memory_db();
        let dir = std::env::temp_dir().join(format!("llm_desktop_rag_{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let doc = dir.join("gpu_guide.md");
        fs::write(
            &doc,
            "RTX 2080 Ti で llama-server を起動する際は -ctk q8_0 -ctv q8_0 が有効です。",
        )
        .unwrap();

        let report = state.rag_index_path(dir.to_str().unwrap()).unwrap();
        assert_eq!(report.files_indexed, 1);
        assert!(report.chunks_created >= 1);

        state
            .set_rag_config(RagConfig {
                enabled: true,
                top_k: 3,
                min_score: 0.1,
            })
            .unwrap();

        let sid = state.current_session_id.clone();
        let prep = state
            .begin_user_turn(&sid, "RTX 2080 Ti の q8_0 オプションを教えて".to_string(), vec![])
            .unwrap();
        assert_eq!(prep.rag_sources.len(), 1);
        assert!(prep.system_prompt.contains("gpu_guide.md"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn abort_and_immediate_resend_does_not_clobber_new_stream() {
        let mut state = AppState::with_in_memory_db();
        let sid = state.current_session_id.clone();

        // ターン1開始→即座に中断
        let p1 = state
            .begin_user_turn(&sid, "最初の質問".to_string(), vec![])
            .unwrap();
        state.abort_session(&sid);

        // ターン1のタスクが完了する前にターン2を開始
        let p2 = state
            .begin_user_turn(&sid, "次の質問".to_string(), vec![])
            .unwrap();

        // ターン1の遅延 finish_assistant_turn が到着してもターン2を破壊しない
        state.finish_assistant_turn(
            &sid,
            p1.assistant_message_id,
            p1.assistant_parent_id,
            "古い途中回答".to_string(),
            String::new(),
            None,
            vec![],
            vec![],
        );

        let mid = state.get_session(&sid).unwrap();
        assert!(mid.is_streaming);
        assert!(state.abort_senders.contains_key(&sid));

        // ターン2が正常に完了できる
        state.finish_assistant_turn(
            &sid,
            p2.assistant_message_id,
            p2.assistant_parent_id,
            "新しい回答".to_string(),
            String::new(),
            None,
            vec![],
            vec![],
        );

        let done = state.get_session(&sid).unwrap();
        assert!(!done.is_streaming);
        assert_eq!(done.messages.last().unwrap().content, "新しい回答");
    }

    #[test]
    fn clear_session_while_streaming_discards_stale_assistant_turn() {
        let mut state = AppState::with_in_memory_db();
        let sid = state.current_session_id.clone();

        let p1 = state
            .begin_user_turn(&sid, "質問".to_string(), vec![])
            .unwrap();
        state.clear_session_messages(&sid).unwrap();

        // クリア後に遅延完了したストリームは空セッションに再挿入されない
        state.finish_assistant_turn(
            &sid,
            p1.assistant_message_id,
            p1.assistant_parent_id,
            "ゾンビ回答".to_string(),
            String::new(),
            None,
            vec![],
            vec![],
        );

        let view = state.get_session(&sid).unwrap();
        assert!(view.messages.is_empty());
        assert!(view.nodes.is_empty());
    }

    #[test]
    fn importing_same_session_twice_remaps_uuids_without_sqlite_collision() {
        let mut state = AppState::with_in_memory_db();
        let sid = state.current_session_id.clone();

        let p1 = state
            .begin_user_turn(&sid, "エクスポート元".to_string(), vec![])
            .unwrap();
        state.finish_assistant_turn(
            &sid,
            p1.assistant_message_id,
            p1.assistant_parent_id,
            "元回答".to_string(),
            String::new(),
            None,
            vec![],
            vec![],
        );
        let exported = state.get_session(&sid).unwrap();

        let imp1 = state.import_session(exported.clone());
        let imp2 = state.import_session(exported);
        assert_ne!(imp1.id, imp2.id);
        assert_ne!(imp1.messages[0].id, imp2.messages[0].id);
        assert_eq!(imp1.messages[1].parent_id.as_deref(), Some(imp1.messages[0].id.as_str()));
        assert_eq!(imp2.messages[1].parent_id.as_deref(), Some(imp2.messages[0].id.as_str()));

        // SQLite 側に3セッション×2メッセージ=6件が衝突せず永続化されていることを確認
        let stats = state.db_stats().unwrap();
        assert_eq!(stats.session_count, 3);
        assert_eq!(stats.message_count, 6);
    }

    #[test]
    fn fork_session_clones_history_up_to_target_message_with_fresh_uuids() {
        let mut state = AppState::with_in_memory_db();
        let sid = state.current_session_id.clone();

        let p1 = state.begin_user_turn(&sid, "ターン1".to_string(), vec![]).unwrap();
        let a1_id = p1.assistant_message_id.clone();
        state.finish_assistant_turn(
            &sid,
            a1_id.clone(),
            p1.assistant_parent_id,
            "回答1".to_string(),
            String::new(),
            None,
            vec![],
            vec![],
        );

        let p2 = state.begin_user_turn(&sid, "ターン2".to_string(), vec![]).unwrap();
        state.finish_assistant_turn(
            &sid,
            p2.assistant_message_id,
            p2.assistant_parent_id,
            "回答2".to_string(),
            String::new(),
            None,
            vec![],
            vec![],
        );

        let forked = state.fork_session_from_message(&sid, &a1_id).unwrap();
        assert_ne!(forked.id, sid);
        assert!(forked.title.contains("(Fork)"));
        assert_eq!(forked.messages.len(), 2);
        assert_eq!(forked.messages[0].content, "ターン1");
        assert_eq!(forked.messages[1].content, "回答1");
        assert_ne!(forked.messages[1].id, a1_id);
        assert_eq!(
            forked.messages[1].parent_id.as_deref(),
            Some(forked.messages[0].id.as_str())
        );
    }

    #[test]
    fn temporary_session_is_not_persisted_and_skips_memory_injection() {
        let mut state = AppState::with_in_memory_db();
        let normal_sid = state.current_session_id.clone();

        let mem = state
            .add_memory("回答は常に箇条書きにする".to_string())
            .unwrap();
        assert_eq!(state.list_memories().unwrap().len(), 1);

        // 通常チャットでは長期記憶が system_prompt へ注入される
        let normal_prep = state
            .begin_user_turn(&normal_sid, "通常質問".to_string(), vec![])
            .unwrap();
        assert!(normal_prep.system_prompt.contains("Saved User Memories"));
        assert!(normal_prep
            .system_prompt
            .contains("回答は常に箇条書きにする"));
        state.abort_session(&normal_sid);

        let before_count = state.db_stats().unwrap().session_count;

        // 一時チャットでは長期記憶が注入されず、SQLite にも書き込まれない
        let temp = state.create_temporary_session();
        assert!(temp.temporary);
        let temp_prep = state
            .begin_user_turn(&temp.id, "秘密の質問".to_string(), vec![])
            .unwrap();
        assert!(!temp_prep.system_prompt.contains("Saved User Memories"));
        state.finish_assistant_turn(
            &temp.id,
            temp_prep.assistant_message_id,
            temp_prep.assistant_parent_id,
            "一時回答".to_string(),
            String::new(),
            None,
            vec![],
            vec![],
        );

        let after_count = state.db_stats().unwrap().session_count;
        assert_eq!(before_count, after_count);

        state.delete_memory(&mem.id).unwrap();
        assert!(state.list_memories().unwrap().is_empty());
    }

    #[test]
    fn temporary_session_route_decision_is_not_persisted_to_sqlite() {
        let mut state = AppState::with_in_memory_db();
        let before_sessions = state.db_stats().unwrap().session_count;
        let before_messages = state.db_stats().unwrap().message_count;

        let temp = state.create_temporary_session();
        let prep = state
            .begin_user_turn(&temp.id, "一時チャットでのコード質問".to_string(), vec![])
            .unwrap();
        state.finish_assistant_turn_full(
            &temp.id,
            prep.assistant_message_id,
            prep.assistant_parent_id,
            "fn main() {}".to_string(),
            String::new(),
            None,
            vec![],
            vec![],
            None,
            Some(crate::router::RouteDecision {
                route: crate::router::RouteClass::Code,
                latency_ms: 19,
                applied_overrides: vec!["DRY 0.8".to_string()],
                fallback_reason: None,
            }),
        );

        let view = state.get_session(&temp.id).unwrap();
        assert_eq!(
            view.messages.last().unwrap().route_decision.as_ref().unwrap().route,
            crate::router::RouteClass::Code
        );
        // SQLite にはセッションもメッセージも一切書き込まれていないこと
        assert_eq!(state.db_stats().unwrap().session_count, before_sessions);
        assert_eq!(state.db_stats().unwrap().message_count, before_messages);
    }

    #[test]
    fn regenerate_and_edit_branch_switch_preserve_distinct_route_decisions() {
        let mut state = AppState::with_in_memory_db();
        state.config.router.enabled = true;
        let sid = state.current_session_id.clone();

        // ターン1: 初回回答 (code)
        let p1 = state
            .begin_user_turn(&sid, "Rustの関数を書いて".to_string(), vec![])
            .unwrap();
        let user1_id = p1.assistant_parent_id.clone().unwrap();
        let a1_id = p1.assistant_message_id.clone();
        state.finish_assistant_turn_full(
            &sid,
            a1_id.clone(),
            p1.assistant_parent_id,
            "fn a() {}".to_string(),
            String::new(),
            None,
            vec![],
            vec![],
            None,
            Some(crate::router::RouteDecision {
                route: crate::router::RouteClass::Code,
                latency_ms: 18,
                applied_overrides: vec!["DRY 0.8".to_string()],
                fallback_reason: None,
            }),
        );

        // 再生成: 兄弟 assistant ブランチ2 (agent)
        let p_regen = state.begin_regenerate(&sid).unwrap();
        assert!(p_regen.router_config.enabled);
        assert_eq!(p_regen.last_user_query, "Rustの関数を書いて");
        let a2_id = p_regen.assistant_message_id.clone();
        state.finish_assistant_turn_full(
            &sid,
            a2_id.clone(),
            p_regen.assistant_parent_id,
            "テストを実行しました".to_string(),
            String::new(),
            None,
            vec![],
            vec![],
            None,
            Some(crate::router::RouteDecision {
                route: crate::router::RouteClass::Agent,
                latency_ms: 24,
                applied_overrides: vec!["Agent".to_string()],
                fallback_reason: None,
            }),
        );

        // `< 1/2 >` で a1 と a2 を切り替えた際、それぞれの route_decision が正確に復元される
        let branch1 = state.switch_branch(&sid, &a1_id).unwrap();
        assert_eq!(branch1.messages[1].sibling_count, 2);
        assert_eq!(
            branch1.messages[1].route_decision.as_ref().unwrap().route,
            crate::router::RouteClass::Code
        );

        let branch2 = state.switch_branch(&sid, &a2_id).unwrap();
        assert_eq!(
            branch2.messages[1].route_decision.as_ref().unwrap().route,
            crate::router::RouteClass::Agent
        );

        // 編集して再送信: 新しい user 兄弟ブランチ (rag)
        let p_edit = state
            .begin_edit_and_resend(&sid, &user1_id, "仕様書PDFから上限値を調べて".to_string())
            .unwrap();
        assert_eq!(p_edit.last_user_query, "仕様書PDFから上限値を調べて");
        state.finish_assistant_turn_full(
            &sid,
            p_edit.assistant_message_id,
            p_edit.assistant_parent_id,
            "1500msです".to_string(),
            String::new(),
            None,
            vec![],
            vec![],
            None,
            Some(crate::router::RouteDecision {
                route: crate::router::RouteClass::Rag,
                latency_ms: 20,
                applied_overrides: vec!["RAG".to_string()],
                fallback_reason: None,
            }),
        );

        let edited_view = state.get_session(&sid).unwrap();
        assert_eq!(
            edited_view.messages[1].route_decision.as_ref().unwrap().route,
            crate::router::RouteClass::Rag
        );
    }

    #[test]
    fn export_and_import_session_preserves_route_decision_and_task_progress() {
        let mut state = AppState::with_in_memory_db();
        let sid = state.current_session_id.clone();

        let p = state
            .begin_user_turn(&sid, "プロジェクト構成を調査して".to_string(), vec![])
            .unwrap();
        state.finish_assistant_turn_full(
            &sid,
            p.assistant_message_id,
            p.assistant_parent_id,
            "調査完了しました".to_string(),
            "計画を立てる".to_string(),
            None,
            vec![],
            vec![],
            Some(crate::config::TaskProgress {
                focus: "完了 (2/2 ステップ)".to_string(),
                steps: vec![
                    crate::config::PlanStep {
                        title: "ファイル一覧を確認".to_string(),
                        status: crate::config::PlanStepStatus::Done,
                    },
                    crate::config::PlanStep {
                        title: "結果を要約".to_string(),
                        status: crate::config::PlanStepStatus::Done,
                    },
                ],
                auto_generated: true,
            }),
            Some(crate::router::RouteDecision {
                route: crate::router::RouteClass::Agent,
                latency_ms: 23,
                applied_overrides: vec!["Agent".to_string()],
                fallback_reason: None,
            }),
        );

        let exported_json = serde_json::to_string(&state.get_session(&sid).unwrap()).unwrap();
        let deserialized: Session = serde_json::from_str(&exported_json).unwrap();
        let imported = state.import_session(deserialized);

        let assistant_msg = &imported.messages[1];
        assert_eq!(
            assistant_msg.route_decision.as_ref().unwrap().route,
            crate::router::RouteClass::Agent
        );
        assert_eq!(
            assistant_msg.route_decision.as_ref().unwrap().applied_overrides,
            vec!["Agent".to_string()]
        );
        assert_eq!(
            assistant_msg.task_progress.as_ref().unwrap().steps.len(),
            2
        );
    }

    #[test]
    fn compaction_and_file_checkpoint_revert_persist_in_sqlite() {
        let dir = std::env::temp_dir().join(format!(
            "noahs_ark_state_v211_{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&dir).unwrap();
        let ws = dir.to_str().unwrap().to_string();
        fs::write(dir.join("demo.txt"), "before\n").unwrap();

        let mut state = AppState::with_in_memory_db();
        state.set_workspace_dir(ws.clone()).unwrap();
        let sid = state.current_session_id.clone();

        // Populate 3 full turns (6 messages)
        for i in 1..=3 {
            let p = state
                .begin_user_turn(&sid, format!("Question {}", i), vec![])
                .unwrap();
            let mut tool_calls = vec![];
            if i == 3 {
                let out = crate::tools::write_workspace_file_with_checkpoint(
                    &ws,
                    "demo.txt",
                    "after\n",
                    PermissionLevel::AutoReview,
                )
                .unwrap();
                let cp_id = out.checkpoint.id.clone();
                let diff = out.checkpoint.diff.clone();
                state.save_file_checkpoints(vec![out.checkpoint]);
                tool_calls.push(ToolCallRecord {
                    id: "tc-1".to_string(),
                    name: "write_file".to_string(),
                    arguments: "{}".to_string(),
                    result: out.summary,
                    ok: true,
                    diff: Some(diff),
                    checkpoint_id: Some(cp_id),
                    file_path: Some("demo.txt".to_string()),
                    reverted: false,
                });
            }
            state.finish_assistant_turn(
                &sid,
                p.assistant_message_id,
                p.assistant_parent_id,
                format!("Answer {}", i),
                String::new(),
                None,
                vec![],
                tool_calls,
            );
        }

        // Revert checkpoint and verify disk + session ToolCallRecord both update
        let cp_id = state
            .get_session(&sid)
            .unwrap()
            .messages
            .last()
            .unwrap()
            .tool_calls[0]
            .checkpoint_id
            .clone()
            .unwrap();
        assert_eq!(fs::read_to_string(dir.join("demo.txt")).unwrap(), "after\n");
        state.revert_file_checkpoint(&cp_id).unwrap();
        assert_eq!(fs::read_to_string(dir.join("demo.txt")).unwrap(), "before\n");
        assert!(
            state
                .get_session(&sid)
                .unwrap()
                .messages
                .last()
                .unwrap()
                .tool_calls[0]
                .reverted
        );

        // Compact keeping 2 recent messages (1 full user+assistant turn)
        let prep = state.begin_compaction(&sid, 2).unwrap();
        assert_eq!(prep.older_messages.len(), 4);
        let compacted = state
            .apply_compacted_history(
                &sid,
                "- Summary bullet 1".to_string(),
                prep.split_idx,
                prep.expected_leaf_id.as_deref(),
                prep.expected_msg_count,
            )
            .unwrap();
        assert_eq!(compacted.messages.len(), 4); // summary user + ack assistant + Q3 + A3
        assert_eq!(compacted.messages[0].role, "user");
        assert_eq!(compacted.messages[1].role, "assistant");
        assert_eq!(compacted.messages[2].role, "user");
        assert_eq!(compacted.messages[2].content, "Question 3");

        let _ = fs::remove_dir_all(&dir);
    }
}
