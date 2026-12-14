# Provider import validation and duplicate prevention

All five sources (Magpie, CC Switch, Claude Code, Codex and OpenCode) disable
already-added entries. Confirmation checks the live database inside the import
transaction and skips equivalent records before the source-ID overwrite branch.
Saved configuration, names, IDs and revisions survive repeat submissions.
Deleting the provider record allows importing again. Embedded pickers refresh
previews after successful or all-skipped submissions, keeping the selected source.
The established endpoint/credential and subscription-account matching rules remain
in force. New Magpie entries still retain source IDs. A different configuration
with the same Magpie ID retains its existing replacement behavior.

Magpie API entries without an endpoint now remain visible, count as detected,
and show the localized missing API address reason. Their checkboxes and import
operation are disabled; forged confirmation is rejected. Files with no visible
providers retain the empty state. Recognized subscription policies are replaced
by saved-login entries when available, while policies without a saved login
remain visible as unavailable entries. Explicit API credentials are not reclassified
as subscriptions. Hidden rows remain hidden and source files remain read-only.

The [per-Agent matrix](agent-feature-coverage.md#duplicate-provider-import-prevention-2026-12-14)
uses the full renderer/backend inventory. Both operating systems share this
Rust/React implementation; no Agent native adapter changed. Native application
acceptance on macOS and Windows remains unverified.

## Verification

Checked the concurrent working tree over `b237353171e4e89b4400e19122414696fd0b2b3a`
on macOS 15.3.1 arm64, Node 24.11.0, pnpm 10.12.3 and Rust/Cargo 1.98.1.
Unrelated routing-tooltip, usage-label, Gemini tool-observation and provider-key
changes were present; these checks describe the tree at their execution time.
No installed application was launched/replaced or real provider source imported.

- Test-first: five embedded-preview lifecycle regressions failed before the
  renderer change. The production Magpie duplicate regression and missing-address
  backend regression failed before their respective fixes.
- `pnpm exec vitest run tests/components/ProviderImportDialog.test.tsx
  tests/config/agentFeatureCoverage.test.ts`: 28 passed.
- `cargo test --lib --manifest-path src-tauri/Cargo.toml
  services::provider_import::`: 50 passed / 1 ignored. Coverage includes all five
  sources' import/repeat/delete/reimport cycles, full saved-record preservation,
  API-key pools, subscription account cycles, invalid IDs, stale selections,
  gateway exclusions, malformed inputs, rollback and source-file immutability.
- `pnpm typecheck`, `pnpm format:check`, `pnpm build:renderer`: passed after the
  missing-address change. Existing en/zh/ja/zh-TW messages are reused.
- `pnpm test:unit`: 336 files / 6,074 passed after both corrections.
- `pnpm audit --prod`: passed, no known vulnerabilities reported.
- `cargo fmt --check --manifest-path src-tauri/Cargo.toml`,
  `cargo check --manifest-path src-tauri/Cargo.toml`,
  `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`: passed after
  both corrections.
- An earlier full Rust run overlapped the test-first missing-address regression;
  its failure is not counted as final validation. A new complete run after the
  fix completed: library 8,500 passed / 1 failed / 51 ignored; the sole failure
  is the installed Qoder codec being unavailable. Integration targets completed
  with 164 passed / 3 Profile Bundle failures involving Qwen saved-selection
  restoration, apply rollback and the all-adapters apply assertion. Full backend
  acceptance remains incomplete; no failing assertion was weakened.

Logs use `/tmp/varyai-import-duplicate-*.log` and
`/tmp/varyai-import-combined-*.log`. Native Windows/Linux, remote CI, installer and
release acceptance remain unverified. No commit or push was performed for these
corrections in this task.

## Submission (2026-12-14)

The user requested committing and pushing without rerunning tests. No additional
test, build, formatter or audit commands were run for submission. Earlier results
above describe their recorded concurrent trees and do not establish acceptance
of this final staged source. Import files and their coverage section are staged
separately from unrelated work. Existing Qoder and Profile Bundle failures remain
explicit; remote CI and native/platform acceptance are incomplete.
