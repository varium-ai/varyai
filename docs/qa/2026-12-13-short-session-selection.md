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
