# Context pricing and recurring catalog refresh

Pre-implementation inventory: frontend APP_IDS, backend Agent::ALL, native usage
importers, request logger and history readers. Baseline is the current working
tree based on d46f68f4. Scope: persist explicit context thresholds from models.dev,
charge each request at the highest threshold strictly exceeded by its prompt
(including cached input), recalculate recorded estimates, and refresh enabled
catalog selections while the app stays open. Preserve manual prices and disabled
sync, retain the last successful catalog on failure, and bound refresh retries.

| Agents / native entries | Accounting adapter | Required behavior and verification |
| --- | --- | --- |
| Codex CLI/Desktop | Request logger, cumulative rollout delta importer, native history | Per-request tiers, no tier based on session aggregate; request-boundary regression passed; real local ledger repriced (see results below) |
| Claude Code CLI; Claude Desktop Code/Cowork | Request logger, assistant usage/linked journals | Fresh-input/cache accounting; tier regressions; aggregate-only native fallback must not guess tiered costs |
| Gemini CLI | Request logger and native usage importer | Inclusive input normalized once; shared tier regression |
| Grok Build CLI | Request logger and native usage importer | Inclusive input normalized once; shared tier regression |
| OpenCode CLI/Desktop | Request logger and native usage importer | Recorded authoritative native cost retained; shared tier regression |
| OpenClaw | Gateway/native billing JSONL/SQLite | Recorded native billing retained; aggregate-only fallback must not guess tiered costs |
| Hermes CLI/profiles | Request logger and native SQLite model counters | Native recorded USD retained; aggregate-only fallback must not guess tiered costs |
| Pi CLI; OMP CLI; BosAgent legacy/China/International | Request logger and native journal usage importer | Per-request tier calculator; recorded native USD retained |
| WorkBuddy China/International desktop/CLI | Request logger, journal costs and native credits | Native credits and billed USD retained; shared tier regression |
| Qoder desktop/CLI editions | Request logger and native usage | Native credits/counters retained; aggregate-only tier estimates not guessed |
| Doubao Work desktop | Native desktop and gateway observations | Attributed request accounting only; no account-credit substitution |
| TRAE China/International IDE/SOLO | Native bridge/gateway observations | Attributed request accounting only; inclusive/fresh semantics preserved |
| Kimi CLI/Desktop; Qwen CLI; ZCode desktop/CLI | Request logger/native counters | Shared tiers; aggregate-only tier estimates not guessed |
| DeepSeek Harness desktop/CLI; T3 desktop | Request logger/native counters | Shared tiers; aggregate-only tier estimates not guessed |
| GLM historical identity | Gateway accounting | Shared refresh and calculator; no native reader invented |

The same Rust/React implementation covers macOS and Windows. Native platform
acceptance is separate from synthetic checks. No forwarding waits for a catalog
fetch, audit or historical backfill. Existing schema compatibility is preserved
by storing optional tier metadata in the existing settings key/value table and
the versioned local pricing file rather than changing the shared pricing table.

Magpie reference (read-only): internal/catalog/catalog.go Price.At uses prompt >
threshold; fresh.go checks hourly, refreshes daily and retries missing prices
after six hours. Explicit prices precede maker prices. This work does not modify
the Magpie checkout or adopt its unrelated code/instructions.


Implementation and local results (2026-12-13):

- Explicit `cost.tiers` wins over the legacy `context_over_200k` field. The
  latter maps to 200,000 only when explicit tiers are absent. Thresholds must be
  positive, unique safe integers; malformed catalog tiers are rejected.
- Each request uses the highest strictly exceeded prompt threshold, including
  cached reads/writes. Inclusive counters are normalized once. Exact/normalized
  and prefix matches load tiers from the actual matched pricing row.
- Codex native journal deltas are priced individually, never as one accumulated
  prompt. Other aggregate-only readers omit tiered estimates if request boundaries
  are unavailable. Native billed USD/credits stay authoritative.
- The main renderer checks at startup, hourly, on focus and on visibility resume.
  Successful prices become stale after 24 hours, or six hours when recent usage
  lacks pricing. Failed fetches retain the old catalog and retry no sooner than
  one hour within the renderer. Restarting resets that failure backoff. Fetches
  time out after 15 seconds and concurrent checks share one operation.
- Automatic catalog writes preserve manual overrides, legacy untagged overrides
  and deletion tombstones. Selection and enabled state are reread after download.
  Explicit manual imports remain deliberate overrides. Editing base prices
  preserves existing tiers, displayed read-only in the price editor.
- Changed prices recalculate eligible stored request estimates using their saved
  pricing-model identity and multiplier. Native authoritative charge sources are
  excluded. Historical daily rollups lacking request boundaries are not retiered.
- Local models.dev prices for `gpt-6.1-sol` and `gpt-6-luna`, including their
  >272,000 tiers, were applied after SQLite/file backups. Compared with the flat
  price snapshot, 4,216 Sol request rows changed; other model rows did not change.
  The earlier missing-price backfill recovered 14,319 zero-cost rows. Automatic
  synchronization is enabled locally with the two OpenAI selections plus the
  existing common-model selection. This is catalog-based estimation, not proof
  of a relay's actual invoice or negotiated price.

Checked working tree: `codex/history-and-agent-fixes` over `d46f68f4`, macOS
15.3.1 arm64, Rust 1.98.1, Node 24.11.0, pnpm 10.12.3. Existing authorized history,
usage and presentation changes are included in this tree. `pnpm typecheck`,
`pnpm format:check`, `pnpm build:renderer`, `pnpm test:unit` (335 files / 5,790
passed), production dependency audit, Cargo check and strict Clippy passed.
Focused tier regressions passed; the final library run passed 8,486, failed one
installed Qoder codec check and ignored 51. Eleven native/helper script suites
and the CI-policy suite passed; the Qoder codec suite passed two and failed one
with `qoder_codec_unavailable`, consistent with the library check. Full Cargo
acceptance remains incomplete. No checks are disabled or assertions weakened.

Native Windows/Linux execution and native GUI acceptance remain unverified.
CUA could not start its native/browser host in this session. Shared portable
calculator and request-boundary tests do not establish native acceptance for
all Agents. No remote CI run exists for these uncommitted changes.


Final development runtime: rebuilt successfully and restarted only the existing
repository development application. PID 57870 executes
`src-tauri/target/debug/bundle/dev/Vary AI.app/Contents/MacOS/varyai` and owns
127.0.0.1:15722; the renderer remains on port 3001. Startup imported three new
Codex usage records with no errors in the captured startup log. The installed
Tideport process was left running. This verifies process/backend startup, not
native window rendering or a real 24-hour elapsed refresh.

Explicit integration targets completed with 164 passed and three failures in
`profile_bundle`: Qwen apply rollback, saved-selection restoration, and the
combined file-based bundle. Other integration targets passed. The aggregate
`cargo test` stopped on the installed Qoder failure; the mistakenly repeated
library phase of `cargo test --tests` was stopped, then each integration target
was run explicitly so the remaining targets were covered. These failures predate
the pricing work and remain unresolved; the final tree is not fully accepted.
Cargo fmt and diff whitespace checks passed. No commit or push was performed.
