# Hermes manual installation website

The installation action opens the official Hermes website on macOS, Windows and WSL. Existing update/connection behavior is retained. Synthetic normal/compact surface, cancellation and browser failure tests cover the full Agent inventory; native Desktop integration remains separate.


## Submission split and combined verification

Prepared as one focused fix in a nine-commit series over fd2ffe8df, in /Users/guitar/projects/varyai-submit-fixes, on macOS 15.3.1 arm64 with Rust/Cargo 1.98.1, Node.js 24.11.0 and pnpm 10.12.3. The complete selected source tree was tested before splitting. Typecheck, renderer build, all 5,155 frontend tests, renderer formatting, Cargo check, strict workspace Clippy and workspace formatting passed. Helper tests and production audit passed except the installed Qoder codec helper (2 passed, 1 failed with qoder_codec_unavailable). The complete no-fail-fast Rust workspace run passed history 350 tests (6 native ignored), ops 311, integrations 124 and all other targets except the unchanged installed Qoder codec backend test (6,173 passed, 1 failed). A fail-fast library run on the concurrently changing original checkout is not used as acceptance for this selected tree.

The first three cumulative split points additionally run their focused Claude/session accounting and frontend scope tests to ensure dependency order and standalone compilation. Existing native/Windows/Linux acceptance limitations remain. Required remote CI will be triggered for the exact pushed tip; it is not passed or complete at commit creation. No native application or user configuration is modified by this submission. In-progress Hermes Desktop work remains outside the series.
