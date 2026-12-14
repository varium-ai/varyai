# Gemini native replace and web_fetch proposals

DEF-SEC-20261211-08 described Gemini CLI 0.72.0 proposals that reached the
native SSE response but produced no tool-call records. The read_file control
worked. The screenshot supplies the defect details; the linked Lark record
requires renewed user authorization and was not read or modified.

Two mismatches were reproduced with synthetic native function declarations:
replace was absent from request-schema registration, and web_fetch registration
and semantics required url although the real declaration requires prompt.
Both new regressions failed before implementation. Read-only inspection of this
host's Gemini CLI 0.71.1 bundled tool declarations independently confirms required
file_path/instruction/old_string/new_string and optional allow_multiple for
replace, and required prompt for web_fetch. This source inspection is not a
native CLI 0.72.0 execution self-test.

The collector registers replace's required string file_path. The Gemini-specific
edit adapter accepts instruction and allow_multiple without changing other
Agents' write adapters. A prompt-based fetch establishes a network-request
proposal with partial semantic coverage. It deliberately has no verified
destination and evaluates as uncertain without a verifiable rule hit. The prompt
is not interpreted as a literal URL and is never stored as a command summary.
An explicit-url schema remains supported for compatibility. Unknown identities,
duplicate definitions, namespaces, invalid types and missing required properties
continue to refuse built-in schema attribution.

Both native JSON and SSE regressions exercise schema collection, structured call
parsing, trust validation, risk evaluation, asynchronous persistence, session
correlation and the payload-free record notification signal. Fixtures cover
ordinary edits, security configuration edits, Windows-style edit paths,
allow_multiple, prompt-only fetch with and without an embedded URL, an unknown
extra url, malformed arguments, disabled rule sets, collection disabled and a
read_file control. Response bytes retain their identity and content, request
schemas and structured arguments are unchanged, and stored rows omit prompt and
replacement text. No proposed file edit or network request is executed.

The [per-Agent matrix](agent-feature-coverage.md#gemini-native-edit-and-fetch-proposals-2026-12-14)
was recorded before implementation. Changes are restricted to Gemini semantics
and schema registration in shared Rust; supported macOS and Windows use the same
implementation. Other Agents retain their existing native adapters and security
contracts. No all-Agent native acceptance is claimed.

Verification uses working-tree changes over `b2373531` on macOS 15.3.1 arm64,
Rust/Cargo 1.98.1, Node 24.11.0 and pnpm 10.12.3. Concurrent route-statistics,
usage-label and provider-import changes were present and preserved; the shared
coverage ledger retains their updates. Logs use `/tmp/varyai-gemini-*.log`.

- Test-first: both new regressions failed before implementation.
- First fixed `cargo test --lib ... gemini_native_`: nine passed, including
  existing Gemini forwarding/DLP/session regressions. Further cases were added
  afterward and final verification is pending.
- Full frontend: 336 files / 6,070 tests passed; types, build, formatting and
  production dependency audit passed on the concurrent tree.
- Before the user's stop instruction, the final Gemini-focused run passed nine
  tests, including the expanded cases. A full Rust library run reported 8,500
  passed, one installed-Qoder-codec failure and 51 ignored. Full all-target
  testing was interrupted on user request; integration acceptance is incomplete.
- The user requested deferring further tests until combined verification. The
  task's running verifier and child processes were stopped; no new verification
  commands will run until requested. Later shared-tree edits are not validated
  by these earlier results.

Native CLI 0.72.0 loopback replay with denied execution, Windows/WSL2 native
replay, installed UI and OS desktop notification delivery remain unverified.
The synthetic notification assertion establishes the committed-record signal,
not an actual OS notification. No installed application was launched or replaced,
no production audit data was changed, and the external defect status was not
updated. The defect remains pending native acceptance.

## P1 26 follow-up and local submission

The newly authorized follow-up reviewed the current uncommitted implementation
without duplicating it. Base HEAD was cfa8855f, advancing to 81db9557 through a
separate sandbox-preview commit. Gemini schema, adapter and pipeline files were
unchanged since their existing 2026-12-14 edits. No live tool was executed and no
browser or user configuration was accessed. The prior instruction to defer tests
was superseded by this explicit regression/submission task.

The [Magpie Gemini call-name regression](https://github.com/yetone/magpie/blob/bbfa00e5f912aefb2fc9c9f43fe3ba3c3b0a604b/internal/gateway/gemini_call_names_test.go)
provides a protocol-preservation comparison: native functionCall/functionResponse
names must survive forwarding. It does not establish parity with VaryAI's risk
schema trust, persistence or notification system, which is verified separately.

Current results on macOS 15.3.1 arm64, Rust 1.98.1, Node 24.11.0 and pnpm 10.12.3:

- Reused the 21:13:34 library test binary, built after the unchanged Gemini files
  (mount 14:40:58, adapter 14:48:46, test fixture 17:39:07). Focused Gemini tests:
  2 passed / 1 explicitly ignored native replay. Full tool observation module:
  96 passed / 1 ignored; adapter regressions: 41 passed. Risk module results are
  captured in /tmp/hawkfish-p1-26-risk.log.
- The synthetic JSON/SSE pipeline verifies supported declaration collection,
  native structured arguments, identity/schema rejection, complete edit versus
  uncertain prompt-fetch semantics, rule enabled/disabled states, observation
  disabled state, async persisted session correlation and record notification
  signal. Exact response bytes and request objects are preserved; persisted
  rows exclude prompt/replacement strings. The signal is not an OS delivery test.
- The complete reused library binary ran 8,544 tests successfully / 1 failed /
  54 ignored. Sole failure: installed Qoder codec unavailable. This is a prior
  compiled shared tree, not a new Cargo build of every current concurrent edit;
  it validates the unchanged Gemini files, not later unrelated files. Integration
  executables were not run in this task, so backend acceptance stays incomplete.
- Final Cargo check, Clippy with warnings denied and repository Cargo fmt passed
  on the current working tree. Typecheck, renderer build, frontend format, audit
  and 338 frontend test files / 6,116 tests passed.
- Required development/helper checks passed except installed Qoder codec helper
  (qoder_codec_unavailable). No failing assertion was weakened. Logs use
  /tmp/hawkfish-p1-26-\*.log. Low free space was respected; Cargo checks were serial
  and no new full test link was started.

The commit contains only this pre-existing Gemini repair, its tests, protocol
notes and the Gemini coverage section. Native CLI 0.72.0 replay, Windows/WSL2,
installed UI, actual OS notification and original Bug acceptance remain pending;
no all-Agent native acceptance is claimed. No push or external status update.
