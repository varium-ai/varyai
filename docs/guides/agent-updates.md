# Agent updates

The Tools/Agent page starts one background task per selected CLI when **Update
all** is pressed. Individual **Update** clicks also start independently: checking
or updating one Agent leaves other Agents' update buttons available. Each Agent
is reserved before preflight, so repeated clicks cannot start the same update
twice. Concurrent starts share the progress counts and retain every result.
Independent native updaters can run together. Commands that may
write shared package-manager state, including installer fallbacks and uncertain
targets, wait for a shared writer slot. A slow native updater does not hold that
slot or delay other tools.

Each running tool shows its own updating indicator. The update notice lists the
active tools and counts completed tasks, including failures. Each task checks the
installed version after its update command exits; a successful exit without a
verified version increase is reported as unverified. One tool's failure does not
stop the other tasks, and raw command output is not shown in the update notice.
If a successful CLI update's first version probe returns no version or fails,
the page retries that observation twice at one-second intervals. It does not
rerun the update command, retry an unchanged readable version, or turn a failed
update command into a success. Persistent probe failures remain unverified.

For a single tool, the notice names the outcome directly, such as
`Pi updated: 1.4.0 → 1.5.0`, without a batch count. Multiple verified updates show
the number of updated tools followed by their version changes. Mixed batches
count updated, failed, unverified and not-started outcomes separately, omitting
zero counts. Unverified results are not presented as successful updates or
command failures.

Switching workspace tabs leaves tasks running. Returning to Tools/Agent restores
their progress and results, including tasks that finished while the page was
closed. This state lasts for the current renderer session; it is not a durable
job history across application restarts. Duplicate starts are blocked in the UI,
and the backend separately reserves each tool to prevent overlapping operations
from another window. Shared package-manager writers wait asynchronously instead
of failing because an unrelated update is active.

Installation probing and confirmation still happen before updates start. Multiple
installations or an uncertain target require confirmation because a command may
update only one installation. Connection and model writes are guarded only for
the tools being checked, installed or updated. Other tools keep their connection
switches, model pickers, visibility settings, recovery and restart actions
available. A tool's guard is released after its own version check finishes,
without waiting for the rest of the batch. Cancelling confirmation or failing
preflight releases the selected tools too. Workspace navigation and read-only
rescans stay available. Updates do not start an Agent or replace the running
Vary AI application.

Regression tests use deferred synthetic update commands and temporary fixtures;
they do not run real installers or modify installed tools.

The Hermes background installer uses the official non-interactive bootstrap
on Windows, macOS, and Windows-backed WSL. It skips the interactive setup and
gateway prompts. The installer process has a ten-minute deadline. If it
times out, the directory releases the install button and asks the user to
check the network and rescan. A completed install still needs a working CLI
version before the directory reports success.

