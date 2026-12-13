# Submission verification

The submission collects the conversation history, transcript presentation, clipboard feedback, native client recovery, provider import, routing counters and security changes developed in the shared workspace. It is based on `93ed967f`, the main revision containing PR #143. The follow-up branch is `codex/history-and-agent-fixes`.

Host: macOS 15.3.1 arm64; Rust/Cargo 1.98.1, Node 24.11.0, pnpm 10.12.3.

Checks against the final source changes passed:

- `pnpm typecheck`
- `pnpm build:renderer`
- `pnpm format:check`
- `pnpm audit --prod`: no known vulnerabilities
- `cargo fmt --check --manifest-path src-tauri/Cargo.toml`
- `cargo check --tests --manifest-path src-tauri/Cargo.toml`
- `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`
- Syntax and formatting checks for the changed JavaScript native history helpers
- Staged whitespace and file inventory review; no generated artifacts or local configuration included

Local unit, integration and helper test suites were not executed by this submission workflow, following the user's prior instruction. Test fixtures were compiled. Other concurrent workspace activities left test logs with failures against earlier or changing trees; those are not final acceptance results. The new exact-revision CI must resolve frontend, backend and Windows-to-WSL2 acceptance. Native UI scrolling, edition-specific client behavior, packaging, signing and release acceptance are separate and are not claimed.

During final review, fixed the history compression module reference and made loading-only action placeholders inaccessible until real controls are ready. Updated selection fixtures to use a single text node and scoped native card queries to the list. The supplemental history inventory includes external oh-my-pi explicitly rather than treating it as a connection-registry ID.

## CI follow-up and history display refinements

The first PR #144 CI run for `2201e03e` failed four renderer cases because headings now render before detail actions are ready. Those cases now await the real controls. Linux/macOS/Windows also found synchronous profile switching polling the new flush without a Tokio reactor; the flush uses blocking execution when a runtime exists and a direct shutdown flush for the synchronous caller. macOS history attribution fixtures canonicalize the temporary home before immutable SQLite access, and Windows OpenCode fixtures build expected paths from native components rather than mixed separators. WSL2 passed in the first run.

Shared history display refinements add semantic GFM tables and horizontal overflow, full title/model hover text, a stable metrics row, and normal-weight colored cost without an approximate prefix. Missing costs do not render placeholders; independent redaction counts and zero costs remain visible.

Final follow-up checks in the isolated checkout over `2201e03e` passed on macOS arm64: renderer typecheck/build/formatting, production dependency audit, Rust formatting, `cargo check --tests` and strict production Clippy. Local test suites were not executed. Synthetic fixtures were updated; new exact-revision CI remains required. Installed application and native Windows visual acceptance remain unverified.

## One hundred rounds per detail page

Detail pagination now selects 100 user-started rounds and keeps their assistant/tool records through the next user boundary. The initial view shows up to 100 loaded rounds; each load-more request adds another 100. Doubao's bounded vendor pages are aggregated until the requested round target or end of history, retaining cursor and permission checks. Synthetic regressions cover tool-heavy boundaries and 100 initial plus 100 subsequent rounds. Renderer typecheck/build/formatting, Rust formatting, test-fixture compilation and strict production Clippy passed in the isolated checkout over `b751b600`. No local test suites were executed; exact-revision CI remains pending.
