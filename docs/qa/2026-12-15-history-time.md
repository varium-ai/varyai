# Conversation list activity time

## Pre-implementation coverage and scope

The reported title is **Conversation list recent time is incorrect (compare
Magpie)**. The original attachment is unavailable; fixtures below are synthetic,
not a confirmed match to a particular private conversation. No installed client
is launched or modified. Windows-specific verification is skipped as requested.

Inventory is checked against `src/config/appConfig.tsx` and
`session_manager/access::Agent::ALL`. Every listed Agent uses the shared list
clock, local-time tooltip, chronological ordering and explicit refresh. Native
message extraction reuses the existing identity-checked active transcript parser;
unsupported or unavailable sources retain their
existing native activity/index or filesystem fallback rather than disappear.

| Agent | Entry / native time adapter | Runtime / UI | Verification plan |
| --- | --- | --- | --- |
| codex (desktop / CLI) | Active rollout chain | Parsed conversation time before pagination | Synthetic rollout, source refresh and page-order tests; native pending |
| claude (CLI) | Claude journal | Parsed user/assistant time, ignore metadata/tools | Synthetic journal tests; native pending |
| claude-desktop | Existing desktop index / transcript | Native index fallback when transcript is unavailable | Shared clock regression; native pending |
| gemini | JSON / active journal | Parsed active messages | Synthetic JSON regression; native pending |
| opencode | SQLite / legacy store | Native index fallback for database sources | Shared parsed-turn regression; native pending |
| grokbuild | Summary / checkpoint / events | Parsed message time when available | Shared parsed-turn regression; native pending |
| pi | Native active branch | Parsed message time | Shared parsed-turn regression; native pending |
| omp | Native active branch | Parsed message time | Shared parsed-turn regression; native pending |
| bosagent (CN / global) | Native active branch | Parsed message time | Shared parsed-turn regression; native pending |
| openclaw | JSON / SQLite | Parsed message time or native index fallback | Shared parsed-turn regression; native pending |
| hermes | JSON / SQLite | Parsed message time or native index fallback | Shared parsed-turn regression; native pending |
| qoder | Native journal | Parsed message time | Shared parsed-turn regression; native pending |
| workbuddy | Native journal / index | Parsed message time or native index fallback | Shared parsed-turn regression; native pending |
| workbuddy-ai | International journal / index | Same edition-isolated adapter | Shared parsed-turn regression; native pending |
| trae | Native inventory | Preserve native inventory clock; no per-session RPC scan | Shared clock regression; native pending |
| trae-intl | International native inventory | Same edition-isolated inventory clock | Shared clock regression; native pending |
| deepseek-harness | Native transcript | Parsed message time | Shared parsed-turn regression; native pending |
| doubaowork | Native metadata / account | Existing native clock fallback when no local transcript | Shared parsed-turn regression; native pending |
| kimi | Native transcript | Parsed message time | Shared parsed-turn regression; native pending |
| qwen | Native journal | Parsed message time | Shared parsed-turn regression; native pending |
| zcode | Task SQLite / transcript | Native index fallback for database sources | Shared parsed-turn regression; native pending |
| t3code | Projection SQLite | Native index clock fallback | Shared clock regression; native pending |
| glm | No native history entry in `Agent::ALL` | Gateway rows use shared clock only | UI inventory regression; native not applicable |

This matrix records partial/unverified native coverage explicitly; shared tests
do not establish live acceptance for any Agent.

## Reference

Magpie source inspected at `4515cb5bba9625dbea904a4808e2b7e62c4d8559`:
`internal/gui/assets/plugins/sessions/client.js` renders session `last` through
`ago(s.last)` and exact timestamps through `stamp`; `internal/sessions/claude.go`
parses RFC3339Nano timestamps. Its `internal/sessions/timezone_test.go` tests
calendar dates using the configured timezone. Vary AI has no separate history
timezone setting: epoch seconds remain absolute, and the exact-time tooltip uses
the operating system timezone, including its zone name.

## Results

### Root cause and implementation

`list_page` sorted and paginated `FileEntry.modified` before building cards, then
copied that value into `Row.updated`. For file-backed readers this is often the
filesystem modification time: touching/copying a transcript or appending a title
record made old messages appear recent. Relative labels also rounded 59m59s up
to an hour and never advanced without another render. Native cards lacked an
exact local-time tooltip. No additional UTC offset should be applied to epoch
seconds; the native/gateway contract uses seconds/milliseconds respectively.

Optional activity extraction now reuses the existing identity-checked native
parser and active branch/page-chain logic, keeps nonempty user/assistant messages
and images, and ignores tool observations and metadata. It resolves timestamps
before sorting and pagination but leaves `FileEntry.modified`, source bytes,
transcript revisions, accounting and cleanup identities unchanged. Unknown or
unsupported time extraction never removes a source or causes a list error.

