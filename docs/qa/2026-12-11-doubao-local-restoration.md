# Doubao Work official local restoration

## Latest native result (2026-12-12)

The macOS development build passed the authorized native text-restoration check after the history-sync adapter was added: the final displayed user message and assistant quotation contain the original local value, reopening the conversation preserves it, the committed audit action is `redact_restore`, and the matching Vary conversation card/detail display one redaction. This is acceptance of the bounded live native text path, not Windows, every Agent, or persistent restoration after process restart.

The decisive defect was a second delivery lane: `/im/chain/single` overwrote restored completion text with the remote masked message. Passive Network observation showed both completion responses already restored while this later JSON response still contained references. The adapter now restores only supported visible text, brief and TTS fields in synchronized messages whose conversation matches the official ACK. Tool blocks and opaque metadata are preserved. Mappings remain memory-only and expire after 600 seconds; remote history after expiry or restart can still show references. A model may abbreviate a reference or describe it as redacted; abbreviated references are never guessed or resolved.

Audit ACK binding uses a bounded asynchronous queue and worker retries outside forwarding. It associates committed findings (including aggregated rows with a local-session attribution) to the final native conversation without storing matched plaintext.

Earlier sections below record investigation stages and superseded blockers. Their failures are historical, not the latest native result.

## Result and scope

The official desktop completion adapter now supports the configured `redact_restore` action for recognized request text and the same request's visible native SSE reply. Previously the legacy inspector deliberately refused this action because it had no response restoration lane. This change keeps that rule action and adds the missing response lane instead of downgrading the action.

The client still sends its official authenticated request once. Request text uses the existing transactional token store and detectors. The adapter captures response interception on that request, takes its response stream, reads bounded chunks, restores native visible text and fulfills the original browser response. No account credentials or model configuration are copied to another provider. Audit persistence remains asynchronous and auxiliary audit-summary failures do not cancel forwarding.

Mappings are request-local and memory-only. Only exact authorized references resolve. Text fragments are joined by native message and block identity, including `CHUNK_DELTA` after a supported target. Replacement/deletion breaks append continuity. Tool carriers and opaque metadata remain untouched. The adapter does not fabricate Chat completion/history evidence.

The implementation is shared by macOS and Windows; their existing native endpoint discovery remains separate. Windows native execution is unverified. Other Agents retain their existing adapters and acceptance states; the complete pre-implementation inventory is in `agent-feature-coverage.md`.

## Behavior limits

- Replies are buffered locally until EOF before delivery. The client waits for completion instead of showing incremental tokens. Request framing remains native.
- Captured response bodies have an 8 MiB limit, with at most 64 active restoration requests and a 10-minute deadline. Unsupported successful response formats and restoration failures fail closed. Official non-200 errors, including quota errors, retain their native response.
- Attachments, executable tool inputs, background continuation APIs and persistent remote history are outside this request-local adapter. References fetched later from remote history may remain references. This is partial native restoration coverage, not whole-client restoration acceptance.
- The development application was rebuilt and restarted for native acceptance; the installed Vary application was not replaced.

## Verification

Host: macOS 15.3.1 arm64, Rust 1.98.1, Node 24.11.0, pnpm 10.12.3. Base revision: `f0592dbd` plus the shared dirty working tree. No commit or push was made. Checked source hashes (SHA-256 prefix):

| Source | Hash |
| --- | --- |
| `src-tauri/src/services/doubao_work.rs` | `fa971a0e76916391` |
| `src-tauri/src/services/doubao_work/restoration.rs` | `d05379bcf88b98ee` |
| `src-tauri/src/proxy/security/doubao_restoration.rs` | `7c6eb95c8ca99014` |
| `src-tauri/src/proxy/security/mod.rs` | `9ec0863a2756f623` |

