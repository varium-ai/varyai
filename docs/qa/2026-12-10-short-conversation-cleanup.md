# OpenCode recycling and short conversation selection

Date: 2026-12-10 (Asia/Shanghai). Base revision: `de578f326bfc383b4ce0b91761fc45ae94234e41` with existing BosAgent history redaction and audit notification changes preserved. The subsequent badge-refresh report adds a focused notification/UI fix on top of those changes. Host: macOS 15.3.1 arm64; Node 24.11.0, pnpm 10.12.3 and Rust 1.98.1.

## Reported behavior

The recording shows that **Select <2 turns** selected other Agents while OpenCode and Grok stayed unchecked. OpenCode eligibility was incorrectly conditional on the absence of its CLI. Grok's transcript renderer could mark a record incomplete for an unrenderable tool attachment; total turn counting then became unavailable even when native prompt indexes proved the conversation contained one completed prompt.

## Implementation

OpenCode now uses the existing Vary-only recycle index regardless of CLI installation. Selection, move, restore and purge operate on that local index; the native SQLite or legacy JSON history remains unchanged. The confirmation text explicitly identifies OpenCode, Hermes, OpenClaw and TRAE as Vary-only. This is not native OpenCode deletion or disk-space reclamation.

Grok validates native user prompt indexes separately from transcript display completeness. The indexes must begin at zero, be contiguous, have no unclosed turn, and match a complete, revision-stable event file and its summary count. Missing or gapped indexes, unknown events, forks, compaction, rewind, truncation and conflicting checkpoint counts do not establish a short conversation. When the native count is verified, unrenderable tool attachments no longer prevent short selection; the partial-transcript notice remains available.

The scan response now contains selected references and the number of records whose total turns could not be verified. The shared history UI displays selected and skipped counts for mixed results and explains skipped records even when there are no matches. It retains per-Agent errors, successful results from other Agents and stale-scan cancellation when changing Agent or project. The renderer accepts the previous array response as well. Feedback and confirmation text cover English, Simplified Chinese, Traditional Chinese and Japanese.

