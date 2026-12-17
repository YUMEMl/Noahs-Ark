mod compaction;
mod config_ops;
mod sessions;
#[cfg(test)]
mod tests;
mod turns;

pub use compaction::CompactionPreparation;
pub use sessions::resolve_session_view;
pub use turns::{append_agent_mode_prompt, TurnPreparation};

use crate::config::{AppConfig, FileCheckpoint, Session};
use crate::db::Database;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{oneshot, Mutex};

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
    /// 更新直後の高速再起動でもロック競合や DB 欠損で設定が初期化されないようリトライとバックアップ復元を行う
    pub fn with_sqlite(db_path: PathBuf, legacy_json_path: Option<PathBuf>) -> Self {
        if let Some(restored_from) = Database::try_restore_latest_backup(&db_path) {
            eprintln!(
                "[noahs-ark] restored database from pre-update backup: {}",
                restored_from.display()
            );
        }

        let mut db = None;
        let mut last_err = String::new();
        for attempt in 0..5 {
            match Database::open(&db_path) {
                Ok(d) => {
                    db = Some(d);
                    break;
                }
                Err(err) => {
                    last_err = err;
                    if attempt < 4 {
                        std::thread::sleep(std::time::Duration::from_millis(150));
                    }
                }
            }
        }
        if db.is_none() {
            eprintln!(
                "[llm-desktop] SQLite open failed after retries, using memory: {}",
                last_err
            );
        }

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
            let loaded_cfg = database.load_config();
            let saved_current = database.load_current_session_id();
            let (loaded_sessions, loaded_order) =
                database.load_all_sessions().unwrap_or_default();
            let mut config = match loaded_cfg {
                Some(cfg) => cfg,
                None => {
                    let mut fresh = AppConfig::default();
                    if loaded_sessions.is_empty() {
                        fresh.ui.language_configured = false;
                    }
                    fresh
                }
            };
            crate::i18n::set_ui_language(&config.ui.language);
            crate::config::set_offline_lock_mirror(config.offline_mode);
            let migrated_offline_lan = config.migrate_offline_allow_lan();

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
            if migrated_offline_lan {
                state.persist_config();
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

    /// Save the config and report a failure (for example when an API key can't be
    /// encrypted). Commands that save secrets use this so the error reaches the user.
    pub fn try_persist_config(&self) -> Result<(), String> {
        let result = match self.db {
            Some(ref db) => db.save_config(&self.config),
            None => Ok(()),
        };
        self.persist_current_session_id();
        result
    }

    pub fn persist_config(&self) {
        if let Err(err) = self.try_persist_config() {
            eprintln!("[llm-desktop] save_config error: {}", err);
        }
    }

    fn persist_current_session_id(&self) {
        if let Some(ref db) = self.db {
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

    /// アプリ更新・再起動直前に設定と WAL を確実にフラッシュ＆バックアップし、SQLite ファイルロックを完全解放する
    pub fn prepare_for_update_exit(&mut self, label: &str) -> Result<Option<PathBuf>, String> {
        self.persist_config();
        let backup_path = match (&self.db, &self.db_path) {
            (Some(db), Some(path)) => Some(db.checkpoint_and_backup(path, label)?),
            (Some(db), None) => {
                db.checkpoint_wal()?;
                None
            }
            _ => None,
        };
        // 再起動先プロセスが即座に DB を開けるようハンドルを閉じる
        self.db = None;
        Ok(backup_path)
    }

    /// 更新の起動（NSIS 起動 / Portable 差し替え / 再起動）に失敗した場合に、
    /// `prepare_for_update_exit` で閉じた SQLite を再オープンして永続化を復旧する。
    /// これを呼ばないと以降の persist_* がすべて無音で no-op になり、会話・設定が失われる。
    pub fn reopen_db_after_failed_update(&mut self) -> Result<(), String> {
        if self.db.is_some() {
            return Ok(());
        }
        let Some(path) = self.db_path.clone() else {
            return Err("No on-disk database path to reopen (in-memory session).".to_string());
        };
        // 起動時と同様、AV スキャン等の一時的なロックに備えて短くリトライする（失敗経路でのみ実行される）
        let mut last_err = String::new();
        for attempt in 0..3 {
            match Database::open(&path) {
                Ok(db) => {
                    self.db = Some(db);
                    break;
                }
                Err(err) => {
                    last_err = err;
                    if attempt < 2 {
                        std::thread::sleep(std::time::Duration::from_millis(150));
                    }
                }
            }
        }
        if self.db.is_none() {
            return Err(format!("Failed to reopen database: {}", last_err));
        }

        // DB が閉じていた間に完了したストリーム等を取りこぼさないよう、設定と全セッションを書き戻す。
        // 更新失敗時のみの稀な経路なので、速度より確実性を優先する。
        self.persist_config();
        let session_ids: Vec<String> = self.sessions.keys().cloned().collect();
        for sid in session_ids {
            self.persist_session(&sid);
        }
        Ok(())
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}
