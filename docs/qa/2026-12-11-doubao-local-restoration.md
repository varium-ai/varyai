# Doubao Work official local restoration

## Result and scope

The official desktop completion adapter now supports the configured `redact_restore` action for recognized request text and the same request's visible native SSE reply. Previously the legacy inspector deliberately refused this action because it had no response restoration lane. This change keeps that rule action and adds the missing response lane instead of downgrading the action.

The client still sends its official authenticated request once. Request text uses the existing transactional token store and detectors. The adapter captures response interception on that request, takes its response stream, reads bounded chunks, restores native visible text and fulfills the original browser response. No account credentials or model configuration are copied to another provider. Audit persistence remains asynchronous and auxiliary audit-summary failures do not cancel forwarding.

Mappings are request-local and memory-only. Only exact authorized references resolve. Text fragments are joined by native message and block identity, including `CHUNK_DELTA` after a supported target. Replacement/deletion breaks append continuity. Tool carriers and opaque metadata remain untouched. The adapter does not fabricate Chat completion/history evidence.

The implementation is shared by macOS and Windows; their existing native endpoint discovery remains separate. Windows native execution is unverified. Other Agents retain their existing adapters and acceptance states; the complete pre-implementation inventory is in `agent-feature-coverage.md`.

## Behavior limits

- Replies are buffered locally until EOF before delivery. The client waits for completion instead of showing incremental tokens. Request framing remains native.
- Captured response bodies have an 8 MiB limit, with at most 64 active restoration requests and a 10-minute deadline. Unsupported successful response formats and restoration failures fail closed. Official non-200 errors, including quota errors, retain their native response.
- Attachments, executable tool inputs, background continuation APIs and persistent remote history are outside this request-local adapter. References fetched later from remote history may remain references. This is partial native restoration coverage, not whole-client restoration acceptance.
- The running development application was not rebuilt/replaced/restarted during these checks. It does not yet establish runtime acceptance of the source changes.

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
