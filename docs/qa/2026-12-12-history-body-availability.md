# Native history body availability audit

Read-only full pagination of granted native history using the same list/detail
functions as the application. Report contains counts and opaque references only;
message bodies and titles are not retained. Baseline: 00589b15 plus in-progress
usage projection changes, macOS arm64. No permission grants were changed.

| Agent | Listed | Empty body | Read errors | Incomplete | Native USD | Native credits | Native tokens | List status |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| codex | 1656 | 5 | 1 | 936 | 0 | 0 | 867 | Partial discovery |
| claude | 42 | 5 | 0 | 5 | 0 | 0 | 16 | Read |
| opencode | 25 | 0 | 0 | 0 | 3 | 0 | 0 | Read |
| grokbuild | 5 | 1 | 0 | 1 | 0 | 0 | 0 | Partial discovery |
| pi | 24 | 0 | 0 | 0 | 0 | 0 | 0 | Read |
| omp | 0 | 0 | 0 | 0 | 0 | 0 | 0 | sessionHistory.denied |
| claude-desktop | 12 | 0 | 0 | 12 | 0 | 0 | 0 | Read |
| gemini | 10 | 0 | 0 | 10 | 0 | 0 | 8 | Read |
| hermes | 5 | 0 | 0 | 5 | 0 | 0 | 0 | Read |
| openclaw | 5 | 0 | 0 | 5 | 0 | 0 | 0 | Read |
| qoder | 2 | 0 | 0 | 2 | 0 | 0 | 0 | Read |
| workbuddy | 12 | 0 | 0 | 12 | 0 | 4 | 12 | Read |
| workbuddy-ai | 0 | 0 | 0 | 0 | 0 | 0 | 0 | Read |
| trae | 13 | 8 | 0 | 13 | 0 | 0 | 0 | Partial discovery |
| trae-intl | 0 | 0 | 0 | 0 | 0 | 0 | 0 | Partial discovery |
| deepseek-harness | 78 | 4 | 0 | 78 | 0 | 0 | 70 | Read |
| doubaowork | 42 | 21 | 0 | 42 | 0 | 0 | 0 | Read |
| kimi | 5 | 0 | 0 | 5 | 0 | 0 | 4 | Read |
| qwen | 8 | 0 | 0 | 8 | 0 | 0 | 7 | Read |
| zcode | 18 | 14 | 0 | 18 | 0 | 0 | 0 | Read |
| t3code | 3 | 0 | 0 | 3 | 0 | 0 | 0 | Read |
| bosagent | 4 | 0 | 0 | 0 | 0 | 0 | 0 | Read |

Native billing counts exclude gateway ledger enrichment in this first body audit.
An empty body is not automatically a parser bug: draft sessions, missing source
history and index-only entries must be distinguished. Incomplete continuation
fidelity is distinct from missing readable text. Classification and repairs are recorded below; native acceptance remains open.

## Diagnosis and repair

The initial 58 empty rows include the failed Codex read; do not add its error
count again. The compressed Codex journal is 140,551,942 bytes on disk and
340,244,456 bytes after decompression. The former 256 MiB decompressed stream
limit rejected the entire transcript. At the user's request both compressed
input and decompressed total-size limits were removed. Streaming remains in
place. The real journal now parses 17,046 records and 4,562 display turns with
no read error. Its native continuation fidelity remains incomplete independently
of file size. Existing per-record validation and decoder window checks remain.

| Agent | Initial empty | Diagnosis / current disposition |
| --- | ---: | --- |
| Codex | 5 | One large compressed transcript repaired and reread; four initialization/event-only journals contain no conversational text. |
| Claude Code | 5 | Four contain configuration/system/last-prompt records only. One contains only local command wrappers, which are intentionally excluded from conversation text. |
| Grok Build | 1 | Initialized session with no readable conversation messages. |
| DeepSeek Harness | 4 | Configuration, command and inbox bookkeeping only; no user/assistant message records. |
| ZCode | 14 | Local task index rows have no matching native CLI session. No legacy `v2/sessions` snapshots, metadata body or search text exist locally. The current stores cannot recover deleted/missing transcripts. No native database writes were made. |
| Doubao Work | 21 | Catalog-only rows require the existing signed-in desktop account history API. All 21 were attempted using existing consent; native endpoint was unavailable. Pending unlocked desktop acceptance. |
| TRAE China | 8 | Log index rows require native history bridge. All eight bridge reads were attempted and returned unavailable. Pending unlocked native runtime acceptance. |