| Check | Result |
| --- | --- |
| `cargo test --lib --manifest-path src-tauri/Cargo.toml doubao` | 43 passed, 3 explicit live checks ignored; final source |
| Native mock Chromium round trip | Passed in isolated child process: tokenized outbound request, restored visible reply, preserved model/headers, stream close and request cleanup; success, read error, malformed reply, cancellation, native quota response |
| Native SSE regressions | Passed: every token split boundary, delta target isolation, replacement, deletion, snapshots, foreign token isolation, malformed/oversized body and heartbeat preservation |
| Policy regressions | Passed: enabled/disabled, allow, audit, irreversible redact, reversible redact, explicit block |
| `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` | Passed on final source; vendor Wry warnings remain |
| `cargo check --manifest-path src-tauri/Cargo.toml` | Passed before final SSE deletion regression; final Clippy also checked production source |
| `cargo fmt --check --manifest-path src-tauri/Cargo.toml` | Passed |
| `pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check` | Passed |
| `pnpm audit --prod` | No known vulnerabilities |
| `pnpm test:doubao-history`, `pnpm test:doubao-checkin` | Passed, 6 and 16 tests |
| `pnpm test:unit` | 5612 passed, 1 failed: existing `HistoryMarkdown` URL punctuation expectation; outside this adapter |
| `cargo test --lib --manifest-path src-tauri/Cargo.toml` | Failed/aborted: shared-suite Qoder failure, then attempted allocation of 9223372036854775807 bytes; no full pass |
| `cargo test --manifest-path src-tauri/Cargo.toml` | Failed/aborted: 16 reported failures across existing security/capacity tests before the same allocation abort; integration phase did not complete |
| Real development app + official desktop | Not accepted: native computer-use connection still returns `cgWindowNotFound`; no post-change prompt/reply or native badge verified |
| Native Windows/Linux CI | Not run; no pushed revision or CI acceptance |

Focused results do not establish full repository acceptance or installed/native acceptance. The broad-suite failures occurred in the shared working tree and have not been attributed to a specific concurrent change. No private request bodies, credentials, real matched plaintext or raw tool inputs are recorded here.

## Authorized native restart attempt

At the user's explicit request, stopped the earlier development app (PID 54215) and official Doubao Work (PID 45217) with normal termination signals. Rebuilt and started the current working tree using `pnpm dev --no-watch`; the new Vary process is PID 26152 under `src-tauri/target/debug/bundle/dev/Vary AI.app`, with the renderer started by the development launcher. No installed Vary application was replaced.

Computer-use reopened Doubao Work (new PID 26986), but both its new window and the freshly built development Vary window still returned `Computer Use server error -10005: cgWindowNotFound`. Resetting the computer-use kernel did not recover either window. Native app discovery also timed out, while browser discovery reported its access host unavailable. These observations establish a desktop-control blocker across both applications; they do not identify the exact macOS permission/session cause.

Restored Doubao Work's previously authorized loopback debugging launch arguments after the ordinary reopen (new PID 36609). The new development app is running, but no test prompt was entered and no post-restart reply, outbound masking or native badge was verified. Native acceptance remains incomplete. A foreground unlocked desktop and a functioning computer-use host are required to resume input/visual acceptance.

### Second authorized reopen (2026-12-12)

The user again requested closing and reopening both applications. Stopped the development launcher (PID 25978) and old development application (PID 26152) with normal termination signals and confirmed the old app exited. Doubao Work was already absent from the process table at the start of this attempt. Started it with the previously authorized local-inspection arguments (PID 87162). Rebuilt and started Vary with `pnpm dev --no-watch` (35.30-second successful build, new development bundle PID 86482, renderer `http://localhost:3001/`). Both freshly started target windows still returned `cgWindowNotFound`. No test prompt was sent and native acceptance remains incomplete. The apps remain running for subsequent diagnosis.

## Unlocked native investigation (2026-12-12)

The production desktop helper reported both required permissions granted but `sessionLocked: true`; after the user unlocked macOS it reported `false`. Both native app windows then became readable through computer-use. This establishes the lock-state blocker for the earlier window failures without requiring further permission changes.

Real development-build requests now reproduce additional adapter defects which synthetic fixtures alone had missed:

- The Chat-shaped inspection envelope produced an empty audit summary because the summary collector reads Responses input carriers. A dedicated audit-only input projection fixes this without granting protocol/history completion authority. The regression failed with zero events before the fix and passes afterward. Native persisted restoration audit row 170 confirms this path executes.
- Official metadata/TTS chunks retain the preceding visible-text delta target. Clearing it dropped token fragments. The synthetic native metadata/delta regression failed before the change; native restored-occurrence diagnostics now confirm both echoed input and assistant text can resolve.
- The native client forwards a request across separate pages with the same native conversation/message identifiers. A bounded 60-second memory-only exact projection fingerprint cache can reuse the original request authority only across a different native page with matching identifiers and text. Changed conversation/message/text, same-page and expired cases do not authorize restoration.
- Target inventory revealed a launcher page absent from automatic attachment. A native mock regression for existing-launcher attachment failed before explicit inventory attachment. Native visible acceptance remains failed until the final request and final displayed reply are both verified.

