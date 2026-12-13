# Native conversation deletion: live acceptance

Host: macOS 15.3.1 arm64; Rust/Cargo 1.98.1, Node 24.11.0, pnpm 10.12.3. Development VaryAI renderer at localhost:3001; baseline
revision `e77ed64aa1a3c873888e8672e0e160faca10439f`. This report records actual
installed-client observations separately from the synthetic lifecycle results in
[the earlier audit](2026-12-11-session-deletion-acceptance.md).

The user clarified the acceptance contract: moving a conversation to the VaryAI
trash is the recoverable preparation stage. Bidirectional deletion is evaluated
only after **Delete forever in the VaryAI trash**. Check native list/search,
restart persistence and an unaffected neighbor after purge. Native-origin
deletion followed by VaryAI refresh is a separate reverse-sync check.
Archive/recycle results do not establish permanent deletion. Windows and
Linux native runtime acceptance remains unverified for every applicable row.
Only clearly named acceptance fixtures are mutation targets.

## Coverage and execution matrix

“Passed” below applies only to the named entry point and observation on this
macOS host. It does not imply the reverse native-origin synchronization direction,
cloud erasure, other editions, or other platforms have passed.

| Agent / entry point                     | Adapter / product behavior                                      | Permanent deletion evidence and remaining work                                                                                                                                                                                                                                                                                                         |
| --------------------------------------- | --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Claude Code CLI                         | Project journal recycle and purge                               | Passed installed native resume picker: current fixture project has no sessions; all-project picker lists 17 other sessions and searching Claude final target returns no matches. Owned journal absent.                                                                                                                                                 |
| Claude Desktop Cowork                   | Native card archive and owned artifacts                         | Passed: trash purge, restart, exact-title search has no results, neighbor remains.                                                                                                                                                                                                                                                                     |
| Claude Desktop Code                     | Distinct native card adapter                                    | Native acceptance pending. Ordinary cloud chat is excluded from native deletion support.                                                                                                                                                                                                                                                               |
| Codex CLI                               | Rollout recycle; permanent state SQLite cleanup                 | Fresh confirmed fixture purged through development trash; exact native thread row count is zero, rollout removed. Passed native installed app-server exact thread/list checks for both active and archived history: zero target results. Interactive resume and Codex Desktop remain unverified. Earlier already-purged orphan is recorded separately. |
| Codex Desktop                           | Same storage family, separate native UI                         | Desktop not installed locally; native runtime unverified.                                                                                                                                                                                                                                                                                              |
| Gemini CLI                              | Session JSON recycle and purge                                  | Passed native fresh list after purge; target absent. Move/restore separately verified. Native resume not attempted.                                                                                                                                                                                                                                    |
| Grok Build CLI                          | Session family and search catalog                               | Confirmed fixture purged; session journal absent. Native catalog target count is zero; interactive native search blocked by expired authentication. Independent prompt input history retains the synthetic prompt.                                                                                                                                     |
| OpenCode legacy CLI / Desktop           | Owned JSON family recycle                                       | Legacy native runtime pending.                                                                                                                                                                                                                                                                                                                         |
| OpenCode SQLite v1/v2 CLI / Desktop     | Vary suppression only                                           | Real UI offers explicit **Hide in VaryAI**; no native purge claim. Transactional native database ownership adapter is not implemented.                                                                                                                                                                                                                 |
| OpenClaw files / DB                     | Vary suppression only                                           | Native executable unavailable; no native purge adapter.                                                                                                                                                                                                                                                                                                |
| Hermes file-only                        | Journal recycle                                                 | Native executable unavailable; runtime unverified.                                                                                                                                                                                                                                                                                                     |
| Hermes combined / DB                    | Vary suppression only                                           | Native executable unavailable; database deletion adapter unavailable.                                                                                                                                                                                                                                                                                  |
| Pi CLI                                  | Journal recycle and purge                                       | Passed installed native interactive resume picker: current fixture folder is empty, all-session picker retains 24 others, Pi target search has no match. Installed SessionManager.listAll separately agrees; owned journal absent.                                                                                                                     |
| External OMP CLI                        | Journal recycle                                                 | Native executable unavailable.                                                                                                                                                                                                                                                                                                                         |
| WorkBuddy China Desktop 5.12.3          | Official archive / restore / delete API                         | Passed: native logical deletion, archive list empty, restart sidebar absent, exact-title global search empty; neighbor B remains active. No physical database/cloud-erasure claim.                                                                                                                                                                     |
| WorkBuddy AI international Desktop      | Separate edition official API                                   | Shared discovery/schema regressions passed; native app not installed locally.                                                                                                                                                                                                                                                                          |
| Qoder China Desktop 0.5.21              | Execution journal recycle plus official native lifecycle delete | Passed fresh development-trash purge: native restart excludes target, exact-title search has zero results, neighbor opens. Native catalog marks deleted; six message rows remain under native logical-deletion semantics. Open deleted pane retains cached content until restart. No physical erasure claim.                                           |
| Qoder international                     | Separate edition                                                | Native executable unavailable; do not infer China edition parity.                                                                                                                                                                                                                                                                                      |
| Doubao Work Desktop                     | Native cleanup unsupported                                      | Actual development UI native delete action disabled; gateway-only operation is separate. Native ownership/delete adapter unavailable.                                                                                                                                                                                                                  |
| TRAE China Desktop                      | Vary suppression only                                           | Native cleanup adapter unavailable; explicit Vary-only behavior. Live UI check pending.                                                                                                                                                                                                                                                                |
| TRAE international Desktop              | Vary suppression only                                           | Separate edition, native cleanup adapter unavailable; live UI check pending.                                                                                                                                                                                                                                                                           |
| Kimi Desktop                            | Native archive; directory purge                                 | Passed after quit/reopen: target absent, neighbor opens, directory removed. Current native pane may retain cached content until restart.                                                                                                                                                                                                               |
| Kimi CLI                                | Same session family, distinct native entry                      | Native runtime acceptance pending.                                                                                                                                                                                                                                                                                                                     |
| Qwen Code CLI                           | Project JSONL recycle                                           | Passed fresh native list after purge; target absent. Move/restore separately verified; resume not attempted.                                                                                                                                                                                                                                           |
| ZCode Desktop                           | Task archive; bundled native server purge                       | Passed after quit/reopen: target absent, neighbors remain. Native sidebar can retain cached entry until restart.                                                                                                                                                                                                                                       |
| ZCode CLI                               | Distinct native entry                                           | Native runtime acceptance pending.                                                                                                                                                                                                                                                                                                                     |
| DeepSeek Harness Desktop                | Versioned session directory and derived cache                   | Passed fresh purge after fix: target directory/cache absent, restart exact-title search has no match, neighbor opens. Earlier already-purged cache orphan recorded separately.                                                                                                                                                                         |
| DeepSeek Harness CLI                    | Installed bundled headless CLI resume                           | Deleted fresh fixture ID explicitly rejected with session-does-not-exist, exit 1 and no model reply. New CLI-origin create/recycle/purge remains unverified.                                                                                                                                                                                           |
| T3 Code Desktop                         | Native cleanup unsupported                                      | Actual UI native delete action disabled; native cleanup adapter unavailable.                                                                                                                                                                                                                                                                           |
| BosAgent legacy / China / international | Native cleanup unsupported                                      | China actual UI delete action disabled; other editions unavailable. Native cleanup adapter unavailable.                                                                                                                                                                                                                                                |
| GLM historical frontend ID              | No native history adapter                                       | Historical compatibility identity; native deletion unsupported.                                                                                                                                                                                                                                                                                        |