The native fallback audit contains 29 attempts and no readable results; its
passing test means the audit ran, not that these Agents passed acceptance.
`cgWindowNotFound` was reproduced and macOS reported a locked screen. Windows,
TRAE International and absent editions remain unverified on this host.

The audit also records user and assistant counts separately. A user-only session
is not automatically a parser failure: interrupted requests and metadata-only
desktop previews require native comparison. Full inventory counts above are the
baseline, not final all-Agent acceptance.


## Full reread after repair

The second full pagination audit read the same 1,969 listed conversations:
1,912 have readable local content, 57 have no local body, and there are zero
local detail-read errors. Of the 57, 14 contain initialization/command-only
records, 14 ZCode rows have no recoverable local transcript, and 29 require
unavailable native desktop/bridge reads. This is a source audit, not a claim
that all native windows or all assistant replies have been accepted.

## Detail explanations

The user requested repair wherever possible and an explanation in the session
detail when reading is unavailable. Detail responses now carry a small optional
reason key; no raw exceptions, paths, message content or credentials are exposed.
The renderer permits only known localized keys in all four runtime languages.
Tests exercise the shared explanation across every history Agent and preserve
partial text alongside connection failures.

ZCode distinguishes a missing CLI database/session from an empty existing
session. Claude Desktop distinguishes missing linked history, revoked read
permission and a failed linked read while retaining the saved initial prompt.
Both TRAE editions explain native history disconnection and retain any local
log messages. Doubao keeps its account-specific login/connection instructions.
Complete Claude command-only histories explain the absence of conversational
text; unclassified empty histories use a conservative unsaved/unsynchronized
message rather than claiming that the source was deleted.


Final detail-explanation checks on macOS 15.3.1 arm64 (Rust 1.98.1, Node
24.11.0, pnpm 10.12.3): frontend full suite 5,693 passed; history backend
195 passed, 23 ignored; typecheck, renderer build, formatting, Cargo check and
strict Clippy passed. Native GUI checks remain blocked by the locked OS session.
An intermediate ZCode deleted-session count regression was fixed while retaining
the existing unknown-count semantics; the final focused history suite passes.
The full backend rerun is recorded separately from these focused results.


## Unlocked native follow-up

The development app was rebuilt and restarted from this checkout without
replacing an installed application. Native UI confirmed ZCode's missing-source
explanation, visible token/cost cards and normal readable ZCode content.
Doubao was restarted using its existing audit connection; the UI then displayed
account history with user and assistant text. Both TRAE clients were opened.

The native read-only audit queried current bridge inventories rather than the
fixture-disabled test history reader: TRAE China 21/21 and International 10/10
returned visible messages, with no native errors. Doubao 42 conversations:
21 returned readable messages, one returned an empty successful page, and 20
were rejected at the native account identity check. Only outcome categories
were retained. Those 20 belong to another profile/account; VaryAI does not
switch accounts or bypass ownership. The detail now says to switch to the
conversation's original account, separately from a disconnected client.
Shared Rust and SDK regressions preserve denial on account mismatch/switch.

The 1,969-row offline baseline does not include every newly discovered native
TRAE row; do not add the two inventories as if they were disjoint. Native
follow-up supersedes the earlier unavailable-bridge finding, but not absent
source bodies or platform gaps. Windows/Linux live acceptance remains pending.


The final development UI also displayed the new account-mismatch explanation
for a legacy Doubao row, with the duplicate empty-body notice removed. After
acceptance both TRAE editions and Doubao were exited through native UI; the
VaryAI development app and Tideport were retained. Latest focused renderer /
locale / inventory checks: 463 passed; Doubao SDK checks: six passed; account
projection regression passed. Cargo check, strict Clippy and development build
passed after the account-mismatch change. Required full backend verification
retains the explicit Qoder codec and three Qwen profile failures above.
