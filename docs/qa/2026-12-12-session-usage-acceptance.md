# Session usage and credit visibility acceptance

Baseline: 00589b15e97851c5af866324b0e2c7e1a483d118, macOS arm64.
Matrix recorded before implementation using APP_IDS and backend history inventory.
The user requires unavailable metrics to remain hidden: no unknown placeholders
and no fabricated zeros. Show attributable USD, native credits and recorded token
consumption independently. Account-wide remaining quota and context-window size
are not session consumption. Never add overlapping native and gateway totals.
Shared projection/UI covers macOS and Windows; native acceptance stays separate.

| Agent ID | Native entry / adapter audit | Runtime / UI requirement | Verification |
| --- | --- | --- | --- |
| `claude` | Claude JSONL assistant usage; scoped ledger | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `claude-desktop` | Code/Cowork exact linked/embedded transcript counters; scoped ledger | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `codex` | Validated cumulative rollout counters; scoped ledger | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `gemini` | Native JSON/JSONL counters; scoped ledger | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `grokbuild` | Per-turn native usage importer and scoped ledger | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `opencode` | SQLite costs; importer/ledger; legacy JSON projection pending | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `openclaw` | Native JSONL/SQLite billing and counters | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `hermes` | Session/model SQLite counters; scoped ledger | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `pi` | Full recorded assistant usage aggregation and token projection | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `workbuddy` | rawUsage counters and USD/credits; session_usage credits | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `workbuddy-ai` | Separate edition root and native credits; runtime unavailable | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `qoder` | Native assistant usage projected; observed turn-credit fields null | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `doubaowork` | Official native history; reliable native billing unconfirmed | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `trae` | China logs; reliable native billing unconfirmed; scoped ledger | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `trae-intl` | International logs; reliable native billing unconfirmed; scoped ledger | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `kimi` | Main-agent native usage.record counters | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `qwen` | Native usage and usageMetadata counters | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `zcode` | Exact task/CLI transcript token counters; no reliable native price | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `deepseek-harness` | Versioned per-step native counters; scoped ledger | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `glm` | Historical frontend identity; no native history reader | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `t3code` | SQLite thread-to-Codex binding (`statev2.sqlite` / `state.sqlite`), scoped ledger, wire label resolution, and bounded `varyai-codex` rollout fallback | Show known values independently; hide unavailable; preserve source/session identity; reject shared/weak bindings | Shared & T3-specific regressions passed on macOS; read-only macOS hash check confirmed 2/2 ledger sessions match Codex `nativeId`; live UI and Windows native acceptance pending |
| `bosagent` | Full recorded assistant usage aggregation and token projection | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
| `omp` | External CLI, Pi-style journal; local executable unavailable | Same semantics, distinct root | Shared regressions passed; native unavailable |

Desktop/CLI and domestic/international native observations remain separate.
Codex Desktop, Claude Desktop Code/Cowork, Kimi CLI/Desktop, ZCode CLI/Desktop
and Harness CLI/Desktop cannot inherit acceptance solely from shared storage.
Windows/Linux native runtime is unavailable on this host.

## Implemented and inspected

The shared history response now exposes recorded input/output/cache-read/cache-write
tokens. The renderer displays known USD, credits and tokens independently and
omits absent values. Native fallback counters are used only when ledger counters
are absent; overlapping ledgers and native totals are never added together.

| Native adapter | Change / source finding |
| --- | --- |
| Claude Code, Codex, Gemini, Qwen, Kimi, Hermes, OpenClaw, DeepSeek Harness | Existing validated counters now reach the list even when no trustworthy price is available. |
| Claude Desktop Code/Cowork | Added usage projection for embedded and exact linked transcripts. Code mode retains the separate Claude history grant and trash checks. |
| Qoder | Added native assistant `message.usage` counters. Installed turn-credit fields inspected were null; context-window occupancy is not treated as spend. |
| Pi / oh-my-pi / BosAgent editions | Aggregate recorded assistant usage over the full bounded journal, not a head/tail preview; deduplicate native response IDs and exclude tool-result billing. Responses without usage do not erase known recorded costs. |
| ZCode | Added native CLI message token projection through the exact local desktop task ID. Native cost values inspected were zero without reliable pricing, so no synthetic dollar charge is shown. |
| WorkBuddy domestic/international | Existing native credits and rawUsage counters retained. USD and credits now display together. `session_usage.used/size` is context occupancy and is not displayed as consumption. |
| OpenCode | Existing authoritative SQLite cost and imported usage ledger retained. Legacy/unimported token fallback remains absent. |
| TRAE domestic/international, Doubao Work | No reliable native per-session billing established from the inspected history. Attributed gateway records can populate the shared display; otherwise values remain hidden. |
| T3 Code | Correlates `appThreadId` rows to exclusively-bound Codex `nativeId`s (`orchestration_v2_projection_provider_threads` and legacy `projection_thread_sessions`) for `proxy_request_logs`, live gateway observations (`matchKey`/`extraMatchKeys`), and redactions; resolves `project_readable` wire slugs via `receipt.model_map`; falls back to bounded `varyai-codex` rollout counters when ledger rows are absent while preserving ledger precedence and hiding unpriced costs (e.g. `-FP8`). |
| Historical GLM identity | No separate native history adapter; no invented row or quota. |

