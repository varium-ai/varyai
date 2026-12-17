# Hermes Desktop implementation and verification

## Native macOS installation and chat check

At the user's explicit request, removed the old managed CLI runtime under
`~/.hermes/installs`, preserving configuration, credentials, databases, sessions
and other user data. Downloaded the official macOS arm64 DMG from
`https://hermesagent.com/download/mac`, redirected to the vendor's
`rc.1-v1.0.6/HermesBundled-1.0.6-mac-arm64.dmg`. The download was 875860867 bytes.
The application passed deep/strict code-signature verification and Gatekeeper
assessment as `Notarized Developer ID`. Installed `/Applications/Hermes Agent.app`,
identity `com.nousresearch.hermes-bundled`, version 1.0.6. Detached the image and
removed the downloaded temporary DMG after installation.

The real Desktop reached its connected local-agent UI and discovered the existing
VaryAI provider. A synthetic ordinary-chat prompt received `HERMES_DESKTOP_OK` in
the visible Desktop transcript. Read-only verification found the saved reply in
Hermes state.db and successful HTTP 200 Hermes requests in VaryAI's gateway usage
log. No credentials or private transcript text are included here.

Quit the Desktop through its menu, then used VaryAI's existing Hermes Launch
button and confirmation. Native lifecycle diagnostics recorded
`initial_instances=0`, `cold_launch`, `open_ok mode=open_bundle` and
`wait_back_ok matched=1`. The reopened official Desktop retained the test reply
and its VaryAI provider selection. VaryAI kept its existing row presentation
without an added desktop version badge. Hermes Desktop was left installed and
running for the user.

During validation the development renderer on port 3001 stopped; the UI reported
`Importing a module script failed`. Restarting that renderer restored the UI
without replacing or restarting the running VaryAI backend. This was separate
from the successful provider chat. A subsequent no-side-effect tool-call test
was not sent because the background composer did not retain its input; native
structured tool/audit acceptance remains unverified. Windows execution, remote
routes, live/multi-window profiles, full security acceptance and remote CI remain
pending.

