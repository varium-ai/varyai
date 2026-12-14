# OpenCode missing conversation titles

The user supplied screenshot confirms P1 row 43: an OpenCode Desktop conversation
without a title should use its first valid user message, as Magpie does. This task
used code and isolated fixtures only; no browser actions or user history access.

The working tree over 7b2066fc already had an uncommitted OpenCode title fallback
for SQLite v1/v2 and legacy JSON, plus its card metadata integration. This repair
validates and includes those title-specific changes. A new test-first regression
showed that this version used a system-origin record whose role was user as the
title. [Magpie at bbfa00e5](https://github.com/yetone/magpie/blob/bbfa00e5f912aefb2fc9c9f43fe3ba3c3b0a604b/internal/sessions/opencode.go#L592-L641)
explicitly distinguishes real-user origins and typed text from generated parts.

Cards and details now retain existing titles and use the first usable real-user
prompt only when the title is absent/blank or equals the session ID. Empty,
punctuation-only and recognized runtime/system text are skipped. V1/legacy
synthetic and ignored parts are skipped; withdrawn v1 turns cannot become the
title. Explicit non-real-user semantics origins are excluded only from title
selection, leaving transcript content unchanged. Titles retain the established
120-character limit. No valid prompt means the existing untitled fallback remains.

SQLite v1, SQLite v2 and the shared-header Desktop layout use the existing
read-only source binding and transaction checks. Legacy JSON uses the existing
revision checks. No native titles or source files are written. macOS and Windows
share the implementation; neither platform's live native acceptance is claimed.
Default-looking but nonempty saved titles remain preserved as required; the patch
does not adopt Magpie's separate replacement of New session / Child session titles.

## Verification

Host macOS 15.3.1 arm64, Rust 1.98.1, Node 24.11.0, pnpm 10.12.3; base
7b2066fc with concurrent Claude history, security and metadata fixes. Before the
new origin filtering the card/detail fixture failed with Runtime instructions
instead of First real request. Afterward the complete OpenCode history module
passed 16 tests / 1 ignored. Coverage includes v1/v2 and legacy first prompt,
existing title precedence, blank/runtime/system filtering, ignored/synthetic
parts, revoked turns, no assistant substitution, shared Desktop schema, long
history, migration and compression. The ignored installed CLI import requires an
explicit native executable and was not run. Source-header bytes remain unchanged.

Final broader checks are recorded below. Logs: /tmp/hawkfish-p1-43-\*.log.
Native desktop/CLI macOS, Windows, Linux, original screenshot acceptance and remote
CI remain pending. No push, release or external update was performed.

Final validation over the concurrent working tree, now based on dce5e402:

- Typecheck, renderer build, frontend format, production dependency audit and
  frontend unit tests passed (338 files / 6,116 tests).
- Final Cargo fmt, Cargo check and Clippy with warnings denied passed after the
  final OpenCode source/test changes. Scoped rustfmt and whitespace checks passed.
- Shared final run /private/tmp/vary-p1-62-final-rust-2.log compiled after the
  OpenCode test file's 20:14:19 modification and explicitly passed all three
  title_tests plus the existing v1/v2/legacy title fallback regression. It passed
  8,540 library tests / 54 ignored with the installed Qoder codec explicitly
  excluded, then failed Profile Bundle integration tests (30 passed / 3 failed:
  Qwen apply rollback, saved selection restoration and combined adapter apply).
  Later integration targets remain unverified.
- The preceding unfiltered library run had three failures, including a title
  fixture while it was being edited. That is historical failure evidence, not
  final acceptance; the final named OpenCode regressions and the separate module
  run above passed. Qoder availability and a native Anthropic notification timeout
  were the other failures. Full repository acceptance remains incomplete.
- Development launcher, CI policy, macOS DMG, TRAE bridge, model default, Pi,
  WorkBuddy check-in/history, Doubao, Agent rewards, Qoder history and shared-v23
  recovery helpers passed. Installed Qoder codec helper failed with
  qoder_codec_unavailable; no assertions were weakened.

All full-suite results describe the shared working tree at compilation, including
concurrent Claude changes. No duplicate full build was started in this task after
the disk fell near 1.3 GiB free. The commit contains only OpenCode title source,
its title regressions, the precise card integration and this coverage/report.
