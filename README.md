# Noah's Ark

> **Language:** English | [日本語](README.ja.md)

A fast, security-hardened native desktop GUI and companion suite for local & cloud LLMs — built with **Tauri 2 + Rust + React 19 + TypeScript**.

Connect seamlessly to **`llama-server` (llama.cpp)**, **LM Studio**, **Ollama**, or OpenAI-compatible cloud APIs (**OpenAI**, **OpenRouter**, **Google Gemini `/v1beta/openai`**, **Groq**, **DeepSeek**, **xAI**). Features native **256K long-context** support, **3-Tier Auto-Router** orchestration, built-in **Model Hub + hybrid GGUF VRAM calculator**, **System Tray + `Alt+Shift+Space` Quick Ask**, **Hybrid RAG v2 (PDF/DOCX + RRF)**, **native MCP `stdio` client**, autonomous Tool Calling with interactive shell approval, Vision, EN/JA switching, and non-destructive tree conversations in a single ~16 MB binary.

---

## Highlights (`v3.0.2`)

- **Obsidian Monochrome Native UI (100% EN / JA)**:
  - Pure neutral dark palette (`Dark` / `Midnight` / `Light`), seamless 44px frameless titlebar, unified `240px` sidebar & 8-page instant-auto-save Settings, zero native `<select>` elements (custom `SelectMenu` & floating popovers), left-aligned unified model/profile switcher with a right-side context & VRAM ring card, rounded Markdown tables, and zero-dependency XSS-safe syntax highlighting.
- **Native 256K Context & Hybrid GGUF VRAM Calculator**:
  - Pure-Rust GGUF v2/v3 header parser (local files or bounded remote HTTP `Range` requests) accurately calculates KV cache for hybrid SSM/Attention architectures (`qwen35` 8 active full-attention layers vs 32 total blocks) with `32K / 64K / 128K / 256K` 1-click presets across Settings, Inspector, Model Hub, and `start-3tier.ps1`.
