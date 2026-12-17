# Claude Code parallel tool-result history

## Scope and implementation

Branch: fix/claude-session-tool-results. Worktree: /Users/guitar/projects/varyai-claude-tool-results. Base: origin/main at 307328d18. Checked source changes: history/native.rs and history/claude_event_tests.rs in varyai-session-history; documentation updates in sessions-execution-plan.md and agent-feature-coverage.md.

The active parent chain previously retained only one sibling result from a parallel call group. The existing assistant-fragment recovery did not recover user tool-result nodes. Three synthetic regressions failed before implementation, covering missing parallel results, split calls, and export/search/handoff consequences.

The reader now indexes unique selected tool calls, groups verified assistant fragments, and recovers only matching structured tool_result blocks whose parent belongs to that assistant message or its verified results. Selected results take precedence over sibling duplicates. UUID nodes and recovered tool IDs are emitted once in original journal order with original timestamps. Unrelated user text, unknown calls, ambiguous call IDs, sidechains, metadata, malformed roles and pre-compaction branches stay excluded. Existing completeness flags, tool export toggle, shell conversion guards and source bytes are retained.

The shared Claude Code decoder applies on macOS, Windows and Linux without platform-specific code. Other Agents use their existing separate native adapters. Claude-origin history handoffs receive the recovered turns. The full per-Agent inventory and pending native acceptance are recorded in the coverage ledger.

## Synthetic verification

Host: macOS 15.3.1, Darwin arm64. Toolchain: rustc 1.98.1, cargo 1.98.1, pnpm 10.12.3, Node.js 24.11.0. Rust uses CARGO_PROFILE_DEV_DEBUG=0 and CARGO_PROFILE_TEST_DEBUG=0, with the shared target cache; Cargo executes against this worktree. Frontend dependencies use the existing workspace node_modules through an ignored local symlink.

- Initial reproduction: cargo test -p varyai-session-history --manifest-path src-tauri/Cargo.toml claude_parallel_results: 3 failed before the implementation.
- Focused Claude checks: 30 passed, including 6 new parallel-result tests; the additional large-batch regression passed in the final full history run.
- pnpm typecheck: passed.
- pnpm build:renderer: passed.
- pnpm test:unit: 233 files, 5,110 tests passed.
- pnpm format:check: passed.
- cargo check --manifest-path src-tauri/Cargo.toml: passed.
- cargo fmt --all --check --manifest-path src-tauri/Cargo.toml: passed on the final source.
- cargo test --lib --manifest-path src-tauri/Cargo.toml: failed in varyai-backend, 6,162 passed and 1 failed. The failure is proxy::qoder_codec::tests::qoder_installed_runtime_decodes_redacts_and_resigns_large_native_payload, which fails its supported-installed-SDK check with the same unavailable-codec result. The command stops before the history crate.
- cargo clippy --workspace --manifest-path src-tauri/Cargo.toml -- -D warnings: passed on the final implementation. An initial collapsible-if finding in the new reader was fixed before rerunning.
- cargo test --workspace --manifest-path src-tauri/Cargo.toml: stopped at the same installed-Qoder failure (6,162 backend tests passed, 1 failed). The final cargo test --workspace --no-fail-fast --manifest-path src-tauri/Cargo.toml completed with the same single failed backend test. The history crate passed 335 tests with 6 existing native tests ignored; all 7 new parallel-result regressions passed, including both large batches. Integration tests passed 124/124. Every other workspace target passed.
- Helper checks passed: test:dev, CI policy, Hermes installer, test:macos-dmg, test:trae-bridge, test:model-default, test:pi-session, test:workbuddy-checkin-auth, test:workbuddy-history, test:doubao-checkin, test:agent-rewards, test:qoder-history, test:doubao-history, and the shared-v23 recovery Python tests.
- pnpm audit --prod: passed, no known vulnerabilities.
- pnpm test:qoder-codec: 2 passed, 1 failed. The installed-Qoder large-payload round-trip returned qoder_codec_unavailable at scripts/tests/qoder-codec.node.cjs:134. This check loads the installed Qoder CN worker; the codec and its Node/Rust tests match origin/main byte for byte. It remains a failed required local check, not a pass.

All regression data is synthetic and uses temporary stores. Coverage includes error outputs, repeated UUIDs, repeated tool IDs, split calls, calls without message IDs, chained results, result-block filtering, source preservation/revision, search, tool-inclusive/tool-free Markdown exports, and Claude/Codex history serialization. Large batches contain 58 and 147 calls and require every result in source order.

## Native and remote acceptance

The two reported session ID prefixes were not found in the default local Claude projects directory; their exact native journals have not been validated. No installed Vary app was started or replaced. The 6 ignored history tests require an installed OpenCode fixture, isolated Gemini/Harness/OpenClaw/Qwen native captures, or the isolated CLI smoke harness. Native Claude Code self-tests on macOS and Windows, Windows/Linux execution and remote CI for this revision remain unverified. Portable synthetic tests do not establish those acceptances. No push, PR or merge has been performed.

## Submission split and combined verification

Prepared as one focused fix in a nine-commit series over fd2ffe8df, in /Users/guitar/projects/varyai-submit-fixes, on macOS 15.3.1 arm64 with Rust/Cargo 1.98.1, Node.js 24.11.0 and pnpm 10.12.3. The complete selected source tree was tested before splitting. Typecheck, renderer build, all 5,155 frontend tests, renderer formatting, Cargo check, strict workspace Clippy and workspace formatting passed. Helper tests and production audit passed except the installed Qoder codec helper (2 passed, 1 failed with qoder_codec_unavailable). The complete no-fail-fast Rust workspace run passed history 350 tests (6 native ignored), ops 311, integrations 124 and all other targets except the unchanged installed Qoder codec backend test (6,173 passed, 1 failed). A fail-fast library run on the concurrently changing original checkout is not used as acceptance for this selected tree.

The first three cumulative split points additionally run their focused Claude/session accounting and frontend scope tests to ensure dependency order and standalone compilation. Existing native/Windows/Linux acceptance limitations remain. Required remote CI will be triggered for the exact pushed tip; it is not passed or complete at commit creation. No native application or user configuration is modified by this submission. In-progress Hermes Desktop work remains outside the series.
