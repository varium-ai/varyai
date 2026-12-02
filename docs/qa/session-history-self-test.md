# Conversation History: local acceptance

**Candidate:** `codex/session-history`, based on `5a6ccd21`. This is a local test build, not an installer or a release. The sidebar adds one Conversation History entry before Statistics. The original sidebar, including its footer, stays in place.

## Try it on macOS

1. Save current work and quit any running Vary AI instance normally. The test bundle has the same single-instance identity and uses the same device settings. Do not run both at once or replace the installed app. For the three-pane layout candidate, open `src-tauri/target/debug/bundle/macos/Vary AI History Preview.app` from this checkout. The embedded renderer needs no dev server.
2. Use a disposable project and accounts suitable for sending the test text to both Agents. With Vary routing off and a working direct provider, start a **new local Claude Code** conversation. Tell it a made-up code, then have one unrelated exchange. Exit the CLI so its transcript is flushed.
3. Open **Conversation History** and use **Local read permissions** in the top toolbar to grant the displayed Claude Code home. The project directory, session list and detail pane stay in place with no grants. Once authorized, the first matching session is selected. Choose a project and expand earlier turns to check the first message. The bottom **Copy** button copies the original resume command; it must not create a copy.
4. Open the **Continue chat** menu and choose **Continue in Codex**. Cancel once and check no new conversation appears. Confirm on the second attempt. Leave the terminal checkbox off for a command you can inspect, or turn it on to open the new ID directly. You do not need to grant permission to browse unrelated Codex conversations to write a confirmed copy. Ask “What code did I give you earlier?” **without** repeating the code. Expect the original code, a distinct session ID, the original project directory and no replay of past commands. The next real turn can incur normal provider costs; copying alone must not.
5. Repeat in the opposite direction from a **new Codex CLI conversation**. Grant its local home separately. Confirm that only the new copy changes when you continue it. To browse a newly created copy, enable the target read permission and refresh. Revoke a grant: its native list/detail should disappear. Open the permissions button to grant again.
6. With a supported routed request, refresh history. Eligible recent gateway observations identify a matching native row, or show metadata without a transcript. Gateway rows have no resume/copy action. An unbadged local conversation does **not** prove it never used a route.

Use the CLI paths and homes shown in the command. A missing target CLI, ambiguous installation, missing project, changed source or unsupported history should produce an explanation instead of a silent conversion. A clipboard failure leaves a selectable command. On Windows use PowerShell for copied commands. Return to the installed app by quitting the candidate and reopening the installed app. No rollback step should delete a native session.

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
- This candidate does not implement transcript export, trash/restore, WSL carry or switching other Agents. Never use an untrusted project or transcript for a first real-provider test.
