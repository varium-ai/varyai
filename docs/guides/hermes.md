# Hermes Desktop

Install Hermes Desktop from [the official website](https://hermesagent.com/),
then use **Tools / Agent → Rescan installations** in VaryAI. VaryAI's Hermes
install action opens the website. It does not download a checkout or provision
Python. Keep the existing Hermes row and controls; no additional Desktop version
badge is introduced. The desktop application's updater owns its bundled runtime;
VaryAI does not update that runtime by invoking an unrelated CLI on PATH.

macOS discovery recognizes the official `com.nousresearch.hermes-bundled` and
legacy `com.nousresearch.hermes` identities, including renamed bundles in the
supported application search locations. Windows discovery checks classic
installation locations, uninstall registrations and current-user official
MSIX/Store package identities. A standalone CLI remains a separate presence
signal and does not enable the Desktop launch button. After uninstalling, retained
configuration, history and runtime data do not count as an installed application;
rescan installations to refresh the row.

Connect Hermes to publish VaryAI's provider catalog. The default local runtime
uses `~/.hermes` on macOS and `%LOCALAPPDATA%\hermes` on Windows. An explicit
VaryAI configuration directory remains authoritative. `HERMES_HOME`, Desktop's
isolated user-data home, suffix-isolated homes, and the Windows user environment
and legacy home fallback are respected. If the two applications were launched
with different environment overrides, select their actual shared configuration
directory in VaryAI before connecting.

Existing local named profiles with a regular `config.yaml` receive independent
provider edits and recovery receipts. Non-provider settings and native providers
are preserved. Disconnect restores owned fields in each profile independently.
After creating another profile while connected, reapply the connection before
using its VaryAI providers. Desktop's saved local profile preference takes
precedence over the CLI's `active_profile` for observing the native model and
selecting the local history root. Existing history grants still apply; selecting
a different root does not bypass consent.

After connection changes, use the existing launch/restart action to reload the
Desktop backend. Process identity, current user/session and configuration checks
remain part of the platform lifecycle implementations. A restart observation
establishes that the desktop process reappeared, not that a model request reached
the provider. Verify that separately with a new conversation.

Remote/SSH/cloud connections execute their backend on another host. Editing
local configuration cannot connect that remote backend to this computer's local
proxy. Hermes Light, canary/commit variants, live profile switches, remote routes
and alternate simultaneous desktop installations remain explicitly unaccepted
in the [coverage record](../qa/2026-12-17-hermes-desktop.md). They must not be
reported as supported solely because default local Desktop discovery succeeds.

Native macOS stable bundled installation, provider reply, cold launch and saved
redaction-card correlation passed. Windows native execution, structured tool
observations and notification delivery still require platform acceptance.
Synthetic tests and cross-target typechecking do not establish those results.
