# Claude Code native errors and interruption records

Bug follow-up items 62 and 61 concern Claude Code conversation history. The
read-only review confirmed their titles; original attachments, comments and a
versioned native reproduction were unavailable. This change addresses the
reproducible native-reader gaps and does not claim original-scenario acceptance.

## Evidence and behavior

At base `7b2066fc`, the main-chain decoder passed every assistant record to the
normal answer renderer, including `isApiErrorMessage: true`. An exact native
`[Request interrupted by user for tool use]` user record increased the round
count. A trailing `system` / `api_error` retry event did not advance the selected
leaf, so its failure reason disappeared. Synthetic JSONL reproduced the latter
two failures before implementation (`/tmp/vary-p1-62-red.log`).

The shared classifier now assigns explicit API errors the `error` role and the
two exact native user interruption notices the `system` role. It reads supported
text blocks and error message fields only, never serializing arbitrary error
objects or tool input. A malformed marked error receives a fixed fallback.
Normal answers, including quoted error prefixes, false or malformed flags and
`<synthetic>` model messages, retain their original role. The main chain admits
a retry notice only when it directly extends the current leaf; sidechains remain
excluded. Runtime events display with their own label and plain text, remain in
redacted Markdown exports and do not add user rounds or converted model context.
The legacy Claude message reader uses the same classifier.

The implementation contains no platform-specific branches, native process
operations, proxy behavior changes or writes to original Agent journals. macOS
and Windows use the same parser and renderer; native Windows acceptance remains
pending. The full applicability inventory is recorded in
[Agent feature coverage](agent-feature-coverage.md#claude-code-native-error-and-interruption-records-2026-12-14).

## Magpie reference

Reviewed upstream [content.go at bbfa00e5](https://github.com/yetone/magpie/blob/bbfa00e5f912aefb2fc9c9f43fe3ba3c3b0a604b/internal/sessions/content.go#L164).
Its Claude transcript reader accepts assistant content and clears the
`<synthetic>` model label; it does not classify `isApiErrorMessage` or display
system retry reasons there. Consequently the error classification is justified
by explicit native fields and isolated regressions, not an assertion that
Magpie already implements this behavior.

## Verification

Host: macOS Darwin 24.3.0, arm64; Rust 1.98.1, Node 24.11.0 and pnpm 10.12.3.
Checks ran in the shared working tree over `7b2066fc`, including concurrent changes
owned by other workers. This commit stages only its own source, regression and
documentation changes; these results do not validate unrelated work or another
checkout. Evidence files are local temporary logs and are not committed.

- Five Claude native-event tests passed: explicit flags and supported fields,
  normal-answer preservation, exact interruption handling, malformed input,
  trailing retries, branch exclusion, legacy projection, conversion exclusion
  and both Markdown export modes.
- The history module run passed 229 tests with 28 ignored before the final export
  regression was added; the final five-test run includes that export regression.
- Focused renderer/coverage tests passed 21 tests, including the actual history
  browser showing errors and interruptions separately from the normal answer.
- `pnpm typecheck`, `pnpm build:renderer`, `pnpm test:unit` (final rerun: 6115 tests), `pnpm format:check`, `cargo check`,
  `cargo fmt --check` and `cargo clippy -- -D warnings` passed.
- Development, CI policy, macOS DMG, TRAE bridge, model defaults, Pi session,
  WorkBuddy authentication/history, Doubao check-in/history, Agent rewards,
  Qoder history and shared-v23 recovery helper suites passed. `pnpm audit --prod`
  reported no known vulnerabilities.
- `pnpm test:qoder-codec` failed because the installed Qoder codec returned
  `qoder_codec_unavailable`. The full Rust suite reproduced the same installed
  codec failure and a diagnostic child-observation timeout (8537 passed, 2 failed,
  54 ignored). An initial library run also hit a temporary missing type import
  in another worker's test, which that worker corrected and then removed.

The final unfiltered library rerun passed 8536 tests and failed three: the
installed Qoder codec, a native Anthropic notification timeout assertion and a
concurrently added OpenCode title test. The diagnostic and OpenCode tests passed
in the subsequent broad run: `cargo test -- --skip
qoder_installed_runtime_decodes_redacts_and_resigns_large_native_payload` passed
8540 library tests with 54 ignored and the one explicit Qoder exclusion; it then
failed three `profile_bundle` integration tests (Qwen apply rollback / saved
selection restoration / combined bundle application). A separate integration-only
run reproduced those three failures (30 profile-bundle tests passed). Cargo stops
on that failing integration executable, so later integration suites remain
unverified. Excluding Qoder was a diagnostic run, not full verification acceptance.

The final repository-wide format retry caught a concurrently created OpenCode
title test before its owner formatted it; the earlier full format check and the
changed Claude Rust files' formatting passed. The production Claude code did not
change after the passing check and Clippy runs; a final export regression was
added and executed afterward. Local evidence: `/tmp/vary-p1-62-events-final.log`,
`/tmp/vary-p1-62-ui-final.log`, `/tmp/vary-p1-62-unit-final.log`,
`/tmp/vary-p1-62-final-rust-{0,1,2}.log` and
`/tmp/vary-p1-62-integration.log`.

Linux/Windows CI, Windows-to-WSL2 where applicable, native client self-tests and
the original Bug scenarios remain unverified. No application was launched,
installed or replaced; no push or merge is part of this task.