## Executed and prepared targets

The user confirmed ten specific disposable fixtures. All ten were permanently
deleted through the development application's trash: Claude Code, Claude Desktop
Cowork, Codex CLI, Gemini CLI, Grok Build, Pi, WorkBuddy China, Kimi Desktop,
Qwen Code and ZCode Desktop. DeepSeek's original fixture had a separate explicit
confirmation and was purged earlier. Results and limitations are recorded above.

Three additional confirmed final actions have now executed. Codex native thread
cleanup and DeepSeek recreated-cache cleanup succeeded. Qoder's original file-only
purge failed completeness; its residual task was then removed with its native
lifecycle endpoint, which returned deleted and later CHAT_SESSION_NOT_FOUND.
The native sidebar now excludes that target and retains neighbors. This direct
native cleanup is evidence for the endpoint, not acceptance of the newly added
VaryAI adapter.

The fresh Qoder adapter fixture `Qoder native purge fix target` (native title
`VaryAI deletion acceptance fixture`, project `3289963b`) was created with an
actual model reply, recycled through the updated development UI at 20:57:16,
and permanently deleted after the user's separate confirmation. The VaryAI
trash entry disappeared. Native Qoder restarted; global exact-title search
reported **0 results**, and the retained neighbor opened with its full content.
The receipt now contains only the gateway cutoff, with no staged manifest.
Execution journals are absent. The native database reports zero active target
rows and one active neighbor. Native deletion retains six target message rows;
this establishes native logical deletion, not physical database erasure.
Qoder was closed after the successful runtime checks.

