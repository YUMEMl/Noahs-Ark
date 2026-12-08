# Noah's Ark

> **言語:** [English](README.md) | 日本語

**Tauri 2 + Rust + React 19 + TypeScript** で構築した、高速かつ堅牢なローカル＆クラウド対応 LLM デスクトップ GUI およびコンパニオンスイートです。

**`llama-server` (llama.cpp)**・**LM Studio**・**Ollama** に加え、OpenAI 互換クラウド API（**OpenAI** / **OpenRouter** / **Google Gemini `/v1beta/openai`** / **Groq** / **DeepSeek** / **xAI**）へシームレスに接続できます。**ネイティブ 256K 長文運用**・**3 層 Auto-Router**・**内蔵 Model Hub ＆ ハイブリッド GGUF VRAM 診断**・**システムトレイ＆ `Alt+Shift+Space` Quick Ask**・**Hybrid RAG v2（PDF/DOCX + RRF）**・**ネイティブ MCP `stdio` クライアント**・対話承認付きエージェント・Vision・日英 UI 切替を約 16 MB の単体バイナリに統合しています。

---

## 主な機能（`v3.0.2`）

- **純黒曜石モノクローム UI（完全日英対応）**:
  - ニュートラル暗色パレット（`Dark` / `Midnight` / `Light`）、44px シームレスタイトルバー、`240px` 統一サイドバー＆即時オートセーブ 8 ページ設定、ネイティブ `<select>` 全廃（カスタム `SelectMenu`・浮遊ポップオーバー）、左寄せ統合モデル／プロファイルピッカー＋右展開 Usage リングカード、角丸 Markdown テーブル、ゼロ依存 XSS 安全シンタックスハイライト。
- **ネイティブ 256K コンテキスト ＆ ハイブリッド GGUF VRAM 診断**:
  - Pure-Rust GGUF v2/v3 ヘッダーパーサー（ローカルファイル／リモート HTTP `Range` 先読み）により、`qwen35` 等のハイブリッド SSM＋Attention 構造（Full Attention 8 層のみ）を正確に計算し、設定・右インスペクタ・Model Hub・`start-3tier.ps1` で `32K / 64K / 128K / 256K` を 1 クリック切替できます。
- **内蔵 Model & Runtime Hub ＆ 3 層ランタイム自動管理**:
  - **公式 `llama-server.exe` 1 クリック導入**: **設定 → ローカルモデル → ランタイム** から公式 `ggml-org/llama.cpp` Windows x64 バイナリ（NVIDIA CUDA 12 + 対応 `cudart` DLL 同梱 / Vulkan / CPU）を SHA-256 検証＆Zip Slip/Zip Bomb 防御付きで安全展開し、そのまま自動構成します。
  - Hugging Face / GitHub Releases からの `.gguf` レジューム対応ストリーミング取得・SHA-256 検証・許可ホスト制限・企業プロキシ（`HTTPS_PROXY` / `HTTP_PROXY`）対応。
  - アプリ起動時に主力モデル（`:1235`）と 126M ルーター（`:1236`）を自動起動し、終了・クラッシュ・強制終了時も Win32 Job Object（`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`）で管理下サーバーのみ確実停止して VRAM を解放します。
  - `llama-server` 公式ルーターモード（`--models-dir` / `--models-max` / `--models-preset`）、Vision（`mmproj`）、CPU ルーター（VRAM `0 MiB`）、**Claude Code `/v1/messages` 接続スニペット** に対応。
- **ローカル ⇄ クラウド API シームレス切替 ＆ 初回クイックセットアップ**:
  - 未接続時の初回クイックセットアップバー（ランタイム＆モデル導入／ローカル自動検出／クラウド API 接続）と、主要プロバイダー 1 クリックプリセット（**OpenAI** / **OpenRouter** / **Google Gemini `/v1beta/openai`** / **Groq** / **DeepSeek** / **xAI** / **llama-server** / **LM Studio** / **Ollama**）、さらにコンポーザーからの 1 クリック切替を搭載。クラウド接続時は `llama.cpp` 専用パラメータ（`min_p`・`repeat_penalty`・`dry_multiplier`・`mirostat`・`xtc_probability`・`grammar` 等）を自動除外して HTTP 400 を防ぎ、独自バージョンパスも `/v1` 二重付与なしで接続します。
- **自律ワークスペースエージェント・MCP・Hybrid RAG v2・Quick Ask**:
  - `list_files` / `read_file` / `search_files` / `write_file` / `run_command` / オプトイン `web_search` の自律ループ、4 段階シェル権限（`オフ` / `毎回確認` / `自動レビュー` / `すべて許可`）、インライン許可／拒否承認バナー、Windows PowerShell UTF-8 出力、**Unified Diff ＆ 1 クリック復元チェックポイント**、手動（`/compact`）＆自動コンテキスト圧縮。
  - **ネイティブ MCP（`stdio` JSON-RPC 2.0）** クライアント（権限ポリシー連動・`env` の DPAPI 暗号化保護）。
  - **Hybrid RAG v2**（Pure-Rust `.docx` / デジタル `.pdf` 抽出＋BM25/コサイン RRF 統合）、SQLite WAL、長期記憶（Memory）、サンドボックス HTML/SVG Artifact プレビュー。
  - **システムトレイ常駐 ＆ グローバルホットキー（`Alt+Shift+Space`）** Quick Ask（クリップボード要約・翻訳・レビュー 1 クリック）。
