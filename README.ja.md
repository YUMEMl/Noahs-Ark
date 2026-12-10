# Noah's Ark

> **言語:** [English](README.md) | 日本語

**自分の PC で動くローカル AI（オフライン）も、OpenAI や Google Gemini などのクラウド AI も、これ 1 つで快適に使える Windows 向けデスクトップ AI アプリです。**

アプリのダウンロードから推論エンジン（`llama-server.exe`）・モデルの導入、ファイル検索、AI によるコード編集までを、約 16 MB の軽量な単体アプリで完結できます。

> [!NOTE]
> **プライバシー・ゼロテレメトリ保証**
> **開発者に個人の情報や環境情報（会話履歴・API キー・OS / GPU 情報・利用統計・クラッシュログ等）が送信されることは一切ありません。**
> テレメトリや解析ビーコンは一切組み込まれておらず、ローカルモデルのみを使えば完全オフラインで動作します。詳しくは「[プライバシーとセキュリティ](#プライバシーとセキュリティ)」をご覧ください。

---

## 目次

- [Noah's Ark でできること](#noahs-ark-でできること)
- [はじめ方](#はじめ方)
- [動作環境と GPU メモリ別のおすすめ設定](#動作環境と-gpu-メモリ別のおすすめ設定)
- [便利な機能の使い方](#便利な機能の使い方)
- [公式推奨モデルと実機ベンチマーク](#公式推奨モデルと実機ベンチマーク)
- [コンパニオンツール一式](#コンパニオンツール一式)
- [プライバシーとセキュリティ](#プライバシーとセキュリティ)
- [よくある質問とトラブルシューティング](#よくある質問とトラブルシューティング)
- [開発者向けビルド手順とアーキテクチャ](#開発者向けビルド手順とアーキテクチャ)
- [ライセンスと貢献](#ライセンスと貢献)

---

## Noah's Ark でできること

| カテゴリ | できること |
| :--- | :--- |
| **ローカル ⇄ クラウド自由切替** | `llama-server`・LM Studio・Ollama などのローカル AI と、OpenAI・OpenRouter・Google Gemini・Groq・DeepSeek・xAI などのクラウド API を、入力欄から 1 クリックで切り替えられます。 |
| **アプリ内 1 クリック導入** | 別途ダウンロードや複雑な設定は不要です。公式 `llama-server.exe`（NVIDIA CUDA / Vulkan / CPU）と対応モデルを、アプリ内のボタンから安全検証つきで導入できます。 |
| **超長文（最大 256K）＆ 画像認識** | 大きなプロジェクトや長い文書を丸ごと読み込めます。事前に自分の GPU メモリに収まるかを自動診断でき、画像・スクリーンショットの添付（Vision）にも対応します。 |
| **ファイル検索（RAG）＆ PC 作業支援** | PDF・Word（`.docx`）・ソースコードを読み込んで質問できます。エージェントモードではフォルダ内の検索・編集（差分表示＋1 クリック復元つき）や、事前承認つきのコマンド実行が可能です。 |
| **いつでも即呼び出し（Quick Ask）** | システムトレイに常駐でき、他のアプリで作業中でも `Alt+Shift+Space` を押せばすぐ呼び出せます。コピーした文章の要約・翻訳・レビューを 1 クリックで実行できます。 |
| **軽量・日英完全対応・高い安全性** | 日本語 / 英語 UI を再起動なしで即時切替。会話・長期記憶・設定はすべて自分の PC 内に保存され、API キーも Windows 標準の暗号化機能（DPAPI）で保護されます。 |

---

## はじめ方

### Step 1: ダウンロードして起動する

[GitHub Releases](https://github.com/YUMEMl/Noahs-Ark/releases) から最新版をダウンロードしてください。

- **インストーラー版（おすすめ）**: `Noahs Ark_*_x64-setup.exe`
  ダブルクリックでユーザー領域へインストールされます（管理者権限は不要です）。
- **ポータブル版（インストール不要）**: `Noahs-Ark-v*-windows-x64-portable.zip`
  ZIP を解凍して中の `llm-desktop.exe` を起動するだけで使えます。
- **コンパニオン一式（任意）**: `Noahs-Ark-v*-companion-windows-x64.zip`
  CLI やプロキシ、Chrome / Edge 拡張機能を使いたい場合のみ取得してください。

> **ファイル改ざん確認（推奨）**: リリース添付の `SHA256SUMS.txt` と比較するには、PowerShell で `Get-FileHash -Algorithm SHA256 .\ファイル名` を実行してハッシュ値の一致を確認してください。

---

### Step 2: AI に接続する（A / B / C から選択）

アプリを起動したら、使い方に合わせて次の 3 つから選びます。未接続時は画面中央に **初回クイックセットアップバー** が表示されるため、そのままクリックして進めます。

#### パターン A: 初めての方（ローカル AI をこのアプリだけで用意する）

1. 初回セットアップバーの **「ランタイム＆モデル導入」**（または **設定 → ローカルモデル → ランタイム**）を開きます。
2. **「推論ランタイム 1 クリック導入」** でお使いの PC に合った方式を選び、**「llama-server.exe を導入」** を押します。
   - **NVIDIA GPU をお使いの方**: `NVIDIA CUDA 12（推奨・DLL同梱）`
   - **AMD / Intel GPU、または CUDA で動かない方**: `Vulkan（AMD / Intel / 汎用GPU）`
   - **GPU がない PC の方**: `CPU のみ（GPU なし環境）`
3. 同じ画面の **「内蔵 Model Hub」** から、下の VRAM 目安表に合うモデル（例：`Noah's Ark 9B (IQ4_XS)` や `(Q6_K)`）の **「導入」** を押します。完了すると自動で設定へ反映されます。
4. **設定 → ローカルモデル → 接続・API** の **「ローカルサーバー (llama-server)」** で **「起動」** を押せば準備完了です。次回以降は「起動時に自動起動」を ON にしておくと、アプリを開くだけで自動起動し、終了時に GPU メモリも自動解放されます。

#### パターン B: OpenAI / Google Gemini / OpenRouter などのクラウド API を使う

1. 初回セットアップバーの **「クラウド API 接続」**（または **設定 → ローカルモデル → 接続・API**）を開きます。
2. `API URL` 欄の下にある **1 クリックプリセット** から利用したいサービス（`OpenAI` / `OpenRouter` / `Google Gemini` / `Groq` / `DeepSeek` / `xAI`）を選びます。URL が自動入力されます。
3. お持ちの API キーを貼り付け、**「接続テスト」** を押して成功すればすぐにチャットを始められます。
   - クラウド接続時は `llama.cpp` 専用の独自パラメータが自動除外され、Google Gemini（`/v1beta/openai`）等の独自パスもそのまま接続できます。

#### パターン C: すでに LM Studio・Ollama・`llama-server` を起動している

1. お使いのローカルサーバーを起動した状態にします。
2. Noah's Ark の **「自動検出」** ボタン（または入力欄で `/discover`）を押すと、起動中のサーバーとモデルを自動検出して即座に接続します。

---

### 上級者向け: PowerShell スクリプトによる 3 層プロファイル起動

付属の `start-3tier.ps1` を使うと、主力モデル（9B）＋ 意図分類ルーター（126M）＋ GUI を用途別プロファイルで一括起動できます。モデルや `llama-server.exe` は標準フォルダ・環境変数から自動検出されます。

```powershell
# 日常チャット（32K コンテキスト / Q6_K / Q8_0 KV）
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1

# 開発・長文 128K（Q6_K / Q8_0 KV / CPU ルーター 0 MiB・11 GB GPU ピーク約 10.2 GiB）
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1 -Profile Dev128k

# 大規模コード 256K（IQ4_XS / Q4_0 KV / CPU ルーター 0 MiB・11 GB GPU ピーク約 9.0 GiB）
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1 -Profile Dev256k

# このスクリプトが起動したサーバーだけを安全停止
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1 -Stop
```

| 任意環境変数 | 役割 |
| :--- | :--- |
| `LLM_DESKTOP_LLAMA_SERVER` | 使用する `llama-server.exe` の明示パス |
| `LLM_DESKTOP_MODELS_DIR` | `.gguf` モデルを検索するフォルダパス |
| `LLM_DESKTOP_MAIN_MODEL` | 主力 `.gguf` モデルの明示パス |
| `LLM_DESKTOP_ROUTER_MODEL` | 126M ルーター `.gguf` モデルの明示パス |
| `LLM_DESKTOP_MMPROJ` | Vision 用 `mmproj` ファイルの明示パス |

---

## 動作環境と GPU メモリ別のおすすめ設定

- **対応 OS**: Windows 10 / 11（64-bit・WebView2 Runtime 標準搭載環境）
- **ストレージ**: アプリ本体は約 16 MB（ローカルモデルを導入する場合は別途 5〜8 GB 程度の空き容量が必要）

お使いの GPU メモリ（VRAM）に合わせて、以下を目安に選んでください。アプリ内の **「GGUF ヘッダー事前 VRAM / KV キャッシュ診断」** を使うと、ダウンロード前に自分の PC で動くか自動判定できます。

| GPU 環境（VRAM） | おすすめの使い方・モデル | 推奨ランタイム | おすすめコンテキスト長 |
| :--- | :--- | :--- | :--- |
| **GPU なし / 6 GB 未満** | クラウド API 利用、または軽量モデルを CPU 実行 | クラウド API / `CPU` | クラウド上限 / 4K〜8K |
| **8 GB GPU** | `Noah's Ark 9B (IQ4_XS)`（約 5.0 GB） | `CUDA 12` または `Vulkan` | `16K`〜`32K`（KV `q8_0` / `q4_0`） |
| **11〜12 GB GPU** | 日常・開発：`Q6_K`（約 7.0 GB）<br>超長文 256K：`IQ4_XS`（約 5.0 GB） | `CUDA 12` または `Vulkan` | `Q6_K`: `32K`〜`128K`（`q8_0`）<br>`IQ4_XS`: 最大 **`256K`**（`q4_0`） |
| **16 GB 以上 GPU** | `Noah's Ark 9B (Q6_K)` + Vision（`mmproj`） | `CUDA 12` または `Vulkan` | 最大 **`256K`**（`q8_0`） |

---

## 便利な機能の使い方

### キーボードショートカット ＆ スラッシュコマンド

設定の **「アプリ → ショートカット」** で自由にカスタマイズできます（日本語 IME オンのまま動作します）。

| ショートカット | 動作 |
| :--- | :--- |
| `Alt+Shift+Space` | どの画面からでも **Quick Ask** を即座に呼び出し（クリップボード要約・翻訳・レビュー） |
| `Ctrl+K` | コマンドパレットを開く |
| `Ctrl+N` | 新しいチャットを作成 |
| `Ctrl+B` | 左サイドバーの開閉 |
| `Ctrl+.` | 右インスペクタ（推論設定・RAG・メモリ・サーバー）の開閉 |
| `Ctrl+,` | 設定画面を開く |

チャット入力欄では以下の補助入力も使えます。

- **`@ファイル名`**: 作業フォルダ内のファイルを検索して会話へ直接引用
- **`/` スラッシュコマンド**: `/new`（新規チャット）・`/temp`（履歴に残さない一時チャット）・`/compact`（長い会話を自動要約して圧縮）・`/agent`（エージェント切替）・`/web`（Web 検索切替）・`/rag`（ローカル文書検索切替）・`/auto`（Auto-Router 切替）・`/compare`（2 モデル並列比較）・`/discover`（サーバー自動検出）・`/export`（Markdown 出力）・`/model:...`・`/preset:...`
- **非破壊ツリー会話**: 過去の質問を編集・再生成しても履歴が消えず、`< 1/2 >` でいつでも分岐を切り替えたり、途中から別チャットへ複製（フォーク）できます。

---

### AI エージェント ＆ コマンド実行権限の 4 段階

作業フォルダを指定して **エージェントモード** を ON にすると、AI がファイルの閲覧・検索・編集・コマンド実行を自律的に行えます。ファイル編集時は **Unified Diff（差分）** が表示され、1 クリックで編集前の状態へ復元できます。

安全性のため、コマンド実行権限は次の 4 段階から選べます（**初期設定は安全な制限付き**）。

| 権限レベル | 挙動 | おすすめの場面 |
| :--- | :--- | :--- |
| **オフ（Off）** | シェルコマンドを一切実行しない | 通常の会話や文書作成のみ行うとき |
| **毎回確認（Ask）** | コマンド実行のたびに画面上に「許可 / 拒否」バナーを表示 | すべての操作を自分の目で確認したいとき |
| **自動レビュー（Auto-Review）** | `git status` 等の安全な読み取り専用コマンドのみ自動許可し、変更・危険操作は事前承認を要求 | 日常のコーディング作業（バランス型） |
| **すべて許可（Allow All）** | 確認なしでエージェントのコマンドを実行 | 検証用の隔離フォルダで自動実行したいときのみ |

---

### ローカル文書検索（RAG）・長期記憶・MCP 連携

- **ローカル文書検索（Hybrid RAG v2）**: フォルダを指定するだけで、ソースコード・Markdown・テキスト・Word（`.docx`）・デジタル PDF（`.pdf`）をローカルでインデックス化し、質問に関連する箇所を自動引用します。
- **長期記憶（Memory）**: 自分の好みや前提条件を登録しておくと、通常チャットへ自動で反映されます（一時チャット `/temp` では参照されません）。
- **外部ツール連携（MCP `stdio`）**: **設定 → アシスタント → エージェント** から標準 MCP サーバーを登録でき、権限ポリシー連動および環境変数シークレットの DPAPI 暗号化保護のもとでツールを利用できます。
- **HTML / SVG プレビュー（Artifacts）**: AI が生成した HTML / SVG を隔離サンドボックス（外部通信・アプリ権限遮断）内でそのままライブ表示・保存できます。

---

## 公式推奨モデルと実機ベンチマーク

Noah's Ark 向けに最適化したオープンモデル（MIT ライセンス）を Hugging Face で公開しています。アプリ内の **設定 → ローカルモデル → ランタイム → 内蔵 Model Hub** から直接ダウンロードできます。

- **主力モデル — [Noah's Ark 9B v4 (GGUF)](https://huggingface.co/y0mes/Noahs-Ark-9B-GGUF)**（`noahs-ark-9b`）
  ネイティブ **262,144 トークン（256K）** に対応したハイブリッド構造（Gated DeltaNet + Full Attention）の 9B モデルです。親モデル `Qwen3.5-9B` との FP64-SLERP ハイブリッド合成・Epistemic-Preserving Gram-Schmidt Abliteration・28 ドメインゼロリーク ORPO・Stage-2 簡潔思考ポリッシュにより、全 5 量子化（`Q8_0` / `Q6_K` / `Q5_K_M` / `Q4_K_M` / `IQ4_XS`）と画像認識用 `Noahs-Ark-9B-mmproj-F16.gguf`（Vision E2E 5/5 通過）を提供。累積 48,301 問の標準ベンチマーク（7 大ベンチ統合 `Pooled 2,722` 67.8%・`Big-5` 69.4% で単独 1 位、`IFEval 541` 75.6%、`TruthfulQA` 71.2% で無改造 Base 超え、`MMLU-Pro` 55.1% で親 `Qwen3.5-9B` 超え、`MMMLU-JA` 70.8%、`HumanEval` 74.4%、内部 36 問 91.7% 過去最高、`Hard Refusal 0/16`）で検証済みです。
- **高速ルーター — [Noah's Ark Router 126M (GGUF)](https://huggingface.co/y0mes/Noahs-Ark-Router-126M)**（`noahs-ark-router-126m`）
  ユーザーの発言が「通常会話 / コーディング / 文書検索（RAG）/ PC 作業（Agent）」のどれかを約 20 ms（CPU 動作時は VRAM `0 MiB`）で自動判別し、最適な設定へ切り替える超小型モデルです（評価データ正答率 96.7%、フルスクラッチ学習コード一式を [`training/router-126m/`](training/router-126m/README.md) に同梱）。

#### RTX 2080 Ti（VRAM 11 GB）での v4 実機検証結果

| モデル量子化 | コンテキスト長 | KV キャッシュ | ピーク VRAM | 生成速度 | 長文抽出テスト（Code NIAH） / 標準ベンチ |
| :--- | :---: | :---: | :---: | :---: | :--- |
| **`Q6_K`**（高精細主力） | `128K` | `q8_0` | 9,767 MiB（空き 1.5 GiB） | **~55–64 tok/s** | **110K トークン PASS** / `TruthfulQA` 71.2%・`MMLU-Pro` 55.1%・`IFEval` 75.6% |
| **`Q4_K_M`**（8 GB 標準） | `32K`–`64K` | `q8_0` | ~6.4 GiB | **~70–72 tok/s** | `TruthfulQA` 69.4% / `MMLU-Pro` 54.5% / `MMMLU-JA` 70.5% / `HumanEval` 73.2% |
| **`IQ4_XS`**（軽量 256K） | **`256K`** | `q4_0` | 8,805 MiB（空き 2.4 GiB） | **~76–79 tok/s** | **110K・227K トークン PASS** |

---

## コンパニオンツール一式

デスクトップ本体を軽量に保ったまま機能を拡張できる、独立ツール 5 種を同梱しています（詳細・起動オプションは [`companion/README.md`](companion/README.md) を参照してください）。

| ツール名 | 用途 |
| :--- | :--- |
| **`noahs-ark-gateway`** | 126M 意図分類＋ローカル ⇄ クラウド自動フォールバック対応のプロキシ（OpenAI / Anthropic 互換・既定 `:1240`） |
| **`noahs-ark-fit`** | GGUF ファイルの事前 VRAM / KV 計算、フォルダ一括スキャン、推論速度ベンチマーク用 CLI |
| **`noahs-ark-cli`** | パイプ入力対応（`git diff \| noahs-ark-cli ask "..."`）で GUI と SQLite 履歴・RAG・記憶を読み取り専用共有する CLI |
| **`noahs-ark-voice`** | オフライン音声入出力サイドカー（`whisper-cli` 音声認識 / `VOICEVOX` 読み上げ・既定 `:1242`） |
| **`web-clipper`** | 閲覧中の Web ページを 1 クリックでローカル要約・翻訳できる Chrome / Edge 拡張機能（ループバック通信限定） |

---

## プライバシーとセキュリティ

### 開発者へのデータ送信は一切ありません

- **開発者に個人の情報や環境情報（会話内容・添付ファイル・API キー・OS / GPU / 構成情報・利用統計・クラッシュレポート等）が送信されることは一切ありません。**
- 会話履歴・設定・長期記憶・RAG インデックス・暗号化済み API キーはすべてご自身の PC 内の `%APPDATA%\io.github.yumeml.noahs-ark` にのみ保存されます。
- 外部へのインターネット通信が発生するのは、**ユーザー自身が明示的に設定・操作した次の 3 ケースのみ**です。

| 外部通信が発生する操作 | 通信先 | 初期状態 |
| :--- | :--- | :---: |
| クラウド LLM API を自分で設定して送信したとき | 自分が指定したクラウド API（OpenAI 等） | **OFF**（既定はローカル `127.0.0.1`） |
| Model / Runtime Hub からモデルや `llama-server.exe` を導入したとき | Hugging Face / GitHub Releases（許可ホスト限定） | 押したときのみ |
| Web 検索トグルを自分で ON にして質問したとき | DuckDuckGo HTML 検索 | **OFF** |

### 主な多層防御設計

- **API キー・MCP シークレット保護**: Windows DPAPI で暗号化保存し、画面（IPC）へ平文を返しません。
- **ワークスペース境界保護**: エージェントのファイル操作は指定フォルダ外への脱出・NTFS ジャンクション悪用・`.env` / SSH 鍵の読取を遮断します。
- **厳格な WebView 隔離**: 外部 CDN 読込なし・厳格 CSP・外部トラッキング画像ブロック。
- **クリーンな終了**: 管理下の `llama-server` は Windows Job Object によりアプリ終了・異常終了時も確実に停止し VRAM を解放します。

セキュリティ仕様と脆弱性報告手順は [SECURITY.md](SECURITY.md)、コード署名ポリシーは [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md) を参照してください。

---

## よくある質問とトラブルシューティング

**Q. 初回起動時に「Windows によって PC が保護されました（SmartScreen）」と表示されます。**
A. オープンソースの無料コード署名（SignPath Foundation OSS）審査・有効化前の無署名リリースでは Windows 標準の警告が表示されます。[GitHub Releases](https://github.com/YUMEMl/Noahs-Ark/releases) の `SHA256SUMS.txt` でハッシュ一致を確認したうえで、「詳細情報 → 実行」から起動してください（気になる場合はソースコードから直接ビルドも可能です）。

**Q. CUDA 版の `llama-server.exe` が起動しない／エラーになります。**
A. NVIDIA ドライバが古い、または AMD / Intel GPU をお使いの可能性があります。**設定 → ローカルモデル → ランタイム** でバックエンドを **`Vulkan`**（または `CPU`）へ切り替えて再導入してください。

**Q. 企業プロキシや VPN 環境でローカルサーバーへ繋がらなくなります。**
A. 本アプリは `HTTP_PROXY` / `HTTPS_PROXY` 設定時でもループバック（`127.0.0.1` / `localhost`）は自動で直結バイパスし、外部のクラウド API や Model Hub のみプロキシ経由で通信します。

**Q. データはどこに保存されますか？完全に消すには？**
A. 会話履歴（SQLite）・設定・導入済みモデル／ランタイムはすべて `%APPDATA%\io.github.yumeml.noahs-ark` に保存されます。引っ越し時はこのフォルダをバックアップし、完全削除したい場合はアプリをアンインストール後にこのフォルダを削除してください。

---

## 開発者向けビルド手順とアーキテクチャ

### ビルド前提環境

- **Rust**（stable + `clippy`）
- **Bun**（`>= 1.2`）
- **Windows**: WebView2 Runtime ＆ Visual Studio Build Tools（MSVC）

### ビルド・検証コマンド（Windows PowerShell）

```powershell
# フロントエンド依存インストール・テスト・型検証＆ビルド
bun install
bun test
bun run build

# 本体 Rust テスト ＆ Clippy（警告 0 件必須）
Set-Location src-tauri
cargo test --no-fail-fast
cargo clippy --all-targets -- -D warnings
Set-Location ..

# コンパニオンスイート テスト ＆ Clippy
Set-Location companion
cargo test --no-fail-fast
cargo clippy --all-targets -- -D warnings
Set-Location ..

# 単体 .exe ＆ Windows NSIS インストーラーのビルド
bun run tauri:build
```

生成物：
- 単体実行ファイル: `src-tauri/target/release/llm-desktop.exe`
- Windows インストーラー: `src-tauri/target/release/bundle/nsis/`
- コンパニオンバイナリ（`cargo build --release`）: `companion/target/release/noahs-ark-{gateway,fit,cli,voice}.exe`

### システム構成（78 Tauri IPC）

```text
+----------------------------------------------------------------------+
|  Noah's Ark UI (Tauri 2 + React 19 + TypeScript + Zustand · 日英対応) |
|  - 44px Titlebar · Obsidian UI · Tree Chat · Model Hub · Quick Ask   |
+----------------------------------+-----------------------------------+
                                   | Tauri IPC (78 commands, masked)
+----------------------------------v-----------------------------------+
|  Rust Core (tokio · rusqlite 0.41 WAL · ループバック直結 HTTP)         |
|  - ServerManager (主力 + ルーター並列管理 + Win32 Job Object)         |
|  - Runtime/Model Hub (公式 llama.cpp ZIP 安全展開 + SHA-256 GGUF)     |
|  - Hybrid GGUF VRAM 診断 (256K) + Cloud/Local パラメータ正規化        |
|  - Agent Sandbox + 対話承認シェル + MCP stdio + Hybrid RAG v2 + DPAPI |
+----------------+----------------------------------+------------------+
                 | Local HTTP / Cloud HTTPS         | Local HTTP
+----------------v---------------+  +---------------v------------------+
| Tier 1: 主力 LLM (:1235)        |  | Tier 2: 意図ルーター (:1236)     |
| Noah's Ark 9B (Native 256K)    |  | Noah's Ark Router 126M           |
| LM Studio / Ollama / Cloud API |  | (GPU ~20ms または CPU 0 MiB)     |
+--------------------------------+  +----------------------------------+
```

---

## ライセンスと貢献

- ライセンス: [MIT License](LICENSE)
- コントリビューション手順・品質ゲート: [CONTRIBUTING.md](CONTRIBUTING.md)
