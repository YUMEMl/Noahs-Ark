# Changelog

All notable changes to Noah's Ark are documented here.

## [Unreleased]

### Added
- **Website Blog (`blog/`, `pages.yml`)**: The website has a blog in Japanese and English. A Markdown file added to `blog/posts/` is built into a page when the site is deployed.

### Fixed
- **Wrong Calculation Warnings (`arithmeticCheck.ts`)**: A formula written with a dot as the multiplication sign (`2·3 + 1 = 7`), a range (`1〜3 + 2 = 3〜5`) or a tolerance (`5 ± 1 + 2 = 7 ± 1`) was checked from the middle and reported as a mistake. Such formulas are now skipped.

## [3.4.0] - 2026-12-24

### Added
- **Calculation Check Under Replies (`arithmeticCheck.ts`, `MessageBubble.tsx`)**: Small local models often write the right formula and then get the result wrong. The app now recomputes the equations in a finished reply and, when one does not add up, shows the right result below it. The reply itself is never changed. Formulas it cannot read in full (variables, powers, mixed units, code blocks) are skipped.

### Fixed
- **Cut-off Replies Reported as Complete (`stream/mod.rs`)**: When the model server dropped the connection after a tool call, or during the retry with thinking off, the partial reply was shown as finished. The finish reason of the earlier request was still set, which hid the disconnect. It is now cleared for each request, so the connection error is shown and the partial text is kept.
- **Blank Replies When a Model Only Thinks (`stream/mod.rs`, `MessageBubble.tsx`, `CompareView.tsx`)**: A local model could finish after its thinking without writing an answer, which left a blank reply. The app now retries that step once with thinking off. If there is still no answer, the thinking stays open and the reply says there is no answer text. Cloud APIs are never retried automatically.

### Changed
- **Timestamps Use `jiff` Instead of `chrono`**: `chrono` is marked unmaintained (RUSTSEC-2026-0543). Timestamps are now read and written by a small `rfc3339` module on top of `jiff`. Saved chats, sessions and settings keep exactly the same timestamp text, so existing data is read and written back byte for byte. The advisory exception is removed from `deny.toml`.
- **Dependency Updates**: `lucide-react` 1.94, `@types/react` 19.3.4, `actions/upload-pages-artifact` v5.0.1 and the SignPath signing action v3.3 (both pinned by commit SHA).

## [3.3.2] - 2026-12-22

### Fixed
- **Dedicated `mmproj` Selection Priority (`server.rs`, `settingsUtils.ts`, `chatStore.ts`)**:
  - Auto-detection and model hot-swapping now rank compatible `mmproj` files by exact model-stem match (for example, `Noahs-Ark-9B-mmproj-F16.gguf` for `Noahs-Ark-9B`) and same parent folder ahead of raw file size, preventing larger parent-family projectors (such as `mmproj-Qwen3.5-9B-BF16.gguf`) in other folders from overriding a model's dedicated projector.
- **Causal VLM Multimodal Part Ordering and User-Turn Image Retention (`stream/payload.rs`)**:
  - Placed `image_url` parts before `text` parts in outbound multimodal messages so causal decoder-only VLMs (`Noahs-Ark-9B`, `Qwen-VL`, `MiMo-VL`, `Gemma-3`) allow every prompt token to attend directly to preceding visual patches.
  - Counted the image-retention window in normalized user turns (`4` recent user turns, up to `2` image-bearing turns) instead of raw messages, keeping uploaded images visible across consecutive follow-up questions while still shedding stale images in long chats.

## [3.3.1] - 2026-12-17

### Changed
- **Approvals Open Right Above the Message Box (`native_confirm.rs`, `src/approval/`)**:
  - The Windows Task Dialog is replaced by a small approval window of the app's own. It opens just above the message box, as wide as it, and follows the main window when it moves. It shows the command and two chips, Allow & Run (Ctrl+Enter) and Deny (Esc). It plays no sound.
  - The window is compact and neutral (no warning colours). High-risk commands get a one-line note and an Allow & Run chip with no shortcut: they need a click. Plain Enter never answers.
  - Only the approval window can answer: Rust checks that the answer comes from that window's own webview and carries the one-time secret only that window received. The main page still cannot approve; it only reports where the message box is, and the window is always kept inside the main window.
  - The agent's in-chat approval card is gone: the window takes its place. The window closes when the request ends some other way (timed out, generation stopped).
  - Buttons stay inert for a moment after the window appears, so a keystroke meant for the main window cannot approve. Unanswered approvals count as no after 5 minutes.
  - Dropped the direct `windows` crate dependency that the Task Dialog needed.
- **"Allow all" Is Confirmed Once**: The permission menu and the Agent settings no longer ask for a second click before switching to "Allow all"; the approval window is the one confirmation.

### Fixed
- **Long-Chat Repetition, Stale Vision Payloads, and Image-Only Language Drift (`stream/payload.rs`, `config/presets.rs`, `config/mod.rs`)**:
  - Widened the local `repeat_last_n` window to 512 tokens whenever `repeat_penalty` is active without an explicit window, and enabled light DRY anti-repetition (`dry_multiplier: 0.5`, `dry_allowed_length: 3`) in `AppConfig::default()` and the Balanced preset to prevent verbatim cross-turn copy loops in long chats.
  - Capped outbound base64 image resending to the most recent 2 image-bearing turns within the last 4 messages (replacing older images in the API payload with a short text placeholder while keeping stored chat history and UI previews unchanged).
  - Added a UI-language fallback prompt when sending images without text so image-only messages no longer drift to English when the UI is in Japanese.
  - Normalized outbound chat history by dropping empty assistant turns and merging consecutive same-role turns (such as `user` → `user` after an interrupted request) before sending to strict chat templates.

## [3.3.0] - 2026-12-17

### Security
- **Approvals Happen in a Windows Dialog (`native_confirm.rs`, `commands.rs`, `stream/mod.rs`)**:
  - Running a command that needs approval (from a code block or the agent), switching to "Allow all", and the first launch of each MCP server are now confirmed in a native Windows dialog. A script in the web view can call app commands but cannot press that dialog's buttons. The in-app approval card shows what is being asked and can only deny.
  - MCP launches are remembered by a fingerprint of the command, arguments and environment, so changing any of them asks again.
  - The dialog is calm for ordinary commands (no icon, no sound) and shows the warning icon only for commands judged high-risk. For high-risk commands and "Allow all", Enter means Cancel.
- **Offline Lock Also Covers the Local Network (`config/endpoints.rs`)**:
  - Offline Lock now blocks servers on other devices in your network as well as the internet. A new setting, "Allow LAN under offline lock", lets them through. If your current endpoint or a profile already points to a LAN server, that setting is turned on during the update so nothing stops working.
  - Every check that decides whether a request may leave this PC now goes through one function.
- **API Keys Are Never Saved in Plain Text (`secret.rs`)**:
  - If Windows can't encrypt a key, saving fails with a message instead of falling back to plain text. A saved key that can't be decrypted (for example after a Windows account change) is kept as it is, never sent, and the connection check says to enter it again.
- **Release Pipeline (`.github/workflows/`, `deny.toml`)**:
  - Releases are built in a job with read-only access and no secrets. A second job gets the signing key and publishes; it builds the signing tool itself rather than using the first job's output.
  - Release files carry GitHub build provenance (`gh attestation verify`).
  - cargo-deny checks licenses, RustSec advisories and crate sources for both Rust workspaces on every push.
  - Builds from this version on refuse updates that are not signed.

### Changed
- **Undo Changes Only What It Says (`lib/undo.ts`)**:
  - Undo for deleting an MCP server or a profile puts back just that item, and keeps changes you made in the meantime. Undo for resetting parameters goes back to the chat it came from. Undo for a response style only applies while the style is still the one it set.
  - `/clear` asks before clearing, like "Clear messages" in the menu.
- **Esc Closes One Thing at a Time (`lib/overlayStack.ts`)**:
  - Menus, the image viewer, the right-click menu, Quick Ask, the command palette and an armed delete button share one stack. Esc and outside clicks go to the topmost one only, so Esc in a right-click menu over an image closes just the menu.
  - The message box opens one menu at a time and closes it when you send or a reply starts.
