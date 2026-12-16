use super::{resolve_session_view, AppState, MAX_MESSAGE_CONTENT_BYTES};
use crate::config::{
    ChatMessage, ImageAttachment, MessageMetrics, ModelParams, PermissionLevel, RagSourceHit,
    ToolCallRecord, MAX_IMAGE_PAYLOADS_PER_MESSAGE,
};
use crate::rag::build_rag_augmented_system_prompt;
use crate::tools::load_workspace_instruction_file;
use chrono::Utc;
use tokio::sync::oneshot;
use uuid::Uuid;

impl AppState {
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
        let ui_language = self.config.ui.language.clone();
        let is_en = ui_language.eq_ignore_ascii_case("en");
        let synced_prompt = crate::config::sync_builtin_system_prompt_for_language(
            &self.config.system_prompt,
            &ui_language,
        );
        let base_system_prompt = if synced_prompt.trim() == "You are a helpful assistant." {
            "You are a helpful assistant. Answer concisely and accurately in the user's language."
                .to_string()
        } else {
            synced_prompt
        };
        let http_client = self.http_client.clone();

        if self.config.offline_mode && !crate::config::is_local_llm_endpoint(&api_url) {
            return Err(if is_en {
                format!(
                    "[OFFLINE_MODE] Cannot send requests to non-local endpoint ({}) while Offline Mode is enabled.",
                    api_url
                )
            } else {
                format!(
                    "[OFFLINE_MODE] 完全オフラインロック有効中はローカル以外のエンドポイント ({}) へ送信できません。",
                    api_url
                )
            });
        }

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
            web_search_enabled: self.config.web_search_enabled && !self.config.offline_mode,
            workspace_dir: self.config.workspace_dir.clone(),
            permission_level: self.config.permission_level,
            auto_review_extra_readonly_prefixes: self
                .config
                .auto_review_extra_readonly_prefixes
                .clone(),
            ui_language,
            router_config: self.effective_router_config(),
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
        "For simple 1-step questions or casual chat, do NOT call `update_plan`. Only call `update_plan` when handling multi-step tasks (3+ steps) to share your concise checklist (statuses: pending / in_progress / done / failed / skipped) and current `focus` summary with the user, written in the same language as the user's message.",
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
    pub ui_language: String,
    pub router_config: crate::router::AutoRouterConfig,
    pub abort_rx: oneshot::Receiver<()>,
    pub http_client: reqwest::Client,
}
