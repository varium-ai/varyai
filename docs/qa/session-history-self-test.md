# Conversation History: local acceptance

**Candidate:** working tree on `codex/fix-history-review` over `7ae4f7c8`. Run `pnpm dev` from this checkout to test the current changes. The Conversation History entry is above Statistics in the sidebar.

On macOS, `scripts/test-session-opencode.py` verified four follow-ups using the installed OpenCode 1.19.5 CLI. Both Codex and Claude Code sources worked with a fresh profile and with a configured model containing spaces and a middle dot. Each follow-up required information present only in the imported transcript. The renderer tests cover delayed clipboard writes and retry. Pasting from the desktop app and repeating the OpenCode checks on Windows still need manual acceptance.

A read-only macOS check on this candidate consumed an active Codex rollout larger than 160 MiB through its captured EOF and verified its native projection cursor. The selected conversation was never published to a target Agent during that check. On disposable fixtures, the reader returned messages from before compaction and after an interrupted turn. Partial publication required consent for the selected revision.

For an active conversation, open the fourth item, then let the source CLI append another message before confirming. Both **Convert and copy command** and the terminal action carry the history from the loaded detail. Repeating either action for that selection reuses the same copy. Refresh the details to include the newer message. Editing a reviewed message or changing the destination folder invalidates the earlier confirmation.

## Check local history access

Open **All Agents** beneath **All projects** in the project pane. Verify that each option has its Agent logo and that the list is sorted by display name. Every Agent recognized in Tools/Agent should appear even without a local session directory or gateway traffic. In particular, configuration-backed Hermes and OpenClaw remain selectable when their CLI is absent from PATH. Standalone Codex CLI and oh-my-pi remain selectable through the additional executable probe. An Agent with neither Tools/Agent recognition nor a history executable should be absent even with leftover history or gateway observations. Selecting an Agent must not bypass its local reading grant. Choose an installed Agent. The closed dropdown displays the selected name and logo. Switch back to **All Agents** to clear the filter. Narrow the window with a long project name selected. The count and its unit should stay together, the project name should truncate if necessary, and both list actions should remain visible.

On a fresh device, opening Conversation History enables reading of supported local stores. In **Local read permissions**, turn off one readable Agent, pause the global switch, then enable it again. While paused, only gateway observations should appear. The individual Agent should stay off after resuming or restarting. **Restore all defaults** enables discovery again for every supported store. Turning off reading preserves original files. Older permission files listed only enabled homes, so the migration retains those homes and keeps every unlisted Agent off. GLM should be absent. Doubao Work can also read local agent-mode task journals. Enable its switch and compare the latest run of a local task with the list and detail views. Check that a task without a saved assistant reply shows only its recorded user turns.

For Claude Desktop, open **Local read permissions** and check the profile paths. An existing grant for just one profile must be renewed when the other profile is added. Verify a Code card opens its matching CLI transcript with Claude Code access enabled. Switch Claude Code access off and verify the Desktop card stays visible with only its own local information. For Cowork, verify that an embedded transcript takes precedence over its matching index and that an index-only card can show the initial user message.

Gemini CLI on macOS and Windows can use both JSON snapshots and append-only JSONL journals under the project chats directory. Select a session with edited or rewound messages and compare its visible conversation with Gemini's own view.

## Verify the model and cost on history cards

1. Open Conversation History and refresh a Codex CLI or Claude Code session with at least one assistant response. The card shows the Agent and an identifiable model on the second line. Hover over a truncated label to read it in full.
2. Send two priced requests in the same routed session. After usage has been recorded, refresh and compare the card with those requests in Usage. The amount is an estimate in USD. A native row and its matching gateway observation represent one session.
3. Check a session with no price and one with a small positive amount. The first shows an em dash with the localized unknown-cost tooltip. The second retains sub-cent precision. A verified zero price is displayed as a monetary zero.
4. With native access disabled, a recent identified gateway session can still show its recorded model and cost. A restored metadata-only receipt after restart has neither field. An account subscription or free allowance cannot be inferred from a zero or missing price.

## Test the Conversation History toolbar

