# Transcript image preview controls

The old native dialog inherited the global focus outline, remained mounted when
empty, and had no explicit close or zoom controls. The shared history renderer now
opens a body-portal modal only while an image is selected. The transparent image
viewport covers the application window, with an independent top-right close and
a white rounded zoom toolbar floating at bottom center. There is no image panel
background, border or shadow. The toolbar alone has its own background and shadow.

Zoom ranges from 25% to 400% relative to the fitted image size. Fit resets zoom and
scroll position; +, − and 0 shortcuts provide the same controls. Enlarged images
scroll across the entire viewport. Escape, the close button and empty image margins
dismiss the modal and return focus to the thumbnail. Clicking the image or controls
does not dismiss it. The surface has no focus outline; controls retain visible
keyboard focus. Four runtime locales include preview and control labels.

Only validated raster data URLs are rendered. Unsupported sources count toward
the existing unavailable-image fallback. Native source adapters, original message
text, export and continuation are unchanged.

## Agent coverage

Before implementation, inventory was checked against frontend APP_IDS, backend
connection APPS and native history Agent::ALL, including oh-my-pi. Every native
entry uses the same renderer on macOS and Windows. Synthetic renderer verification
covers each native row for open/close, zoom, image/text preservation, invalid
sources, unavailable images and revoked consent. Existing native extraction
acceptance remains separate; no untested client is accepted through shared UI tests.

| Agent            | Entry points / native adapter                    | Runtime and UI      | Verification                     |
| ---------------- | ------------------------------------------------ | ------------------- | -------------------------------- |
| claude           | CLI JSONL                                        | Shared preview      | Synthetic passed; native pending |
| claude-desktop   | Desktop Code/Cowork                              | Shared preview      | Synthetic passed; native pending |
| codex            | CLI/Desktop JSONL                                | Shared preview      | Synthetic passed; native pending |
| gemini           | CLI history                                      | Shared preview      | Synthetic passed; native pending |
| grokbuild        | CLI history (grok history ID)                    | Shared preview      | Synthetic passed; native pending |
| opencode         | CLI/Desktop files and SQLite                     | Shared preview      | Synthetic passed; native pending |
| openclaw         | Files and databases                              | Shared preview      | Synthetic passed; native pending |
| hermes           | CLI/Desktop history                              | Shared preview      | Synthetic passed; native pending |
| pi               | CLI history                                      | Shared preview      | Synthetic passed; native pending |
| omp              | oh-my-pi CLI history                             | Shared preview      | Synthetic passed; native pending |
| workbuddy        | China Desktop/CLI                                | Shared preview      | Synthetic passed; native pending |
| workbuddy-ai     | International Desktop/CLI                        | Shared preview      | Synthetic passed; native pending |
| qoder            | Desktop/CLI                                      | Shared preview      | Synthetic passed; native pending |
| doubaowork       | Desktop history                                  | Shared preview      | Synthetic passed; native pending |
| trae             | China Desktop history                            | Shared preview      | Synthetic passed; native pending |
| trae-intl        | International Desktop history                    | Shared preview      | Synthetic passed; native pending |
| kimi             | CLI/Desktop history                              | Shared preview      | Synthetic passed; native pending |
| qwen             | CLI history                                      | Shared preview      | Synthetic passed; native pending |
| zcode            | Desktop/companion CLI                            | Shared preview      | Synthetic passed; native pending |
| deepseek-harness | Native history                                   | Shared preview      | Synthetic passed; native pending |
| t3code           | Desktop history                                  | Shared preview      | Synthetic passed; native pending |
| bosagent         | Legacy/China/international journals              | Shared preview      | Synthetic passed; native pending |
| glm              | Gateway-only history; no native image transcript | Existing gateway UI | Inventory regression passed      |

## Verification

The final working-tree changes are based on c05bb2ecd. Host: macOS 15.3.1;
Node 24.11.0, pnpm 10.12.3, rustc/Cargo 1.98.1. No native application was launched,
installed or replaced. Native macOS/Windows/Linux visual acceptance and per-Agent
native extraction acceptance remain pending.

Test-first checks reproduced the inactive empty modal, misplaced controls, panel
shadow, limited viewport and missing empty-margin dismissal before their fixes.
Focused final regressions passed 659 tests across TranscriptImages, ExpandedHistory
and agentFeatureCoverage. They cover all 22 native history identities, four
locales, focus restoration, close/Escape/background behavior, image fitting, zoom
bounds/reset/reopen, full-window geometry and white floating toolbar styling.

Earlier development ran on a shared tree with concurrent routing/proxy edits. An
unrelated RoutingStage assertion and a group_forward protocol-stream fixture failed
in early runs; later full frontend and workspace Rust runs passed. Submission
checks are rerun on the final tree below; earlier results are not substituted for
the submission results.

Final submission checks all passed on the working-tree changes above:

- pnpm typecheck, pnpm build:renderer, pnpm format:check and pnpm test:unit
  (238 files, 5,289 tests).
- pnpm audit --prod (no known vulnerabilities).
- Development launcher, macOS DMG, TRAE bridge, model default, Pi identity,
  WorkBuddy credentials/history, Doubao check-in/history, Qoder history/codec,
  Agent rewards, CI policy, Rust shard runner, Hermes installer and shared-v23
  recovery helper checks.
- cargo check, cargo fmt --all --check, cargo clippy --workspace -- -D warnings,
  cargo test --lib and cargo test --workspace, all using src-tauri/Cargo.toml.
  Workspace tests include 4,788 backend tests and 399 history tests; existing
  opt-in ignored tests remain ignored. Vendored wry warnings remain unchanged.
- Changed test-file Prettier checks, coverage inventory and git diff --check.

Remote CI must be checked for the pushed revision; local checks do not establish
Windows/Linux or native visual acceptance. Logs are under
/tmp/varyai-image-submit-{typecheck,build,format,unit,audit,helpers,cargo-check,cargo-fmt,clippy,rust-lib,rust-tests}.log.
