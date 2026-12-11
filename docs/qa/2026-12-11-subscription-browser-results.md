# Subscription browser result cards

## Behavior and scope

Reference: the user-supplied Magpie screenshot showing a centered failure card,
black circular cross, “Sign-in didn't finish”, “ChatGPT sign-in: invalid_grant”
and a small brand footer. Vary AI now serves a matching self-contained HTML
layout with its own brand. Success uses the same layout with a check mark.
The page adapts to narrow viewports and requires no scripts, fonts or remote
assets. The response disables caching and referrers and restricts resource loads.

ChatGPT / Codex waits for the existing terminal account result and displays only
an allowlisted OAuth error code or a fixed explanation. Detailed safe diagnostics
remain available through the existing account-panel status. ChatGPT API, Gemini
CLI and Antigravity now hold the callback socket until authorization and account
persistence return, rather than acknowledging receipt as if it established
success. Invalid callbacks receive an HTML failure with HTTP 400 and do not
consume the pending login. Page write failure does not change a committed result.
Raw provider descriptions, callback parameters and credentials are not echoed.

The same Rust implementation serves macOS and Windows. No native Agent
configuration, protocol conversion, authorization parameters or account storage
format changed. Claude's CLI, domestic/international WorkBuddy vendor pages,
GitHub Copilot and Grok device flows keep their existing UI because Vary AI does
not own those browser callback pages. Manual callback results remain in the app.
The [per-Agent matrix](agent-feature-coverage.md#subscription-browser-results-2026-12-11)
records all frontend and backend inventory entries, including retired GLM.

## Verification

Base revision: `438755c07a5a6aa4ec0064b67af0c0b1b09a6320`, plus this working-tree
change and concurrent clipboard/history work. No commit or push was requested.
Host: macOS arm64; Rust/Cargo 1.98.1, Node.js 24.11.0, pnpm 10.12.3.
Node differs from the repository pin. Logs: `/tmp/varyai-subscription-*.log`.
The initial test-first page run failed because the new response function was
not implemented; final focused tests passed after implementation.

Passed:

- ChatGPT / Codex browser validation tests: 4; token exchange tests: 8.
- Shared HTML tests: 2, including escaping, HTTP content length, success/failure,
  content type, no external resources and security headers.
- Native callback regression: ChatGPT API, Gemini CLI and Antigravity each reject
  a wrong state without consuming the attempt, then display terminal failure for
  denial or missing code. Synthetic fixtures use dynamic loopback ports.
- `pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check`.
- Final `pnpm test:unit`: 333 files, 5,473 tests passed after concurrent history
  changes. Earlier run: 332 files, 5,445 tests passed.
- `git diff --check`. The owned source manifest is recorded at
  `/tmp/varyai-subscription-source-manifest.json`; concurrent edits are preserved.
- `cargo check --manifest-path src-tauri/Cargo.toml`,
  `cargo fmt --check --manifest-path src-tauri/Cargo.toml`,
  `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`.
- `pnpm audit --prod`: no known vulnerabilities.
- Agent reward helper: 17 passed; Python shared-storage recovery: 5 passed.

Full-suite limitations are explicit:

- `RUST_MIN_STACK=16777216 cargo test --lib --manifest-path src-tauri/Cargo.toml`:
  8,398 passed, 1 failed, 40 ignored. The installed Qoder codec test failed because
  the installed worker SHA-256 is absent from the existing supported bindings.
  Its source and tests were not changed. Do not disable the version guard.
- `RUST_MIN_STACK=16777216 cargo test --manifest-path src-tauri/Cargo.toml` stops
  on the same Qoder failure. A separate `--test '*' --no-fail-fast` run completed
  all 14 integration targets: 164 passed, 3 failed. The failures are in
  `profile_bundle`: `added_agents_apply_and_undo_through_their_real_configuration_adapters`,
  `profiles_capture_only_the_current_supplier_for_clients_with_one_selection`,
  and `supported_file_based_agents_apply_as_one_bundle_and_undo_together`.
  Logs report Qwen selection restoration / rollback and bundle application;
  their cause has not been established by this subscription change.
- Combined development, CI policy, DMG, Trae bridge, model default, Pi session,
  WorkBuddy auth, Doubao check-in and Qoder helper run: 163 passed, 1 failed.
  The installed-Qoder test reports `qoder_codec_unavailable`; read-only hashing
  confirms the installed worker is outside the existing binding list.
- Browser screenshot inspection could not run because the browser access host
  is unavailable. CSS and synthetic HTTP tests do not establish visual acceptance.
- No real-account sign-in, installed-app launch/replacement, native Agent UI,
  Windows/Linux CI, signing, packaging or release acceptance was performed.
  Remote CI acceptance remains incomplete.