- **Voice Input Falls Back to Windows Dictation (`InputBar.tsx`)**:
  - When speech recognition isn't available in the app, the mic button explains how to use Win+H instead, and remembers it.
- **Wording and Layout**:
  - The inspector and its tabs use the same names everywhere. Sidebar titles line up whether or not a chat has a pin or temporary icon.

### Fixed
- **Yanked Dependency (`Cargo.lock`)**:
  - pin-project-lite moved from the yanked 0.2.18 to 0.2.19.

## [3.2.13] - 2026-12-17

### Security
- **Signed Updates (`release.yml`, `updater.rs`)**:
  - This is the first release built with the Ed25519 update-signing key. `SHA256SUMS.txt` is signed, the signature is published as `SHA256SUMS.txt.sig`, and the public key is built into the app, so later updates are checked against the signature as well as the SHA-256 sums. v3.2.12 and earlier keep updating as before.
- **One TLS Stack (`Cargo.toml`)**:
  - HTTP now goes through reqwest 0.13 only, which uses rustls with Windows certificate verification (so certificates installed by your organization or security software are still trusted). The second reqwest, native-tls and OpenSSL are gone from the build.
- **Release Pipeline (`.github/`)**:
  - Actions were updated to their Node 24 releases and re-pinned to full commit SHAs. Dependabot keeps major version bumps out of grouped updates, and `windows-core` stays on the version WebView2 needs.

### Changed
- **Dependencies (`Cargo.toml`, `package.json`)**:
  - rusqlite 0.44 with SQLite 3.55.0, lucide-react 1.91, tauri-build 2.8, tauri-plugin-dialog 2.9 and other minor updates. Existing chat history opens unchanged and the icons look the same.

### Fixed
- **Web Search and Voice Companion Build With reqwest 0.13 (`Cargo.toml`)**:
  - The `form` and `query` features that the web search tool and the voice companion use are now enabled explicitly.

## [3.2.12] - 2026-12-17

