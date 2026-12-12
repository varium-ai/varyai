# Provider key merge compatibility

## Diagnosis and change

The follow-up screenshot identifies a confirmation-time provider import failure:
an item marked as the same vendor fails with the localized source-changed error.
An unchanged synthetic CC Switch source reproduces this error when the target
already contains a provider with partially overlapping endpoint URLs.

Previously, vendor matching accepted any shared URL across protocol fields. For
example, an existing provider can use `https://synthetic.invalid/v1` for Chat and
`https://synthetic.invalid/anthropic` for Anthropic. An incoming Anthropic provider
using the first URL was offered key merging, but `join_keys` rejected the
conflicting Anthropic endpoints. That rejection shares the source conflict error
code, producing misleading guidance to reopen the dialog.

Preview now requires the same per-protocol endpoint compatibility as key merging.
Incompatible records remain separate providers; compatible records can still
merge keys. Fingerprint validation, transaction handling and endpoint preservation
remain enforced. The fix is shared Rust logic for macOS and Windows and applies
to both import sources. See the [complete Agent inventory](agent-feature-coverage.md#compatible-provider-key-merging-2026-12-11).

Read-only comparison of the installed source and target found the same class of
endpoint overlap. This supports the diagnosis but cannot reconstruct the exact
historical screenshot state. No private names, addresses, credentials or raw
configuration are included in this report or synthetic fixtures.

## Focused verification

- Provider-import suite: 48 passed, one optional native fixture ignored.
- The new regression proves that unchanged source fingerprints can coexist with
  the old false-positive match and merge rejection. It checks compatible merging,
  incompatible separate import and the final provider count.
- Explicit installed-source replay passed separately. The fixture opened source
  and target read-only, copied target providers into an in-memory database and
  used preview statuses to select merge or add. It detected 18 candidates,
  excluded three gateway entries, retained seven available and eight unavailable
  candidates, then added five and skipped two. SQL export also succeeded. Source
  bytes remained unchanged; no vendor model-catalog request was made.
- The originally supplied database had already passed isolated preview, import
  and export; that earlier empty-target check did not exercise key merging.
  See the [source-selection report](2026-12-11-cc-switch-source-selection.md).

The optional fixture accepts `VARYAI_TEST_CC_SWITCH_SOURCE` and
`VARYAI_TEST_IMPORT_TARGET`; the latter seeds only the in-memory target. Native
runtime/UI acceptance for every Agent and macOS/Windows remains unverified. No
running application was replaced and no production import was performed.

## Full-tree checks and limits

Checked working-tree changes over `2201e03e34a2b630fe69ecfcc2dbd5091ab9bee6` on
macOS arm64, Rust/Cargo 1.98.1, Node 24.11.0 and pnpm 10.12.3. Concurrent workspace
edits were present. Logs are `/tmp/varyai-import-key-merge-*.log`; the owned source
manifest is `/tmp/varyai-import-key-merge-source-manifest.json`. No commit, staging
or push was performed by this task. The final edit after the broad runs added
regression assertions only; that regression passed again afterward.

Passed: `pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check`, `cargo check`,
production `cargo clippy -- -D warnings`, task-owned Rust formatting and
`git diff --check`. Production dependency audit reported no known vulnerabilities;
Python recovery checks passed five tests.

Full-tree acceptance is incomplete:

- `pnpm test:unit`: 5,582 passed, two failed. Failures were the context-menu
  suppression timeout and the history Markdown plain-URL punctuation assertion.
- `cargo test --lib`: 8,439 passed, one failed, 43 ignored. The installed Qoder
  runtime codec fixture reports that its codec is unavailable.
- `cargo test --no-fail-fast`: library 8,438 passed, two failed, 43 ignored.
  Failures were the installed Qoder codec and native-subscription browser
  callback fixture (`nativeSubscription.failed`). Integration `profile_bundle`
  passed 30 and failed three: Qwen saved-selection restoration, Qwen apply
  rollback and combined-adapter apply. Other integration targets passed. These
  failures are outside provider import; their root causes were not established
  by this change.
- Combined helper suites: 197 passed, one failed, again the installed Qoder codec.
- Whole-tree `cargo fmt --check` found formatting differences in concurrently
  edited `proxy/intent/mod.rs`, `session_manager/history/export.rs` and
  `session_manager/history/sources/grok.rs`. The two changed provider-import Rust
  files pass a separate formatting check.
- Cross-platform builds, native GUI acceptance and remote CI are not established
  by local macOS checks.