- **Built-in Model & Runtime Hub + Dual-Process 3-Tier Lifecycle**:
  - **1-Click Official `llama-server.exe` Installer**: Downloads, SHA-256 checks, and securely extracts official `ggml-org/llama.cpp` Windows x64 binaries (NVIDIA CUDA 12 with matching `cudart` DLLs, Vulkan, or CPU) directly inside **Settings → Local Models → Runtime** with Zip Slip / Zip Bomb protection.
  - Resumable `.gguf` streaming downloads from Hugging Face / GitHub Releases with SHA-256 verification, strict HTTPS host allowlist, and environment `HTTPS_PROXY`/`HTTP_PROXY` support.
  - Auto-start your Main LLM (`:1235`) and optional 126M Intent Router (`:1236`) on launch — and guarantee VRAM cleanup on exit, crash, or force-kill via Win32 Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`).
  - Supports `llama-server` official Router Mode (`--models-dir`/`--models-max`/`--models-preset`), Vision (`mmproj`), CPU-only Router mode (`0 MiB` VRAM), and copy-ready **Claude Code `/v1/messages`** bridge snippets.
- **Seamless Local ⇄ Cloud API Switching & Quick Setup**:
  - First-run Quick Setup bar when offline (1-click Runtime Hub install, Local Auto-Discover, or Cloud API jump) plus 1-click provider presets (**OpenAI**, **OpenRouter**, **Google Gemini `/v1beta/openai`**, **Groq**, **DeepSeek**, **xAI**, **llama-server**, **LM Studio**, **Ollama**) and 1-click Local/Cloud switching directly from the composer bar. Automatically strips `llama.cpp`-only sampler extensions (`min_p`, `repeat_penalty`, `dry_multiplier`, `mirostat`, `xtc_probability`, `grammar`) on remote cloud endpoints and resolves versioned OpenAI-compatible bases without duplicate `/v1` 404s.
- **Autonomous Workspace Agent, MCP, Hybrid RAG v2 & Tray Quick Ask**:
  - Multi-step `tool_calls` loop (`list_files`, `read_file`, `search_files`, `write_file`, `run_command`, opt-in `web_search`) with 4-tier shell permissions (`Off` / `Ask` / `AutoReview` / `AllowAll`), inline Allow/Deny command approval UI, UTF-8 PowerShell enforcement, **Unified Diff + 1-click Revert Checkpoints**, and manual (`/compact`) + automatic context compaction.
  - **Native MCP (`stdio` JSON-RPC 2.0)** client with permission enforcement and DPAPI-encrypted `env` secrets.
  - **Hybrid RAG v2** with Pure-Rust `.docx` and digital `.pdf` (`FlateDecode`) extraction + BM25/cosine Reciprocal Rank Fusion (`k = 60`), SQLite WAL storage, long-term Memory, and sandboxed HTML/SVG Artifact preview.
  - **System Tray & Global Hotkey (`Alt+Shift+Space`)** Quick Ask overlay with 1-click clipboard summarize/translate/review presets.
- **Noah's Ark Companion Suite (`companion/`)**:
  - `noahs-ark-gateway` (126M intent-routing Local⇄Cloud OpenAI/Anthropic proxy on `:1240`), `noahs-ark-fit` (GGUF VRAM & SSE benchmark CLI), `noahs-ark-cli` (pipe-friendly read-only SQLite CLI), `noahs-ark-voice` (offline Whisper/VOICEVOX sidecar on `:1242`), and `web-clipper` (Manifest V3 Chrome/Edge extension).
- **Defense-in-Depth Security**:
  - Windows DPAPI encrypted API keys & MCP env secrets, masked IPC sentinels, loopback-only `llama-server` CORS, fail-closed `AutoReview`, NTFS junction/symlink escape prevention, strict CSP (`default-src 'self'`, zero external CDN/telemetry calls), and loopback proxy bypass. See [SECURITY.md](SECURITY.md) and [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md).

---

## Privacy & Zero-Telemetry Guarantee

- **No personal information, chat history, API keys, or hardware/OS environment details are ever sent to the developer.**
- Noah's Ark contains **zero telemetry, zero analytics, zero crash reporting, and zero background update beacons**, and runs 100% offline with local models.
- All conversations, settings, memories, RAG indices, and DPAPI-encrypted secrets remain strictly on your machine.
- Outbound internet requests occur **only** to destinations you explicitly configure or trigger: your own cloud LLM API provider (if configured), Hugging Face / GitHub Releases when downloading models via Model Hub, or DuckDuckGo when opt-in Web Search is enabled.

---

## Quick Start (Windows)

### Option 1: Installer, Portable App, or Companion Suite (Recommended)

Download the latest release from [GitHub Releases](https://github.com/YUMEMl/Noahs-Ark/releases):

- **Installer**: `Noahs Ark_*_x64-setup.exe` (NSIS per-user installer, no admin rights required)
- **Portable**: `Noahs-Ark-v*-windows-x64-portable.zip` (extract and double-click `llm-desktop.exe`)
- **Companion Suite**: `Noahs-Ark-v*-companion-windows-x64.zip` (`gateway`, `fit`, `cli`, `voice`, `web-clipper`)

Verify integrity against `SHA256SUMS.txt`.

### Option 2: Connect to an Existing Local or Cloud Server

1. Start **LM Studio**, **Ollama**, or **`llama-server`** — or prepare an OpenAI / OpenRouter / Gemini / Groq API key.
2. Open **Noah's Ark** and click **Auto-Discover**, or select/add a profile in **Settings → Local Models → Connection & API**.

### Option 3: 3-Tier Local Launcher Profiles (`32K / 128K / 256K`)

`start-3tier.ps1` auto-detects `llama-server.exe` and Noah's Ark `.gguf` models from `$env:LLM_DESKTOP_MODELS_DIR`, `%APPDATA%\io.github.yumeml.noahs-ark\models`, `..\noahs-ark-models`, or `~\models`:

```powershell
# Daily chat (32K ctx, Q6_K, Q8_0 KV)
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1

# Coding / Development 128K (Q6_K, Q8_0 KV, CPU router 0 MiB — ~10.2 GiB peak on 11 GB GPU)
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1 -Profile Dev128k

# Large-Codebase 256K (IQ4_XS, Q4_0 KV, CPU router 0 MiB — ~9.0 GiB peak on 11 GB GPU)
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1 -Profile Dev256k

