# Explicit CC Switch source selection

The later confirmation-time screenshot led to a separate diagnosed key-merge
conflict and fix. See [Provider key merge compatibility](2026-12-11-provider-key-merge-conflict.md).
The initial empty-target tests below did not cover an existing vendor with
conflicting per-protocol endpoints.

## Report and evidence

The user reported a CC Switch configuration operation failing in Models /
Configuration while Magpie import worked. The supplied diagnostic bundle is
Vary AI 0.5.12 on macOS arm64, exported on December 11, 2026. Its log does not
contain the relevant import/export command failure, so it cannot establish a
specific exporter or parser exception. The Models importer and the independent
SQL configuration exporter are different entry points.

The subsequently supplied `cc-switch.db` is a valid SQLite database at user_version
31 with 17 provider rows. No credential, endpoint, name or raw configuration was
printed. Read-only inspection and the actual backend preview succeeded. It found
17 candidates, excluded 9 generated gateway entries, retained 1 usable API entry
and 7 unavailable entries. The available entry imported into an in-memory target
successfully. The independent SQL exporter also succeeded against a read-only
connection, writing 749,559 bytes into a disposable private test directory, which
was removed by the fixture. Source bytes were compared unchanged after the run.
This does not reproduce the reported original runtime failure or establish GUI
acceptance for the installed binary. Earlier checks against the default installed
CC Switch database are separate and do not validate the supplied file.

## Implemented improvement

The CC Switch tab previously had no file selector and always read the installed
`~/.cc-switch/cc-switch.db` (or legacy config.json). Only Magpie exposed a selector,
and its optional path always entered the Magpie JSON reader. The CC Switch tab
now selects `.db` or legacy `.json` explicitly using a separate `ccSwitchPath`.
Preview and confirmation carry both independent optional paths to the backend.
Choosing one source preserves the other source selection and the current tab.
Cancel keeps the current source unchanged. Missing explicit files never fall back
to the installed database. Existing source fingerprints, gateway filtering,
subscription limitations and import transaction behavior remain authoritative.
No database version migration is needed just to read the supported provider table.

This is a source-selection fix and a tested import/export reproduction path, not
a claim that the original unlogged error has been diagnosed. The UI still uses
sanitized errors. Native application settings, keys and existing providers were
not modified. Shared Rust and renderer code applies on macOS and Windows; the
[Agent matrix](agent-feature-coverage.md#explicit-cc-switch-import-source-2026-12-11)
retains all native adapter and edition limitations.

## Verification

Started over `438755c07a5a6aa4ec0064b67af0c0b1b09a6320` with concurrent working-tree
changes; another workspace activity advanced HEAD to `93ed967f` and staged shared
changes during verification. This task issued no Git commit/stage/push command.
Host: macOS arm64; Rust/Cargo 1.98.1, Node 24.11.0, pnpm 10.12.3. Logs:
`/tmp/varyai-cc-switch-*.log`. Owned source hashes are recorded in
`/tmp/varyai-cc-switch-source-manifest.json`; results do not validate later
concurrent changes to the combined tree.

Passed:

- Test-first renderer regression failed before adding the CC Switch selector.
  Final ProviderImportDialog tests: 21 passed, covering chosen source, confirmation,
  Magpie path independence and cancel behavior.
- Provider-import backend suite: 47 passed, 1 explicit native fixture ignored.
- Explicit supplied-database native fixture passed separately: read-only preview,
  isolated import and SQL export, with unchanged source bytes. No live vendor
  model-catalog or account request was sent by this fixture.
- `pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check`.
- `cargo check --manifest-path src-tauri/Cargo.toml` and
  `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`.
- Production dependency audit: no known vulnerabilities. Python recovery: 5 passed.

Incomplete full-tree acceptance:

- Frontend suite: 5,534 passed, 48 failed (5 files). Failures are in concurrently
  edited history/copy tests and an unrelated coverage section containing an extra
  OMP row. This task's source-selection matrix has the authoritative inventory.
- Combined Node helper suites: 197 passed, 1 failed; the installed Qoder codec
  fixture reports `qoder_codec_unavailable` as in earlier verification.
- `cargo fmt --check` detected concurrent `history/redaction_tests.rs` formatting;
  task-owned Rust files are checked separately. No assertions were weakened.
- `cargo test --lib`: 8,433 passed, 5 failed, 43 ignored. Failures are the
  installed-Qoder codec, three profile-bundle mode tests requiring a Tokio
  reactor and `an_assistant_write_or_shared_index_does_not_date_an_old_user_prompt`.
  Failure logs were inspected; none is in provider import/source selection.
- `cargo test --no-fail-fast` completed with failing library and profile_bundle
  targets. Library results: 8,433 passed, 6 failed, 43 ignored: Qoder, the three
  no-reactor mode tests, the redaction timestamp test above, and
  `remaining_native_adapters_correlate_headerless_redactions`. Integration
  profile_bundle: 30 passed, 3 failed, reporting Qwen restore/rollback and bundle
  apply failures. Other integration targets passed. None of these failures is in
  the changed importer. Full-tree acceptance remains incomplete.
- Original installed GUI error, native macOS/Windows file-dialog behavior,
  per-Agent native acceptance and remote CI remain unverified. No application
  replacement, production import, signing or release acceptance is claimed.
