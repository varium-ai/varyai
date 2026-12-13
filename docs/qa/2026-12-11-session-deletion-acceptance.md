# Session deletion acceptance by Agent

## Result and evidence levels

This run checks whether clearing a VaryAI conversation also removes its native
Agent conversation. Complete desktop acceptance has not passed. Several adapters
deliberately retain native data, three managed Agents reject native cleanup, and
Codex retains a state-database thread row after its rollout is purged.

Inventory: all 22 frontend IDs, including historical GLM, and the 22 native
history identities, including external OMP. `grokbuild` uses history ID `grok`.
CLI, desktop, domestic/international editions and platforms are separate acceptance
surfaces. No Windows or Linux runtime acceptance is implied by macOS results.

Evidence in the table means:

- **History lifecycle**: executed the production list/move/restore/purge functions
  through the existing test harness in a disposable home, checking a target and
  neighboring native record. This is backend acceptance with synthetic records,
  not a click through the running application.
- **Native CLI list**: the installed CLI recognized the synthetic target and
  neighbor before mutation. A fresh CLI process checked the list after every
  history operation. No model request or credential-backed account was needed.
- **Mock lifecycle**: the native API was replaced by a controlled test runtime;
  this establishes orchestration and failure handling, not installed-client behavior.
- **Source only**: implementation inspected; native operation was not executed.

## Per-Agent results

