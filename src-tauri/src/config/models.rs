use super::presets::ModelParams;
use serde::{Deserialize, Serialize};

/// 長期記憶アイテム（ChatGPT Memory 相当・SQLite 永続化）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MemoryItem {
    pub id: String,
    pub content: String,
    pub created_at: String,
}

/// エージェント `write_file` 実行前のファイル復元チェックポイント
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileCheckpoint {
    pub id: String,
    pub workspace_dir: String,
    pub relative_path: String,
    pub existed_before: bool,
    pub previous_content: Option<String>,
    pub diff: String,
    #[serde(default)]
    pub reverted: bool,
    pub created_at: String,
}

impl FileCheckpoint {
    /// 復元可能かどうか（新規作成ファイルまたは 512KB 以下の UTF-8 テキストスナップショット取得済み）
    pub fn can_revert(&self) -> bool {
        !self.existed_before || self.previous_content.is_some()
    }
}

/// エージェントツール実行記録（ツールカード表示用）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallRecord {
    pub id: String,
    pub name: String,
    pub arguments: String,
    pub result: String,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default)]
    pub reverted: bool,
}

impl ToolCallRecord {
    pub fn simple(
        id: String,
        name: String,
        arguments: String,
        result: String,
        ok: bool,
    ) -> Self {
        Self {
            id,
            name,
            arguments,
            result,
            ok,
            diff: None,
            checkpoint_id: None,
            file_path: None,
            reverted: false,
        }
    }
}

/// 生成パフォーマンス計測メトリクス
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MessageMetrics {
    pub ttft_ms: Option<u64>,
    pub duration_ms: u64,
    pub prompt_tokens: Option<u32>,
    pub completion_tokens: Option<u32>,
    pub tokens_per_second: Option<f64>,
    /// 思考プロセス経過時間 (ms)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_ms: Option<u64>,
    /// プロンプト KV キャッシュ再利用トークン数 (`timings.cache_n` / `cached_tokens`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_tokens: Option<u32>,
}

/// RAG 検索で引用されたチャンク情報
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RagSourceHit {
    pub doc_name: String,
    pub doc_path: String,
    pub chunk_index: usize,
    pub score: f64,
    pub snippet: String,
    /// システムプロンプト注入用の完全チャンク本文（IPC/DB にはシリアライズしない）
    #[serde(skip)]
    pub full_content: String,
}

/// RAG 登録ドキュメントサマリ
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RagSourceSummary {
    pub doc_path: String,
    pub doc_name: String,
    pub chunk_count: usize,
    pub updated_at: String,
}

/// RAG インデックス登録結果
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RagIndexReport {
    pub files_indexed: usize,
    pub chunks_created: usize,
    pub skipped_files: usize,
}

/// 画像添付（Vision / VLM 向け Data URI）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImageAttachment {
    pub name: String,
    pub mime_type: String,
    /// `data:image/...;base64,...` 形式
    pub data_url: String,
}

/// 1メッセージあたり送信可能な画像/動画抽出フレーム上限（15枚添付×最大4フレームまで許容）
pub const MAX_IMAGE_PAYLOADS_PER_MESSAGE: usize = 60;

impl ImageAttachment {
    pub fn validate(&self) -> Result<(), String> {
        if !matches!(
            self.mime_type.as_str(),
            "image/png" | "image/jpeg" | "image/webp" | "image/gif"
        ) {
            return Err(format!("Unsupported image MIME type: {}", self.mime_type));
        }
        let expected_prefix = format!("data:{};base64,", self.mime_type);
        if !self.data_url.starts_with(&expected_prefix) {
            return Err("Image data URL does not match declared MIME type".to_string());
        }
        // 圧縮・リサイズ後の base64 上限（約 20MB バイナリ相当 = 28MB base64。5GB 原寸動画/巨大ファイルはフロント側でフレーム抽出・圧縮して OOM を回避）
        if self.data_url.len() > 28 * 1024 * 1024 {
            return Err(format!(
                "Encoded image '{}' exceeds 20MB payload limit",
                self.name
            ));
        }
        Ok(())
    }
}

