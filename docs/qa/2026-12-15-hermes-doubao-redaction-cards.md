# Hermes and Doubao Work redaction card attribution

## Audit of `1df38e8a` coverage

`1df38e8a` (`fix: defer stale headerless history redaction attribution`) updated
`redactions.rs` (`HEADERLESS_REQUEST_SKEW_MS = 3_000`, `Candidates::attributable_id`,
and retrying ambiguous / `inserted == 0` headerless findings) and verified six
official OpenClaw CLI captures plus synthetic in-memory `match_turns` checks across
`Agent::ALL`. In `docs/qa/2026-12-15-openclaw-redaction-cards.md`, both `hermes`
and `doubaowork` remained explicitly `Synthetic only; native pending`.

Auditing every native source and proxy/CDP session-ID path for `hermes` and
`doubaowork` identified real attribution defects outside `1df38e8a`:

1. **Hermes `state.db` active-session filtering (`readonly.rs`, `indexes.rs`)**:
   `indexes::sql` orders/dates Hermes sessions with
   `COALESCE(last_activity_at, ended_at, updated_at, started_at, created_at)`.
   Active sessions without `last_activity_at`/`updated_at` and with `ended_at IS NULL`
   retained `started_at`; once a session ran longer than 60s, `redactions::scan`
   (`e.modified >= since`) skipped it before inspecting `messages`.
2. **Hermes `state.db` missing `conversation_generations` (`indexes.rs`)**:
   `hermes_metadata` unconditionally `LEFT JOIN`ed `conversation_generations`, so
   preparing the scope query failed with `None` whenever that table was absent.
3. **Hermes affinity header `x-vary-hermes-session-id` (`gwk_*`) across non-`local:dm` / file sources (`proxy/security/`, `redactions.rs`, `indexes.rs`)**:
   Managed VaryAI Hermes providers set `session_affinity_header: x-vary-hermes-session-id`
   (`gwk_<24hex>`). Because `history_audit_session` returns `Ok(Some("hermes_gwk_..."))`,
   `inspect_as`, `http_restoration`, and `native_chat` skipped `history_turn`
   capture (`matches!(audit_session, Ok(None))`), and `redactions::match_turns`
   rejected `explicit_id != file.id`. Whenever `hermes_audit_scope` was `None`
   (forked `parent_session_id`, shared `session_key`, cron/non-`local:dm` scope,
   `sessions/*.jsonl`, or `sessions/session_*.json`), redaction cards stayed `0`.
4. **Hermes file timestamps & header IDs (`files.rs`)**:
   `hermes_export` (`sessions/session_*.json`) and Hermes JSONL (`sessions/*.jsonl`)
   only read string `"timestamp"`, dropping numeric Unix timestamps (`timestamp`,
   `ts`, `created_at`), and JSONL `header()` checked `"id"` / `"sessionId"` without
   `"session_id"`.
5. **Doubao Work official one-way `Redact` on new conversations (`services/doubao_work.rs`, `doubao_restoration.rs`)**:
   `audited_body` discarded `DoubaoTurn` whenever `!turn.reversible`, skipping
   `interceptResponse`, `observe_ack`, and `bind_session` for one-way `Redact`
   on brand-new conversations (`conversation_id = "0"` / absent with
   `local_conversation_id`). In addition, `observe_ack` only called `bind_session`
   inside `ForwardedTurns` (requiring `local_message_id` and `local_conversation_id`),
   and `DoubaoTurn` never set `history_turn` when `local_session` was `None`.
6. **Doubao Work `assignment.md` + `trajectory.jsonl` timestamp loss (`doubao.rs`)**:
   `merge_requests` checked `remaining.next().is_some_and(|r| r.text == t.text)`
   when `trajectory.jsonl` contained both user and assistant turns without copying
   `r.at` onto `t.at`, leaving user turns undated (`""`) so `match_turns`
   returned `None` once an assistant reply existed.
7. **Doubao Work HTTP proxy `audit_session_id` prefix (`proxy/security/mod.rs`)**:
   `audit_session_id` omitted `AppType::DoubaoWork`, producing unprefixed IDs
   where `usage::audit_prefix(Agent::DoubaoWork)` and `gateway_redactions`
   require `doubaowork_`.

