# Immediate provider duplication

Date: 2026-12-10 (Asia/Shanghai).
Base revision: `65e4ea79410d00b9012ab295043616029a333d9a`, with existing BosAgent history work preserved.
Host: macOS 15.3.1, Darwin arm64; Node v24.11.0, pnpm 10.12.3, Rust 1.98.1.

## Behavior and cause

The Models / Providers directory previously opened an unsaved revision-zero copy in the editor. Its API key input was empty because list records deliberately omit stored credentials, and the new-record key field had no saved identity to query.

Copy now immediately persists a separate API provider using the existing revision-bound `copyFrom` API. The backend restores the primary key, additional keys and private headers without returning plaintext credentials to the renderer. The returned saved record updates the list cache before catalog invalidation. The list remains open. Explicitly editing the new row uses its saved identity and masked key table; saving without reentering credentials preserves them.

The copy preserves protocol, authentication, models and metadata, transport endpoints, key pool settings, notes, icon and enabled status. Names avoid existing names after trimming and case folding, with numbered suffixes for repeated copies and a 120 Unicode character limit. Pending copies disable list mutations. Failed saves leave existing rows intact and show the existing sanitized save error. The obsolete unsaved-copy editor state and dialog accessibility hint were removed.

The global directory and copy API are shared by macOS and Windows and all Agent consumers. Native Agent adapters and connection selection require no changes. The [coverage matrix](agent-feature-coverage.md#immediate-provider-duplication-2026-12-10) records every frontend and backend Agent identity. Existing subscription and Codex account rows retain their disabled copy action.

## Regression evidence

The new renderer regressions failed against the old behavior before implementation. After implementation, 134 tests across the directory, sorting and inventory suites passed. Cases cover all four protocols, immediate list insertion without a dialog, explicit reopening with masked primary/backup key summaries and selected models, subsequent save, duplicate naming, Unicode length limits, disabled providers, repeated clicks while pending and sanitized save failure.

A new in-memory Rust regression passes for all four protocols with both enabled states. It verifies full private configuration equality, source immutability, primary/backup key access, redacted editor responses, and credential preservation after editing and saving. It uses synthetic fixtures only.

## Verification

Logs, command exit results and checked source SHA-256 hashes: `/tmp/vary-provider-duplicate-checks/`. Checks use the commands in `docs/development.md`; the focused commands are `pnpm exec vitest run tests/components/RoutingUpstreamsPanel.test.tsx tests/components/RoutingUpstreamsPanel.sorting.test.tsx tests/config/agentFeatureCoverage.test.ts` and `cargo test --lib --manifest-path src-tauri/Cargo.toml immediate_provider_copy_preserves_configuration_and_private_credentials`. The final complete integration run uses `cargo test --manifest-path src-tauri/Cargo.toml --test '*' --no-fail-fast`. Test-first failure logs: `/tmp/vary-provider-duplicate-red.log` and `/tmp/vary-provider-duplicate-disabled-red.log`.

| Check | Result |
| --- | --- |
| Focused directory, sorting and inventory tests | Passed: 134 tests |
| TypeScript type check | Passed |
| Renderer production build | Passed |
| Frontend unit suite | Passed: 5,274 tests across 329 files |
| Frontend formatting and changed-test formatting | Passed |
| Production dependency audit | Passed: no known vulnerabilities |
| Development, CI policy, DMG, Trae bridge, model default, Pi session, WorkBuddy auth, Doubao check-in, Agent rewards and storage recovery helper tests | Passed |
| Qoder codec helper | Failed: installed-client round trip returned `qoder_codec_unavailable` |
| In-memory private provider copy regression | Passed |
| `cargo check` | Passed |
| Rust formatting | Passed |
| Strict Clippy | Passed |
| Rust library suite | 8,376 passed, 1 failed (installed Qoder codec unavailable), 39 ignored |
| Full Rust command | Failed in library stage: same installed Qoder codec failure; 8,376 passed, 39 ignored |
| Separate integration suite with `--no-fail-fast` | 164 passed; 3 failed in Profile Bundle |

The first unit run failed in the new Unicode-name test because the shared test i18n instance has empty translations. The final test supplies and restores its translation fixture; the subsequent full suite passed. Type checking also caught overly narrow inferred types in new mock rows; explicit API record types resolved those failures.

The Rust library failure log identifies the installed Qoder CN SDK as unavailable or unsupported. No Qoder code or assertions were changed. Vendored Wry emitted existing unnecessary-unsafe warnings, and the test linker warned about the unwind table size.

The initial integration command stopped in `profile_bundle`; the subsequent `--no-fail-fast` run exercised the remaining targets and retained the same three failures: `added_agents_apply_and_undo_through_their_real_configuration_adapters` reported Qwen rollback; `profiles_capture_only_the_current_supplier_for_clients_with_one_selection` reported Qwen selection restoration failure; `supported_file_based_agents_apply_as_one_bundle_and_undo_together` reported a mixed-adapter apply failure. These paths are outside the global provider directory copy change; their root causes were not established. No assertions or unrelated adapter code were changed.

No application launch, installation, commit or push was performed. Native Agent self-tests, Windows/Linux runtime verification and remote CI remain unverified; local synthetic results do not establish release acceptance.

## Combined commit verification

Before committing both provider duplication and BosAgent history, the working tree over `e6edfa7baec1c48953469c762a7fc06dee3be0cf` passed 258 focused renderer/inventory tests, TypeScript checking, frontend and Rust formatting, and the production dependency audit. The checked provider implementation and regression files matched the SHA-256 hashes recorded by the earlier complete checks. Logs are in `/tmp/vary-commit-all-checks/`.

An additional `cargo test --lib --manifest-path src-tauri/Cargo.toml session_manager::` attempt could not complete: its build output directories disappeared during compilation, producing missing-file and missing-directory errors. The target directory was absent after the attempt. This is recorded as an incomplete rerun, in addition to the earlier complete Rust results and failures above. No checks were disabled or assertions weakened. Remote CI for the pushed combined revision must establish cross-platform acceptance.
