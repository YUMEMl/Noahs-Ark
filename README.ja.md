<p align="center">
  <a href="https://github.com/YUMEMl/Noahs-Ark">
    <img src="src-tauri/icons/128x128@2x.png" alt="Noah's Ark" width="128"/>
  </a>
</p>

# Noah's Ark

オープンモデルを自分の PC でローカル実行し、必要に応じてクラウド API ともシームレスに切り替えられる軽量・完全プライバシー設計の Windows 向けデスクトップ AI アプリです。

[公式サイト](https://yumeml.github.io/Noahs-Ark/) · [アプリ紹介](https://yumeml.github.io/Noahs-Ark/app/) · [English](README.md) | 日本語

## ダウンロード

### Windows インストーラー

[GitHub Releases](https://github.com/YUMEMl/Noahs-Ark/releases/latest) から `Noahs Ark_*_x64-setup.exe` をダウンロードして実行します（ユーザー領域へのインストールのため管理者権限は不要です）。

### ポータブル版

[GitHub Releases](https://github.com/YUMEMl/Noahs-Ark/releases/latest) から `Noahs-Ark-v*-windows-x64-portable.zip` をダウンロードして展開し、`Noahs.exe`（単体約 19 MB）を起動します。

### コンパニオン一式

`Noahs-Ark-v*-companion-windows-x64.zip` には、独立 CLI 群（`noahs-ark-cli`・`noahs-ark-gateway`・`noahs-ark-fit`・`noahs-ark-voice`）と Chrome / Edge 用 Web Clipper 拡張機能が含まれます。

### Windows SmartScreen の警告について

現在、[SignPath OSS](CODE_SIGNING_POLICY.md) によるオープンソース向けコード署名の申請・有効化が完了するまでの間、配布バイナリは未署名です。初回起動時に「**Windows によって PC が保護されました**」と表示された場合は、下記の `SHA256SUMS.txt` でハッシュ一致を確認したうえで **「詳細情報」→「実行」** をクリックしてください（不安な場合はソースから直接ビルドできます）。

### ハッシュ検証（SHA-256）

```powershell
Get-FileHash -Algorithm SHA256 .\<ファイル名>
```

各リリースに添付された `SHA256SUMS.txt` と一致することを確認できます。

v3.3.0 以降のリリースファイルには、GitHub のビルド来歴（provenance）の証明も付きます。このリポジトリのリリース用ワークフローでビルドされたものかを、[GitHub CLI](https://cli.github.com/) で確かめられます。

```powershell
gh attestation verify .\<ファイル名> --repo YUMEMl/Noahs-Ark
```

## はじめ方

### デスクトップアプリ

`Noah's Ark` を起動し、用途に合わせて接続先を選びます。

1. **ローカルモデル（アプリ内 1 クリック導入）**: **設定 → ローカルモデル → ランタイム** を開き、`llama-server.exe`（`CUDA 12` / `Vulkan` / `CPU`）を導入後、内蔵 **Model Hub** から GGUF モデルをダウンロードして **起動** を押します。
2. **既存のローカルサーバー接続**: 稼働中の `llama-server`・LM Studio・Ollama がある場合、**自動検出**（または `/discover`）で即座に接続できます。
3. **クラウド API 接続**: **設定 → ローカルモデル → 接続・API** でプリセット（`OpenAI` / `Google Gemini` / `OpenRouter` / `Groq` / `DeepSeek` / `xAI`）を選び、API キーを入力します。

### コーディングツール連携

ローカルの Noah's Ark サーバーまたは `noahs-ark-gateway` に接続した状態で外部コーディングエージェントを起動できます。

```powershell
noahs-ark-cli launch claude
```

`claude`（Claude Code）・`opencode`・`codex`・`cline` に対応しています。`--dry-run` を付けると設定される環境変数とコマンドを事前確認できます。

### CLI ＆ パイプ実行

差分やログをパイプで直接ローカルモデルへ渡せます。

```powershell
git diff | noahs-ark-cli ask "バグや見落としを指摘して"
```

### 3 層ランチャー（上級者向け）

主力 9B モデル（`:1235`）・任意 126M 意図分類ルーター（`:1236`）・GUI をコンテキスト別プロファイルで一括起動できます。

```powershell
# 日常チャット（32K / Q6_K / Q8_0 KV）
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1

# 開発 128K（Q6_K / Q8_0 KV / CPU ルーター VRAM 0 MiB）
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1 -Profile Dev128k

# 大規模コード 256K（IQ4_XS / Q4_0 KV / CPU ルーター VRAM 0 MiB）
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1 -Profile Dev256k
```

## 公式モデル

Noah's Ark 向けに最適化した MIT ライセンスのオープンモデルを Hugging Face および内蔵 Model Hub（全件 SHA-256 検証済み）で提供しています。

- [Noah's Ark 9B v4 (GGUF)](https://huggingface.co/y0mes/Noahs-Ark-9B-GGUF) — ネイティブ 256K コンテキスト対応のハイブリッド構造 9B モデル（`Q8_0` / `Q6_K` / `Q5_K_M` / `Q4_K_M` / `IQ4_XS` ＋ 画像認識用 `mmproj`）。
- [Noah's Ark Router 126M (GGUF)](https://huggingface.co/y0mes/Noahs-Ark-Router-126M) — フルスクラッチ学習した 126M 4 クラス意図ルーター（`chat` / `code` / `rag` / `agent`、評価正答率 96.7%、CPU 動作時 VRAM `0 MiB`）。

| 量子化 | 目安 GPU VRAM | 実測コンテキスト（RTX 4070 Ti 12 GB） | KV キャッシュ | 生成速度 |
| :--- | :--- | :--- | :---: | :---: |
| `Q8_0` | 12–24 GB | `8K`（ピーク 9,981 MiB）・リファレンス最高精度 | `q8_0` | ~48–49 tok/s |
| `Q6_K` | 11–12 GB 以上 | `128K`（ピーク 9,767 MiB・110K NIAH PASS） | `q8_0` | ~55–64 tok/s |
| `Q4_K_M` | 8 GB 以上 | `32K`–`64K`（ピーク約 6.4 GiB） | `q8_0` | ~70–72 tok/s |
| `IQ4_XS` | 8–12 GB | **`256K`**（ピーク 8,805 MiB・227K NIAH PASS） | `q4_0` | ~76–79 tok/s |

## REST API

ローカル推論サーバーは OpenAI 互換 API（`http://127.0.0.1:1235`）を公開し、`llama-server` および `noahs-ark-gateway`（`:1240`）経由で Anthropic Messages API（`/v1/messages`）も利用できます。

```shell
curl http://127.0.0.1:1235/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "noahs-ark-9b",
    "messages": [{
      "role": "user",
      "content": "空はなぜ青いのですか？"
    }],
    "stream": false
  }'
```

### Python

```shell
pip install openai
```

```python
from openai import OpenAI

client = OpenAI(base_url="http://127.0.0.1:1235/v1", api_key="local")
response = client.chat.completions.create(
    model="noahs-ark-9b",
    messages=[{"role": "user", "content": "空はなぜ青いのですか？"}],
)
print(response.choices[0].message.content)
```

### JavaScript

```shell
npm i openai
```

```javascript
import OpenAI from "openai";

const client = new OpenAI({ baseURL: "http://127.0.0.1:1235/v1", apiKey: "local" });
const response = await client.chat.completions.create({
  model: "noahs-ark-9b",
  messages: [{ role: "user", content: "空はなぜ青いのですか？" }],
});
console.log(response.choices[0].message.content);
```

## 主な機能

- **投機デコード ＆ KV キャッシュ再利用**: 追加 VRAM 0 MiB の N-gram 高速編集（`--spec-type ngram-simple`）、DFlash Block Diffusion（`-md --spec-type draft-dflash`）、標準ドラフトモデル、および標準 Transformer 向け `--cache-reuse` に設定画面から 1 クリックで対応します。
- **アイドル時 VRAM 自動解放**: `llama-server --sleep-idle-seconds` 連携により、無操作が続くと GPU メモリを自動解放し、次の送信で自動復帰します。
- **メーカー横断 GPU 監視**: NVIDIA（`nvidia-smi`）に加え、Windows DXGI フォールバックで AMD Radeon / Intel GPU の VRAM も検出し、最適モデルを自動推奨します。
- **ダウンロード前 VRAM / KV 診断**: ローカルまたは Hugging Face 上の GGUF 先頭 256 KB を HTTP Range で先読みし、ハイブリッド SSM + Attention の正確な KV キャッシュ消費量を事前計算します。
- **並列チャンク Model Hub**: Windows スパースファイル割り当て付きの 4 並列 HTTP Range ダウンロード・レジューム・全件 SHA-256 検証を備えています。
- **PDF / DOCX 直接ドロップ ＆ Vision 対応**: `.pdf`・`.docx`・ソースコード・画像・動画をチャット欄へ直接ドロップできます。`/props` 能力検出により Vision `mmproj` 未ロード時は事前警告します。
- **完全オフラインロック（Airplane Mode）**: Rust 層で非ループバック通信・Web 検索・Hub ダウンロードを一括遮断します（`/offline`）。LAN 内のサーバーだけを別に許可することもできます。
- **自律エージェント・Hybrid RAG・MCP**: Unified Diff と 1 クリック復元チェックポイント付きファイル編集、4 段階シェル実行承認（承認は Windows の確認ダイアログで行います）、ローカル BM25 + ベクトル RAG、長期記憶、`stdio` MCP サーバー連携を統合しています。
- **思考制御 ＆ Structured Outputs**: 思考モード切替（`enable_thinking`）、リアルタイム思考経過秒数、KV キャッシュヒット率（`KV %`）、OpenAI 互換 JSON Schema および GBNF 文法制約に対応します。
- **Quick Ask ＆ ツリー会話**: トレイ常駐と `Alt+Shift+Space` どこでも呼び出し、非破壊ブランチ会話、2 モデル並列比較、隔離サンドボックス HTML / SVG プレビューを備えています。

## プライバシー

**開発者に個人の情報や環境情報（会話履歴・添付ファイル・API キー・OS / GPU 情報・利用統計・クラッシュログ等）が送信されることは一切ありません。**

- テレメトリ・解析ビーコン・バックグラウンド送信機能は一切含まれていません。
- 会話履歴・設定・長期記憶・RAG インデックス・DPAPI 暗号化済み API キーは、すべて端末内の `%APPDATA%\io.github.yumeml.noahs-ark` にのみ保存されます。
- 管理下の `llama-server` は既定でループバック（`127.0.0.1`）のみにバインドし、Windows Job Object（`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`）により終了時に確実に VRAM を解放します。
- 外部通信が発生するのは、ユーザー自身がクラウド API・Web 検索・Model / Runtime Hub のダウンロードを明示操作したときのみで、**完全オフラインロック** を ON にすればそれらもすべて遮断できます。

## 対応バックエンド

- [llama.cpp](https://github.com/ggml-org/llama.cpp)（CUDA 12 / Vulkan / CPU 版 `llama-server`）
- [Ollama](https://github.com/ollama/ollama) および LM Studio（ローカル自動検出対応）
- OpenAI 互換クラウド API（OpenAI / Google Gemini `/v1beta/openai` / OpenRouter / Groq / DeepSeek / xAI）

## コンパニオンツール一式

- `noahs-ark-gateway` — 126M 意図分類とローカル ⇄ クラウド自動フォールバック対応の OpenAI / Anthropic プロキシ（`:1240`）。
- `noahs-ark-fit` — GGUF ヘッダー VRAM / KV 計算とストリーミング速度ベンチマーク CLI。
- `noahs-ark-cli` — パイプ対応ヘッドレス CLI（`ask` / `rag` / `memories` / `sessions`）および外部コーディングツールランチャー（`launch`）。
- `noahs-ark-voice` — `whisper-cli` 音声認識と `VOICEVOX` 読み上げを仲介するオフライン音声サイドカー（`:1242`）。
- `web-clipper` — 閲覧中ページを 1 クリックでローカル要約・翻訳するループバック限定 Chrome / Edge 拡張機能。

## ドキュメント

- [変更履歴（Changelog）](CHANGELOG.md)
- [コンパニオンスイート詳細](companion/README.md)
- [LLM 初心者向けガイド（Noah's Ark 9B）](https://huggingface.co/y0mes/Noahs-Ark-9B-GGUF/blob/main/BEGINNER_GUIDE.ja.md)
- [Router 126M 学習コード](training/router-126m/README.md)
- [セキュリティポリシー](SECURITY.md)
- [コード署名ポリシー](CODE_SIGNING_POLICY.md)
- [コントリビューションガイド](CONTRIBUTING.md)

## ソースからのビルド

前提環境: Rust（stable + `clippy`）・Bun（`>= 1.2`）・Windows WebView2 Runtime・MSVC Build Tools。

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
cargo build --release
Set-Location ..

bun run tauri:build
```

## ライセンス

[MIT License](LICENSE)