/// GPU リアルタイム稼働状況（nvidia-smi 取得）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GpuTelemetry {
    pub name: String,
    pub vram_used_mb: u64,
    pub vram_total_mb: u64,
    pub utilization_pct: u32,
    pub temperature_c: u32,
}

/// 並列比較モード 1 スロットの設定
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareSlotConfig {
    pub slot: String, // "left" | "right"
    pub model: String,
    pub params: ModelParams,
    pub system_prompt: String,
}

/// 並列比較モード用リアルタイムストリームイベント（`llm:compare-stream`）
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CompareStreamEvent {
    #[serde(rename_all = "camelCase")]
    Chunk { slot: String, delta: String },
    #[serde(rename_all = "camelCase")]
    Reasoning { slot: String, delta: String },
    #[serde(rename_all = "camelCase")]
    Done {
        slot: String,
        model: String,
        metrics: Option<MessageMetrics>,
    },
    #[serde(rename_all = "camelCase")]
    Aborted { slot: String },
    #[serde(rename_all = "camelCase")]
    Error { slot: String, message: String },
}

/// ライブ作業ステップの状態（Todo / 進捗ステップ表示用）
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PlanStepStatus {
    Pending,
    InProgress,
    Done,
    Failed,
    Skipped,
}

/// 作業チェックリストの 1 ステップ
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlanStep {
    pub title: String,
    pub status: PlanStepStatus,
}

/// リアルタイム作業要約・ステップ進捗スナップショット
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TaskProgress {
    #[serde(default)]
    pub focus: String,
    #[serde(default)]
    pub steps: Vec<PlanStep>,
    /// モデル明示呼び出し (`update_plan`) か、実行フェーズ自動要約かの識別
    #[serde(default)]
    pub auto_generated: bool,
}

/// チャットメッセージ（ツリーノード：`parent_id` でブランチ構造を表現）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    pub role: String,
    pub content: String,
    pub reasoning: Option<String>,
    #[serde(default)]
    pub images: Vec<ImageAttachment>,
    #[serde(default)]
    pub metrics: Option<MessageMetrics>,
    #[serde(default)]
    pub rag_sources: Vec<RagSourceHit>,
    #[serde(default)]
    pub tool_calls: Vec<ToolCallRecord>,
    #[serde(default)]
    pub task_progress: Option<TaskProgress>,
    #[serde(default)]
    pub route_decision: Option<crate::router::RouteDecision>,
    pub created_at: String,
    /// アクティブ経路描画用（フロントでの `< 1 / N >` ブランチ切替に使用、永続化不要）
    #[serde(default)]
    pub sibling_index: usize,
    #[serde(default)]
    pub sibling_count: usize,
    #[serde(default)]
    pub sibling_ids: Vec<String>,
}

/// セッション詳細（`messages` にはアクティブブランチ経路のメッセージ列、`all_nodes` には全ツリーノードを保持可能）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub title: String,
    pub model: String,
    pub params: ModelParams,
    /// フロントエンド描画用のアクティブブランチ経路（各メッセージに sibling 情報付与済み）
    pub messages: Vec<ChatMessage>,
    /// 内部ツリー全ノード（保存・インポート・ブランチ切替用）
    #[serde(default)]
    pub nodes: Vec<ChatMessage>,
    #[serde(default)]
    pub active_leaf_id: Option<String>,
    pub is_streaming: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub archived: bool,
    /// 一時チャット（ChatGPT Temporary Chat 相当: SQLite へ永続化しない）
    #[serde(default)]
    pub temporary: bool,
    pub created_at: String,
}

/// サイドバー一覧用サマリ
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub id: String,
    pub title: String,
    pub model: String,
    pub message_count: usize,
    pub is_streaming: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub temporary: bool,
    #[serde(default)]
    pub preview: String,
    pub created_at: String,
    /// 最後にメッセージが付いた時刻（なければ作成時刻）。サイドバーの「今日／昨日」分けに使う
    #[serde(default)]
    pub updated_at: String,
}

