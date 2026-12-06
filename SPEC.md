# LLM Desktop — 実装仕様書（Single Source of Truth）

> **重要**: 本ファイルは司令塔（Antigravity）が管理する正式仕様である。実装担当エージェント（Bionic）はコンパクション前後を問わず必ず本仕様を参照し、型名・コマンド名・イベント形式を厳守すること。

## 1. 全体アーキテクチャ

- **構成**: Tauri 2 + Rust (`src-tauri/`) + React 19 + TypeScript + Tailwind CSS (`src/`)
- **推論 API**: **OpenAI 互換 API に統一**（`llama-server` / LM Studio / Ollama すべて共通対応）
  - モデル一覧: `GET {api_url}/v1/models`（`data[].id` を取得）
  - チャット補完: `POST {api_url}/v1/chat/completions`（`stream: true`）
  - デフォルト `api_url`: `http://127.0.0.1:8080`
  - UI プリセット候補: `http://127.0.0.1:8080` (llama-server) / `http://127.0.0.1:1234` (LM Studio) / `http://127.0.0.1:11434` (Ollama)
- **JSON 命名規約**:
  - Rust の `Serialize` / `Deserialize` 構造体フィールドはすべて `#[serde(rename_all = "camelCase")]` とする。
  - Tauri コマンドの引数名は Rust 側 `snake_case`、TypeScript の `invoke()` 側 `camelCase` とする（Tauri 2 標準マッピング）。

## 2. セキュリティ・権限制約

1. **`tauri-plugin-shell` 削除**: チャット GUI に OS コマンド実行権限は不要。`Cargo.toml`、`main.rs`、`package.json` から削除する。
2. **`src-tauri/capabilities/default.json`**: `"permissions": ["core:default"]` のみ許可する。
3. **URL バリデーション**: `set_api_url` は `http://` または `https://` のみ許可し、末尾スラッシュ `/` をトリムする。空文字や不正スキームは `Err` を返す。
4. **XSS 対策**: フロントエンドの Markdown 描画には必ず `rehype-sanitize` を適用する。

## 3. Rust バックエンド仕様（`src-tauri/`）

### 3.1 構成ファイル

- **`src-tauri/build.rs`**（新規必須）:
  ```rust
  fn main() {
      tauri_build::build();
  }
  ```
- **`src-tauri/Cargo.toml`**:
  - `[lib]` セクション・架空の `[build]` セクション・`tauri-plugin-shell` を削除（バイナリ単体構成）。
  - 依存クレート:
    - `tauri = { version = "2", features = [] }`
    - `serde = { version = "1", features = ["derive"] }`
    - `serde_json = "1"`
    - `reqwest = { version = "0.12", features = ["json", "stream"] }`
    - `tokio = { version = "1", features = ["rt-multi-thread", "macros", "sync", "time"] }`
    - `futures = "0.3"`
    - `uuid = { version = "1", features = ["v4", "serde"] }`
    - `chrono = { version = "0.4", features = ["serde"] }`
  - `[build-dependencies]`: `tauri-build = { version = "2", features = [] }`
- **`src-tauri/tauri.conf.json`**:
  - `app.windows` に `label: "main"`, `title: "LLM Desktop"`, `width: 1200`, `height: 800`, `minWidth: 800`, `minHeight: 600` を定義する。
  - `bundle.active` は `false` とし、未作成の `icons/*` 参照（`bundle.icon`）を削除する（ビルドエラー防止）。
  - `plugins.shell` を削除する。

### 3.2 データ型（`src-tauri/src/config.rs`）

全構造体に `#[serde(rename_all = "camelCase")]` を付与する。

- `AppConfig`:
  - `api_url: String` (default: `"http://127.0.0.1:8080"`)
  - `default_model: String` (default: `""`)
  - `system_prompt: String` (default: `"You are a helpful assistant."`)
  - `default_params: ModelParams`
- `ModelParams`:
  - `temperature: f64` (default: `0.7`)
  - `top_p: f64` (default: `0.9`)
  - `max_tokens: Option<u32>` (default: `Some(2048)`)
- `ChatMessage`:
  - `id: String`
  - `role: String` (`"system" | "user" | "assistant"`)
  - `content: String`
  - `reasoning: Option<String>`
  - `created_at: String` (RFC3339)
- `Session`:
  - `id: String`
  - `title: String`
  - `model: String`
  - `params: ModelParams`
  - `messages: Vec<ChatMessage>`
  - `is_streaming: bool`
  - `created_at: String`