The original scan was deliberately bounded: at most 4 MiB of known uncompressed
source files per session and a 64 MiB discovery budget per list request. Compressed
sources, large stores, missing sources and Trae native inventory rows retain
their prior clock. This is **partial source coverage**, not all-Agent live
acceptance; a database whose message body is unavailable still uses its native
index clock, and an old file outside the scan budget still uses filesystem time.
These size/archive exclusions are removed by the 2026-12-16 follow-up below;
native UI parity remains unverified. No per-session Trae bridge RPC is added to
list discovery.

The renderer uses whole elapsed minutes/hours/days, one shared minute clock and
focus/visibility refresh without polling history APIs. Both native rows and
gateway-only observations expose absolute ISO time plus a local timezone tooltip.

### Verification record

Host: macOS 15.3.1 arm64; Rust 1.98.1, Node 24.11.0, pnpm 10.12.3.
Checked shared tree: the combined pricing/history tree initially recorded at
`b8982823`, then split by the coordinator into `c14fefa7` plus unchanged pricing
and history-time patches, before any later OpenClaw changes. Source/test
modifications were not staged by this worker while the coordinator's shared-index
freeze was in effect.

- Test-first renderer import failed before `HistoryTime` existed. The first
  backend fixture run exposed missing native UUID fixture fields; corrected
  synthetic fixtures use actual native branch identity requirements.
- `cargo test --lib --manifest-path src-tauri/Cargo.toml activity_`: 12 passed,
  including all six new activity regressions (Claude, Codex active page chain,
  Gemini, pre-pagination ordering, invalid/fallback and source revision checks).
- Focused renderer plus `ExpandedHistory.test.tsx`: 656 passed; the independent
  clock/list tests include all 22 native history identities and explicit refresh.
- `TZ=Asia/Shanghai` and `TZ=America/Los_Angeles` clock tests: 8 passed each.
- `pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check`: passed.
- `pnpm test:unit`: 344 files, 6328 tests passed.
- `cargo test --lib --manifest-path src-tauri/Cargo.toml attribution_tests`:
  all nine concurrent pricing/attribution regressions passed.
- `cargo check`, strict `cargo clippy -- -D warnings`, `cargo fmt --check`
  (each with `--manifest-path src-tauri/Cargo.toml`): passed.
- Full `cargo test --lib`: 8594 passed, 54 ignored, one failure in
  `qoder_installed_runtime_decodes_redacts_and_resigns_large_native_payload`:
  installed Qoder CN codec unavailable/unsupported. No activity or pricing test
  failed. This is not a green full backend acceptance result.
- Full `cargo test` could not compile the integration run: incremental query
  cache write failed with `No space left on device`; supplemental results after
  cleanup are recorded below.
- Development, macOS DMG, Trae bridge, model-default, Pi session, WorkBuddy auth
  and history, Doubao check-in and history, Qoder history and Agent rewards helper
  suites passed; `pnpm audit --prod` found no known vulnerabilities.
  `pnpm test:qoder-codec` failed its installed SDK probe, consistent with the
  full Rust library failure; no codec test assertion was changed.

The coordinator authorized removing only this project's generated incremental
cache after confirming Cargo/rustc were idle. This recovered space from 1.2 GiB
to 8.8 GiB; a supplemental `CARGO_INCREMENTAL=0 cargo test` run explicitly
filters the already-reported installed Qoder failure so integration targets can
execute. This supplemental run does not replace the failing required full run.
Its library result was 8594 passed, 54 ignored, one explicitly filtered test.
Integration suites through `mcp_commands` passed (62 tests), then
`profile_bundle` reported 30 passed and three failures, reproduced with
`--test-threads=1`: `added_agents_apply_and_undo_through_their_real_configuration_adapters`
(Qwen apply rolled back),
`profiles_capture_only_the_current_supplier_for_clients_with_one_selection`
(Qwen saved selection not restored), and
`supported_file_based_agents_apply_as_one_bundle_and_undo_together` (bundle apply
not successful). These paths were not changed by this task; the failures remain
open rather than being attributed to a cause without further investigation.
Explicit remaining `profile_roundtrip`, `prompt_live_sync`, `provider_commands`,
`provider_service`, `proxy_commands` and `skill_sync` integration targets passed
all 72 tests. The two macOS native regression executables ran successfully;
installed application acceptance and full cross-platform CI remain unverified.

Logs: `/tmp/vary-history-time-checks`, `/tmp/vary-history-time-rust.log` and
`/tmp/vary-history-time-expanded.log`. No original attachment or native client
self-test is verified. Windows-specific execution and remote CI are not run.

