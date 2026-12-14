# Claude accounting P1 67–63

Baseline: `42c56701`, shared `codex/history-and-agent-fixes` working tree,
macOS arm64. Only temporary files and in-memory databases are used. No native
application, production database, browser, push or release is exercised.

## Coverage and scope

The shared history projection is used by every backend `Agent::ALL` entry.
The status admission and cross-source deduplication change apply to every entry
below, with the existing Agent/session ownership checks. Protocol adapters,
forwarding, native importers and the global request-success policy are unchanged.
The same Rust implementation serves macOS and Windows. Desktop/CLI and edition
acceptance are separate from the synthetic common projection regression.

| Agent / editions | Entry and adapter | Runtime and UI | Verification |
| --- | --- | --- | --- |
| Claude Code CLI | Project JSONL, attributed proxy ledger | Observed failed-request consumption retained in history | New failed/cancelled, native duplicate and fallback tests; native pending |
| Claude Desktop Code / Cowork / Chat | Separate native reader, attributed ledger | Same shared ledger projection; format unchanged | All-Agent fixture; native pending |
| Codex CLI / Desktop | Rollout, attributed ledger | Same shared projection; format unchanged | All-Agent fixture; native pending |
| OpenCode CLI / Desktop | SQLite / legacy, attributed ledger | Same shared projection; format unchanged | All-Agent fixture; native pending |
| Grok Build | Existing adapter and ledger | Same shared projection; format unchanged | All-Agent fixture; native pending |
| Pi / OMP | Separate roots and readers | Same shared projection; format unchanged | All-Agent fixtures; native pending |
| Gemini | Existing JSON / JSONL reader | Same shared projection; format unchanged | All-Agent fixture; native pending |
| Hermes | Existing SQLite reader | Same shared projection; format unchanged | All-Agent fixture; native pending |
| OpenClaw | Existing native reader | Same shared projection; format unchanged | All-Agent fixture; native pending |
| Qoder domestic / international / CLI | Existing separate native sources | Same shared projection; format unchanged | All-Agent identity fixture; native editions pending |
| WorkBuddy China / International | Separate identities and native readers | Same shared projection; format unchanged | Both identity fixtures; native pending |
| TRAE China / International | Separate identities and native readers | Same shared projection; format unchanged | Both identity fixtures; native pending |
| DeepSeek Harness CLI / Desktop | Existing native reader | Same shared projection; format unchanged | All-Agent fixture; native pending |
| Doubao Work | Existing account history adapter | Same shared projection; format unchanged | All-Agent fixture; native pending |
| Kimi CLI / Desktop | Existing wire reader | Same shared projection; format unchanged | All-Agent fixture; native pending |
| Qwen | Existing native reader | Same shared projection; format unchanged | All-Agent fixture; native pending |
| ZCode CLI / Desktop | Existing native binding | Same shared projection; format unchanged | All-Agent fixture; native pending |
| T3 Code | Existing Codex binding | Same shared projection; format unchanged | All-Agent fixture; native pending |
| BosAgent domestic / international | Existing native reader | Same shared projection; format unchanged | All-Agent identity fixture; native editions pending |
| Historical GLM | No managed native history adapter | Unchanged, no invented entry | No new acceptance |

## 67: failed sessions with recorded consumption

Confirmed defect: `history::usage::lookup_for_sessions` admitted only HTTP 2xx
rows. A 499 or 500 row with recorded input/output/cache usage and a positive
recorded bill therefore produced no history metrics or cost. The first regression
failed before the change (`None` instead of input `17`).

Repair: admit failed proxy rows only when at least one token dimension is positive
or the recorded bill is positive. A zero-usage, zero-cost error remains unknown.
Keep positive recorded bills authoritative; an unpriced token record gets tokens
without an invented dollar amount. Deduplicate overlapping native imports against
these admitted proxy rows with the existing fingerprint policy. The global
request-completion filter retains its old behavior. No stored row or actual
request success/failure status is rewritten.

Synthetic coverage: partial 500 and cancelled 499 usage; all four token dimensions;
zero-usage error omission; positive bill without tokens; unpriced tokens; Agent and
session isolation for all 22 managed history identities; native/proxy overlap
counted once; global filter unchanged. Original PC 0.5.0 attachments have not been
read, so a native replay remains pending.

