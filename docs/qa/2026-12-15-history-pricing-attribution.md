# History pricing and model attribution

## Scope and evidence

The reported titles are **DeepSeek-V4.1-Flash has tokens but no model cost**
and **A multi-model session shows one model but adds multiple model costs**.
The coordinator confirmed the report concerns Claude Code conversation history.
Gateway-only history wire contracts remain unchanged; native cards can still use
the matched gateway billing ledger as their authoritative cost source.
Original attachments are not available to this worker and remain unverified.
Only synthetic fixtures are used. No installed application is launched.

The official pricing page, retrieved on 2026-12-15 at
<https://api-docs.deepseek.com/quick_start/pricing>, identifies `deepseek-flash`
as served by `DeepSeek-V4.1-Flash-1214`. Its version label is not a new tariff.
The existing configured tariff is reused, not replaced or hard-coded. The page
distinguishes peak/off-peak rates; historical timestamp-specific billing is not
reconstructed from a current catalog. Recorded positive native/proxy bills remain
authoritative. Unknown versions/providers without a supported mapping stay unpriced.

## Pre-implementation coverage matrix

Each entry uses the shared history list and source-label UI. Native adapters below
remain separate; shared projection is not native end-to-end acceptance. The change
has no enabled/disabled security policy and does not modify request/response data.

| Agent | Native usage entry / adapter | Runtime and UI plan | Verification plan |
| --- | --- | --- | --- |
| Claude Code | standard JSONL usage | preserve all recorded models; catalog savings | synthetic shared + adapter regressions |
| Claude Desktop | standard JSONL / index | same, preserve native bill | synthetic shared; live unverified |
| Codex | per-request journal | preserve request boundaries and models | synthetic shared; existing journal regressions |
| Gemini CLI | JSON / journal | normalized fresh/cache counters | synthetic shared; existing adapter regressions |
| Grok Build | native + ledger | show only evidenced models | synthetic shared; live unverified |
| OpenCode desktop/CLI | v1/v2 SQLite / legacy | collect all bill model identities | synthetic v1/v2; legacy live unverified |
| OpenClaw | native usage | preserve native bill and models | synthetic shared; live unverified |
| Hermes | native + ledger | show only evidenced models | synthetic shared; live unverified |
| Pi | native usage | preserve native bill and models | synthetic shared; live unverified |
| OMP | native usage | preserve native bill and models | synthetic shared; live unverified |
| WorkBuddy | native usage / ledger | preserve currency and bill | synthetic shared; live unverified |
| WorkBuddy AI | native usage / ledger | preserve currency and bill | synthetic shared; live unverified |
| Qoder | standard usage | models and catalog savings | synthetic shared; live unverified |
| Doubao Work | native index / ledger | no inferred usage or currency | synthetic shared; live unverified |
| Trae domestic | native index / ledger | no invented prices | synthetic shared; live unverified |
| Trae international | native index / ledger | no invented prices | synthetic shared; live unverified |
| Kimi CLI | standard usage | models and catalog savings | synthetic shared; live unverified |
| Qwen CLI | standard usage | models and catalog savings | synthetic shared; live unverified |
| ZCode | native index / ledger | resolve recorded aliases only | synthetic shared; live unverified |
| DeepSeek Harness | native per-step usage | version label tariff alias; all models | synthetic native/shared; live unverified |
| T3 Code | Codex journal / aliases | resolve aliases per model | synthetic shared; live unverified |
| BosAgent | Pi-compatible usage | preserve native bill and models | synthetic shared; live unverified |
| GLM legacy ID | no managed history Agent | unchanged pricing lookup only | no native acceptance claimed |

All logic is platform-neutral. macOS is the local host; Windows-only checks are
explicitly skipped at the user's request. Linux and Windows native acceptance and
live self-tests remain unverified. Missing native token/model evidence is not
filled from configuration or a guessed price.

## Billing evidence boundary review

The continuation review on macOS, based on `1df38e8a` plus the pricing working
tree, identified three regression cases requiring backend verification before
acceptance:

- A mutable routing-group alias currently resolves to today's preview member
  for pricing. This is not historical served-model evidence. The new regression
  requires unknown historical costs and savings to remain absent while labels,
  recorded native bills and token counts remain available, for every history
  Agent. Immutable direct-model identities remain eligible for catalog estimates.
- A zero-cost ledger row can be estimated from catalog tokens and then replace
  a positive native bill. A new all-Agent regression requires preserving that
  native bill unless a positive recorded gateway bill is available.
- Ledger savings inferred from a catalog must select the request's recorded
  prompt-context tier, rather than the untiered base rate. A new regression
  preserves the recorded bill while checking this savings boundary.

These tests were added before implementation. Their Cargo red/green runs and
the fixes remain pending the coordinator's exclusive Cargo slot release; they
must not be reported as passed yet. Native cache savings are catalog-based
counterfactual estimates, not an actual supplier discount or an invoice replay.
Current configured prices do not establish historical peak/off-peak rates,
promotions, subscription charges or currency conversion.

Continuation renderer verification passed: `pnpm typecheck`,
`pnpm build:renderer`, `pnpm format:check`, and `pnpm test:unit --
tests/components/HistoryModelAttribution.test.tsx` (the script ran the complete
suite: 345 files / 6,329 tests). The official DeepSeek pricing page was retrieved
again successfully and still identifies `deepseek-flash` as
`DeepSeek-V4.1-Flash-1214`. No staging, commit or Cargo command was run while the
parallel Codex duplicate-usage worker held the exclusive slot.

## Verification

Host: macOS (Darwin), Node 24.11.0, pnpm 10.12.3, Rust 1.98.1.
Checked pricing working-tree changes based on `77d7e9cc`, alongside the time and
scroll workers' changing files; their edits are not part of this worker's commit.

Test-first evidence: the new frontend fixture failed because only the latest
model appeared; three of four initial backend fixtures failed on absent served
version pricing and missing model lists. The first eight implemented backend
regressions passed, covering all 22 history Agent projections, unknown pricing,
positive recorded bill preservation, cache savings, request-boundary tiers,
DeepSeek native steps, and OpenCode v1/v2/shared SQLite model/bill preservation.
An added Claude native fixture initially used a non-UUID ID and correctly failed
discovery; the fixture now uses a canonical synthetic UUID, with final rerun
delegated to the shared Cargo verification slot.

Final frontend checks: `pnpm typecheck` passed; `pnpm build:renderer` passed;
`pnpm test:unit` passed 344 files / 6,328 tests. `pnpm format:check` passed,
and the new frontend test file was checked separately with Prettier. Earlier
full-suite/typecheck failures occurred during concurrent time/scroll edits;
the final reruns supersede those intermediate results.

Helper checks passed: `test:dev`, `test:macos-dmg`, `test:trae-bridge`,
`test:model-default`, `test:pi-session`, `test:workbuddy-checkin-auth`,
`test:workbuddy-history`, `test:doubao-checkin`, `test:agent-rewards`,
`test:qoder-history`, `test:doubao-history`, CI-policy Node tests and shared-v23
recovery Python tests. `pnpm audit --prod` found no known vulnerabilities.
`pnpm test:qoder-codec` failed its installed codec preservation test with
`qoder_codec_unavailable`; that unchanged external codec dependency remains a gap.

Cargo check, strict Clippy, formatting, full library/integration tests and the
final Claude fixture rerun are coordinated centrally after the time worker's
last Rust edits; final results must be appended before claiming acceptance.
No Windows-only tests, remote CI, installed native self-tests, installer,
signing or release validation were performed. No push is authorized.

## Independent billing review continuation

Review base: `8ab3de3a` on `codex/history-and-agent-fixes`, with the inherited
uncommitted pricing changes and other workers' separate files preserved. Host:
Darwin 24.3.0, Node 24.11.0, pnpm 10.12.3, Rust 1.98.1. Windows-specific execution
is excluded by request; no installed application, Lark, branch, worktree or PR
was created or changed.