- **コンパニオンスイート（`companion/`）**:
  - `noahs-ark-gateway`（126M 意図分類 Local⇄Cloud プロキシ `:1240`）、`noahs-ark-fit`（GGUF VRAM 診断＆ベンチ CLI）、`noahs-ark-cli`（SQLite 共有・パイプ対応 CLI）、`noahs-ark-voice`（オフライン Whisper/VOICEVOX サイドカー `:1242`）、`web-clipper`（Manifest V3 Chrome/Edge 拡張機能）。
- **多層防御セキュリティ**:
  - Windows DPAPI 暗号化保存・IPC シークレットマスク・危険環境変数遮断・ループバック限定 `llama-server` CORS・fail-closed `AutoReview`・NTFS ジャンクション脱出防止・厳格 CSP（外部 CDN・テレメトリ 0 件・完全オフライン動作対応）。詳細は [SECURITY.md](SECURITY.md) および [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md) を参照してください。

---

## プライバシー・ゼロテレメトリ保証

- **開発者に個人の情報や環境情報（チャット履歴・API キー・OS / GPU / 構成情報・利用統計・クラッシュログ等）が送信されることは一切ありません。**
- テレメトリ・アナリティクス・自動更新ビーコン・外部トラッキング通信は一切実装されておらず、ローカルモデルのみを使えば完全オフラインで動作します。
- 会話ログ・設定・長期記憶・RAG インデックス・DPAPI 暗号化済みシークレットはすべてユーザー端末内にのみ保存されます。
- 外部ネットワーク通信は、ユーザー自身が明示的に設定・実行した宛先（任意設定のクラウド LLM API、Model Hub からの Hugging Face / GitHub Releases ダウンロード、オプトイン有効化時の DuckDuckGo Web 検索）に対してのみ発生します。

---

## クイックスタート（Windows）

### 方法 1: インストーラー・ポータブル版・コンパニオン（推奨）

[GitHub Releases](https://github.com/YUMEMl/Noahs-Ark/releases) から最新版をダウンロードしてください。

- **インストーラー**: `Noahs Ark_*_x64-setup.exe`（ユーザー単位インストール・管理者権限不要）
- **ポータブル版**: `Noahs-Ark-v*-windows-x64-portable.zip`（展開して `llm-desktop.exe` を起動）
- **コンパニオン一式**: `Noahs-Ark-v*-companion-windows-x64.zip`（`gateway` / `fit` / `cli` / `voice` / `web-clipper`）

### 方法 2: 既存ローカルサーバーまたはクラウド API へ接続

1. **LM Studio**・**Ollama**・**`llama-server`** を起動するか、OpenAI / OpenRouter / Gemini / Groq 等の API キーを用意します。
2. **Noah's Ark** を開き、**自動検出** または **設定 → ローカルモデル → 接続・API** からプロファイルを選択・追加します。

### 方法 3: 3 層ランチャープロファイル起動（`32K / 128K / 256K`）

`start-3tier.ps1` は標準フォルダ・環境変数から `llama-server.exe` とモデルを自動検出します。

```powershell
# 日常用途（32K ctx・Q6_K・Q8_0 KV）
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1

# 開発 128K（Q6_K・Q8_0 KV・CPU ルーター 0 MiB・11 GB GPU ピーク約 10.2 GiB）
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1 -Profile Dev128k

# 大型開発 256K（IQ4_XS・Q4_0 KV・CPU ルーター 0 MiB・11 GB GPU ピーク約 9.0 GiB）
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1 -Profile Dev256k

# 管理下サーバーのみ安全停止
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1 -Stop
```

---

## 3 層対応モデル（**Noah's Ark** 系列・ネイティブ 256K）

大容量 `.gguf` は **Hugging Face Hub** で公開しており、アプリ内 **設定 → ランタイム → Model Hub** から直接ダウンロードできます（MIT ライセンス）。

- **Tier 1 — [Noah's Ark 9B (GGUF)](https://huggingface.co/y0mes/Noahs-Ark-9B-GGUF)**（`noahs-ark-9b`）: ネイティブ **262,144（256K）** 対応の 9B ハイブリッドモデル（`Q6_K` / `IQ4_XS` + 任意 `Noahs-Ark-9B-mmproj-F16.gguf`）。RTX 2080 Ti（11 GB）実測：
  - `Q6_K` @ `128K`（`q8_0` KV）: ピーク **10,219 MiB**・**57.8 tok/s**・**104K コード NIAH PASS**
  - `IQ4_XS` @ `256K`（`q4_0` KV）: ピーク **9,183 MiB**（空き 2.0+ GiB）・**80.4 tok/s**・**104K ＆ 227K コード NIAH PASS**
- **Tier 2 — [Noah's Ark Router 126M (GGUF)](https://huggingface.co/y0mes/Noahs-Ark-Router-126M)**（`noahs-ark-router-126m`）: フルスクラッチ 125.86M 4 クラス意図分類ルーター（`F16` / `Q8_0`・正答率 96.7%・約 20 ms GPU / `0 MiB` CPU 動作）。学習・評価コード一式を [`training/router-126m/`](training/router-126m/README.md) に同梱。

---

## ソースからビルド

```powershell
bun install
bun test
bun run build

Set-Location src-tauri
cargo test --no-fail-fast
cargo clippy --all-targets -- -D warnings
Set-Location ..

Set-Location companion
cargo test --no-fail-fast
cargo clippy --all-targets -- -D warnings
Set-Location ..

bun run tauri:build
```

## ライセンス

[MIT License](LICENSE) の下で公開しています。