- `SessionSummary`:
  - `id: String`, `title: String`, `model: String`, `message_count: usize`, `is_streaming: bool`, `created_at: String`
- `StreamEvent` (`#[serde(tag = "type", rename_all = "snake_case")]`, 各バリアント内は `#[serde(rename_all = "camelCase")]`):
  - `Chunk { session_id: String, message_id: String, delta: String }`
  - `Reasoning { session_id: String, message_id: String, delta: String }`
  - `Done { session_id: String, message_id: String, model: String, finish_reason: Option<String> }`
  - `Aborted { session_id: String, message_id: String }`
  - `Error { session_id: String, message_id: String, message: String }`

### 3.3 共有状態（`src-tauri/src/state.rs`）

- `pub type SharedState = Arc<tokio::sync::Mutex<AppState>>;`
- `main.rs` では `.manage(Arc::new(tokio::sync::Mutex::new(AppState::new())))` を登録する（`std::sync::Mutex` は使用しない）。
- `AppState` は以下を保持する（内部フィールドは原則メソッド経由で操作）:
  - `config: AppConfig`
  - `current_session_id: String`
  - `sessions: HashMap<String, Session>`
  - `session_order: Vec<String>`（表示順維持）
  - `abort_senders: HashMap<String, tokio::sync::oneshot::Sender<()>>`
  - `http_client: reqwest::Client`（使い回し用）
- **不変条件**:
  - `AppState::new()` 時点で初期セッションを1件作成し、`sessions` に登録して `current_session_id` に設定する。
  - 最後の1セッションを削除した場合も新しい空セッションを自動作成し、`current_session_id` が常に有効なセッションを指すようにする。

### 3.4 ストリーミング処理（`src-tauri/src/stream.rs`）

1. **エンドポイント**: `POST {api_url}/v1/chat/completions`
   - リクエストボディに `model`, `messages`（先頭に `system_prompt` が非空なら `role: "system"` を付加し、セッションの全 `messages` を送る）, `stream: true`, `temperature`, `top_p`, `max_tokens`（`Some` の場合のみ）を設定する。
2. **リアルタイム送信**:
   - 全チャンクを溜め込まず、受信したデルタを即座に `app.emit("llm:stream", &event)` でフロントエンドへ送信する。
3. **UTF-8 / 行境界安全な SSE パース**:
   - `Vec<u8>` バッファにチャンクバイト列を追加し、`b'\n'` 単位で行を切り出してから UTF-8 変換する（日本語マルチバイト文字や JSON が TCP チャンク境界で分断されても破損しない）。
   - 行頭が `data:` の行のみ処理する（空行・`:` コメント行は無視）。
   - `data: [DONE]` を受信したら正常終了する。
   - `choices[0].delta.content` → `StreamEvent::Chunk`、`choices[0].delta.reasoning_content` → `StreamEvent::Reasoning` を emit し、同時にローカル変数へ蓄積する。
   - `choices[0].finish_reason` が非 null なら記録する。
4. **即時中断（`tokio::select!`）**:
   - `abort_rx: tokio::sync::oneshot::Receiver<()>` と `stream.next()` を `tokio::select!` で同時待機する。
   - 中断シグナルを受信したら即座にストリームを終了し、`StreamEvent::Aborted` を emit する。
5. **状態クリーンアップ保証**:
   - ストリーミング完了・中断・エラーのいずれの経路でも、必ずロックを取得して:
     - 蓄積した `content` / `reasoning` をセッション内の該当 assistant メッセージへ確定保存する（空でない場合）。
     - `session.is_streaming = false` に戻す。
     - `abort_senders.remove(&session_id)` を実行する。
6. **モデル一覧取得**:
   - `GET {api_url}/v1/models` を叩き、`data` 配列内の各要素の `id` を `Vec<String>` で返す。接続タイムアウトを設定する（例: 10秒）。

### 3.5 IPC コマンド（`src-tauri/src/commands.rs`）

すべて `state: tauri::State<'_, SharedState>` を受け取る。`send_message` は加えて `app: tauri::AppHandle` を受け取る。

