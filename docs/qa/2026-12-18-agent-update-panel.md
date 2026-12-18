# Footer Agent update panel

Product visibility: temporarily hidden at the user's request. App gates the footer
component with updatePromptState.visible, which defaults to false. The trigger,
count and popover are not mounted for users. The implementation stays available
for later restoration; update-flow tests explicitly enable the flag. A regression
covers the hidden workspace entry without executing updates. Tests were not run.
Visibility follow-up typecheck, renderer build and whitespace inspection passed
on macOS over 299caff3e plus this working tree. Logs: /tmp/varyai-hide-updates-*.log.

The workspace footer shows a download symbol and the number of available Agent
updates. Its popover opens above the bottom-right trigger, lists installed tools
with known newer versions, and keeps active, deferred and completed update rows
visible. It remains mounted when the workspace view changes.

The workspace tool directory omits its former top update banner, including
progress and result summaries. The footer popover owns these updates; closing it
does not stop tasks or add a banner to the page. Standalone/tray surfaces retain
their existing status owner. The workspace navigation regression now checks
popover progress/results and absence of the duplicate banner. This follow-up
changes shared presentation only and applies to every managed Agent on each
platform. Regression code was updated but not executed per user instruction.
Follow-up typecheck, renderer build and diff whitespace checks passed on macOS
against e15419d0c plus this working tree; logs are /tmp/varyai-popup-only-*.log.

Version checks and commands reuse useAgentUpdates, its React Query keys and its
shared per-client lifecycle state. The panel does not install or update anything
on mount or while opening. Single and bulk updates use the existing preflight and
ambiguity confirmation; the confirmation dialog has one owner in the workspace.
Standalone directory and tray surfaces retain their own confirmation owner.

Automatic actions follow existing CLI availability. macOS desktop actions reuse
the existing native updater except bundled Hermes and the separate Codex Desktop
version. Windows automatic desktop actions are limited to the existing Claude
Desktop path; other desktop releases open the Agent's official site. Codex CLI
continues through its separately detected CLI update path. Linux desktop versions
use website fallback. Website entries are excluded from the bulk count.
The panel can only show newer versions supplied by existing discovery adapters;
Agents without a known current/latest pair do not receive invented version rows.
GLM remains outside managed Agents. Antigravity in the supplied reference is not
part of the authoritative Agent inventory.

The footer's count includes automatic and website update entries. The bulk action
counts only automatic entries, is disabled while another update/install is busy,
and preserves per-Agent operation guards. Busy workspace edits disable update
execution. A website failure uses a localized generic message. Version checks
can be retried without running an installer. Updates remain in the shared store
when the popover closes. The layout uses theme variables, a bounded scrolling
list, a narrow-window row layout and reduced-motion styling. All four runtime
languages include the same panel strings.

Verification on macOS arm64, Node 24.11.0 and pnpm 10.12.3, over 1ea40398e plus
this working tree: pnpm typecheck, pnpm build:renderer, pnpm format:check and
whitespace inspection passed. Final checks are rerun after source changes.
Tests were added before the panel implementation and extended during review,
but were not executed following the user's instruction. No installed application
was launched or updated. No native update/self-test, dark/narrow visual acceptance,
Windows/Linux execution or remote CI acceptance is claimed. No Rust files changed;
backend checks were not repeated. The user subsequently requested commit and push without running tests. The
recorded checks remain working-tree evidence; no tests were run for submission.
Remote CI availability is reported separately after push.

Regression sources: AgentUpdatePanel.test.tsx covers the managed inventory,
platform capability differences, invalid/unknown versions, missing installations,
Codex CLI separation, active/deferred retention, enabled/disabled update policy,
detection failure, website errors, bulk selection, keyboard dismissal and locales.
Existing AgentUpdates tests retain coverage of execution/preflight/verification
and navigation. These tests are unexecuted for this change.

Logs: /tmp/varyai-update-panel-typecheck-final.log,
/tmp/varyai-update-panel-build-final.log and
/tmp/varyai-update-panel-format-check.log.

## Per-tool update progress

The desktop update IPC accepts an optional progress channel, preserving callers
that omit it. Both macOS and Windows publish real download bytes and native
stages. macOS reports checking, downloading, unpacking, verifying, waiting for
normal app exit, replacement and reopening. Windows forwards the existing verified
package download, validation and deployment progress. Delivery failure is ignored
and cannot cancel the update. No private paths or updater output are sent.

