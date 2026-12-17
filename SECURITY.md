# Security Policy

## Privacy & Zero-Telemetry Guarantee

- **No personal information, conversation data, API keys, or hardware/OS environment information is ever sent to the developer.**
- Noah's Ark has no telemetry, analytics, crash reporting, or background phone-home endpoints, and works 100% offline with local inference servers.
- External network requests occur only to endpoints explicitly configured or triggered by the user (user-configured cloud LLM APIs, Model Hub downloads from Hugging Face / GitHub Releases, or opt-in DuckDuckGo web search).

## Security Architecture

Noah's Ark is built for local-first execution with strict defense-in-depth defaults:

- **Encrypted Secret Storage**: API keys are encrypted at rest via Windows DPAPI (`CryptProtectData` / `CryptUnprotectData`) and never returned in plaintext over Tauri IPC (masked sentinels only). If encryption fails, the key is not saved (there is no plaintext fallback). A stored key that can no longer be decrypted (for example after a Windows account change) is kept as-is and never sent.
- **Zero-Origin-Leak Credential Handling**: API keys are never forwarded to the Auto-Router endpoint or mismatched origins. HTTP auto-redirects are disabled (`Policy::none()`), and cloud metadata/SSRF targets (`169.254.169.254`, `0.0.0.0`) are blocked.
- **Workspace Sandbox & Fail-Closed Command Execution**:
  - Agent file tools (`list_files`, `read_file`, `search_files`, `write_file`) enforce canonical path boundaries, reject symlinks and Windows NTFS junctions escaping the workspace, block Win32 trailing dot/space bypasses, and redact/deny sensitive files (`.env`, `.git/config`, SSH/TLS keys).
  - Shell execution defaults to `Off`. `AutoReview` uses a fail-closed static classifier that blocks shells, script blocks, chaining/redirection, UNC paths, environment expansion, and destructive commands.
  - Running a command that needs approval, switching to `Allow all`, and the first launch of each MCP server (and again whenever its command, arguments or environment change) are confirmed in a separate approval window. Only that window, holding a one-time secret it alone receives, can answer; a script in the main web view can call Tauri commands but cannot press the approval window's buttons or answer for it. The in-app card can only deny.
- **Offline Lock**: Blocks every request that leaves this PC, enforced in the Rust backend. Servers on the local network are blocked too unless "Allow LAN under offline lock" is turned on.
- **Strict Local Inference Launcher**:
  - Only allowlisted inference binaries (`llama-server`, `server`, `koboldcpp`) and `.gguf` models are permitted.
  - Bind host is strictly restricted to loopback (`127.0.0.1`, `localhost`, `::1`).
  - Child processes are bound to a Windows Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) to prevent orphaned servers and VRAM leaks.
- **WebView & Artifact Isolation**:
  - Strict Content Security Policy (`connect-src 'self'`, `base-uri 'none'`, `object-src 'none'`, `form-action 'none'`).
  - Markdown rendering blocks `javascript:`, `data:`, and external tracking images.
  - HTML/SVG Artifacts render inside `<iframe sandbox="allow-scripts">` (without `allow-same-origin`) with a strict `default-src 'none'` CSP.
- **Verified In-App Self-Updater**:
  - Update downloads strictly allowlist `github.com` / `githubusercontent.com` over HTTPS, verify SHA-256 digests against `SHA256SUMS.txt` (with optional compile-time Ed25519 signature verification via `SHA256SUMS.txt.sig` / `NOAHS_ARK_UPDATE_PUBKEY`; tag builds declare `# version: X.Y.Z` inside the signed `SHA256SUMS.txt` and the client rejects manifests whose declared version does not match the release tag, blocking downgrade/replay of older signed releases; signing runs only for `v*` tag builds, and `NOAHS_ARK_REQUIRE_UPDATE_SIGNATURE=1` opts a build into rejecting unsigned releases entirely), checkpoint & back up SQLite (`backups/`) before replacing `Noahs.exe`, and prevent Zip Slip / symlink overwrite attacks.

## Supported Versions

| Version | Supported |
| --- | --- |
| `3.3.x` | Yes |
| `< 3.3.0` | No |

## Reporting a Vulnerability

Please **do not** open a public GitHub Issue for security vulnerabilities.

Instead, report vulnerabilities privately via **GitHub Security Advisories** ("Security" tab -> "Report a vulnerability") with:

1. Affected version and OS.
2. Minimal reproduction steps or proof-of-concept.
3. Expected vs. actual security impact.
