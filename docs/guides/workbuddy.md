# WorkBuddy provider configuration

VaryAI lists two independent tools: **WorkBuddy China** (`workbuddy`) and **WorkBuddy AI** (`workbuddy-ai`, international). Their website and installation shortcuts open [workbuddy.cn](https://www.workbuddy.cn/) and [workbuddy.ai](https://www.workbuddy.ai/) respectively. On macOS, desktop presence and version checks use each edition's own bundle identity, including renamed bundles, and ignore applications in Trash. Uninstalling one edition does not change the other edition's installation state. An uninstalled edition shows only installation and website shortcuts under **More tools**, without check-in, model selection, routing switches, stale versions or connection status.

On Windows, installation detection uses known installation folders and Windows
uninstall registrations to find either edition. If the uninstall record does
not identify WorkBuddy AI, VaryAI also reads the international installer's own
`InstallLocation` in the Windows registry. This can find a custom location on
another drive, provided `WorkBuddyAI.exe` is present there. The fallback only
establishes presence; it does not infer a version or change the registry.
Older international installs that use `WorkBuddy.exe`
remain supported when the folder or registration identifies the international
edition. Use **Check installations** in Tools after installing. The scan does
not start the client, require sign-in or change restart support.

Connection failures appear below the affected Agent, including when its compact details are collapsed. Retrying that Agent clears its previous error; actions on other Agents do not clear it. Enabling either WorkBuddy edition writes the current shared catalog over native entries with the same model IDs, including stale entries left without a connection receipt. The connection receipt saves the previous configuration so disconnecting restores the overwritten models. Unrelated native models and the array or object document shape are retained. The same explicit-enable behavior applies across Agents. File access, directory overlap and concurrent-write failures report an error below the affected Agent.

Both tools can connect independently to the shared supplier and routing-group catalog. China uses `~/.workbuddy/models.json` by default; international uses `~/.workbuddy-ai/models.json`. The China edition retains its existing explicit directory override and legacy `.codebuddy` fallback, but never discovers the international directory as a fallback. International model configuration follows the [official WorkBuddy AI documentation](https://www.workbuddy.ai/docs/workbuddy/From-Beginner-to-Expert-Guide/Function-Description/Model-Configuration).

Each connection owns separate local credentials, recovery receipts, model selections, routing scopes, usage and audit identities. Disconnecting one restores only its own managed fields. The two tools reject overlapping configuration paths or a recovery receipt that still owns the other edition's file; disconnect that previous connection before reconnecting, and correct any China directory override that points at the international directory. Existing configuration and credentials are not copied or moved automatically. The international tool uses the shared catalog connection; the China-specific provider configuration and daily check-in controls described below remain scoped to China.

VaryAI supports selectable official and API-key WorkBuddy configurations. Official mode uses the installed client's login state; API-key mode uses the configured endpoint, credential and model. Creating a duplicate provider does not switch the active configuration or write client files.

Enable takeover deliberately, back up the client settings and restart WorkBuddy when it needs to reread its endpoint. Disabling takeover or exiting normally restores the owned settings. An abnormal termination cannot perform normal exit cleanup; recovery uses the persisted backup at the next start.

When no official endpoint is set in `settings.json`, routing reads the newest product cache in the WorkBuddy configuration directory. Both `cache/acc-product-config-v3.json` and `cache/acc-product-config-v3-*.json` are supported. Start WorkBuddy first if no cache exists. An unreadable or invalid newest cache stops setup without changing client settings.

Switching suppliers replaces all identifiable VaryAI-managed models with the selected supplier's catalog. Switching to the official entry removes those managed custom models while preserving native login, settings and unrelated user models. A private `models.json.varyai-owned` file beside the native catalog records model IDs and SHA-256 ownership fingerprints, without plaintext credentials. It survives deletion of the shared database and participates in profile undo. Configuration changes restore the previous ownership file if the database commit fails. URL changes during routing do not change model ownership.

Historical models without ownership records cannot be identified after their database records are deleted. Import or resolve those native conflicts rather than deleting unrelated models automatically.

If adding a provider reports an existing model ID, use the saved provider or import the native configuration before editing it. WorkBuddy's native model catalog requires unique model IDs; adding the same IDs again does not select the existing provider. Click **Use this** on its card to make it current.

WorkBuddy displays each custom model as its name followed by its model ID. VaryAI uses the provider name for that display name without appending the ID again. To update labels written by an older version, edit the saved provider and save it again. Restart WorkBuddy if it still displays the old catalog. This updates display names while preserving model IDs.

The shared Agent catalog uses **Model · Supplier · VaryAI** consistently across clients, including WorkBuddy, Qoder and TRAE. Routing groups use **Group · routing group · VaryAI**. WorkBuddy, Kimi Code, Qwen Code and ZCode receive readable model IDs and names instead of internal routing hashes; duplicate labels receive short numbered suffixes. Kimi uses the readable name as its native model key, and the shared model-list endpoint publishes the same IDs for these clients. The connection receipt maps these readable IDs back to the unchanged internal routes, and older conversations can still use their original routing IDs. Refresh the connection catalog after updating VaryAI, then restart WorkBuddy if its picker still shows the previous labels.

Kimi Code desktop requires a positive `max_context_size` for every native model. Shared models with unknown upstream capacity use a conservative 32,000-token local ceiling; this does not assert or change the upstream model catalog capacity.

Shared ChatGPT/Codex official models accept all connected Agents' Chat, Anthropic and Gemini requests through the same protocol IR. The selected account keeps its existing identity checks, credential refresh and official transport; it is never treated as an API-key supplier. The upstream request uses Responses with `store: false`, streaming, instructions and required tool defaults. Unsupported official sampling and output-limit fields are omitted, matching the existing OAuth adapter. The response is converted back to WorkBuddy's requested Chat JSON or SSE format, including tool calls and usage. An omitted SSE media type is normalized only on this explicitly streaming official path; malformed or incomplete events still fail validation. Native Responses clients retain their existing request requirements.

The Codex tool's connection switch controls the Codex client itself. WorkBuddy does not require that switch to call a shared official model through its own enabled connection.

Completed official tool replies retain their encrypted reasoning privately within the current conversation scope, bounded to 64 replies and 2 MiB. Restoration requires the same prepared destination, exact tool identities and arguments, and an unchanged inspected visible summary. Other scopes, changed calls or summaries, conflicting observations and evicted state do not gain access to the cached reasoning. Ciphertext is never placed in WorkBuddy's visible messages. This in-memory helper does not recover hidden state after a restart.

WorkBuddy uses Chat Completions when selecting a native Gemini supplier. The [shared protocol IR](../architecture/protocol-conversion.md) carries reasoning effort, explicit off, budget and visible summaries independently, then builds Gemini's generation-specific `thinkingLevel` or `thinkingBudget` and `includeThoughts`. Responses-specific text settings remain eligible for Responses targets instead of being rejected by an unrelated intermediary format. A local `routing_conversion_unsupported` error indicates unsupported or malformed conversion semantics rather than an upstream credential failure. See [Gemini thinking controls](https://ai.google.dev/gemini-api/docs/generate-content/thinking).

Before cross-protocol conversion, both the shared Agent connection and the dedicated WorkBuddy route remove message-level host bookkeeping: Agent and request IDs, native response IDs and model labels, trace and step IDs, and usage records. Text-block `annotations` decorations are also omitted from the converted history. Inspection and session attribution still see the original request. Text, tool arguments, reasoning content and other model settings remain intact; same-protocol forwarding retains the native fields. Regression coverage includes the shared connection's streaming and non-streaming Gemini requests with these host markers, a prior assistant response, tools, reasoning and security inspection enabled.

When switching models through the shared Agent connection, WorkBuddy can replay complete visible Chat history, including plain reasoning and fully paired tool calls and results, to a single prepared destination. This includes switching from GLM or Gemini to a Responses-backed Grok model in the same conversation. Existing ownership is checked first; conflicting owners, busy scopes, changed saved destinations, incomplete calls and signed or encrypted state still fail closed. Imported call IDs are recorded only after a successful complete reply, including a reply that requests another tool, so later rounds retain their ownership. The original history remains available to security inspection and forwarding.

After enabling protection, restart WorkBuddy and open a new conversation before testing. The global protection confirmation includes this restart instruction. The saved takeover status means routing is configured; it does not prove that an already running client has reloaded its endpoint. If Security Center shows no WorkBuddy events, verify that new requests reach the local proxy before diagnosing individual detection rules. Optional catalog rules must also have Alert or Hide enabled; they default to Allow.

The active status requires a running proxy, a recovery backup, and the injected endpoint still present in WorkBuddy settings. A saved enabled preference alone is insufficient: after normal exit restores direct routing, enabling protection must apply the endpoint again. External changes to the endpoint also invalidate the active status.

Official forwarding retains the relevant login state. API-key forwarding uses the selected provider and strips official-only authentication data. Both follow the enabled inspection settings; a successful provider response is not a guarantee that every tool, payload or future vendor version is covered.

Use a disposable profile and explicitly synthetic message content when testing. Keep actual API keys and private settings out of prompts, logs and screenshots. Coverage and recovery behavior are implemented in [the takeover service](../../src-tauri/src/services/workbuddy_proxy.rs), [provider handling](../../src-tauri/src/services/provider/workbuddy.rs), and [proxy adapter](../../src-tauri/src/proxy/workbuddy.rs).

New suppliers are saved as inactive alternatives. Creating a supplier does not apply it to WorkBuddy; select it explicitly to replace the managed catalog.

## Use WorkBuddy as a model supplier

In **Providers → Add → Subscription**, select **WorkBuddy** for China or
**WorkBuddy AI** for the international edition. Complete the browser sign-in,
choose the available models, then save the provider. Use the models through a
connected Agent or assign them to a routing group. See the
[subscription provider guide](subscription-providers.md#account-setup).

## Conversation history timestamps

VaryAI lists conversations from each WorkBuddy edition's local profile. Project journals use the latest visible message timestamp. Index-only entries use the session's last activity or creation time. A missing timestamp appears without a relative time label. A confirmed empty journal, including a zero-byte file, is omitted from History and search. Opening or synchronizing the shared database does not update a conversation's position. VaryAI reads these records without deleting native conversations.

## Subscription upstream rejection codes

The WorkBuddy China and WorkBuddy AI subscription endpoints validate each
request before inference. Two documented upstream refusals reach an Agent as
precise local codes instead of the generic `routing_upstream_rejected`:

- `400 routing_upstream_channel_restricted` (upstream code `11128`) — the
  subscription endpoint declined this client channel. Use a client supported
  by the subscription, or select a provider that authorizes the Agent. For
  example, Tencent Cloud documents Claude Code access with a separate Token
  Plan API key in its [Claude Code setup guide](https://cloud.tencent.com/document/product/1823/130070).
- `400 routing_upstream_invalid_parameters_rejected` (upstream code `11133`) —
  unsupported request parameters, typically a tool name outside the upstream's
  `^[A-Za-z0-9_-]+$` grammar or a parameter schema it cannot validate.

The proxy maps unsupported tool names to ASCII letters, digits, underscores
and dashes. When two names collide, a numeric suffix keeps them distinct.
The same mapping applies to named choices and conversation history. Before
the Agent receives a reply, the proxy restores its original tool names.

Both editions share the same request adapter. Chat requests also receive the
WorkBuddy CLI client identity, including the edition name in the User-Agent
and the bundled OpenAI SDK headers. Known channel lines are rewritten before
the first send, and a generic `You are <agent|assistant> powered by ...` opener
in a system or assistant message receives the measured comma. A documented `11128` refusal is retried first with the measured opener comma,
then once by wrapping leading system text in `<instructions>` tags and merging it into the first user turn. The default system message stays first. A
documented `11153` refusal is retried once after inserting an empty assistant
separator between a tool result and the following user message. A repair that
passes is remembered for that system text or model, so the next matching Chat
request applies it before the first send. A native Messages rejection whose
fixed code is `11159` is retried once without thinking blocks. The client still
receives only the fixed error carrier if that retry fails. The retry reads only the fixed numeric
code and never echoes upstream text. Codes `11140`, `11158`, and `14018` also
return fixed carriers for a restricted account, a missing model entitlement,
and exhausted quota. Unknown numeric codes stay unclassified. A Chat request naming `reasoning.effort`
keeps that effort; only a request naming neither effort field, with more than
1024 output tokens, receives the selected model's configured default when that
default is one of the model's listed reasoning levels. A default outside that
list is left off.

The Chat opener scan uses UTF-8 boundaries. Incomplete openers and surrounding
text pass through intact, including when a later opener in the same message
receives the comma.

Conversation and turn identifiers are 32 hexadecimal characters derived
with a process-local salt and the account scope. WorkBuddy AI also carries the client's `chat_request_send` growth event in
`extra_vars`, keyed by the conversation id. WorkBuddy China does not send that
event. The event contains the model id, the catalog display name when one is
available, and the last user input length. It does not copy credentials or
tool results.

A Chat stream whose text is only the upstream content-filter sentence has that
sentence removed before the Agent sees it. The finish reason, usage, tool calls,
and any other reply text stay intact. Anthropic Messages replies are not
rewritten this way.

After a WorkBuddy AI Chat stream ends, VaryAI posts the client's activity
batches to `/v2/report`. The machine id is a stable hash; the hostname and
username are not sent. CPU model and total memory are included when the local
system reports them, and left empty when it does not. `requestModelName` uses the catalog display name when
the routed model has one, and otherwise the model ID. A step that ends in tool
calls reports the message only; request completion events wait for the step
that ends the turn. A failed report is dropped and never delays or changes the
Chat reply. WorkBuddy China does not send these reports.

For the outbound tool schema, the adapter converts tuple items to alternatives,
infers enum types, and normalizes NUL regex escapes. When it combines simple
object alternatives at the root, only fields required in every alternative
remain required. Branches with additional constraints or unresolved references
retain their combinator. Tool implementations should validate arguments against
their original schemas. The compatibility cases come from the
[Magpie WorkBuddy tool tests](https://github.com/magpie-community/plugins/blob/2ecc2b6754562cea4c855d3b3a01153bb96c98de/packages/workbuddy/tools.test.mjs).

Upstream error bodies are classified from fixed numeric metadata only and are
never echoed, logged or forwarded. The client carrier contains a fixed phrase
and the numeric code, and never a substring of the upstream response.

## Daily check-in

The WorkBuddy page offers an account selector and **Check in now** for WorkBuddy China. **Add account** opens WorkBuddy's official browser sign-in; repeat it to authorize independent accounts. Choose an account before claiming its reward or changing its automatic check-in switch. Adding an API supplier does not authorize a check-in account. WorkBuddy AI's international campaign is outside this integration.

The current desktop login is also available. VaryAI reads `CodeBuddyExtension/Data/Public/auth/workbuddy-desktop.info` without changing it. It never copies or refreshes the native client's refresh token. Independent browser grants have their own refresh tokens, serialized refresh and private local storage, so they can renew without spending the desktop client's grant. Removing an added account deletes its stored grant and automatic check-in preference; it does not sign out the desktop client. An expired browser grant can be replaced by adding the same account again.

On macOS and Windows, encrypted credentials are decoded through the installed WorkBuddy runtime and its own credential SDK. The helper runs without a window and keeps decoded credentials in memory, returning them only through a private process pipe. It does not change credential protection or write plaintext back to the client. Device verification is requested through the installed native SDK when a check-in request is due; viewing local status never requests a device token. The installed client version supplies the request's User-Agent. If its SDK is unavailable or incompatible, the card reports protected credentials explicitly instead of asking the user to restart or sign in repeatedly.

Check-in queries the official campaign status before requesting a reward. The card distinguishes a claimed reward, an existing check-in, an inactive campaign, an ineligible account, an expired login, and an unconfirmed failure. Credit amounts and campaign check-in totals come from the service. The calendar also includes daily confirmations saved on this device. The official `streak_days` field is displayed as a campaign total because returned dates can have gaps. The last seven UTC+8 dates combine `checkin_dates` with locally confirmed dates, with today on the right. Days with no available confirmation stay unknown when the service omits its calendar. Refreshing accounts queries status without claiming. Device tokens come from WorkBuddy's installed SDK. If the official service still requires verification in its own client, the card says so; VaryAI does not synthesize device tokens.

The opt-in macOS acceptance test `cargo test --lib --manifest-path src-tauri/Cargo.toml live_native_workbuddy_checkin_status -- --ignored` uses the installed client and signed-in account to read the official campaign status. It does not claim a reward. Default tests use synthetic sessions and a fake runtime.

**Automatic daily check-in** defaults to off for each account. VaryAI processes enabled accounts separately while running, independently of the selected API supplier and local message routing. The previous single-account preference is bound once to its native account; it does not follow future desktop account switches. A native account that is no longer active is skipped. Browser accounts use their independently authorized grants. Closing VaryAI stops automatic check-in; it does not create an operating-system background task. The worker checks whether work is due every minute and retries unconfirmed failures after 30 minutes. Before noon Beijing time, an already-checked, inactive, or ineligible answer is checked again after 30 minutes because the vendor's campaign day may not have turned yet. A confirmed claim is reused for the rest of the Beijing day, including across restarts and concurrent manual actions. Manual retry can recheck other outcomes immediately.

Preferences and daily records live in `workbuddy-checkin.json` in Tauri's local application data directory, outside exported and synchronized configuration. Records use a SHA-256 account identifier and contain preferences, dates, outcomes, credits, campaign totals, validated official check-in dates and the first local confirmation time for each observed service date. They do not contain tokens, names, raw vendor messages or client configuration. Independent browser grants and account labels are stored separately in `workbuddy-checkin-accounts.json` using atomic private writes (owner-only mode on Unix). These grants are local credentials, not encrypted native-client snapshots. Neither file enters configuration exports or synchronization. Unreadable storage stops check-in without overwriting it. Requests use the fixed HTTPS `copilot.tencent.com` endpoint, a 20-second request timeout and no redirects; client-customized model URLs never receive these credentials. Check-in failures do not interrupt normal message forwarding.

Protocol references inspected at Magpie commit `4b407bb79f7f91fb6db8d957304e73442b714007`: [daily check-in](https://github.com/yetone/magpie/blob/4b407bb79f7f91fb6db8d957304e73442b714007/internal/provider/workbuddy_checkin.go), [native session format](https://github.com/yetone/magpie/blob/4b407bb79f7f91fb6db8d957304e73442b714007/internal/provider/workbuddy.go), and [the WorkBuddy provider plugin at commit `63cd0e4`](https://github.com/magpie-community/plugins/tree/63cd0e4bf92e482cc338a606dea4e208bc20cdb7/packages/workbuddy). The integration is implemented independently in Rust; no Go or plugin runtime is required.

The native login reader supports both the older crypto exports in `main/dist.js` and WorkBuddy 5.11.3 exports in `main/src.js`. It decodes only the access token in memory through the installed SDK, leaves the native session file unchanged, and does not rotate refresh tokens. macOS uses the installed Electron runtime; Windows uses the standard per-user WorkBuddy executable and its adjacent `resources` directory, with the Node-mode fuse checked before execution.
