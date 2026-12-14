# Historical command preview badge localization

DEF-SEC-20261209-05 reports the literal internal key
`toolRisk.commandLists.summaryOnly` beside historical command-summary preview
matches. The component renders that key only when the backend row sets
`summaryOnly: true`. All four runtime language resources lacked it. Existing
component tests used a translation stub returning keys and therefore accepted
the literal key as expected output.

Added the missing resource in English (Summary only), Simplified Chinese
(仅基于摘要), Traditional Chinese (僅依據摘要), and Japanese (概要のみ). The existing
component now resolves the label through its normal translation path. Matching,
preview limits, API responses, command summaries and save behavior are unchanged.
The detailed disclaimer still explains that historical summary matches are
estimates rather than exact runtime replay or proof of safety.

New regression source initializes a real i18next instance with each bundled
locale and renders synthetic matched/summary-only and unmatched/non-summary rows.
It checks that the resource exists without fallback, the localized badge appears
once, the internal key is absent, and the matching label and disclaimer remain
visible without saving an entry. Other component tests keep their key-returning
translation stub.

The shared dialog applies to every Agent and desktop/CLI edition on macOS and
Windows, with existing native adapters unchanged. The coverage ledger references
the full per-Agent inventory. Per user instruction, tests, builds and typechecks
are deferred for combined verification; only source inspection and formatting
were performed. Native UI acceptance remains pending, and the external defect
record was not changed.

## Combined retest

The user subsequently authorized execution. See the [combined verification record](2026-12-14-security-combined-retest.md) for final results and platform limitations. The earlier deferral describes the implementation stage only.

## Items 18 and 8 verification (2026-12-14)

Both table rows report the same historical command-summary preview label. The
source supplies `summaryOnly: true` and the shared component already calls the
translation function; the four resources are missing in the committed tree.
An isolated i18next comparison with fallback disabled confirms HEAD resources
return the raw key for en/zh/zh-TW/ja, while the working resources return the four
localized labels. No user configuration, summary text or native API was read or
modified by this comparison.

Checked main tree over `07e02aa0`, Darwin arm64, pnpm 10.12.3. The command-list
and tool-event renderer suites passed 120 tests, including the real-i18next
four-language cases. Full frontend passed 338 files / 6,116 tests. TypeScript,
renderer build, frontend format and production dependency audit passed. Logs are
`/tmp/darter18-8/{locale-before-after,frontend,typecheck,build,format,audit,unit}.log`.

The previous item-22 backend check is a separate unresolved result:
`database::dao::security_events::tests::tool_hydration_reuses_existing_privacy_projection`
failed its assertion that sanitized commandSummary contains the nonsecret
`git status /workspace/project` prefix, both in the DAO group and isolated.
This localization change does not modify that projection, test or backend API;
it must not be reported as resolving the DAO failure. The preview continues to
return only eventId/matched/summaryOnly and never raw commands or secret inputs.
No Rust build was started so the higher-priority item 17 can use serial Cargo
capacity; full backend/CI acceptance is not claimed.

Magpie reference at `bbfa00e5f912aefb2fc9c9f43fe3ba3c3b0a604b` places its masking
plugin words in a separate i18n resource (`internal/gui/assets/plugins/redact`);
it has no equivalent historical command-summary preview badge. The Vary four
runtime resources and existing preview semantics are authoritative here.

Only the reported title/internal-key evidence is available; the original
screenshots and repaired installed macOS/Windows UI remain unverified. Items
18 and 8 are tracked together for this identical shared resource correction,
with no change to matching behavior, policy enforcement or native adapters.