Synthetic renderer checks cover every managed history Agent and external oh-my-pi.
The full frontend suite passed 5,693 tests; the history backend suite passed 195
tests with 23 explicitly ignored native/opt-in checks. Typecheck, renderer build,
formatting, Cargo check, strict Clippy, 110 native history/bridge helper tests and
the production dependency audit passed on macOS. The full library run finished with 8,476 passed, one installed-Qoder-codec
failure and 46 ignored. Integration tests also reproduced three Qwen profile
bundle failures. These are explicit verification gaps; no full backend pass is
claimed. The known codec failure was excluded only from a separate remainder
run to reach subsequent integration targets, not from the required result.
Native window acceptance remains pending because macOS is locked and CUA returns
`cgWindowNotFound`. WorkBuddy international and absent/ungranted native editions
are not accepted merely because shared regressions pass.


## Read-only native usage inventory after changes

Counts below exclude gateway-ledger enrichment and price estimation. Zero means
no source-backed value was found; the application hides absent values.

| Agent | Listed | Native USD | Native credits | Native token counters |
| --- | ---: | ---: | ---: | ---: |
| codex | 1656 | 0 | 0 | 870 |
| claude | 42 | 0 | 0 | 16 |
| opencode | 25 | 3 | 0 | 0 |
| grokbuild | 5 | 0 | 0 | 0 |
| pi | 24 | 2 | 0 | 22 |
| omp | 0 | 0 | 0 | 0 |
| claude-desktop | 12 | 0 | 0 | 8 |
| gemini | 10 | 0 | 0 | 8 |
| hermes | 5 | 0 | 0 | 0 |
| openclaw | 5 | 0 | 0 | 0 |
| qoder | 2 | 0 | 0 | 2 |
| workbuddy | 12 | 0 | 4 | 12 |
| workbuddy-ai | 0 | 0 | 0 | 0 |
| trae | 13 | 0 | 0 | 0 |
| trae-intl | 0 | 0 | 0 | 0 |
| deepseek-harness | 78 | 0 | 0 | 70 |
| doubaowork | 42 | 0 | 0 | 0 |
| kimi | 5 | 0 | 0 | 4 |
| qwen | 8 | 0 | 0 | 7 |
| zcode | 18 | 0 | 0 | 4 |
| t3code | 3 | 0 | 0 | 0 |
| bosagent | 4 | 0 | 0 | 4 |


Unlocked macOS UI follow-up: rebuilt/restarted development app displays known
cost and token values, retains readable native text, and explains ZCode missing
sources. Both TRAE editions and Doubao account history were read through their
native adapters; see the body availability audit for per-account outcomes.
Unpriced Doubao/TRAE metrics remain hidden. The full required backend run still
has an installed Qoder codec failure and three Qwen profile-bundle failures;
no all-platform or full-backend acceptance is claimed.

## Detail-only token placement (2026-12-13)

Recorded before implementation: every Agent, edition, desktop/CLI entry and
platform in the inventory above receives shared detail-only token presentation.
Native/gateway readers and correlation stay unchanged. List cards keep USD, credits
and redaction badges; known token totals and four counters move to the selected
native or gateway detail. Unknown, malformed and absent counters remain hidden.
Both native rows and gateway-only details must be tested; no native CLI acceptance
is inferred from renderer tests. OpenClaw/Hermes fresh native-session tests have
been requested; CLI discovery currently finds neither executable in PATH.

Hermes follow-up recorded before repair: a known native USD amount currently
suppresses reconciled per-model token extraction. Read both independently for
Hermes CLI/profile SQLite entries on every platform. Other native Agent adapters
and shared ledger precedence stay unchanged. Native OpenClaw/Hermes local stores
currently contain only five transcript fixtures each, with no usage fields; those
are not fresh CLI acceptance. Temporary official CLI installations may be used
to generate real history without replacing installed applications.

## Fresh official CLI acceptance and detail placement results

Two new real conversations were sent through the configured VaryAI development
gateway, using only a synthetic acknowledgement prompt and an empty temporary
workspace. No old conversation was resumed. Official OpenClaw npm CLI was
installed under a temporary prefix; Hermes was cloned from NousResearch's
official repository into a temporary checkout. Existing app installations were
not replaced. Hermes needed Python 3.14 and the same Pillow/cryptography/PyNaCl
overrides recorded in its official uv.lock. An initial unsupported `none` toolset
was rejected before sending; an empty toolset then completed successfully.

