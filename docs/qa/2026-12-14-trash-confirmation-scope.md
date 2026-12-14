# Recycle-bin confirmation scope: P1 items 13 and 12

The current shared branch reproduced a confirmation-copy conflict for item 13.
A Vary-only record showed “Clear VaryAI record” in its button and dialog title,
while its confirmation body still said “Permanently delete the selected entries”.
The next sentence then correctly said the original Agent history remains. All
four locale regressions failed before implementation. A mixed selection also
counted local-only and gateway-only records as permanent-deletion targets.

The confirmation now uses clear-record copy for Vary-only/gateway-only selections.
Mixed selections count only native-capable records in the permanent-deletion
sentence and retain separate notices for retained native history and gateway
records. The command, selected entries and every deletion capability remain
unchanged. This is a shared renderer and locale change on macOS and Windows;
it does not add native deletion or enlarge any operation's scope.

## Operation semantics and item 12

Moving a row to trash uses its backend-reported cleanupEffect. NativeRecycle
stages known native files; NativeArchive archives a supported native record;
VaryOnly stores a VaryAI visibility receipt while retaining Agent history.
Gateway-only cleanup changes VaryAI observation receipts and cutoffs. Restore
reverses the supported action. Purge permanently removes staged/native artifacts
only for supported adapters; a Vary-only purge removes its recycle-bin entry
while keeping the conversation hidden in VaryAI. Historical usage/audit ledgers
are independent. An unsupported record does not gain native deletion through
clearing the bin.

Consequently “the original Agent session still exists” is expected for an
explicit Vary-only/gateway-only record and for an archived record before its
supported purge. It is not sufficient evidence of a new native-delete failure.
For item 12, the original Agent, cleanupEffect, native version, receipt and source
journal remain unavailable. No deletion scope was expanded and no additional
backend defect was reproduced. Native-specific acceptance remains open.

The existing full per-Agent cleanup capability ledger remains authoritative;
this confirmation change applies to each Agent/edition's reported effect. Tests
include every shared history identity in the existing regression inventory and
four actual runtime locales. No unsupported source adapter is marked accepted.

## Magpie reference

Pinned yetone/magpie bbfa00e5 sessions client distinguishes file trash, Forget
and gateway-only suppression. Its move confirmation explicitly says gateway
cleanup leaves Agent files elsewhere untouched and usage retains its totals.
Its purge operates on its own trash records. This supports separate operation
semantics, not deletion parity for a Vary adapter or permission to broaden native
mutation. Source reviewed from /tmp/vary-p1-28/magpie-client.js and the existing
research source ledger.

## Verification

Host macOS Darwin 24.3.0 arm64, Rust 1.98.1, Node 24.11.0 and pnpm 10.12.3.
Implementation began over 60105d52; the shared HEAD advanced to e45d51ff through
another worker's provider-key commit. Only the renderer, four new locale keys,
a dedicated regression and this documentation/coverage section are staged for
item 13. Concurrent backend/provider/security work is preserved.

- Test-first red run: four locale cases failed with the conflicting permanent
  deletion sentence in a clear-record confirmation.
- Final focused renderer suite: 734 passed, including 12 new actual-locale tests
  for retained native, gateway-only and mixed selections, plus existing all-Agent
  cleanup semantics, gateway cutoff and per-entry operation isolation cases.
  Selected references passed to onPurge remain exactly equal to the original
  selection, and no mutation happens before confirmation.
- Existing shared Rust test artifact: trash_tests reported 11 passed, one native
  replay ignored, using only isolated temporary data and disposable grants.
  It includes unsupported Vary-only cleanup, native file roundtrips, explicit
  archive/delete fake adapters, OpenClaw/Hermes native retention and legacy
  OpenCode files versus database effects. This proves those synthetic contracts,
  not installed native deletion. No Cargo rebuild or real history operation
  was required. The artifact was also used by prior tasks; it does not establish
  fresh compilation of the latest concurrent backend tree.

Final-tree frontend checks passed: typecheck, renderer build, format check and
all 6,132 unit tests in 339 files. Production dependency audit reported no known
vulnerabilities. Development, CI-policy, macOS packaging, TRAE bridge, model
fallback, Pi identity, WorkBuddy authentication/history, Doubao check-in/history,
Agent rewards, Qoder history and shared-v23 recovery helpers passed. The installed
Qoder codec helper retained one failure (`qoder_codec_unavailable`), disclosed
before committing; no helper behavior/assertion was changed. Logs and structured
results are in `/tmp/vary-p1-13/check-results.json` and the referenced check logs.
 Full backend builds and all-target tests are not repeated for this UI-only
change; no backend source is delivered. Original Windows 0.5.0 attachment, exact
Agent/capability in item 12, installed-client sidebars after refresh, Windows/native
acceptance and required platform CI remain pending. No application was installed,
launched or replaced, and no real session was moved, purged or restored.
