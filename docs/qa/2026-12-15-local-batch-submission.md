# Local change batch submission verification

## Scope and checked source

The user requested separate local commits for the existing working-tree changes.
Base revision: `a26fd97c`. Checked complete source/documentation tree before
commit splitting: `65f6ebae6edb7a1d5dee5c9011bf18e17fc4a7b2`.
All 36 originally modified/untracked files were backed up and verified byte for
byte after the six functional commits. The last documentation commit adds this
record; no product code changed during splitting. Checks exercised the combined
final implementation, not every intermediate commit separately.

Host: macOS 15.3.1 arm64. Node 24.11.0, pnpm 10.12.3, rustc 1.98.1 and Cargo
1.98.1. Logs and the source snapshot are under
`/tmp/vary-batch-commit-20261215` on the checking machine.

## Functional batches

| Commit | Change | Verification boundary |
| --- | --- | --- |
| `181e58a7` | Verified native desktop launch followed by model-control attach for WorkBuddy China, WorkBuddy AI and Qoder CN; Windows identity and loopback helper handling | Model helper: 31 tests passed; portable/native orchestration regressions included in the library run; installed client acceptance remains pending |
| `b9f7f739` | WorkBuddy edition/profile identity across Windows namespace prefixes, with sanitized history-operation diagnostics | History helper: 12 tests passed; shared Rust history regressions included in the library run; installed client acceptance remains pending |
| `65ec1589` | Codex page-chain discovery, legacy/global ordinals, selected replacement branches, streaming search, card metadata, export and redaction correlation | Relevant history regressions passed in the complete library run; original native Desktop/CLI and Windows acceptance remain pending |
| `31dc22b6` | T3 Code exclusive native Codex thread correlation, ledger/redaction/live observation identity, wire labels and bounded usage fallback | T3 v2/legacy/rollout and all-Agent correlation regressions passed in the library run; renderer regression included in the full frontend run; live UI/Windows acceptance remain pending |
| `c131c8ae` | Native request audit isolation and Qwen contract regression harness | Synthetic native audit and Qwen JSON/SSE regressions passed in the library run; explicit native replay remains ignored by default; historical native replay evidence is recorded separately |
| `669a78c4` | Routing request-count explanation in a keyboard-accessible tooltip | Full frontend tests passed, including shared Agent placement, focus and Escape controls; installed GUI acceptance remains pending |

Each functional batch carries its applicable coverage ledger section. Existing
inventory and platform limitations remain explicit; synthetic coverage does not
establish all-Agent native acceptance.

## Checks on the complete source tree

Passed:

- `pnpm typecheck`
- `pnpm format:check`
- `pnpm build:renderer`
- `pnpm audit --prod`
- `CI=true pnpm test:unit`: 339 files, 6,158 tests passed.
- `pnpm test:dev`
- `node --test scripts/tests/ci-policy.node.mjs`
- `pnpm test:macos-dmg`
- `pnpm test:trae-bridge`
- `pnpm test:model-default`: 31 tests passed.
- `pnpm test:pi-session`
- `pnpm test:workbuddy-checkin-auth`
- `pnpm test:doubao-checkin`
- `pnpm test:workbuddy-history`: 12 tests passed.
- `pnpm test:qoder-history`
- `pnpm test:doubao-history`
- `pnpm test:agent-rewards`
- `python3 -B scripts/tests/recover-shared-v23.test.py`
- `cargo fmt --check --manifest-path src-tauri/Cargo.toml`
- `cargo check --manifest-path src-tauri/Cargo.toml`
- `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`
- `git diff --check`

Incomplete or failed:

- `pnpm test:qoder-codec`: two passed, one failed with
  `qoder_codec_unavailable` from the installed SDK. This native SDK compatibility
  gap also existed before these uncommitted changes were submitted.
- `cargo test --lib --manifest-path src-tauri/Cargo.toml`: 8,551 passed,
  one failed, 54 ignored. The sole failure was
  `proxy::qoder_codec::tests::qoder_installed_runtime_decodes_redacts_and_resigns_large_native_payload`,
  reporting that the installed Qoder CN codec was unavailable or unsupported.
- `cargo test --manifest-path src-tauri/Cargo.toml`: compiled the test targets,
  then failed during the repeated library execution with explicit
  `StorageFull` / `No space left on device` errors. Subsequent test failures in
  this run are not accepted as product regressions or passes without rerunning
  with sufficient space. Integration targets did not complete.
- Linux, Windows, applicable WSL2 contracts and remote CI were not run. No push,
  merge, packaging, signing, installed application replacement or release
  acceptance is part of this submission.

The failed checks and unavailable integration/platform verification were
disclosed before creating the local commits. No assertions were weakened or
checks disabled. Earlier records in this directory describe their own checked
revisions and do not establish acceptance of this final tree. Full verification
remains incomplete.
