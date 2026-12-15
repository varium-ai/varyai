# Codex repeated usage snapshot investigation

## Pre-implementation coverage matrix

Baseline: `7aaa7a9b` on `codex/history-and-agent-fixes`, macOS arm64.
Inventory checked against `src/config/appConfig.tsx` and
`src-tauri/src/services/agent_connections.rs`. This task is limited to Codex
repeated-request accounting; no other Agent adapter is being changed.

| Agent / edition                       | Entry / native adapter                                        | Runtime / UI scope                                                                                                                | Verification                                                    |
| ------------------------------------- | ------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- |
| Codex desktop / CLI                   | Shared native rollout parser, importer and history projection | Deduplicate repeated cumulative snapshots when optional per-request usage is absent; keep raw journals and UI contracts unchanged | Four synthetic regressions passed; native acceptance unverified |
| Claude Code CLI                       | Claude JSONL                                                  | Unchanged                                                                                                                         | Not retested by this task                                       |
| Claude Desktop Code / Cowork          | Desktop JSONL                                                 | Unchanged                                                                                                                         | Not retested by this task                                       |
| Gemini CLI                            | Native journal                                                | Unchanged                                                                                                                         | Not retested by this task                                       |
| Grok Build CLI                        | Native journal                                                | Unchanged                                                                                                                         | Not retested by this task                                       |
| OpenCode desktop / CLI                | SQLite / JSON                                                 | Unchanged                                                                                                                         | Not retested by this task                                       |
| OpenClaw                              | Native journals                                               | Unchanged                                                                                                                         | Not retested by this task                                       |
| Hermes CLI                            | SQLite                                                        | Unchanged                                                                                                                         | Not retested by this task                                       |
| Pi / oh-my-pi CLI                     | Native billing journal                                        | Unchanged                                                                                                                         | Not retested by this task                                       |
| WorkBuddy domestic / international    | Native rawUsage                                               | Unchanged                                                                                                                         | Not retested by this task                                       |
| Qoder desktop / CLI                   | Native journal / codec                                        | Unchanged                                                                                                                         | Not retested by this task                                       |
| Doubao Work desktop                   | Native history                                                | Unchanged                                                                                                                         | Not retested by this task                                       |
| TRAE domestic / international desktop | Native history                                                | Unchanged                                                                                                                         | Not retested by this task                                       |
| Kimi CLI                              | Native turn usage                                             | Unchanged                                                                                                                         | Not retested by this task                                       |
| Qwen Code CLI                         | Native journal                                                | Unchanged                                                                                                                         | Not retested by this task                                       |
| ZCode desktop / CLI                   | Native projection                                             | Unchanged                                                                                                                         | Not retested by this task                                       |
| DeepSeek Harness                      | Native billing                                                | Unchanged                                                                                                                         | Not retested by this task                                       |
| T3 Code desktop                       | Native history                                                | Unchanged                                                                                                                         | Not retested by this task                                       |
| BosAgent CLI                          | Native billing                                                | Unchanged                                                                                                                         | Not retested by this task                                       |
| Historical GLM                        | Retired identity                                              | Unchanged                                                                                                                         | Not applicable                                                  |

Shared Rust logic applies on macOS and Windows without changing native adapters.
Windows-specific execution is explicitly skipped by the task instruction; Linux,
native desktop/CLI self-tests and remote CI remain unverified.

## Existing protection and remaining reproduction

Existing full-signature deduplication covers identical `total_token_usage` plus
`last_token_usage`, adjacent cross-limit notifications, same-source replays,
independently advancing cumulative lanes and legitimate counter resets. Existing
import cursors and request IDs also prevent reimporting an unchanged file.

The remaining candidate is a repeated cumulative snapshot whose optional
`last_token_usage` changes from missing to populated: the full signature changes,
so the parser adds the per-request usage a second time despite unchanged totals.
Only synthetic fixtures are used; the reported native conversation has not been
supplied or inspected.

The pre-fix focused run confirmed two failures: one request with 100 input tokens
became 200, and an incremental import with two real requests stored three rows
and 300 input tokens instead of two rows and 200 tokens. The two control tests
for resets/last-only events and conflicting populated last usage passed.

## Repair and compatibility

The parser now compares optional-last variants only against already-accounted
snapshots for the same source or the immediately preceding token event. Matching
totals with one missing/empty last-usage object are replay notifications, not a
second request. Populated conflicting last usage, last-only events, advancing
lanes and resets retain their previous behavior. A sparse reset that added no
usage cannot suppress a subsequent exact per-request event.

Legacy nonzero event ordinals remain stable even when their usage is suppressed,
preventing newly appended requests from colliding with previously imported
request IDs. Already-persisted duplicate rows and advanced historical cursors are
not automatically rewritten: historical correction still requires a separately
verified bounded repair or an explicit rebuild. No native file, provider payload,
credential, schema or UI contract is changed.

## Verification

Host: Darwin arm64, Rust 1.98.1, Node 24.11.0, pnpm 10.12.3. Initial checked
revision was `7aaa7a9b`; post-fix tests ran on its concurrent working tree after
the unrelated OpenClaw commit `1df38e8a`, including this task's parser and separate
regression module. No application was launched, installed or replaced.

- Pre-fix `CARGO_INCREMENTAL=0 cargo test --lib --manifest-path src-tauri/Cargo.toml services::session_usage_codex::duplicate_usage_tests -- --nocapture`: two passed, two failed as expected.
- Post-fix `CARGO_INCREMENTAL=0 cargo test --lib --manifest-path src-tauri/Cargo.toml services::session_usage_codex::`: 63 passed, zero failed, one ignored.
- `CARGO_INCREMENTAL=0 cargo fmt --check --manifest-path src-tauri/Cargo.toml`: passed.
- Scoped `git diff --check`: passed.

The four new regressions cover CLI/desktop source metadata, same/cross-limit
replays, missing/empty last usage in either order, cache buckets, history totals,
incremental sync and unchanged-source rescans, raw-source preservation, legacy
request IDs, counter resets, last-only events and conflicting populated counters.
Existing fork, archive, pagination, pricing and proxy-dedup tests also passed in
the Codex module. Native self-tests were not run. Full required frontend/backend,
strict Clippy, helper/audit and remote CI acceptance are left to the coordinator's
serialized final-tree checks; no all-Agent or cross-platform acceptance is claimed.
Focused logs: `/tmp/codex-duplicate-before.log`, `/tmp/codex-duplicate-after.log`,
`/tmp/codex-duplicate-fmt.log`.
