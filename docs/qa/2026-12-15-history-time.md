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
unsupported, unavailable, oversized or budget-exhausted sources retain their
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

The scan is deliberately bounded: at most 4 MiB of known uncompressed source
files per session and a 64 MiB discovery budget per list request. Compressed
sources, large stores, missing sources and Trae native inventory rows retain
their prior clock. This is **partial source coverage**, not all-Agent live
acceptance; a database whose message body is unavailable still uses its native
index clock, and an old file outside the scan budget still uses filesystem time.
Large/compressed native history parity remains pending. No per-session Trae
bridge RPC is added to list discovery.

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
