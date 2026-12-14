# Short conversation selection acceptance

Baseline: `d46f68f4`. Inventory recorded before implementation from `APP_IDS`,
`Agent::ALL`, native readers and cleanup adapters. The action selects confirmed
zero- or one-prompt conversations among the currently loaded filtered rows.
Assistant responses, tool results and synthetic context are not user prompts.
Unknown or missing transcripts must be skipped, never inferred to have zero turns.
This audit does not move, archive or delete user conversations.

All entries use the shared cleanup selection UI and native `short_selection`
endpoint. Gateway-only records have no verified total count. Platform-neutral
readers and UI changes apply to macOS and Windows; native acceptance on one host
does not establish acceptance on another platform.

| Agent / variant | Entry and native count adapter | Runtime / UI verification status |
| --- | --- | --- |
| Claude Code | CLI JSONL, active branch | Pending regression and native read-only audit |
| Claude Desktop | Code/Cowork metadata and linked Claude JSONL | Missing linked source must stay unknown; pending |
| Codex | CLI/Desktop JSONL and rollout records | Pending regression and native read-only audit |
| Gemini | CLI JSON/JSONL | Pending regression and native read-only audit |
| Grok Build | CLI journal | Pending regression and native read-only audit |
| OpenCode | CLI/Desktop, v1/v2 SQLite and legacy JSON | Pending regression and native read-only audit |
| OpenClaw | Gateway JSONL and indexed transcript | Pending regression and native read-only audit |
| Hermes | CLI/profile JSONL and SQLite | Missing message table must stay unknown; pending |
| Pi | CLI active-branch journal | Pending regression and native read-only audit |
| OMP | External CLI active-branch journal | Pending fixtures; installed native executable unavailable |
| WorkBuddy China | Desktop/CLI JSONL and session index | Index-only must stay unknown; pending |
| WorkBuddy International | Desktop/CLI JSONL and session index | Index-only must stay unknown; pending |
| Qoder | Desktop/CLI transcript and active branch | Pending regression and native read-only audit |
| Doubao Work | Official desktop SDK, observation metadata | Native cleanup unsupported; gateway-only count unknown |
| TRAE China | IDE/SOLO native bridge and log fallback | Native count required; incomplete fallback skipped; pending |
| TRAE International | IDE/SOLO native bridge and log fallback | Native count required; incomplete fallback skipped; pending |
| Kimi | CLI/Desktop metadata and main wire journal | Missing wire journal must stay unknown; pending |
| Qwen Code | CLI active-branch JSONL and native messages | Pending regression and native read-only audit |
| ZCode | Desktop index and CLI SQLite transcript | Missing database/session must stay unknown; pending |
| DeepSeek Harness | Desktop/CLI v4 journal | Pending regression and native read-only audit |
| T3 Code | Desktop, legacy and v2 projections | Full native user count needed independently of preview; pending |
| BosAgent | Legacy/China/International journals | Pending regression and native read-only audit |
| GLM | Historical identity, no independent history reader | Gateway-only count unknown; no native acceptance |

The table above preserves the pre-implementation inventory. Current outcomes are
recorded in the results table below; its pending entries are not acceptance claims.

## Initial findings

The UI unconditionally selects every gateway-only observation, despite having no
transcript count. Native ZCode, WorkBuddy, Hermes, Claude Desktop and Kimi paths
also contain missing-source zero-count fallbacks. T3 only marks an existing empty
projection as countable and leaves nonempty projections unknown. Regressions must
separate verified empty histories from unavailable history before changing these
paths. Native self-tests, synthetic tests and unavailable clients are recorded
separately below as verification proceeds.

## Read-only native inventory results

macOS arm64, development working tree based on `d46f68f4`, Rust 1.98.1,
Node 24.11.0, pnpm 10.12.3. The all-granted audit enumerated 1,969 native
rows, returned 343 confirmed short selections and found zero disagreement
between selection and the parsed native counts. Reports retain only opaque
references and counts, without titles, bodies or raw native session IDs.
This is adapter acceptance against existing records, separate from clicking
the development UI and separate from native Windows/Linux acceptance.

