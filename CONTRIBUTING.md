# Contributing to Noah's Ark

Thank you for your interest in contributing to Noah's Ark.

## Prerequisites

- **Rust** (stable toolchain with `clippy` and `rustfmt`)
- **Bun** (`>= 1.2`)
- **Windows**: WebView2 Runtime & Visual Studio Build Tools (MSVC)

## Local Development

```powershell
bun install
bun run tauri:dev
```

## Required Quality Gates

Before opening a Pull Request, ensure every gate passes cleanly:

```powershell
bun test
bun run build
Set-Location src-tauri
cargo test --no-fail-fast
cargo clippy --all-targets -- -D warnings
Set-Location ..\companion
cargo test --no-fail-fast
cargo clippy --all-targets -- -D warnings
```

## Design & Security Guidelines

- Keep all backend security invariants intact (fail-closed `AutoReview`, workspace sandbox, DPAPI secret masking, loopback-only launcher, strict CSP).
- Follow the quiet native UI design system: use CSS variables from `src/index.css`, avoid `animate-pulse` / `animate-bounce` / heavy drop shadows / gradients, and ensure light/dark/midnight theme parity.
- Never hardcode machine-specific paths or personal credentials.
- Add regression tests for every bug fix or new security boundary.