## Compressed and large-source follow-up (2026-12-16)

The supplied reproduction identifies copied/compressed Codex rollouts whose file
modification date is days newer than their last message. The earlier 4 MiB
per-session and 64 MiB per-list guards, and blanket archive exclusion, prevent
message-time extraction even though the detail reader can decode these sources.

Pre-implementation inventory: checked frontend APP_IDS, connection APPS and all
22 history identities. The matrix above remains applicable to every Agent and
edition. Codex desktop/CLI, Claude CLI, Claude Desktop, Gemini, Grok Build,
OpenCode, OpenClaw, Hermes, Pi, oh-my-pi, Bosagent CN/global, WorkBuddy China and
international, Qoder, Doubao Work, Kimi, Qwen, ZCode, DeepSeek Harness and T3 Code
will attempt their existing identity-checked native parser regardless of archive
suffix or aggregate discovery size. TRAE China/international retain their native
inventory timestamps without per-session bridge calls. GLM remains gateway-only.
All entries share the existing list sorting, pagination and local-time renderer;
protocol adapters, source revisions and native files are unchanged. macOS and
Windows use the same portable implementation. Native-index/body-unavailable and
malformed-source fallbacks remain explicit; they do not establish message-time
parity where an adapter has no readable body.

Verification plan: first reproduce compressed Codex failures with synthetic
.zst/.zstd/.gz journals, then cover large sources, aggregate discovery beyond
64 MiB, selected active pages, malformed dates, source preservation and ordering
before pagination. Existing parser suites cover the other native adapters;
shared parsed-turn checks alone do not establish their end-to-end acceptance.
Native application/UI and Windows execution remain unverified until recorded.
The user's actual conversations are not copied into fixtures or reports.

### Follow-up verification status

Initial working tree over 3728ce8d, macOS 15.3.1 arm64, Rust 1.98.1,
Node 24.11.0 and pnpm 10.12.3. The compressed Codex regression failed before
implementation by returning file modification time. All 12 activity tests then
passed, covering compressed Codex/Claude, Gemini, OpenClaw, Hermes, DeepSeek
Harness, Qoder, Claude Desktop, both WorkBuddy editions, Qwen and the
Pi/oh-my-pi/Bosagent family. Large-source and aggregate-budget fixtures cover
more than 64 MiB; active branches, refresh, pagination ordering and revisions
remain checked. The 71 MiB synthetic list fixture completed within the 1.53 s
combined focused test run; this is not a benchmark for private libraries.

The implementation now reads every discovered transcript to determine ordering;
refresh cost scales with decoded history size. It uses the existing streaming
readers where provided, but each existing parser retains its own memory and
body-availability behavior. No constant-time refresh or all-Agent native
message-time guarantee is claimed.

On the initial tree, type checking, formatting, renderer build, 6,361 frontend
unit tests, production dependency audit, Cargo check and strict Clippy passed.
Full Rust runs reported 8,649 passed, 58 ignored and the pre-existing installed
Qoder unsupported-codec failure. All auxiliary checks passed except the same
installed Qoder codec probe. Logs: /private/tmp/varyai-history-recent-verification.
These results precede transfer into the requested branch checkout.

The changes were transferred to codex/history-and-agent-fixes at the same
base, preserving unrelated Hermes installer work. Frontend checks and helper
checks were rerun there: 6,361 frontend tests passed, with the same Qoder native
helper failure. Cargo formatting, check and strict Clippy passed there. Full Rust library
tests reported 8,653 passed, 58 ignored and the same pre-existing installed Qoder
codec failure; all 12 activity regressions passed. The required full Cargo test reported 8,652 passed, 58 ignored and two failures:
the installed Qoder failure and an intermittent tool-risk pagination result
whose synthetic command summary changed between queries. The latter passed an
exact isolated rerun; its cause remains unconfirmed. Explicit integration
execution ran all 15 targets; profile_bundle retained the three existing Qwen
apply/restore failures already documented above, with 30 other cases passing.
All other integration targets passed. Full backend acceptance is not green. Logs:
/private/tmp/varyai-history-branch-verification.

Native UI comparison with Magpie, original compressed conversation replay and
Windows execution remain unverified. The original screenshot paths were absent
from this host. Linux/Windows/macOS CI success on 3728ce8d validates the earlier
README conflict-resolution commit, not this follow-up.

At submission preparation, concurrent Hermes installer edits in the requested
branch checkout were preserved and excluded from this change. Changes made
after these commands require affected checks to be rerun. Follow-up remote CI
and installed-app acceptance were not yet complete at that point.

## Codex and cross-Agent history list performance follow-up (2026-12-17)