The old WorkBuddy entry **隐藏指定元素** is deliberately untouched. Its legacy
trash record has a disabled permanent-delete button with an explanation to
restore and recycle using the native adapter. WorkBuddy neighbor B remains an
unaffected control. The whole-trash empty action is not used.

Mixed selection in the actual development UI explains Vary-only records and
unsupported rows. The single-row confirmation regression now avoids counting
unrelated visible unsupported rows. The current development bundle contains the Qoder native lifecycle adapter.
Older Qoder receipts without a native identity have a disabled purge button and
a specific restore/recycle explanation. A native failure keeps the receipt and
execution evidence for retry.

## Focused regression checks

Working tree based on the baseline above, macOS arm64. No new commit or push in
this acceptance run. Latest focused backend trash suite: 26 passed, one optional
native harness ignored. Strict production Clippy and debug build passed. Earlier
frontend deletion suite: 389 passed across five files; WorkBuddy JavaScript
native-contract helper: 10 passed, separately covering domestic/international
schemas and identity/failure guards. These regressions do not establish native
permanent-deletion acceptance. Final-tree frontend checks passed: typecheck, formatting, renderer build,
production dependency audit and all 5,615 unit tests across 335 files. Rust
formatting, cargo check and strict Clippy passed. The complete library suite
reported 8,470 passed, one failed and 43 ignored: the installed Qoder SDK worker
is newer than the exact supported codec bindings and is rejected. The same
installed-runtime case failed in the Qoder helper suite (two passed, one failed).
Other 11 helper commands passed. Full cargo test stopped at the same installed Qoder runtime failure. An explicit
integration-only run then reached profile_bundle and reported 30 passed, three
failed (Qwen apply/restore assertions); later integration binaries did not run.
The final debug build passed and the development app was reopened with it. No failure is counted as passed. This working
tree has not been committed or validated by remote CI.

Logs: `/tmp/vary-codex-retry-green.log`,
`/tmp/vary-deletion-final-clippy.log`, `/tmp/vary-deletion-final-native-build.log`,
`/tmp/vary-deletion-frontend-regression.log`, and private fixture outputs under
`/tmp/vary-deletion-live-20261212/`. No credentials or authored sensitive prompts
are included in this report.

## Interruption regression

A new test first reproduced Codex purge retry failure after the rollout's staged
file had already been removed. The fix permits a retry to proceed only when the
corresponding native thread row is absent. A remaining native thread without
staged identity evidence is rejected without mutation. The focused trash suite
now passes 26 tests, with one optional native harness ignored.

The fresh DeepSeek fixture recreated a byte-identical projection cache while
recycled. Its confirmed purge removed that cache and passed native restart,
search and neighbor checks. The fresh Codex fixture exercised an existing native
thread row and removed it. These results supersede their initial failures.
Earlier already-purged orphan records are not silently removed by a broad sweep.

Repeated window lookup failures were correlated with the macOS lock flag.
After the user unlocked the desktop, the already-confirmed final actions
continued without repeat confirmation. Tideport was not restarted.

## Confirmed purge rerun and Qoder native adapter plan

After macOS unlock, all three confirmed final actions executed in the development
trash. Codex target thread count is zero. DeepSeek's target directory and
recreated projection cache are absent; after restart exact-title search reports
no matching session, and a neighbor opens normally. Qoder initially failed:
after restart its task card and displayed chat remained although its
execution history was missing. The native application stores its catalog and
messages separately in main.sqlite. Its application protocol exposes
chatSessions.delete.v1. The implemented fix invokes the native lifecycle before
final file cleanup and preserves receipts on failure. The fresh application
rerun above passed with native logical-deletion limits.

