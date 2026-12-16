# Bundled Hermes installer verification

The Windows report failed before bootstrap execution with NameResolutionFailure
for raw.githubusercontent.com. VaryAI now embeds unmodified official PowerShell
and Unix scripts at commit `b692dd169daf51821ea42d57d12e4f5aa5402f41`.
`src-tauri/resources/hermes-installer/manifest.json` records digests and the license
is retained. Native Windows, macOS/Linux and Windows-to-WSL install/fallback paths
use staged local files. Existing self-update preference, uv defaults, deadlines,
cancellation and readiness checks remain. Dependency downloads still need network
access. The full pre-implementation inventory is in the coverage ledger.

Verification covered the working-tree Hermes changes in
`codex/history-and-agent-fixes`, based on `12090b03`, on macOS 15.3.1 arm64,
Rust/Cargo 1.98.1, Node 24.11.0, pnpm 10.12.3 and PowerShell 7.4.13. Concurrent
history activity changes were present during verification and remain untouched.
No application was launched or replaced. No commit or push was made.

| Command/check | Result |
| --- | --- |
| `cargo test --lib --manifest-path src-tauri/Cargo.toml hermes_` | 99 passed; includes staging bytes/cleanup, Unix argument/environment/exit preservation, missing-file refusal and WSLENV translation |
| `cargo test --manifest-path src-tauri/Cargo.toml --test hermes_roundtrip` | 2 passed |
| `pnpm typecheck` | Passed |
| `pnpm build:renderer` | Passed |
| `pnpm format:check` | Passed |
| `pnpm test:unit` | 346 files, 6361 tests passed |
| `cargo check --manifest-path src-tauri/Cargo.toml` | Passed |
| `cargo fmt --check --manifest-path src-tauri/Cargo.toml` | Passed |
| `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` | Passed; vendored Wry emitted dependency warnings |
| `cargo test --manifest-path src-tauri/Cargo.toml` | Failed at library suite: 8653 passed, 1 failed, 58 ignored; subsequent integration suites did not run through this command |
| `node --test scripts/tests/hermes-installer.node.mjs scripts/tests/ci-policy.node.mjs` | 7 passed |
| `bash -n src-tauri/resources/hermes-installer/install.sh` | Passed |
| PowerShell parser on bundled script; synthetic local bootstrap execution | Passed on PowerShell 7/macOS; noninteractive and exit 7 preserved |
| `pnpm audit --prod` | No known vulnerabilities |
| Development launcher, macOS DMG, TRAE bridge, model-default, Pi session, WorkBuddy auth/history, Doubao check-in, Agent rewards helpers | Passed (8, 5, 94, 31, 2, 8, 12, 16, 17 tests respectively) |
| `python3 -B scripts/tests/recover-shared-v23.test.py` | 5 passed |
| `pnpm test:qoder-codec` | 2 passed, 1 failed: installed codec unavailable |
| `git diff --check` | Passed |

The Rust failure is
`proxy::qoder_codec::tests::qoder_installed_runtime_decodes_redacts_and_resigns_large_native_payload`.
Its installed-SDK check returned the sanitized unavailable/unsupported error; a
focused rerun reproduced it. The Node installed-codec fixture returned
`qoder_codec_unavailable`. Qoder source was not changed, and no installed application
or assertion was modified to bypass this failure. Overall local acceptance remains
incomplete.

Native Windows PowerShell execution, Windows-to-WSL path translation and actual
Hermes installation remain unverified; the Windows fixture is included for that
platform's suite. No Linux/Windows/macOS remote CI or installer/signing acceptance
is claimed. The local bootstrap fix does not establish that downstream downloads
will succeed on the tester's restricted network.
