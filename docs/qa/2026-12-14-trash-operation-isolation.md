# Recycle-bin operation isolation

Restore, clear-record and permanent-delete requests disable both actions on the
selected entry until the request and its cache refresh finish. Other entries and
back navigation remain available. Concurrent operations retain independent
pending states; completing a later operation cannot unlock an earlier request.
A rejected earlier operation still surfaces a sanitized error after a later
operation starts. Empty-trash is disabled while any change is pending to prevent
overlapping bulk changes. Existing unsupported native-delete guards remain in
place. Returning to projects during a recycle-bin operation leaves project
controls available.

The implementation shares React state across macOS and Windows and preserves
native/gateway command arguments. The [coverage matrix](agent-feature-coverage.md#per-entry-recycle-bin-operations-2026-12-14)
records each Agent, including Grok's history alias and external OMP. Legacy GLM
has no current native history API entry point. Native application acceptance on
macOS and Windows remains unverified; no installed application was launched or
replaced.

## Checked working tree

Checked on 2026-12-14, macOS 15.3.1 / Darwin arm64, over revision
`66120588448d6838230bf105c09d1081652c306e`. Toolchain: Node 24.11.0
(repository requests 22.12.0), pnpm 10.12.3, TypeScript 5.9.2, Rust/Cargo 1.98.1.
The tree contains concurrent changes to Doubao history, empty-history filtering
and security-event icons; those changes are not part of this correction and have
been preserved. Full-tree results below describe the tree observed during each
run, not acceptance of subsequently edited files.

SHA-256 of the correction's final code and regression file:

- `src/components/sessions/HistoryTrash.tsx`: `b65338d2304bb927870c939aa7a72e1218ffedeac7b98989b929826c82934c7a`
- `src/components/sessions/NativeHistoryBrowser.tsx`: `a457a118a4fd2bb0feb57d38613f078daa6ba7929f5dda76cb787eb50adb6467` (also contains concurrent empty-history changes).
- `tests/components/HistoryTrashConcurrency.test.tsx`: `e7ae17cdb25e7f8b5ba20604cd7e0dc12673593fe929a2920271ab75d8119d91`

## Results

- Test-first: the initial regression run reproduced the global-disable bug in
  23 tests before implementation; one bulk-operation case already passed.
- Final focused history suite: `pnpm exec vitest run
  tests/components/HistoryTrashConcurrency.test.tsx
  tests/components/GatewayHistoryTrash.test.tsx
  tests/components/ExpandedHistory.test.tsx
  tests/config/agentFeatureCoverage.test.ts`: 719 passed. Includes 88 new cases
  across all 22 current history identities for native restore/purge, gateway
  restore, concurrent errors, sanitized failures and empty-trash behavior.
- Later focused rerun including `tests/config/notarizeMacos.test.js` and excluding
  ExpandedHistory: 140 passed. The notarization helper timeout from the full suite
  did not reproduce in this run; no live notarization was performed.
- `pnpm typecheck`, `pnpm format:check`, `pnpm build:renderer`: passed, including a
  repeat after the final implementation edit.
- `pnpm test:unit`: initial run 5,950 passed / 1 failed (Codex free-account save
  expectation). Codex's complete 57-test file passed on an isolated rerun. Final
  run with `CI=true`: 5,990 passed / 3 failed: one notarization helper timeout and
  two security-event icon assertions in concurrently edited files. Full-suite
  acceptance remains incomplete.
- `pnpm test:dev`, `pnpm test:macos-dmg`, `pnpm test:trae-bridge`,
  `pnpm test:model-default`, `pnpm test:pi-session`,
  `pnpm test:workbuddy-checkin-auth`, `pnpm test:workbuddy-history`,
  `pnpm test:doubao-checkin`, `pnpm test:agent-rewards`,
  `pnpm test:qoder-history`, `pnpm test:doubao-history`,
  `node --test scripts/tests/ci-policy.node.mjs`, and
  `python3 -B scripts/tests/recover-shared-v23.test.py`: passed.
- `pnpm test:qoder-codec`: 2 passed / 1 failed. Installed-runtime test returns
  `qoder_codec_unavailable`; no codec implementation was changed here.
- `pnpm audit --prod`: unavailable after registry connection resets (`ECONNRESET`),
  including retries. No successful dependency audit is claimed.
- `cargo fmt --check --manifest-path src-tauri/Cargo.toml`,
  `cargo check --manifest-path src-tauri/Cargo.toml`, and
  `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`: passed.
- `cargo test --lib --manifest-path src-tauri/Cargo.toml`: 8,493 passed / 1 failed /
  51 ignored. Failure: installed Qoder codec unsupported/unavailable.
- `cargo test --manifest-path src-tauri/Cargo.toml`: library stage 8,492 passed /
  3 failed / 51 ignored. Failures: installed Qoder codec, native-subscription
  terminal callback (`nativeSubscription.failed`), and a concurrently added
  Claude metadata-only visibility regression. The command stopped before
  integration targets. Backend files changed concurrently after initial checks;
  these results do not validate the final backend tree.
- Separate `cargo test --no-fail-fast --manifest-path src-tauri/Cargo.toml
  --test '*'`: 164 passed / 3 failed. Profile Bundle failures report Qwen saved
  selection restoration, Qwen apply rollback, and the all-adapters bundle apply
  assertion. No assertions or checks were weakened.
- `git diff --check`: passed.

No commit, push or remote CI was performed. Linux, Windows, WSL2 and native GUI
acceptance remain unverified. The recycle-bin correction is covered by synthetic
renderer tests; full repository and release acceptance are incomplete.

## Isolated submission checks (2026-12-14)

Before committing, exported only the five staged recycle-bin files over
`66120588448d6838230bf105c09d1081652c306e` into
`/private/tmp/varyai-pr147-verification`. Unrelated concurrent changes were
excluded. The staged implementation matches this tested source byte for byte.
The isolated `NativeHistoryBrowser.tsx` SHA-256 is
`de0f41ddf1a1bee96785b74383223ca413d31ad13f4d5ea99763a3644a50107c`;
the two other implementation/test hashes above remain applicable.

Typecheck, frontend formatting, renderer build, full frontend suite (336 files /
5,969 passed), production dependency audit (no known vulnerabilities), all listed
helper suites except the installed Qoder codec, Cargo formatting, Cargo check and
strict Clippy passed on this submitted source. Rust library tests: 8,493 passed /
1 failed / 51 ignored; the sole failure is the installed Qoder SDK being unavailable.
The full `cargo test --no-fail-fast` run is still running at commit time and is
not accepted as passed. Installed Qoder helper: 2 passed / 1 failed for the same
unavailable SDK. These local gaps are disclosed before committing. Logs use
`/tmp/varyai-pr147-exact-*.log`. No failing assertion was weakened.

PR #147's Windows job `151366912106` for `53f96981` failed the recycle fixture's
`root.starts_with(isolated)` assertion. Existing local commit `82ffabcc` fixes
Windows test-build Doubao known-folder resolution; its production path remains
unchanged. Remote `53f96981` adds merge history with exactly the same source tree
as the local `0d04623c` base. Preserve that history by a normal merge before push;
CI for the resulting pushed revision remains required, including all three
backend operating systems and the workflow-selected WSL2 contract.
