# BosAgent native runtime metadata stability

Branch: fix/claude-session-tool-results. Workspace: /Users/guitar/projects/varyai-open-source. Base: 307328d18 with preceding uncommitted Claude history/accounting/UI changes and concurrent OpenClaw changes preserved. This fix changes only the BosAgent adapter and related documentation.

## Reproduction and fix

Read-only local comparison found that all 16 generated runtime model IDs were retained and only reasoning/thinking fields differed from Vary's receipt. Observed native metadata uses boolean reasoning and an effort object with mode, efforts and requiresEffort. The receipt observed at inspection time was suspended, so this is evidence of the rewrite pattern, not a live two-second timing measurement.

Status compared the entire managed provider, treating native model augmentation as a routing ownership conflict. A temporary-store regression failed before implementation after adding only native reasoning/thinking fields. The shared macOS/Windows adapter now adopts only supported effort metadata when every other managed provider/model field matches. Passive refresh carries the metadata forward; disconnect can restore the owned provider without treating validated native fields as external routing changes. Endpoint, credential, protocol, model identity/order/count, headers and unsupported metadata remain protected. Other providers are not adopted.

The regression covers repeated status checks, passive reapply/refresh and disconnect for legacy, domestic and international profile roots. Mutation cases verify that changed endpoint, credential, protocol, model ID, extra headers and malformed thinking metadata still report recovery and leave files untouched. All fixtures and secrets are synthetic.

## Verification

Host: macOS 15.3.1 arm64; rustc/cargo 1.98.1; Node.js 24.11.0; pnpm 10.12.3. Cargo runs against this worktree with debug information disabled. Test-first regression failed as expected. Final focused and required checks pending.

The actual BosAgent profile was read for structural differences only; no application was launched, restarted, installed, replaced or modified. Latest origin/main at fd2ffe8df was fast-forwarded into the current branch on user request. It includes the detached-runtime/tombstone reconnect commit; conflict resolution retains both that recovery and the native-metadata stability fix. The prior branch remains intact. Native live conversation acceptance on macOS and Windows and Linux/Windows/macOS remote CI are pending. No commit or push is claimed.


## Main integration verification

The current branch fast-forwarded from 307328d18 to origin/main fd2ffe8df. All pre-merge tracked/untracked changes were stashed and restored; seven conflicts were resolved by retaining upstream cost status/model breakdown/total-only metrics together with local usage categories, scope explanations and BosAgent stability. The stash backup remains available as 3680db812cad5e75bcfd82a80b3276735f9d0cc4. Source changes remain uncommitted and unstaged.

Post-integration macOS checks: typecheck, renderer build and renderer formatting passed; frontend 233 files / 5,155 tests passed; cargo check passed; BosAgent 10 tests passed; history crate 347 passed / 6 existing native tests ignored. Strict workspace Clippy and final Rust formatting passed. Full backend library/integration suites and cross-platform CI have not been rerun for the merged tree, so pre-merge results are not full merged-tree acceptance. The actual installed application has not been replaced or restarted.

## Submission split and combined verification

Prepared as one focused fix in a nine-commit series over fd2ffe8df, in /Users/guitar/projects/varyai-submit-fixes, on macOS 15.3.1 arm64 with Rust/Cargo 1.98.1, Node.js 24.11.0 and pnpm 10.12.3. The complete selected source tree was tested before splitting. Typecheck, renderer build, all 5,155 frontend tests, renderer formatting, Cargo check, strict workspace Clippy and workspace formatting passed. Helper tests and production audit passed except the installed Qoder codec helper (2 passed, 1 failed with qoder_codec_unavailable). The complete no-fail-fast Rust workspace run passed history 350 tests (6 native ignored), ops 311, integrations 124 and all other targets except the unchanged installed Qoder codec backend test (6,173 passed, 1 failed). A fail-fast library run on the concurrently changing original checkout is not used as acceptance for this selected tree.

The first three cumulative split points additionally run their focused Claude/session accounting and frontend scope tests to ensure dependency order and standalone compilation. Existing native/Windows/Linux acceptance limitations remain. Required remote CI will be triggered for the exact pushed tip; it is not passed or complete at commit creation. No native application or user configuration is modified by this submission. In-progress Hermes Desktop work remains outside the series.
