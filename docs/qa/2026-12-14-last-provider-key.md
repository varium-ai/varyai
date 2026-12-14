# Last enabled provider API key protection

P1 19 originally reported all API keys disabled while the provider remained enabled
without an unavailable hint. The user subsequently confirmed the intended behavior:
when cancelling the last enabled API key, keep it checked and show a warning
immediately. This instruction supersedes the earlier list-hint direction and
resolves the product-semantic uncertainty recorded in the previous investigation.

The working tree already contained the guard. It is now verified and submitted
without changing its production logic. Both unchecking the final primary/backup
key and deleting the final enabled backup stop before draft mutation and show
“Keep at least one API key enabled.” When another key is enabled,
unchecking works normally. Saved legacy all-off data can still be opened and a
key re-enabled. Provider enable/save does not warn or implicitly change the key
pool. The provider switch stays separate from credential availability. Codex
account and subscription authentication do not enter the API-key component.

The user explicitly requested Magpie behavior; its independent provider and key
controls were inspected at bbfa00e5. The precise last-key behavior is based on the
user confirmation, not inferred from unrelated gateway-key permissions in
internal/gui/assets/providerkeys.js. No backend schema, native credentials,
routing policy or Agent protocol changes are part of this repair.

## Verification

Host macOS 15.3.1 arm64, Node 24.11.0, pnpm 10.12.3. Base HEAD 60105d52 with
concurrent history/security/provider changes preserved. A controlled reverse
regression removed only the toggle guard temporarily: the single-primary test
failed because the key became unchecked. The guard was restored immediately.
Focused ProviderKeysField and RoutingUpstreamsPanel suites then passed 148 tests.
Coverage includes both final-key positions, single-primary immediate warning,
blocked final backup deletion, normal unchecking/re-enabling, legacy restoration,
non-API exclusion and no warning on provider enable/save. All fixtures use
synthetic credentials; no user providers or credentials were accessed.

Final frontend checks are recorded below. No Cargo build is needed for this React
and locale-only change; no backend logic changed. Earlier repository Qoder runtime
and Profile Bundle acceptance failures are not counted as fixed by these tests.
Native macOS/Windows installed UI and original screenshot acceptance remain pending.
No browser action, external publication, push or application replacement occurred.

Final current-tree checks: typecheck, renderer build, frontend formatting and
production audit passed; full frontend suite passed 338 files / 6,120 tests.
Development launcher, CI policy, macOS DMG, TRAE bridge, model defaults, Pi,
WorkBuddy check-in/history, Doubao, Agent rewards, Qoder history and shared-v23
recovery helper checks passed. Installed Qoder codec helper failed with
qoder_codec_unavailable. No failing assertion was weakened. Logs are
/tmp/hawkfish-p1-19-final-\*.log and /tmp/hawkfish-p1-19-red-confirmation.log.

Only this key protection, its four locale entries, focused regressions and QA
section are submitted. In particular, provider list rendering, provider status,
other authentication, source files and backend accounting remain as before.
