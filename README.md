<p align="center">
  <a href="https://github.com/YUMEMl/Noahs-Ark">
    <img src="src-tauri/icons/128x128@2x.png" alt="Noah's Ark" width="128"/>
  </a>
</p>

# Noah's Ark

Run open models locally or connect to cloud APIs with complete privacy in a lightweight native Windows desktop app.

[Website](https://yumeml.github.io/Noahs-Ark/) · [App Overview](https://yumeml.github.io/Noahs-Ark/app/) · English | [日本語](README.ja.md)

## Download

### Windows Installer

Download `Noahs Ark_*_x64-setup.exe` from [GitHub Releases](https://github.com/YUMEMl/Noahs-Ark/releases/latest) (per-user NSIS installer, no administrator rights required).

### Portable

Download `Noahs-Ark-v*-windows-x64-portable.zip` from [GitHub Releases](https://github.com/YUMEMl/Noahs-Ark/releases/latest), extract it, and run `Noahs.exe` (~19 MB standalone binary).

### Companion Suite

Download `Noahs-Ark-v*-companion-windows-x64.zip` for standalone CLI tools (`noahs-ark-cli`, `noahs-ark-gateway`, `noahs-ark-fit`, `noahs-ark-voice`) and the Chrome/Edge Web Clipper extension.

### Windows SmartScreen

Release binaries are currently unsigned while [SignPath OSS](CODE_SIGNING_POLICY.md) open-source code signing is being activated. On first launch, Windows Defender SmartScreen may display **"Windows protected your PC"** — verify the file against `SHA256SUMS.txt` below, then click **More info → Run anyway** (or build directly from source).

### Verify checksums

```powershell
Get-FileHash -Algorithm SHA256 .\<filename>
```

Compare the output against `SHA256SUMS.txt` attached to each release.

From v3.3.0, each release file also carries a GitHub build provenance attestation, which shows it was built by this repository's release workflow. With the [GitHub CLI](https://cli.github.com/):

```powershell
gh attestation verify .\<filename> --repo YUMEMl/Noahs-Ark
```

## Get started

### Desktop app

Launch `Noah's Ark` and choose how you want to run models:

1. **Local models (1-click in-app setup)**: Open **Settings → Local Models → Runtime**, install `llama-server.exe` (`CUDA 12`, `Vulkan`, or `CPU`), download a GGUF from the built-in **Model Hub**, and click **Start**.
2. **Existing local servers**: Click **Auto-Discover** (or type `/discover`) to connect to a running `llama-server`, LM Studio, or Ollama instance.
3. **Cloud APIs**: Open **Settings → Local Models → Connection & API**, select a preset (`OpenAI`, `Google Gemini`, `OpenRouter`, `Groq`, `DeepSeek`, `xAI`), and paste your API key.

### Coding

Launch external coding agents connected directly to your local Noah's Ark server or `noahs-ark-gateway`:

```powershell
noahs-ark-cli launch claude
```

Supported integrations include `claude` (Claude Code), `opencode`, `codex`, and `cline`. Pass `--dry-run` to inspect the generated environment variables before launching.

### CLI & pipe

Pipe code, diffs, or logs directly into your local model:

```powershell
git diff | noahs-ark-cli ask "Review this diff for bugs"
```

### 3-Tier launcher

Start the Main 9B model (`:1235`), optional 126M Intent Router (`:1236`), and desktop app together with context presets:

```powershell
# Daily chat (32K context, Q6_K, Q8_0 KV)
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1

# Development 128K (Q6_K, Q8_0 KV, CPU router 0 MiB VRAM)
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1 -Profile Dev128k

# Large-codebase 256K (IQ4_XS, Q4_0 KV, CPU router 0 MiB VRAM)
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1 -Profile Dev256k
```

## Models

Official MIT-licensed models tuned for Noah's Ark are available on Hugging Face and in the built-in Model Hub with SHA-256 verification:

- [Noah's Ark 9B v4 (GGUF)](https://huggingface.co/y0mes/Noahs-Ark-9B-GGUF) — Hybrid Gated DeltaNet + Full Attention 9B model with native 256K context (`Q8_0`, `Q6_K`, `Q5_K_M`, `Q4_K_M`, `IQ4_XS`) and optional Vision `mmproj`.
- [Noah's Ark Router 126M (GGUF)](https://huggingface.co/y0mes/Noahs-Ark-Router-126M) — Full-scratch 126M 4-class intent router (`chat` / `code` / `rag` / `agent`, 96.7% held-out accuracy, `0 MiB` VRAM on CPU).

| Quantization | GPU VRAM | Verified Context (RTX 4070 Ti 12 GB) | KV Cache | Speed |
| :--- | :--- | :--- | :---: | :---: |
| `Q8_0` | 12–24 GB | `8K` (9,981 MiB peak) · Reference quality | `q8_0` | ~48–49 tok/s |
| `Q6_K` | 11–12 GB+ | `128K` (9,767 MiB peak, 110K NIAH PASS) | `q8_0` | ~55–64 tok/s |
| `Q4_K_M` | 8 GB+ | `32K`–`64K` (~6.4 GiB peak) | `q8_0` | ~70–72 tok/s |
| `IQ4_XS` | 8–12 GB | **`256K`** (8,805 MiB peak, 227K NIAH PASS) | `q4_0` | ~76–79 tok/s |

## REST API

Noah's Ark runs an OpenAI-compatible local server (`http://127.0.0.1:1235`) and supports Anthropic Messages (`/v1/messages`) natively via `llama-server` or `noahs-ark-gateway` (`:1240`).

```shell
curl http://127.0.0.1:1235/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{
    "model": "noahs-ark-9b",
    "messages": [{
      "role": "user",
      "content": "Why is the sky blue?"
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
    messages=[{"role": "user", "content": "Why is the sky blue?"}],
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
  messages: [{ role: "user", content: "Why is the sky blue?" }],
});
console.log(response.choices[0].message.content);
```

## Features

- **Speculative decoding & KV cache reuse**: Accelerate local generation with zero-VRAM N-gram Fast Edit (`--spec-type ngram-simple`), Block Diffusion DFlash (`-md --spec-type draft-dflash`), or standard draft models, plus `--cache-reuse` for standard Transformer models.
- **Idle VRAM auto-unload**: Automatically releases GPU VRAM after inactivity via `llama-server --sleep-idle-seconds` and wakes seamlessly on the next prompt.
- **Cross-vendor GPU telemetry**: Monitors GPU VRAM across NVIDIA (`nvidia-smi`), AMD Radeon, and Intel GPUs (native Windows DXGI fallback) and recommends the best-fitting model automatically.
- **Pre-download GGUF VRAM fit**: Inspects local or remote Hugging Face GGUF headers (first 256 KB via HTTP Range) to calculate exact hybrid SSM + Attention KV cache requirements before downloading.
- **Fast verified Model Hub**: Multi-part parallel HTTP Range downloads with Windows sparse file allocation, resumable checkpoints, and strict SHA-256 verification.
- **Direct PDF / DOCX & Vision input**: Drop `.pdf`, `.docx`, source code, images, or videos straight into the chat composer; `/props` capability checks warn if Vision `mmproj` is not loaded.
- **Offline Lock (Airplane Mode)**: One-click fail-closed lock in Rust (`/offline`) that blocks all non-loopback API requests, Web Search, and Hub downloads. LAN servers can be allowed separately.
- **Workspace Agent, Hybrid RAG & MCP**: File search/edit with Unified Diff and 1-click Revert Checkpoints, 4-tier shell approval policies with approvals in a separate approval window, local BM25 + vector RAG, long-term memory, and native `stdio` MCP servers.
- **Thinking & Structured Outputs**: Toggle thinking mode (`enable_thinking`), inspect live elapsed thinking duration and KV cache hit rate (`KV %`), and constrain outputs with OpenAI-compatible JSON Schema or GBNF grammar.
- **Quick Ask & Tree Chat**: System tray integration with global `Alt+Shift+Space` overlay, non-destructive conversation branching, side-by-side model comparison, and sandboxed HTML/SVG previews.

## Privacy

**No personal information, chat history, attached files, API keys, or hardware/OS environment details are ever sent to the developer.**

- Zero telemetry, zero analytics, and zero background network beacons.
- All chats, settings, memories, RAG indices, and DPAPI-encrypted API keys stay strictly in `%APPDATA%\io.github.yumeml.noahs-ark`.
- Managed `llama-server` instances bind to loopback (`127.0.0.1`) by default and terminate cleanly on exit via Windows Job Objects (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`).
- Outbound network requests occur only when you explicitly use a configured cloud API, trigger Web Search, or click a download in Model / Runtime Hub — all of which can be blocked globally with **Offline Lock**.

## Supported backends

- [llama.cpp](https://github.com/ggml-org/llama.cpp) (`llama-server` with CUDA 12, Vulkan, and CPU builds)
- [Ollama](https://github.com/ollama/ollama) and LM Studio (auto-discovered locally)
- OpenAI-compatible cloud APIs (OpenAI, Google Gemini `/v1beta/openai`, OpenRouter, Groq, DeepSeek, xAI)

## Companion Suite

- `noahs-ark-gateway` — OpenAI and Anthropic reverse proxy (`:1240`) with 126M intent routing and automatic Local ⇄ Cloud fallback.
- `noahs-ark-fit` — CLI GGUF header VRAM/KV fit calculator and streaming throughput benchmarker.
- `noahs-ark-cli` — Headless pipe CLI (`ask`, `rag`, `memories`, `sessions`) and external coding tool launcher (`launch`).
- `noahs-ark-voice` — Offline voice sidecar (`:1242`) bridging `whisper-cli` STT and `VOICEVOX` TTS.
- `web-clipper` — Loopback-only Chrome/Edge extension for 1-click webpage summaries and translation.

## Documentation

- [Changelog](CHANGELOG.md)
- [Companion Suite guide](companion/README.md)
- [Beginner's Guide (Noah's Ark 9B)](https://huggingface.co/y0mes/Noahs-Ark-9B-GGUF/blob/main/BEGINNER_GUIDE.md)
- [Router 126M training code](training/router-126m/README.md)
- [Security policy](SECURITY.md)
- [Code signing policy](CODE_SIGNING_POLICY.md)
- [Contributing](CONTRIBUTING.md)

## Building from source

Prerequisites: Rust (stable + `clippy`), Bun (`>= 1.4`), Windows WebView2 Runtime, and MSVC Build Tools.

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

## License

[MIT License](LICENSE)