| Agent | Listed | Selected | Unknown count skipped | Result / limitation |
| --- | ---: | ---: | ---: | --- |
| `codex` | 1656 | 199 | 1123 | 199 confirmed short. 1,123 skipped: paginated history with incomplete verification (609) or compaction, rollback, aborted/unresolved history (514); no guessed totals. |
| `claude` | 42 | 36 | 0 | Available native records matched selection; no count disagreement. |
| `opencode` | 25 | 19 | 0 | Available native records matched selection; no count disagreement. |
| `grokbuild` | 5 | 4 | 0 | Available native records matched selection; no count disagreement. |
| `pi` | 24 | 14 | 4 | Four compacted/reset or otherwise uncountable native branches skipped. |
| `omp` | 0 | 0 | — | No granted native store; not accepted. |
| `claude-desktop` | 12 | 9 | 0 | Code/Cowork native records checked; missing-source metadata regression passed. |
| `gemini` | 10 | 9 | 0 | Available native records matched selection; no count disagreement. |
| `hermes` | 5 | 2 | 0 | Available native records matched selection; no count disagreement. |
| `openclaw` | 5 | 2 | 0 | Available native records matched selection; no count disagreement. |
| `qoder` | 2 | 2 | 0 | Available native records matched selection; no count disagreement. |
| `workbuddy` | 12 | 6 | 0 | China native transcripts checked; index-only unknown regression covers both editions. |
| `workbuddy-ai` | 0 | 0 | — | Empty native list; edition fixtures passed, live selection unaccepted. |
| `trae` | 13 | 0 | 13 | 13 log-only fallback rows skipped in test build; real bridge has separate audit below. |
| `trae-intl` | 0 | 0 | — | Empty fallback list in test build; real bridge has separate audit below. |
| `deepseek-harness` | 78 | 27 | 0 | Available native records matched selection; no count disagreement. |
| `doubaowork` | 42 | 0 | — | All 42 rows have unsupported native cleanup; excluded from the selection action. |
| `kimi` | 5 | 4 | 0 | Native prompts checked; missing-wire fallback regression passed. |
| `qwen` | 8 | 6 | 1 | One incomplete/unverifiable native history skipped. |
| `zcode` | 18 | 4 | 14 | Four available native transcripts checked; 14 missing CLI transcript sources skipped. |
| `t3code` | 3 | 0 | — | All three rows have unsupported native cleanup; full count verified separately; new/legacy schema 0/1/2 regression passed. |
| `bosagent` | 4 | 0 | — | All four rows have unsupported native cleanup; native reader checked separately; no cleanup acceptance. |
| `glm` | — | — | — | Historical gateway identity only. Gateway counts unknown and not auto-selected. |

The short-selection action follows the existing cleanup eligibility: it does not
enable cleanup for unsupported native adapters. T3 full native count is repaired
for details and any eligible future entry point, but T3 cleanup remains unsupported.
All-Agent React regressions verify selected and unknown states, independently
of this eligibility restriction. Gateway-only rows now remain unselected, contribute
to the skipped count and no longer show a fabricated zero-turn detail label.

## Verification

- Red phase: gateway checkbox regression failed; five native regressions failed
  against the earlier implementation.
- Green phase: 470 focused React tests and 5,715 full frontend tests passed.
- Session history: 198 passed, 26 opt-in native tests ignored.
- Typecheck, renderer build, formatting, Cargo check, Clippy with warnings denied
  and production dependency audit passed.
- Full Cargo unit run: 8,481 passed, one failed, 48 ignored. Failure is the existing
  installed Qoder CN codec acceptance (`qoder_installed_runtime_decodes_redacts_and_resigns_large_native_payload`),
  reporting unavailable/unsupported installed codec. It was also present before this change.
- Integration invocation reached the existing three Qwen profile-bundle failures
  (saved selection/rollback) and stopped at that binary. This is not a full passing
  integration run. No checks were disabled and no unrelated assertions weakened.
- GUI acceptance remains unverified: after the user unlocked macOS, CUA app
  discovery still timed out and direct app connection returned
  `Sky Computer Use native pipe startup failed`. Reset/reconnect also failed.
  Do not count the adapter audit as GUI acceptance.
- No conversations were moved, archived or deleted. Windows/Linux native GUI
  acceptance remains pending. This working tree has not been committed or pushed.

## TRAE native bridge follow-up

The separate opt-in native bridge audit called the existing granted China and
international clients directly after unlock. Both returned unavailable, so neither
is accepted as a live native short-selection test. The fallback correctly skips
incomplete logs; disposable native bridge fixtures for both editions pass verified
0/1/2 prompt selection. Starting/reconnecting the native client and the development
UI remains necessary for full acceptance; the CUA host connection is currently
unavailable.

The previous pushed baseline `d46f68f4` completed CI successfully on all required
frontend, Linux, macOS, Windows and Windows-to-WSL2 jobs in run `48993873888`.
Those results validate the baseline only, not this uncommitted working tree.


## Recycle selection independent of native deletion (2026-12-14)

User clarification supersedes the disabled-selection follow-up: every discovered,
permitted conversation can enter the VaryAI recycle bin. Native deletion support
must not gate manual selection or verified <2-turn selection. Unsupported native
adapters use a device-local reversible visibility receipt; original client data
stays untouched. The bin states when permanent cleanup only affects VaryAI.
Existing native recycle/archive adapters retain their validated operations; failure
to prepare a native plan falls back to a visibility receipt before any native
mutation. Previously interrupted native receipts retain their recovery guards.