| Entry                   | Native adapter plan                                                                                         | UI / verification                                                                    |
| ----------------------- | ----------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| Qoder China macOS       | Bind installed product, CLI root, profile, exact session and local cwd; native application lifecycle delete | Unavailable native runtime fails without purging evidence; fresh native rerun passed |
| Qoder China Windows     | Same protocol helper; Windows profile discovery and process-bound endpoint                                  | Shared regressions; Windows native runtime unavailable                               |
| Qoder international     | Distinct product/root; not installed and no registered history identity                                     | Do not infer China product parity or mutate international data                       |
| Other inventory entries | No adapter changes; full matrix above remains applicable                                                    | Existing statuses remain explicit                                                    |

## Qoder helper validation

New synthetic native-contract helper tests pass: native acknowledgment plus
post-delete absence; probe without mutation; rejected wrong product/profile,
identity/cwd changes, remote execution and active state; malformed replies and
native rejection. Real installed endpoint cleanup returned state deleted and
subsequent readSummary returned CHAT_SESSION_NOT_FOUND. The development adapter
subsequently passed the separate fresh fixture rerun recorded above. Windows uses the same helper with its own
profile paths and process verification; no Windows native runtime result claimed.

## Latest adapter working-tree checks

Qoder native helper: four tests passed, including the installed client's
completed `ready` state. The same checked-in helper returned `outcome:ok` against
the fresh installed native fixture in probe mode without deleting it. The
updated application successfully prepared its receipt and moved its owned
execution files into trash. Frontend history suite: 341 passed; typecheck,
format check and renderer build passed. Strict production Clippy passed again on the final ready-state helper tree. Debug build after
the ready-state change passed and the development bundle was reopened. Latest-tree trash regressions passed 26 tests with one optional harness ignored;
the restart-argument regression also passed.
Latest final-tree library and complete cargo-test commands each reported
8,470 passed, one failed and 43 ignored, stopping at the installed Qoder codec
case. The explicit integration-only no-fail-fast run completed: 164 passed, 3 failed, 0 ignored across 14 binaries. The only failing binary was profile_bundle; its three Qwen
apply/restore assertions match the separately recorded earlier failures. All 13 other
helper/audit/policy commands passed; the installed Qoder codec helper retained
its failure. The final complete frontend suite passed: 335 files, 5,616 tests. These results were collected before submission; exact-revision remote CI is recorded in the pull request.

## Verification limits

The fresh Qoder final action has executed successfully; no further confirmation
is pending for it. Other desktop/CLI surfaces, unavailable editions, reverse
native-origin deletion and Windows/Linux native runs retain the explicit gaps
in the matrix. Native WorkBuddy and Qoder logical deletion does not establish
physical database erasure or cloud deletion. Grok's independent prompt history
is retained. Kimi, ZCode and Qoder can keep a stale open pane until restart.

## Codex installed-client list verification

The installed Codex app-server initialized successfully. Two fresh read-only
thread/list requests restricted to the exact deleted fixture ID returned zero
data entries, separately with archived=false and archived=true. This augments
the removed rollout and zero native thread database rows. A metadata-only
thread/read request returned thread-not-loaded, which alone is not deletion
evidence and is not used as acceptance proof.

Claude Code native verification used the installed interactive resume picker.
The deleted fixture project listed no sessions. Switching to all projects showed
17 retained sessions; searching the fixture marker returned no matches. The
picker was exited without resuming or submitting a model turn.

Pi native verification also used its installed interactive resume picker. The
fixture folder was empty; all-session scope retained 24 sessions and searching
Pi target returned no sessions. The picker exited without selecting a session.

The installed DeepSeek bundled headless CLI rejected the exact deleted fresh
fixture ID with “session does not exist,” exit 1 and no model response. This
checks native resume rejection for the desktop-created fixture; it does not
claim a separate CLI-origin creation/deletion lifecycle was accepted.

Latest verification logs are under /tmp/vary-deletion-post-qoder-checks and
/tmp/vary-qoder-native. The checked tree includes all uncommitted native deletion
changes listed by git status, based on the baseline above; generated schemas,
private native probes and compiled bundles remain outside tracked source.

The earlier confirmed Codex fixture left a thread row before the fix, and the
earlier DeepSeek fixture left a derived cache before the fix. Fresh-fixture
acceptance does not retroactively clean those older orphans; targeted repair
remains outstanding. No bulk sweep of user history was performed.
