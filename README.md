# Noah's Ark

> **Language:** English | [日本語](README.ja.md)

**One lightweight Windows desktop AI app for both offline local LLMs and cloud APIs like OpenAI & Google Gemini.**

Go from download to running local models (`llama-server.exe` + `.gguf`), searching your local documents, and editing code with an AI agent — all inside a single ~16 MB native binary.

> [!NOTE]
> **Privacy & Zero-Telemetry Guarantee**
> **No personal information, chat history, API keys, or hardware/OS environment details are ever sent to the developer.**
> Noah's Ark contains zero telemetry, zero analytics, and zero background beacons, and runs 100% offline with local models. See [Privacy & Security](#privacy--security) for full details.

---

## Table of Contents

- [What You Can Do](#what-you-can-do)
- [Quick Start (3 Minutes)](#quick-start-3-minutes)
- [System Requirements & GPU VRAM Guide](#system-requirements--gpu-vram-guide)
- [Key Features & Daily Workflow](#key-features--daily-workflow)
- [Official Models & Real-Hardware Benchmarks](#official-models--real-hardware-benchmarks)
- [Companion Suite (`companion/`)](#companion-suite-companion)
- [Privacy & Security](#privacy--security)
- [FAQ & Troubleshooting](#faq--troubleshooting)
- [Build from Source & Architecture](#build-from-source--architecture)
- [License & Contributing](#license--contributing)

---

## What You Can Do

| Category | Capability |
| :--- | :--- |
| **Seamless Local ⇄ Cloud Switching** | Switch with 1 click right from the composer bar between local engines (`llama-server`, LM Studio, Ollama) and cloud APIs (OpenAI, OpenRouter, Google Gemini, Groq, DeepSeek, xAI). |
| **1-Click Built-in Setup** | No manual runtime hunt required. Download and configure official `llama-server.exe` (NVIDIA CUDA 12 with `cudart` DLLs, Vulkan, or CPU) and `.gguf` models directly inside the app with SHA-256 verification. |
| **Native 256K Long Context & Vision** | Load entire repositories or long documents, check VRAM/KV cache fit *before* downloading, and attach images or screenshots for multimodal Vision chat. |
| **Local Document Search (RAG) & Agent** | Index code, Markdown, Word (`.docx`), and digital PDFs locally. Enable Agent Mode to search/edit files (with Unified Diff + 1-click Revert) and run shell commands with explicit approval policies. |
| **Instant Quick Ask (`Alt+Shift+Space`)** | Lives quietly in the Windows System Tray. Press `Alt+Shift+Space` from any app to summarize, translate, or review your clipboard in 1 click. |
| **Fast, Bilingual & Private** | Instant English / Japanese UI switching, non-destructive branching chat history, Windows DPAPI encrypted API keys, and zero external telemetry. |

---

## Quick Start (3 Minutes)

### Step 1: Download & Launch

Download the latest Windows x64 release from [GitHub Releases](https://github.com/YUMEMl/Noahs-Ark/releases):

- **Installer (Recommended)**: `Noahs Ark_*_x64-setup.exe`
  Per-user NSIS installer — no administrator rights required.
- **Portable ZIP (No install)**: `Noahs-Ark-v*-windows-x64-portable.zip`
  Extract anywhere and double-click `llm-desktop.exe`.
- **Companion Suite (Optional)**: `Noahs-Ark-v*-companion-windows-x64.zip`
  Includes standalone CLI tools, gateway proxy, voice sidecar, and Chrome/Edge Web Clipper.

> **Verify Downloads (Recommended)**: Compare your download against `SHA256SUMS.txt` in PowerShell with `Get-FileHash -Algorithm SHA256 .\<filename>`.

---

### Step 2: Connect to an AI (Choose Option A, B, or C)

When you first open Noah's Ark while offline, a **Quick Setup** bar appears right above the input box so you can jump straight to your preferred setup:

#### Option A: First-Time Local AI Setup (Everything Inside the App)

1. Click **Install Runtime & Model** on the Quick Setup bar (or open **Settings → Local Models → Runtime**).
2. Under **1-Click Inference Runtime Installer**, choose your backend and click **Install llama-server.exe**:
   - **NVIDIA GPUs**: `NVIDIA CUDA 12 (with cudart)`
   - **AMD / Intel GPUs (or CUDA fallback)**: `Vulkan (AMD / Intel / Any GPU)`
   - **No discrete GPU**: `CPU Only (No GPU required)`
3. In the **Built-in Model Hub** below on the same page, click **Download** on a model that matches your GPU VRAM (see table below). When finished, it applies automatically.
4. Go to **Settings → Local Models → Connection & API**, click **Start** under **Local Server (llama-server)**, and start chatting. Enable **Auto-Start on Launch** to automatically launch your server on startup and release all VRAM cleanly on exit.

#### Option B: Connect a Cloud API (OpenAI, Gemini, OpenRouter, Groq, DeepSeek, xAI)

1. Click **Connect Cloud API** on the Quick Setup bar (or open **Settings → Local Models → Connection & API**).
2. Click any **1-Click Provider Preset** below the `API URL` field (`OpenAI`, `OpenRouter`, `Google Gemini`, `Groq`, `DeepSeek`, `xAI`) — the endpoint URL and default model fill automatically.
3. Paste your API key (encrypted locally via Windows DPAPI) and click **Test**.
   - Local-only `llama.cpp` sampler extensions are automatically stripped on remote cloud endpoints, and versioned bases such as Google Gemini's `/v1beta/openai` work without duplicate `/v1` errors.

#### Option C: Connect an Existing Local Server (LM Studio / Ollama / `llama-server`)

1. Start LM Studio, Ollama, or `llama-server`.
2. Click **Auto-Discover** in Noah's Ark (or type `/discover` in the chat box) to detect and connect automatically.

---

### Power Users: 3-Tier Launcher Script (`start-3tier.ps1`)

Use `start-3tier.ps1` to launch the Main 9B model (`:1235`), optional 126M Intent Router (`:1236`), and GUI together with context presets (`Daily32k`, `Dev128k`, `Dev256k`):

```powershell
# Daily chat (32K ctx, Q6_K, Q8_0 KV)
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1

# Coding / Development 128K (Q6_K, Q8_0 KV, CPU router 0 MiB — ~10.2 GiB peak on 11 GB GPU)
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1 -Profile Dev128k

# Large-Codebase 256K (IQ4_XS, Q4_0 KV, CPU router 0 MiB — ~9.0 GiB peak on 11 GB GPU)
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1 -Profile Dev256k

# Stop only servers started by this launcher
powershell -ExecutionPolicy Bypass -File .\start-3tier.ps1 -Stop
```

| Optional Environment Variable | Purpose |
| :--- | :--- |
| `LLM_DESKTOP_LLAMA_SERVER` | Explicit path to `llama-server.exe` |
| `LLM_DESKTOP_MODELS_DIR` | Directory containing `.gguf` models |
| `LLM_DESKTOP_MAIN_MODEL` | Explicit main `.gguf` file path |
| `LLM_DESKTOP_ROUTER_MODEL` | Explicit 126M router `.gguf` file path |
| `LLM_DESKTOP_MMPROJ` | Explicit Vision `mmproj` file path |

---

## System Requirements & GPU VRAM Guide

- **OS**: Windows 10 / 11 (64-bit, with WebView2 Runtime)
- **Disk Space**: ~16 MB for the app binary (+ 5–8 GB if downloading local 9B models)

You can check exact VRAM + KV cache usage *before downloading* using the built-in **GGUF Header VRAM & KV Cache Fit Calculator**.

| GPU VRAM | Recommended Setup / Model | Runtime Backend | Recommended Context |
| :--- | :--- | :--- | :--- |
| **No GPU / < 6 GB** | Cloud API, or smaller models on CPU | Cloud API / `CPU` | Provider max / 4K–8K |
| **8 GB GPU** | `Noah's Ark 9B (IQ4_XS)` (~5.0 GB) | `CUDA 12` or `Vulkan` | `16K`–`32K` (`q8_0` / `q4_0` KV) |
| **11–12 GB GPU** | Daily/Coding: `Q6_K` (~7.0 GB)<br>Full 256K: `IQ4_XS` (~5.0 GB) | `CUDA 12` or `Vulkan` | `Q6_K`: `32K`–`128K` (`q8_0`)<br>`IQ4_XS`: up to **`256K`** (`q4_0`) |
| **16 GB+ GPU** | `Noah's Ark 9B (Q6_K)` + Vision (`mmproj`) | `CUDA 12` or `Vulkan` | up to **`256K`** (`q8_0`) |

---

## Key Features & Daily Workflow

### Shortcuts & Composer Power Tools

All app shortcuts can be customized in **Settings → App → Shortcuts** (IME-safe on Windows).

| Shortcut | Action |
| :--- | :--- |
| `Alt+Shift+Space` | Global **Quick Ask** overlay from any window (1-click clipboard summarize/translate/review) |
| `Ctrl+K` | Open Command Palette |
| `Ctrl+N` | Start a new chat |
| `Ctrl+B` | Toggle left sidebar |
| `Ctrl+.` | Toggle right inspector (Params, RAG, Memory, Server) |
| `Ctrl+,` | Open Settings |

In the chat composer you can also use:

- **`@filename` Mentions**: Reference files directly from your selected workspace folder.
- **Slash Commands**: `/new`, `/temp` (ephemeral chat, never saved), `/compact` (summarize & compress long context), `/agent`, `/web`, `/rag`, `/auto`, `/compare` (side-by-side comparison), `/discover`, `/export`, `/model:...`, `/preset:...`.
- **Non-Destructive Tree Conversations**: Edit or regenerate any earlier message without losing history; navigate branches with `< 1/2 >` or fork into a new session.

---

### Autonomous Workspace Agent & 4-Tier Shell Permissions

When **Agent Mode** is enabled for a workspace folder, the model can list/read/search/write files (showing a **Unified Diff** with **1-click Revert Checkpoints**) and optionally execute shell commands under your chosen permission policy:

| Permission Level | Behavior | Recommended For |
| :--- | :--- | :--- |
| **Off** | Never executes shell commands | Everyday chat and writing |
| **Ask Every Time** | Shows an inline **Allow / Deny** approval banner before every command | Full manual control |
| **Auto-Review** | Auto-runs safe read-only commands (e.g., `git status`); prompts before writes or risky operations | Day-to-day coding |
| **Allow All** | Executes agent shell commands without prompting | Isolated test workspaces only |

---

### Hybrid RAG v2, Long-Term Memory & Native MCP

- **Hybrid RAG v2**: Index code, Markdown, plain text, Word (`.docx`), and digital `.pdf` files locally with BM25 + vector Reciprocal Rank Fusion (`k = 60`).
- **Long-Term Memory**: Store persistent preferences/facts that are automatically injected into regular chats (skipped in `/temp` chats).
- **Native MCP (`stdio`)**: Register MCP servers under **Settings → Assistant → Agent** with permission enforcement and DPAPI-encrypted `env` secrets.
- **Sandboxed HTML / SVG Artifacts**: Preview generated HTML/SVG live inside an isolated `<iframe sandbox="allow-scripts">` with strict CSP (`default-src 'none'`).

---

## Official Models & Real-Hardware Benchmarks

MIT-licensed models tuned for Noah's Ark are hosted on Hugging Face and available via 1-click download in **Settings → Local Models → Runtime → Built-in Model Hub**:

- **Tier 1 — [Noah's Ark 9B v4 (GGUF)](https://huggingface.co/y0mes/Noahs-Ark-9B-GGUF)** (`noahs-ark-9b`): Hybrid Gated DeltaNet + Full Attention 9B model with native **262,144 (256K)** context across all 5 quants (`Q8_0`, `Q6_K`, `Q5_K_M`, `Q4_K_M`, `IQ4_XS`) plus optional `Noahs-Ark-9B-mmproj-F16.gguf` Vision projector (Parent–Child FP64-SLERP + Epistemic-Preserving Gram-Schmidt Abliteration + 28-Domain Zero-Leak ORPO + Concise-Thinking Polish; verified 5/5 Vision E2E, #1 `Pooled 2,722` 67.8% & `Big-5` 69.4%, `IFEval 541` 75.6%, `TruthfulQA` 71.2% beating un-abliterated Base, `MMLU-Pro` 55.1% beating parent `Qwen3.5-9B`, `MMMLU-JA` 70.8%, `HumanEval` 74.4%, internal 36-task all-time high 91.7%, `0/16` Hard Refusal across 48,301 cumulative evaluations).
- **Tier 2 — [Noah's Ark Router 126M (GGUF)](https://huggingface.co/y0mes/Noahs-Ark-Router-126M)** (`noahs-ark-router-126m`): Full-scratch 125.86M 4-class intent router (`chat` / `code` / `rag` / `agent`, 96.7% held-out accuracy, ~20 ms GPU or `0 MiB` VRAM on CPU). Full reproducible training code is included in [`training/router-126m/`](training/router-126m/README.md).

#### Measured on RTX 2080 Ti (11 GB VRAM, Noah's Ark 9B v4)

| Quantization | Context | KV Cache | Peak VRAM | Generation Speed | Long-Context Recall / Standard Eval |
| :--- | :---: | :---: | :---: | :---: | :--- |
| **`Q6_K`** | `128K` | `q8_0` | 9,767 MiB (1.5 GiB free) | **~55–64 tok/s** | **110K tokens Code NIAH PASS** / `TruthfulQA` 71.2% · `MMLU-Pro` 55.1% · `IFEval` 75.6% |
| **`Q4_K_M`** | `32K`–`64K` | `q8_0` | ~6.4 GiB | **~70–72 tok/s** | `TruthfulQA` 69.4% / `MMLU-Pro` 54.5% / `MMMLU-JA` 70.5% / `HumanEval 164` 73.2% |
| **`IQ4_XS`** | **`256K`** | `q4_0` | 8,805 MiB (2.4 GiB free) | **~76–79 tok/s** | **110K & 227K tokens Code NIAH PASS** |

---

## Companion Suite (`companion/`)

Five optional standalone tools extend Noah's Ark without bloating the desktop binary (see [`companion/README.md`](companion/README.md) for CLI flags and security options):

| Tool | Purpose |
| :--- | :--- |
| **`noahs-ark-gateway`** | OpenAI/Anthropic reverse proxy (`:1240`) with 126M intent routing and automatic Local ⇄ Cloud fallback |
| **`noahs-ark-fit`** | GGUF header VRAM/KV calculator (`inspect` / `scan`) and live SSE throughput benchmarker (`bench`) |
| **`noahs-ark-cli`** | Pipe-friendly headless CLI (`git diff \| noahs-ark-cli ask "..."`) sharing Noah's Ark SQLite data in read-only mode |
| **`noahs-ark-voice`** | Opt-in offline voice sidecar (`:1242`) bridging `whisper-cli` STT and `VOICEVOX` TTS |
| **`web-clipper`** | Manifest V3 Chrome/Edge extension (loopback-only) for 1-click webpage summary & translation |

---

## Privacy & Security

### Zero Data Ever Sent to the Developer

- **No personal information, conversation history, attached files, API keys, or hardware/OS environment details are ever sent to the developer.**
- All chats, settings, memories, RAG indices, and DPAPI-encrypted secrets stay strictly on your machine inside `%APPDATA%\io.github.yumeml.noahs-ark`.
- Outbound internet requests occur **only** when explicitly configured or triggered by you:

| Action Triggering Network Access | Destination | Default State |
| :--- | :--- | :---: |
| Sending a message to a cloud API you configured | Your configured API provider (e.g., OpenAI) | **OFF** (defaults to local `127.0.0.1`) |
| Downloading a model or `llama-server.exe` in Model / Runtime Hub | Hugging Face / GitHub Releases (strict allowlist) | Only when clicked |
| Enabling Web Search and sending a query | DuckDuckGo HTML search | **OFF** |

### Defense-in-Depth Architecture

- **Encrypted Secrets**: Windows DPAPI encryption at rest with masked IPC sentinels (API keys and MCP `env` vars never return in plaintext to WebView).
- **Workspace Sandbox**: Canonical path boundaries blocking directory traversal, NTFS junction escapes, and sensitive secret files (`.env`, SSH/TLS keys).
- **Strict WebView Isolation**: Strict CSP (`default-src 'self'`), zero external CDN/fonts/analytics, external tracking images blocked.
- **Guaranteed Cleanup**: Managed `llama-server` processes are bound to a Windows Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) so VRAM is always freed on exit or crash.

See [SECURITY.md](SECURITY.md) and [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md) for full details.

---

## FAQ & Troubleshooting

**Q. Windows Defender SmartScreen warns "Windows protected your PC" on first launch.**
A. Unsigned builds published prior to SignPath Foundation OSS code signing activation trigger SmartScreen. Verify the binary against `SHA256SUMS.txt` on [GitHub Releases](https://github.com/YUMEMl/Noahs-Ark/releases), then click **More info → Run anyway** (or build directly from source below).

**Q. The CUDA `llama-server.exe` build fails to start.**
A. Your NVIDIA driver may be older or you may be using an AMD/Intel GPU. In **Settings → Local Models → Runtime**, switch the backend to **`Vulkan`** (or `CPU`) and reinstall with 1 click.

**Q. Local connections break when a VPN or corporate proxy is enabled.**
A. Noah's Ark automatically bypasses `HTTP_PROXY` / `HTTPS_PROXY` for loopback hosts (`127.0.0.1`, `localhost`, `::1`) while still honoring proxy settings for external cloud APIs and Model Hub downloads.

**Q. Where is my data stored, and how do I back up or completely remove it?**
A. Everything (SQLite DB, config, downloaded models, and managed runtimes) lives in `%APPDATA%\io.github.yumeml.noahs-ark`. Back up that folder to migrate machines, or delete it after uninstalling to remove all traces.

---

## Build from Source & Architecture

### Prerequisites

- **Rust** (stable + `clippy`)
- **Bun** (`>= 1.2`)
- **Windows**: WebView2 Runtime & Visual Studio Build Tools (MSVC)

### Commands (Windows PowerShell)

```powershell
# Install frontend dependencies, run tests, typecheck & build
bun install
bun test
bun run build

# Main Rust tests & Clippy (zero warnings required)
Set-Location src-tauri
cargo test --no-fail-fast
cargo clippy --all-targets -- -D warnings
Set-Location ..

# Companion Suite tests & Clippy
Set-Location companion
cargo test --no-fail-fast
cargo clippy --all-targets -- -D warnings
Set-Location ..

# Build standalone executable & Windows NSIS installer
bun run tauri:build
```

Build outputs:
- Standalone executable: `src-tauri/target/release/llm-desktop.exe`
- Windows NSIS installer: `src-tauri/target/release/bundle/nsis/`
- Companion binaries (`cargo build --release`): `companion/target/release/noahs-ark-{gateway,fit,cli,voice}.exe`

### Architecture (78 Tauri IPC Commands)

```text
+----------------------------------------------------------------------+
|  Noah's Ark UI (Tauri 2 + React 19 + TypeScript + Zustand · EN/JA)   |
|  - 44px Titlebar · Obsidian UI · Tree Chat · Model Hub · Quick Ask   |
+----------------------------------+-----------------------------------+
                                   | Tauri IPC (78 commands, redacted)
+----------------------------------v-----------------------------------+
|  Rust Core (tokio · rusqlite 0.41 WAL · loopback-direct proxy HTTP)  |
|  - ServerManager (Main + Router dual spawn + Win32 Job Object)       |
|  - Runtime/Model Hub (Secure llama.cpp ZIP + SHA-256 GGUF downloads) |
|  - Hybrid GGUF VRAM Engine (256K) + Cloud/Local Parameter Normalizer |
|  - Agent Sandbox + Shell Approval + MCP stdio + Hybrid RAG v2 + DPAPI|
+----------------+----------------------------------+------------------+
                 | Local HTTP / Cloud HTTPS         | Local HTTP
+----------------v---------------+  +---------------v------------------+
| Tier 1: Main LLM (:1235)       |  | Tier 2: Intent Router (:1236)    |
| Noah's Ark 9B (Native 256K)    |  | Noah's Ark Router 126M           |
| LM Studio / Ollama / Cloud API |  | (GPU ~20ms or CPU 0 MiB VRAM)    |
+--------------------------------+  +----------------------------------+
```

---

## License & Contributing

- License: [MIT License](LICENSE)
- Contributing & quality gates: [CONTRIBUTING.md](CONTRIBUTING.md)
