# Codex history list format warning repair

The read-only Lark assignee view showed row 58, “Codex conversation history:
persistent format-read warning at the top of the list”, P1, version 0.5.0, PC,
status pending, created 2026-12-14 at 17:48. The record contained one image.png
attachment (155.22 KB); no comments or video were visible in its detail tree.
The screenshot was opened and inspected through Computer Use. It describes the
visible partial-format warning and asks for normal worker sessions to be omitted,
normal history segments to be combined, and genuine corruption or inaccessible
files to remain visible as errors. It also proposes more detailed unsupported-file
counts; this patch does not add that separate diagnostic UI.

A synthetic normal main rollout and normal native worker rollout reproduced the
warning in the current main working tree: the worker decoder deliberately returns
unsupported for continuation, and the list converted that decision to partial=true.
The new filter verifies matching session metadata, the complete remaining journal
and a stable file snapshot before omitting a worker from list discovery. It leaves
the continuation decoder's rejection intact. Malformed and unknown records,
identity mismatches, read errors and orphaned page groups still produce warnings.
No user history, credentials or settings are read by the tests or modified by the
repair. Shared filesystem code applies on macOS and Windows.

Existing uncommitted codex_pages.rs changes already handle dot/underscore page
names, active rollout-path branch selection, global ordinals and replacement roots;
these are separate from this worker repair and are not included in its commit.
The existing partial warning remains in the renderer. Paginated or newer worker
formats which cannot be validated completely remain explicitly unverified and
retain the warning. No all-format or native-client acceptance is claimed.

## Verification

Host: macOS arm64. Base HEAD: 55b65bc3811d597ac56ea650a5fcc308ba151ec2,
with concurrent pre-existing history, security, provider UI and localization changes.
The initial regression failed with “a valid native subagent is not a format failure”
before the production repair, and passed afterward. Final check results are recorded
below when execution completes. Native macOS / Windows / Linux and remote CI remain
unverified. No installed app was launched or replaced, no Lark record was changed,
and no remote publication was performed.

Results on macOS 15.3.1 arm64, Rust 1.98.1, Node 24.11.0 and pnpm 10.12.3:

- New worker classification regressions: 3 passed. Initial valid-worker regression failed before the fix.
- History module: 226 passed, 2 failed, 27 ignored. Failures were the T3 wire-model/cost and routing-group default-cost regressions in the concurrent tree.
- Full Cargo test command: library 8,521 passed, 2 failed, 53 ignored; it stopped before integration tests. Failures were unavailable installed Qoder codec and dotted-rollout usage import, the latter concurrently being repaired by another worker. Full backend acceptance is incomplete.
- Typecheck, renderer build, frontend format, production audit and frontend unit tests passed (336 files / 6,088 tests).
- Cargo check and Clippy passed; final affected-code rechecks recorded in task logs. Cargo format passed after module ordering and the concurrent formatting change.
- Development launcher, CI policy, DMG helper, TRAE bridge, model default, Pi identity, WorkBuddy check-in/history, Doubao check-in, Agent rewards and shared-v23 recovery helpers passed. Qoder codec helper failed with qoder_codec_unavailable.
- Scoped Rust formatting and whitespace checks passed. Logs: /tmp/hawkfish-p1-58-\*.log. No remote CI was requested; no platform/native acceptance is inferred from synthetic tests.

These results describe the concurrent main working tree at execution. Unrelated working changes are excluded from this commit. The dedicated regression covers list discovery, direct continuation rejection, unchanged source bytes, valid worker source shapes, malformed data, identity mismatch, unknown record types, read failure, archived compression and orphaned pagination. Pending integration, native and platform checks remain explicit.

A subsequent `cargo test --tests -- --skip qoder_installed_runtime_decodes_redacts_and_resigns_large_native_payload`
completed the library after the concurrent dotted-page repair and then reached
integration targets. Profile Bundle finished with 30 passed / 3 failed: saved
supplier restoration, added-adapter apply/undo and all-adapters apply. The command
stopped there; later integration targets remain unverified. Skipping the unavailable
installed codec in this supplementary run does not convert the earlier full-suite
failure into acceptance. Final Cargo formatting, check, Clippy and the three focused
worker regressions passed. The worker classification repair is verified synthetically;
the complete repository still has the disclosed acceptance failures.

## Modern Codex record types follow-up (2026-12-17)

Read-only structural inspection of local Codex stores identified four additional native record types emitted by newer Codex builds that previously triggered `_ => complete = false` in `native.rs`, leaving valid subagents unfiltered (`partial = true` in `list_page`) and marking readable main sessions incomplete:

- `response_item` with `payload.type == "magpie_reasoning"` (handled alongside `"reasoning"`, emitting `[content omitted]` in full exports and ignored otherwise).
- `response_item` with `payload.type == "web_search_call"` (validated for string `id`/`status` or object `action`, recorded as a `web_search` tool call note).
- `response_item` with `payload.type == "agent_message"` (validated for string `author`/`recipient` and array `content`; ignored as internal inter-agent coordination without exposing `encrypted_content`).
- Top-level `"inter_agent_communication_metadata"` (validated for object payload; ignored as coordination metadata and fast-skipped in `activity.rs`).

Malformed variants of each record type continue to mark transcripts incomplete. Added regression `codex_modern_reasoning_web_search_and_inter_agent_records_stay_complete` in `codex_list_tests.rs`. Shared macOS/Windows Rust implementation; verified on macOS arm64 (`cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test -p varyai-session-history --lib`: 333 passed, 0 failed, 6 ignored). Windows and remote CI remain pending.