# Stop managed servers cleanly
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1 -Stop
```

> **Portable Environment Variables (Optional)**
> - `LLM_DESKTOP_LLAMA_SERVER`: Path to `llama-server.exe`
> - `LLM_DESKTOP_MODELS_DIR`: Directory containing `.gguf` models
> - `LLM_DESKTOP_MAIN_MODEL` / `LLM_DESKTOP_ROUTER_MODEL` / `LLM_DESKTOP_MMPROJ`: Explicit model file overrides

---

## 3-Tier Models (**Noah's Ark** Series · Native 256K)

Large `.gguf` weights are hosted on **Hugging Face Hub** under the MIT License (and can be downloaded directly inside **Settings → Runtime → Model Hub**):

- **Tier 1 — [Noah's Ark 9B (GGUF)](https://huggingface.co/y0mes/Noahs-Ark-9B-GGUF)** (`noahs-ark-9b`): 9B hybrid Gated DeltaNet + Attention coding/agentic model (`Q6_K` / `IQ4_XS` + optional `Noahs-Ark-9B-mmproj-F16.gguf`) with native **262,144 (256K)** context. Measured on RTX 2080 Ti (11 GB):
  - `Q6_K` @ `128K` (`q8_0` KV): **10,219 MiB** peak, **57.8 tok/s**, **104K code NIAH PASS**.
  - `IQ4_XS` @ `256K` (`q4_0` KV): **9,183 MiB** peak (2.0+ GiB free), **80.4 tok/s**, **104K & 227K code NIAH PASS**.
- **Tier 2 — [Noah's Ark Router 126M (GGUF)](https://huggingface.co/y0mes/Noahs-Ark-Router-126M)** (`noahs-ark-router-126m`): Full-scratch 125.86M 4-class JSON intent router (`F16` / `Q8_0`, 96.7% held-out accuracy, ~20 ms GPU / `0 MiB` CPU mode). Reproducible full-scratch training pipeline included in [`training/router-126m/`](training/router-126m/README.md).

---

## Build from Source

### Prerequisites

- **Rust** (stable + `clippy`)
- **Bun** (`>= 1.2`)
- **Windows**: WebView2 Runtime & Visual Studio Build Tools (MSVC)

### Commands

```powershell
# Install frontend dependencies
bun install

# Run frontend unit, UI render smoke & 5,500-case adversarial tests
bun test

# Typecheck & production frontend bundle (0 warnings)
bun run build

# Run main Rust unit, E2E & security tests + Clippy
cd src-tauri
cargo test --no-fail-fast
cargo clippy --all-targets -- -D warnings
cd ..

# Run Companion Suite tests + Clippy
cd companion
cargo test --no-fail-fast
cargo clippy --all-targets -- -D warnings
cd ..

# Build standalone executable & Windows NSIS installer
bun run tauri:build
```

Outputs:
- Standalone binary: `src-tauri/target/release/llm-desktop.exe`
- Windows NSIS installer: `src-tauri/target/release/bundle/nsis/`
- Companion CLIs: `companion/target/release/noahs-ark-{gateway,fit,cli,voice}.exe`

---

## Architecture

```text
+----------------------------------------------------------------------+
|  Noah's Ark (Tauri 2 Native Window · React 19 · Zustand · EN/JA)     |
|  - 44px Titlebar · Obsidian UI · Tree Chat · Model Hub · Quick Ask   |
+----------------------------------+-----------------------------------+
                                   | Tauri IPC (78 commands, redacted)
+----------------------------------v-----------------------------------+
|  Rust Core (tokio · rusqlite WAL · proxy-aware loopback-direct HTTP) |
|  - ServerManager (Main + Router dual spawn + Win32 Job Object)       |
|  - Hybrid GGUF VRAM Engine (256K) + Resumable SHA-256 Model Hub      |
|  - Auto-Router Engine + Cloud/Local Parameter Normalizer             |
|  - Agent Sandbox + Interactive Shell Approval + MCP stdio Client     |
|  - Hybrid RAG v2 (PDF/DOCX + BM25/RRF) + DPAPI Secret Store          |
+----------------+----------------------------------+------------------+
                 | Local HTTP / Cloud HTTPS         | Local HTTP
+----------------v---------------+  +---------------v------------------+
| Tier 1: Main LLM (:1235)       |  | Tier 2: Intent Router (:1236)    |
| Noah's Ark 9B (Native 256K)    |  | Noah's Ark Router 126M           |
| LM Studio / Ollama / Cloud API |  | (GPU ~20ms or CPU 0 MiB VRAM)    |
+--------------------------------+  +----------------------------------+
```

---

## License

Released under the [MIT License](LICENSE).
