# Development-build native redaction acceptance

The user requested one real conversation per Agent using the supplied Chinese visibility-check prompt and phone number. This record contains no raw phone, credentials, raw request body or private response payload. Local captures remain under the private temporary test directory and are not repository artifacts.

The listening process was verified at this checkout's `src-tauri/target/debug/bundle/dev/Vary AI.app/Contents/MacOS/varyai`, port 15722. The renderer showed `localhost:3001`. Audit baseline: ID 155. Initial PID 36164 later changed to 54215 during development rebuilds; installed-app results before this baseline are excluded. The frontend and native clients were operated through Computer Use. CLI test calls used the installed native clients, the real configured gateway/provider and separate new sessions. No synthetic HTTP request is counted as a native conversation.

Acceptance requires an actual reply, a new committed masking audit, ownership attributable to that native conversation and a visible redaction count in the development UI. It is a functional smoke test, not an independent packet-level proof that every upstream payload byte was inspected. Restoration can put the original phone back into the visible reply; an echoed original is not proof of a DLP bypass.

| Agent / variant | Real development run | Audit / conversation UI evidence | Result / remaining work |
| --- | --- | --- | --- |
| Qwen Code CLI | Native CLI returned the requested text | Audit 156; new native link; card and detail both showed one redaction and the new prompt/reply | Passed this macOS CLI smoke; CLI exited |
| Pi CLI | Native CLI returned the requested text | Audit 157 and native link; development native card showed one redaction after indexing | Passed this macOS CLI smoke; CLI exited |
| Grok Build CLI | Native CLI returned the requested text | Audit 159 and native link; development native card showed one redaction after indexing | Passed this macOS CLI smoke; CLI exited |
| OpenCode CLI | Native CLI returned text explaining it saw a redaction placeholder | Audit 160 with explicit identity; development native card showed one redaction after indexing | Passed this macOS CLI smoke; CLI exited |
| Kimi Code Desktop | New native desktop session returned a reply | Audit 163 with explicit session; new card/detail showed one redaction and original prompt/reply | Passed desktop smoke; Quit confirmed by Computer Use and later process inspection |
| WorkBuddy China desktop | New native desktop session returned a reply | Audit 164, persisted native link; card/detail showed one redaction and original prompt/reply | Passed desktop smoke; Quit requested, but later WorkBuddy processes remained and window access failed, so full exit is unconfirmed |
| TRAE China desktop | New task received the single supplied prompt and returned a reply | Audits 166/167 linked; new native card showed two findings (findings are not prompt count) | Passed desktop smoke; Quit requested, no TRAE process remained in later inspection |
| TRAE International desktop | New task received the supplied prompt and returned a reply | Audit 165 linked; new native card showed one redaction | Passed desktop smoke; Quit confirmed by Computer Use and process inspection |
| ZCode bundled CLI | Native CLI returned a reply after resolving its packaged provider config | Audit 162 with supplied session; matching new desktop/native card not yet verified | Partial; do not count CLI as desktop acceptance |
| Gemini CLI | Native CLI returned a reply twice | Audits 158/168 committed, no native link; new native card lacks redaction count | Failed attribution acceptance; Gemini-to-Chat/Messages/Responses context normalization fix added, not yet reloaded and retested |
| Claude Code CLI | Default display model and mapped native ID were attempted | Native CLI rejected model or timed out; no new masking audit | Blocked by native model recognition; not passed |
| Claude Desktop Code / Cowork | No successful development conversation | Earlier installed-build setup errors do not establish development acceptance | Pending native configuration and test |
| Codex CLI / Desktop | Development UI showed Codex disconnected | No new native test submitted through Vary | Pending scoped native configuration; do not disrupt ongoing coding sessions |
| Qoder China desktop | Earlier installed-build run passed; development new-task input repeatedly failed to accept content | No new development audit after baseline | Pending; old installed-app success excluded |
| Qoder International / CLI | No corresponding runnable installation located | No real development conversation | Unavailable locally / unverified |
| WorkBuddy International | Not installed in the discovered application locations | No real development conversation | Unavailable locally / unverified |
| DeepSeek Harness desktop | No new accepted desktop run | Earlier headless profile returned a reply using its own provider and had no Vary audit; it is excluded | Pending desktop profile test; headless and desktop configurations differ |
| T3 Code desktop | New developer-run attempt could not be submitted reliably before desktop access failed | Earlier installed-build task had a 502; no new audit | Pending, not passed |
| BosAgent legacy / China / International | Earlier China client was blocked by mandatory-update UI; other editions not found | No new development conversation | Pending update/native availability; earlier historic badges excluded |
| Doubao Work official desktop | Current UI reports its native audit connection active; earlier test was blocked by quota, and another local audit reports protective refusal | No successful requested development prompt/reply plus native badge | Not passed; it uses a native pre-send inspector, not a shared-model picker |
| OpenClaw | Configuration exists, executable not found in searched host locations | No native development submission | Unavailable locally / unverified |
| Hermes | Configuration exists, executable not found in searched host locations | No native development submission | Unavailable locally / unverified |
| oh-my-pi | Executable not found in searched host locations | No native development submission | Unavailable locally / unverified |
| Retired GLM | No active native history adapter | No native client entry | Not applicable to a standalone native-card test |

The latest read-only database check found committed development findings for Qwen, Pi, Gemini, Grok, OpenCode, WorkBuddy, ZCode, Kimi and both TRAE editions. Explicit-ID findings do not require a `security_history_redactions` row. A database finding alone is not a passed UI test.

