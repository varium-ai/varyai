# BosAgent detached runtime reconnect

## Final submission verification

Final source tree over 13e8329b40bfce2ea07765993201c960e1fb4dde on the same macOS/toolchain. Seven BosAgent tests passed, including native deletion/reapply for all three profile roots. Renderer typecheck, production build, all 5,122 tests, renderer formatting, Cargo check, workspace Rust formatting and strict workspace Clippy passed after the tombstone change. CI/development/native helper groups and production audit were rerun; all passed except the installed Qoder codec helper (`qoder_codec_unavailable`). Final library and workspace runs each retained one installed Qoder codec failure; backend tests otherwise passed 6,166 cases. The no-fail-fast workspace run completed the history suite (335 passed, 6 ignored) and integrations (124 passed). No checks were disabled. The earlier Codex compile/format gaps below describe an intermediate concurrent tree and are superseded by the successful final compilation/formatting checks. Native and Windows acceptance remain separate.

## Native model-settings deletion

The reported sequence is connect in VaryAI, remove VaryAI in BosAgent model settings, then reconnect in VaryAI. BosAgent retains an AES-GCM authenticated empty credential tombstone and increments its revision. The adapter previously treated that record as an external credential conflict. A full receipt/reapply regression failed before the change. Reconnect now verifies the exact native envelope, credential identity, safe integer revision, canonical nonce/tag and GCM authentication under the existing machine key, then issues a live credential at the next revision. Disconnect restores the original tombstone. Forged tags, different identities, nonempty ciphertext, extra fields and exhausted native revisions remain conflicts. Shared macOS/Windows logic covers legacy, China and international profile fixtures. Native client mutation/reply acceptance remains pending.

Checked working-tree change on base `371b49fa1b7831a9ac87e0b340f9d1c6e2ce4dbb`, macOS 15.3.1 arm64, Rust 1.98.1, Node 24.11.0 and pnpm 10.12.3. Existing and concurrently changing history/usage work was preserved. This task changes the BosAgent adapter, its guide and coverage records only.

## Finding and behavior

Installed China desktop version: 0.3.11 (0.3.11.72). Inspection of its bundled source confirmed that version-one provider registry and desktop catalogs remain supported. The local profile had no managed registry entry, desktop catalog, credential or VaryAI receipt, but retained the generated runtime provider, including native reasoning metadata. First connection rejected that provider as a conflicting external edit. The event that removed the other artifacts was not established.

A test reproducing this detached runtime state failed before the implementation with `agentConnections.conflict`. The adapter now accepts only the exact generated loopback provider shape when no managed registry entry, catalog, selection or credential remains. Additional headers, external/different-Agent routes, credential identities and malformed models remain conflicts. Existing receipts follow the existing recovery path. macOS and Windows use the same file logic; legacy, China and international profile fixtures are exercised separately. Other Agents retain their existing adapters.

Five BosAgent synthetic tests passed, covering recovery/install/disconnect, preservation and restoration of unrelated runtime fields, native store encryption and selection, edition separation, unsupported document versions and foreign/ambiguous identity rejection. These are synthetic results, not installed-client end-to-end acceptance.

## Local recovery

After rechecking the detached identity and absence of active ownership, the original runtime file was backed up privately under the user's VaryAI backups directory. Only the detached VaryAI provider was removed, with a checked atomic replacement; remaining JSON values were verified unchanged. No application was launched, installed or replaced. Re-enabling the connection and a fresh native conversation remain user-visible acceptance steps.

## Verification

- `cargo test -p varyai-backend --lib --manifest-path src-tauri/Cargo.toml services::agent_connections::bosagent::tests`: 5 passed. Changed adapter passes standalone rustfmt check. Focused `cargo clippy -p varyai-backend --manifest-path src-tauri/Cargo.toml -- -D warnings` passed.
- `pnpm typecheck`, `pnpm build:renderer`, `pnpm test:unit`, `pnpm format:check`: passed; final renderer rerun had 233 files and 5,119 tests (the earlier run had 5,110 before concurrent tests were added).
- `pnpm audit --prod`: no known vulnerabilities. Development, CI-policy, Hermes installer, macOS DMG, TRAE bridge, model-default, Pi session, WorkBuddy auth/history, Doubao check-in, Agent rewards and shared-v23 recovery helper checks passed.
- Qoder codec helper: 2 passed, 1 failed with sanitized `qoder_codec_unavailable` in the installed-client test; unrelated to the BosAgent adapter.
- Full `cargo check`, `cargo test --lib`, workspace Clippy and workspace tests were attempted and blocked by concurrent history changes: `CodexHistoryUsage` was passed to `extend` in `history/sources/readonly/indexes.rs`; workspace tests also found missing history test helper symbols in `history/usage.rs`. Full rustfmt check reported formatting in concurrent `codex_pages.rs` and `usage.rs` edits. These checks are not passed.
- Linux/Windows/macOS remote CI, Windows-to-WSL2, and native connection/reply acceptance for each BosAgent edition were not run. No commit, push or installation acceptance is claimed.
