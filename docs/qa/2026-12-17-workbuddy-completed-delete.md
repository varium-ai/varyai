# WorkBuddy completed conversation deletion

## Final submission verification

Final source tree over 13e8329b40bfce2ea07765993201c960e1fb4dde: typecheck, renderer build, all 5,122 renderer tests, formatting, Cargo check, workspace Rust formatting and strict Clippy passed. WorkBuddy bridge remains 16 passed. Helper groups and audit were rerun, retaining the unrelated installed Qoder codec helper failure. The workspace no-fail-fast run before the final BosAgent follow-up reached integration/history targets: history 335 passed with 6 ignored, integrations 124 passed. Only the backend installed Qoder codec target failed. Final post-BosAgent library/workspace runs completed: backend 6,166 passed with the same installed Qoder codec failure; history 335 passed with 6 ignored; integrations 124 passed. No additional tests were run after the user requested immediate submission.

## Evidence and root cause

The supplied macOS recording shows a China-edition WorkBuddy conversation remaining visible after a failed VaryAI recycle-bin purge. The diagnostics export is VaryAI 0.5.20, macOS arm64, exported at 10:27:58 Asia/Shanghai; it predates the 10:29 recording, so its entries corroborate earlier attempts rather than the exact recorded click. At 10:17:22 and 10:17:36 the China bridge failed endpoint discovery. At 10:18:04 and 10:26:29 it reached `native_operation` and returned `sessionHistory.workbuddyNativeUnavailable`. The international-edition purge at 10:17:14 completed. This does not establish acceptance for every international session.

Read-only inspection of installed WorkBuddy China 5.12.3 and its live bridge found a local conversation with matching profile, account owner, native ID, creation time and working directory, `state: idle` and `lifecycle: completed`. The lifecycle adapter accepted only `active` and `archived`, rejecting this valid completed conversation before calling delete. Its generic error suggested reconnecting/signing in without identifying this schema mismatch. No raw account identifiers, session content, tokens or tool inputs are included in this report.

## Change and regression

The shared JavaScript bridge now accepts `completed` in addition to the two existing lifecycle values. Both China and international editions use this bridge on macOS and Windows. Unknown lifecycle values, cloud transport, changed identity, account/profile mismatch, active execution, native errors and missing deletion acknowledgments remain rejected. Other Agents retain their existing deletion semantics. See the complete pre-implementation inventory in agent-feature-coverage.md.

The new completed-lifecycle regression failed for both editions before the implementation. After the one-line compatibility change, all 16 bridge tests passed. New fixtures exercise probe, archive, restore and delete for both editions under Unix and Windows path forms, plus completed-but-running, changed owner/creation time/cwd and cloud transport refusal. These are synthetic tests. The live probe was read-only; no real conversation was deleted, archived or restored. No app was restarted, installed or replaced.

## Verification

Working tree initially over `371b49fa1b7831a9ac87e0b340f9d1c6e2ce4dbb` and advanced concurrently to `2d618fee3a621e6d6561ca608e1f5b3ae314fd83`; macOS 15.3.1 arm64, Rust 1.98.1, Node 24.11.0, pnpm 10.12.3. Other concurrent history, gateway and BosAgent changes are preserved.

- `pnpm test:workbuddy-history`: 16 passed.
- `cargo test -p varyai-session-history --lib --manifest-path src-tauri/Cargo.toml workbuddy`: 12 passed.
- `pnpm typecheck`, `pnpm build:renderer`, `pnpm test:unit`, `pnpm format:check`: passed, including 233 renderer files and 5,122 tests.
- `cargo check`, workspace Rust formatting and strict workspace Clippy: passed. Both library and full workspace test commands stopped at 6,164 passing backend tests and one installed Qoder codec compatibility failure (`qoder_codec_unavailable`); this unrelated failure is retained. Later workspace targets were not reached by these fail-fast commands, so full integration acceptance is incomplete.
- Changed helper files pass Prettier. Development launcher, model-default and WorkBuddy check-in auth helpers passed. Production dependency audit reported no known vulnerabilities.
- Actual native purge acknowledgment, refreshed sidebar/restart, Windows native execution and remote CI remain unverified. This source fix is not installed into the user's running VaryAI.
