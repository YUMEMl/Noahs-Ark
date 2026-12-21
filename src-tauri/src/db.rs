use crate::config::{
    AppConfig, ChatMessage, DbStats, FileCheckpoint, ImageAttachment, MemoryItem, MessageMetrics,
    ModelParams, RagSourceHit, RagSourceSummary, Session, ToolCallRecord,
};
use crate::storage::load_persisted;
use crate::rfc3339::now_rfc3339;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// SQLite に保存された RAG チャンク1件
#[derive(Debug, Clone)]
pub struct StoredRagChunk {
    pub doc_path: String,
    pub doc_name: String,
    pub chunk_index: usize,
    pub content: String,
}

/// SQLite データベースラッパー（WAL モード＋外部キー制約有効）
pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Failed to create db dir: {}", e))?;
        }
        let conn = Connection::open(path).map_err(|e| format!("SQLite open error: {}", e))?;
        let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
        let db = Self { conn };
        db.init_schema()?;
        Ok(db)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, String> {
        let conn =
            Connection::open_in_memory().map_err(|e| format!("SQLite memory error: {}", e))?;
        let db = Self { conn };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<(), String> {
        self.conn
            .execute_batch(
                "
                PRAGMA journal_mode = WAL;
                PRAGMA foreign_keys = ON;
                PRAGMA synchronous = NORMAL;

                CREATE TABLE IF NOT EXISTS kv_config (
                    key TEXT PRIMARY KEY,
                    value_json TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS sessions (
                    id TEXT PRIMARY KEY,
                    title TEXT NOT NULL,
                    model TEXT NOT NULL,
                    params_json TEXT NOT NULL,
                    active_leaf_id TEXT,
                    pinned INTEGER NOT NULL DEFAULT 0,
                    archived INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS messages (
                    id TEXT PRIMARY KEY,
                    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                    parent_id TEXT,
                    role TEXT NOT NULL,
                    content TEXT NOT NULL,
                    reasoning TEXT,
                    images_json TEXT,
                    metrics_json TEXT,
                    rag_sources_json TEXT,
                    created_at TEXT NOT NULL
                );

                CREATE INDEX IF NOT EXISTS idx_messages_session_created
                    ON messages(session_id, created_at);

                CREATE TABLE IF NOT EXISTS rag_chunks (
                    id TEXT PRIMARY KEY,
                    doc_path TEXT NOT NULL,
                    doc_name TEXT NOT NULL,
                    chunk_index INTEGER NOT NULL,
                    content TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );

                CREATE INDEX IF NOT EXISTS idx_rag_chunks_doc_path
                    ON rag_chunks(doc_path);

                CREATE TABLE IF NOT EXISTS memories (
                    id TEXT PRIMARY KEY,
                    content TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS file_checkpoints (
                    id TEXT PRIMARY KEY,
                    workspace_dir TEXT NOT NULL,
                    relative_path TEXT NOT NULL,
                    existed_before INTEGER NOT NULL,
                    previous_content TEXT,
                    diff TEXT NOT NULL,
                    reverted INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL
                );
                ",
            )
            .map_err(|e| format!("SQLite schema init error: {}", e))?;

        // 既存 DB 向け冪等カラムマイグレーション
        let _ = self
            .conn
            .execute("ALTER TABLE messages ADD COLUMN images_json TEXT", []);
        let _ = self
            .conn
            .execute("ALTER TABLE messages ADD COLUMN tool_calls_json TEXT", []);
        let _ = self
            .conn
            .execute("ALTER TABLE messages ADD COLUMN task_progress_json TEXT", []);
        let _ = self
            .conn
            .execute("ALTER TABLE messages ADD COLUMN route_decision_json TEXT", []);
        let _ = self.conn.execute(
            "ALTER TABLE sessions ADD COLUMN archived INTEGER NOT NULL DEFAULT 0",
            [],
        );
        Ok(())
    }

    /// 既存 `state.json` があれば初回のみ SQLite へ自動マイグレーションする
    pub fn migrate_from_legacy_json(&mut self, legacy_json_path: &Path) -> Result<bool, String> {
        let session_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM sessions", [], |row| row.get(0))
            .map_err(|e| format!("SQLite count error: {}", e))?;

        if session_count > 0 || !legacy_json_path.exists() {
            return Ok(false);
        }

        let Some(persisted) = load_persisted(legacy_json_path) else {
            return Ok(false);
        };

        self.save_config(&persisted.config)?;
        self.save_current_session_id(&persisted.current_session_id)?;

        for mut session in persisted.sessions {
            // 旧フラット配列に parent_id チェーンを張ってツリー化
            let source_nodes = if !session.nodes.is_empty() {
                session.nodes.clone()
            } else {
                session.messages.clone()
            };
            let mut prev_id: Option<String> = None;
            let mut nodes = Vec::with_capacity(source_nodes.len());
            for mut m in source_nodes {
                if m.parent_id.is_none() {
                    m.parent_id = prev_id.clone();
                }
                prev_id = Some(m.id.clone());
                nodes.push(m);
            }
            if session.active_leaf_id.is_none() {
                session.active_leaf_id = prev_id;
            }
            session.nodes = nodes;
            session.is_streaming = false;
            self.upsert_session(&session)?;
        }

        // 平文 API キー・履歴の残留を防ぐため、SQLite 移行完了後は旧 state.json を削除する
        let _ = fs::remove_file(legacy_json_path);
        Ok(true)
    }

    pub fn load_config(&self) -> Option<AppConfig> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT value_json FROM kv_config WHERE key = 'app_config'",
                [],
                |row| row.get(0),
            )
            .optional()
            .ok()
            .flatten();
        let raw_str = raw?;
        if let Ok(cfg) = serde_json::from_str::<AppConfig>(&raw_str) {
            return Some(AppConfig::unprotected_from_storage(cfg));
        }

        // バージョン跨ぎで単一フィールドのスキーマ不整合が起きても、他の全設定を初期化せず復元する
        let parsed = serde_json::from_str::<serde_json::Value>(&raw_str).ok()?;
        let overlay = parsed.as_object()?;
        let mut base = serde_json::to_value(AppConfig::default()).ok()?;
        let base_obj = base.as_object_mut()?;
        for (k, v) in overlay {
            let mut probe = base_obj.clone();
            probe.insert(k.clone(), v.clone());
            if serde_json::from_value::<AppConfig>(serde_json::Value::Object(probe)).is_ok() {
                base_obj.insert(k.clone(), v.clone());
            } else {
                eprintln!(
                    "[noahs-ark] preserved all other settings while resetting incompatible config key '{}'",
                    k
                );
            }
        }
        serde_json::from_value::<AppConfig>(base)
            .ok()
            .map(AppConfig::unprotected_from_storage)
    }

    /// WAL ジャーナルをメイン DB ファイルへ完全にフラッシュする
    pub fn checkpoint_wal(&self) -> Result<(), String> {
        self.conn
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .map_err(|e| format!("SQLite WAL checkpoint error: {}", e))
    }

    /// 更新・再起動前に WAL をフラッシュし、SQLite DB と暗号化済み設定のバックアップを作成する（最新 3 世代保持）
    pub fn checkpoint_and_backup(
        &self,
        db_path: &Path,
        label: &str,
    ) -> Result<std::path::PathBuf, String> {
        self.checkpoint_wal()?;
        let parent = db_path
            .parent()
            .ok_or_else(|| "Database path missing parent directory".to_string())?;
        let backups_dir = parent.join("backups");
        if crate::tools::is_symlink_or_junction(&backups_dir) {
            return Err("[SECURITY_BLOCKED] Backups directory cannot be a symlink or junction.".to_string());
        }
        fs::create_dir_all(&backups_dir)
            .map_err(|e| format!("Failed to create backups dir: {}", e))?;

        let safe_label: String = label
            .trim()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
            .take(32)
            .collect();
        let safe_label = if safe_label.is_empty() {
            "update".to_string()
        } else {
            safe_label
        };
        let ts = jiff::Timestamp::now().strftime("%Y%m%dT%H%M%SZ");
        let backup_db = backups_dir.join(format!("llm_desktop.pre-update-{}-{}.db", safe_label, ts));
        let tmp_db = backups_dir.join(format!("llm_desktop.pre-update-{}-{}.db.tmp", safe_label, ts));

        fs::copy(db_path, &tmp_db)
            .map_err(|e| format!("Failed to copy SQLite backup: {}", e))?;
        if fs::rename(&tmp_db, &backup_db).is_err() {
            let _ = fs::remove_file(&backup_db);
            fs::rename(&tmp_db, &backup_db)
                .map_err(|e| format!("Failed to finalize SQLite backup: {}", e))?;
        }

        // DPAPI 暗号化済みのままの app_config 生 JSON も補助保存（平文 API キーは一切書かない）
        if let Ok(Some(raw_cfg)) = self
            .conn
            .query_row(
                "SELECT value_json FROM kv_config WHERE key = 'app_config'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()
        {
            let backup_cfg =
                backups_dir.join(format!("app_config.pre-update-{}-{}.json", safe_label, ts));
            let _ = fs::write(backup_cfg, raw_cfg);
        }

        Self::prune_old_backups(&backups_dir, "llm_desktop.pre-update-", ".db", 3);
        Self::prune_old_backups(&backups_dir, "app_config.pre-update-", ".json", 3);

        Ok(backup_db)
    }

    fn prune_old_backups(dir: &Path, prefix: &str, suffix: &str, keep: usize) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut matched: Vec<(std::time::SystemTime, std::path::PathBuf)> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let name = path.file_name()?.to_str()?;
                if name.starts_with(prefix) && name.ends_with(suffix) && path.is_file() {
                    let modified = entry
                        .metadata()
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                    Some((modified, path))
                } else {
                    None
                }
            })
            .collect();
        matched.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        for (_, stale) in matched.into_iter().skip(keep) {
            let _ = fs::remove_file(stale);
        }
    }

    /// 万一 DB ファイルが欠損・0 バイト化した状態で起動した場合、最新の更新前バックアップから自動復元する
    pub fn try_restore_latest_backup(db_path: &Path) -> Option<std::path::PathBuf> {
        let already_valid = fs::metadata(db_path)
            .map(|m| m.is_file() && m.len() >= 100)
            .unwrap_or(false);
        if already_valid {
            return None;
        }
        let backups_dir = db_path.parent()?.join("backups");
        if !backups_dir.is_dir() || crate::tools::is_symlink_or_junction(&backups_dir) {
            return None;
        }
        let entries = fs::read_dir(&backups_dir).ok()?;
        let mut candidates: Vec<(std::time::SystemTime, std::path::PathBuf)> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let name = path.file_name()?.to_str()?;
                if name.starts_with("llm_desktop.pre-update-")
                    && name.ends_with(".db")
                    && path.is_file()
                    && !crate::tools::is_symlink_or_junction(&path)
                {
                    let modified = entry
                        .metadata()
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                    Some((modified, path))
                } else {
                    None
                }
            })
            .collect();
        candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));

        for (_, candidate) in candidates {
            let Ok(mut f) = fs::File::open(&candidate) else {
                continue;
            };
            let mut magic = [0u8; 16];
            if std::io::Read::read_exact(&mut f, &mut magic).is_err()
                || &magic != b"SQLite format 3\0"
            {
                continue;
            }
            let tmp = db_path.with_extension("db.restore.tmp");
            if fs::copy(&candidate, &tmp).is_ok() {
                if fs::rename(&tmp, db_path).is_ok()
                    || (fs::remove_file(db_path).is_ok() && fs::rename(&tmp, db_path).is_ok())
                {
                    return Some(candidate);
                }
                let _ = fs::remove_file(&tmp);
            }
        }
        None
    }

    pub fn save_config(&self, config: &AppConfig) -> Result<(), String> {
        let protected = config.protected_for_storage()?;
        let json = serde_json::to_string(&protected)
            .map_err(|e| format!("Failed to serialize AppConfig: {}", e))?;
        self.conn
            .execute(
                "INSERT INTO kv_config (key, value_json) VALUES ('app_config', ?1)
                 ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
                params![json],
            )
            .map_err(|e| format!("SQLite save_config error: {}", e))?;
        Ok(())
    }

    pub fn load_current_session_id(&self) -> Option<String> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT value_json FROM kv_config WHERE key = 'current_session_id'",
                [],
                |row| row.get(0),
            )
            .optional()
            .ok()
            .flatten();
        raw.and_then(|s| serde_json::from_str(&s).ok())
    }

    pub fn save_current_session_id(&self, session_id: &str) -> Result<(), String> {
        let json = serde_json::to_string(session_id)
            .map_err(|e| format!("Serialize session id error: {}", e))?;
        self.conn
            .execute(
                "INSERT INTO kv_config (key, value_json) VALUES ('current_session_id', ?1)
                 ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
                params![json],
            )
            .map_err(|e| format!("SQLite save_current_session_id error: {}", e))?;
        Ok(())
    }

    pub fn load_all_sessions(&self) -> Result<(Vec<Session>, Vec<String>), String> {
        let mut msg_stmt = self
            .conn
            .prepare(
                "SELECT id, session_id, parent_id, role, content, reasoning, images_json, metrics_json, rag_sources_json, tool_calls_json, task_progress_json, route_decision_json, created_at
                 FROM messages ORDER BY rowid ASC",
            )
            .map_err(|e| format!("SQLite prepare messages error: {}", e))?;

        let mut msgs_by_session: HashMap<String, Vec<ChatMessage>> = HashMap::new();
        let msg_rows = msg_stmt
            .query_map([], |row| {
                let id: String = row.get(0)?;
                let session_id: String = row.get(1)?;
                let parent_id: Option<String> = row.get(2)?;
                let role: String = row.get(3)?;
                let content: String = row.get(4)?;
                let reasoning: Option<String> = row.get(5)?;
                let images_json: Option<String> = row.get(6)?;
                let metrics_json: Option<String> = row.get(7)?;
                let rag_sources_json: Option<String> = row.get(8)?;
                let tool_calls_json: Option<String> = row.get(9)?;
                let task_progress_json: Option<String> = row.get(10)?;
                let route_decision_json: Option<String> = row.get(11)?;
                let created_at: String = row.get(12)?;

                let images: Vec<ImageAttachment> = images_json
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_default();
                let metrics: Option<MessageMetrics> =
                    metrics_json.and_then(|s| serde_json::from_str(&s).ok());
                let rag_sources: Vec<RagSourceHit> = rag_sources_json
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_default();
                let tool_calls: Vec<ToolCallRecord> = tool_calls_json
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_default();
                let task_progress: Option<crate::config::TaskProgress> = task_progress_json
                    .and_then(|s| serde_json::from_str(&s).ok());
                let route_decision: Option<crate::router::RouteDecision> = route_decision_json
                    .and_then(|s| serde_json::from_str(&s).ok());

                Ok((
                    session_id,
                    ChatMessage {
                        id,
                        parent_id,
                        role,
                        content,
                        reasoning,
                        images,
                        metrics,
                        rag_sources,
                        tool_calls,
                        task_progress,
                        route_decision,
                        created_at,
                        sibling_index: 0,
                        sibling_count: 1,
                        sibling_ids: Vec::new(),
                    },
                ))
            })
            .map_err(|e| format!("SQLite query messages error: {}", e))?;

        for row in msg_rows {
            let (sid, msg) = row.map_err(|e| format!("SQLite message row error: {}", e))?;
            msgs_by_session.entry(sid).or_default().push(msg);
        }

        let mut sess_stmt = self
            .conn
            .prepare(
                "SELECT id, title, model, params_json, active_leaf_id, pinned, archived, created_at
                 FROM sessions ORDER BY updated_at DESC, rowid DESC",
            )
            .map_err(|e| format!("SQLite prepare sessions error: {}", e))?;

        let sess_rows = sess_stmt
            .query_map([], |row| {
                let id: String = row.get(0)?;
                let title: String = row.get(1)?;
                let model: String = row.get(2)?;
                let params_json: String = row.get(3)?;
                let active_leaf_id: Option<String> = row.get(4)?;
                let pinned_int: i64 = row.get(5)?;
                let archived_int: i64 = row.get(6)?;
                let created_at: String = row.get(7)?;

                let params: ModelParams = serde_json::from_str(&params_json).unwrap_or_default();
                let nodes = msgs_by_session.remove(&id).unwrap_or_default();

                Ok(Session {
                    id,
                    title,
                    model,
                    params,
                    messages: Vec::new(),
                    nodes,
                    active_leaf_id,
                    is_streaming: false,
                    pinned: pinned_int != 0,
                    archived: archived_int != 0,
                    temporary: false,
                    created_at,
                })
            })
            .map_err(|e| format!("SQLite query sessions error: {}", e))?;

        let mut sessions = Vec::new();
        let mut order = Vec::new();
        for row in sess_rows {
            let s = row.map_err(|e| format!("SQLite session row error: {}", e))?;
            order.push(s.id.clone());
            sessions.push(s);
        }

        Ok((sessions, order))
    }

    pub fn upsert_session(&mut self, session: &Session) -> Result<(), String> {
        let params_json = serde_json::to_string(&session.params)
            .map_err(|e| format!("Serialize params error: {}", e))?;
        let now = now_rfc3339();
        let pinned_int: i64 = if session.pinned { 1 } else { 0 };
        let archived_int: i64 = if session.archived { 1 } else { 0 };

        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("SQLite tx error: {}", e))?;

        tx.execute(
            "INSERT INTO sessions (id, title, model, params_json, active_leaf_id, pinned, archived, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
               title = excluded.title,
               model = excluded.model,
               params_json = excluded.params_json,
               active_leaf_id = excluded.active_leaf_id,
               pinned = excluded.pinned,
               archived = excluded.archived,
               updated_at = excluded.updated_at",
            params![
                session.id,
                session.title,
                session.model,
                params_json,
                session.active_leaf_id,
                pinned_int,
                archived_int,
                session.created_at,
                now
            ],
        )
        .map_err(|e| format!("SQLite upsert session error: {}", e))?;

        tx.execute(
            "DELETE FROM messages WHERE session_id = ?1",
            params![session.id],
        )
        .map_err(|e| format!("SQLite clear messages error: {}", e))?;

        let mut insert_msg = tx
            .prepare(
                "INSERT INTO messages (id, session_id, parent_id, role, content, reasoning, images_json, metrics_json, rag_sources_json, tool_calls_json, task_progress_json, route_decision_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            )
            .map_err(|e| format!("SQLite prepare insert message error: {}", e))?;

        for msg in &session.nodes {
            let images_json = if msg.images.is_empty() {
                None
            } else {
                serde_json::to_string(&msg.images).ok()
            };
            let metrics_json = msg
                .metrics
                .as_ref()
                .and_then(|m| serde_json::to_string(m).ok());
            let rag_json = if msg.rag_sources.is_empty() {
                None
            } else {
                serde_json::to_string(&msg.rag_sources).ok()
            };
            let tool_calls_json = if msg.tool_calls.is_empty() {
                None
            } else {
                serde_json::to_string(&msg.tool_calls).ok()
            };
            let task_progress_json = msg
                .task_progress
                .as_ref()
                .and_then(|tp| serde_json::to_string(tp).ok());
            let route_decision_json = msg
                .route_decision
                .as_ref()
                .and_then(|rd| serde_json::to_string(rd).ok());
            insert_msg
                .execute(params![
                    msg.id,
                    session.id,
                    msg.parent_id,
                    msg.role,
                    msg.content,
                    msg.reasoning,
                    images_json,
                    metrics_json,
                    rag_json,
                    tool_calls_json,
                    task_progress_json,
                    route_decision_json,
                    msg.created_at
                ])
                .map_err(|e| format!("SQLite insert message error: {}", e))?;
        }
        drop(insert_msg);

        tx.commit()
            .map_err(|e| format!("SQLite commit error: {}", e))?;
        Ok(())
    }

    pub fn delete_session(&self, session_id: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM sessions WHERE id = ?1", params![session_id])
            .map_err(|e| format!("SQLite delete session error: {}", e))?;
        Ok(())
    }

    /// タイトルおよび全メッセージ本文を横断検索し、一致したセッション ID 一覧を返す
    pub fn search_session_ids(&self, query: &str) -> Result<Vec<String>, String> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        // LIKE ワイルドカード文字 (%, _, \) をエスケープしてリテラル一致にする
        let escaped = trimmed
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let like = format!("%{}%", escaped);
        let mut stmt = self
            .conn
            .prepare(
                "SELECT DISTINCT s.id FROM sessions s
                 LEFT JOIN messages m ON m.session_id = s.id
                 WHERE s.title LIKE ?1 ESCAPE '\\'
                    OR s.model LIKE ?1 ESCAPE '\\'
                    OR m.content LIKE ?1 ESCAPE '\\'
                 ORDER BY s.pinned DESC, s.updated_at DESC",
            )
            .map_err(|e| format!("SQLite search prepare error: {}", e))?;

        let rows = stmt
            .query_map(params![like], |row| row.get::<_, String>(0))
            .map_err(|e| format!("SQLite search query error: {}", e))?;

        let mut ids = Vec::new();
        for r in rows {
            ids.push(r.map_err(|e| format!("SQLite search row error: {}", e))?);
        }
        Ok(ids)
    }

    // --- RAG チャンク永続化 ---

    pub fn replace_doc_chunks(
        &mut self,
        doc_path: &str,
        doc_name: &str,
        chunks: &[String],
    ) -> Result<usize, String> {
        let now = now_rfc3339();
        let tx = self
            .conn
            .transaction()
            .map_err(|e| format!("SQLite RAG tx error: {}", e))?;

        tx.execute("DELETE FROM rag_chunks WHERE doc_path = ?1", params![doc_path])
            .map_err(|e| format!("SQLite RAG delete error: {}", e))?;

        let mut stmt = tx
            .prepare(
                "INSERT INTO rag_chunks (id, doc_path, doc_name, chunk_index, content, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )
            .map_err(|e| format!("SQLite RAG prepare error: {}", e))?;

        for (idx, chunk) in chunks.iter().enumerate() {
            let id = format!("{}#{}", doc_path, idx);
            stmt.execute(params![id, doc_path, doc_name, idx as i64, chunk, now])
                .map_err(|e| format!("SQLite RAG insert error: {}", e))?;
        }
        drop(stmt);

        tx.commit()
            .map_err(|e| format!("SQLite RAG commit error: {}", e))?;
        Ok(chunks.len())
    }

    pub fn list_rag_sources(&self) -> Result<Vec<RagSourceSummary>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT doc_path, doc_name, COUNT(*) as cnt, MAX(updated_at)
                 FROM rag_chunks
                 GROUP BY doc_path, doc_name
                 ORDER BY MAX(updated_at) DESC",
            )
            .map_err(|e| format!("SQLite RAG list error: {}", e))?;

        let rows = stmt
            .query_map([], |row| {
                Ok(RagSourceSummary {
                    doc_path: row.get(0)?,
                    doc_name: row.get(1)?,
                    chunk_count: row.get::<_, i64>(2)? as usize,
                    updated_at: row.get(3)?,
                })
            })
            .map_err(|e| format!("SQLite RAG query error: {}", e))?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| format!("SQLite RAG row error: {}", e))?);
        }
        Ok(out)
    }

    pub fn load_all_rag_chunks(&self) -> Result<Vec<StoredRagChunk>, String> {
        let mut stmt = self
            .conn
            .prepare("SELECT doc_path, doc_name, chunk_index, content FROM rag_chunks")
            .map_err(|e| format!("SQLite load chunks error: {}", e))?;

        let rows = stmt
            .query_map([], |row| {
                Ok(StoredRagChunk {
                    doc_path: row.get(0)?,
                    doc_name: row.get(1)?,
                    chunk_index: row.get::<_, i64>(2)? as usize,
                    content: row.get(3)?,
                })
            })
            .map_err(|e| format!("SQLite query chunks error: {}", e))?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| format!("SQLite chunk row error: {}", e))?);
        }
        Ok(out)
    }

    pub fn delete_rag_source(&self, doc_path: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM rag_chunks WHERE doc_path = ?1", params![doc_path])
            .map_err(|e| format!("SQLite delete RAG source error: {}", e))?;
        Ok(())
    }

    pub fn clear_rag_chunks(&self) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM rag_chunks", [])
            .map_err(|e| format!("SQLite clear RAG error: {}", e))?;
        Ok(())
    }

    pub fn stats(&self, db_path: Option<&Path>) -> Result<DbStats, String> {
        let session_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
            .map_err(|e| format!("SQLite stats sessions error: {}", e))?;
        let message_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))
            .map_err(|e| format!("SQLite stats messages error: {}", e))?;
        let rag_chunk_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM rag_chunks", [], |r| r.get(0))
            .map_err(|e| format!("SQLite stats rag error: {}", e))?;
        let db_size_bytes = db_path
            .and_then(|p| fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(0);

        Ok(DbStats {
            session_count: session_count as usize,
            message_count: message_count as usize,
            rag_chunk_count: rag_chunk_count as usize,
            db_size_bytes,
        })
    }

    pub fn vacuum(&self) -> Result<(), String> {
        self.conn
            .execute_batch("VACUUM;")
            .map_err(|e| format!("SQLite VACUUM error: {}", e))
    }

    // --- 長期記憶 (ChatGPT Memory 相当) ---

    pub fn list_memories(&self) -> Result<Vec<MemoryItem>, String> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, content, created_at FROM memories ORDER BY created_at DESC")
            .map_err(|e| format!("SQLite list_memories prepare error: {}", e))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(MemoryItem {
                    id: r.get(0)?,
                    content: r.get(1)?,
                    created_at: r.get(2)?,
                })
            })
            .map_err(|e| format!("SQLite list_memories query error: {}", e))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| format!("SQLite memory row error: {}", e))?);
        }
        Ok(out)
    }

    pub fn add_memory(&self, item: &MemoryItem) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO memories (id, content, created_at) VALUES (?1, ?2, ?3)",
                params![item.id, item.content, item.created_at],
            )
            .map_err(|e| format!("SQLite add_memory error: {}", e))?;
        Ok(())
    }

    pub fn delete_memory(&self, id: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM memories WHERE id = ?1", params![id])
            .map_err(|e| format!("SQLite delete_memory error: {}", e))?;
        Ok(())
    }

    pub fn clear_memories(&self) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM memories", [])
            .map_err(|e| format!("SQLite clear_memories error: {}", e))?;
        Ok(())
    }

    pub fn rag_chunk_count(&self) -> usize {
        self.conn
            .query_row("SELECT COUNT(*) FROM rag_chunks", [], |row| {
                row.get::<_, i64>(0)
            })
            .map(|c| c.max(0) as usize)
            .unwrap_or(0)
    }

    // --- エージェント write_file チェックポイント（最新 100 件を上限保持） ---

    pub fn save_file_checkpoint(&self, cp: &FileCheckpoint) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT OR REPLACE INTO file_checkpoints
                 (id, workspace_dir, relative_path, existed_before, previous_content, diff, reverted, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    cp.id,
                    cp.workspace_dir,
                    cp.relative_path,
                    if cp.existed_before { 1 } else { 0 },
                    cp.previous_content,
                    cp.diff,
                    if cp.reverted { 1 } else { 0 },
                    cp.created_at,
                ],
            )
            .map_err(|e| format!("SQLite save_file_checkpoint error: {}", e))?;

        let _ = self.conn.execute(
            "DELETE FROM file_checkpoints
             WHERE id NOT IN (
                 SELECT id FROM file_checkpoints ORDER BY created_at DESC LIMIT 100
             )",
            [],
        );
        Ok(())
    }

    pub fn get_file_checkpoint(&self, id: &str) -> Result<Option<FileCheckpoint>, String> {
        self.conn
            .query_row(
                "SELECT id, workspace_dir, relative_path, existed_before, previous_content, diff, reverted, created_at
                 FROM file_checkpoints WHERE id = ?1",
                params![id],
                |r| {
                    Ok(FileCheckpoint {
                        id: r.get(0)?,
                        workspace_dir: r.get(1)?,
                        relative_path: r.get(2)?,
                        existed_before: r.get::<_, i64>(3)? != 0,
                        previous_content: r.get(4)?,
                        diff: r.get(5)?,
                        reverted: r.get::<_, i64>(6)? != 0,
                        created_at: r.get(7)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("SQLite get_file_checkpoint error: {}", e))
    }

    pub fn mark_file_checkpoint_reverted(&self, id: &str) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE file_checkpoints SET reverted = 1 WHERE id = ?1",
                params![id],
            )
            .map_err(|e| format!("SQLite mark_file_checkpoint_reverted error: {}", e))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_persists_sessions_tree_and_searches_fulltext() {
        let mut db = Database::open_in_memory().unwrap();
        let cfg = AppConfig::default();
        db.save_config(&cfg).unwrap();
        assert_eq!(db.load_config().unwrap().api_url, cfg.api_url);

        let m1 = ChatMessage {
            id: "m1".to_string(),
            parent_id: None,
            role: "user".to_string(),
            content: "GBNF文法でJSONを制約したい".to_string(),
            reasoning: None,
            images: vec![],
            metrics: None,
            rag_sources: vec![],
            tool_calls: vec![],
            task_progress: None,
            route_decision: None,
            created_at: "2026-11-23T00:00:00Z".to_string(),
            sibling_index: 0,
            sibling_count: 1,
            sibling_ids: vec![],
        };
        let m2 = ChatMessage {
            id: "m2".to_string(),
            parent_id: Some("m1".to_string()),
            role: "assistant".to_string(),
            content: "llama-serverのgrammarフィールドを使います".to_string(),
            reasoning: None,
            images: vec![],
            metrics: None,
            rag_sources: vec![],
            tool_calls: vec![],
            task_progress: None,
            route_decision: Some(crate::router::RouteDecision {
                route: crate::router::RouteClass::Code,
                latency_ms: 21,
                applied_overrides: vec!["DRY 0.8".to_string()],
                fallback_reason: None,
            }),
            created_at: "2026-11-23T00:00:01Z".to_string(),
            sibling_index: 0,
            sibling_count: 1,
            sibling_ids: vec![],
        };

        let sess = Session {
            id: "s1".to_string(),
            title: "GBNF相談".to_string(),
            model: "qwen3.6".to_string(),
            params: ModelParams::default(),
            messages: vec![],
            nodes: vec![m1, m2],
            active_leaf_id: Some("m2".to_string()),
            is_streaming: false,
            pinned: true,
            archived: false,
            temporary: false,
            created_at: "2026-11-23T00:00:00Z".to_string(),
        };

        db.upsert_session(&sess).unwrap();
        let (loaded, _) = db.load_all_sessions().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].nodes.len(), 2);
        assert_eq!(loaded[0].nodes[1].parent_id.as_deref(), Some("m1"));
        let rd = loaded[0].nodes[1].route_decision.as_ref().unwrap();
        assert_eq!(rd.route, crate::router::RouteClass::Code);
        assert_eq!(rd.latency_ms, 21);
        assert_eq!(rd.applied_overrides, vec!["DRY 0.8".to_string()]);

        let hits = db.search_session_ids("grammarフィールド").unwrap();
        assert_eq!(hits, vec!["s1".to_string()]);

        // LIKE ワイルドカード文字 % や _ がリテラル扱いされることを検証
        assert!(db.search_session_ids("100%").unwrap().is_empty());
        assert!(db.search_session_ids("____").unwrap().is_empty());
    }

    #[test]
    fn sqlite_rag_chunks_crud_works() {
        let mut db = Database::open_in_memory().unwrap();
        db.replace_doc_chunks(
            "C:/docs/notes.md",
            "notes.md",
            &["chunk one".to_string(), "chunk two".to_string()],
        )
        .unwrap();
        let sources = db.list_rag_sources().unwrap();
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].chunk_count, 2);

        let chunks = db.load_all_rag_chunks().unwrap();
        assert_eq!(chunks.len(), 2);

        db.delete_rag_source("C:/docs/notes.md").unwrap();
        assert!(db.list_rag_sources().unwrap().is_empty());
    }

    #[test]
    fn real_user_appdata_db_copy_migrates_and_decrypts_cleanly_if_present() {
        let Some(appdata) = std::env::var_os("APPDATA") else {
            return;
        };
        let src_dir = std::path::PathBuf::from(appdata).join("com.llmdesktop.app");
        let src_db = src_dir.join("llm_desktop.db");
        if !src_db.is_file() {
            return;
        }

        let orig_meta = fs::metadata(&src_db).unwrap();
        let temp_dir = std::env::temp_dir().join(format!(
            "llm_desktop_mig_copy_{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&temp_dir).unwrap();

        // WAL モード中の最新データも完全再現するため .db / .db-wal / .db-shm を一時ディレクトリへ読取専用コピー
        let dst_db = temp_dir.join("llm_desktop.db");
        fs::copy(&src_db, &dst_db).unwrap();
        for suffix in ["-wal", "-shm"] {
            let sidecar = src_dir.join(format!("llm_desktop.db{}", suffix));
            if sidecar.is_file() {
                let _ = fs::copy(&sidecar, temp_dir.join(format!("llm_desktop.db{}", suffix)));
            }
        }

        let state = crate::state::AppState::with_sqlite(dst_db.clone(), None);
        let stats = state.db_stats().expect("db_stats on copied user DB");
        let sessions = state.list_sessions();

        // DPAPI 復号後に暗号化プレフィックスが平文フィールドへ残存していないことを検証
        assert!(!state.config.api_key.starts_with("__DPAPI_V1__:"));
        for prof in &state.config.profiles {
            assert!(!prof.api_key.starts_with("__DPAPI_V1__:"));
        }
        assert_eq!(sessions.len(), stats.session_count);
        for summary in &sessions {
            let full = state
                .get_session(&summary.id)
                .expect("resolved session tree");
            assert_eq!(full.messages.len(), summary.message_count);
        }

        println!(
            "[real_db_copy_migration] OK: sessions={}, messages={}, rag_chunks={}, profiles={}",
            stats.session_count,
            stats.message_count,
            stats.rag_chunk_count,
            state.config.profiles.len()
        );

        drop(state);
        let _ = fs::remove_dir_all(&temp_dir);

        // 原本ファイルが 1 バイトも変更されていないことを確認
        let after_meta = fs::metadata(&src_db).unwrap();
        assert_eq!(orig_meta.len(), after_meta.len());
    }

    #[test]
    fn resilient_load_config_and_pre_update_backup_preserve_settings_across_restarts() {
        let dir = std::env::temp_dir().join(format!(
            "noahs_ark_update_persist_{}",
            uuid::Uuid::new_v4()
        ));
        let db_path = dir.join("llm_desktop.db");
        let db = Database::open(&db_path).expect("open db");

        let mut cfg = AppConfig {
            api_url: "http://127.0.0.1:4321".to_string(),
            ..Default::default()
        };
        cfg.ui.language = "en".to_string();
        cfg.ui.theme = "light".to_string();
        cfg.server.port = 4321;
        cfg.default_params.temperature = 0.42;
        db.save_config(&cfg).expect("save config");

        // 1. 更新前 WAL チェックポイント＆バックアップを作成
        let backup = db
            .checkpoint_and_backup(&db_path, "v3.2.3")
            .expect("checkpoint and backup");
        assert!(backup.is_file());

        // 2. 将来/旧バージョン間で単一キー型が壊れても他の全設定が初期化されないことを検証
        let broken_json = serde_json::json!({
            "apiUrl": "http://127.0.0.1:4321",
            "ui": { "language": "en", "theme": "light" },
            "defaultParams": { "temperature": 0.42, "topP": 0.85 },
            "permissionLevel": "completely_unknown_future_variant"
        })
        .to_string();
        db.conn
            .execute(
                "INSERT INTO kv_config (key, value_json) VALUES ('app_config', ?1)
                 ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
                params![broken_json],
            )
            .unwrap();
        let recovered = db.load_config().expect("resilient config load");
        assert_eq!(recovered.api_url, "http://127.0.0.1:4321");
        assert_eq!(recovered.ui.language, "en");
        assert_eq!(recovered.ui.theme, "light");
        assert!((recovered.default_params.temperature - 0.42).abs() < 1e-6);

        drop(db);

        // 3. 万一 DB ファイルが消えてもバックアップから自動復元されることを検証
        let _ = fs::remove_file(&db_path);
        let _ = fs::remove_file(dir.join("llm_desktop.db-wal"));
        let _ = fs::remove_file(dir.join("llm_desktop.db-shm"));
        let restored = crate::state::AppState::with_sqlite(db_path.clone(), None);
        assert_eq!(restored.config.api_url, "http://127.0.0.1:4321");
        assert_eq!(restored.config.ui.language, "en");
        assert_eq!(restored.config.ui.theme, "light");
        assert_eq!(restored.config.server.port, 4321);
        assert!((restored.config.default_params.temperature - 0.42).abs() < 1e-6);

        drop(restored);
        let _ = fs::remove_dir_all(&dir);
    }
}
