# Noah's Ark Companion Suite (`v3.2.11`)

Lightweight standalone Rust binaries and a Manifest V3 browser extension designed to extend **Noah's Ark** without bloating the main ~18.5 MB desktop GUI.

| Program | Directory | Purpose |
| :--- | :--- | :--- |
| **`noahs-ark-gateway`** | `companion/noahs-ark-gateway` | OpenAI `/v1/chat/completions` & Anthropic `/v1/messages` reverse proxy with 126M intent routing and automatic Local ⇄ Cloud fallback (`127.0.0.1:1240`; supports `--auth-token`, `--allow-origin`, exact route matching) |
| **`noahs-ark-fit`** | `companion/noahs-ark-fit` | Pure-Rust GGUF v2/v3 header VRAM & hybrid KV cache fit calculator (`inspect` / `scan`) and live streaming TTFT / throughput `bench` CLI |
| **`noahs-ark-cli`** | `companion/noahs-ark-cli` | Pipe-friendly headless CLI (`git diff \| noahs-ark-cli ask "..."`), coding agent launcher (`noahs-ark-cli launch <claude\|opencode\|codex\|cline>`), Ed25519 release signing (`release-keygen` / `release-sign`), and read-only SQLite access (`rag`, `memories`, `sessions`) |
| **`noahs-ark-voice`** | `companion/noahs-ark-voice` | Opt-in offline voice HTTP sidecar (`127.0.0.1:1242`) bridging `whisper-cli` STT and `VOICEVOX` TTS (supports `--audio-dir` confinement & `--auth-token`) |
| **Web Clipper** | `companion/web-clipper` | Manifest V3 Chrome / Edge extension with strict loopback-only endpoint guard & prompt-injection boundary for 1-click page summary & translation |

## Build & Test

```powershell
Set-Location companion
cargo test --no-fail-fast
cargo clippy --all-targets -- -D warnings
cargo build --release
```
