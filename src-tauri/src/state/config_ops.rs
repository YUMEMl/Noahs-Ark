use super::AppState;
use crate::config::{
    AppConfig, DbStats, EndpointProfile, MemoryItem, ModelParams, PermissionLevel, RagConfig,
    RagIndexReport, RagSourceHit, RagSourceSummary, ServerLaunchConfig, SystemPromptPreset,
    UiPreferences,
};
use crate::rag::{prepare_rag_documents, search_chunks, PreparedRagDoc};
use crate::rfc3339::now_rfc3339;
use std::path::Path;
use uuid::Uuid;

impl AppState {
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
        self.set_params_for(&sid, params);
    }

    /// Set the parameters of one chat (and the defaults), whichever chat is open now.
    pub fn set_params_for(&mut self, session_id: &str, params: ModelParams) {
        if let Some(session) = self.sessions.get_mut(session_id) {
            session.params = params.clone();
        }
        self.config.default_params = params;
        self.persist_config();
        self.persist_session(session_id);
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

    pub fn set_profiles(&mut self, profiles: Vec<EndpointProfile>) -> Result<(), String> {
        self.config.profiles = profiles;
        self.try_persist_config()
    }

    pub fn set_ui_preferences(&mut self, ui: UiPreferences) -> Result<(), String> {
        ui.validate()?;
        self.config.system_prompt = crate::config::sync_builtin_system_prompt_for_language(
            &self.config.system_prompt,
            &ui.language,
        );
        crate::i18n::set_ui_language(&ui.language);
        self.config.ui = ui;
        self.persist_config();
        Ok(())
    }

    pub fn set_rag_config(&mut self, mut rag: RagConfig) -> Result<(), String> {
        if rag.top_k == 0 || rag.top_k > 20 {
            return Err("RAG topK must be between 1 and 20".to_string());
        }
        if !rag.min_score.is_finite() || !(0.0..=10.0).contains(&rag.min_score) {
            return Err("RAG minScore must be a finite number between 0.0 and 10.0".to_string());
        }
        if rag.disabled_sources.len() > 2_000 {
            return Err("RAG disabledSources cannot exceed 2000 entries".to_string());
        }
        let mut deduped = Vec::with_capacity(rag.disabled_sources.len());
        for s in rag.disabled_sources {
            let t = s.trim();
            if !t.is_empty() && !deduped.iter().any(|x: &String| x.eq_ignore_ascii_case(t)) {
                deduped.push(t.to_string());
            }
        }
        rag.disabled_sources = deduped;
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
        self.config.web_search_enabled = if self.config.offline_mode {
            false
        } else {
            enabled
        };
        self.persist_config();
    }

    /// 送信ターンで実際に使う Auto-Router 設定。
    /// 完全オフラインロック中はローカル以外のルーター URL へユーザー発話を送らないよう無効化する
    /// （判定はメイン LLM と同じ `AppConfig::network_policy` 基準）。保存済み設定そのものは変更しない。
    pub fn effective_router_config(&self) -> crate::router::AutoRouterConfig {
        let mut router = self.config.router.clone();
        if !self.config.network_policy().allows(&router.api_url) {
            router.enabled = false;
        }
        router
    }

    pub fn set_offline_allow_lan(&mut self, allowed: bool) {
        self.config.offline_allow_lan = Some(allowed);
        self.persist_config();
    }

    pub fn set_offline_mode(&mut self, enabled: bool) {
        self.config.offline_mode = enabled;
        crate::config::set_offline_lock_mirror(enabled);
        if enabled {
            self.config.web_search_enabled = false;
        }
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
            created_at: now_rfc3339(),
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
        let chunks: Vec<_> = db
            .load_all_rag_chunks()?
            .into_iter()
            .filter(|c| self.config.rag.is_doc_enabled(&c.doc_path))
            .collect();
        if chunks.is_empty() {
            return Ok(Vec::new());
        }
        let k = top_k.unwrap_or(self.config.rag.top_k).clamp(1, 20);
        Ok(search_chunks(&chunks, query, k, self.config.rag.min_score))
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
        // Keep only approvals that still match a configured server, so removing a server or
        // changing its command means asking again.
        let current: Vec<String> = servers.iter().map(crate::mcp::mcp_launch_fingerprint).collect();
        self.config
            .mcp_approved_launches
            .retain(|fp| current.contains(fp));
        self.config.mcp_servers = servers;
        self.try_persist_config()?;
        Ok(self.config.redacted_for_ipc())
    }
}
