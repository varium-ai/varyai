# Session list loading skeleton verification

Checked working tree: branch `codex/history-and-agent-fixes`, based on
`00589b15`, with pre-existing session usage/body work preserved. The skeleton
change consists of `HistoryListSkeleton.tsx`, loading-state rendering in
`NativeHistoryBrowser.tsx`, list placeholder CSS, regressions in
`ExpandedHistory.test.tsx` and the coverage ledger. No commit, push, application
launch, installation or native Agent runtime acceptance was performed.

Host: macOS arm64. Tools: Node 24.11.0, pnpm 10.12.3, TypeScript 5.9.2,
rustc 1.98.1, Cargo 1.98.1.

The list displays six non-interactive placeholders while access, native history,
gateway observations or search are loading and no matching rows are available.
Loaded rows remain visible during background refresh or another Agent's pending
read. Settled empty/error/denied/paused states retain their existing messages.
Accessible status text uses the existing loading translation. Pulse animation
uses the transcript skeleton styles and respects reduced motion.

Synthetic checks cover each managed Agent and external oh-my-pi, initial access,
gateway observations, successful reads, empty/error/denied/paused states, search,
background refresh and mixed ready/pending Agents. The feature's 32 focused
regressions passed. The full frontend run passed 335 files / 5,669 tests.
The coverage ledger regression also passed after its documentation update.
Native macOS/Windows GUI rendering and remote CI remain unverified.

| Command | Result |
| --- | --- |
| `pnpm typecheck` | Passed |
| `pnpm format:check` | Passed |
| `pnpm build:renderer` | Passed |
| `pnpm test:unit` | Passed: 5,669 tests |
| `pnpm audit --prod` | Passed: no known vulnerabilities |
| `pnpm test:dev`, `pnpm test:macos-dmg` | Passed |
| `pnpm test:trae-bridge`, `pnpm test:model-default`, `pnpm test:pi-session` | Passed |
| `pnpm test:workbuddy-checkin-auth`, `pnpm test:workbuddy-history` | Passed |
| `pnpm test:doubao-checkin`, `pnpm test:agent-rewards` | Passed |
| `pnpm test:qoder-history`, `pnpm test:doubao-history` | Passed |
| `node --test scripts/tests/ci-policy.node.mjs` | Passed |
| `python3 -B scripts/tests/recover-shared-v23.test.py` | Passed |
| `pnpm test:qoder-codec` | Failed: installed codec returns `qoder_codec_unavailable` |
| `cargo fmt --check --manifest-path src-tauri/Cargo.toml` | Passed |
| `cargo check --manifest-path src-tauri/Cargo.toml` | Passed |
| `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` | Passed |
| `cargo test --lib --manifest-path src-tauri/Cargo.toml` | Failed: 8,471 passed, 2 failed, 45 ignored |
| `cargo test --manifest-path src-tauri/Cargo.toml` | Pending at initial record creation; see final update below |
| `git diff --check` | Passed |

The Rust library failures are
`proxy::qoder_codec::tests::qoder_installed_runtime_decodes_redacts_and_resigns_large_native_payload`
(installed codec unavailable/unsupported) and
`session_manager::history::tests::bosagent_history_reads_omp_titles_active_branches_and_usage_without_writes`
(expected recorded cost `0.001`, received `None`). These paths were not modified
by the skeleton change. They remain failures in this working tree; no clean
baseline reproduction or full backend acceptance is claimed.


Final submission follow-up: the BosAgent recorded-cost regression was repaired
in the usage changes and the focused history suite passed 195 tests. The final
library run before submission passed 8,476 tests, with the installed Qoder codec
case failing and 46 ignored. All integration targets were reached; three Qwen
profile-bundle tests failed. These supersede the intermediate counts above.
The final submission report records a fresh verification of the combined tree.
