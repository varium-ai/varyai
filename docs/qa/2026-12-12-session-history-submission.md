# Session history submission verification

Checked tree: `codex/history-and-agent-fixes`, based on `00589b15`, with the staged session usage, body explanations, compressed-history reader and loading skeleton changes. No generated binaries, raw audit reports or local credentials are included.

Host: macOS 15.3.1 arm64. Toolchain: Rust/Cargo 1.98.1, Node 24.11.0, pnpm 10.12.3. Checks were rerun against the final source tree before commit. Documentation-only result updates followed; native observations are recorded in the linked acceptance reports.

| Command | Result |
| --- | --- |
| `pnpm typecheck` | Passed |
| `pnpm format:check` | Passed |
| `pnpm build:renderer` | Passed |
| `pnpm test:unit` | Passed |
| `pnpm audit --prod` | Passed |
| `Combined CI development, packaging, native bridge, model, session, reward and history helper suites` | Passed |
| `pnpm test:qoder-codec` | Failed (see below) |
| `python3 -B scripts/tests/recover-shared-v23.test.py` | Passed |
| `cargo fmt --check --manifest-path src-tauri/Cargo.toml` | Passed |
| `cargo check --manifest-path src-tauri/Cargo.toml` | Passed |
| `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` | Passed |
| `cargo test --lib --manifest-path src-tauri/Cargo.toml` | Failed (see below) |
| `cargo test --manifest-path src-tauri/Cargo.toml --no-fail-fast` | Failed: Qoder library case and three Qwen integration cases |

Frontend: 335 files / 5,694 tests passed. Combined helpers: 201 passed. Production dependency audit: no known vulnerabilities. Library tests: 8,476 passed, one failed, 46 ignored.

Known failures reproduced on this host:

- Installed Qoder codec helper and Rust acceptance: the installed codec returns `qoder_codec_unavailable` / unsupported SDK. This submission does not change that codec.
- Three Qwen profile-bundle integration cases previously reproduced failures restoring/applying saved selections; the final integration rerun reproduced the same three failures. No clean-baseline or all-backend pass is claimed.

The final full `cargo test --manifest-path src-tauri/Cargo.toml --no-fail-fast` reached all targets and failed only `--lib` (the installed Qoder codec) and `--test profile_bundle` (the three Qwen cases). The library result is 8,476 passed / one failed / 46 ignored. The 14 integration binaries total 164 passed / three failed. No clean-baseline claim is made for these host-dependent failures. Remote CI for the new revision has not started. Do not infer Windows/Linux acceptance from macOS checks.

Native results: [body availability](2026-12-12-history-body-availability.md), [usage visibility](2026-12-12-session-usage-acceptance.md), and [loading skeleton](2026-12-12-session-list-skeleton.md).
