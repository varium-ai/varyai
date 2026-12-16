# TRAE launch preparation and connection diagnostics

Windows tester reports repeatedly showed `directory_acl`, missing launch settings
and stale December 10 debug endpoints. A disposable PowerShell ACL probe succeeded.
Later reports confirmed newly launched VaryAI and TRAE processes still lacked the
setting. These observations identify launch preparation as the failure stage;
they do not identify which subprocess environment or existing-directory operation
failed. The exact historical root cause remains unverified.

Code inspection found that preparation invoked PowerShell for directory DACLs,
discarded its output, and mapped failures to a generic disconnected error. Explicit
Reapply only reset the outbox and scheduled preparation after returning success.

The fix removes that interpreter dependency on Windows, using a directory handle
opened without reparse-point traversal and a protected inheritable current-user
DACL. Owner/group are preserved. Both TRAE editions now await consented launch
preparation on Reapply and return failure before mutating the retry outbox. The
per-Agent switch lock serializes preparation with restore. macOS uses the same
Reapply sequencing with its existing private-file behavior. Delivery still waits
for native chat readiness; no client is launched automatically.

New fixed-field logs cover native ACL sub-operations and Win32 errors, launch
configuration, Reapply timing, local endpoint parsing, helper spawn/exit, pipe/socket
transport, target discovery, chat bootstrap and native model rejection. Waiting
and failure are separate outcomes. Backend duplicate states are limited to once
per 30 seconds; helper errors are likewise limited per stage/reason. Helper stderr
is drained through a bounded-line allowlist parser; arbitrary stderr and native
error text are discarded. Helper revision 32 refreshes older resident helpers.

The pre-implementation matrix in the coverage ledger covers APP_IDS, CLI/desktop
variants, domestic/international editions and the connection registry. Only the
two TRAE connection adapters change; other native/protocol/security paths remain.

## Verification

Working tree over `e219e4fe`, macOS 15.3.1 arm64, Rust/Cargo 1.98.1, Node 24.11.0,
pnpm 10.12.3. Native Windows installation and actual TRAE connection acceptance
are pending; source changes have not been deployed to the tester. No automatic
elevation, application replacement or security-policy relaxation was performed.

- TRAE-filtered Rust suite: 80 passed, 3 ignored.
- Both-edition retry fixture: passed; preparation failure preserves outbox,
  successful preparation precedes retry, disabled connection does not prepare.
- Native-directory implementation guard: passed on macOS. Windows owner/group,
  inherited ACEs, repeatability, file refusal and reparse checks are included in
  Windows-only tests; these have not executed locally.
- Native directory module and Windows-only tests compile for
  `x86_64-pc-windows-msvc` in an isolated harness; strict target Clippy passed.
  This is not a full Windows application build or native execution.
- Bridge Node suite: 95 passed, including safe failure classification and native
  helper refresh expectations.
- TypeScript, renderer build, renderer format check and 6361 frontend tests passed.
- Cargo check and strict Clippy passed on the final macOS implementation.
- Final logging fixtures passed (duplicate suppression and helper line filtering).
  Full Rust library suite: 8658 passed, 1 failed, 58 ignored. The failure is the
  previously reproduced installed-Qoder codec unavailable check. Integration suites
  after the library failure did not execute; no unrelated assertion was disabled
  or weakened. Production dependency audit found no known vulnerabilities.

The already pushed Hermes commit has separate CI and does not validate these
uncommitted TRAE changes. Live Windows logs and successful native delivery must
be verified after building the repaired revision.

## PR 156 Linux CI correction

The Linux job for `e0ec9785` failed strict Clippy at `trae_bridge.rs:543` because
`Outcome::Failed` was imported outside the macOS/Windows-only helper startup
block. The import now uses the same platform condition as its call sites.
`Ready` and `Waiting` remain available on Linux for existing helper-state checks.
No warning suppression, assertion change or runtime-policy change is involved.
Local macOS strict Clippy passed for this correction; focused connection-log
tests and the corrected revision's remote platform matrix are tracked separately.
