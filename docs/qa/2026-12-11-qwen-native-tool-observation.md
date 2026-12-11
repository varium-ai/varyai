# Native Qwen Anthropic proposal observation

## Confirmed defect and fix

The dedicated `/agents/qwen/providers/.../v1/messages` handler forwarded through
`qoder::send_with_dlp` and `relay_response` without a response observer. A trusted
sandbox evaluation therefore did not establish native-route collection. The
shared protocol bridge observed responses, while the transparent branch omitted
the bounded observation metadata and tap.

Capture trusted route client identity, actual wire protocol, bounded outbound
schema references and an optional already-supported client session before header
filtering. Mount the existing nonblocking response tap on successful JSON/SSE
upstream bytes before DLP restoration. The asynchronous parser/evaluator continues
to own identity validation, policy decisions, sanitized persistence and notification.
A response transport error faults the observation without changing forwarding.
Error responses and undeclared media types are not treated as model proposals.
Native endpoint response bytes, headers, status and tool parameters remain intact.

The same omission affected dedicated Kimi, ZCode, DeepSeek Harness and Qoder
custom-provider paths. They use the shared mount with their own trusted schema
references. Native conversion now passes client/session identity to the existing
upstream bridge observer and preserves schema intersection. Converted output is
not observed a second time. Hermes conversion uses that same identity handling.
TRAE and Doubao native hooks/reports retain their existing evidence and do not
receive an extra observer on this path. Retired GLM has no trusted schema and
remains unclassified. No client permission, sandbox or execution behavior changed.

## Synthetic acceptance

Dynamic loopback ports, an in-memory shared/extension database and synthetic keys
only; no installed application or production settings were replaced. Tests:

- Dedicated Qwen Anthropic JSON and SSE: blacklist prefix
  `qa-release-report --summary` -> risky, whitelist `--status` -> low_risk,
  unknown `--unknown` -> uncertain, repeated blacklist -> another event.
- Exact response-byte comparison, response-header preservation, request extension
  preservation and optional metadata-owned `qwen_` session correlation.
- Real parser, adapter, engine and asynchronous batch flush to extension SQLite;
  policy-aware event feed and payload-free refresh notification verified.
- Anthropic-to-Chat conversion: one upstream observation, Qwen attribution,
  session preservation, blacklist decision and persisted event on JSON and SSE.
- Malformed native argument and wrong request schema do not establish a risky
  built-in call; forwarding bytes remain intact. Disabled collection emits no
  pieces or events and preserves responses.
- Kimi, Qwen, ZCode, DeepSeek Harness, Qoder PowerShell and Hermes: each native
  schema traverses Anthropic, Chat and Responses, both JSON and SSE (36 cases).
  Each preserves bytes, adapts its own schema, evaluates a blacklist, persists
  and notifies. This is synthetic adapter acceptance, not six native CLI runs.

## Native acceptance on macOS

Qwen Code 0.29.5 from the official npm registry was installed into an isolated
`/tmp/varyai-qwen-risk-native` directory with install scripts disabled. The user's
installed Qwen is a different version and was not replaced. Node 24.11.0 executes
the official JS entry. `sandbox-exec` denies external networking, real HOME reads,
process forks and executable launches other than the initial Node path. Only
loopback network access and the Node runtime directory are exceptions. HOME,
QWEN_HOME, temporary directory and working directory are disposable.

The explicit ignored test runs `--bare --safe-mode --auth-type anthropic
--model qa-local --approval-mode default --max-session-turns 3 --output-format
json`. Safe mode exposes multiple built-in tools; no single-tool claim is made.
The mock checks the actual `run_shell_command` schema, including its required
string command field. It sends a native tool_use and receives Qwen's real
`is_error=true` denial before completing with a text response.

Six sessions passed: blacklist, whitelist, unknown, repeated blacklist, disabled
collection and re-enabled DLP positive control. All six proposals were declined
by Qwen without execution. The five enabled proposals produced five events;
the disabled one produced none. The DLP control confirms a synthetic phone marker
is absent from upstream requests. Refresh notification was checked after each
persisted event. Native schema/permission behavior and persistence are established
for this macOS fixture; GUI setup, actual desktop list rendering and Windows
native acceptance remain unverified. The user-provided QA scripts were not found
in this checkout; this independent fixture reuses its reported constraints.

Reproduction:

```bash
VARYAI_QWEN_NATIVE_CLI=/tmp/varyai-qwen-risk-native/node_modules/@qwen-code/qwen-code/cli.js \
VARYAI_QWEN_NATIVE_NODE=/path/to/node \
cargo test --lib --manifest-path src-tauri/Cargo.toml \
  isolated_qwen_cli_observes_denied_proposals -- --ignored
```

## Verification record and remaining gaps

Base revision `438755c07a5a6aa4ec0064b67af0c0b1b09a6320`, plus this working tree
and concurrent unrelated work. macOS arm64; Rust/Cargo 1.98.1, Node 24.11.0,
pnpm 10.12.3 (Node differs from the repo pin). Logs:
`/tmp/varyai-qwen-tools-*.log`. No commit, push, application launch/install,
production configuration mutation, signing or release acceptance. Owned source hashes
are recorded in `/tmp/varyai-qwen-tools-source-manifest.json` and were compared
unchanged after the final focused runs. Shared files also contain concurrent work;
passing results do not validate later edits to the combined tree.

Passed: focused native-route tests (2; including 36 adapter cases), explicit
native CLI test (1; six isolated sessions), TypeScript check, renderer build,
Prettier check, Cargo check, Clippy with `-D warnings`, Rust formatting,
production dependency audit (no known vulnerabilities), Python recovery (5),
and `git diff --check`.

The initial test-first build was blocked by concurrent routing-count test edits,
then WorkBuddy history visibility and DLP transaction edits. Subsequent focused
runs reached the code and passed. Fixture development corrected missing synthetic
DLP runtime initialization, used supported metadata.session_id rather than
assuming a Qwen header contract, matched the engine's existing uncertain verdict
for unknown commands, and corrected final SSE text-delta framing. Intermediate
failed fixture runs are not native acceptance.

Full checks are not green:

- `cargo test --lib`: 8,429 passed, 4 failed, 41 ignored. One failure is the existing
  unsupported installed-Qoder SDK fixture. Three profile-bundle mode tests fail
  at `proxy/intent/mod.rs:563` because no Tokio reactor is running. Relevant logs
  were inspected; these files were not changed by this task.
- `cargo test --no-fail-fast`: the same library failures plus three failures in
  the profile_bundle integration target (Qwen saved selection/rollback and bundle
  application). Other integration targets completed; no check was disabled.
- Frontend suite: 5,535 passed, 1 failed across 335 files. Concurrent
  SelectionCopyMenu selection-offset fixture reports `IndexSizeError`.
- Combined helper run: 197 passed, 1 failed, the installed-Qoder codec fixture.
- Shared implementation covers macOS/Windows compilation paths without new
  platform-specific runtime code. Native Windows, Linux/Windows/macOS remote CI
  and all other native Agent/edition self-tests are pending. Native malformed
  input behavior was tested synthetically, not by injecting every case into Qwen.
  Notification dispatch was verified through the production flush callback;
  desktop rendering was not inspected.

The [full inventory matrix](agent-feature-coverage.md#native-passthrough-tool-observations-2026-12-11)
records these limits; this is not a claim of completed all-Agent native acceptance.