## 66: transcript and billing scope

Audit: Claude transcript loading follows the active `parentUuid` chain, excluding
sidechains and stopping at compact boundaries. The accounting importer aggregates
billable assistant messages over the source file by response ID, including actual
work outside the current displayed branch. These are different scopes. Removing
charges merely because the corresponding response is no longer on the active
branch would discard real spend. No original fixture establishes whether the
reported mismatch is a stale display, branch total or lifetime-total expectation.
Skipped without a behavior change; obtain the original journal and desired scope.

## 65: subagent scope

Audit: the importer discovers both `SESSION_ID/subagents/*.jsonl` and workflow
subagent files, keeps billable messages without requiring a final stop reason,
and imports their native `sessionId`. The history body excludes `isSidechain`.
The native fallback also excludes sidechains. Parent-only versus inclusive family
billing is not specified by the title. Do not infer parent ownership or duplicate
costs from a directory name alone. Skipped pending a fixture showing parent and
child IDs and the expected separately displayed versus family totals.

## 64: successful proxy request attribution

Audit: direct and routed accounting accept explicit client session IDs, validate
conflicting carriers and distinguish Agent identities. Claude metadata user IDs
containing `_session_` and explicit session headers are supported. Child-agent
headers and auxiliary requests deliberately do not inherit main-session identity.
The existing trace regressions cover exact attribution and conflicting/missing
IDs. A native response ID by itself does not establish which orphaned proxy row
belongs to a conversation, especially across providers and native retries.
Skipped without fuzzy prompt/time-based matching. Need the original request's
sanitized identity carriers, ledger identity and native response/session binding.

## 63: native token fallback

Already implemented: `build_card` invokes
`readonly::standard_card_usage(Agent::Claude, ...)`, reads the full bounded
journal and populates `native_usage`; `usage::native` fills absent token metrics
without adding native totals to ledger totals. The existing multi-format test
covers duplicate response IDs. Added an end-to-end card-to-metrics fixture with
all four counters and no ledger, then a recorded ledger bill to verify precedence.
No duplicate production implementation. Large, malformed or unsupported journals
may intentionally omit fallback instead of displaying a partial total. Exact
attachment and native Windows/macOS replay remain pending.

## Magpie comparison

Read-only reference pinned to
`yetone/magpie@bbfa00e5f912aefb2fc9c9f43fe3ba3c3b0a604b`,
`internal/sessions/claude.go`, `cc_usage.go` and `claude_usage.go`.
Magpie tracks message revisions with compatible request IDs and retains recorded
consumption independently of a completed stop reason. It does not justify
inventing session ownership for requests without a reliable identity. No source
or private native data is copied into fixtures.

## Verification

Checked on macOS arm64 with Rust 1.98.1 and pnpm 10.12.3, against the final
shared working-tree source changes (not the isolated release checkout).
`CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`
was used to reuse existing build products within the disk budget.

- Test-first red: one failed (missing input 17); then all four new tests passed.
- `pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check`: passed.
- `pnpm test:unit`: 339 files, 6,132 tests passed.
- `pnpm audit --prod`: no known vulnerabilities.
- `cargo fmt --check`, `cargo check`, strict `cargo clippy -- -D warnings`: passed.
- `cargo test --lib`: 8,548 passed, 1 failed, 54 ignored. Failure:
  installed Qoder codec unavailable (existing environment-dependent check).
- Development, CI policy, macOS DMG, TRAE bridge, model-default, Pi session,
  WorkBuddy auth/history, Doubao check-in, agent rewards and shared-v23 recovery
  helper suites passed. Installed Qoder codec helper failed with
  `qoder_codec_unavailable`; no codec repair is included.
- Integration remainder was run with only the already-observed installed Qoder
  library test skipped so integration targets can execute. This is a remainder
  run, not a passing unmodified full test command. Library remainder: 8,548
  passed, 54 ignored, 1 filtered. The profile-bundle integration target has
  30 passed and 3 failed: Qwen apply/undo and current-supplier expectations.
  Cargo stops at this target, so later integration targets are not accepted.

Required full library acceptance is incomplete because of the codec failure.
Original attachments, native platform acceptance and remote Linux/Windows/macOS CI
remain unverified. No push or all-Agent native acceptance is claimed.