## Pre-implementation per-Agent matrix

Shared `APP_IDS`, `Agent::ALL`, and `glm` inventories remain unchanged except for
the scoped `hermes`, `doubaowork`, and shared `audit_session_id` /
`should_capture_history_turn` / `redactions.rs` paths below. Windows-specific
checks are excluded by request.

| Agent              | Entry points / adapters                                                              | Runtime and UI                                                                                                              | Verification                          |
| ------------------ | ------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------- | ------------------------------------- |
| `claude`           | Existing CLI/native/proxy readers                                                    | Unchanged (`should_capture_history_turn` retains headerless behavior)                                                       | Pending shared run                    |
| `claude-desktop`   | Existing desktop/native/proxy readers                                                | Unchanged                                                                                                                   | Pending shared run                    |
| `codex`            | Existing CLI/desktop/native/proxy readers                                            | Unchanged                                                                                                                   | Pending shared run                    |
| `gemini`           | Existing CLI/native/proxy readers                                                    | Unchanged                                                                                                                   | Pending shared run                    |
| `grokbuild`        | Existing CLI/native/proxy readers                                                    | Unchanged                                                                                                                   | Pending shared run                    |
| `opencode`         | Existing CLI/native/proxy readers                                                    | Unchanged                                                                                                                   | Pending shared run                    |
| `openclaw`         | Existing CLI/desktop/JSONL/SQLite/proxy readers                                      | Unchanged (`1df38e8a` behavior preserved)                                                                                   | Pending shared run                    |
| `hermes`           | `state.db`, `sessions/*.jsonl`, `sessions/session_*.json`, proxy/HTTP                | Active `state.db` scan bump, optional `conversation_generations`, `hermes_gwk_*` turn attribution, numeric ts               | Pending execution (after #22 release) |
| `pi`               | Existing CLI/native/proxy readers                                                    | Shared `should_capture_history_turn` retains existing Pi/OMP behavior                                                       | Pending shared run                    |
| `omp`              | Existing external Pi-compatible/native/proxy readers                                 | Unchanged                                                                                                                   | Pending shared run                    |
| `workbuddy`        | Existing China desktop/native/proxy readers                                          | Unchanged (double-prefix guard in `audit_session_id` preserves existing IDs)                                                | Pending shared run                    |
| `workbuddy-ai`     | Existing international desktop/native/proxy readers                                  | Unchanged                                                                                                                   | Pending shared run                    |
| `qoder`            | Existing CLI/desktop/native/proxy readers                                            | Unchanged                                                                                                                   | Pending shared run                    |
| `doubaowork`       | Desktop CDP (`doubao_work.rs`), `assignment.md` + `trajectory.jsonl`, catalog, proxy | One-way `Redact` ACK binding, direct `SSE_ACK` bind, headerless fallback, `merge_requests` timestamps, `doubaowork_` prefix | Pending execution (after #22 release) |
| `trae`             | Existing China desktop/native/proxy readers                                          | Unchanged                                                                                                                   | Pending shared run                    |
| `trae-intl`        | Existing international desktop/native/proxy readers                                  | Unchanged                                                                                                                   | Pending shared run                    |
| `kimi`             | Existing CLI/native/proxy readers                                                    | Unchanged                                                                                                                   | Pending shared run                    |
| `qwen`             | Existing CLI/native/proxy readers                                                    | Unchanged                                                                                                                   | Pending shared run                    |
| `zcode`            | Existing CLI/desktop/native/proxy readers                                            | Unchanged                                                                                                                   | Pending shared run                    |
| `deepseek-harness` | Existing desktop/native/proxy readers                                                | Unchanged                                                                                                                   | Pending shared run                    |
| `t3code`           | Existing desktop/native/proxy readers                                                | Unchanged                                                                                                                   | Pending shared run                    |
| `bosagent`         | Existing desktop/native/proxy readers                                                | Unchanged                                                                                                                   | Pending shared run                    |
| `glm`              | Historical compatibility identity; no native history reader                          | Unchanged                                                                                                                   | Not a current `Agent::ALL` identity   |

## Isolation regressions found during review

- A known Hermes affinity owner must exclude an unrelated file transcript even
  when it repeats the same prompt within the correlation window. The regression
  returned `foreign` before the fix; the repaired scan keeps the finding pending.
- A Doubao turn with an established numeric server conversation must reject a
  different numeric ACK before consuming its one-shot binding. The regression
  failed before the fix; valid matching ACKs still bind afterward.
- The CDP fixture now includes malformed JSON, repeated ACKs and a foreign local
  conversation ACK. Responses remain byte-for-byte unchanged for one-way redact.
- Duplicate direct/history links count once after closing and reopening the audit
  database. Audit-only and other-Agent rows do not inflate either Agent's badge.
- The renderer fixture switches masked/plain transcripts and reopens both Agents
  in English, Simplified Chinese, Japanese and Traditional Chinese.

## Verification

Host: macOS 15.3.1 (24D70), Rust 1.98.1, Node 24.11.0, pnpm 10.12.3.
Changes were checked in the shared working tree, first over `00193a81`, then over
the rebased pricing revision `b103de42`. Every Cargo invocation used
`CARGO_INCREMENTAL=0`; Cargo and staging ownership were serialized by the coordinator.

- `cargo test --lib --manifest-path src-tauri/Cargo.toml hermes_doubao_tests`:
  9 passed before the rebase, including isolated subprocess audit persistence.
- `cargo test --lib --manifest-path src-tauri/Cargo.toml doubao`: 67 passed,
  3 ignored on the rebased tree, including the new CDP transport regression.
- `cargo test --lib --manifest-path src-tauri/Cargo.toml session_manager::history::redactions`:
  29 passed, 4 ignored on the rebased tree, including committed gateway events
  across the shared Agent inventory.
- `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` and
  `cargo fmt --check --manifest-path src-tauri/Cargo.toml`: passed after repair.
  Vendored Wry deprecation warnings remain outside the application crate.
- `pnpm test:unit`: 346 files / 6,361 tests passed before the rebase.
- `pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check`, scoped test
  Prettier and `pnpm audit --prod`: passed before the rebase.
- `pnpm test:doubao-history`: 8 passed. Adjacent renderer checks: 19 passed.
- On the rebased tree, `pnpm typecheck`, the 19 adjacent renderer tests,
  `pnpm test:doubao-history` (8), `pnpm test:doubao-checkin` (16) and
  `pnpm audit --prod` passed again.

Each production defect was staged from its exact file sections, committed
separately and immediately pushed normally on `codex/history-and-agent-fixes`.
Every push reported local/upstream divergence `0 / 0`; no branch, worktree or PR
was created. Known-owner Hermes isolation is commit `ce80e339`; established
Doubao server ACK isolation is commit `900038d6`.

The first expanded Doubao rebuild exhausted disk space. Only regenerable local
`target/debug/deps` artifacts were reclaimed. The retry was stopped for the
coordinator's Git reconciliation; the subsequent rebased run passed.

These are synthetic adapter/transport/history tests, not live Hermes or installed
Doubao desktop acceptance. No application was launched or replaced. Windows-only
checks are excluded by request; Linux, Windows, native UI and exact-revision remote
CI remain separate acceptance requirements. The pricing worker's broad rebased
checks reported unrelated Hermes installer, Qoder codec, Codex purge, ZCode preview
and `profile_bundle` failures; those are not silently treated as passed here.

## Final local and remote verification

Final production code was committed through `900038d6`, followed by regression
fixtures `63448f93` and formatting-only repair `2ce0e612`. Reordering the fixture
functions for precise per-bug staging accidentally retained one extra blank line;
the three backend CI logs for run `49533207994` confirmed this rustfmt failure.
The blank line was removed and `cargo fmt --check` passed before pushing
`2ce0e612`; earlier cancelled/failed runs are not acceptance for this revision.

- Final renderer rerun: 346 files / 6,361 tests passed; renderer build and format
  passed. TypeScript, production audit and all applicable helper suites passed
  except the installed Qoder codec helper (2 passed, 1 failed with
  `qoder_codec_unavailable`). No Qoder code was changed in this work.
- `cargo check`: passed. Broad Hermes filter: 107 passed, 1 failed in the
  unrelated official-installer command assertion.
- Full `cargo test --no-fail-fast`: library 8,632 passed, 5 failed, 57 ignored;
  integrations 164 passed, 3 failed. No Hermes/Doubao card regression failed.
- Library failures: Hermes installer assertion, installed Qoder SDK codec,
  native-subscription browser callback, Codex purge identity and ZCode missing
  preview. Integration failures are the three `profile_bundle` cases reported
  separately by the pricing worker. Assertions were not weakened or disabled.
- Final Rust formatting passed. The previously verified strict Clippy result
  covers unchanged production code; later edits only reorder fixtures, remove
  the blank line and update this report.

Local logs: `/tmp/agy-full-cargo.log`, `/tmp/agy-final-unit.log`,
`/tmp/agy-check.log`, `/tmp/agy-clippy.log`, `/tmp/agy-redactions.log`,
`/tmp/agy-doubao.log`. Exact-revision CI after the formatting repair/report update
is pending; this is not a passing all-platform acceptance claim.

## CI follow-up: installer command contract

Run `49534411084` failed on Linux because the installer assertion expected
`&& bash` immediately after download, before the newly added UV environment
defaults. The Windows WSL assertion had the same obsolete expectation. Both now
compare the entire expected command, including official URL, secure temporary
file cleanup, curl deadlines, `UV_HTTP_TIMEOUT="${UV_HTTP_TIMEOUT:-120}"`,
`UV_CONCURRENT_DOWNLOADS="${UV_CONCURRENT_DOWNLOADS:-4}"` and non-interactive bash.
The expected command is an independent test literal, not the production constant.
Existing no-pipe/no-pip checks remain. Shared POSIX lifecycle and WSL roundtrip
tests also enforce this exact command on every host.

The failing installer test was reproduced locally before repair. After repair,
`CARGO_INCREMENTAL=0 cargo test --lib --manifest-path src-tauri/Cargo.toml hermes_`
passed 95 tests on macOS. Windows native WSL execution awaits the pushed CI run;
no installer was executed by these string-contract tests.

## CI follow-up: isolated Hermes native home

The Windows child-process log identified a missing physical session row at
`redactions` test line 406, not an audit timeout. Clearing `HERMES_HOME` selected
Windows' real `%LOCALAPPDATA%/hermes`, while the fixture wrote `<temp>/.hermes`.
The subprocess now explicitly sets `HERMES_HOME` to the isolated fixture and
asserts the native history discovery root equals that directory before granting
access. Existing gateway, count, stale-session and cross-session checks remain.
The repaired Hermes/Doubao fixture suite passed 9/9 on macOS; native Windows
acceptance remains pending the new exact-revision CI.

## CI follow-up: isolated Doubao platform data root

The Windows child log failed while unwrapping the missing Doubao consent scope
at test line 611. The fixture had selected its Linux path on Windows, while the
native reader correctly searched `<temp>/AppData/Local/DoubaoWork/User Data`.
The fixture now has an explicit Windows branch, fixes `LOCALAPPDATA` and
`XDG_DATA_HOME` in the subprocess, and asserts the discovered root matches the
fixture before granting access. The audit persistence and exactly-one-redaction
assertions remain unchanged. The fixture suite passed 9/9 on macOS with both
native-home assertions enabled.

The original macOS CI job was cancelled when the repair was pushed, not passed.
Local macOS Hermes-filter verification passed 95/95 before fixture changes and
the final fixture suite passed 9/9 afterward. An additional stricter-than-CI
`cargo clippy --tests -- -D warnings` reported 20 existing test-code lints in
other files; these were not suppressed. The required production Clippy and new
exact-revision remote results are recorded separately.

## CI follow-up: independent renderer locale budgets

The frontend log for `49544973292` reported the combined four-language card test
exceeding Vitest's default 5,000 ms timeout under the full CI load. The fixture
now uses `it.each` with independent English, Simplified Chinese, Japanese and
Traditional Chinese cases. Each case retains both Agents' masked/plain badges,
all transcript-switch and reopen assertions, and the unchanged default timeout.
No timeout override or reduced assertion set was introduced.

On macOS, `pnpm typecheck`, scoped Prettier and the three-file adjacent renderer
suite passed (22 tests, including all four locale cases). This test-only repair
requires fresh exact-revision CI; prior failed runs do not validate the change.
