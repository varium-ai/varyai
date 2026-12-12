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
| `t3code` | SQLite history; reliable native billing unconfirmed | Show known values independently; hide unavailable; preserve source/session identity | Shared regressions passed; source counts below; native UI pending |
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
| TRAE domestic/international, Doubao Work, T3 | No reliable native per-session billing established from the inspected history. Attributed gateway records can populate the shared display; otherwise values remain hidden. |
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