Updates keep the active installation's package manager: Homebrew formulae and
casks use Homebrew, npm installations use their associated npm, and pnpm
installations use pnpm on both POSIX and Windows. Managed Pi installations use
the absolute Pi launcher with `update`, preserving the managed release directory
and its bundled Node runtime. When no package-manager anchor is available, Pi's
fallback is `pi update` without an npm fallback that could update another copy.
This follows the [official Pi update contract](https://pi.dev/docs/latest/cli).

Official Homebrew formulae and casks read their latest version from Homebrew's
public metadata, after identifying the channel from the installed receipt. A
newer npm release does not produce an update button when that version is not
available through Homebrew. Failed Homebrew metadata checks do not fall back to
npm. Third-party taps retain their existing upstream checks and update commands;
they are never replaced with a similarly named Homebrew core package. A
Homebrew refusal to load an untrusted tap gets a specific, sanitized explanation.
Vary does not change Homebrew trust settings automatically.

Desktop update failures show a localized explanation for known failure codes:
download, package verification, archive extraction, replacement, recovery,
changed installation, unsupported channel/platform, or
missing installation. Unknown errors and raw CLI output remain private. A
successful command still requires an observed version increase before the UI
reports success. Pi's obsolete fixed "Individual settings" label is removed;
the actual per-Agent settings action remains in connected tray details.

The explicitly ignored publisher acceptance test downloads and stages Qoder CN,
Doubao Work, and Kimi Code packages, then checks their signature, identity,
architecture, and version. It never installs or launches these applications and
is separate from the synthetic default test suite.

If a desktop application stays open after its updater requests a normal quit,
the update is deferred. Its version row shows a muted **Waiting to update** hint,
and its update button becomes available again. No global error banner is shown
for that condition, and it counts as neither an updated tool nor a failed tool in
the final batch notice. Other updates continue. The row hint survives workspace
navigation and unrelated update tasks during the current renderer session; a
retry clears it for that tool. Nothing is automatically retried or reported as
installed. Save work, fully quit the target application and click its update
button again when ready.

On macOS, the updater waits for the original process IDs to disappear from the
kernel instead of relying on AppKit's cached `isTerminated` state. Permission or
unknown process-state results retain the waiting state. It does not force-quit
an application or replace it while a captured process is still present. Existing
Windows/Linux desktop-updater limitations remain unchanged; the deferred-result
presentation is shared renderer code on every supported platform.

## Managed desktop installation and mirrored release manifests

When configured (`VARYAI_AGENT_PACKAGES_BASE_URL`, defaulting to
`https://www.varyai.net`), the desktop installer and updater query
`/api/v1/agent-packages/latest` for `claude-desktop` and `codex` on both macOS
and Windows. Downloads use `GET` with browser `User-Agent`, `Range` resume, and
mandatory SHA-256 verification against the manifest. Before installation or
replacement, macOS verifies `.dmg`/`.app` bundles with `hdiutil verify`,
`codesign --verify --deep --strict`, `CFBundleIdentifier`, and official
`TeamIdentifier` (`2DC432GLL2` for Codex, `Q6L2SF6YDW` for Claude Desktop);
Windows verifies the MSIX archive (`AppxManifest.xml` identity, `AppxSignature.p7x`,
and computed `PublisherId`: `2p2nqsd0c76g0` for Codex, `pzs8sxrjxfjjc` for
Claude Desktop) and PowerShell `Get-AuthenticodeSignature` before running
`Add-AppxPackage`. Installed desktop apps are not auto-launched so users can
enable Vary AI routing before first launch. When the backend manifest is
unavailable, installation falls back to opening the official vendor download
website.

On Windows, clicking install requests UAC elevation before the first
`Add-AppxPackage` call via a dedicated STA-initialized `ShellExecuteExW`
thread and waits for the elevated process to finish. The elevated command is
compacted into a short `-Command` invocation (well under `ShellExecuteExW`'s
~2,048-character parameter limit), re-verifies the package SHA-256 while
keeping a read-shared handle open, and only installs for the same Windows
account. In the clean Windows PowerShell process, Appx can auto-load its
dependencies from `$PSHOME\Modules`. The installer restricts `PSModulePath` to
that directory before explicitly importing the system Appx manifest.
Cancelling UAC, supplying credentials for a different account, or a
failure returns the existing installation error. `varyai.log` records the target
app ID, failing stage, Win32/COM error codes, and `0x8xxxxxxx` deployment
HRESULTs (including inner exceptions). Raw PowerShell errors can contain local
paths and are discarded.

In **Tools/Agent → Not installed**, Claude Desktop and Codex can download at
the same time. Use **Stop download** on the corresponding row, including while
it shows 0%. The row becomes available for a new install once the installer
acknowledges the stop. A brief toast names the stopped download without moving
the list. Stopping a download discards its temporary files; the
next click starts a new download, not a resume of the cancelled task. The
other row keeps its own progress. Stop is not offered during final installation
or for downloads opened in a browser.