Large Codex histories (thousands of plain and `.zst`-compressed rollouts plus a multi-gigabyte WAL-mode `thread_history_1.sqlite`) exposed three compounding bottlenecks in `list_page`:

1. `activity::refresh` called `load_snapshot` per file with a fresh `publish::Verification::new(root)`. For every paginated Codex session, `Verification::verified` opened `thread_history_1.sqlite` via `metadata_db::Database::open`, copying the entire database and `-wal` to a temporary directory and deleting it repeatedly, even though `activity::refresh` never reads `parsed.complete` or transcript revisions. `codex_pages::usage` and `codex_pages::search` also triggered unused projection verification.
2. `activity::refresh` and `codex_list::filter` ran single-threaded with full SHA-256 hashing, full `serde_json::Value` parsing of non-message records (such as post-user `compacted` checkpoints, tool outputs, reasoning items, and non-message `item_completed` events), and base64 image validation.
3. Neither `activity::refresh` nor `codex_list::filter` cached derived per-file metadata across pages, refreshes, filter switches, or application restarts.

### Implementation summary

- **Shared verification and projection avoidance**: `list_page` creates one `publish::Verification` per root and passes it through `walk_with_verifier`, `activity::refresh_with_verifiers`, `build_card_with_verifier`, and `HistorySearch::matches_with_verifier`. `Verification` caches `pragma_table_info('threads')` schema probes and caches `thread_history_projection_state` in memory by file stamp (with a 2-second racy-clean guard) for both macOS and Windows. `activity::refresh`, `codex_pages::usage`, and `codex_pages::search` skip projection verification and SHA-256 hashing.
- **Fast SQLite WAL snapshots**: On macOS APFS, `metadata_db::Database::open` tries `clonefile(..., CLONE_NOFOLLOW)` with regular-file validation before falling back to `Dir::copy`, avoiding multi-gigabyte byte copies while preserving read-only live-source isolation. Non-macOS platforms retain `Dir::copy` plus the cross-platform stamp-validated projection cache.
- **Fast streaming activity extraction**: Added `Journal::open_unhashed` / `next_raw_line`, a zero-allocation JSON prefix classifier (`can_skip_codex_line`) and `CodexActivityScanner` with identical semantics to `load_snapshot` + `activity::latest` (preserving `session_meta` identity checks, pre-user `compacted`, `thread_rolled_back`, mirrored/unmirrored `agent_message` and `item_completed:AgentMessage` events, and multi-page chain boundaries), plus `native::stream_activity` for Claude (skipping SHA-256, image base64 decoding, and tool-note formatting).
- **Parallelism and privacy-safe fingerprint cache**: `activity::refresh_with_verifiers` and `codex_list::filter` evaluate cache misses across a bounded `std::thread::scope` worker pool (up to 8 threads) and cache opaque SHA-256 session keys, `(len, mtime)` fingerprints, epoch timestamps, and worker classifications in memory plus a device-local private file (`session-history-index-cache.json`) with a 2-second racy-clean guard. Single-file adapters across all supported file-backed Agents (Codex, Claude, Pi, oh-my-pi, Bosagent, Gemini, Kimi, Qwen, Qoder, OpenClaw, DeepSeek Harness, and non-index Claude Desktop / WorkBuddy / WorkBuddy AI / Hermes) reuse this cache; multi-file/database index adapters (OpenCode, Grok Build, Doubao Work, ZCode, T3 Code, index-backed rows) remain live-scanned; TRAE China/international retain native inventory clocks; GLM remains gateway-only.

### Verification (2026-12-17)

- Host: macOS arm64; branch `fix/codex-session-history-perf` over `307328d18`.
- Added regressions in `activity_tests.rs`: Codex fast scanner equivalence across edge cases, paginated Codex list skipping `thread_history_1.sqlite`, opaque index cache persistence and racy-clean guard, and WAL projection cache invalidation.
- `cargo fmt --check`, `cargo check`, `cargo clippy -- -D warnings` (all with `--manifest-path src-tauri/Cargo.toml`): passed.
- `cargo test -p varyai-session-history --lib --manifest-path src-tauri/Cargo.toml`: 332 passed, 0 failed, 6 ignored (including all 17 `activity_` tests).
- `pnpm format:check` and `pnpm typecheck`: passed.
- Local release-mode read-only benchmark on a 2,539-file (~3.64 GiB on disk, 2,188 `.jsonl.zst` archives) Codex store: cold page-0 load ~3.03 s, warm page-0 load ~124 ms, warm page-2 load ~101 ms.
- Full cross-crate `cargo test`, Windows compilation/execution, remote CI, and live installed-app UI acceptance remain pending until CI and desktop verification complete.