1. Quit the running desktop app, run `pnpm dev` from this checkout, and open **Conversation History**. Under **Read permissions**, enable the native home of the Agent you want to test. Open a disposable project's Codex or Claude Code conversation. Check the top toolbar for project counts, search, **Trash** and **Read permissions**.
2. Use **Refresh** next to **Clean up** after adding a CLI message. The list and the open transcript update together. In the conversation list header choose **Clean up**, then check an entry. Starting cleanup from **All projects** keeps sessions from all visible projects in scope. Starting from one project keeps that project selected. Select rows, click **Clear selection**, and verify that the selection count returns to zero and the bin count stays the same. **Select <2 turns** selects eligible displayed conversations with a confirmed count of zero or one user submission. Compare a single question and reply with a conversation containing one follow-up. Only the first should be checked. Assistant replies and tools add no turns. Index-only and gateway-only entries count as zero. A transcript that cannot be read or counted stays unchecked. Let the native session sit idle for at least one minute. Click **Move to trash**, confirm the selection and check the list, project counts and bin count.
3. Open **Trash** and choose **Restore to project**. Return to the project and reopen the conversation. Resume the original session in its Agent and send a follow-up that needs the first turn. Check that the session ID and project match. Move a disposable session back to trash and confirm **Delete forever**. Check the native history again and verify a neighboring session still opens. Trashed sessions stay recoverable until explicitly deleted.
4. From a conversation's detail header, use the overflow menu to move one entry to trash and confirm. Open **Sanitized export** to copy or save Markdown. Gateway-only observations provide metadata and can have their own recoverable list entry.
5. In disposable WorkBuddy China and WorkBuddy AI profiles, try to move a recently updated session to trash from the cleanup toolbar and from the conversation menu. The confirmation shows progress and keeps the activity message visible if the move is refused. Wait at least one minute after the last write to the transcript or its session artifacts, then select **Retry** in the confirmation. A successful move closes the confirmation and updates the list and trash count.

## Test the export dialog

1. Open **Sanitized export** on a disposable conversation with a question, an answer and a completed shell call. **Questions and answers only** starts selected and carries the sharing recommendation. Copy the Markdown and check that it contains the question and answer.
2. Select **Full record with thinking steps and tool output**. Check that the preview updates for this selection. Copy again and check for the tool call, its supported text output and a step marker if the source recorded thinking.
3. To exercise the count, use synthetic data that matches an enabled redaction rule. Put one match in the question and another only in tool output. The full record should count both matches. Choose **Save as .md file** and compare its content with the clipboard for the same selection.

## Check the macOS Terminal window count

In a Codex or Claude Code conversation, choose **Continue chat**, select **Terminal**, and click the first menu item once. With Terminal initially quit, expect one new window running the selected session in its project directory. Repeat with Terminal running with all windows closed, then with an existing shell window open. Each click should open one command window and leave any existing shell untouched.

## Test handoff with an Agent filter

Filter to **Codex**, select a complete local conversation and choose the fourth continuation method. The confirmation should name Claude Code CLI and the terminal chosen in the first row. Go back once and verify that the other methods reappear. Confirm the terminal action and check that Claude Code CLI can recall an earlier turn. Repeat with the **Claude Code** filter and confirm that Codex CLI opens in the selected terminal. For an incomplete source, check that the fourth item explains why conversion is unavailable.

In both themes, enabled menu actions use blue text. In the transcript, check for blue progress text, green confirmation after copying or opening, amber manual instructions and red launch errors. A fallback command remains selectable in the regular text color.

On macOS, a Chromium fixture confirmed the selected terminal and target CLI in both directions. In isolated native homes, the installed Codex and Claude Code CLIs each resumed a converted session and returned the earlier fixture fact on the next turn using a loopback provider.

## Test six-way continuation and read-only sources