The full Agent/edition matrix above applies. Doubao desktop counts require the
signed-in, consented, account-bound SDK reader and complete pagination for 0/1
prompts; stop once two prompts are confirmed. Incomplete or unavailable native
counts are skipped and reported. Local-only Doubao previews never prove totals.
T3/BosAgent and all other readers keep their native count validation. Shared
Rust/React code applies on macOS and Windows; native tests remain separate.

| Source / entry | Move into recycle bin | Short selection | Permanent cleanup |
| --- | --- | --- | --- |
| Claude CLI, Codex CLI/Desktop, Grok CLI, Pi/OMP CLI, Gemini CLI, Qwen CLI, ZCode desktop/CLI, Kimi desktop/CLI, DeepSeek Harness desktop/CLI | Validated native plan, otherwise VaryAI visibility receipt | Existing verified native counts | Native plan or explicit VaryAI-only notice |
| Claude Desktop Code/Cowork, WorkBuddy China/International desktop/CLI, Qoder supported desktop/CLI roots | Validated native archive/recycle, otherwise VaryAI visibility receipt | Existing verified native counts | Native adapter or explicit VaryAI-only notice |
| OpenCode CLI/Desktop, OpenClaw gateway, Hermes CLI/profiles, TRAE China/International IDE/SOLO | Existing supported native plan or VaryAI visibility receipt | Existing verified native counts | Native plan or explicit VaryAI-only notice |
| Doubao Work desktop | VaryAI visibility receipt | Account-bound desktop pagination; unavailable/incomplete skipped | VaryAI-only notice; original retained |
| T3 desktop, BosAgent legacy/China/International | VaryAI visibility receipt | Verified native counts | VaryAI-only notice; original retained |
| GLM historical gateway identity | Existing gateway recycle bin | Unknown transcript count skipped | Gateway-only notice |


Follow-up verification: macOS 15.3.1 arm64 working tree over `5c0839ed`.
New all-Agent renderer tests first failed against the cleanup gate, then passed.
Full renderer suite: 335 files / 5,812 tests passed; an additional 22 all-Agent
recycle-bin retained-history confirmation cases passed in the final 554-test
ExpandedHistory suite. Typecheck, renderer build, Prettier, Cargo check and strict
Clippy passed. Session history tests: 203 passed, 27 optional native checks ignored.
Disposable Doubao/T3 tests verify recycle, restore, local purge and byte-for-byte
native data preservation; pagination tests verify incomplete/complete 0/1/2
prompt behavior. Full Cargo compilation was interrupted by disk exhaustion;
generated cache/executable cleanup and retry are tracked separately. Native
Doubao SDK/GUI acceptance is not claimed, and the installed app has not loaded
these source changes. Concurrent OpenClaw attribution changes were preserved.


After removing only failed generated incremental caches/executables, the complete
library retry ran: 8,490 passed, one existing installed-Qoder codec failure, 51
ignored. No assertions or checks were disabled. The earlier no-space build did
not count as test execution. The final additional recycle-bin tests passed 554
ExpandedHistory cases, including the all-Agent confirmation explanations.

Selected integration targets (`profile_bundle`, `provider_commands`,
`proxy_commands`) could not execute: native static-library archive generation
ran out of disk space. This remains a verification gap. No development or
installed application was launched/replaced; native Doubao UI acceptance,
Windows runtime and remote CI remain pending. Changes are uncommitted.


Submission check (2026-12-14): staged recycle-only source tree was exported to
an isolated directory, excluding concurrent OpenClaw, images, routing and security
filter changes. Typecheck, full frontend suite (335 files / 5,834 passed), renderer
build, Prettier, production dependency audit and Cargo formatting passed against
that exact staged source. Eleven helper suites and CI-policy passed; installed
Qoder codec helper failed with the previously recorded unavailable codec.
Backend checks above ran with the concurrent working-tree changes; they are not
claimed as exact staged-tree validation. Full exact-tree backend compilation and
integration execution remain a local gap due to disk exhaustion; remote CI must
validate this submitted revision before acceptance. Native SDK/GUI acceptance
and Windows native execution remain pending.


## Windows CI fixture isolation follow-up

CI run 49199373815 for `7ce23c97` passed frontend/Linux but Windows failed
`unsupported_native_deletion_still_supports_recycle_restore_and_local_purge` at
its required `root.starts_with(isolated)` assertion. Job logs show the native
known-folder API ignored the subprocess LOCALAPPDATA override. The test build's
Doubao home resolution now uses CC_SWITCH_TEST_HOME/AppData/Local when that
explicit isolation variable is set; production known-folder behavior is unchanged.
The original isolation and lifecycle assertions remain intact. This affects the
Doubao Windows fixture only; the complete per-Agent recycle matrix remains
applicable. macOS focused regression and Clippy are rerun; Windows execution
requires the new CI revision and is not inferred from local success.
