# Noah's Ark Companion Suite (`v3.0.0`)

Lightweight standalone Rust binaries and a Manifest V3 browser extension designed to extend **Noah's Ark** without bloating the main ~16 MB desktop GUI.

| Program | Directory | Purpose |
| :--- | :--- | :--- |
| **`noahs-ark-gateway`** | `companion/noahs-ark-gateway` | OpenAI `/v1/chat/completions` & Anthropic `/v1/messages` reverse proxy with 126M intent routing and automatic Local ⇄ Cloud fallback (`127.0.0.1:1240`) |
| **`noahs-ark-fit`** | `companion/noahs-ark-fit` | Pure-Rust GGUF v2/v3 header VRAM & KV cache fit calculator (`inspect` / `scan`) and live streaming TTFT / throughput `bench` CLI |
| **`noahs-ark-cli`** | `companion/noahs-ark-cli` | Pipe-friendly headless CLI (`git diff \| noahs-ark-cli ask "..."`) sharing Noah's Ark's SQLite DB (`rag`, `memories`, `sessions`) |
| **`noahs-ark-voice`** | `companion/noahs-ark-voice` | Opt-in offline voice HTTP sidecar (`127.0.0.1:1242`) bridging `whisper-cli` STT and `VOICEVOX` TTS |
| **Web Clipper** | `companion/web-clipper` | Manifest V3 Chrome / Edge extension with strict loopback-only endpoint guard for 1-click page summary & translation |

## Build & Test

```bash
cd companion
cargo test
cargo build --release
```