1. Give read access to each disposable source store, including any custom OpenCode database. Create a conversation in each of the six CLIs and refresh. Open its native row, check the project, and check the fourth item for the other installed destinations.
2. In a conversation created in Pi, add a new fact and a completed shell call. Continue it in Claude Code, ask for the fact, then refresh and continue the new Claude conversation in Grok Build. Check the recorded output and that the probe ran once. Repeat from OpenCode and oh-my-pi with different facts. Repeating the same conversion before editing the source should reuse the target copy.
3. Select any local or gateway-only session outside the six. Browse its available transcript or metadata. The detail header has no continuation action. Check the per-record recycle capability in the detail menu and in batch cleanup. Restore a disposable eligible record and verify that its source and project are correct.
4. With isolated CLI homes, run `python3 scripts/test-session-history.py --all-targets` to exercise the source and destination matrix. Install OpenCode for all thirty paths. Each source needs its own grant after conversion.

The macOS matrix exercised all thirty directions. For the twenty newly added directions it checked native readback, earlier text and completed shell output, repeat-copy identity, and grant revocation. For each of the four new sources, both the installed Codex and Claude Code CLIs also answered the follow-up through a loopback provider without replaying the old command. Pi uses the oh-my-pi session writer for that destination. OpenCode 2.x and its legacy directory layout used synthetic fixtures. Native Windows and Linux acceptance remains open.

Only a source with a known native store can offer a local read grant. The [per-Agent ledger](agent-feature-coverage.md) identifies metadata-only sources. A Pi configuration that locates its session directory relative to the launching project cannot identify a global directory to grant. Source discovery supports absolute configured session directories and Pi's normal project tree.

Final local checks on the working tree over `2159490c` used macOS 26.6.2 arm64, Node 22.12.0, pnpm 10.12.3 and Cargo 1.98.1. Typecheck, renderer build, formatting, Cargo check and strict Clippy passed. Vitest passed 5,177 tests and full Cargo testing passed 8,328 with 31 ignored. The helper suites and production dependency audit passed. The isolated native smoke ran separately. Windows, Linux and live-provider acceptance remain open.

## Additional continuation destinations

1. Open a complete, locally granted Codex or Claude Code conversation with a user message. In the fourth menu item, inspect the destination selector. The sibling CLI appears first when available, followed by OpenCode, Grok Build, Pi and oh-my-pi in that order. A single available target is named directly.
2. Select a destination and inspect its store in the confirmation. Cancel and verify that there is no new session. Confirm a copy and run the displayed command in the original project. Verify the original user prompt, reply and completed shell output before sending a new message.
3. Try a target with an existing store and no CLI. The copy action remains available and the terminal launch is hidden. OpenCode requires an executable for both actions because its importer creates the destination.
4. Run `python3 scripts/test-session-history.py --all-targets` for isolated source creation, conversion, copy reuse and original-file checks. OpenCode requires an installed CLI. Directory fixtures cover the other destinations even on hosts without their CLI. Check real CLI readability separately.

Run `python3 scripts/test-session-opencode.py` on macOS with OpenCode 1.x for its import, export and next-message acceptance. OpenCode 1.19.5 passed for both source CLIs with a fresh profile and a configured external database. OpenCode 2.x has synthetic format coverage.

The macOS adapter tests used Pi 1.7.0, oh-my-pi 19.3.0 and Grok Build 1.0.88. Each exported copies from both source formats and completed a follow-up against a loopback provider with the carried text, image and native shell call/result. Pi 1.7.0 and oh-my-pi 19.4.1 also restored the earlier user prompt and tool output through their native resume commands in RPC mode. Windows and Linux runtime tests remain open.

On the working tree over `2159490c`, macOS 26.6.2 arm64, Node 22.12.0, pnpm 10.12.3 and Cargo 1.98.1 passed the renderer type, format and build checks, 5,134 Vitest cases, Rust formatting, Cargo check and strict Clippy. The full Cargo run passed 8,293 tests with 27 ignored. An earlier run failed the M2 chat history restoration test once. Its isolated rerun and both final Rust suites passed. CI helpers and the production dependency audit passed locally. Chromium exercised the continuation and export controls in light and dark themes. The system save dialog still needs a manual check.

## Native shell history verification on 2026-12-03