| コマンド名 | 引数（Rust） | 戻り値 | 挙動 |
|---|---|---|---|
| `get_config` | なし | `Result<AppConfig, String>` | 現在の設定を返す |
| `set_api_url` | `api_url: String` | `Result<AppConfig, String>` | バリデーション・正規化後に更新し返す |
| `get_models` | なし | `Result<Vec<String>, String>` | `/v1/models` から取得 |
| `list_sessions` | なし | `Result<Vec<SessionSummary>, String>` | `session_order` 順で一覧返却 |
| `get_session` | `session_id: String` | `Result<Session, String>` | 指定セッション詳細を返す |
| `create_session` | なし | `Result<Session, String>` | 新規作成しアクティブにして返す |
| `delete_session` | `session_id: String` | `Result<String, String>` | ストリーミング中なら中断後に削除。新しいアクティブ ID を返す |
| `clear_session_messages` | `session_id: String` | `Result<Session, String>` | ストリーミング中なら中断後に履歴全消去＆タイトル初期化 |
| `switch_session` | `session_id: String` | `Result<Session, String>` | アクティブセッション切替 |
| `set_model` | `model_name: String` | `Result<(), String>` | 現セッションと `default_model` を更新 |
| `update_params` | `params: ModelParams` | `Result<(), String>` | 現セッションと `default_params` を更新 |
| `set_system_prompt` | `system_prompt: String` | `Result<(), String>` | `config.system_prompt` を更新 |
| `send_message` | `app: AppHandle, session_id: String, content: String` | `Result<String, String>` | 対象セッションに user メッセージ追記（初回送信時は先頭30文字で title 自動更新）、空でなければ送信。ストリーミング中なら `Err`。`assistant_message_id` を生成・返却し、`tauri::async_runtime::spawn` でストリーミング実行 |
| `regenerate_last_response` | `app: AppHandle, session_id: String` | `Result<String, String>` | 末尾の assistant 応答を除去し、同一履歴から再生成を実行 |
| `abort_session` | `session_id: String` | `Result<(), String>` | `abort_senders.remove(&session_id)` して `send(())` を発火 |

- **永続化（`src-tauri/src/storage.rs`）**: `app.path().app_data_dir()` 配下の `state.json` へ設定・セッション履歴を自動保存・起動時復元（一時ファイル経由の安全な置換、復元時に `is_streaming = false` へ正規化）。

### 3.6 エントリポイント（`src-tauri/src/main.rs`）

- `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`
- `.setup(|app| ...)` で `state.json` をロードして `SharedState` を `.manage(...)` 登録する。
- `.run(tauri::generate_context!()).expect("error while running tauri application");`
- 上記 15 コマンドすべてを `tauri::generate_handler![...]` に登録する。

## 4. フロントエンド仕様（Step 2〜3 で実装）

- `package.json`: `"type": "module"` を追加、`@tauri-apps/plugin-shell` を削除。
- 型定義 `src/types/llm.ts` は §3.2 と 1:1 一致。
- IPC ラッパー `src/lib/tauri.ts` に全 13 コマンドの型付きラッパーと `"llm:stream"` リスナーを定義。
- Zustand ストア `src/store/chatStore.ts` でセッション・設定・ストリーミング状態を一元管理。
- UI:
  - 左サイドバー: 新規チャット、セッション一覧、削除
  - 中央チャット領域: メッセージ表示（`react-markdown` + `remark-gfm` + `rehype-sanitize`）、`reasoning` 折りたたみ表示、自動スクロール
  - 入力バー: 複数行テキストエリア（Enter 送信 / Shift+Enter 改行）、送信 / 停止ボタン切替
  - 設定パネル: API URL プリセット＆自由入力、モデル再取得＆選択、System Prompt、Temperature / Top-P / Max Tokens

## 5. 品質ゲート（完了条件）

- **使用ツールチェーン**:
  - Rust: `cargo`（本環境に MSVC `link.exe` が無い場合は `cargo +stable-x86_64-pc-windows-gnu` を使用）
  - JS/TS: `bun`（`bun install` / `bun run typecheck` / `bun run build` / `bun run tauri:dev`）
- **Step 1 ゲート**: `src-tauri/` で `cargo check` / `cargo test` がエラー 0 で通過し、司令塔レビューに合格すること。
- **Step 2 ゲート**: `bun install` 後、`bun run typecheck` (`tsc --noEmit`) がエラー 0 で通過すること。
- **Step 3 ゲート**: `bun run build` (`vite build`) が成功し、司令塔レビューに合格すること。
- **Step 4 ゲート**: `bun run tauri:dev` 実機起動・ローカル推論サーバーへの疎通・ストリーミング・中断・セッション切替の確認完了。
