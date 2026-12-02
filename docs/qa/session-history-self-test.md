# Conversation History: local acceptance

**Candidate:** `codex/session-history`, based on `b7681948`. This is a local test build, not an installer or a release. The sidebar adds one Conversation History entry before Statistics. The original sidebar, including its footer, stays in place.

## Test the Conversation History toolbar

1. Quit the running desktop app, run `pnpm dev` from this checkout, and open **Conversation History**. Under **Read permissions**, enable the native home of the Agent you want to test. Open a disposable project's Codex or Claude Code conversation. Check the top toolbar for project counts, search, **Trash** and **Read permissions**.
2. Use **Refresh** next to **Clean up** after adding a CLI message. The list and the open transcript update together. In the conversation list header choose **Clean up**, then check an entry. The scope above the list names one project. **Select <2 turns** selects eligible short chats among the currently displayed rows. Click **Move to trash** and check the list, project counts and bin count.
3. Open **Trash** and choose **Restore to project**. Return to the project and reopen the conversation. The index permits restoration for seven days. Clearing expired entries removes recovery metadata and keeps the conversations hidden in Vary. The Agent transcript, its database, project files and settings remain on disk.
4. From a conversation's detail header, use the overflow menu to move one entry directly to trash. Open **Redacted export** to copy or save Markdown. Gateway-only observations have no local transcript to export or delete.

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
3. Open **Conversation History** and use **Local read permissions** in the top toolbar to grant the displayed Claude Code home. The project directory, session list and detail pane stay in place with no grants. Once authorized, the first matching session is selected. Choose a project and expand earlier turns to check the first message. The bottom **Copy** button copies the original resume command; it must not create a copy.
4. Open **Continue chat** in the header. Check that the transcript has no footer command bar. The menu lists five items. Change the terminal in the first row: the menu should stay open. Click the row to run the checked command in that terminal. In the second row, open an indexed thread in the default Codex Desktop profile when a registered handler is available, or resume in the original Agent CLI using the preferred available terminal. The third row copies the command, including the original project and ID. Click the fourth row and dismiss the menu once with Escape. Reopen it and choose **Convert and copy command**. Then choose **Convert and open in selected terminal** for the same source and verify that both actions use the same new Codex session ID. Only the copy action is available when no terminal is detected. Ask “What code did I give you earlier?” without repeating the code. Expect the original code and a new target session ID. The fifth row is informational. Gateway-only rows have no continuation menu.
5. Repeat in the opposite direction from a **new Codex CLI conversation**. Grant its local home separately. Confirm that only the new copy changes when you continue it. To browse a newly created copy, enable the target read permission and refresh. Revoke a grant: its native list/detail should disappear. Open the permissions button to grant again.
6. With a supported routed request, refresh history. Eligible recent gateway observations identify a matching native row, or show metadata without a transcript. Gateway rows have no resume/copy action. An unbadged local conversation does **not** prove it never used a route.

Use the CLI paths and homes shown in the command. A missing target CLI, ambiguous installation, missing project, changed source or unsupported history should produce an explanation instead of a silent conversion. A clipboard failure leaves a selectable command. On Windows use PowerShell for copied commands. Return to the installed app by quitting the candidate and reopening the installed app. No rollback step should delete a native session.

Rename a native conversation and refresh: the list and detail should show its name when the native metadata is available. For Claude Code, send a single period and then a descriptive question. Refresh after the CLI writes the second prompt. With no custom name, generated title or summary, the saved descriptive prompt labels the conversation. A punctuation-only placeholder falls back to **Untitled conversation**. For a routed conversation, make one new request after restarting Vary, then refresh. The card shows the connected upstream model if observed, and a long name fits inside the card. The resume command still uses the real UUID. In addition to the 48 KiB head sample, large Claude files get a 48 KiB tail sample for title records. Codex looks up listed IDs in the local state database and samples the last 256 KiB of the local session name index once per page.

## Reproduce without an account

With Rust, Python 3, Codex CLI, Claude Code and `zstd` available on PATH, run from the repository root:

```sh
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 python3 scripts/test-session-history.py
```

The harness creates a temporary project and two fresh Agent homes, starts a loopback provider on an ephemeral port, and lets both installed CLIs write a source transcript. It calls the actual discovery, detail and copy services, checks byte-for-byte source preservation, repeat-copy identity and revoke behavior. Each **target CLI** then resumes the copy and sends the next turn. The mock replies with the synthetic code only if its request contains both the original fact and the follow-up. This proves native readback and request content, not a live model's reasoning, GUI interaction or a remote provider integration.

## Coverage and limits

- macOS arm64: native CLI smoke exercised both directions with Codex **0.171.0** and Claude Code **2.1.323**, with Vary routing off. The Codex source used native paginated history. Desktop-origin and desktop-visible threads, Windows CLI/terminal, Linux and WSL2 have **not** passed native acceptance here. A Codex CLI success is not desktop acceptance. Other Agents retain their status in the [coverage matrix](agent-feature-coverage.md).
- Browse reads active and archived uncompressed Codex rollouts and top-level Claude project JSONL. Directory traversal is confined to the authorized home. List pages sample up to 48 KiB per file; filters apply to loaded rows. Detail loads up to 24 MiB / 60,000 records and returns 40 messages at a time. These are limits, not guarantees of complete history. Packed files, custom external SQLite roots, ambiguous copies, broken branches, history bases and unverifiable pagination are not converted. Current pagination must start at ordinal zero, have no gaps and match the native projection cursor for that thread in both count and bytes.
- Supported pasted images travel with the copy; remote references are not fetched. Tool activity is rendered as inert historical text, with 64 KiB per tool result, not transplanted executable calls. Login files, vendor reasoning and system-role instructions are not copied. **Secrets pasted into a message or present in tool output may travel with that text.** Only confirm when the target provider may receive it. A changed Codex provider blocks original-ID resume when ownership cannot be matched; the app does not migrate it.
- Routing badges use **recent in-memory native-ID observations** from the Vary gateway. They do not backfill historical usage logs, reconstruct text or count imported usage. Metadata may disappear after restart or eviction. The session IDs are not compared by title, prompt or cwd.
- WSL carry and switching other Agents remain outside this candidate. Never use an untrusted project or transcript for a first real-provider test.