### Security
- **Saved API Keys Stay With Their Endpoint (`config/mod.rs`, `commands.rs`)**:
  - A masked key (the active key or a profile's key) is restored only when the target URL has the same origin as the endpoint it was saved with; `set_api_key` and `update_profiles` no longer restore a saved key onto a different host. Switching and cloning profiles work as before.
- **WebView2 Permissions Fail Closed (`native_webview.rs`)**:
  - The new-window and permission handlers are registered before the cosmetic settings, so a failing setting can no longer leave them out.
  - Anything that is not the app's own page is denied every permission. The app page may read the clipboard, keeps the normal microphone prompt for voice input, and is denied camera, location, notifications and the rest; an unreadable request is denied.
- **Offline Lock Covers MCP and Browser Links (`commands.rs`, `config/endpoints.rs`)**:
  - While Offline Lock is on, MCP servers are not started and links (including middle-click) are not opened in the browser; the reason is shown in a toast. The setting's description now says that servers on this PC and the local network still work.
- **Artifact Preview CSP Is Always First (`artifactHtml.ts`, `ArtifactPreview.tsx`)**:
  - The strict CSP is placed at the top of the preview document instead of being spliced in at the first `<head` match, which could land inside a comment or attribute and broke `<head lang="en">`.
- **Session Import Limits (`exportMarkdown.ts`, `SessionsTab.tsx`, `state/sessions.rs`)**:
  - Files over 64 MiB are not read, messages are capped at 5,000, long reasoning text is cut like message text, and unreadable or future timestamps become the current time so an imported chat cannot pin itself to the top of the list.
- **Release Pipeline (`.github/workflows/`, `.github/dependabot.yml`)**:
  - Every action is pinned to a full commit SHA, `cargo` runs with `--locked`, Bun is pinned, release tags must point to a commit on `main`, and Dependabot checks actions and dependencies weekly.

### Fixed
- **Delete Needs Two Deliberate Clicks (`ConfirmButton.tsx`, `confirm.ts`)**:
  - A double-click no longer confirms a two-step delete; the second click counts only after 400 ms.
- **New Chats From an Old Branch Sort as New (`config/models.rs`)**:
  - A chat created with "branch into a new chat" appears under Today instead of the date of the messages it copied.
- **Context Menu (`NativeContextMenu.tsx`, `contextMenu.ts`)**:
  - `Enter` with no item selected closes the menu instead of sending the message, the menu no longer closes while a reply is streaming, sidebar rows show only their own menu, and Paste goes only into the field the menu was opened on.
- **Honest Feedback (`InputBar.tsx`, `Sidebar.tsx`, `server.rs`)**:
  - `/auto`, `/preset:` and the RAG shortcut no longer report success after a failed save, and the restart notice also appears when the llama-server executable changes or only the router was started by the app.
- **Saving Images (`commands.rs`)**:
  - Size is checked before the image is copied, and the file is written to a temporary file and renamed so a failed save cannot truncate an existing file.
- **Checksums File (`release.yml`)**:
  - `SHA256SUMS.txt` lists the installer under its published name, so `sha256sum -c` works for all files.

## [3.2.11] - 2026-12-17

### Added
- **Restart Notice for Server Settings (`server.rs`, `commands.rs`, `LocalServerSection.tsx`)**:
  - The server manager remembers the arguments it launched the main and router `llama-server` with; the new `get_server_restart_pending` command compares them with what the saved settings would produce, so **Settings → Local server** shows "Changes aren't applied yet" with a **Restart** button only when a restart would change something (never for attached external servers).
- **Image Copy / Save (`NativeContextMenu.tsx`, `commands.rs`)**:
  - Right-clicking an image offers **Copy image** and **Save image as…**. Saving goes through the new `save_image_file` command: the page sends PNG bytes only, Rust shows the native Save dialog, checks the PNG signature, caps the size at 64 MiB and sanitizes the suggested name.
- **Copy as Markdown (`MessageBubble.tsx`, `NativeContextMenu.tsx`)**:
  - Right-clicking a message copies it as Markdown: your text as typed, or the answer without its thinking.
- **Chat Row Menu (`Sidebar.tsx`)**:
  - Each chat has one **…** button, also opened by right-click, with **Pin / Rename / Archive / Delete**; delete is a two-step button inside the menu.
- **Models Page on the Website (`site/models/`)**:
  - A dedicated page for Noah's Ark 9B v4 and Router 126M; the landing page is about the app, and the site gains a light / dark toggle that follows the OS until you pick one.

### Changed & Improved
- **Settings Reorganized (`SettingsModal.tsx`, `settingsNav.ts`, `settings/`)**:
  - Three groups (App / Assistant / Models), with **Local server** as its own page; advanced server flags, logs and external-tool commands are folded away, and **Models** leads with recommended models, then Hugging Face search, fit check and runtime.
  - "Context length" now means the server's `-c` only; the per-chat limit is "Max history sent to the model".
- **Errors and Confirmations (`chatStore.ts`, `ConfirmButton.tsx`, `i18n.rs`)**:
  - Failed saves, renames, deletes and imports show a toast that says what failed and why, and "Saved" appears only after a save succeeds; Rust errors follow the UI language.
  - Deletes use a two-step in-app button instead of a dialog; archive, profile / preset removal and parameter reset offer **Undo**; **Allow all** commands needs a second click with a warning.
- **Calmer Chat Screen (`MessageBubble.tsx`, `ChatView.tsx`, `InputBar.tsx`)**:
  - The Auto-Router line is one sentence ("Routed to main"), a reply that only thought shows a single "Thought for 3.2s" line, activity cards drop the "Complete" badge and character count, and speed shows as a small "tok/s" on hover with details in the tooltip.
  - The offline state is one card with a primary and secondary action; empty-chat prompt chips say they apply to all chats and offer **Undo**.
- **Theme-Aware Colors (`index.css`, `tailwind.config.js`)**:
  - Status colors come from `--danger` / `--success` / `--warning` per theme, and Tailwind `dark:` variants follow the app theme instead of the OS, so the light theme no longer shows dark hover colors on a dark-mode PC.
- **Inspector, Quick Ask and Model Menu (`RightDrawer.tsx`, `QuickAskModal.tsx`, `ModelProfileUsagePicker.tsx`)**:
  - Inspector tabs are text-only so all five labels fit; its **Server** tab is read-only with "Change in Settings".
  - Quick Ask uses a **Temporary / Current chat** toggle, and the model menu no longer repeats the Local / Cloud pill on every row.
- **Plainer Copy (`src/`, `hub.rs`)**:
  - One name per feature and per connection state (Connected / Not connected / Checking), sentence case, a single ellipsis character, and recommended-model descriptions that say who each file is for.
- **Smoother Panels and Search (`App.tsx`, `ModelHubPanel.tsx`, `CommandPalette.tsx`)**:
  - Resizing the sidebar or Inspector no longer re-renders the chat on every pointer move; Hugging Face search shows **Check Fit** results under each file; the command palette keeps the keyboard selection in view.

### Fixed
- **Esc Handling (`InputBar.tsx`, overlays)**:
  - Menus and dialogs mark `Esc` as handled so it no longer also stops generation, and `Esc` on the slash-command menu keeps the typed text.
- **Code Cleanup (`index.css`, `App.tsx`, `ModelHubPanel.tsx`, `RightDrawer.tsx`)**:
  - Removed unused styles and exports, CSS rules that cancelled component classes, and duplicated window controls, folder pickers, download progress bars and permission lists; the Inspector reads server settings directly instead of briefly showing defaults.

## [3.2.10] - 2026-12-17

### Changed & Improved
- **Native Window Behaviour Instead of a Browser Tab (`native_webview.rs`, `NativeContextMenu.tsx`, `contextMenu.ts`, `index.css`)**:
  - Turned off WebView2 browser accelerator keys at startup, so `Ctrl+R` / `F5` no longer reload the app (and drop the draft), `Ctrl+P` no longer prints and `Ctrl+F` no longer opens find-in-page; editing keys (`Ctrl+C` / `Ctrl+V` / `Ctrl+Z` / `Ctrl+A`) and the app's own shortcuts keep working.
  - Replaced the browser right-click menu (Back, Reload, Save as, Print, "Copy link to highlight") with the app's own menu: **Cut / Copy / Paste / Select all** in text fields (never copying from password fields or pasting into read-only ones), **Copy** for selected text, **Open in browser / Copy link** for links, and nothing on blank areas; arrow keys, `Enter`, `Esc`, the Menu key and `Shift+F10` are supported.
  - Disabled WebView2 autofill suggestions and password saving, and blocked bare browser pop-up windows from middle-click or `window.open`; user-initiated `http(s)` links open in the default browser instead.
  - Granted clipboard read to the app page only (denied to sandboxed artifact previews), so **Paste** and Quick Ask's clipboard actions work without a browser permission prompt.
  - Images and links can no longer be dragged out of the window, and window chrome (buttons, sidebar, titlebar, Inspector tabs) is no longer selectable text.
- **Website Mockups Match the Real App (`site/`)**:
  - Rebuilt the app mockups in the real light theme with the real titlebar, sidebar icons, composer (model, permission icon, Agent / Web pills), welcome line and built-in prompt presets, and remade the Inspector mockup as the actual **Server** tab; its copy no longer mentions settings that live elsewhere.

### Fixed
- **GitHub Pages Deploy (`.github/workflows/pages.yml`)**:
  - Split the upload and deploy steps into separate `build` and `deploy` jobs, fixing intermittent "No artifacts named github-pages" deploy failures.

## [3.2.9] - 2026-12-17

### Changed & Improved
- **Compact Monospace Tool-Call Rows & Standalone File Diff Blocks (`MessageBubble.tsx`, `index.css`)**:
  - Highlighted completed Activity headers in `--activity-success` green and redesigned **Tool calls** as compact 1-line monospace rows (`✓`/`✗`, tool name, and extracted argument summary covering `path`, `subdir`, `query`, `command`, `focus`, `steps`, and `url` with `formatCommandForApproval` anti-spoof escaping) whose raw results expand on click.
  - Separated `write_file` unified diffs into standalone code-styled diff blocks beneath the Activity card with clean headers (`path` + 1-click **Revert** / **Reverted**) and stripped `--- a/` / `+++ b/` headers.
- **Refined WCAG AA Command Approval Card (`ChatView.tsx`, `index.css`)**:
  - Widened padding, typography, and action buttons on the agent command approval card, using `#2563eb` (`5.2:1` contrast) for white button text under dark Blue/Indigo themes while retaining multi-line count warnings and `⟦U+XXXX⟧` hidden-character visualization.

### Added
- **Official GitHub Pages Website (`site/`, `.github/workflows/pages.yml`, `README.md`, `README.ja.md`)**:
  - Published bilingual EN/JA landing (`site/index.html`) and editorial app showcase (`site/app/index.html`) pages with strict zero-inline CSP, subpath-safe relative routing, and live GitHub Releases asset hydration.

## [3.2.8] - 2026-12-16

### Security
- **AutoReview Shell Comma-Array, Non-ASCII Separator & Build-Manifest Write Hardening (`shell.rs`, `tools/security.rs`)**:
  - Blocked PowerShell comma-array expressions (`cat README.md,.env`, `ls x,.git`) from auto-execution and inspected every comma-delimited sub-argument inside `has_out_of_workspace_or_secret_arg`, while preserving strictly validated `nvidia-smi --query-*` CSV field queries.
  - Added `U+180E` (Mongolian Vowel Separator), invisible fillers, and non-ASCII Unicode whitespace checks (`contains_non_ascii_whitespace`) so parser differentials between Rust and PowerShell always require approval or block as `HighRisk`.
  - Protected `package.json`, `Cargo.toml`, `pyproject.toml`, `setup.py`, `conftest.py`, `Makefile`, `justfile`, `.gitattributes`, `.envrc`, `tsconfig.json`, `vite.config.*`, `.husky/`, `.githooks/`, and script extensions (`.ps1`, `.psm1`, `.psd1`, `.bat`, `.cmd`, `.vbs`, `.wsf`, `.hta`, `.sh`) against automated `write_file` changes under `AutoReview`.
- **API Key Cross-Origin & Cleartext HTTP Leak Prevention (`config/endpoints.rs`, `config/mod.rs`, `commands.rs`, `stream/`, `chatStore.ts`, `ConnectionTab.tsx`)**:
  - Added `AppConfig::apply_normalized_api_url` to automatically clear `api_key` whenever `set_api_url` changes `scheme://host[:port]` origin, and updated `applyProfile` / `ConnectionTab` to apply URL before resolving profile keys atomically.
  - Added `should_attach_bearer_auth` across all 5 HTTP request call sites so `Authorization: Bearer` is never transmitted over remote plaintext `http://` connections.
- **Fail-Closed Runtime SHA-256, O(N) PDF Hex Scanning, Voice Sidecar & CI Hardening (`runtime_hub.rs`, `rag.rs`, `companion/noahs-ark-voice`, `.github/workflows/release.yml`)**:
  - Rejected `llama.cpp` runtime archives lacking SHA-256 `digest` metadata (`[SECURITY_BLOCKED]`), eliminated quadratic `O(N²)` rescans on unclosed `<` bytes in `extract_pdf_text`, and removed non-tag `SIGNING_KEY` exposure and `${{ github.ref_name }}` script interpolation in `release.yml`.
  - Added loopback `Host` header verification, strict Tauri/loopback `Origin` allowlisting, and mandatory `Content-Type: application/json` (`415`) checks to `noahs-ark-voice`.
- **Anti-Hiding Command Approval & Code-Block Run Confirmation (`ChatView.tsx`, `MessageBubble.tsx`, `commandDisplay.ts`)**:
  - Expanded agent command approval cards with multi-line line-count badges, visible `⟦U+XXXX⟧` escaping for hidden/control/non-ASCII-space characters, and full unfolded wrapped command previews inside code-block Run confirmation banners.

## [3.2.7] - 2026-12-16

### Added
- **First-Launch Display Language Selection Screen (`LanguageSetupScreen.tsx`, `App.tsx`, `GeneralTab.tsx`, `config/presets.rs`, `state/mod.rs`)**:
  - Added a dedicated first-run **日本語 / English** language selection screen shown once after fresh installation (`language_configured = false` when no prior `app_config` or sessions exist in SQLite), pre-selecting the user's OS locale (`navigator.languages`), supporting `←` / `→` / `Enter` keyboard confirmation and double-click, preserving frameless window drag/minimize/maximize/close controls, and automatically syncing built-in System Prompt presets.
  - Preserved zero-interruption upgrades for existing installations via `#[serde(default = "default_true")]` on `UiPreferences.language_configured`.

### Security & Fixed
- **AutoReview Quoted-Flag & Mid-Word Quote Bypass Closure (`shell.rs`)**:
  - Hardened `classify_command_risk_with_extra` and `has_out_of_workspace_or_secret_arg` against PowerShell single/double/mid-word quote stripping (`rg '--pre=python'`, `rg --p're'=python`, `cat .e'n'v`, `get-process '-ComputerName'`), Unicode smart quotes and parameter dashes, `rg -iz` zip-filter clusters, and bare `.git` targets.
- **Inspector Companion Config Preservation (`RightDrawer.tsx`)**:
  - Gated `applyDownloadedModelToServerConfig` in `RightDrawer` so editing Port/Context/Binary, toggling Flash Attention, or clicking **Start** never resets custom `withVision` or cross-size `specMode` draft models when `modelPath` has not changed.

## [3.2.6] - 2026-12-16

### Added
- **Click-to-Zoom Full-Window Image Lightbox (`ImageLightbox.tsx`, `InputBar.tsx`, `MessageBubble.tsx`)**:
  - Added keyboard-accessible click-to-zoom inspection across composer image attachments, user message attachments, and assistant Markdown images with `←` / `→` multi-image cycling, localized JA/EN `aria-label` attributes, focus restoration, and capture-phase `Esc` closing that never aborts active response streaming.
- **Unified Hairline Right Inspector & Zero-Flash Lazy Panels (`RightDrawer.tsx`, `LazyFallbacks.tsx`, `App.tsx`, `Toast.tsx`, `index.css`)**:
  - Replaced nested card boxes across all 5 right-inspector tabs (`Sampling`, `RAG`, `Memory`, `Server`, `Changes`) with clean hairline rows (`.insp-*`), collapsible server logs, and `canConnectToServer` deduplication.
  - Added `requestIdleCallback` background preloading and frame-accurate static Suspense skeletons (`SettingsFallback`, `DrawerFallback`), restored a true WCAG AA `#3b82f6` dark Blue accent palette, and added `toastIn` entry animation.

### Fixed
- **Inspector Number Clipping, Accordion Popover Overflow & Main GGUF Filtering (`RightDrawer.tsx`, `settingsUtils.ts`, `index.css`)**:
  - Hid WebView2 native `<input type="number">` spin buttons and widened `.insp-value-input` to `5.5rem` so 6-digit context lengths (`131072` / `262144`) never clip on hover or focus, and reset `animation-delay: 0ms` under `prefers-reduced-motion: reduce` for instant accordion popover overflow release.
  - Filtered auxiliary GGUF weights (`mmproj`, `DFlash`, `Router-126M`, `draft`) out of the Inspector's main GGUF picker via shared `isRunnableMainGgufName` and routed Inspector model changes through `applyDownloadedModelToServerConfig` so incompatible `withVision` / `specMode` flags automatically turn off.

## [3.2.5] - 2026-12-16

### Security
- **Downgrade-Proof Update Manifests & Strict CI Signing Isolation (`updater.rs`, `.github/workflows/release.yml`, `SECURITY.md`)**:
  - Added `# version: X.Y.Z` version binding inside `SHA256SUMS.txt` on `refs/tags/v*` builds (ignored as comments by older clients for backward compatibility) and rejected signed manifests missing or mismatching the release tag version.
  - Restricted `NOAHS_ARK_UPDATE_SIGNING_KEY` exposure exclusively to `refs/tags/v*` tag builds, enforced tag-vs-`tauri.conf.json` version parity, eliminated script expression interpolation (`$env:GITHUB_REF_NAME`), failed CI on half-configured key pairs, and added opt-in `NOAHS_ARK_REQUIRE_UPDATE_SIGNATURE=1`.
- **AutoReview Wildcard, `rg`, & NTLM Parameter Hardening (`shell.rs`)**:
  - Required user approval for wildcard arguments (`*`, `?`, `[`, `]`) on filesystem read cmdlets (`cat .env*`, `Get-Content .en[v]`), parameter flags on `Get-Process` (`-ComputerName` NTLM leak prevention), out-of-workspace arguments on `safe_no_path_cmd`, and ripgrep visibility/file flags (`--hidden`, `-u`, `--no-ignore*`, `-L`, `-f`/`--file`, unsafe `-g`/`--glob`/`--iglob` patterns, and wildcard positional path targets).
- **Offline Mode Auto-Router Isolation (`state/config_ops.rs`, `state/turns.rs`, `commands.rs`)**:
  - Prevented non-local Auto-Router endpoints from receiving prompt text or connection tests while Offline Mode is enabled via non-destructive `effective_router_config()`.

### Fixed
- **Zero-Data-Loss Updater Failure Recovery & Portable EXE Rollback (`commands.rs`, `updater.rs`, `state/mod.rs`)**:
  - Reopened SQLite (with 3x retry and full config/session flush) and rolled back swapped Portable `Noahs.exe` from `.old` whenever launching the installer or relaunching the updated binary fails after `prepare_for_update_exit`, returning localized bilingual recovery diagnostics.
- **GGUF Header & Family-Aware `mmproj` / Draft Matching (`gguf.rs`, `server.rs`, `settingsUtils.ts`, `chatStore.ts`)**:
  - Checked GGUF header metadata (`general.architecture`, `embedding_length == clip.vision.projection_dim`, `clip.projector_type`) and normalized model family stems so multiple GGUFs downloaded into flat `%APPDATA%\...\models` directories never cross-attach an incompatible `mmproj` or `DFlash` draft model, while preserving dedicated LM Studio repo subfolder discovery.
- **Non-UTF-8 (CP932) Log Pipe Drain & Verified External Server Attach (`server.rs`)**:
  - Replaced UTF-8-strict `BufReader::lines()` with bounded 8 KB raw-byte line framing + `String::from_utf8_lossy` so Shift-JIS/CP932 Windows paths in `llama-server` logs never halt pipe draining or stall the server.
  - Verified `/health` JSON (`{"status":"ok"}`) and `/props` (`model_path` and `modalities.vision`) before attaching to an external `llama-server`.
- **Frontend Concurrency & Streaming Guards (`RuntimeTab.tsx`, `ModelProfileUsagePicker.tsx`, `chatStore.ts`)**:
  - Synced `RuntimeTab` Model Hub auto-apply through a ref-backed pure reducer so concurrent downloads never clobber each other, disabled GGUF hot-swapping during active response streaming, and bound `enableVisionAndRetry` to its originating session ID without regenerating if the 90s readiness wait times out.

## [3.2.4] - 2026-12-16

### Fixed
- **Complete English Localization for Rust Activity Cards, Prompts & Web Search (`stream/filters.rs`, `stream/mod.rs`, `tools/mod.rs`, `tools/web.rs`, `config/presets.rs`, `state/turns.rs`, `TaskProgressCard.tsx`)**:
  - Localized all Rust-generated `TaskProgress` / `PlanStep` labels (`Completed (N/N steps)`, `Web search: ...`, `Searching the web...`, `Generate response`, `Analyze & plan approach`, `Retrieved N local RAG sources`, workspace tool summaries) according to `config.ui.language`, plus dynamic display-time translation for historical messages saved in SQLite.
  - Automatically synchronized built-in Japanese/English System Prompt presets across UI language switches and passed region-neutral `kl=wt-wt` on non-CJK DuckDuckGo searches so English prompts are not steered into Japanese by geo-located Japanese search snippets.
- **External Browser Launch on Markdown Link Clicks (`commands.rs`, `MessageBubble.tsx`, `GeneralTab.tsx`)**:
  - Added a strict scheme-validated `open_external_url` Tauri command (`http://` and `https://` only via `reqwest::Url::parse` + Win32 `ShellExecuteW`, blocking `file:`, `javascript:`, `ms-msdt:`, and shell metacharacters) so clicking links in assistant responses opens the OS default web browser instead of silently copying to clipboard.
- **Out-of-the-Box Vision (`mmproj`) Auto-Enable & 1-Click Recovery (`server.rs`, `chatStore.ts`, `ChatView.tsx`)**:
  - Enabled `with_vision: true` (with 0-VRAM `router_cpu_only: true` when paired with the 126M router) automatically in `detect_three_tier_preset()` whenever a compatible `mmproj` GGUF is present on disk.
  - Added dedicated Vision error detection in `ChatView` with a 1-click **Enable Vision & Retry** button (automatically stopping the text-only `llama-server`, restarting with `--mmproj`, and regenerating the saved image turn) and hid the redundant **Start server** button when the server is already running.
  - Stopped the active managed `llama-server` cleanly before hot-swapping local GGUFs so switching models while running never triggers a duplicate-server guard.

## [3.2.3] - 2026-12-16

### Added
- **In-App Self-Updater with Ed25519 Signature Verification & Anti-Reset Database Backup (`updater.rs`, `db.rs`, `GeneralTab.tsx`, `noahs-ark-cli`, `.github/workflows/release.yml`)**:
  - Added **Check for Updates / Update & Restart** directly inside **Settings → General → About → Version**, supporting both NSIS Setup and Portable ZIP installations with live progress tracking.
  - Enforced strict SHA-256 verification against `SHA256SUMS.txt` plus offline Ed25519 detached signature verification (`SHA256SUMS.txt.sig` via `ring::signature::ED25519`, paired with `noahs-ark-cli release-keygen` / `release-sign` and CI workflow support).
  - Hardened SQLite persistence across restarts and updates: `busy_timeout(5s)` + 5x open retry, key-by-key resilient config fallback, `PRAGMA wal_checkpoint(TRUNCATE)`, 3-generation `backups/` snapshots, automatic corruption recovery (`try_restore_latest_backup`), and explicit DB handle drop prior to executable replacement.
- **Main Executable Renamed to `Noahs.exe` (`src-tauri/Cargo.toml`, `tauri.conf.json`, `updater.rs`, `start-3tier.ps1`, `create-desktop-shortcut.ps1`)**:
  - Renamed the Windows main binary from `llm-desktop.exe` to **`Noahs.exe`** while retaining full backward compatibility for existing `%APPDATA%\io.github.yumeml.noahs-ark` databases and legacy portable updater archives.
- **1-Click Local GGUF Hot-Swap in Composer Picker (`ModelProfileUsagePicker.tsx`, `chatStore.ts`)**:
  - Added a **Local GGUF Hot-Swap** section directly inside the chat composer's model picker so scanned local `.gguf` models can be switched and restarted in 1 click, automatically syncing `modelAlias` and guarding incompatible `mmproj` / draft-model flags across different model families.
- **Hugging Face Arbitrary GGUF Search & Direct Install (`hub.rs`, `commands.rs`, `ModelHubPanel.tsx`, `RuntimeTab.tsx`)**:
  - Added built-in Hugging Face GGUF repository search (`/api/models?filter=gguf`) inside Model Hub with multi-shard/path-traversal filtering, role auto-detection (`main` / `vision` / `draft` / `router`), 1-click remote HTTP-Range VRAM Fit inspection, and 4-worker parallel resumable download + auto-apply.
- **Native Win32 Screen Capture for Vision (`capture.rs`, `commands.rs`, `PlusActionMenu.tsx`, `InputBar.tsx`, `QuickAskModal.tsx`)**:
  - Added zero-dependency Win32 GDI cursor-monitor screen capture (`BitBlt` + `png` encoder → `data:image/png;base64,...`) accessible from the composer `+` menu, `/capture` slash command, and `Alt+Shift+Space` Quick Ask modal.
- **In-Conversation `Ctrl+F` Search & `/` Saved Prompt Template Insertion (`ChatView.tsx`, `InputBar.tsx`)**:
  - Added a `Ctrl+F` floating search bar in `ChatView` matching across message bodies, reasoning blocks, and tool call outputs with `1/N` match navigation (`Enter` / `Shift+Enter` / `Esc`), plus `/tpl:<name>`, `/summarize`, `/translate`, and `/review` slash commands that insert prompt templates directly into the chat composer.
- **RAG Per-Collection & Per-Document Filtering (`config/presets.rs`, `state/config_ops.rs`, `RightDrawer.tsx`)**:
  - Added `RagConfig.disabled_sources` and grouped RAG indexed files by parent folder collection in the right inspector with 1-click folder switches and individual file checkboxes so workspaces can be toggled without deleting indexed chunks.
- **Direct Numeric Input for Temperature & Top-P (`SamplingNumberInput.tsx`, `ParamsTab.tsx`, `RightDrawer.tsx`)**:
  - Replaced read-only numeric labels on `Temperature` and `Top-P` sliders with direct keyboard decimal inputs (`Enter`/blur commit, `Escape` revert, `[0.00, 2.00]` / `[0.01, 1.00]` clamping).

### Fixed
- **Automatic `Model Alias` Sync & Smart GGUF Discovery (`settingsUtils.ts`, `LocalServerSection.tsx`, `RightDrawer.tsx`, `RuntimeTab.tsx`, `server.rs`, `chatStore.ts`)**:
  - Synchronized `Model Alias` whenever `Main GGUF Model Path` changes (unless customized to a non-filename alias), persisted file-dialog selections immediately in `RightDrawer`, included the Built-in Model Hub `%APPDATA%\...\models` directory in default GGUF scans, excluded `dflash`/`draft` GGUFs from main model auto-detection while prioritizing `Noahs-Ark-9B`, and auto-synced stale local session model IDs on `/v1/models` refresh.
- **English Localization of Built-in Presets (`presetLocalization.ts`, `tests/i18n.test.ts`)**:
  - Localized all built-in System Prompt chips/presets and Parameter presets dynamically when UI Language is set to English without breaking active-preset matching or user-edited custom presets.
- **Trailing SSE Coalescer Flush & Inspector/Light-Theme Polish (`stream/mod.rs`, `RightDrawer.tsx`, `LocalServerSection.tsx`, `MessageBubble.tsx`, `CompareView.tsx`, `Sidebar.tsx`, `ArtifactPreview.tsx`)**:
  - Added a background 32ms timer flush task (`AbortOnDrop`) so trailing token deltas before long pauses never stall in the coalescer buffer, masked sensitive flags in `RightDrawer` server logs, enabled stopping `llama-server` during the `"starting"` phase, fixed `Port` / `Context (-c)` backspace-snap input traps, and improved Light-theme text contrast.

## [3.2.2] - 2026-12-16

### Performance
- **High-Throughput Streaming & Memory Optimization (`stream/mod.rs`, `MessageBubble.tsx`, `ChatView.tsx`, `state/compaction.rs`, `RightDrawer.tsx`)**:
  - Added `StreamEventCoalescer` (`32ms` / `512B` batching with `0ms` TTFT first-token passthrough and strict flush ordering) to cut IPC/Zustand churn by ~3–4x during 100+ tok/s speculative decoding.
  - Wrapped `MessageBubble` in `React.memo`, memoized `splitThinkBlocks`, stabilized all 6 message callbacks in `ChatView` with `useCallback`, and switched streaming auto-scroll to `requestAnimationFrame` snap scrolling so finalized messages stop re-rendering on every token.
  - Bounded in-memory `AppState.checkpoints` to the newest 100 entries (matching SQLite retention) to prevent unbounded RAM growth during long autonomous editing sessions.
  - Removed the duplicate 4-second GPU telemetry polling timer in `RightDrawer.tsx`, unifying periodic polling under `App.tsx`'s single 6-second timer.

### Added
- **Rotating Bilingual Empty-Chat Headings (`welcomeMessages.ts`, `ChatView.tsx`)**:
  - Added 18 curated Japanese/English welcome headings plus 4 time-of-day variants that rotate on every new chat and app launch without consecutive repeats or LLM token usage.
- **Redesigned Right Inspector Server Tab (`RightDrawer.tsx`, `index.css`)**:
  - Restyled the right inspector's Server tab with a calm charcoal surface, clear status badges, unified control cards, and cleaner log spacing.

## [3.2.1] - 2026-12-16

### Added
- **Inference Acceleration — Speculative Decoding & KV Cache Shift Reuse (`server_cfg.rs`, `server.rs`, `LocalServerSection.tsx`, `llm.ts`)**:
  - Added configurable `specMode` (`Off`, `N-gram Fast Edit (+0 MiB VRAM)`, `DFlash Draft (-md · Block Diffusion)`, `DFlash + N-gram Stacked (-md)`, `Standard Draft (-md · draft-simple)`), draft `.gguf` picker (`specDraftModelPath`), `--spec-draft-n-max` selector (auto-defaulting to `8` for DFlash instead of `llama-server`'s `3`), and `--cache-reuse` (`Off` / `256` / `512` / `1024`).
  - Enforced strict mode allowlisting, `.gguf`/UNC/flag-injection/control-character validation, pre-launch symlink/junction checks, and safe router-mode `-md` omission.
- **One-Click Start in Runtime Tab (`RuntimeTab.tsx`)**:
  - Added a direct **Start Server / Stop** bar inside **Settings → Local Models → Runtime** once both `llama-server.exe` and a GGUF model are installed, completing first-run setup on a single screen.
- **Activity Card Redesign, Changes Inspector Tab & Cleaner Model Picker (`MessageBubble.tsx`, `TaskProgressCard.tsx`, `RightDrawer.tsx`, `ModelProfileUsagePicker.tsx`, `index.css`)**:
  - Refined the assistant activity card styling with theme-aware CSS variables across Dark / Midnight / Light themes, added a dedicated **Changes** tab in the right inspector drawer with inline diffs and 1-click checkpoint revert, and removed redundant model/profile icons and size badges from the composer picker.

### Fixed
- **AMD / Intel GPU Runtime Auto-Selection (`modelRecommendations.ts`, `ModelHubPanel.tsx`, `RuntimeTab.tsx`)**:
  - Added `recommendRuntimeBackend(gpuName, gpuVramGb)` so non-NVIDIA GPUs detected via Win32 DXGI (AMD Radeon, Intel Arc / UHD) automatically select **Vulkan** instead of NVIDIA-only **CUDA 12**, and GPU-less machines default to **CPU**.
- **Portable ZIP Launcher Path (`start-3tier.ps1`)**:
  - Checked `$PSScriptRoot\llm-desktop.exe` before falling back to `src-tauri\target\release\llm-desktop.exe` so `start-3tier.ps1` launches the GUI cleanly from extracted Portable ZIP releases.
- **Local Server Start Endpoint Sync (`LocalServerSection.tsx`)**:
  - Synchronized `config.apiUrl` with the launched local server URL on start (matching `RightDrawer.tsx`) so port changes or switching back from cloud presets connect immediately.
- **Code & Documentation Hygiene (`filters.rs`, `noahs-ark-voice`, `SECURITY.md`, `companion/README.md`, `README.md`, `README.ja.md`)**:
  - Removed the remaining two production `.unwrap()` calls, updated `SECURITY.md` supported versions, synced `companion/README.md` with `noahs-ark-cli launch`, and added verified `Q8_0` throughput (`~48–49 tok/s`) to the README model tables.

## [3.2.0] - 2026-12-16

### Added
- **Idle VRAM Auto-Unload (`server_cfg.rs`, `server.rs`, `LocalServerSection.tsx`)**:
  - Added configurable `sleepIdleSeconds` (`Off` / `5m` / `15m` / `30m`) wired to `llama-server --sleep-idle-seconds`, releasing GPU VRAM automatically when idle and transparently reloading on the next prompt without waking on `/health` or `/props` probes.
- **Server Capability Introspection (`discovery.rs`, `chatStore.ts`, `StatusBar.tsx`, `App.tsx`, `InputBar.tsx`)**:
  - Extended `GET /props` probing to detect `modalities.vision` (plus Ollama `/api/show` fallback) and `is_sleeping`, surfacing a `"Sleeping (VRAM freed)"` status badge and warning users when attaching images to a non-vision server.
- **Thinking Duration Timer & KV Cache Hit Telemetry (`stream/mod.rs`, `stream/sse.rs`, `stream/compare.rs`, `MessageBubble.tsx`, `exportMarkdown.ts`)**:
  - Tracked per-message `thinkingMs` (with live ticking seconds during streaming and `"Thought for X.Xs"` display) and prompt KV cache hit rate (`KV NN%` from `timings.cache_n` / `prompt_tokens_details.cached_tokens`) with zero SQLite schema breakage.
- **Direct Chat PDF / DOCX Drag-and-Drop (`rag.rs`, `commands.rs`, `attachments.ts`, `InputBar.tsx`)**:
  - Connected the Pure-Rust PDF/DOCX extractor (8 MiB bounded, Zip Bomb guarded) to a Tauri IPC command so `.pdf` and `.docx` documents dropped into the chat composer extract text inline instead of falling back to binary metadata.
- **Fail-Closed Offline Lock / Airplane Mode (`config/mod.rs`, `turns.rs`, `commands.rs`, `GeneralTab.tsx`, `InputBar.tsx`, `App.tsx`)**:
  - Added a single `offlineMode` switch enforced in Rust that blocks non-loopback API requests, Web Search, remote GGUF inspection, and Hub/Runtime downloads (`/offline` slash command included).
- **Cross-Vendor Windows GPU/VRAM Detection (`metrics.rs`)**:
  - Added a zero-dependency Win32 DXGI (`IDXGIFactory1` / `IDXGIAdapter3::QueryVideoMemoryInfo`) fallback alongside `nvidia-smi`, enabling live GPU name and VRAM telemetry across NVIDIA, AMD Radeon, and Intel GPUs.
- **Multi-Part Parallel Chunk GGUF Downloads + Full Catalog SHA-256 Pinning (`hub.rs`)**:
  - Added 4-worker parallel HTTP Range downloading (`>= 32 MiB`) with Windows `FSCTL_SET_SPARSE` allocation, resumable `.part.chunks.json` checkpoints, and full SHA-256 verification, and pinned verified SHA-256 hashes for both `Noahs-Ark-Router-126M` catalog entries (8/8 catalog items now pinned).
- **One-Command External Coding Tool Launcher (`noahs-ark-cli`, `LocalServerSection.tsx`, `settingsUtils.ts`)**:
  - Added `noahs-ark-cli launch <claude|opencode|codex|cline>` (with `/props` context auto-detection and `--dry-run`) and 1-click copy snippets in Local Server Settings.
- **Structured Outputs JSON Schema (`presets.rs`, `payload.rs`, `ParamsTab.tsx`)**:
  - Added OpenAI-compatible `response_format: { type: "json_schema" }` alongside GBNF grammar for both local `llama-server` and cloud endpoints.

## [3.1.0] - 2026-12-16

### Added
- **Borderless ChatGPT / Ollama-Inspired UI Redesign & Resizable Panels (`App.tsx`, `Sidebar.tsx`, `ChatView.tsx`, `InputBar.tsx`, `MessageBubble.tsx`, `index.css`)**:
  - Overhauled Dark (Charcoal `#212121`/`#171717`), Midnight, and Light surface hierarchies with seamless borderless layout separation, calm typographic welcome hero, floating capsule composer (`26px` radius), pill user bubbles, and chronological date-grouped sidebar (`Pinned` / `Today` / `Yesterday` / `Previous 7 Days` / `Older`).
  - Added draggable & keyboard-accessible left Sidebar and right Inspector resize handles (`PointerCapture`, Arrow/Home/End keys, double-click reset, `localStorage` persistence, and `prefers-reduced-motion` support).
  - Consolidated header controls into a clean overflow menu with auto-close on item selection, outside click, and `Escape`.
- **Native Thinking Mode Control (`presets.rs`, `payload.rs`, `ParamsTab.tsx`, `llm.ts`)**:
  - Added backward-compatible `ModelParams.enable_thinking: Option<bool>` mapped to `chat_template_kwargs.enable_thinking` for compatible local `llama.cpp` models (automatically stripped on cloud APIs), along with **Noah's Ark 9B · Recommended (Thinking On)** and **Fast (Thinking Off)** quick presets and an interactive stepped Context Length slider (`Auto`, `4K`–`256K`).
- **Smart Hardware Model Recommendations & Detected Local Runtime Onboarding (`modelRecommendations.ts`, `ModelHubPanel.tsx`, `ChatView.tsx`, `RuntimeTab.tsx`, `chatStore.ts`)**:
  - Automatically highlights and sorts the highest-fidelity main model matching detected GPU VRAM in Built-in Model Hub, displays detected local runtime & model alias guidance (including large MoE VRAM notices), synchronizes detected model aliases on one-click startup, and adds in-conversation error recovery cards with 1-click Retry and Start Server actions.
- **Noah's Ark 9B v4 Official Catalog Sync (`hub.rs`, `README.md`, `README.ja.md`)**:
  - Updated all 5 Built-in Model Hub quants (`Q8_0`, `Q6_K`, `Q5_K_M`, `Q4_K_M`, `IQ4_XS`) to verified **Noah's Ark 9B v4** SHA-256 hashes and benchmarks.

### Fixed
- **Head+Tail Router Truncation (`router.rs`)**: Preserved both the beginning and end of long prompts within the 512-character 126M router budget so requests placed at the end of long messages are accurately routed.
- **Large GGUF Startup Resilience (`server.rs`)**: Extended local `llama-server` `/health` polling timeout from `120s` to `300s` for cold-loading large GGUFs/MoE models.
- **UI/UX & Accessibility Polish**: Localized remaining `aria-label` attributes across EN/JA, prevented `SelectMenu` dropdown clipping in settings cards, ensured range slider `onBlur` persistence, and guarded responsive width calculations for SSR safety.

## [3.0.2] - 2026-12-08

### Added
- **Obsidian Monochrome Design System & Unified Composer**: Replaced all native `<select>` elements across the app with custom `SelectMenu` / floating popovers, added a left-aligned unified model/profile picker with a right-side context & VRAM usage ring card, refined the centered welcome hero, rounded Markdown tables, hover-reveal message action bars, and aligned `240px` monochrome sidebar & Settings navigation.
- **Native 256K Long-Context Presets & Hybrid KV Calculator (`gguf.rs`, `noahs-ark-fit`, `start-3tier.ps1`, UI)**: Fixed hybrid SSM/Attention (`qwen35`) KV cache estimation to use active full-attention layers only, added `32K / 64K / 128K / 256K` presets to Settings, Inspector, and Model Hub VRAM Fit, and added `-Profile Daily32k | Dev128k | Dev256k` and `-KvCache` switches to `start-3tier.ps1`.
- **Interactive Shell Approval & UTF-8 PowerShell (`shell.rs`, `ChatView.tsx`)**: Added an inline Allow/Deny approval banner for autonomous agent `run_command` execution and enforced UTF-8 output encoding on Windows PowerShell.

### Fixed
- **Cloud OpenAI-Compatible API Compatibility (`stream.rs`, `config.rs`, `commands.rs`)**: Automatically strip `llama.cpp`-only sampler extensions (`min_p`, `repeat_penalty`, `dry_multiplier`, `mirostat`, `xtc_probability`, `grammar`, etc.) when calling remote cloud APIs so presets and Auto-Router no longer trigger HTTP 400 errors; added `build_openai_endpoint` supporting versioned OpenAI-compatible bases such as Google Gemini (`/v1beta/openai`) without duplicate `/v1` 404s.
- **Model Hub Downloads, SHA-256 & Proxy Support (`hub.rs`, `noahs-ark-fit`)**: Fixed Vision projector catalog URL to `Noahs-Ark-9B-mmproj-F16.gguf`, embedded verified SHA-256 hashes matching the updated Hugging Face checkpoints, and enabled environment `HTTPS_PROXY`/`HTTP_PROXY` routing for external Hugging Face/GitHub requests while keeping loopback direct.
- **Launcher & Server Hardening (`server.rs`, `start-3tier.ps1`)**: Restricted `llama-server` CORS to loopback origins (`http://127.0.0.1,http://localhost`), hid launcher consoles by default (`-ShowConsole` opt-in), and added zero-flag model auto-detection.

## [3.0.1] - 2026-12-07

### Security
- **`noahs-ark-gateway` hardening**: Replaced `.starts_with(...)` routing with exact route matching (`/v1/chat/completions`, `/v1/messages`) to eliminate path smuggling; replaced wildcard CORS (`*`) with strict `Origin` allowlist validation (browser extensions, loopback, explicit `--allow-origin`, returning `403` for untrusted web origins); required `--auth-token` (constant-time verified) whenever `--cloud-key` or non-loopback `--bind` is configured; added 64-connection semaphore, 16 MB bounded upstream response reading, and CRLF header sanitization.
- **Native MCP client hardening (`mcp.rs`, `config.rs`, `state.rs`, `commands.rs`)**: Enforced `PermissionLevel::Off` denial on `mcp_list_tools` before spawning child processes; encrypted `mcp_servers[].env` values at rest with Windows DPAPI and redacted them over IPC with sentinel round-trip preservation; blocked dangerous dynamic-loader/shell override env vars (`LD_PRELOAD`, `NODE_OPTIONS`, `PATH`, `COMSPEC`, `PYTHONSTARTUP`, etc.).
- **`noahs-ark-voice` sidecar hardening**: Restricted `/stt` `wavPath` to regular `.wav` files strictly inside canonicalized `--audio-dir` (default temp dir) with symlink/junction/UNC/leading-`-` rejection; added 1 MB request body cap, 10s socket read timeout, 2,000-character `/tts` limit, 16-connection semaphore, and optional Bearer token enforcement (mandatory for non-loopback `--bind`).
- **Model Hub & GGUF inspection hardening (`hub.rs`, `gguf.rs`, `noahs-ark-fit`)**: Enforced `.gguf`-only download filenames and local inspection paths; rejected UNC paths, `..` traversal, and symlinks/junctions on download targets and Router Mode `modelsDir` / `modelsPresetPath`; added per-hop allowlist-validated HTTPS redirect policy (`build_hub_http_client` / `build_safe_fit_http_client`) permitting Hugging Face / GitHub CDN redirects while blocking SSRF redirects to internal/metadata hosts.
- **Companion CLI & Web Clipper hardening**: Opened SQLite DBs with `SQLITE_OPEN_READ_ONLY` in `noahs-ark-cli` to avoid write locks or accidental empty DB creation; isolated clipped webpage text inside `<webpage_content>` boundaries with tag neutralization and an explicit system prompt in `web-clipper/popup.js` to mitigate indirect prompt injection; tightened `vite` devDependency range to `^6.4.6` and renamed test fixture loop variable in `stress_tests.rs` to clear CodeQL `rust/cleartext-logging` false positives (`#2`, `#3`).

## [3.0.0] - 2026-12-07

### Added
- **Built-in Model & Runtime Hub + Pure-Rust GGUF VRAM/KV Calculator** (`gguf.rs`, `hub.rs`, `ModelHubPanel.tsx`): Inspect local `.gguf` files or remote Hugging Face URLs via bounded HTTP `Range` requests to compute exact weights + KV cache (`FP16`/`Q8_0`/`Q4_0`) VRAM fit before downloading; 1-click resumable streaming downloads with SHA-256 verification and strict HTTPS host allowlist.
- **Native System Tray & Global Hotkey Quick Ask** (`main.rs`, `QuickAskModal.tsx`): Tauri 2 native `TrayIconBuilder` (`Show/Hide`, `Quick Ask`, `Quit & Release VRAM`), optional `minimizeToTray`, and Windows native global hotkey `Alt+Shift+Space` summoning Quick Ask with 1-click clipboard summarize/translate/review presets.
- **`llama-server` Official Router Mode** (`server.rs`, `SettingsModal.tsx`): Opt-in `--models-dir` / `--models-max` / `--models-preset` multi-model LRU auto-switching on a single GPU without external proxies.
- **Hybrid RAG v2 (Pure-Rust PDF / DOCX + RRF Fusion)** (`rag.rs`): Native `.docx` (ZIP + XML) and digital `.pdf` (`FlateDecode`) text extraction closing the `router.rs` PDF gap, plus Reciprocal Rank Fusion (`k = 60`) combining BM25 and cosine similarity.
- **Native MCP (`stdio` JSON-RPC 2.0) Client** (`mcp.rs`, `McpServersPanel.tsx`): Connect external MCP servers (`initialize`, `tools/list`, `tools/call`) with Noah's Ark permission policy enforcement and tool discovery UI.
- **Local ⇄ Cloud 1-Click Switcher** (`InputBar.tsx`): Switch between configured Local and Cloud API endpoint profiles directly from the composer bar.
- **Noah's Ark Companion Suite (`companion/`)**: Standalone Rust workspace (`noahs-ark-gateway` 126M intent-routing Local⇄Cloud proxy, `noahs-ark-fit` GGUF VRAM & benchmark CLI, `noahs-ark-cli` SQLite-shared pipe CLI, `noahs-ark-voice` offline Whisper/VOICEVOX sidecar) plus Manifest V3 Chrome/Edge `web-clipper` extension.

## [2.11.1] - 2026-12-07

### Fixed
- **Context Compaction reliability & concurrency**: Dynamically scaled compaction input transcript budget and `max_tokens` against active `n_ctx` (prioritizing newest earlier turns) to eliminate HTTP 400 overflows on 4K/8K servers; strictly rejected unclosed `<think>` / `<thought>` token exhaustion instead of leaking raw chain-of-thought into history; added per-session compaction lock and optimistic concurrency (`expected_leaf_id` / `expected_msg_count`) guarding against TOCTOU send/edit/delete races; guarded auto-compaction against offline `error` state and session switches.
- **Multi-hunk Unified Diff & Checkpoint Revert**: Upgraded `build_unified_diff` to emit true multi-hunk `@@` blocks so distant edits in large files are never hidden by truncation; added explicit notice diffs and disabled broken revert buttons for binary or `>512 KB` overwritten files; allowed reverting files legally written under `AllowAll` while keeping `.git` and `.env` unconditionally blocked.
- **Atomic Legacy AppData Migration**: Upgraded `com.llmdesktop.app` → `io.github.yumeml.noahs-ark` migration to 2-phase staging (`*.migrating.tmp` → batch commit with full rollback), symlink/junction rejection, and 0-byte placeholder immunity.
- **Claude Code Bridge escaping & host normalization**: Normalized wildcard bind hosts (`0.0.0.0`, `::`, `[::]`) to connectable loopback URLs and switched to injection-safe single-quoted PowerShell (including PS 5.1 curly-quote normalization) and POSIX Bash snippets.
- **Residual `.ts` EN/JA i18n & brand polish**: Updated background notification brand to `Noah's Ark` with full EN/JA localization, localized all 14 attachment validation messages and `GBNF_PRESETS` labels, localized temporary session titles (`Temporary Chat` / `一時チャット`), synced default Auto-Router sample prompt on language switch, and locked composer input while compacting.

## [2.11.0] - 2026-12-07

### Added
- **Brand unification & automatic AppData migration**: Unified app branding to **Noah's Ark** (`productName: "Noahs Ark"`, `identifier: "io.github.yumeml.noahs-ark"`) with automatic, non-destructive, idempotent migration from legacy `%APPDATA%\com.llmdesktop.app` (SQLite DB + WAL/SHM + `state.json`, preserving Windows DPAPI-encrypted API keys).
- **Complete Japanese / English i18n coverage**: Localized all remaining UI copy across all 12 frontend components (`SettingsModal`, `InputBar`, `RightDrawer`, `MessageBubble`, `StatusBar`, `CommandPalette`, `Sidebar`, `CompareView`, `ChatView`, `ArtifactPreview`, `Toast`, `TaskProgressCard`, `App`) plus an automated Bun regression guard (`tests/i18n.test.ts`).
- **Agent `write_file` Unified Diff preview & 1-click Revert Checkpoints**: Pure-Rust unified diff generation and SQLite-backed pre-write checkpoints (capped at 100 entries) rendered inline in tool cards with workspace-scoped, symlink-safe 1-click file revert (`revert_file_checkpoint`).
- **Conversation Context Auto-Compaction**: Manual compaction via Status Bar, Composer, Command Palette, and `/compact` slash command (`compact_session`), plus opt-in Auto-Compaction (`UiPreferences.autoCompact`) when estimated context usage exceeds 78%.
- **Claude Code / Anthropic `/v1/messages` Bridge Card**: Copy-ready PowerShell & Bash snippets in Settings → Connection & API for pointing Claude Code or Aider directly at the managed `llama-server` endpoint.

## [2.10.0] - 2026-12-06

### Added
- Bilingual UI support (**Japanese / English**) with instant auto-save switching in Settings → General (`UiPreferences.language`).
- Built-in **About / Version** section in Settings → General and subtle version footer (`v2.10.0`) in the Settings sidebar.
- Pure English `README.md` with dedicated Japanese `README.ja.md`.
- Reproducible full-scratch **Noah's Ark Router 126M** training & evaluation pipeline in `training/router-126m/`.

## [2.9.1] - 2026-12-06

### Added
- Native multi-resolution app icons (`icon.ico` 16–256px + PNG set) and Windows NSIS installer bundle configuration.
- Native OS file pickers in Settings (`llama-server`, Main GGUF, Vision `mmproj`, Router GGUF).
- Portable zero-hardcode local runtime auto-detection (`LLM_DESKTOP_LLAMA_SERVER`, `LLM_DESKTOP_MODELS_DIR`, `PATH`, standard local directories).
- Open-source distribution suite: MIT `LICENSE`, `SECURITY.md`, `CONTRIBUTING.md`, Issue Templates, and GitHub Actions CI & Release workflows.

## [2.9.0] - 2026-12-06

### Added
- Native 3-Tier server auto-start (Main LLM + optional 126M Intent Router) on `.exe` launch without blocking window startup.
- Triple-layer exit VRAM cleanup: Windows Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`), synchronous `RunEvent::Exit` cleanup, and external server non-interference attach mode.
- One-click 3-Tier auto-configuration and live `llm:server-status` readiness notifications.

### Fixed
- Loopback (`127.0.0.1` / `localhost` / `::1`) proxy bypass in `reqwest` HTTP clients so local inference never breaks when `HTTP_PROXY` / `HTTPS_PROXY` is set.

## [2.8.0] - 2026-11-27

### Added
- Single 38px unified titlebar in Settings, instant auto-save across all settings, 4-group 8-page navigation, high-contrast dark palette, redesigned flat `RightDrawer`, and cleaner `Sidebar` / `InputBar`.

### Fixed
- Prevented raw `<tool_call>` tags from leaking into assistant text via live SSE stream filter, history sanitizer, UI fallback filter, and 1-shot tools-omitted retry.
- Raised `ProgressTracker` reasoning threshold to prevent false `2/2` step cards on short 1-turn Q&A.
- Unified Auto-Router state to a single Zustand store source across Chat `+` menu and Settings.

## [2.7.0] - 2026-11-27

### Added
- Full-screen native Settings view, session archiving & restore, background completion notifications, AutoReview custom guidelines & extra read-only commands, live server log masking, and VRAM protection presets.

## [2.6.0 - 2.6.2] - 2026-11-25

### Added
- 3-Tier Auto-Router integration (`chat` / `code` / `rag` / `agent`), `/props` live `n_ctx` sync, context-aware Agent tool output capping, Vision `mmproj` support, CPU-only router mode (`0 MiB` VRAM), and SSE mid-stream disconnect recovery.