Gemini's real native request contains a complete standalone `session_context` part and a separate authored-prompt part; its journal stores separate user records. Cross-protocol wire admission recalculates the fingerprint from `messages`/`input`, where the old implementation no longer enabled Gemini context filtering. Correlation now keeps the Agent-specific filter regardless of wire collection. The regression uses the actual IR parser/builder for Chat, Anthropic and Responses. It preserves the body and uses a synthetic phone fixture. `cargo check` passed. Test compilation is blocked by four concurrent arithmetic-overflow errors in native-driver/upstream-guard fixtures that multiply `isize::MAX` by four. This repair has no executed regression or reloaded native acceptance yet.

Computer Use later returned `cgWindowNotFound` repeatedly for both the exact development bundle and native apps. Inventory still listed the processes. This prevented remaining configuration, UI confirmation and verified closure; no OS UI automation fallback or forced app termination was used. Existing test sessions were retained. No full all-Agent, Windows, Linux or installer acceptance is claimed.

## Doubao official restoration source update

The missing reversible native request/reply lane is now implemented for recognized visible text; see [the focused verification report](2026-12-11-doubao-local-restoration.md). Replies are locally buffered before restoration. Final Doubao fixture checks passed (43 tests, 3 live checks ignored), but the running development binary has not loaded this change and computer-use still reports `cgWindowNotFound`. Doubao therefore remains **not accepted** for the requested real development prompt/reply and native card. Windows native execution, persistent remote history and background continuation restoration remain open.

Native restart follow-up: the user authorized closing/reopening the relevant apps. Rebuilt/restarted the development Vary app and reopened Doubao Work; both fresh windows still returned `cgWindowNotFound`, including after resetting the computer-use kernel. The rebuilt development app is now running. Restored the official client's existing loopback inspection launch arguments. No new test message/reply or native badge acceptance occurred; see the Doubao verification report for process evidence.

## Continued native acceptance (2026-12-12)

Latest macOS development tree: base `606c13be` plus current working-tree changes. Native test prompt remains the user-authorized prompt; no plaintext or private capture is included here. Success below requires reply, committed `redact_restore`, native ownership and visible card/detail badge. Earlier pending rows above are superseded only for the exact entry points listed here.

| Agent entry point | Latest evidence | Result / closure |
| --- | --- | --- |
| Gemini CLI | Audit 185; actual reply and card/detail showed one redaction | Passed; CLI exited |
| Claude Code CLI | Audit 184; actual reply and card/detail showed one redaction | Passed; CLI exited |
| Claude Desktop Code | Audit 192; native reply and corresponding Desktop card/detail showed one redaction | Passed; normal Quit, process absent |
| Qoder China desktop | Audit 187; native reply and card/detail showed one redaction | Passed; normal Quit, process absent |
| ZCode desktop | Audit 196; native reply and desktop-indexed card/detail showed one redaction | Passed; normal Quit, process absent |
| ZCode bundled CLI | Audit 186; reply but standalone CLI run absent from desktop tasks index | Partial; desktop pass does not prove standalone CLI indexing |
| T3 Code desktop | Audit 189; native strong Codex thread reference matches audit session; card/detail showed one redaction after fix | Passed; normal Quit, closure checked separately |
| BosAgent China desktop | Audit 191; actual reply, native card/detail showed one redaction | Passed; normal Quit, process absent |
| DeepSeek Harness desktop | Audit 200 main turn matched native journal; card/detail showed one redaction | Passed; normal Quit, process absent |
| Codex CLI | Audits 199/201; isolated and native-directory CLI returned replies; native-directory card/detail showed one redaction | Passed; CLI exited; temporary connection restored using Vary disconnect/recovery |
| Doubao Work desktop | Audit 202; full input/assistant quotation restored after Vary/client restart; earlier persisted input still restored more than 30 minutes later | Passed persistent-history smoke; normal Quit |
| Claude Desktop Cowork / New task | Native local-agent outputs session, reply, committed audit and card/detail one-redaction badge | Passed after separate native test; normal Quit |
| Codex Desktop | CLI passed; independent desktop app unavailable in discovered installed applications | Unavailable locally / unverified |
| WorkBuddy International, Qoder International/CLI, OpenClaw, Hermes, OMP | No runnable entry in discovered apps/PATH locations | Unavailable locally / unverified; configured state is not an installation |
| BosAgent legacy / International | Only China desktop located and tested | Unavailable locally / unverified |
| Other desktop/CLI variants of previously passed Agents | No additional native conversations in those variants | Remain unverified; previous pass applies only to its named entry |
| Windows/Linux native variants | This host is macOS arm64 | Not executed |

T3's missing badge was caused by application thread IDs differing from the provider's native thread ID. The adapter reads only a unique native `codex` reference with `strong` identity from the owned thread's native table; foreign/ambiguous mappings are rejected. It preserves audit counting by distinct finding ID.

Harness appends a new runtime-context user message after the authored prompt. Existing logic recognized only reminder/clock notices and fingerprinted the runtime snapshot. The regression failed before adding exact runtime-snapshot prefix/field recognition and passed after the fix. The native main-turn finding is now linked. Title generation is a separate auxiliary request, retained as a separate audit rather than guessed onto the conversation.

Codex initially failed with expired native login, then stale routing identity and obsolete model aliases. An isolated home demonstrated the auth error without modifying the active login. Reconnecting via Vary and using the currently published native model restored real forwarding. The test connection was disconnected with Vary's recovery flow afterward, restoring the original model/configuration. No log-out or login credential change was performed.

Temporary Harness loopback capture rewrote only the local gateway URL and forwarded to the same configured development gateway. The original profile bytes were restored and the temporary servers stopped. Captures remain private temporary files; only shapes and classifications were used for diagnosis.
