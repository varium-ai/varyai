# Installed Agents in security filters

Security event details and all tool calls now populate the Agent selector from
`useInstalledHistoryAgents`, the shared installation inventory. It combines the
Tools/Agent desktop evidence with CLI executable detection and external OMP.
A saved security record alone does not create an installed Agent option.

Each installed managed Agent and OMP retains its brand icon and stored query
identity; history identity `grok` maps back to security identity `grokbuild`.
Retired GLM and compatibility record identities such as OpenAI and `claude_code`
do not appear as independent Agents. Claude Code's existing compatibility query
continues to cover `claude_code`. All applications retains access to stored rows
from uninstalled Agents and unidentified OpenAI-compatible clients.

Loading and missing detection results show only all applications. A failed probe
preserves an active filter instead of treating the failure as an uninstall. A
successful detection that excludes the selected Agent resets it and pagination.
The shared query refreshes on mounting and the normal React Query focus/reconnect
lifecycle; installation detection remains presence-only and never launches clients.
No native, protocol, audit-persistence or policy behavior changes.

The [coverage matrix](agent-feature-coverage.md#installed-security-filter-agents-2026-12-14)
was recorded before implementation against the full Agent inventory and backend
registries. The same renderer and existing native detection serve macOS and
Windows. Native GUI and platform acceptance remain unverified.

Verification on working-tree changes over `5f8e3896`, macOS 15.3.1 arm64,
Node 24.11.0 and pnpm 10.12.3:

- Test-first: the panel suite failed 27 cases before implementation, covering
  absent OpenAI/GLM entries, each installed Agent, empty/loading inventories and
  uninstall reset. After implementation, four focused suites passed 181 tests,
  including shared detection and security page integration.
- Each of the 21 managed Agents plus external OMP is tested alone in both event
  views, checking that uninstalled alternatives are absent and queries preserve
  exact identities. Both views retain per-Agent icons and selected values.
- Final frontend suite: 336 files / 6,023 tests passed. Typecheck, renderer
  build, formatting and production dependency audit also passed.
- Backend code is unchanged. Rust checks are not rerun for this renderer change;
  earlier Qoder/profile-bundle failures remain documented in the previous report.
- CI monitoring was stopped at the user's request. No remote CI acceptance is
  claimed for these working-tree changes.

Logs: `/tmp/varyai-installed-security-*.log`. No native application was launched
or replaced and no audit records were deleted.
