# Conversation cost recovery

## Findings

The supplied Windows Claude Code card includes cache hit rate, confirming that
its session has correlated token counters. Its shown model is
`zai-org/GLM-5.2-FP8`. Pricing normalization removes the publisher namespace and
case, but the bundled table has `glm-5.2`, not `glm-5.2-fp8`. Pricing lookup does
not remove quantization suffixes or substitute a different commercial model.
This failure mode is reproduced in an in-memory test. The actual Windows
database, configured billing model and native files were not available for
inspection, so the screenshot diagnosis is not live account verification.

OpenClaw's native JSONL and SQLite transcript readers previously selected the
model and text without projecting assistant `usage.cost.total` or native token
counters into history cards. A custom model or routing group with no matched
priced gateway row consequently remained unknown even when native usage existed.
A routing-group label alone cannot identify a historical serving model or price.

## Changes

- Read OpenClaw assistant cost and `input`, `output`, `cacheRead`, `cacheWrite`
  counters. Ignore user/tool costs, deduplicate event IDs and preserve native files.
- Support both bounded JSONL/gzip and SQLite active-event transcripts, including
  zstd records. Reuse existing SQLite identity, active-session and index-freshness
  checks. Exclude abandoned events. Read budgets, malformed records and unsupported
  identities fail closed for accounting without stopping conversation browsing.
- Treat native zero amounts with billable usage as unknown because custom models
  can have unset native rates. Avoid presenting incomplete per-message totals.
  Known prices can estimate native counters through the existing path.
- Recover ledger entries whose recorded cost is zero using stored billing model,
  normalized counters and stored multiplier whenever pricing exists. This now
  applies to every history Agent rather than only imported Codex rows. Existing
  positive totals take precedence. No database mutation or forwarding change.
- Missing FP8/custom prices remain unknown. Configure the exact billed model in
  Data Statistics > Model Pricing using supplier rates; do not invent rates from
  the base model. Reloaded history cards can then recover recorded usage amounts.

All active desktop/CLI and edition inventory entries, retired GLM and external
OMP are recorded in the [coverage matrix](agent-feature-coverage.md#conversation-cost-recovery-2026-12-11).
The implementation is shared Rust for macOS and Windows; synthetic coverage does
not establish native Agent or Windows acceptance.

## Verification

Base revision `438755c07a5a6aa4ec0064b67af0c0b1b09a6320` plus this working tree
and concurrent subscription, clipboard, routing and Doubao changes. Host macOS
arm64; Rust/Cargo 1.98.1, Node 24.11.0, pnpm 10.12.3. Logs use
`/tmp/varyai-history-cost-*.log`. No commit, push or installed-app replacement.

Test-first OpenClaw and all-Agent ledger regressions were added before
implementation. The initial build encountered concurrently edited Doubao missing
imports rather than reaching the regression; those concurrent edits subsequently
compiled. A storage shortage was resolved by removing only generated incremental
caches older than twelve hours; no conversation or configuration files were removed.

Passed:

- Focused history suite: 160 passed, 19 ignored before final added edge cases.
- Final library run confirms OpenClaw JSONL/gzip, SQLite/zstd and malformed billing
  regressions plus the ledger regression over all 22 history Agents passed.
- `pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check`.
- `pnpm test:unit`: 334 files, 5,502 tests passed.
- `cargo check --manifest-path src-tauri/Cargo.toml` and
  `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`.
- `pnpm audit --prod`: no known vulnerabilities; Python recovery tests: 5 passed.

Incomplete full-suite acceptance:

- `RUST_MIN_STACK=16777216 cargo test --lib --manifest-path src-tauri/Cargo.toml`:
  8,402 passed, 1 failed, 40 ignored. The existing installed-Qoder codec test fails
  with an unsupported local SDK (`qoder_codec_unavailable`), as in the earlier
  subscription task. Its code was not changed here.
- Combined Node helpers: 185 passed, 1 failed; the same installed-Qoder fixture
  reports `qoder_codec_unavailable`. Includes development, CI policy, DMG,
  bridges, Pi, WorkBuddy, Doubao, reward and codec helpers.
- Subsequent `cargo test --manifest-path src-tauri/Cargo.toml --no-fail-fast`
  was blocked by concurrent trash tests referencing missing `Effect` / `effect`.
  A separate `--test '*' --no-fail-fast` attempt was blocked by concurrent
  `trash::files` visibility errors. These failures occurred after the successful
  library run and prevent final full-tree acceptance; the deletion files were
  not changed by this task.
- `cargo fmt --check` detected concurrent OpenCode handoff/trash formatting
  changes. A separate `rustfmt --check --config skip_children=true` over the six
  files touched by this task passed. `git diff --check` passed.
- Owned source hashes are recorded in
  `/tmp/varyai-history-cost-source-manifest.json`. They preserve the checked
  accounting changes; concurrent whole-tree edits mean earlier checks cannot
  establish acceptance for a later combined tree.
- No real Windows conversation data or native Agent run was read. No remote
  Linux/macOS/Windows CI, packaging, signing or release acceptance is claimed.