| Agent and variant | VaryAI after purge | Native data after purge | Evidence and acceptance gap |
| --- | --- | --- | --- |
| Claude Code CLI (`claude`) | Absent from active list and trash | Selected project journal removed; neighbor remains | History lifecycle passed. Installed CLI resume/list and desktop extension caches unverified. |
| Claude Desktop Code/Cowork (`claude-desktop`) | Absent in isolated profiles | Native card and owned Cowork artifacts removed after archive/purge | Existing two-profile public history regression passed. Actual desktop sidebar, cloud chat and restart unverified. Independent CLI journals retain their separate ownership. |
| Codex CLI/Desktop (`codex`) | Absent from active list and trash | Rollout removed; **state_5.sqlite threads row retained** | History lifecycle and explicit retained-row probe passed. Desktop deletion parity fails storage completeness; whether the retained row remains visible is unverified. Local desktop catalog round trip passed separately. |
| Gemini CLI (`gemini`) | Absent from active list and trash | Session JSON removed; neighbor retained in native list | **Installed CLI list lifecycle passed**: visible → move absent → restore visible → move absent → purge absent. Resume was not attempted. |
| Grok Build CLI (`grokbuild` / `grok`) | Absent from active list and trash | Selected session family removed; neighbor remains | History lifecycle passed; existing owned-child/search-catalog regression passed. Native CLI search/resume unverified. |
| OpenCode legacy JSON (`opencode`) | Absent from active list and trash | Session, owned messages/parts and diff removed; neighbor remains | Public history legacy regression passed. Installed desktop/CLI acceptance unverified. |
| OpenCode SQLite v1/v2 (`opencode`) | Hidden; no recoverable trash entry | **Native database bytes unchanged** | Public history tests passed and explicitly compare the native snapshot unchanged. Native deletion parity fails. |
| OpenClaw file history (`openclaw`) | Hidden; no recoverable trash entry | **Native session files retained unchanged** | Public history regression passed, including neighbor and byte preservation. Native deletion parity fails. Database-backed layout is source-only Vary-only behavior. |
| Hermes file-only (`hermes`) | Absent from active list and trash | Selected standalone session removed; neighbor remains | Public history regression passed. Installed CLI unverified. |
| Hermes database/combined stores (`hermes`) | Vary-only suppression | **Native data retained** | Effect selection regression passed; full database lifecycle is source-only in this run. Native deletion parity fails. |
| Pi CLI (`pi`) | Absent from active list and trash | Selected journal removed; neighbor remains | History lifecycle passed. Installed CLI resume unverified. |
| WorkBuddy China Desktop (`workbuddy`) | Absent in mock lifecycle | Native delete API required; test uses native deleted marker, not physical database erasure | Mock lifecycle and retry/receipt test passed. Actual client sidebar, cloud mirror and restart unverified. File journals are not unconditionally erased by this path. |
| WorkBuddy AI international Desktop (`workbuddy-ai`) | Absent in mock lifecycle | Same native lifecycle contract in its separate edition/profile | Mock lifecycle passed separately for this edition. Installed international app absent from standard Applications path; actual runtime unverified. |
| Qoder China (`qoder`) | Absent from active list and trash | Selected transcript removed; neighbor remains | History lifecycle passed. Running desktop sidebar/catalog and restart unverified. |
| Qoder international | Not accepted | No international native deletion acceptance established | Current root adapter is China-specific; do not infer international parity from Qoder China. |
| Doubao Work Desktop (`doubaowork`) | Native cleanup disabled | **Native/account conversation retained** | Unsupported effect/UI checks passed. Gateway observations are independently removable from VaryAI visibility only. Native deletion parity unavailable. |
| TRAE China Desktop (`trae`) | Hidden; no recoverable trash entry | **Native history/logs unchanged** | Public history regression passed. Native deletion parity fails. |
| TRAE international Desktop (`trae-intl`) | Hidden; no recoverable trash entry | **Native history/logs unchanged** | Separate-edition public history regression passed. Native deletion parity fails. |
| Kimi CLI/Desktop (`kimi`) | Absent from active list and trash | Archive retains data; purge removes selected session directory | History lifecycle passed after honoring idle guards; neighbor remains. Installed desktop/CLI and archive views unverified. |
| Qwen Code CLI (`qwen`) | Absent from active list and trash | Selected JSONL removed; neighbor retained in native list | **Installed 1.0.0-preview.2 CLI list lifecycle passed** with its flat project journal layout. First nested-layout fixture was not recognized by the native list and was not counted as acceptance. Resume, desktop integrations and 0.29.x native runtime unverified. |
| ZCode Desktop (`zcode`) | Archive/purge implementation exists | Archive changes task flag; purge calls bundled native session server | Synthetic archive ownership/activity regression passed. Native server purge, live sidebar and restart not executed; permanent deletion unverified. |
| DeepSeek Harness CLI/Desktop (`deepseek-harness`) | Absent from active list and trash | Selected versioned session directory removed; neighbor remains | History lifecycle passed using canonical `.dsh` fixture root. Native desktop sidebar and CLI resume unverified. |
| T3 Code Desktop (`t3code`) | Native cleanup disabled | **Native event/projection history retained** | Unsupported effect/UI checks passed. Native deletion parity unavailable. |
| BosAgent legacy/China/international Desktop (`bosagent`) | Native cleanup disabled | **Native journals and desktop registry retained** | Unsupported effect/UI checks passed. No edition accepted as native deletion support. |
| GLM historical ID (`glm`) | No current native history adapter | No native mutation established | Frontend compatibility ID only; not a current history Agent. Unsupported, not silently excluded. |
| External oh-my-pi CLI (`omp`) | Absent from active list and trash | Selected journal removed; neighbor remains | History lifecycle passed separately from Pi/BosAgent. Installed CLI unverified. |

## What “permanent” currently means

The history view can permanently suppress a native identity even when the native
record remains. A null receipt or gateway cutoff is deliberately retained so an
old record does not immediately reappear. Therefore absence from both the list
and trash does not establish erasure of every VaryAI metadata byte. Gateway
observations, security audits and usage records have independent retention; this
operation does not establish their deletion.

File recycling stages owned artifacts before purge and then removes the staged
copies. Native archival leaves the conversation available to the owner's archive
until purge. WorkBuddy uses its native logical deletion contract; a deleted marker
and historical journal bytes must not be described as physical database erasure.
No remote/cloud deletion is inferred from local file removal.

