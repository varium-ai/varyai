# Codex recycle-bin title preservation

## Behavior and coverage

History cards resolve Codex titles from explicit native database names, the
session index, generated database titles and finally transcript prompts. Recycle
planning previously built only the transcript card and saved that incomplete
label. New Codex desktop/CLI receipts now apply the same title resolution before
staging files. Existing receipts with saved titles retain those titles.

Untitled older receipts may recover a display label after validating a staged
rollout against the receipt's native session identity. The logical source path
retains archive decoding. Optional index/database labels use the same precedence;
a prompt fallback is limited to a single nonpaginated rollout. Ambiguous or
unreadable staged history stays untitled. This read does not change the manifest,
its digest, staged bytes, source files or restore/purge permissions.

The pre-implementation inventory and full Agent scope are recorded in
[Agent coverage](agent-feature-coverage.md#codex-recycle-bin-titles-2026-12-16).
All other native/visibility title adapters remain unchanged. macOS and Windows
use the same portable code; no installed-client acceptance is implied.

## Verification

Base b3e2d970 plus the five source/coverage changes in this working tree;
macOS 15.3.1 arm64, Rust/Cargo 1.98.1, Node 24.11.0, pnpm 10.12.3.

- The new disposable-home regression failed before implementation: the history
  card's explicit native title was not retained by the recycle entry.
- The regression passed afterward for explicit/index/generated/prompt titles,
  compressed and plain journals, old untitled receipts, restore parity, foreign
  session identities, malformed staged data, saved-title stability and unchanged
  manifest bytes. No installed session was moved, restored or purged.
- All 32 trash regressions passed; two installed-client tests were ignored.
- Type checking, formatting, renderer build, 6,361 frontend tests and production
  dependency audit passed.
- Cargo check and formatting passed. Strict Clippy passed after replacing an
  unnecessary forward index traversal with a reverse lookup.
- Full Cargo library tests: 8,659 passed, 58 ignored, one existing installed Qoder
  unsupported-codec failure. The Qoder JavaScript native probe failed for the
  same reason. Other helper suites, the bundled Hermes integrity check and the
  Python shared-storage recovery suite passed.
- All 15 integration targets were run explicitly. The existing three Qwen
  profile-bundle apply/restore cases failed; the other targets passed.
- The required full Cargo run completed with 8,659 passed, 58 ignored and
  the same installed Qoder failure.
  Executed command logs are under /private/tmp/varyai-codex-trash-verification;
  focused red/green logs are /private/tmp/vary-codex-trash-title-*.log.

Full local backend acceptance is not green. Windows execution, original
conversation replay, native UI acceptance and remote CI for these uncommitted
changes remain unverified.

## Other-Agent follow-up

A separate synthetic Gemini large-journal comparison reproduced another title
mismatch: list discovery reads beyond the bounded header to find the first
visible prompt, while recycle display-row construction previously retained the
empty header summary. The Gemini recycle display path now applies the same
optional metadata read when discovery has no model. This affects new Gemini
receipts and visibility-only label reads; recovery of existing staged untitled
Gemini receipts remains unimplemented. Qoder/Qwen/Kimi have dedicated title
regressions; other trash tests do not establish exhaustive title parity.

The full Cargo run completed with 8,659 passed, 58 ignored and the same installed
Qoder failure. These results precede the Gemini addition and concurrent Codex
page-ownership work; the changed final tree requires affected checks again.

After the Gemini addition, its large-journal regression passed. The current
shared working tree (including concurrent Codex page-ownership changes) passed
36 trash tests with two ignored; strict Clippy passed. Logs:
/private/tmp/vary-all-agent-trash-titles.log and
/private/tmp/vary-all-agent-trash-titles-clippy.log. Earlier full-suite results
must not be treated as acceptance of all later concurrent source changes.


## Submission scope

This submission includes Codex and Gemini title preservation and their regression
fixtures only. Concurrent Codex page-ownership, native purge and troubleshooting
changes are excluded and remain local. The selected commit tree is checked
separately before submission. Existing staged Gemini receipt title recovery,
all-Agent live acceptance and Windows native execution remain incomplete.


## Exact selected-tree verification before submission

Selected source tree cfb532e3, base b3e2d970, exported from an isolated Git index
without concurrent Codex page-ownership changes. Same host and toolchain as
above. All frontend commands passed, including 6,361 tests and production audit.
Cargo formatting, check and strict Clippy passed. Cargo library tests reported
8,660 passed, 58 ignored and only the existing installed Qoder codec failure.
All 15 integration targets executed: the existing three Qwen profile-bundle
failures remained; all other targets passed. Helper suites, bundled Hermes
integrity and Python recovery passed except the installed Qoder codec probe.
Full Cargo test completed: 8,660 passed, 58 ignored, with only the existing
installed Qoder codec failure. Full local backend acceptance is not green.
Logs: /private/tmp/varyai-trash-titles-selected-verification.
