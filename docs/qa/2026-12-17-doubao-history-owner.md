# Doubao desktop history owner validation

Pre-implementation inventory: frontend APP_IDS, backend connection APPS and
native history Agent::ALL, including desktop/CLI variants, domestic/international
editions, macOS and Windows. The recording shows connected auditing with local
history fallback and sessionHistory.incomplete. The installed desktop SDK can
read a complete conversation locally; the reporter catalog is unavailable.

Account validation currently parses every sidebar list body before calling the
history SDK. A supported owner envelope with an unsupported list body rejects
full history, even when a local task journal remains readable. Separate owner
validation from list-body parsing. Retain owner agreement in the selected live
snapshot store, grant/consent/visibility checks, SDK account matching and the
post-read identity check. List completeness remains conservative.

| Agent | Entry / adapters | Runtime / UI | Verification |
| --- | --- | --- | --- |
| claude | Existing CLI/Desktop, editions and platforms | Unchanged | Existing regressions; no new native acceptance |
| claude-desktop | Existing native desktop | Unchanged | Existing regressions; no new native acceptance |
| codex | Existing CLI/Desktop | Unchanged | Existing regressions; no new native acceptance |
| gemini | Existing CLI/native protocol | Unchanged | Existing regressions; no new native acceptance |
| grokbuild | Existing native protocol | Unchanged | Existing regressions; no new native acceptance |
| opencode | Existing native protocol | Unchanged | Existing regressions; no new native acceptance |
| openclaw | Existing CLI/gateway | Unchanged | Existing regressions; no new native acceptance |
| hermes | Existing CLI/native protocol | Unchanged | Existing regressions; no new native acceptance |
| pi | Existing CLI/native protocol | Unchanged | Existing regressions; no new native acceptance |
| omp | Existing external history identity | Unchanged | Existing regressions; no new native acceptance |
| workbuddy | Domestic desktop/native protocol | Unchanged | Existing regressions; no new native acceptance |
| workbuddy-ai | International desktop/native protocol | Unchanged | Existing regressions; no new native acceptance |
| qoder | Existing desktop/CLI | Unchanged | Existing regressions; no new native acceptance |
| doubaowork | Desktop task journals, profile IndexedDB, signed-in SDK; shared macOS/Windows adapter | Validate owner independently of sidebar body; existing fallback UI and SDK identity checks | Synthetic unsupported bodies, absent/conflicting owners, profile separation; macOS read-only native probe; reporter and Windows acceptance pending |
| trae | Domestic desktop/native bridge | Unchanged | Existing regressions; no new native acceptance |
| trae-intl | International desktop/native bridge | Unchanged | Existing regressions; no new native acceptance |
| kimi | Existing CLI/native protocol | Unchanged | Existing regressions; no new native acceptance |
| qwen | Existing CLI/native protocol | Unchanged | Existing regressions; no new native acceptance |
| zcode | Existing desktop/native protocol | Unchanged | Existing regressions; no new native acceptance |
| deepseek-harness | Existing CLI/native protocol | Unchanged | Existing regressions; no new native acceptance |
| glm | Legacy gateway identity outside native history | Unchanged | No native history adapter applicable |
| t3code | Existing desktop/native protocol | Unchanged | Existing regressions; no new native acceptance |
| bosagent | Existing native CLI/runtime | Unchanged | Existing regressions; no new native acceptance |

## Submission split and combined verification

Prepared as one focused fix in a nine-commit series over fd2ffe8df, in /Users/guitar/projects/varyai-submit-fixes, on macOS 15.3.1 arm64 with Rust/Cargo 1.98.1, Node.js 24.11.0 and pnpm 10.12.3. The complete selected source tree was tested before splitting. Typecheck, renderer build, all 5,155 frontend tests, renderer formatting, Cargo check, strict workspace Clippy and workspace formatting passed. Helper tests and production audit passed except the installed Qoder codec helper (2 passed, 1 failed with qoder_codec_unavailable). The complete no-fail-fast Rust workspace run passed history 350 tests (6 native ignored), ops 311, integrations 124 and all other targets except the unchanged installed Qoder codec backend test (6,173 passed, 1 failed). A fail-fast library run on the concurrently changing original checkout is not used as acceptance for this selected tree.

The first three cumulative split points additionally run their focused Claude/session accounting and frontend scope tests to ensure dependency order and standalone compilation. Existing native/Windows/Linux acceptance limitations remain. Required remote CI will be triggered for the exact pushed tip; it is not passed or complete at commit creation. No native application or user configuration is modified by this submission. In-progress Hermes Desktop work remains outside the series.
