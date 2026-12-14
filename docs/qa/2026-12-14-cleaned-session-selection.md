# Cleaned conversation selection (item 48)

Pre-implementation scope: native history cleanup can succeed while a native index
or an in-flight list still returns the old row. Remove successfully cleaned rows
and their detail immediately after the API acknowledgment, independent of list
refresh completion. Retain failed rows, preserve another selected conversation,
and prevent late detail/list responses from restoring the deleted content.
Restoring a native trash entry permits its row again. Keep suppression scoped
to the current Agent/store grants; no change to native ownership or deletion.

| Agent | Entry points / adapters | Runtime and UI | Verification |
| --- | --- | --- | --- |
| `claude` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `claude-desktop` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `codex` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `gemini` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `grokbuild` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `opencode` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `openclaw` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `hermes` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `pi` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `workbuddy` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `workbuddy-ai` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `qoder` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `doubaowork` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `trae` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `trae-intl` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `kimi` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `qwen` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `zcode` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `deepseek-harness` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `glm` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `t3code` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `bosagent` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |
| `omp` | Existing desktop/CLI and edition readers, shared native history trash UI on macOS/Windows | Suppress only successful references; preserve failure, switching, restore and native adapters | Per-history-Agent synthetic passed on macOS; native/platform pending |

GLM remains a historical frontend identity without a native history reader. Backend-only OMP participates separately. No new Agent support or native acceptance is claimed.

## Reproduction and behavior

The initial regression run reproduced the old transcript surviving a successful
cleanup while list refresh was unresolved for every supported native history
Agent. A late-response test initially queried behind the modal and was corrected
to address the retained button directly; its initial failure is not counted as
product evidence. The failure-path control already retained the transcript.

The hook now records successful Agent/reference keys before invalidating list
queries, excludes them from merged list/search rows and cancels matching detail
queries within the granted store scope. Failed cleanup adds no exclusions.
Restoring a native trash entry clears its exclusion; changed grants discard the
old view's exclusions, and late callbacks from another scope cannot overwrite
the current scope. A different selected conversation remains selected.

## Verification

Checked main working tree over `7b2066fc`, Darwin arm64, pnpm 10.12.3.
Logs: `/tmp/darter48`. Fixtures are synthetic; no native application was launched
and no user conversation or native storage was changed. Source changes are
renderer-only; native ownership/deletion protocol and Rust are unchanged.

The targeted cleanup, concurrency and browser suites passed 131 tests before
adding the final scope-isolation case. Final results are recorded below.
TypeScript, renderer build, frontend formatting and production dependency audit
passed. The full frontend suite passed 338 files / 6,115 tests before the final
scope guard; affected checks are rerun on the final source. Thirteen development
and client helper checks passed; the Qoder codec helper still fails because the
installed Qoder SDK is unavailable/unsupported, matching the prior documented
host limitation. No assertions were weakened.

Rust build/test checks were deliberately not rerun for this renderer-only
change to avoid concurrent full Rust builds on the disk-constrained host, as
requested. Existing unrelated Rust/full-tree failures are not counted as passed.
Windows/macOS native ZCode deletion and the original screenshot's repaired-build
UI acceptance remain pending; no remote CI or push was performed.

Final targeted run: `HistoryCleanupSelection`, `HistoryCleanup`,
`HistoryTrashConcurrency`, and `NativeHistoryBrowser` cover successful cleanup
for all 22 native history identities, a stale list after success, deferred list
refresh, failure preservation, switching to another session, the last remaining
session, late detail responses, restoration and cross-Agent same-key isolation.
A later cross-Agent fixture initially asserted an automatically selected heading
rather than row preservation; it was corrected to use two actual granted Agent
sources and assert the unrelated card remains. This fixture correction is not a
product failure. Final counts and complete-suite results are appended below.

Final source verification on working tree `dce5e402` plus existing unrelated
changes: the four focused suites passed 132 tests; the full suite passed 338
files / 6,116 tests. Final TypeScript, renderer build and formatting passed.
Production audit passed. Helper limitation is the installed Qoder codec only.
No backend code is part of this change. Native repaired-build acceptance and
remote CI remain pending.