The pre-implementation [Agent matrix](agent-feature-coverage.md#short-conversation-selection-and-opencode-recycling-2026-12-10) covers frontend and backend inventory, including desktop/CLI, domestic/international variants and external OMP. Shared logic runs on macOS and Windows. Native acceptance is separate from synthetic verification.

## Delayed redaction badge refresh

A subsequent report showed a missing BosAgent redaction count. Read-only local inspection confirmed three redaction audit rows without supplied session IDs and one successfully persisted native correlation for the latest conversation. Older rows lacked a correlation. The history browser only refreshed on focus or explicit refresh, and native correlation completed after the audit-row notification. This left already-open cards stale.

A newly committed native correlation now emits the existing payload-free `security-audit-recorded` event after releasing its database lock. Duplicate links emit no notification. The open browser subscribes and coalesces signals over 200 ms, invalidating granted native history and route metrics. It unsubscribes and cancels pending callbacks when leaving the view. Existing title and transcript contents stay local and unchanged; the badge reports recorded upstream redaction findings, not edits to the local journal. No counts are fabricated for historical rows whose process-local correlation expired.

## BosAgent desktop title follow-up

The next screenshot exposed a different metadata source: BosAgent stores its sidebar titles in the selected profile's `host/sessions.json`, keyed by desktop project/session UUID; the OMP transcript has a separate native session ID. The reader now prefers the matching version-one work/OMP title and falls back to the visible current user input. It does not use another project's title. Missing, malformed, unsupported-version and duplicate registry entries fall back safely. Registry reads are bounded and reject symbolic-link artifacts.

The SDK packages older messages and a current user message into one text block. The BosAgent reader now recognizes only the complete, schema-validated envelope, projects its current user input for transcript and title fallback, and uses the same normalization for audit fingerprint correlation. Malformed envelopes and ordinary quoted text are preserved. Source messages, timestamps, models, tool records and journal bytes remain unchanged. Other Agent readers retain their existing projection.

The title registry is shown in the BosAgent reading path. Per the user’s explicit instruction, it follows the existing reading setting without a new authorization step. Both the original root scope and the temporary expanded-title scope are recognized, and discovery normalizes the latter to the stable root scope. Explicit opt-out and global pause remain effective. Legacy, domestic and international editions remain isolated. Tests cover title precedence, project identity, malformed/duplicate metadata, SDK text projection, unchanged request bytes, consent invalidation and unchanged native files.

## Regression evidence

The CLI-dependent OpenCode regression failed before removing the gate. The Grok regression failed with an unknown total instead of one verified turn. Two renderer regressions failed before accepting scan summaries and displaying skipped counts.

The disposable-home OpenCode test exercises legacy JSON, SQLite v1 and SQLite v2 through grants, list, short selection, move, restore and purge. It verifies global pause, excludes a two-turn record and an unsupported partial record, checks the structured scan summary and compares all native bytes before and after. The first test run exposed a fixture cleanup path that omitted OpenCode's database-bound grant scope; using the acquired scope fixed the fixture without changing production behavior.

Grok synthetic cases include an unrenderable tool attachment, an unrenderable checkpoint attachment, a completed one-turn conversation, two turns, missing completion, missing/gapped prompt indexes, unknown events, compaction, summary count conflict, checkpoint count conflict and an unterminated file. Renderer regressions exercise mixed OpenCode/Grok results and unverified-record feedback across the full history Agent inventory.

The badge regressions failed first for every history Agent and for the database notification path. After the fix, the focused renderer/inventory suite passed 200 tests. A synthetic notification test iterates all history Agent identities, checks exactly one signal for a new link, no signal for a duplicate and release of the extension connection. The renderer tests update a mounted card after a delayed attribution event without focus or manual refresh.

## Verification

Logs and test-first failures: `/tmp/vary-short-cleanup-checks/`. Focused commands include `pnpm exec vitest run tests/components/ExpandedHistory.test.tsx tests/config/agentFeatureCoverage.test.ts` and `cargo test --lib --manifest-path src-tauri/Cargo.toml session_manager::history::`.

| Check | Result |
| --- | --- |
| Focused frontend and inventory tests | Passed: 200 tests including badge refresh |
| Frontend full suite | Passed: 5,342 tests across 329 files |
| TypeScript, renderer build and frontend formatting | Passed |
| Production dependency audit | Passed |
| Development, DMG, Trae bridge, model default, Pi session, WorkBuddy auth, Doubao check-in, Agent rewards, CI policy and storage recovery helpers | Passed |
| Installed Qoder codec helper | Failed: codec unavailable |
| OpenCode three-store recycle regression | Passed |
| Grok prompt-count regression | Passed |
| Final history suite, Rust check, formatting and strict Clippy | Passed: 156 history tests, 19 ignored |
| Final Rust library after title and reading-setting follow-ups | 8,388 passed, one installed Qoder codec failure, 40 ignored |
| Integration before badge follow-up | 164 passed, three Profile Bundle failures involving Qwen restore/rollback and combined adapters |
| Full command after badge follow-up (`--no-fail-fast`) | Library: 8,384 passed, one Qoder failure, 40 ignored; integration: 164 passed, same three Profile Bundle failures |
| Title follow-up history/access suite, Rust check, formatting and strict Clippy | Passed: 265 tests, 19 ignored |
| Native macOS BosAgent title replay | Passed: three China-edition sessions, fourteen visible messages; native titles matched and source bytes unchanged |
| Full Rust after title follow-up | Same Qoder library failure and three Profile Bundle integration failures |
| Full Rust after reading-setting follow-up | Library: 8,388 passed, one installed Qoder codec failure, 40 ignored; the standard Cargo command stopped before integration targets |

No actual user conversation was moved, restored or purged. No application was launched, installed or replaced by this task. Windows native UI, the reported Windows Grok files, and remote CI remain unverified. A synthetic reproduction establishes the attachment/counting failure; it does not identify the precise incompleteness trigger in the Windows recording without its source files.

Read-only macOS Grok replay passed for two installed sessions and verified unchanged source bytes. Their verified turn counts were two and one. This is distinct from native Windows acceptance.

## Reading-setting follow-up

The user explicitly requested direct reading without a reauthorization dialog. The implementation now keeps the stable BosAgent transcript-root scope, recognizes the temporary root-plus-title-file scope, and normalizes that temporary scope during discovery. Global pause, explicit per-Agent opt-out and edition changes retain their existing behavior. The new regression failed against the expanded-scope implementation, then passed with both scopes, migration, pause, opt-out and another edition. The final focused history/access run passed 265 tests with 19 ignored. No user preferences were edited directly by this task.