The loopback smoke on macOS 26.6.2 ran a counted shell probe in Codex CLI 0.173.0 and Claude Code 2.1.323. After each conversion, the target CLI’s next request contained the matching native call ID and the probe’s recorded output. Both targets returned the fixture value and both counters remained at one. The Claude source exercised Bash to Codex exec_command; the Codex source exercised exec_command to Claude Bash. The harness uses disposable homes and a project directory with a space in its name. Native Windows and Linux runs remain unverified.

## Cross-Agent carry verification on 2026-12-02

On the macOS working tree over `b7681948`, the Chromium fixture dispatched the selected Warp terminal only after choosing the conversion-and-open action. The nine focused renderer cases cover both directions, both conversion actions, cancellation and the copy-only path without a detected terminal. The full renderer run passed 5,118 tests. The isolated native harness verified that repeated conversions reused the target ID, preserved the source bytes, and allowed each real target CLI to return the expected earlier fixture text. See the [Magpie comparison](../research/magpie-session-sources.md#claude-code-and-codex-handoff) for the tool-history representation.

## Five-item menu verification on 2026-12-02

On macOS 26.6.2 arm64, a Chromium fixture exercised the rendered menu with synthetic session data. Hit-testing the terminal dropdown reached the native select. Changing its value to Warp left the menu open, and clicking the lower edge of the card dispatched one action for Warp. The fifth item had no control. Renderer regressions also exercised both handoff directions, cancellation, direct command copy, and original-client routing. The installed Codex desktop bundle registers the Codex URL scheme and contains the thread route. Opening an actual user's desktop thread, and native Windows and Linux launches, remain unverified.

## Warp terminal verification on 2026-12-02

On the working tree over `b7681948`, macOS 26.6.2 arm64 detected the installed stable Warp desktop app. The opt-in test opened two real Warp tabs using disposable CLI fixtures. Each received the original project directory (including an apostrophe and literal template braces), the selected Agent home, its resume argument and the requested session ID. The separate loopback smoke test resumed both cross-Agent copies with the real CLIs and verified the earlier turn. Windows and Linux GUI launches are pending native acceptance.

For manual acceptance, use **Continue chat** in the header, choose **Warp**, then click the first menu item in a Codex or Claude Code conversation. The selected terminal opens on the button click. If Warp cannot start the command, use the checked command shown in the panel. To repeat the Warp smoke test on a machine with Warp installed, run `cargo test --lib --manifest-path src-tauri/Cargo.toml installed_warp_runs_checked_session_command -- --ignored`.

## Installed terminal picker verification on 2026-12-02

The terminal picker candidate was checked on the working tree over `b7681948` on macOS 26.6.2 arm64. Host lookup found Terminal.app among the supported launchers. The renderer regressions cover selecting before launching, passing the selected terminal for both native Agents, the manual command after launch failure and copy with no installed terminal. The isolated native CLI harness passed in both directions. A real Terminal window and Windows and Linux launchers still require native GUI acceptance.

Typecheck, renderer build, formatting, Cargo check and strict Clippy passed. The final runs passed 5,115 Vitest tests and 8,240 Cargo tests with 22 ignored. The new macOS preview passed ad-hoc signature verification and includes the checked session UI and locale assets.

## Resume panel verification on 2026-12-02

The working tree over `b7681948` includes the resume panel and pending history title changes. On macOS 26.6.2 arm64, Safari displayed all five cards with synthetic data. In that earlier build both entry points opened the panel, Escape returned focus, and cancelling the cross-Agent dialog returned to the original conversation. The isolated native harness verified both CLI directions with Codex 0.171.0 and Claude Code 2.1.323. Native terminal window launch and Windows GUI acceptance remain pending.

Node 22.12.0, pnpm 10.12.3 and Cargo 1.98.1 were used for the final checks. Typecheck, renderer build, frontend formatting, Rust formatting, Cargo check and strict Clippy passed. Vitest passed 5,114 tests on the final retry. The preceding run reported a late Radix focus event in ConnectionPresetPicker, which also passed on an isolated retry. The library suite passed 8,073 tests. Full Cargo testing passed 8,240 with 22 ignored. The native session smoke ran separately. The CI helper suites and production dependency audit passed. The local app bundle passed ad-hoc signature verification and contains the final renderer assets. Remote CI has not run for these working-tree changes.

## Try it on macOS

1. Save current work and quit any running Vary AI instance normally. The test bundle has the same single-instance identity and uses the same device settings. Do not run both at once or replace the installed app. For the terminal picker candidate, open `src-tauri/target/debug/bundle/macos/Vary AI History Cleanup Preview.app` from this checkout. The embedded renderer needs no dev server.
2. Use a disposable project and accounts suitable for sending the test text to both Agents. With Vary routing off and a working direct provider, start a **new local Claude Code** conversation. Tell it a made-up code, then have one unrelated exchange. Exit the CLI so its transcript is flushed.
3. Open **Conversation History** and use **Local read permissions** in the top toolbar to grant the displayed Claude Code home. The project directory, session list and detail pane stay in place with no grants. Once authorized, the first matching session is selected. Choose a project and expand earlier turns to check the first message. Choose the third item in **Continue chat** to copy the original resume command. Verify that the target session count stays the same.
4. Open **Continue chat** in the header. Check that the transcript has no footer command bar. The menu lists four actions. Change the terminal in the first row: the menu should stay open. Click the row to run the checked command in that terminal. In the second row, open an indexed thread in the default Codex Desktop profile when a registered handler is available, or resume in the original Agent CLI using the preferred available terminal. The third row copies the command, including the original project and ID. Click the fourth row and dismiss the menu once with Escape. Reopen it and choose **Convert and copy command**. Then choose **Convert and open in selected terminal** for the same source and verify that both actions use the same new Codex session ID. Only the copy action is available when no terminal is detected. Ask “What code did I give you earlier?” without repeating the code. Expect the original code and a new target session ID. Gateway-only rows have no continuation menu.
5. Repeat in the opposite direction from a **new Codex CLI conversation**. Grant its local home separately. Confirm that only the new copy changes when you continue it. To browse a newly created copy, enable the target read permission and refresh. Revoke a grant: its native list/detail should disappear. Open the permissions button to grant again.
6. With a supported routed request, refresh history. Eligible recent gateway observations identify a matching native row, or show metadata without a transcript. Gateway rows have no resume/copy action. An unbadged local conversation does **not** prove it never used a route.

Use the CLI paths and homes shown in the command. A missing target CLI, ambiguous installation, missing project, changed source or unsupported history should produce an explanation instead of a silent conversion. For **Convert and copy command**, paste into a plain-text editor and check the target Agent and new session ID. A clipboard failure leaves the target command and a button to retry the copy without another conversion. On Windows use PowerShell for copied commands. Return to the installed app by quitting the candidate and reopening the installed app. No rollback step should delete a native session.

Rename a native conversation and refresh: the list and detail should show its name when the native metadata is available. For Claude Code, send a single period and then a descriptive question. Refresh after the CLI writes the second prompt. With no custom name, generated title or summary, the saved descriptive prompt labels the conversation. A punctuation-only placeholder falls back to **Untitled conversation**. For a routed conversation, make one new request after restarting Vary, then refresh. The card shows the connected upstream model if observed, and a long name fits inside the card. The resume command still uses the real UUID. In addition to the 48 KiB head sample, large Claude files get a 48 KiB tail sample for title records. Codex looks up listed IDs in the local state database and samples the last 256 KiB of the local session name index once per page.

## Reproduce without an account

With Rust, Python 3, Codex CLI, Claude Code and `zstd` available on PATH, run from the repository root:

```sh
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 python3 scripts/test-session-history.py
```

The harness creates a temporary project and two fresh Agent homes, starts a loopback provider on an ephemeral port, and lets both installed CLIs write a source transcript. It calls the actual discovery, detail and copy services, checks byte-for-byte source preservation, repeat-copy identity and revoke behavior. Each **target CLI** then resumes the copy and sends the next turn. The mock replies with the synthetic code only if its request contains both the original fact and the follow-up. This proves native readback and request content, not a live model's reasoning, GUI interaction or a remote provider integration.

## Coverage and limits

- macOS arm64: native CLI smoke exercised both directions with Codex **0.171.0** and Claude Code **2.1.323**, with Vary routing off. The Codex source used native paginated history. Desktop-origin and desktop-visible threads, Windows CLI/terminal, Linux and WSL2 have **not** passed native acceptance here. A Codex CLI success is not desktop acceptance. Other Agents retain their status in the [coverage matrix](agent-feature-coverage.md).
- Browse reads active and archived Codex rollouts and top-level Claude project JSONL. Recognized local text history can be stored plain or compressed as Zstandard (`.zst` or `.zstd`) or gzip (`.gz`). Vary AI decodes file records in memory and prefers the original file when both copies exist. Directory traversal is confined to the authorized home. List pages sample up to 48 KiB per file; filters apply to loaded rows. The detail view returns 40 messages per page. Selected Codex, Claude Code, Pi, oh-my-pi and Grok Build journals are streamed through the end of the file. OpenCode reads its native messages and parts record by record. Interrupted Codex turns retain their written messages; a context-compaction checkpoint does not duplicate or erase earlier turns. A complete paginated Codex file starts at ordinal zero and matches its native projection cursor in both count and bytes. If only part of an identified conversation is readable, open the fourth item, choose a target, then explicitly accept a partial copy or go back. Changing the source or target requires a new confirmation. Ambiguous identities and unavailable projects cannot be published.
- Supported pasted images travel with the copy; remote references are not fetched. Completed shell calls and their recorded output are written as native Bash or exec_command history. Unmatched, ambiguous and nonportable tools are retained as text. Tool output is capped at 64 KiB before a truncation marker. Login files, vendor reasoning and system-role instructions are not copied. **Secrets pasted into a message or present in tool output may travel with that text.** Only confirm when the target provider may receive it. A changed Codex provider blocks original-ID resume when ownership cannot be matched; the app does not migrate it.
- Routing badges use **recent in-memory native-ID observations** from the Vary gateway. They do not backfill historical usage logs, reconstruct text or count imported usage. Metadata may disappear after restart or eviction. The session IDs are not compared by title, prompt or cwd.
- WSL carry and handoffs outside the six continuation Agents remain outside this candidate. Never use an untrusted project or transcript for a first real-provider test.

## Kimi Code cleanup and Agent switching

1. Select Kimi Code in Conversation History. Enter cleanup, check one disposable session, then switch to Doubao Work. Verify that selection mode closes, the checkboxes disappear and the original session stays in place. Switch back to Kimi Code and enter cleanup again. The selection should be empty. Repeat while the short-session scan is pending.
2. Move an idle Kimi test session to the recycle bin. Check its ID in the Kimi CLI with `kimi session list --all --json` (active sessions) and `kimi session list --all --archived --json` (includes archived sessions). The ID should appear only in the second listing.
3. Restore it in VaryAI. In its original project, run `kimi -S <session-id>` and ask about an earlier turn. The original transcript and the follow-up should belong to the same ID.
4. Exit the CLI, let the test session become idle, move it again, then permanently delete it from the recycle bin. Verify that the ID disappears from both Kimi lists and that sibling sessions remain available.


## TRAE short conversation selection verification on 2026-12-10

The reported recording showed both TRAE editions with one-round transcripts remaining unchecked after **Clean up → Select <2 turns**. The shared cleanup eligibility now includes both editions in Vary's recycle flow. A granted-path regression also reproduced a log-indexed empty native session losing its confirmed zero count during fallback. The native adapter now retains a successfully read complete transcript, including an empty one.

On the arm64 macOS working tree based on `d0c7f04a`, synthetic disposable-home tests cover both editions through list, detail, short selection, recycle and restore. They cover confirmed zero, one and two user submissions, incomplete history, malformed payloads, unavailable native reads, wrong-edition references and disabled grants. A mixed-Agent renderer regression checks both editions in **All Agents**. The shared history suite passed 149 tests with 17 opt-in tests ignored. The frontend suite passed 5,266 tests and the TRAE bridge suite passed 94 tests.

A separate read-only check through the existing domestic native bridge sampled six installed-client sessions. Detail counts identified five short sessions and cleanup selected the same five. The international bridge had no readable inventory during this check. Native desktop UI acceptance for both editions and Windows execution remain pending.

For desktop acceptance, open disposable zero-, one- and two-round conversations in each edition. Grant its local history scope, enter **Clean up** and choose **Select <2 turns**, first with its Agent filter and then with **All Agents**. Verify the zero- and one-round rows are checked and the two-round row stays unchecked. Repeat with the native bridge unavailable and confirm that log-only incomplete records stay unchecked. Recycle and restore a disposable selected row and reopen it in Vary.

## Doubao desktop transcript

With the consented desktop connection and local reading enabled, select a conversation in the signed-in account. Confirm that text loads automatically, without a CLI prompt or resume-command button. Load earlier messages and compare chronological order against the official client. A partial page must not report an exact total. Close the desktop client and retry: keep available local task text and explain that a desktop connection is needed. An account from another local profile must not return text; switching account during a request, revoking local reading or connection consent, and recycling the selected conversation must invalidate the response. Test macOS and Windows independently. No native Windows acceptance has been recorded.


## Windows npm OpenCode continuation launcher (2026-12-11)

The reported Windows recording shows both the terminal and copy-command handoff actions failing with `sessionHistory.incomplete`. The npm `opencode-ai` 1.19.5 and 1.19.6 package manifests now declare `bin/opencode.exe`; their postinstall installs a native binary at that path. The previous Windows importer only accepted the legacy `bin/opencode` Node entry behind `opencode.cmd`, deterministically returning the same incomplete-history error for the new package layout. The recording does not identify the installed package version, so native reproduction on the reported machine remains open.

The importer now runs the installed package's native entry first, falling back to the legacy entry with Node. Both global npm and local `node_modules/.bin` layouts use the same resolution. Every import argument remains a separate process argument, and Windows creation flags and the private import environment remain at the process boundary. Missing or unsupported launchers use a dedicated localized error rather than an incomplete-history message. Existing source parsing, partial-copy confirmation, target ID reuse, database guards and import receipts are unchanged.

Regression fixtures cover native entries without Node, native precedence over a leftover legacy entry, both npm layouts, legacy Node resolution, unsupported wrappers and missing entries. The shared renderer error allowlist has a regression fixture for the new error. Per the user's instruction, these tests were not executed.

Verification on the working tree over `438755c0`, macOS arm64, Rust 1.98.1: `pnpm typecheck` passed; Prettier checks for the changed renderer/locales/tests, direct Rust formatting for the changed importer, and scoped `git diff --check` passed. The exact Windows launcher helper and its three regression functions compiled with `rustc --test --emit=metadata -D warnings` using the existing tempfile dependency; this only checks compilation and does not execute tests. Whole-workspace `cargo check --tests` was blocked by concurrent changes calling private `trash::files::parent` and `exists` from `history/sources/opencode.rs` (E0603). Whole-workspace Rust formatting also reported concurrent changes outside this fix. No unrelated changes were altered to bypass either result. Windows native import/resume, full-suite acceptance and remote CI remain unverified.

For Windows acceptance, use a disposable history home and a current npm OpenCode installation. Continue one complete Claude Code conversation into OpenCode using each action, verify the copy is reused, then confirm the imported earlier turn in the CLI. Repeat with an older Node entry and a native standalone executable. Keep the original source unchanged. Do not treat the macOS fixture compilation as Windows native acceptance.


## Cleanup capability and mixed-selection acceptance (2026-12-11)

Enter cleanup mode in a mixed Agent/project list. Each row must identify native file recycling, native archival, Vary-only hiding or unsupported native deletion. Unsupported rows stay disabled with an explanation; the batch notice states how many will be skipped. Select both native and Vary-only rows and confirm that the dialog gives the Vary-only count and explains that native Agent history remains. Gateway-only selections must also show their limited scope before confirmation. Cancel must perform no mutation.

Test OpenCode legacy JSON separately from SQLite v1/v2: legacy session/message/part/diff artifacts recycle and restore together; SQLite currently remains Vary-only. Test Hermes file-only history without `state.db` separately from combined/database-backed history. The former recycles files, while the latter explicitly remains Vary-only. Existing Vary-only trash receipts retain their original scope after an upgrade. Mixed **Empty trash** must explain which records only clear VaryAI metadata, and those rows use **Clear VaryAI record**.

Use disposable profiles, sessions and neighboring control records. Verify native active/archived/search/resume views and persistence after an authorized refresh/restart on macOS and Windows separately. No native deletion acceptance is recorded by the synthetic tests. See [the audit and implementation report](2026-12-11-native-conversation-deletion-audit.md) for the full Agent matrix and remaining adapters.


## Copy selected transcript text from the context menu (2026-12-11)

Select part of a user message or assistant reply, including a multiline paragraph, inline code, link or search highlight. Right-click within that selection and choose **Copy selected text**. Confirm the success check appears only after the clipboard write succeeds, then paste into a text editor and compare the exact selected characters and line breaks. Repeat on expanded tool output, source metadata and the legacy message viewer. Verify Cmd+C/Ctrl+C still works.

Right-click without a selection, on a different message or with a selection outside the viewer must not expose an old copy action. Escape and clicking outside dismiss the popover. Open it near the bottom/right edge and check it stays visible. A copy failure must show a localized error without success feedback or private native error details. Switching the selected conversation must close its old menu. Native acceptance is pending on both macOS and Windows; static checks and renderer build passed, and regression execution was skipped per user instruction.


## WorkBuddy native deletion lifecycle (2026-12-11)

Test China and International independently on macOS and Windows, using disposable profiles with the same synthetic session ID in each edition. Restart the selected edition through Tools / Agents if its native connection is unavailable. Repeat with model-control enabled and disabled: both launches must retain native history connectivity. The existing launch confirmation remains responsible for restarting a running client. No deletion action should restart a client automatically.

Move an idle owned local conversation to trash. Verify native archival, native list notification, retained transcript, and an untouched sibling conversation. Restore and continue with the same native identity. Move again and permanently delete; verify the high-level native delete API reports completion, the session is absent from local native lookup and the persistent row is absent or has the native deleted marker. A cloud mirror failure must report failure rather than success. Retry a failed operation without losing the receipt. Account switch, different profile/edition, mismatched browser PID, absent debugger, cancellation and native malformed errors must not claim success.

Old file-only WorkBuddy trash entries must show disabled permanent deletion with the restore-first migration explanation. Restore them first; the next move should produce a native archive receipt. Already purged entries are not automatically deleted again. Native `deleted_at=-1` records remain visible; nonnegative markers are excluded. Shared gateway-only records remain separately labeled. Native Windows and International runtime acceptance have not been recorded.


## Qwen preview direct project journals (2026-12-11)

Use a disposable granted Qwen home containing both `projects/<project>/chats/<old>.jsonl` parts-based history and `projects/<project>/<new>.jsonl` content-based history. Refresh the native Qwen filter and verify both rows. For the new layout, check the prompt-derived title, project, native model, prompt count and assistant usage. Verify metadata headers before the first user message do not hide the row; explicit active-leaf markers select the displayed branch; internal attachment and thinking text is excluded. A foreign sessionId must not be read as the selected file. Check with Windows-style native project metadata separately on Windows. This change does not add continuation eligibility or native deletion support. Native UI acceptance remains pending.

## ZCode local cleanup acceptance (2026-12-17)

On macOS and Windows, use disposable task-index and companion transcript stores.
Grant history access, recycle one conversation, restore it, recycle it again and
choose **Clear VaryAI record**. Verify the selected row remains hidden in VaryAI,
the bin is empty, a neighbor remains visible, and both native stores are unchanged.
No ZCode process or desktop window should be required. Repeat with a legacy archive
receipt and interrupted purge, missing/corrupt manifest, and missing native index.
Restore changes VaryAI visibility only; an older native archive flag remains set.
Disabled access and invalid references must fail without changing native data.
Verify single and mixed bulk confirmations in all four runtime languages; ZCode
must count as local cleanup, never as a native permanent-deletion target.
Synthetic coverage does not establish native platform acceptance.
