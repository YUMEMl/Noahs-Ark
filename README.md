# Noah's Ark

> **Language:** English | [日本語](README.ja.md)

A fast, security-hardened native desktop GUI for local LLMs — built with **Tauri 2 + Rust + React 19 + TypeScript**.

Connect seamlessly to **`llama-server` (llama.cpp)**, **LM Studio**, **Ollama**, or any OpenAI-compatible API. Features native **3-Tier Auto-Router** orchestration, built-in dual-process server lifecycle management (auto-start on launch + Windows Job Object VRAM cleanup on exit), local BM25 RAG, autonomous multi-step Tool Calling, Vision, Japanese/English UI switching, and non-destructive tree conversations in a single ~16 MB binary.

---

## Highlights

- **Quiet Native Desktop UX (100% EN / JA)**: High-contrast dark slate (`Dark` / `Midnight` / `Light`), unified 38px frameless titlebar, instant auto-save 8-page Settings with About/Version view and full Japanese/English UI switching, flat inspector drawer, and zero-dependency XSS-safe syntax highlighting.
- **Native 3-Tier Local Runtime Lifecycle + Claude Code Bridge**:
  - Auto-start your Main LLM (`:1235`) and optional lightweight Intent Router (`:1236`) in the background when opening `llm-desktop.exe`.
  - Guaranteed VRAM cleanup on close — even on crash or force-kill — via Win32 Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`), while never interfering with externally launched servers.
  - Supports Vision (`mmproj`) with automatic VRAM-safe context capping (`32K -> 24K`), CPU-only Router mode (`-ngl 0 --device none`, `0 MiB` VRAM), and copy-ready **Claude Code / Anthropic `/v1/messages`** bridge snippets for modern `llama-server` builds.
- **3-Tier Auto-Router (`chat` / `code` / `rag` / `agent`)**:
  - Optional lightweight intent classifier routes each turn with turn-only overrides (DRY sampling for code, automatic local RAG search, workspace-bound Agent tools) without mutating saved settings or escalating shell permissions.
- **Autonomous Workspace Agent, Diff/Revert Checkpoints & Auto-Compaction**:
  - Multi-step OpenAI-compatible `tool_calls` loop (`list_files`, `read_file`, `search_files`, `write_file`, `run_command`, opt-in `web_search`) with 4-tier command permissions (`Off` / `Ask` / `AutoReview` / `AllowAll`).
  - Inline **Unified Diff previews** and **1-click Revert Checkpoints** for every agent `write_file` edit, plus manual (`/compact`) and automatic **Conversation Context Compaction** when approaching `n_ctx`.
  - SQLite WAL storage (with non-destructive legacy AppData migration), Japanese bigram + English BM25 local RAG, `@` workspace file mentions, long-term Memory, `AGENTS.md`/`CLAUDE.md` auto-loading, and sandboxed HTML/SVG Artifact preview.
- **Defense-in-Depth Security**:
  - Windows DPAPI encrypted API key storage (masked IPC sentinels, zero cross-origin/router key forwarding), fail-closed `AutoReview`, NTFS junction/symlink escape prevention, strict CSP, and loopback proxy bypass. See [SECURITY.md](SECURITY.md).

---

## Quick Start (Windows)

### Option 1: Installer or Portable Binary (Recommended)

Download the latest release from [GitHub Releases](https://github.com/YUMEMl/Noahs-Ark/releases):

- **Installer**: `Noahs Ark_*_x64-setup.exe` (NSIS per-user installer, no admin rights required)
- **Portable**: `Noahs-Ark-v*-windows-x64-portable.zip` (extract and double-click `llm-desktop.exe`)

Verify integrity against `SHA256SUMS.txt`.

### Option 2: Connect to an Existing Local Server

1. Start **LM Studio**, **Ollama**, or **`llama-server`**.
2. Open **Noah's Ark** and click **Auto-Discover**, or select a profile in **Settings → Local Models → Connection & API**.

### Option 3: Built-in Auto-Start (`llama-server`)

1. Open **Settings → Local Models → Connection & API → Local Server (`llama-server`)**.
2. Click the folder picker buttons to select `llama-server.exe` and your main `.gguf` model (plus an optional lightweight router `.gguf` and Vision `mmproj`).
3. Toggle **Auto-start on launch** ON (and keep **Auto-release VRAM on exit** ON).
4. From the next launch onward, double-clicking `llm-desktop.exe` starts your local LLM automatically and releases VRAM cleanly on exit.

> **Portable Environment Variables (Optional)**  
> You can also point Noah's Ark or `start-3tier.ps1` to your local binaries and models without hardcoding paths:
> - `LLM_DESKTOP_LLAMA_SERVER`: Path to `llama-server.exe`
> - `LLM_DESKTOP_MODELS_DIR`: Directory containing `.gguf` models
> - `LLM_DESKTOP_MAIN_MODEL` / `LLM_DESKTOP_ROUTER_MODEL` / `LLM_DESKTOP_MMPROJ`: Explicit model file overrides

---

## 3-Tier Models (**Noah's Ark** Series)

Large `.gguf` weights exceed GitHub's 100 MB file limit and are hosted on **Hugging Face Hub**:

- **Tier 1 — [Noah's Ark 9B (GGUF)](https://huggingface.co/y0mes/Noahs-Ark-9B-GGUF)** (`noahs-ark-9b`): 9B hybrid local coding and agentic model (`Noahs-Ark-9B-Q6_K.gguf` / `IQ4_XS.gguf` + optional `Noahs-Ark-9B-mmproj-F16.gguf`, MIT) served on `http://127.0.0.1:1235`.
- **Tier 2 — [Noah's Ark Router 126M (GGUF)](https://huggingface.co/y0mes/Noahs-Ark-Router-126M)** (`noahs-ark-router-126m`): Full-scratch 125.86M 4-class JSON intent router (`Noahs-Ark-Router-126M-F16.gguf` / `Q8_0.gguf`, 96.7% held-out accuracy, ~20 ms GPU / `0 MiB` CPU mode, MIT) served on `http://127.0.0.1:1236`. Reproducible full-scratch training and evaluation pipeline included in [`training/router-126m/`](training/router-126m/README.md).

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

# Run frontend unit & 5,500-case adversarial tests
bun test

# Typecheck & production frontend bundle (0 warnings)
bun run build

# Run Rust unit, E2E & 6,500-case security/stress tests
cd src-tauri
cargo test --no-fail-fast
cargo clippy --all-targets -- -D warnings
cd ..

# Build standalone executable & Windows NSIS installer
bun run tauri:build
```

Outputs:
- Standalone binary: `src-tauri/target/release/llm-desktop.exe`
- Windows NSIS installer: `src-tauri/target/release/bundle/nsis/`

---

## Architecture

```text
+-------------------------------------------------------------------+
|  LLM Desktop (Tauri 2 Native Window · React 19 · Zustand · EN/JA) |
|  - Frameless 38px Header · Tree Chat · Artifact Sandbox · Compare |
+-------------------------------+-----------------------------------+
                                | Tauri IPC (66 commands, redacted)
+-------------------------------v-----------------------------------+
|  Rust Core (tokio · rusqlite WAL · reqwest no-redirect/no-proxy)  |
|  - ServerManager (Main + Router dual spawn + Win32 Job Object)    |
|  - Auto-Router Engine (4-class turn-only overrides)               |
|  - Agent Tool Sandbox + Fail-Closed AutoReview Shell Classifier   |
|  - Local BM25 RAG + DPAPI Secret Store                            |
+---------------+-------------------------------+-------------------+
                | HTTP (Loopback)               | HTTP (Loopback)
+---------------v--------------+  +-------------v-------------------+
| Tier 1: Main LLM (:1235)     |  | Tier 2: Intent Router (:1236)   |
| Noah's Ark 9B / llama-server |  | Noah's Ark Router 126M (GPU or  |
| LM Studio / Ollama           |  | CPU -ngl 0 --device none 0 MiB) |
+------------------------------+  +---------------------------------+
```

---

## License

Released under the [MIT License](LICENSE).