The shared lifecycle store tracks progress independently per Agent, starts with
preflight, ignores late native callbacks after command completion, and then shows
version confirmation. CLI commands expose execution and version confirmation as
indeterminate stages because the external updater provides no structured byte
progress. Website-only entries do not pretend to execute a local update.

Rows show a progress bar and localized stage. Known download totals show actual
percentage and transferred/total bytes; unknown totals stay indeterminate and show
only bytes transferred. Progress remains inside the footer popover and survives
closing/navigation. Four locale stage sets match. Native command guards and
installation behavior remain unchanged.

Regression sources cover known/unknown totals, locale keys, optional IPC, failed
progress delivery and the existing desktop mocks now accepting a progress callback.
Tests were not run per user instruction. Frontend typecheck, renderer build and
format passed on macOS arm64 (Node 24.11.0, pnpm 10.12.3); the initial varyai-ops
all-target cargo check passed before the final regression source addition. Final
backend compilation and native Windows/macOS progress acceptance are recorded
separately; no installed application was updated during verification. Logs:
/tmp/varyai-update-progress-*.log.
Final cargo check -p varyai-ops --all-targets passed on the shared working tree
over f4c5171ec, including the optional/failing-channel regression compilation.
Native Windows/macOS update runs, full tests and remote CI remain unverified.

## Workspace row controls and classified failures

Workspace Agent rows now omit their AgentVersionTag entirely when the persistent
footer update owner is present. This removes the duplicate updating badge and
row update entry, while preserving standalone/tray behavior and per-Agent busy
guards. The workspace navigation regression asserts absence of both the top
banner and row update buttons during an active update and after returning.

CLI failures include install_failed:install, network, permissions, diskSpace,
runtime and updaterBusy. These codes previously looked up missing update locale
keys. All four update locale dictionaries now contain these reasons plus timeout,
cancelled and missingNode. A shared allowlist selects reason text for both the
popover and standalone status bar; unknown identifiers use the generic failed
message rather than displaying translation keys. Error stop codes now retain
their classified meaning in the update hook. No raw updater output is exposed.

The screenshot establishes a generic OpenClaw updater failure, not its root cause.
Read-only inspection found no corresponding detailed app/update report; recent
npm records containing OpenClaw exited successfully and do not explain that run.
The installed entry is a local shell launcher, so its self-updater can have a
different installation context than a normal global package. No update was rerun,
no installation was changed, and no claim is made that the underlying failure
has been repaired. Added four-locale reason and unknown-code regression sources
remain unexecuted per user instruction. Logs: /tmp/varyai-update-feedback-*.log.
The initial typecheck/build/format passed. A final typecheck after concurrent
Agent UI extension changes failed in AgentConnectionsPage reward-app typing and
agentUiExtensions.test.tsx importing a missing setLoadedAgentManifests export.
Those changes are outside this feedback fix; final shared-tree typecheck is not
accepted. See /tmp/varyai-update-feedback-typecheck-final.log.

## OpenClaw standalone local-prefix updates

The installed OpenClaw is a four-line shell launcher with an explicit
OPENCLAW_LOCAL_RUNTIME path to a locally installed Node and OpenClaw package.
Its prefix manifest references a local package tarball rather than a global npm
installation. The official updater with --yes --dry-run --json returned status
skipped, reason unmanaged-package-install and failure code installation-unclassified.
No update or installer was executed for diagnosis.

Planning now recognizes only the complete literal launcher layout, validates
the prefix manifest and installed node/npm/openclaw package names, and builds
an in-place npm install --prefix command using that prefix Node and npm-cli.js.
The launcher stays unchanged and the command does not install globally. Existing
preflight, tool reservation, package writer guard, sanitized errors and post-update
version verification remain in effect. Unknown layouts retain existing planning.
A matching Windows batch launcher has separate parsing and quoting; Windows-to-WSL
retains its existing path. Other Agent updaters are unchanged.

The command preserves the existing npm latest-target behavior and does not switch
a configured update channel. Native updater-specific migrations, service restart
or plugin reconciliation are not invoked by the prefix npm update. An actual
update and follow-up OpenClaw health acceptance remain unverified.

Added synthetic regression sources cover POSIX/Windows launcher shapes, mismatched
entry paths, extra commands, variable injection, missing npm, prefix construction
and launcher preservation. Tests were not run per user instruction. macOS cargo
check -p varyai-ops --all-targets passed in the shared tree over f4c5171ec. Native
Windows and actual updated-client acceptance remain pending. Preview data is stored
locally in /tmp/varyai-openclaw-update-preview*; do not publish raw preview output.
Compile logs: /tmp/varyai-openclaw-local-check*.log.
