# Footer Agent update panel

The workspace footer shows a download symbol and the number of available Agent
updates. Its popover opens above the bottom-right trigger, lists installed tools
with known newer versions, and keeps active, deferred and completed update rows
visible. It remains mounted when the workspace view changes.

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

