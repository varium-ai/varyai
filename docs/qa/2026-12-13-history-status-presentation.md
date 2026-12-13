# Conversation history status presentation

Scope extension recorded before implementation: every native Agent in the matrix
below receives the shared empty-transcript panel and compact continuation note.
Combine empty-body reason and unsupported continuation in one panel; when content
exists, keep continuation as a secondary compact note. Existing Doubao numeric
desktop sessions retain their content-aware status panel. Regressions cover all
Agent identities, known body reasons and untrusted diagnostics. No native reader,
protocol or continuation capability is changed on macOS or Windows.

Pre-implementation inventory: `APP_IDS` and backend `Agent::ALL`, working tree
based on `d46f68f4`. This presentation change consolidates the Doubao desktop
transcript action, connection reason and local fallback explanation into one
compact neutral status panel. Existing readers, permissions and retry behavior
are preserved on macOS and Windows. No new native adapter is introduced.

| Agent / entry | Adapter and runtime behavior | UI and verification scope |
| --- | --- | --- |
| Doubao Work desktop | Existing signed-in account reader and numeric native session identity | Consolidated loading, disconnected, wrong account, empty and recovered text states; four locales; renderer checks passed; native GUI blocked by CUA host failure |
| Claude Code CLI; Claude Desktop Code/Cowork | Existing JSONL/linked reader | Shared empty/partial/error/access/update status and compact continuation guidance; all-Agent renderer regressions |
| Codex CLI/Desktop | Existing rollout reader | Shared empty/partial/error/access/update status and compact continuation guidance; all-Agent renderer regressions |
| Gemini CLI | Existing JSON/JSONL reader | Shared empty/partial/error/access/update status and compact continuation guidance; all-Agent renderer regressions |
| Grok Build CLI | Existing journal reader | Shared empty/partial/error/access/update status and compact continuation guidance; all-Agent renderer regressions |
| OpenCode CLI/Desktop | Existing native database reader | Shared empty/partial/error/access/update status and compact continuation guidance; all-Agent renderer regressions |
| OpenClaw gateway | Existing transcript reader | Shared empty/partial/error/access/update status and compact continuation guidance; all-Agent renderer regressions |
| Hermes CLI/profiles | Existing SQLite/JSONL reader | Shared empty/partial/error/access/update status and compact continuation guidance; all-Agent renderer regressions |
| Pi CLI; external OMP CLI | Existing branch reader | Shared empty/partial/error/access/update status and compact continuation guidance; all-Agent renderer regressions |
| WorkBuddy China desktop/CLI; International desktop/CLI | Existing edition-scoped readers | Shared empty/partial/error/access/update status and compact continuation guidance; all-Agent renderer regressions |
| Qoder desktop/CLI | Existing transcript reader | Shared empty/partial/error/access/update status and compact continuation guidance; all-Agent renderer regressions |
| TRAE China IDE/SOLO; International IDE/SOLO | Existing native bridge/log fallback | Shared empty/partial/error/access/update status and compact continuation guidance; all-Agent renderer regressions |
| Kimi CLI/Desktop | Existing main wire reader | Shared empty/partial/error/access/update status and compact continuation guidance; all-Agent renderer regressions |
| Qwen Code CLI | Existing branch reader | Shared empty/partial/error/access/update status and compact continuation guidance; all-Agent renderer regressions |
| ZCode desktop/CLI | Existing native transcript reader | Shared empty/partial/error/access/update status and compact continuation guidance; all-Agent renderer regressions |
| DeepSeek Harness desktop/CLI | Existing native journal reader | Shared empty/partial/error/access/update status and compact continuation guidance; all-Agent renderer regressions |
| T3 Code desktop | Existing projection reader | Shared empty/partial/error/access/update status and compact continuation guidance; all-Agent renderer regressions |
| BosAgent legacy/China/International | Existing OMP reader | Shared empty/partial/error/access/update status and compact continuation guidance; all-Agent renderer regressions |
| GLM historical identity | Gateway metadata only | No native transcript notice entry point |

The full existing all-Agent renderer regressions remain applicable. Native
Windows/Linux verification is unperformed; shared React/CSS alone is not native
acceptance. The change does not alter native continuation support.

## Verification

The new disconnected and account-mismatch regressions failed before the change
and passed after it. The full ExpandedHistory renderer suite passed all 440 tests,
including every Agent identity and recovered Doubao text. TypeScript checking,
renderer build, formatting and diff whitespace checks passed on macOS arm64.
The presentation uses shared React/CSS and existing theme tokens on macOS and
Windows; native Windows GUI acceptance is unverified. CUA discovery was retried
after the change and still timed out with an unavailable browser host, so the
updated native window was not visually accepted. The implementation removes
duplicate empty-body notices, keeps retry in the status panel and retains local
text plus a muted fallback explanation when available.

## Visible local transcript follow-up

The status must distinguish a readable saved task transcript from a failed
full desktop sync. When visible text or image content already exists, show
“Local conversation available” and identify the failed operation as syncing the
full desktop conversation. Keep the connection/account reason secondary and label
the action “Sync full conversation”. Only show unavailable transcript status when
there is no readable text or attachment. Account refresh failures with recovered
desktop data likewise preserve the readable state. This applies to every Doubao
desktop path through the shared renderer, with all four locales; other Agent
readers and statuses remain covered by the inventory above.

Follow-up validation: the readable-local-content regression failed before the
state correction and passed afterward. All 441 ExpandedHistory tests, typecheck,
renderer build, formatting and diff checks passed. Native visual acceptance is
still unverified; the user screenshot confirms the original misleading status.

## All-Agent shared status follow-up

Every native Agent/edition listed above now uses HistoryStatus for unavailable
permissions, read failures with retry, empty transcripts and recovered partial
transcripts. Empty status and continuation guidance are grouped. Partial readable
content uses an available-content title with its specific reason, rather than an
empty or unreadable title. Only one reason is shown when both incomplete status
and native connection details are present. Updated histories use the same panel.
Doubao's native desktop reader keeps its specific retry/sync action inside the
same component. Clean readable histories use a compact continuation note. Shared
React/CSS applies across macOS and Windows; native runtime support is unchanged.

Final shared presentation validation: 335 renderer files / 5,785 tests passed,
including 22-Agent empty, partial and retry states, continuation launch fallback
error semantics and content-aware Doubao notices. Typecheck, build and formatting
passed. All transcript notices now use the shared status component; clean readable
unsupported continuation remains a compact secondary note. Native GUI acceptance
is still blocked by the unavailable CUA host.