No real matched plaintext or raw request/response is included in this report. Temporary private response captures are outside the repository; diagnostics contain only stages, sizes, counts and fixed classifications. Do not infer native success from serialization changes or internal restoration counts.

### Native acceptance stop: official CAPTCHA

Final native testing reached the official client's human-verification challenge. No CAPTCHA interaction was performed. The user must complete it before additional native sends. Current source checks: 47 focused Doubao tests passed (3 explicit live checks ignored), production build and strict Clippy passed. Both target windows remain accessible while the OS session is unlocked.

Audit summary persistence and metadata/delta continuity are fixed and native restoration counts confirm execution. Launcher inventory attachment now covers the previously unattached native page. However the secondary forwarded request did not satisfy the strict identity match, and its final visible reply still contained references. Do not mark local restoration or native-card attribution accepted. Investigate the native identity transition after manual verification; keep strict authority isolation. The native badge is still unverified. Other-Agent pending statuses remain unchanged.

### ACK wait adjustment

At the user's request, increased the native forwarded-request ACK wait from 15 to 120 seconds. Retained authority for the existing 600-second request lifetime so the earlier 60-second cache expiry cannot silently defeat the longer wait. Message/text/bot identity, official ACK binding, different-page requirement and ambiguity checks are preserved. The synthetic ACK regression now exercises authority aged 90 seconds; the expiry regression rejects authority older than 600 seconds. This changes waiting behavior, not native acceptance status.

The 120-second wait build was loaded in the development app (PID 71611). Native diagnostics show the secondary request waiting for ACK, then being forwarded with response interception and resolving both echoed input and assistant text. The final native UI still displays references, so visible restoration acceptance remains failed despite successful internal response processing. Focused checks: 48 passed, 3 explicit live checks ignored; production build, strict Clippy and diff whitespace checks passed. No all-Agent or Windows native acceptance is claimed.


### Synchronization overwrite regression and native acceptance

Checked tree: base `606c13be` plus the seven files listed by `git status`; macOS arm64. No commit, push or remote CI run. New synthetic history regression restores confirmed-conversation text/brief/TTS while preserving foreign conversations, tool content and opaque metadata. Native transport regression includes completion ACK followed by JSON history interception and fulfillment. The database regression covers request identity, idempotence, aggregation/local-session fallback and foreign-session isolation.

Observed native check: the development build restored a complete assistant reference in its final UI, retained restoration after switching away/back, committed `redact_restore` and displayed `已打码 1 处` in the corresponding Vary card and detail. Another reply abbreviated its reference; it was intentionally left unchanged. The official model sees only the masked value and may explicitly describe it as a placeholder even when its exact quotation is restored locally.

Final validation results are recorded below after completion. Broad Rust suites previously aborted on a shared capacity-test allocation; those failures remain unresolved and are not counted as passed. No Windows native acceptance or all-Agent acceptance is claimed.

Final source verification (base `606c13be` plus working tree):

| Check | Result |
| --- | --- |
| Focused Doubao library tests | 50 passed, 3 explicit live checks ignored |
| Audit logger library tests | 7 passed |
| Production build | Passed; loaded in development PID 12756 and native check repeated |
| Production strict Clippy | Passed |
| Extra all-targets strict Clippy | Failed: 16 pre-existing test-target lints outside modified files; see local `/tmp/vary-doubao-accepted-clippy.log` |
| TypeScript, renderer build, Prettier | Passed |
| Frontend complete unit suite | 335 files / 5614 tests passed |
| Doubao history/check-in helper tests | 6 / 16 passed |
| Production dependency audit | No known vulnerabilities |
| Rust formatting / diff whitespace | Passed |
| Full Rust library/integration suite | Not rerun after previously recorded allocation abort; no full acceptance |
| Final native macOS check | Passed visible input/reply, switch/reopen, committed audit and Vary card/detail badge |
| Windows/Linux remote CI | Not run |

Final checked source SHA-256 prefixes:

| File | Hash |
| --- | --- |
| `src-tauri/src/services/doubao_work.rs` | `96fd0b0ef6fba058` |
| `src-tauri/src/services/doubao_work/restoration.rs` | `3e36b57f8bc845d6` |
| `src-tauri/src/proxy/security/doubao_restoration.rs` | `fc89d9adbe94362d` |
| `src-tauri/src/proxy/security/audit_logger.rs` | `b7abcb469900fe61` |
| `src-tauri/src/database/dao/security.rs` | `c3f86b108b7a6876` |

## Durable restoration supersedes the memory-only limitation (2026-12-12)