The full pre-implementation Agent/edition/platform matrix is in
[Agent feature coverage](agent-feature-coverage.md#hermes-desktop-macos-and-windows-2026-12-17).
Upstream source was inspected read-only at
`07ff4c21706bff404d6de7fc4d7b8bdd932e4e21`, especially product identity,
electron-builder configuration, MSIX manifest, home resolution and profile
preferences. The authorized installation and native checks are recorded above.

| Surface | Implementation | Verification / gaps |
| --- | --- | --- |
| macOS stable bundled and legacy Desktop | Bundle identity discovery, internal version metadata for presence, selected identity, native launch/restart | Synthetic discovery and lifecycle tests; installed stable bundled Desktop chat and cold launch passed; legacy native unverified |
| Windows classic Desktop | Known layouts, registered custom locations, exact process-image matching, existing native lifecycle | Synthetic presence/process fixtures; native module cross-target check passed; actual Windows execution unverified |
| Windows official MSIX and Microsoft Store | Current-user package family/publisher matching, package version, WindowsApps image identity, package activation | Synthetic stable package, architecture, wrong publisher, foreign executable and CLI isolation fixtures; actual package activation unverified |
| Existing Hermes CLI | Discovery/provider protocol retained; website installation entry; no Desktop launch without desktop evidence | Existing Hermes regressions; native CLI acceptance not repeated |
| Default and existing local named profiles | Shared provider edits, independent recovery, saved profile model observation/history root | Synthetic profile validation, malformed/traversal/symlink rejection, provider/header preservation and restoration |
| Desktop UI | Existing Hermes presentation; website install; existing launch/restart controls | Frontend normal/compact and CLI-only separation regressions passed; native installed Desktop and existing VaryAI row/launch observed on macOS |
| History and consent | Use selected saved local profile as source; existing grants/readers/correlation | Default Hermes synthetic reader/card regressions exist; named-profile native history and live-window selection unverified |
| Protocol and tool security | Existing Hermes providers, session-affinity header and native tool adapters retained for local backend | Native macOS ordinary chat persisted and routed successfully; a subsequent user test produced redact_restore audit evidence. Structured tool execution and notification acceptance remain unverified |
| Live profile switches / multiple windows | Saved next-launch preference observed | Live backend can legitimately differ from saved preference; unverified and incomplete |
| Remote/SSH/cloud and Light | No remote configuration rewrite; Light not mistaken for local full Desktop | Unimplemented/unaccepted local-proxy delivery; not excluded from the requested coverage |
| Canary/commit builds and simultaneous desktop variants | Reject unknown identities rather than operate on another installation | Unimplemented/unaccepted; stable detection alone is not full variant support |

Local host: macOS 15.3.1 arm64, Rust/Cargo 1.98.1, Node 24.11.0, pnpm 10.12.3.
The shared checkout advanced concurrently to `92c82adc`; these results apply to
the working-tree changes observed by each check, not later unrelated changes.
No commit/push/remote CI or installer/signing acceptance is claimed.

| Command | Result |
| --- | --- |
| `pnpm typecheck` | Passed |
| `pnpm build:renderer` | Passed |
| `pnpm test:unit` | 233 files, 5157 tests passed |
| `pnpm format:check` | Passed |
| `pnpm audit --prod` | No known vulnerabilities |
| `cargo check --manifest-path src-tauri/Cargo.toml` with incremental disabled and 2 jobs | Passed |
| `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` with the same resource limits | Passed; dependency Wry warnings remain |
| `cargo fmt --check --manifest-path src-tauri/Cargo.toml` | Passed |
| Focused backend Hermes tests | 84 passed before the last profile/home fixtures; final fixtures covered by the full suite below |
| Windows native lifecycle source compiled for `x86_64-pc-windows-msvc` in an isolated harness | Passed; sibling model-control/command boundaries stubbed, not full application Windows compilation |
| Full library and integration suites | Full cargo test passed: backend 6180 passed, 2 ignored; history 350 passed, 6 ignored; other library/integration suites passed. Initial cargo test --lib failed an obsolete CLI-only Hermes fixture, corrected and passed through full cargo test |
| Native Desktop and Linux/Windows/macOS CI | macOS stable bundled installation, ordinary chat and cold launch passed; Windows native and remote CI not performed |

## Desktop redaction card correlation follow-up

Read-only inspection of the native macOS test found an existing redact_restore
audit row with two triggers. The reply's restoration was expected, but the
history card could not find its audit because the reader always hashed the
legacy CLI source. Current Hermes declared scope uses persisted sessions.source
(`local`), a session key and an optional conversation_generations boundary.
Runtime generation is independent and must not be used as that boundary.

The shared macOS/Windows reader now uses the persisted source in schemas with
created_source and retains CLI affinity for the legacy schema. Generation joins
use the same source. Forks and shared keys remain excluded. The card counts
distinct audit records, so one audit row with two triggers counts as one.
No private transcript or audit database was changed.

A synthetic regression failed against the previous implementation with the
wrong affinity hash and passed after the fix. It checks absent and present
generation tables, conflicting CLI generations, independent runtime generation,
adjacent sessions, forks, shared keys and both reader projections. Existing
Hermes affinity/card tests also passed (18 focused tests).

Follow-up checked on macOS against working-tree Hermes changes over e9a80487;
concurrent changes are not included in a claim about another revision. Full
cargo test passed (backend 6180 passed, 2 ignored; history 350 passed, 6 ignored;
remaining library/integration suites passed), cargo check, strict Clippy, Rust
format checking and the development binary build passed. Typecheck, renderer
build, production dependency audit, CI-policy tests and Hermes installer helper
integrity checks passed. Focused AgentConnectionsPage/AgentUpdates UI tests
passed (553 tests). The final frontend full run had 5139 passed and 22 failed in
HistoryTokenUsage's concurrently edited question-mark tooltip assertions; this
unrelated working-tree change was preserved. Frontend acceptance is incomplete
for that tree, despite the earlier full frontend pass.

Quit the old development VaryAI instance through its UI and launched the newly
built development binary once, leaving the official Hermes installation and
its data intact. The live VaryAI history card for the existing Desktop test
conversation now visibly shows the existing localized redaction badge with
count 1. No repeat user message or database repair was needed. Gateway returned
to running state. The development renderer and backend remain running. This
establishes native macOS saved-conversation badge acceptance; Windows native,
structured tool notifications and the variant/profile gaps above remain pending.

Delivery remains incomplete until the outstanding native and variant/profile
paths above are implemented and verified or the user explicitly accepts a
narrower scope.

## Uninstalled Desktop presence follow-up

The user removed Hermes Desktop after the native check. The official bundle was
absent and the CLI link into that bundle was broken, but config.yaml and saved
runtime/history data remained. The Tools directory counted config.yaml as an
installation, independently of Desktop discovery. Hermes now requires a
discovered Desktop or CLI file on both macOS and Windows; retained data alone
does not count. No configuration, history, managed runtime or link was deleted.

A synthetic retained-data/custom-home regression failed before the fix and
passed afterward. All 16 installation tests passed, including broken links,
standalone CLI compatibility and existing other-Agent presence behavior. After
rebuilding and reopening the development VaryAI instance, the native UI showed
19 installed / 2 uninstalled, with Hermes under Uninstalled and its website
actions available. Gateway remained running.

The submission is isolated from concurrent work at base cb6007a5. Its frontend
full suite passed (233 files, 5165 tests), typecheck, renderer build, formatting,
production audit, development launcher, CI policy/sharding/installer integrity
and documented platform/client helper tests passed. Rust source files were
byte-compared between the tested workspace and isolated submission; all matched.
Workspace Clippy, cargo check, Rust formatting and the native development build
passed. The first full Rust run had one failure in the pre-existing c5 native
execution degradation fixture (native_history_current_binding_invalid). No
assertion was changed; focused and complete reruns are recorded below.

The focused c5 rerun passed. The complete unchanged workspace rerun then passed:
backend 6181 passed / 2 ignored, history 350 passed / 6 ignored, and all remaining
library/integration suites passed. No test assertion or security behavior was
changed to obtain this result. Windows native execution and remote CI remain
pending at submission time.
