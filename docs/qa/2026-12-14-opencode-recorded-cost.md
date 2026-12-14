# OpenCode recorded cost for long native replies

P1 row 38 reports missing fees for some OpenCode Desktop history cards. Attachments
and comments were not verified, so this repair does not establish acceptance of
the original reported sessions. Code work used temporary SQLite databases only.
The P1 39 owner was notified that this task changes only OpenCode source metadata,
leaving shared history usage/pricing functions untouched.

The existing card_metadata query excluded any assistant JSON document above
48 KiB, even though the detail reader supports native documents up to 24 MiB.
OpenCode Desktop can store its complete response inline in the assistant JSON,
so long replies lost their recorded numeric cost and model in card projection.
A test-first fixture reproduced two native bills totalling 0.375 being displayed
as 0.25 because the long reply's 0.125 was omitted.

The query now applies the same 24 MiB native document bound as details, measuring
bytes consistently for SQLite TEXT and BLOB. It still returns only model and cost
metadata, bounds row count and validates JSON. It does not send transcript text
to the renderer, change native data, replace recorded bills with calculated prices,
or alter shared ledger precedence. Unknown model names do not prevent displaying
an existing positive numeric bill. Invalid, negative, zero and string-valued cost
records do not acquire an invented price.

Reference: [Magpie OpenCode adapter at bbfa00e5](https://github.com/yetone/magpie/blob/bbfa00e5f912aefb2fc9c9f43fe3ba3c3b0a604b/internal/sessions/opencode.go#L424-L459)
reads the native assistant document including inline v2 content. Its token-based
pricing is a different fallback; this task does not copy it over an authoritative
bill. Legacy JSON costs, missing price catalogs and newer model.id shapes remain
separate unverified scenarios rather than silently included acceptance.

## Verification

Base 715d6ccf on macOS 15.3.1 arm64, Rust 1.98.1, Node 24.11.0 and
pnpm 10.12.3, with concurrent unrelated changes. The focused regression failed
before implementation with 0.25 instead of 0.375 and passed afterward. The complete
OpenCode history module passed 18 tests / 1 ignored, including two new cost tests.
The new coverage exercises SQLite v1, v2 and shared Desktop headers, large inline
assistant responses, exact recorded summation, card projection, unknown models,
malformed/negative/zero/string bills and source preservation.

Broader results are recorded below. Logs: /tmp/hawkfish-p1-38-\*.log. Native
macOS/Windows/Linux, original screenshot acceptance and remote CI remain
unverified. No application launch, installation, external publication or Bug
record mutation occurred.

Final concurrent-tree checks:

- Typecheck, renderer build, frontend format, production audit and frontend unit
  tests passed (338 files / 6,116 tests).
- Cargo check and Clippy with warnings denied passed after final OpenCode edits.
  The first repository formatting run caught the P1 39 worker's in-progress
  t3_billing_tests.rs; that owner was notified. Final repository formatting passed, recorded in
  /tmp/hawkfish-p1-38-cargo-fmt-final.log. Scoped OpenCode rustfmt/whitespace passed.
- Full Cargo test: 8,542 passed / 2 failed / 54 ignored. Failures were unavailable
  installed Qoder codec and P1 39's concurrently added compressed T3 billing
  regression (.zst cost absent), which belongs to that separate repair. The
  command stopped before integrations, so integration acceptance is incomplete.
- Development launcher, CI policy, macOS DMG, TRAE bridge, model defaults, Pi,
  WorkBuddy check-in/history, Doubao, Agent rewards, Qoder history and shared-v23
  recovery helper checks passed. Installed Qoder codec helper failed with
  qoder_codec_unavailable. No assertions were weakened.

The OpenCode source and both new cost tests were unchanged during these runs.
The original unpriced-session report remains unaccepted beyond this confirmed
large-record recorded-bill defect. No shared estimate, ledger precedence or T3
source code was changed by this commit.
