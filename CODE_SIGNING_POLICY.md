# Code Signing Policy

## SignPath Foundation Open-Source Code Signing

Noah's Ark uses (or is configured for) free open-source Authenticode code signing for official Windows release binaries:

> **Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).**

*(Note: Unsigned releases published prior to SignPath Foundation enrollment completion do not carry an Authenticode signature; verify all downloads against the `SHA256SUMS.txt` attached to each GitHub Release.)*

## Project Team Roles

To satisfy trusted build and review separation requirements, project roles are defined as follows:

- **Authors / Committers**: [@YUMEMl](https://github.com/YUMEMl) — permitted to commit changes to the repository.
- **Reviewers**: [@YUMEMl](https://github.com/YUMEMl) — reviews Pull Requests, security patches, and release readiness.
- **Approvers**: [@YUMEMl](https://github.com/YUMEMl) — approves signing requests for tagged official releases in SignPath.

## Build & Release Integrity

- All signed release artifacts are built exclusively on **GitHub-hosted runners** (`windows-latest`) via [`.github/workflows/release.yml`](.github/workflows/release.yml) from versioned Git tags (`v*`).
- Every release workflow executes automated frontend tests (`bun test`), TypeScript/Vite build verification (`bun run build`), and Rust unit, E2E, security tests, and Clippy (`-D warnings`) across both `src-tauri` and `companion` before packaging.
- Unsigned binaries are uploaded through `actions/upload-artifact@v4` and submitted directly to SignPath via `signpath/github-action-submit-signing-request@v3` when `vars.SIGNPATH_ENABLED == 'true'`.

## Privacy Policy

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

- **No personal information, conversation history, API keys, or hardware/OS environment details are ever sent to the developer.**
- See [SECURITY.md](SECURITY.md) for the complete privacy guarantee and security architecture.