Two new frontend regressions failed before the repair: a recorded single-model
supplier was overwritten by an unrelated gateway route, and a decorated
single-model list lost its supplier when the legacy primary model was present.
The renderer now prefers the recorded model list and its supplier suffix.
The four focused suites pass with 18 tests, and the full renderer suite passes
346 files / 6,337 tests. Typecheck, renderer build, format check, the separate
new-test Prettier check and production dependency audit pass. The renderer build
retains its existing `ui-sessions`/`ui-security` circular chunk warning.

All eleven public helper suites and the CI-policy Node suite pass. The installed
Qoder codec suite again passes two tests and fails one with
`qoder_codec_unavailable`; no assertions or checks were disabled. The official
DeepSeek pricing page was retrieved again and confirms the documented version
mapping and off-peak distinction.

A new all-Agent backend regression also checks that a mixed ledger total,
containing both a positive recorded row and a catalog-estimated zero row, cannot
overwrite a positive native bill. Its red/green run and final backend checks
remain pending the explicitly serialized Cargo slot; Cargo and the staging area
have not been used by this continuation yet.

### Serialized backend verification and restoration

The independent run completed on `16cc8963` plus the pricing working tree:
all 12 pricing regressions and all 26 shared history-usage tests pass, including
the corrected Claude UUID fixture and the new mixed-ledger native-bill case.
The documented DeepSeek lookup and OpenCode v1/v2/shared SQLite preservation
tests pass separately. Cargo check, strict Clippy, Cargo formatting and diff
whitespace checks pass with `CARGO_INCREMENTAL=0`.

The complete library and aggregate Cargo runs each report 8,630 passed, six
failed and 57 ignored. Failures are the Hermes installer expectation, installed
Qoder codec, Doubao foreign acknowledgement, Hermes affinity ownership, Codex
purge and ZCode missing preview. Explicit integration targets finish with 164
passed and three `profile_bundle` failures: added-Agent adapters, current
supplier selection and combined file-based apply/undo. These failures are not
suppressed and full backend acceptance remains incomplete.

Before resolving the concurrent remote update, all tracked diffs and untracked
files were backed up and stashed. The branch was rebased onto `a94879ce`, both
readonly source merges were reviewed, every other stashed tracked file and all
untracked files were checked byte-for-byte, and the stash was retained for
recovery. The DeepSeek and multi-model commits were pushed normally and the
local/remote divergence count was verified as `0 / 0`.

Mutable routing-group pricing is committed separately: display labels remain
available but a current preview member is no longer historical pricing evidence.
The all-Agent regression preserves recorded positive bills, cache counts and
unknown costs instead of inventing a historical tariff. Native acceptance and
remote CI remain unverified; Windows-specific execution is skipped by request.

The native-bill priority fix is isolated from the group lookup change. A positive
native bill survives estimated, incomplete or mixed recorded/estimated ledger
totals; an entirely positive recorded ledger remains eligible to replace it.
The new mixed-ledger fixture failed with `0.1251` replacing `12.345` before the
repair and passes afterward for every history Agent. The rebased usage suite
passes all 26 tests. The unrelated full-suite failures listed above remain open.

Native cache-savings estimates are isolated in their own commit. They sum only
supported cached-read tokens against configured input/cache-read prices, retain
recorded bills and payload bytes, and omit unknown or aggregate-only tiered
estimates. Request-boundary events select their own tier. The rebased shared
suite passes all 26 tests, including all-Agent projections and native Claude and
DeepSeek synthetic fixtures; this is not live native invoice acceptance.

Ledger cache savings select the recorded request's complete prompt-context
tier, including fresh, cached-read and cached-write input. Empty pricing-model
fields fall back to the recorded served model. The regression retains the
positive recorded bill and verifies `0.00036` savings rather than the base-tier
value. This repair is committed independently from native aggregate savings.