| Agent | Fresh reply | Native input | Native output | Native cache read/write | Total | VaryAI reader | Native GUI |
| --- | --- | ---: | ---: | --- | ---: | --- | --- |
| OpenClaw | Received | 5,372 | 39 | 0 / 0 | 5,411 | Exact recorded counters passed through the real granted history reader | Unverified: CUA discovery timeout / browser host unavailable |
| Hermes | Received | 11,098 | 55 | 0 / 0 | 11,153 | Exact reconciled SQLite counters passed through the real granted history reader | Unverified: same CUA host failure |

OpenClaw's native zero price with nonzero tokens stays absent; neither row gets
an invented native USD charge. The Hermes regression now confirms known USD
and reconciled token counters coexist. The real opt-in reader checks each passed
without logging prompt bodies, titles, credentials or raw configuration.

All native Agent list cards and gateway-only list cards omit Token consumption.
The selected detail shows the recorded total and input/output/cache counters.
Native row metrics take precedence over a gateway fallback as one whole set; the
two are never summed. USD, credits and redaction badges remain on list cards.
No available metric is shown as an unknown placeholder or a fabricated zero.

Fresh source inspection also found no historical usage fields in the original
five OpenClaw and five Hermes JSONL fixtures. Those old rows therefore remain
empty. The new official sessions demonstrate the native paths work.

Doubao's current successful usage ledger has no entries. TRAE China has nine
recorded successful usage rows and international has five, but all lack a session
identity, so none can be assigned to a conversation. Existing account reward
fields are check-in awards (Doubao) or account/check-in credits (TRAE), not
conversation charges. They are not reused as per-session consumption. Full
historical native per-session credit retrieval remains unavailable, rather than
accepted or silently filled with an account-level number.

Validation on the final working tree: all 335 renderer test files / 5,785 tests
passed. The history backend suite passed 198 tests with 27 opt-in checks ignored;
the two fresh native read-only checks were run separately and passed. Typecheck,
renderer build, formatting, Rust formatting, Cargo check, strict production Clippy
and diff checks passed. Full backend acceptance remains subject to the previously
recorded installed Qoder codec and Qwen profile integration failures; no new
all-platform native GUI acceptance or full backend green result is claimed.

## Local price refresh from Magpie's catalog source (2026-12-13)

Inventory before the local refresh: every Agent in the existing matrix uses the
same local model price table and shared cost-backfill service. This operation
adds the missing exact OpenAI maker entries `gpt-6.1-sol` and `gpt-6-luna` from
https://models.dev/api.json, preserving existing custom prices, deletion settings
and the disabled automatic-sync preference. The fetched catalog SHA-256 is
`cab77c68335dbf7aaa91cbca6315ea53881f25a7be33d4ce38c201f9155db2cd`.

Read-only Magpie source inspection found its catalog refresh in
`internal/catalog/fresh.go`: 24-hour staleness, hourly checks, and a six-hour
missing-price retry gate. Session pricing prefers explicit provider/model prices,
then maker list prices. Its catalog also supports context-based price tiers.
VaryAI currently stores flat per-million input/output/cache rates; this refresh
uses that existing flat-rate representation and does not claim tiered pricing
parity or actual upstream invoice costs. Models.dev lists higher rates above
272,000 context tokens for these two models; long-context estimates remain a
known limitation of the flat table. No sibling model's rates are inferred.

| Exact model | Input USD / million | Output | Cache read | Cache write |
| --- | ---: | ---: | ---: | ---: |
| gpt-6.1-sol | 2 | 10 | 0.1 | 2.5 |
| gpt-6-luna | 0.1 | 0.5 | 0.01 | 0.125 |

The live operation uses the existing update_model_pricing_batch service and its
historical backfill instead of direct SQL price formulas. A private SQLite online
backup and copy of the original pricing file were created first. It opens the
existing database without startup migrations, seeding or pruning. The opt-in
maintenance helper is not a native Agent acceptance test and never runs in normal
CI. Existing price updater regressions and catalog importer tests remain relevant
on macOS and Windows; only this host's local data is changed.

Refresh outcome: two exact maker price rows were added to the local file and
database through the existing service; 14,319 previously unpriced usage rows were
backfilled. Codex now has positive recorded estimates for 129 gpt-6.1-sol session
identities and ten gpt-6-luna session identities. The remaining 26 zero-cost
gpt-6.1-sol records have zero input/output/cache usage, so no charge is fabricated.
An online-backup comparison confirmed zero changes to previously positive costs
and exactly two changed price-table entries. The automatic-sync switch stayed
false. The second service update changed zero rows (idempotence passed).
Seven backend price-store tests and 23 catalog-import/sync frontend tests passed;
strict Clippy, Rust formatting and diff checks passed. Price operation logs contain
counts only. Refresh the history list to query the recalculated prices. Native GUI
verification is unavailable through the current CUA host.
