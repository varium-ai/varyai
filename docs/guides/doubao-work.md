# Doubao Work on macOS and Windows

This integration targets the standalone Doubao Work client (`DoubaoWork.app` on macOS and `DoubaoWork.exe` on Windows), not the general Doubao application. Install the client separately from the [Doubao Work website](https://www.doubao.com/work) and sign in with your own account. The **More tools** website and installation shortcuts open this product page.

## Connect

1. Add Doubao Work through Vary AI's agent-management controls; it is not added automatically.
2. Quit Doubao Work using its own menu (or let Vary AI close and relaunch the verified desktop instance when restarting in audit mode). In Vary AI, open **Tools → Doubao Work → Details**, then choose **Open Doubao Work for auditing** / **Restart Doubao Work in audit mode** in the connection instructions. The action is shown while the client is disconnected, including when its audit switch is already on and waiting. Review and approve the local debugging connection when prompted.
3. Wait for the connected state and check that security inspection is enabled. Start a new conversation before sending a synthetic test message.

On Windows, Vary AI locates verified `DoubaoWork.exe` installations (via `App Paths`, Uninstall registrations, `%LOCALAPPDATA%\DoubaoWork\Application\DoubaoWork.exe`, `%LOCALAPPDATA%\DoubaoWork\DoubaoWork.exe`, and `Program Files`), passes `--remote-debugging-port=0 --remote-debugging-address=127.0.0.1` on launch/restart, and checks `DevToolsActivePort` under the Doubao Work local and roaming user-data directories before validating the loopback `/json/version` endpoint.

After enabling or re-enabling inspection, use a new conversation. Earlier messages sent without inspection remain in the conversation and may still be available to the model. Reconnecting does not retrospectively redact them.

A normally launched client may not expose its debugging interface. A waiting-for-connection state does not establish that messages are protected. Vary AI does not automatically launch or force-restart the client in the background.

## Coverage

The integration uses the client's local Chromium debugging interface to inspect supported message text before the official `/chat/completion` request. Enabled rules can redact, warn, or forward without inspection. Security events use the existing event and notification infrastructure. Session identifiers use the `doubaowork_` prefix.

The **Hide and restore locally** rule action replaces supported outgoing text with request-local references. The official request still uses the client's selected account and model. Vary AI buffers the official SSE reply locally until the response ends, joins text fragments by message/block identity, and restores only references authorized by that same request in visible text. Ordinary irreversible redaction remains irreversible. Tool arguments, attachments and opaque metadata are never restored. This buffered adapter delays display until completion; it is not incremental streaming restoration.

Mappings remain in memory and expire with the intercepted request; references from other requests are never resolved. Remote persistent history and background continuation APIs are outside this request-local adapter. Historical references fetched from the service after reconnecting may remain references. Turning inspection off cannot restore earlier messages or the remote history. Authentication, model options, and unrelated request fields are preserved. This integration does not install a certificate, change the system proxy, or replace client account/model configuration.

Coverage is limited to recognized text messages. Attachments and other client APIs are outside this coverage. Token usage and cost are not inferred when the response provides no supported usage fields.

## Disconnect and restore

Disabling inspection for this client or exiting Vary AI removes inspection; later messages are sent directly. The client's random debugging port remains available on the local machine until the client fully exits. Other local programs with access to that interface may be able to read or control the client. Quit it fully, then reopen it normally to close the debugging interface.

Vary AI does not rewrite this client's persistent account or model files. Reconnecting can reuse an existing debugging session; a normally launched client needs the explicit connection workflow above.

## Verify

- Use clearly synthetic text with a configured redaction rule, then review the transmitted text and recorded event.
- With a reversible rule, verify that the official outbound text contains a reference and the locally delivered visible reply contains the synthetic original. Check fragmented references, cancellation and unsupported responses separately. Native macOS and Windows acceptance must be recorded independently.
- Change that rule to warning-only and verify forwarding and the warning.
- Change it to allow and verify that the corresponding security notification is absent.
- Test a new conversation, an existing inspected conversation, and normal use after disconnecting.

The integration was developed against Doubao Work 2.32.14. Client updates require fresh verification of its interfaces and text structure; this document is not acceptance evidence for every later version.

## Daily check-in and accounts

The calendar shows the selected account's confirmed dates for the last seven UTC+8 days. Vary AI writes the first confirmation time for each service date to its private local `doubao-checkin.json` store after a successful manual or automatic claim or a status response confirming the daily reward. Its summary displays the continuous-day count supplied by Doubao Work. Unconfirmed calendar dates remain unknown.

The home page lists accounts already signed in through the official client. Add further accounts there, then choose **Refresh accounts** in VaryAI. Select an account to view its result and automatic check-in preference. **Switch and check in** calls the official client's account-switch flow, waits for that account to become current, and then claims its reward. The selected account stays active afterward; VaryAI does not restore the previous login.

The check-in helper uses the connected client's own account stores, campaign configuration and initialized API service. It queries `GetLandingPage` before calling `DailyCheckIn`, using the campaign scene supplied by the client. It checks the current account again after the status query and before accepting the claim result. Cookies, signing and login tokens remain inside the official runtime. The full official switch flow can reload the client page; VaryAI reconnects and verifies the selected identity before claiming. A refused or unconfirmed switch produces a failure for the selected account, without claiming for the previous login.

After a confirmed check-in, `GetCampaignV3Detail` supplies the `daily_signin` task's quota reward, consecutive days and total days. The card displays these official values separately for each account. Refresh also queries the current native account without claiming or switching; other accounts use their saved daily results. Missing or invalid details remain absent, and a failed or slow details request does not change a confirmed check-in into a failure.

Automatic check-in defaults to off separately for every account. While VaryAI and the connected client are running, the worker processes enabled accounts in sequence once per minute when work is due. It switches through the official SDK and leaves the last processed account active. A batch stops on an uncertain outcome or failed switch. Successful or already-completed check-ins are cached for the Beijing calendar day and do not trigger another switch; unconfirmed outcomes have a 30-minute automatic retry delay. Manual retry can check them immediately. Closing VaryAI stops this worker.

`doubao-checkin.json` in Tauri's local application data directory stores only hashed account identifiers, preferences, dates, outcomes and optional official reward/day counts. It contains no cookies, tokens or account labels and is excluded from shared configuration exports and synchronization. Unreadable records stop check-in without overwriting the file. Check-in does not enable message interception or restart the client. It requires the existing local connection consent. A local debugging connection remains available until the native client exits, independently of whether message inspection is enabled.

Account and campaign discovery supports both the legacy and current desktop chunk entry points. Stores and the initialized campaign service are selected by stable module markers and their supported interfaces, rather than minified export names. Ambiguous modules or missing interfaces stop the operation. Message inspection can remain connected even when a newer client changes these SDK interfaces; an inspection connection alone does not establish that account discovery or check-in is available.

Helper tests use synthetic SDK stores and verify account identity, existing check-ins, inactive campaigns, reward validation and account changes during a request. The opt-in native acceptance check reads campaign status without claiming a reward. Reward amounts and day counts come from structured official task data; VaryAI does not infer them from UI text or local record counts.

## Conversation history

Selecting a Doubao Work conversation in Vary AI automatically reads its text through the connected desktop client. No Doubao CLI installation, CLI login or resume command is needed. Keep the desktop chat window open and signed in with the account that owns the selected profile. Enable the existing local connection and conversation-reading settings. Vary AI does not start the client or switch accounts.

The latest native page loads first; **Load earlier messages** fetches previous pages. In-conversation search fetches earlier pages as needed, up to 100 pages per search. Only supported visible text blocks are shown. Thinking, raw tool inputs and attachment contents are not projected as chat text. The partial-history notice remains when pages are missing or message bodies cannot be fully represented. Sidebar metadata alone does not establish a zero-turn conversation.

Older coding conversations can store the prompt and repository link together
in a composite message. Vary AI displays the recorded prompt with its GitHub
repository link and branch when available. If a native user message cannot be
read, the conversation remains marked as partial.

If an image attachment points to a file outside the allowed locations, Vary AI can recover the preview from the signed Doubao image URL recorded by a successful Read in the same task. The attachment path and the Read receipt must match. If the receipt is missing, the link has expired or the image cannot be validated, the transcript keeps the unavailable-image count.

If the desktop debugger is unavailable, use **Tools / Agents → Open Doubao Work for auditing**, sign in to the conversation's account, then retry. Refresh rereads the local task and desktop page. A partly projected desktop transcript or a failed desktop page leaves saved replies visible, with a control to view the available desktop pages. The account is checked against the selected profile before and after each native page. Permission revocation, recycled conversations and changed profile ownership invalidate the response.

After a successful sync, Vary AI retains the loaded desktop pages in memory for
five minutes after leaving the conversation. If the connection is unavailable
on reopening, the transcript can show those pages with a last-sync notice.
Account mismatch and read-access errors clear the retained pages. A successful
refresh replaces them with the newly read history.

The saved task can also show generated image responses. Vary AI matches each successful generation receipt to its tool call in the same task and loads only signed raster previews from the supported Doubao media host. Expired or unavailable images keep their unavailable-image count. Text that the native client did not save requires the desktop history connection.

The native SDK request and Chromium connection use shared code on macOS and Windows, with platform-specific endpoint discovery. The current macOS client has been inspected read-only; native Windows and installed Vary UI acceptance remain pending.

On Windows, an open/restart action can fail before launch if the operating system cannot return an existing process image. Vary AI retries the image query through a bounded native Win32-path query on the same handle, while retaining ownership and installation identity checks. If both queries fail, it stops and records the failing stage. The Windows 0.5.12 diagnostic report and remaining native verification are documented in [the launch investigation](../qa/2026-12-11-doubao-windows-launch.md).
