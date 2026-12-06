# Noah's Ark

> **言語:** [English](README.md) | 日本語

**Tauri 2 + Rust + React 19 + TypeScript** で構築した、高速かつ堅牢なローカル LLM デスクトップ GUI です。

**`llama-server` (llama.cpp)**・**LM Studio**・**Ollama**・各種 OpenAI 互換 API にシームレスに接続できます。**3 層 Auto-Router**、`.exe` 単体起動によるデュアルサーバー自動起動＆終了時 VRAM 自動解放（Windows Job Object 保護）、ローカル BM25 RAG、自律マルチステップ Tool Calling、Vision、日本語/英語 UI 切替、非破壊ツリー会話を約 16 MB の単体バイナリに統合しています。

---

## 主な機能

- **静かなネイティブ UI（完全日英対応）**: 高コントラスト配色（`Graphite` / `Midnight` / `Light`）、38px 単一タイトルバー、即時オートセーブの 8 ページ全画面設定（バージョン・Bundle ID 確認＆全画面日本語/英語切替付き）、フラット右インスペクター、ゼロ依存 XSS 安全シンタックスハイライト。
- **ネイティブ 3 層ランタイム自動管理 ＆ Claude Code ブリッジ**:
  - `llm-desktop.exe` を開くだけで主力 9B（`:1235`）と 126M ルーター（`:1236`）を裏で自動起動し、準備完了と同時に自動接続します。
  - アプリ終了時・クラッシュ時・強制終了時でも Windows Job Object（`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`）で管理下サーバーのみ確実停止し VRAM を解放します（外部起動済みサーバーには干渉しません）。
  - Vision（`mmproj`）併用時の自動コンテキスト調整（`32K → 24K`）、CPU 専用ルーターモード（`-ngl 0 --device none`, VRAM `0 MiB`）、さらに最新 `llama-server` の Anthropic Messages API（`/v1/messages`）向け **Claude Code 接続スニペット** を設定画面からワンクリックコピーできます。
- **3 層 Auto-Router（`chat` / `code` / `rag` / `agent`）**:
  - 軽量 126M ルーターが毎ターン数十 ms で意図を分類し、保存済み設定や権限レベルを変更せず「その 1 ターン限り」で DRY・RAG・Agent を最適適用します。
- **自律ワークスペースエージェント・Diff/復元・自動コンテキスト圧縮**:
  - OpenAI 互換 `tool_calls` マルチステップ実行（`list_files` / `read_file` / `search_files` / `write_file` / `run_command` / オプトイン `web_search`）と 4 段階コマンド権限（`オフ` / `毎回確認` / `自動レビュー` / `すべて許可`）。
  - `write_file` 実行時の **Unified Diff インライン表示 ＆ ワンクリック復元チェックポイント**、さらに手動（`/compact`）および 78% 超過時の **自動コンテキスト圧縮** に対応しています。
  - SQLite WAL 永続化（旧 `com.llmdesktop.app` AppData からの非破壊自動マイグレーション付き）、日本語バイグラム＋英語 BM25 ローカル RAG、`@` ファイル参照、長期記憶（Memory）、`AGENTS.md`/`CLAUDE.md` 自動読込、サンドボックス HTML/SVG Artifact プレビュー。
- **多層防御セキュリティ**:
  - Windows DPAPI 暗号化保存・IPC シークレットマスク・別オリジン/ルーターへの API キー非転送・fail-closed `AutoReview`・NTFS ジャンクション脱出防止・厳格 CSP・ループバックプロキシバイパス。詳細は [SECURITY.md](SECURITY.md) を参照してください。

---

## クイックスタート（Windows）

### 方法 1: インストーラーまたはポータブル版（推奨）

[GitHub Releases](https://github.com/YUMEMl/Noahs-Ark/releases) から最新版をダウンロードしてください。

- **インストーラー**: `Noahs Ark_*_x64-setup.exe`（ユーザー単位インストール・管理者権限不要）
- **ポータブル版**: `Noahs-Ark-v*-windows-x64-portable.zip`（展開して `llm-desktop.exe` をダブルクリック）

`SHA256SUMS.txt` で整合性を検証できます。

### 方法 2: 既存のローカルサーバーへ接続

1. **LM Studio**・**Ollama**・**`llama-server`** のいずれかを起動します。
2. **Noah's Ark** を開き、**自動検出** をクリックするか、**設定 → ローカルモデル → 接続・API** から接続プロファイルを選択します。

### 方法 3: 内蔵サーバー自動起動（`llama-server`）

1. **設定 → ローカルモデル → 接続・API → ローカルサーバー (`llama-server`)** を開きます。
2. フォルダアイコンから `llama-server.exe` と主力 `.gguf` モデル（任意で 126M ルーター `.gguf`・Vision `mmproj`）を選択します。
3. **アプリ起動時に自動起動** を ON（**アプリ終了時に VRAM を自動解放** も ON のまま）にします。
4. 次回以降は `llm-desktop.exe` をダブルクリックするだけで自動起動し、閉じると VRAM が自動解放されます。

> **環境変数によるポータブル設定（任意）**
> - `LLM_DESKTOP_LLAMA_SERVER`: `llama-server.exe` のパス
> - `LLM_DESKTOP_MODELS_DIR`: `.gguf` モデルフォルダ
> - `LLM_DESKTOP_MAIN_MODEL` / `LLM_DESKTOP_ROUTER_MODEL` / `LLM_DESKTOP_MMPROJ`: 個別モデルファイル指定

---

## 3 層対応モデル（**Noah's Ark** シリーズ）

大容量 `.gguf` ファイルは **Hugging Face Hub** で配布しています（MIT ライセンス）。

- **Tier 1 — [Noah's Ark 9B (GGUF)](https://huggingface.co/y0mes/Noahs-Ark-9B-GGUF)**（`noahs-ark-9b`）: 9B ハイブリッドコーディング＆エージェントモデル（`Q6_K` / `IQ4_XS` + 任意 `mmproj-F16`）
- **Tier 2 — [Noah's Ark Router 126M (GGUF)](https://huggingface.co/y0mes/Noahs-Ark-Router-126M)**（`noahs-ark-router-126m`）: フルスクラッチ 125.86M 4 クラス意図分類ルーター（`F16` / `Q8_0`・正答率 96.7%・約 20 ms GPU / `0 MiB` CPU 動作）。再現可能な学習・評価パイプラインは [`training/router-126m/`](training/router-126m/README.md) に同梱しています。

---

## ソースからビルド

```powershell
bun install
bun test
bun run build
cd src-tauri && cargo test --no-fail-fast && cargo clippy --all-targets -- -D warnings && cd ..
bun run tauri:build
```

## ライセンス

[MIT License](LICENSE) の下で公開しています。