Native visible-history mappings are now persisted locally as authenticated encryption ciphertext. A private device-local key is stored per account scope; conversation identity is authenticated associated data. Storage initialization runs outside forwarding and waits for the native account SDK to become ready. Official ACK validation remains required before saving exact mapping pairs. File I/O runs on blocking workers; no database transaction executes in forwarding. Reopening history decrypts only the confirmed conversation's mappings, independently of the 600-second forwarded-request cache. Mappings no longer expire with that cache or a process restart. Earlier memory-only limitations above describe the superseded implementation.

Native development verification: restarted Vary and Doubao, opened the earlier completed conversation and observed the original local value in both user text and the assistant's complete quotation. An earlier persisted conversation more than 30 minutes old still restored its user text. No additional model request was needed to reopen either conversation. Abbreviated model references remain literal and are never guessed. Pre-fix mappings that were already discarded cannot be reconstructed.

Synthetic verification: 52 Doubao tests passed (3 explicit live checks ignored), including reopen/cross-conversation isolation, authenticated tamper rejection, conflicting-token rejection and ciphertext/plaintext checks; 25 checkpoint codec tests passed. Shared persistence/transport code compiles on macOS; Windows native storage/restart execution remains unverified. Storage failure is logged only by fixed category, without private text or IDs. This implementation persists visible native history authority; it does not authorize executable tool carriers or cross-Agent restoration.

Final durable-tree verification (base `606c13be`, macOS arm64, Rust 1.98.1 / Node 24.11.0 / pnpm 10.12.3): production build loaded in development PID 63980; repeated native user/assistant restoration after both app restarts, and persisted input more than 30 minutes old. TypeScript, renderer, Prettier, full frontend unit suite (5614 tests), strict production Clippy, Rust format and whitespace checks passed. Doubao tests: 52 passed / 3 ignored; Harness tests: 28 passed / 1 ignored; T3 strong-binding regression: passed; checkpoint codec tests: 25 passed; shared committed-native-redaction correlation: passed. Doubao history/check-in helpers passed; production dependency audit reports no known vulnerabilities. Full Rust suites and cross-platform native/remote CI remain incomplete as previously recorded. No commit or push.

| Final source | SHA-256 prefix |
| --- | --- |
| `src-tauri/src/services/doubao_work.rs` | `974e086e9c5e4ff6` |
| `src-tauri/src/services/doubao_work/durable.rs` | `ed4fcff90fcdb2b2` |
| `src-tauri/src/services/doubao_work/restoration.rs` | `bd263ed0400fbc98` |
| `src-tauri/src/proxy/security/extractor.rs` | `a93471f8da61e043` |
| `src-tauri/src/session_manager/history/sources/readonly/indexes.rs` | `ef999471aa4f961f` |

## Commit preparation verification (2026-12-12)

Checked base `606c13be` plus all 18 pending source/documentation files on macOS 15.3.1 arm64, Rust 1.98.1, Node 24.11.0 and pnpm 10.12.3. Production Rust formatting/check/strict Clippy passed. Frontend typecheck/build/format and all 5614 unit tests passed. Development launcher, CI-policy, DMG helper, TRAE bridge, model-default, Pi identity, WorkBuddy credential/history, Doubao history/check-in, Agent rewards and shared-v23 recovery helpers passed. Production dependency audit found no known vulnerabilities.

The required full library run completed with 8463 passed, 1 failed and 43 ignored. Its sole failure and the Node Qoder codec helper failure both reject the installed Qoder worker because its hash is absent from the existing exact-runtime whitelist. The codec/helper files are unchanged by this commit. The installed worker hash is `b08cb37636e29cac394dc23110ae0f7a3f8fe1b9cbad0b8f4bbd130387e91c48`; no whitelist/security check was relaxed. This is a disclosed local verification gap, not a passed check. Previous allocation-abort results are superseded by this completed library run. Full Cargo no-fail-fast and exact-revision remote CI results are recorded separately.

The full `cargo test --no-fail-fast --manifest-path src-tauri/Cargo.toml` run completed: the library retained the single installed-Qoder-runtime failure; integration suites reported 164 passed and 3 failed. The three failures are in unchanged `tests/profile_bundle.rs`: `added_agents_apply_and_undo_through_their_real_configuration_adapters`, `profiles_capture_only_the_current_supplier_for_clients_with_one_selection`, and `supported_file_based_agents_apply_as_one_bundle_and_undo_together`. Logs report Qwen rollback/selection restoration and combined-adapter apply failures. They are disclosed unresolved local failures; no successful full Rust-suite result is claimed.