/// 会話の最終更新時刻。一番新しいメッセージの時刻と会話の作成時刻のうち、新しい方を返す
/// （分岐して作った会話は古いメッセージを引き継ぐが、作成時刻で「今日」に並ぶ）。
/// 読めない時刻は無視し、読めた時刻は RFC3339 に整えて返す。どれも読めなければ作成時刻の文字列を返す。
fn last_activity_at(s: &Session) -> String {
    s.nodes
        .iter()
        .chain(s.messages.iter())
        .map(|m| m.created_at.as_str())
        .chain(std::iter::once(s.created_at.as_str()))
        .filter_map(|raw| chrono::DateTime::parse_from_rfc3339(raw).ok())
        .max()
        .map(|t| t.to_rfc3339())
        .unwrap_or_else(|| s.created_at.clone())
}

impl From<&Session> for SessionSummary {
    fn from(s: &Session) -> Self {
        let preview = s
            .messages
            .last()
            .map(|m| {
                let line = m.content.trim().lines().next().unwrap_or("");
                let short: String = line.chars().take(60).collect();
                if line.chars().count() > 60 {
                    format!("{}...", short)
                } else {
                    short
                }
            })
            .unwrap_or_default();

        Self {
            id: s.id.clone(),
            title: s.title.clone(),
            model: s.model.clone(),
            message_count: s.messages.len(),
            is_streaming: s.is_streaming,
            pinned: s.pinned,
            archived: s.archived,
            temporary: s.temporary,
            preview,
            created_at: s.created_at.clone(),
            updated_at: last_activity_at(s),
        }
    }
}

/// 接続診断結果
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionCheckResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub model_count: usize,
    pub models: Vec<String>,
    pub error: Option<String>,
    /// llama-server `/props` 等から自動取得した実効コンテキスト長 (`n_ctx`)
    #[serde(default)]
    pub server_ctx_size: Option<u32>,
    /// `/props` `modalities.vision` または Ollama `/api/show` から取得した画像入力対応有無
    #[serde(default)]
    pub supports_vision: Option<bool>,
    /// `llama-server --sleep-idle-seconds` による VRAM スリープ状態 (`is_sleeping`)
    #[serde(default)]
    pub is_sleeping: Option<bool>,
}

/// 標準ローカル推論サーバー自動検出結果
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredServer {
    pub label: String,
    pub api_url: String,
    pub latency_ms: u64,
    pub models: Vec<String>,
    #[serde(default)]
    pub server_ctx_size: Option<u32>,
    #[serde(default)]
    pub supports_vision: Option<bool>,
    #[serde(default)]
    pub is_sleeping: Option<bool>,
}

/// SQLite データベース統計情報
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DbStats {
    pub session_count: usize,
    pub message_count: usize,
    pub rag_chunk_count: usize,
    pub db_size_bytes: u64,
}

/// フロントエンド向けリアルタイム SSE ストリームイベント（`llm:stream`）
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    #[serde(rename_all = "camelCase")]
    Chunk {
        session_id: String,
        message_id: String,
        delta: String,
    },
    #[serde(rename_all = "camelCase")]
    Reasoning {
        session_id: String,
        message_id: String,
        delta: String,
    },
    #[serde(rename_all = "camelCase")]
    ToolActivity {
        session_id: String,
        message_id: String,
        record: ToolCallRecord,
    },
    #[serde(rename_all = "camelCase")]
    PlanUpdate {
        session_id: String,
        message_id: String,
        progress: TaskProgress,
    },
    #[serde(rename_all = "camelCase")]
    RouteDecision {
        session_id: String,
        message_id: String,
        route: crate::router::RouteClass,
        latency_ms: u64,
        applied_overrides: Vec<String>,
        fallback_reason: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Done {
        session_id: String,
        message_id: String,
        model: String,
        finish_reason: Option<String>,
        metrics: Option<MessageMetrics>,
    },
    #[serde(rename_all = "camelCase")]
    Aborted {
        session_id: String,
        message_id: String,
    },
    #[serde(rename_all = "camelCase")]
    Error {
        session_id: String,
        message_id: String,
        message: String,
    },
}