## Executed checks

Host: macOS arm64; Rust 1.98.1, Node 24.11.0, pnpm 10.12.3. The shared workspace
advanced concurrently from `f0592dbd43e5805c4cf5611e87a9d6fca5830974`; no application
source, credentials, grants or user conversations were changed by this audit.
No stage/commit/push, installation, restart or production purge was performed.

- `cargo test --lib --manifest-path src-tauri/Cargo.toml session_manager::history::trash -- --nocapture`:
  **20 passed, one optional native harness ignored**. Child-process results are
  nested executions and are not counted a second time.
- `pnpm exec vitest run tests/components/HistoryCleanup.test.tsx tests/components/GatewayHistoryTrash.test.tsx tests/components/NativeHistoryBrowser.test.tsx tests/lib/nativeHistoryApi.test.ts`:
  **49 passed across four files**.
- `pnpm test:workbuddy-history`: **eight passed**, four native API contract cases
  for each edition, including identity changes, cancellation and Windows profile
  mismatches. These use mocks, not actual desktop sessions.
- An initial Cargo `gateway_trash` name filter selected zero tests and is not
  counted as verification.
- The corrected `gateway_bin_survives_restart_and_only_hides_through_observed_cutoff`
  regression passed separately: one test. This verifies VaryAI observation
  suppression and restart persistence, not native client deletion.
- Explicit optional harness: four lifecycle operations each for Claude, Codex,
  Pi, OMP, Grok, Qoder, DeepSeek Harness and Kimi. Separate installed native CLI
  lists checked Gemini and Qwen after all four operations. Neighbor controls
  remained present. Kimi's immediate repeat after restoring correctly hit the
  native activity guard; the fixture was aged before the accepted rerun.
- Initial DeepSeek fixture used the wrong directory and failed before any native
  mutation. The final `.dsh` fixture passed; this setup failure is not assigned to
  the application.

Logs/results: `/tmp/varyai-deletion-acceptance-*`,
`/tmp/varyai-deletion-gemini-results.json`,
`/tmp/varyai-deletion-qwen-flat-results.json`,
`/tmp/varyai-deletion-file-adapters-results.json`,
`/tmp/varyai-deletion-file-adapters-followup-results.json` and
`/tmp/varyai-deletion-dsh-results.json`. These temporary probes use only synthetic
records and disposable homes. The native CLI records were seeded as fixtures,
not generated by a model conversation; native continuation is a separate check.

The audit's source hashes and final concurrent revision are recorded in
`/tmp/varyai-deletion-acceptance-manifest.json`. This report introduces no
application logic change; full build/release checks were not repeated for a
documentation-only audit.

## Desktop control blocker

Initial app discovery timed out. A later retry enumerated the running clients,
but VaryAI, WorkBuddy and Claude window binding returned
`Computer Use server error -10005: cgWindowNotFound`. Finder accessibility and
desktop capture worked, so complete loss of desktop control or missing permission
is not established. VaryAI also has multiple installed/build copies with one
bundle ID; selecting the exact running path removes that ambiguity but did not
resolve window lookup. Attempting to foreground an existing client did not fix it.

Actual app windows must be visible and bindable before client sidebar and restart
acceptance can proceed. Bringing the existing windows onto the active desktop is
the first recovery step; inspect host accessibility/screen-recording permissions
only if lookup still fails. The exact underlying cause remains unconfirmed.

### Authorized restart follow-up

The user subsequently authorized closing and reopening the affected clients.
WorkBuddy window binding timed out, and Dock binding also timed out. After
checking the exact installed executable and its parent relationship, the audit
sent SIGTERM only to the WorkBuddy main process and verified that it exited.
Opening the same installed application through the desktop tool started a new
main process (PID 97275 became 34920). Window binding timed out both during
relaunch and on the later retry, so this client restart did not restore desktop
access. No conversation/configuration was deleted and no application was replaced.
Other clients were not restarted after this control failed to improve access.
