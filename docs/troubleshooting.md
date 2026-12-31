# Vary AI troubleshooting

Use synthetic examples when reporting a problem. Logs, provider configuration, client authentication files and database backups may contain credentials or private prompts. Review and redact them before sharing.


## A streaming request is waiting for the upstream

The routing page shows “Waiting for upstream response” after dispatch. During a new attempt on the same route, it also shows the previous failure if the requests started within 60 seconds of the previous request ending. The duration belongs to the failed request. A timeout label requires a recorded timeout. Older entries can show only the HTTP status.

Shared direct and converted streaming requests wait for the upstream to respond, the connection to close or the caller to cancel. A configured group first-content deadline can still switch an eligible request to another candidate. A pinned conversation can stay pending until the caller cancels if the upstream stays silent. Connection establishment, non-streaming calls and dedicated native transports have separate timing policies.

In older builds, a converted stream could hit the local first-byte timer after 90 seconds. A diagnostic with `header_timeout` and `upstream_status=none` means the local wait expired before any upstream HTTP status arrived. An upstream HTTP 504 carries an actual response status.

## History trash reports a changed session or directory

For agents that now clear only VaryAI records, an older recycle-bin entry may still contain native files. Both Restore and Clear VaryAI record return staged files to their original locations first. If a replacement file, damaged manifest or catalog conflict blocks recovery, VaryAI keeps the entry available for retry. Preserve the recycle-bin directory, its manifest and any newer native files. After resolving the conflict, retry the action. Recovery can resume when some files have already returned to their original locations.

Codex CLI and Desktop can use paginated storage even for a short greeting. The format does not imply that a conversation has reached a size threshold. Recycle captures all verified pages of the logical thread, including superseded pages, compressed copies and explicitly owned subagents. Restore returns the captured artifacts; permanent deletion removes their native thread records. Forks remain independent. Older visibility-only Codex receipts are upgraded when permanent deletion is requested, after checking the original identity and inactivity. A failed preparation now reports an error instead of silently hiding the conversation. Close active Codex sessions and retry after the inactivity window if the log reports `sessionHistory.nativeActive`.

Check the application log for `[HistoryTrash]` and the action, Agent, stage and error code. A failure at `restore_files` can indicate a replacement transcript at the original location, including a different compression format. A failure at `codex_threads` indicates that the state database could not be reconciled with the staged transcript. Share only the diagnostic fields when reporting a failure.

ZCode cleanup manages VaryAI visibility only. Moving a conversation to the recycle bin leaves its native task and messages intact. **Clear VaryAI record** removes the visible recycle-bin entry and keeps the conversation hidden in VaryAI; it does not start ZCode or delete its native history. **Restore** makes the conversation visible in VaryAI again. Existing archive receipts, including failed native deletion attempts, now use the same local cleanup. Native archive flags set by older versions remain unchanged; unarchive in ZCode itself if needed. Native history deleted by an older version cannot be recovered by this change.

## The GitHub Star invitation does not appear or cannot add a star

The card becomes eligible after three distinct local dates with a completed Agent model response through a Vary AI connection. Eligibility uses activity observed after installing a build with the invitation. Connection tests, recognized background requests, failed responses, and imported usage records do not contribute. Return to the foreground Agent workspace after closing onboarding, updates, or any open dialog. **Later** and **Close** each start a 72-hour cooldown. The card can appear automatically twice on the same installation.

**Star on GitHub** uses the locally installed GitHub CLI and its signed-in `github.com` account. If the CLI action is unavailable or fails, select **Open on GitHub** and star the repository in your browser. Opening the repository starts a cooldown. The GitHub repository is also available in **Settings → About**.

## The gateway is stopped but its Windows port is still listening

Several Agent connections can fail at once if an earlier gateway listener still
holds the configured port (default `127.0.0.1:15722`). Older Windows builds could
let a long-lived child inherit the listening socket. In that case the PID shown
by `netstat` can refer to a process that has already exited. It is not proof that
a particular surviving child owns the socket.

Save any work and normally quit the affected helper-launched desktop client,
then check the port again before retrying one Agent connection. Do not kill
arbitrary Node processes or redirect clients to an unverified listener. The fix
prevents new gateway listeners from being inherited; it cannot revoke handles
that an older build already passed to another process.

## A restored native chat stream ends with `terminated`

Native Chat restoration does not reject a reply based on its cumulative number of SSE frames, choice records or text fragments. The 1 MiB entity cap, shared memory and processing budgets, distinct choice indices and completion checks still apply.

An upstream HTTP 200 and a `[DONE]` frame do not guarantee local delivery. Reproduce with a synthetic value and inspect `[DLP] native_sse` warnings. `stage` identifies the failing step; `data_lines` counts SSE data lines, not tokens or distinct choices. Count-limit warnings such as `choice_records=129 limit=128` or `metric=text_sites` with `limit=2048` identify older builds. A generic capacity warning alone does not identify the exhausted resource. At debug level, `payload budget exhausted` reports a failed reservation in bytes without logging payloads.

## Installed Windows Agents are missing

Use **Tools / Agent → Rescan installations** after installing or removing an
Agent. Windows desktop discovery reads the current user's AppX registrations
for Codex and Claude Desktop, known desktop executable locations, and installer
entries in both user and machine registry views. Registered custom locations,
including installations on another drive, are checked through `InstallLocation`,
`DisplayIcon` or the uninstaller's directory. A stale installer entry without
the expected application executable does not count as an installation.

Desktop discovery does not require a CLI, execute an Agent or treat leftover
configuration as proof of installation. CLI detection uses its existing
installer directories, effective Windows PATH and configuration files. Sign-in
files such as Codex `auth.json` do not count as an installation on their own;
`config.toml` does. If Vary AI is still connected to an Agent, its configuration
remains and the Agent stays in the installed group until Disconnect restores it.
Domestic and international editions are checked separately. An installed desktop
with unreadable version metadata remains installed; an unknown version does not
enable automatic desktop updates on Windows. Portable copies outside known or
registered locations remain unverified. Detection does not establish that native
connection, restart or update operations support that installation layout.

## OpenClaw conversation shows an unknown cost

With usage logging enabled, a shared Chat Completions route requests streaming
usage from a Chat Completions upstream when the client leaves `include_usage`
unset. Vary AI records the returned token counts using the configured model
price and keeps the extra usage-only event out of the client stream. If an
upstream explicitly rejects the added option, the proxy retries once with the
original stream options.

Open **Usage → Request logs** to check the next reply. Conversation History
can show the recorded cost when it can match the request to a session. Replies
without recorded token counts or a configured model price may still show an
unknown cost. The change applies to new requests.

## Usage totals and trends show zero for a provider with request logs

Older versions matched some routing providers by display name in request logs
but not in totals and charts. The same selection now resolves the provider's
execution ID for summary cards, hourly and daily trends, provider and model
statistics, and request logs. Reopen the same date range and provider after
updating the backend. Existing usage does not need to be reimported or repriced.

When comparing counts, check the Agent, model and date range as well as any
log-only status filter. Older full days may be included in the totals even
when individual requests have already been rolled up.

## Usage model filters show routing identifiers

Direct models in the unified routing menu use stable internal identifiers of the
form `model-<SHA-256>` or `vary-provider/model-<SHA-256>`. These identify a
provider/model pair. Imported Codex and OpenCode sessions may retain only these
opaque IDs instead of an upstream model name.

Usage pickers, model statistics and request-log model fields now resolve the IDs
against the local provider registry and retained catalog names. Known entries
show the model's display name and supplier. Name lookup is independent of the
selected date range and usage source, includes disabled providers, and does not
perform model discovery or contact upstream services. Custom namespaces and
non-generated `model-*` names remain exact.

Catalog preparation retains a bounded, credential-free name history in the
extension preference `usage_model_labels_v1`. This allows future session imports
to retain readable names after a provider/model is removed or the app restarts.
Names use immutable execution identities, so reusing a deleted public provider
ID cannot relabel the previous provider's history. Current names take precedence
after renaming a provider. Catalog persistence and name lookup are auxiliary;
failures must not prevent routing publication or usage display.

When no catalog name is available, readable aliases associated with the billing
statistics supply a fallback. Multiple associated models are listed together.
If no readable name remains, the entry is hidden from the model picker. This
also applies to empty/`unknown` placeholders and the incomplete `-codex` session
value; complete names such as `gpt-synthetic-codex` remain available. An already
selected entry that becomes unresolved is cleared after name lookup finishes,
so it cannot remain as an invisible filter. Usage totals and original records
are retained. Model-statistic and request-log rows still describe unavailable
names explicitly, rather than dropping their usage or inventing an identity.
Old records that never preserved a name cannot be reconstructed without
additional evidence.

The two generated namespace forms share one analytics filter, including archived
rollups and request/response/billing-ID matches. Stored IDs, request payloads,
costs, and billing grouping remain unchanged. The implementation is shared by
macOS and Windows and requires no database schema migration.

## Provider or routing-group edits wait for a busy Agent

Earlier saves and deletions waited for global catalog preparation, every connected
Agent's configuration refresh, and Codex menu publication after the database write
had already succeeded. A busy client could therefore keep an unrelated editor or
confirmation dialog pending. The UI also waited for its follow-up catalog queries.

Resource commands now return after persistence and enqueue a coalesced background
refresh. Each Agent retains its own configuration lock and recovery record; a busy
Agent does not prevent newer changes from reaching other Agents. The UI applies
the acknowledged record and refreshes lists and status in the background. Explicit
model discovery and connectivity tests still wait for the requested network work.
Provider lists share native subscription-account reads within each query, including
failed reads, and read them again on the next query.

While a changed resource is being published, requests against an older shared
catalog return `503 routing_catalog_stale`. This also applies to managed models
on both Codex ingress paths: removed or disabled resources cannot keep forwarding
through an old client catalog. Retry after synchronization. Ordinary native Codex
passthrough retains its own authentication and forwarding behavior. If the affected
Agent reports a configuration conflict, review its status and reconnect it.

Load the updated backend to use this behavior. The synthetic timing and regression
record is in [Provider and routing CRUD latency](qa/2026-11-14-provider-routing-crud-latency.md).

## An Agent CLI installation stays on Installing

Vary runs each CLI Agent's own installer (for example an `install.sh`/`install.ps1`
bootstrap or a package-manager command) and only learns whether it succeeded when
that process exits. Some of those installers bootstrap a runtime over the network:
Hermes, for example, downloads its own Git and `uv` and then clones its repository
before it creates a Python environment, so a stalled proxy makes the row look stuck.
VaryAI now embeds a reviewed snapshot of the official Windows and Unix Hermes
bootstrap scripts. Installation and installer fallback execute that local snapshot
instead of downloading it from raw.githubusercontent.com. The upstream runtime,
repository and dependency downloads still require network access. The source
revision and refresh instructions are in
[the bundled installer notes](../src-tauri/resources/hermes-installer/README.md).

The installing row now offers **Stop installation**. Stopping kills the installer
and its child processes, keeps the previously installed version untouched and
reports the row as stopped instead of failed. Hermes' own installer is also
bounded by a ten-minute deadline, because it downloads a runtime before it starts
work; the other installers keep their package manager's timeout.

A stopped run is not an installation failure: retry after the network settles. A
timeout or a failed installer is reported with a classified reason instead of the
installer's raw output, which can contain local paths or credentials. The reasons
distinguish an unreachable download source or proxy, missing file permissions, a
full disk, a missing runtime and the tool's own updater already running. When the
reason is the network, check the system proxy and its fake-IP DNS before retrying;
a proxy that accepts the connection but never delivers data is the common cause of
a silent hang.

## Application update download appears stuck

The update dialog shows preparation, download and installation separately on macOS and Windows. During download it shows received bytes, the total size and percentage when the server supplies a size, or an indeterminate progress bar when the size is unknown. Progress remains in the footer while release notes scroll. After 15 seconds without new data, a message explains that the network may be slow; receiving more data clears that message.

Use **Cancel update** during preparation or download to stop the network request. The dialog remains open with the available version so you can retry or choose **Later**. Cancellation does not install the partially downloaded package, restart the app or stop forwarding. If installation wins the transition race, cancellation is refused and the dialog shows the installation stage. Once installation starts, keep the app open; dismissal and cancellation are locked until the existing platform installation/restart flow completes. Portable builds continue to use manual downloads.

## Application update installation fails on macOS

The circular update button appears beside Settings in the sidebar when an update
is available. The updater records the executable path and failures at the
initialization, check, download, and platform-specific installation stages.
Inspect the application log for `应用更新失败` and the stage label, rather than
assuming that the generic installation error indicates a network failure.

Run macOS update installation from a packaged `.app`. The updater rejects a
standalone development executable because installation replaces the containing
application bundle. A local signed and notarized build can exercise the update
flow; exit other instances first so the single-instance plugin does not forward
the launch to an older process.

An installation error mentioning `._Vary AI.app` indicates an AppleDouble
metadata entry in the downloaded updater archive. Release tooling that uses
macOS `tar` must disable automatic metadata entries, for example with
`COPYFILE_DISABLE=1`, before signing the resulting archive and generating the
update manifest. Fixing the installed application's signing or notarization does
not repair an already published archive. The release tooling is maintained
separately from this repository.

## ChatGPT asks for sign-in immediately after browser authorization

A native account can display its email and plan while an allowance query reports
that its credentials are unavailable. Earlier VaryAI backends read the native
account from Codex's file but queried allowances using a service-only macOS
keychain lookup first. An older keychain item could override the new file login.

The corrected allowance reader follows Magpie's Codex credential-store selection.
The default and explicit `cli_auth_credentials_store = "file"` use `auth.json`
without consulting the keychain. `auto` and `keyring` use the keychain item for
the canonical Codex home when that store is supported; only `auto` falls back to
the file. Legacy OAuth token records do not require an `auth_mode` marker.

Use the corrected backend before retrying the allowance refresh. Source edits do
not update an already running backend. Repeated browser authorization, deleting
authentication files, or clearing the keychain does not fix a backend that reads
the wrong store. A remaining network or upstream failure needs separate evidence;
a plan badge alone does not establish allowance or inference success. See the
[credential-store regression record](qa/2026-11-10-codex-credential-store-magpie.md).

## OpenCode rejects its configuration after connecting

OpenCode reads JSON or JSONC, not JSON5. A projection that adds
`model: "varyai/synthetic"` without quotes around the key fails with
`InvalidSymbol` and `PropertyNameExpected`. Comments and trailing commas are
allowed; unquoted keys and single-quoted strings are not.

The corrected OpenCode writer quotes new root keys and validates the emitted
document as JSONC before replacing the file. It preserves comments in existing
provider objects and CRLF line endings. Existing connection receipts keep their
stored format for compatibility, while OpenCode loads them through the corrected
writer for refresh and disconnect.

Models with a `limit` object must provide both `context` and `output`.
OpenCode 1.19.5 rejects a context-only limit even after the JSON syntax is fixed.
The projection now supplies zero for an unknown limit, matching OpenCode's
default and Magpie's unknown-output behavior.

Load the corrected VaryAI backend before reconnecting OpenCode. Source edits
do not update an already running backend. These fixes cover JSONC publication
and complete model limits; they do not establish complete Magpie feature parity
or a successful inference request. See the
[verification record](qa/2026-11-09-opencode-jsonc.md).

## An image is missing from a saved conversation

First check whether the original Agent still displays the image. A successful
image generation request does not guarantee that the client saved its bytes.
History can display supported embedded raster files and sanitized assistant
SVGs. A standalone SVG or a fenced SVG/XML reply has a preview and code view.
An SVG saved as a file needs a valid path under an existing allowed root.
Remote Markdown image references appear as links instead of loading automatically.
A relative path needs a usable working directory or a matching saved preview.

DeepSeek Harness records a successful file presentation separately from the
answer. History matches the call, receipt and result in the same turn and
looks for the image under the project or temporary directory. If the file
has expired, a matching `read_image` preview can supply the image from the
Harness attachment store. The saved size, media type and digest must match.
When a later reply embeds the same image in Markdown, history uses the recorded
workspace to match the full path to the earlier delivery, even across pages.
This works after workspace cleanup if the preview is still available. A
Markdown export containing only the filename cannot restore the image by itself.

For Kimi Code SVGs, history reconstructs the drawing from the successful
write and confirmed edits in the same prompt. If the file or workspace is
missing, the saved journal can still supply a sanitized animated preview.
An existing file must match the recorded version. An incomplete edit or a
different file at the same path can leave the preview unavailable.

For Doubao Work, check that desktop history access is enabled and that the
original account is selected. If the synced message shows literal Markdown and
Base64 instead of a PNG, older readers can miss Doubao's entity-encoded image
delimiters. Reload the same conversation with the updated backend; no new
image generation request is needed. A native generation quota notice is a
separate issue, not evidence of a missing history preview.

The desktop reader can use an embedded preview,
an alternate image source or a surviving local copy in the allowed directories.
An expired link without a copy, a missing file, a disallowed path, unsupported
content may still produce an unavailable count. Conversation previews have no
Vary AI per-image or per-page byte limit.
The reader does not scan the rest of the computer for a replacement. Report the
Agent edition, OS, message role and whether the image was sent or generated;
omit private file paths, signed image URLs and raw conversation data.

## Claude Desktop thinking and tools in conversation history

Open the original Code or Cowork conversation in History. The activity summary
shows a thinking marker when the journal recorded one. A marker indicates that
thinking occurred. Expand the summary to see the recorded tool names and their
outcomes. A visualization can appear between a tool call and its result. Both
events share one entry when their name and call index match within the same turn.
The image and final answer stay visible when the activity list is collapsed.

Claude Desktop can also write a Markdown recap that uses tool-name placeholders
or reconstructs calls from context. To verify the events, match the session ID
to the local journal. Titles and opening prompts can repeat. Desktop Code also
requires history access to the linked Claude Code store.

## Claude web searches in conversation history

Expand the activity summary to inspect recorded tool discovery and individual
web searches. A failed search appears in the summary even when tool discovery
succeeded. Both client and server search records use the saved call ID to
associate outcomes. A search plan or a mention in an answer provides no
execution record. Check that the linked Code or Cowork journal is available
and that the relevant history access is granted.

## Codex ImageGen returns HTTP 404

For JSON `POST /images/generations` and `/images/edits`, check the diagnostic
stage and attempt count. On older builds `intent_ingress` with
`routing_endpoint_unsupported` and zero attempts means the local gateway rejected
the operation; it says nothing about the supplier. Load the updated backend
before retesting. No Codex reconfiguration is required.

Both `/intent/v1` and `/backend-api/codex` accept the standalone Codex requests,
including edits with inline image data. They consume an optional `client_version`
locally, retain the supplier's own URL parameters and keep the image model in
the JSON body. A managed conversation uses its selected route and bound member
when available, otherwise the group's prepared order. Temporary sessions stay
on their own group. Native official sessions use Codex's own credentials. These
requests are not retried against another supplier.

If an upstream attempt returns 404, verify that the selected supplier supports
the corresponding Images API path and that the account can use the requested
image model. Chat support alone is not sufficient. Opaque full URLs cannot be
used to infer image endpoints. Gateway keys bound to the Agent still disallow
standalone image operations. Do not share credentials, prompts or image data
when reporting an issue.

## Codex reports a missing reasoning item after switching models

`Item with id 'rs_…' not found` with `store=false` means the destination cannot
resolve a reasoning item carried from earlier turns. A model change inside the
same conversation can carry a translated ID or another model's native state.
The conversation's visible messages are separate from that internal state.

Official Codex forwarding removes nonportable, unsealed reasoning before sending.
Native and managed Responses paths can also remove the exact reasoning item
named by an HTTP 400/404 rejection and retry, up to three times. Messages, tool
calls/results and compaction checkpoints are retained. Valid native seals and
explicit stored history are preserved during initial filtering. Security-bound
history cannot be weakened to permit a retry. The proxy does not enable server
storage to work around the failure.

See the [replay diagnosis and verification record](qa/2026-11-17-codex-reasoning-replay.md).

## Codex native routing reports HTTP 401

Native Codex forwarding follows Magpie revision
[`4869d0c`](https://github.com/yetone/magpie/tree/4869d0c9665e1a815fee3a1a4d67a575e0baab93).
Each request uses the authorization and workspace headers supplied by Codex.
Forwarding does not require a local credential binding, ownership receipt,
client-version allowlist, token fingerprint, or periodically renewed lease.
Codex owns its native sign-in and can refresh it after an upstream HTTP 401.
Account changes and token rotation take effect on the next request.

Earlier builds could generate `401 routing_native_unavailable` locally when a
five-second lease expired or its background reconciliation failed. A temporary
authentication-file rewrite, a configuration change, or waiting for a switch
lock could leave that authorization revoked until an explicit reconnect.
That additional authentication mechanism has been removed.

Native model discovery also follows Magpie: account-scoped lists are fresh for
one minute, concurrent callers share one fetch, stale lists return immediately
while refreshing, and a cold caller waits at most three seconds while the
background fetch can continue for thirty seconds. Ordinary upstream HTTP 401
and 403 responses reach Codex so it can renew its sign-in. A model-list HTTP 401
that explicitly identifies a revoked sign-in falls back to the available model
catalog so managed models remain visible; it is not retained as a permanent
authentication failure. Native generation requests still receive the upstream
authentication response. An incomplete sign-in file is an unknown discovery
state and does not change an established native connection.

These changes apply to the shared macOS and Windows forwarding code. Loading
the corrected backend is required; editing the source does not update an
already running application.

## Codex interleaves native models and managed model aliases

When Codex keeps its native ChatGPT sign-in beside a VaryAI connection, model
discovery follows Magpie's `CodexListedBeside`: an official direct model already
listed by the native backend is not offered again under a managed alias.
An official model available only through another account remains listed.
Routing groups and other providers remain separate entries even when their
display names match. Existing alias mappings remain executable for saved chats.

The merge follows Magpie's `codexMerged` and `FitOwn`: native entries and remaining
managed entries are ordered together, hidden entries go last, and priorities are
numbered consecutively. Native models remain in the first 100 entries read by
the desktop picker. This replaces overlapping independent priorities and does
not introduce a separate native/managed grouping feature.
Use the corrected backend and refresh model discovery.

## Codex shows numbered provider names or interleaves provider models

Provider names are checked for uniqueness when creating, copying or renaming
them, after trimming outer whitespace and ignoring case. Editing keeps the
current provider's ID excluded, and an unchanged normalized name remains valid
even when historical duplicate names exist. If the editor reports a conflict
immediately on opening an unchanged name, load a build with the corrected
frontend validation. Giving old duplicates distinct names also makes their
models easier to distinguish. The shared picker and Agent catalogs use
those supplier names to distinguish identical model names. Existing duplicate
sources retain a readable fallback until renamed; no provider is reassigned or
deleted automatically. After a rename, refresh the client's model discovery if
it still shows a cached label. Saved request aliases remain valid.

Older VaryAI catalogs derived request model IDs from display labels. Removing
Chinese characters could make different providers collide and add numeric
suffixes to otherwise distinct labels. Model or provider renames could allocate
another ID. The corrected Codex publication follows Magpie's default labels:
`Model · Provider`, with a provider ID or full entry ID appended only when full
labels match without regard to case. Request IDs use `provider/model`, saved
groups use `group/id`, and discovered groups keep `auto/model`. Previously
published IDs remain hidden compatibility entries for saved conversations.

Provider models stay consecutive in the saved provider order and retain the
vendor or selected model list order. Selecting a default does not reorder the
picker. Names are displayed as configured, without account-source abbreviations
or numbered personal sources. Native model merging continues to follow the
ordering rules above. There are no additional provider section headings.
Load a build containing the backend fix and refresh the connection's model list.
The behavior reference and its scope are recorded in
[the routing reference notice](../third_party/routing-reference/NOTICE.md).

## Claude Desktop repeatedly retries an official Codex model

A `502 routing_upstream_rejected` can hide an upstream HTTP 400 when Claude
Desktop's Anthropic request is converted for an official ChatGPT/Codex account.
Claude includes `metadata`, including `user_id`, on ordinary turns. The official
Codex endpoint rejects that field, even when the same model completes a request
without it. Retrying the unchanged request repeats the rejection.

The official conversion path omits this unsupported field. Native Anthropic
requests retain their metadata, and other Responses providers keep their
existing behavior. This matches Magpie's separation of Anthropic metadata from
its Responses projection. Sign-in alignment and a successful model catalog
fetch do not establish compatibility of the inference request.

Tool-bearing turns can also fail when an Anthropic function declares
`defer_loading: true`. The official Responses endpoint requires its native
`tool_search` contract for deferred functions. Claude Desktop's client-side
`ToolSearch` function does not establish that contract, so a minimal model probe
can succeed while an ordinary conversation repeatedly receives HTTP 400.
As in Magpie's `responsesTool`, translated Responses function definitions omit
`defer_loading`, making those functions available immediately while preserving
names, schemas, explicit strictness and tool choice. This applies to the shared
Responses builder, including other Responses providers. Anthropic-to-Anthropic
requests retain deferred loading. Tool references remain available in converted
history, and native Responses requests retain their native tool-search contract.

Source changes require the corrected backend to be loaded before the live
Desktop request can succeed. Do not clear credentials or history to work around
this conversion bug. Verify a complete reply and terminal stream event with
Desktop's request fields, rather than only an HTTP 200 from a minimal probe.
See the [diagnosis and verification record](qa/2026-11-09-desktop-codex-metadata.md).
The deferred-tool and picker-order follow-up is recorded in
[the November 10 verification record](qa/2026-11-10-desktop-deferred-tools-and-codex-picker.md).

## Codex receives HTTP 400 from Gemini with search and functions

Codex includes both native search and function declarations even on a greeting.
A Gemini upstream can reject this combination with `routing_upstream_rejected`
when the converted request omits `toolConfig.includeServerSideToolInvocations`.
A successful tool-free request does not validate this case. This upstream 400 is
separate from the local `409 routing_unknown_continuation` history check.

The corrected Gemini converter enables server-tool context circulation and uses
`VALIDATED` for automatic function choice when both tool kinds are present. It
keeps search, function schemas and explicit function constraints. It also handles
the resulting server-side search call/result parts and restores their native
state only to matching history in the same provider/session scope. Merely adding
the request flag without updating response parsing can still break a search turn.

Use the rebuilt backend and verify that a complete Codex turn finishes with its
full tool declarations. With `pnpm dev --no-watch`, source edits and `cargo build`
do not reload the active gateway; an explicit backend restart is still necessary.
Do not clear credentials or conversation history as a workaround for this 400.
See the [verification record](qa/2026-11-06-gemini-tool-combination.md).

## Codex reports `max_output_tokens` on a greeting

Codex sends its operating instructions and tool declarations along with the
visible message. A routing catalog that disables `supports_search_tool` makes
Codex include every connected tool's full definition even on the first greeting.
The reported failure included 259 tools in a 437 KB request, no client output cap,
and an incomplete response without text or usable token accounting.

VaryAI now advertises client tool discovery for Chat, Anthropic and Gemini
conversion routes and official Codex routes. All eligible targets in a group must
support it; unknown native Responses gateways keep the conservative setting.
The conversion retains Codex's discovery description and parameter schema, and
loads the tools returned by a subsequent search. Refresh the connection's model
catalog with the updated backend and use a new conversation to adopt the metadata.

An incomplete response and missing usage alone do not establish the number of
tokens consumed. If the error persists after the catalog refresh, compare the
request's actual output cap, tool count and upstream termination information.

## Codex Chat requests fail with HTTP 400 or 410

HTTP 400 with `routing_upstream_rejected` can also come from Grok rejecting
object parameters referenced through local JSON Schema `$ref` entries. A greeting
still sends Codex's tool declarations, so text-only probes with no tools do not
reproduce this failure. The Grok adapter expands resolvable local references while
preserving constraints and user data. Verify with the complete tool declarations;
removing tools or simplifying every schema does not establish compatibility.

If a new Codex conversation fails with HTTP 400 or 410 and
`routing_upstream_rejected`, check whether the selected upstream uses Chat
Completions. Codex can offer a native `web_search` tool on an ordinary turn.
Older VaryAI builds translate that declaration into `web_search_options: {}`.
Ordinary Chat gateways can reject it with HTTP 400, and Grok's retired Chat
live-search API can reject it with HTTP 410, even when the prompt did not request
search. Reopening the conversation does not remove the declaration. A gateway
can support both Chat and Responses yet reject this Chat parameter.

The corrected Chat converter omits optional hosted-search declarations while
preserving function tools, schemas, prompts, reasoning and stream completion. It
does not downgrade requests that require search as their only tool. Use a
supported native-search protocol, such as Responses, when native web search is
required. Native Chat requests are still passed through without this conversion.
Do not change credentials, model names or unrelated security controls to work
around this error.

A separate HTTP 400 can occur when a Chat gateway rejects the `strict` flag in
function-tool definitions. Removing an optional search declaration alone does
not fix that refusal. Like Magpie's generic Chat builder, VaryAI omits this flag
when translating tools to Chat while preserving the full parameter schema,
including `required` and `additionalProperties`, tool choices and function names.
Both ordinary conversion and the prepared DLP conversion apply this rule. Native
Chat passthrough and native Responses retain their strict flags. Generic Chat
conversion cannot promise server-enforced strict outputs; use a supported native
protocol when that guarantee is required. No source protocol or key change is
needed for the Chat compatibility fix.

Codex's `ultrafast` service tier can produce the same HTTP 400 on a Chat gateway
that accepts `priority` but does not support `ultrafast`. When converting Responses
to Chat, VaryAI follows Magpie's capability-based fallback: an unsupported
`ultrafast` request uses `priority` only when the selected target supports that
tier. A target explicitly offering `ultrafast` retains it. This does not alter
native Chat/Responses passthrough, unknown tiers or a target with no supported
fallback. Converted-request rejection logs include fixed diagnostic hints such
as `service_tier`, without upstream text or request values. Match the failing
desktop request's time to that log; a synthetic tier failure alone does not prove
the cause of a separate desktop failure.

Source edits do not change an already running VaryAI backend. The corrected
backend must be built and explicitly restarted before retesting the desktop
conversation. A successful direct request without Codex's tool declarations does
not validate this path. Reproduce with a fresh Codex conversation and verify a
terminal response, not merely HTTP 200 or the first streamed bytes.

If the fixed diagnostic hints contain `messages`, check instruction-role
conversion as well. A Chat gateway can accept `system` at the start yet reject
Codex's `developer` role or a `system` message after an assistant reply. The same
endpoint, key and model can therefore work through Magpie while failing through
an older VaryAI Chat converter. VaryAI now folds initial instruction messages into
the leading system prompt and keeps later updates in place as labeled
`<system-reminder>` user messages, following Magpie's compatibility mapping.
This applies to conversion; native protocol forwarding retains its wire format.
Verify both a new conversation and a followup after a tool result. The generic
`routing_upstream_rejected` code alone cannot distinguish this issue from the
other upstream refusals above.

## An Agent receives HTTP 400 from a WorkBuddy subscription upstream

HTTP 400 with `routing_upstream_rejected` from the WorkBuddy China or
WorkBuddy AI subscription endpoints can mean two different upstream refusals.
Older builds discarded the upstream error body, so both surfaced as the
generic code. The adapter now reads a bounded error body and classifies the
upstream's fixed numeric code:

- `400 routing_upstream_channel_restricted` (upstream code `11128`) — the
  subscription endpoint declined this client channel. Use a supported client
  for the subscription or select a provider that accepts the Agent.
- `400 routing_upstream_invalid_parameters_rejected` (upstream code `11133`) —
  unsupported request parameters, usually a tool name outside the upstream's
  `^[A-Za-z0-9_-]+$` grammar or a schema it cannot validate. The adapter now
  maps tool names onto the upstream grammar and completes well-defined schema
  shapes before forwarding; streamed tool calls restore the original names. A
  remaining `11133` means an unsupported shape the adapter deliberately does
  not rewrite — adjust that tool's definition.

Source edits do not change an already running VaryAI backend; rebuild and
restart it before retesting. See the
[WorkBuddy provider guide](guides/workbuddy.md#subscription-upstream-rejection-codes)
for the adapted compatibility rules and what stays untouched.

## Kimi Code desktop update leaves the installed version unchanged

The official Kimi Code desktop download endpoint on `code.kimi.com` redirects to `cdn.kimi.com`. Builds whose updater trusts only the first host can discover a newer version but reject the redirected download before installation. Use a VaryAI build that explicitly trusts both official HTTPS hosts. Archive checksums, application identity, signing team and code-signature verification remain required; do not disable these checks or allow arbitrary redirect hosts.

The source fix does not modify an already running VaryAI binary or update Kimi Code by itself. Until the corrected VaryAI backend is in use, update Kimi Code through its official application update channel.

## CC Switch rejects a shared database as too new

This section concerns historical shared-storage builds. Current VaryAI uses an independent native database pair and keeps its files separate from CC Switch. The historical compatibility baseline was CC Switch v4.0.21 shared schema v23; its portable monolithic export and extension formats are distinct.

An earlier compatibility development build mistakenly added two default-valued `enabled_dsh` columns and advanced the shared file to unreleased v24. Do not delete the file, blindly change `user_version`, or overwrite it with an older backup: that can hide unsupported data or discard newer edits.

For this specific mistake, close **both** applications and stop the development watcher before using the explicit helper. Select the verified v23 backup from before the upgrade under the configuration directory's `backups/storage-split/`. From the repository root, validate without writing:

```bash
python3 -B scripts/recover-shared-v23.py \
  --database "$HOME/.cc-switch/cc-switch.db" \
  --reference /absolute/path/to/verified-v23-backup.db \
  --backup-dir "$HOME/.cc-switch/backups/shared-v23-recovery"
```

Only after validation succeeds, repeat with `--apply`. The tool backs up the current file, verifies the complete reversed schema against the reference, checks that the new columns contain only defaults, and uses an exclusive transaction with integrity checks. It retains current data rather than restoring old rows. A failure stops or rolls back the change; preserve the recovery backup. Rebuild VaryAI with the released-v23 fix before starting it again, or an old development build can repeat the unwanted upgrade. Recovery is not applicable to other future schemas or databases with v24-specific data.

## Independent storage recovery cannot complete

New VaryAI installations create independent empty storage. Configure providers and resources in VaryAI or restore a VaryAI backup. There is no old VaryAI installation-upgrade workflow.

Historical files named `cc-switch.db` or `vary-ai.db` inside the actual default `~/.varyai` directory are retained. They do not require deletion, renaming or a directory change: VaryAI opens its own `varyai.db` / `varyai-ext.db` pair beside them without converting their contents. Actual CC Switch source directories and aliases remain invalid native destinations.

A missing configured native data directory opens recovery: reconnect it, choose another native directory, use the default root or explicitly create empty storage. Device settings and accounts remain under `~/.varyai`. Native pair mismatch requires a matching pair or a portable restore, not an arbitrary extension file. See [storage and recovery](architecture/storage.md).

Configure cloud accounts and the initial sync direction independently. VaryAI uses its own remote namespace and does not transfer old application credentials or remote state.

## A new installation cannot enable client routing

Existing native client configuration remains in its original directory after VaryAI data separation. If a previously working client suddenly appears unconfigured in a development test, check the resolved client directory first. `CC_SWITCH_TEST_HOME` redirects client paths as well as VaryAI data; an empty temporary home will hide the original client files. Use private copies or existing-client fixtures instead of interpreting this as a production migration requirement.

For a genuinely absent client configuration, add or import a provider and apply it on Home, or initialize the client before enabling routing.

Claude, Codex, Gemini and Grok Build show setup guidance when native configuration is missing, without starting the gateway or creating a live backup. Other integrations also require supported models, native product configuration, connection consent or certificate trust. Follow the [per-agent prerequisites](guides/provider-routing.md#routing-prerequisites-on-a-new-installation). Empty synthetic files used in isolated tests are not installed for ordinary users.

## A desktop tool has not loaded its connection changes

Claude Desktop and WorkBuddy can retain the model catalog they read when starting. On macOS and supported Windows installations, a running copy older than VaryAI's last configuration change offers **Restart** in Tools. Save work and confirm the dialog. macOS requests a normal quit and leaves a refused quit for you to resolve. Windows first asks windows to close, then can end verified remaining application processes, including a tray instance, before reopening the same installation. WorkBuddy domestic and international builds use their own application identities on both platforms.

The restart action also remains available after disconnecting while a running copy still holds the previous connection. VaryAI uses private timestamps and file fingerprints to show configuration freshness; these do not gate a confirmed manual restart. Configuration repair, restart and successful upstream inference are separate states. A configured row still needs a message in the tool and a corresponding request in Statistics for validation.

The Codex connection belongs to the ChatGPT desktop app in the reported installation. This ChatGPT build uses the `com.openai.codex` bundle identifier. A confirmed manual restart closes and reopens the verified running application bundle, including `ChatGPT.app`, rather than launching a terminal CLI or only replacing its internal service. A current application can still be explicitly restarted; launch age alone does not invalidate the user's confirmed request. For all confirmed desktop Agent restarts, connection ownership, configuration fingerprints and freshness do not gate the operation. The verified target process and installation are still checked to avoid quitting or opening another application. Automatic route-change handling remains separate from this manual whole-application restart.

On macOS, restart waits for the original process to exit even if the system already marks its application as terminated, then requests a fresh launch of the same bundle. Success requires a new verified application instance within 20 seconds; a successful `open` command alone is insufficient. Windows also waits for the application to return. A confirmed Codex restart immediately enters this whole-application path, even when tasks are running or an automatic configuration refresh is waiting for idle. The confirmation explains that running tasks will be interrupted and unsent drafts may be lost. The row stays busy until the native restart finishes and reports quit refusals or relaunch failures instead of treating a queued request as success. Verified application process identity checks still apply; manual restart does not require unchanged connection configuration. If the application quits but does not return, reopen it manually and report the restart failure; a changed or unidentified installation is never replaced with a guessed launch target.

Confirmed manual restarts read the current process state instead of asking you to refresh the Agents page. If a supported desktop has stopped, VaryAI opens its verified installation and waits for it to return. Process changes before quitting are resampled a bounded number of times; an already verified replacement after the original exits does not need another launch. The confirmation closes when you proceed, and errors appear on the Agent row without blocking navigation. Internal state-change diagnostics are not displayed. Quit refusals, unverified targets and launch failures still report an operation failure.

Automatic Codex configuration refreshes continue to wait for idle, including the existing quiet period after a request and conservative handling of unreadable activity records. Their waiting status keeps **Restart** available for an explicitly confirmed immediate restart. A running Codex instance is not itself proof that a task is active.

For unsupported or unidentified installations, fully quit and reopen the tool yourself. CLI tools read changes in a new process or session. TRAE uses its own acknowledged bridge delivery and cleanup; follow its pending-bridge guidance and use **Apply again** to retry delivery. A pending bridge alone is not evidence that restarting would fix it.

## Agent requests fail after quitting and reopening VaryAI

Closing the window with **Minimize to tray on close** enabled leaves the gateway running. Completely quitting VaryAI stops forwarding. Requests interrupted by shutdown must be retried; reopening VaryAI cannot resume a partially received response stream.

Startup resumes saved shared Agent connections, including connections suspended during normal exit and the international TRAE bridge. Codex retains its private local connection credential, historical model-name mappings and published catalogs across shutdown. After VaryAI reopens, an already running Codex session can send its next request without restarting Codex. New sessions can also use the restored connection. Deleted models, invalid upstream login and externally changed configuration still require their usual recovery actions.

To reset a local routing key, including after suspected disclosure, **Disconnect** the affected Agent and then **Connect** it again. Reload the client if it still sends the revoked credential. This is different from normal shutdown or a catalog refresh. Codex keeps historical model mappings but does not accept the old key. The saved identity alone never enables forwarding or reconnects a disconnected tool at startup.

If Codex reports `503 routing_catalog_stale`, VaryAI has withdrawn an unavailable catalog. Wait a few seconds and retry the turn. Background recovery retries three times and runs again on the next routing catalog change. If the problem persists, check for a missing model, an external provider change or an invalid configuration before reapplying the connection. `401 routing_session_expired` instead means the local credential was not recognized or the temporary session expired. Neither error requires deleting conversations or changing upstream credentials.

## WorkBuddy reports an unsupported cross-protocol field

A `400 Unsupported field in cross-protocol request` from local routing means the request could not be converted before contacting the provider. WorkBuddy sends Chat Completions requests, including local conversation markers and optional reasoning controls. Use a build that handles these markers during conversion and preserves explicit reasoning and verbosity controls for a Responses upstream. An explicit `reasoning_effort: "none"` also disables reasoning when converting to Anthropic or Gemini.

Reload the updated VaryAI backend, leave WorkBuddy routing enabled, and retry the message. Ordinary Chat forwarding and official WorkBuddy traffic retain their native payloads. Unsupported protocol semantics still produce an explicit error rather than silently dropping model settings or tool data.

## An Agent returns HTTP 409 after a model catalog refresh

`routing_unknown_continuation` is generated by the local router before contacting
the provider. Earlier builds included `modelCatalog` in the destination identity,
so updating model discovery, capacity or reasoning-level metadata could invalidate
an otherwise unchanged conversation and its observed tool calls. The shared
identity was used by Claude Code/Desktop, Gemini, Pi, WorkBuddy's two editions,
Qoder, Kimi, Qwen, OpenCode, Grok Build, OpenClaw, Hermes, ZCode, DeepSeek Harness,
T3 Code and both TRAE editions. Codex replay handled some missing records but
could still lose its original affinity.

Catalog-only updates now retain the same in-memory and persisted ownership. The
fix applies to the shared Rust backend on every supported platform; load the
updated backend before retrying. Changed accounts, credentials, endpoints,
protocols, models, fixed reasoning settings and other request settings still
require their existing continuation checks. Unknown or conflicting tool owners
and opaque state do not gain permission through a catalog refresh.

Compatible records from older builds migrate when their complete old fingerprint
still matches the current configuration. A record already invalidated by an old
build cannot be reconstructed from its hash alone. If that existing conversation
still fails after the update, start a new conversation; deleting the ownership
store or repeatedly retrying does not recover its provenance. See the
[verification record](qa/2026-11-17-catalog-continuation.md) for synthetic coverage
and native acceptance gaps.

## WorkBuddy returns HTTP 409 before any routing candidate appears

`routing_unknown_continuation` is a local continuation ownership rejection, before an upstream request. A saved conversation records its exact destination configuration. Older builds also reject a complete, ordinary text transcript when that configuration changes during a catalog refresh, even though the request contains no server-owned continuation state.

For authenticated WorkBuddy and WorkBuddy AI Chat requests with one selected destination, a complete visible text transcript can now start a fresh scope after a configuration change. The request content is preserved. Tool history, opaque reasoning, signed content and multi-destination routes retain their existing ownership checks. Load the updated VaryAI backend and retry the affected text conversation; restarting WorkBuddy alone does not update the gateway's validation logic.

## WorkBuddy repeats a model name inside one menu entry

Older connection receipts can retain a request ID such as `Example model · old-source:Example model · Supplier`. Refreshing only the separate display name leaves that historical ID in the native configuration, where a client can still display it. WorkBuddy and WorkBuddy AI now publish their current source-qualified labels as picker IDs and explicitly use those IDs for model discovery. Historical aliases remain routable for existing conversations but do not create additional picker rows.

After loading the updated backend, refresh the Agent connection configuration and let WorkBuddy reload its model list. Models with the same upstream ID from different saved suppliers remain separate entries, each labeled with its supplier name. A routing-group entry also remains separate from a direct supplier entry.

## Local proxy port conflicts

The local proxy normally listens on `127.0.0.1:15722`. An existing application instance can cause `address already in use` errors. A second launch can also foreground the existing instance and exit because the application uses a single-instance plugin.

On macOS or Linux, identify the listener:

```bash
lsof -nP -iTCP:15722 -sTCP:LISTEN
```

Quit Vary AI normally from its tray menu before restarting. Confirm which process owns the port before stopping anything. For automated tests, use temporary configuration directories and dynamic ports instead of interfering with a running application.

## Gemini routing is enabled but no requests reach the gateway

VaryAI writes Gemini routing variables to `~/.gemini/.env`. Gemini CLI 0.66 loads a single environment file: a nearer project `.env` can prevent the global Gemini file from loading, even when the project file contains no Gemini variables. Environment variables inherited from the shell also take precedence. Restart the CLI after changing its routing configuration.

With Gemini API-key authentication selected and the default VaryAI listener running, exit the existing Gemini session and test from the same project with explicit routing variables:

```bash
GOOGLE_GEMINI_BASE_URL=http://127.0.0.1:15722 GEMINI_API_KEY=PROXY_MANAGED gemini
```

Use the configured listener address if it differs. `PROXY_MANAGED` is the local takeover placeholder; the gateway obtains the upstream credential from the selected provider. This command applies only to the new process and does not overwrite the project's `.env`. Send a small synthetic prompt and verify that a Gemini request appears in VaryAI. A successful direct gateway probe establishes forwarding, but does not establish that the CLI loaded its routing configuration.

## Proxy request errors

Inspect the relevant status code and sanitized logs. Current logs use `~/.varyai/logs/`; historical logs may remain in `~/.cc-switch/logs/`. Use the application's diagnostics to locate the active file.

For a generic Gemini `INVALID_ARGUMENT`, compare the `GeminiRequestShape` entries for the affected clients. These entries record message and function counts, parameter formats, and output-token ranges without model names, prompts, tool names, schemas, or argument values. The summary helps identify request differences; it does not establish which field the upstream rejected.

### Codex native request decoding and body limits

Current intent routes report `routing_request_conversion_failed` (HTTP 400)
when VaryAI cannot convert the client request before sending it to the selected
upstream. `routing_conversion_misconfigured` (HTTP 502) points to a route
configuration that VaryAI cannot execute. `routing_response_conversion_failed`
(HTTP 502) means VaryAI could not convert an upstream reply while preparing the
client response. These codes use fixed messages and omit request and reply content.

Converted Responses requests support `tool_choice.type = allowed_tools` for
named functions and custom tools, including namespaced tools, and for web
search on supported targets. The converter narrows the offered declarations
while retaining prior tool calls and results. A required list must select a
tool the destination can offer. Native Responses forwarding preserves the
original tool declarations and allowlist.

If switching a Codex/ChatGPT desktop conversation to a Chat, Anthropic or Gemini
upstream returns `routing_conversion_unsupported` even before the model replies,
check that the build supports desktop page-context notifications as well as tool
search. Desktop can include `agent.codex_apps_*` outputs without a tool-call ID
even when no Page is selected. Older converters reject these notifications as
malformed tool results. Compatible builds retain their content as user-level
context and preserve normal tool-call validation.

Vary AI's local proxy does not impose a request-body size limit on any incoming client route (global Axum `DefaultBodyLimit` is disabled, and `/intent/v1/responses`, `/intent/v1/responses/compact`, `/backend-api/codex/*`, `/connections/*`, `/gateway/*`, `/pi/*`, `/workbuddy/*`, `/qoder/*`, `/agents/*`, `/upstream/*`, and direct endpoints read and decompress client request bodies without a local byte cap). Earlier builds enforced per-route local caps (8 MiB on intent/connections, 32 MiB on Pi, 100 MiB on WorkBuddy/Qoder/native client routes, and 200 MiB on global/gateway/Codex native ingress) that could reject screenshot-heavy conversations and their compaction requests with HTTP 413 `routing_body_limit` even when the latest user message was short. If you receive HTTP 413 now, it comes from the upstream provider or gateway (for example nginx `client_max_body_size`); reduce attachments or tool output, compact the conversation, or raise the upstream limit.

Pre-forwarding body errors on native Codex ingress now reflect transfer or compression failures only: HTTP 400 with `routing_invalid_encoding` distinguishes `unsupported_encoding`, `decode_failed`, and `body_read_failed`. For a decoding or transfer failure, retry and check the client version and any intermediary that modifies request compression (supported encodings: `gzip`, `deflate`, `br`, `zstd`).

The message, JSON `error.request_id`, response `x-request-id` header, and `NativeRequestBodyRejected` log entry share a locally generated request ID. Search the active log for this ID to correlate a report. JSON `error.details` and the log include the fixed source `varyai`, endpoint, read/decompression stage, failure reason, sanitized encoding, and received byte count when the complete body was read. Unknown encodings are labeled `unsupported`; body-read failures have no complete received byte count. These diagnostics exclude request content, credentials, raw header values, and decoder error text. A rejection at this stage does not reach the upstream and has no upstream request ID.

### HTTP 404: endpoint or protocol mismatch

An upstream that implements `/v1/chat/completions` may not implement `/v1/responses`. Check the provider's configured API format and base URL. When the upstream requires Chat Completions, select the matching conversion/routing mode supported by that client integration. Confirm the resulting endpoint with a synthetic request. Changing a model name alone does not add an unsupported API endpoint.

Protocol detection uses a bounded 1,024-token output budget so reasoning models can finish thinking before returning the short test answer. Older 128-token probes could receive only reasoning with `max_tokens` or `incomplete`, even when authentication and the API format worked. Detection still requires the exact test answer and normal completion; a truncated response never establishes compatibility.

A successful minimal Responses probe does not establish support for every model and native coding-agent input. If ZCode receives an upstream 502, compare the same synthetic request with another model on that gateway. Current company acceptance passes with GLM while the reported Qwen model can fail on ZCode's full input despite accepting a minimal message. Preserve the original protocol parameters when diagnosing this difference; record the model ID and a sanitized status, without credentials or raw client input.

### Model discovery fails while another client reaches the same provider

A TLS connection can close before the provider receives an HTTP request or
checks the API key. A generic model-list failure is therefore not evidence of
invalid credentials. Compare the same endpoint and authentication, then separate
TLS handshake failures from HTTP authentication and response-parsing errors.

Discovery, protocol detection, and both forwarding transports now share an
explicit TLS provider with TLS 1.3 hybrid `X25519MLKEM768` key exchange, alongside
classical groups and TLS 1.2. Its modern ClientHello differs from older
platform-native TLS and ring handshakes, including the offered key shares.
This resolves reproducible early connection closes on affected provider or
network gateways; it does not establish that a gateway requires hybrid key
exchange, since it can still negotiate a classical group. The shared configuration
keeps certificate and hostname verification enabled and loads both native system
certificates and Mozilla roots. Session tickets remain cached, but a previous
classical negotiation does not replace the next connection's initial hybrid
key shares: affected gateways can close that shorter, cached-group hello too.
Proxy choices, redirect restrictions, headers, and API protocols
retain their existing behavior on macOS and Windows.

Load the updated backend before retrying model discovery. Changing a base URL,
replacing a valid key, disabling certificate checks, or manually adding a model
does not repair a TLS handshake failure. A successful model list still requires
a separate inference check for the selected model. See the
[TLS verification record](qa/2026-11-17-provider-tls-compatibility.md).

### Gemini model discovery fails with a valid API key

Select **Gemini Native** for a Google Generative Language API key. Model discovery uses the `x-goog-api-key` header, not a Bearer token or a generated `key` query parameter. For `https://generativelanguage.googleapis.com`, it requests `/v1beta/models`; base URLs ending in `/v1` or `/v1beta` are normalized while gateway path prefixes are retained. An explicit model-list URL takes precedence.

The catalog reads `models[].name`, removes the `models/` resource prefix, and follows `nextPageToken` on the same endpoint. Results are sorted and deduplicated. Repeated tokens or more than 100 pages fail rather than silently returning an incomplete catalog. Switching protocols refreshes the discovery catalog. Other protocols retain their existing model-discovery authentication behavior.

Fetching the catalog does not generate model output. If discovery still fails, check the HTTP status, API restrictions, and network connectivity without publishing the API key. A successful catalog request does not establish access or quota for every inference model.

### HTTP 503: unavailable model or channel

Check the upstream error and the models available to the account. Fetch the provider's model list when supported, review the imported catalog and default model, and select an available model in the client. If the gateway supports model mapping, map only to an actual available target. Check account quota and routing rules as well as model spelling.

### HTTP 413: request too large

The upstream reverse proxy or provider can reject a request even when it is below the local proxy's limit. Reduce oversized attachments and pasted logs, or compact the conversation using the client's supported command. Operators of an upstream gateway should check its documented body limits before changing them. A local setting does not override the provider's limit.

## Native routing returns the generic processing error

With reversible DLP enabled, a supported native route can return HTTP 500 with `proxy_processing_failed` and `The local proxy could not process the request. Please retry.` The client message is intentionally fixed; the cause is recorded only in safe internal diagnostics.

Common causes on the enabled routes:

- **A signed unit needs editing.** Anthropic `thinking` signatures, `redacted_thinking` blocks and Gemini Parts carrying `thoughtSignature` are immutable. If a rule or an authorized reference would have to change text inside one, the request is refused with HTTP 400 and `dlp_restore_unsupported` instead of being rewritten. Remove the signed content, or disable reversible DLP for that provider.
- **Unsupported Gemini framing.** Only `:generateContent` (without `alt` or with `alt=json`) and `:streamGenerateContent?alt=sse` are restored. On a direct native route, any other framing is refused with HTTP 400, `dlp_restore_unsupported` and a message listing the supported routes. `countTokens`, model listing, duplicated or bare `alt` keys and other methods are refused the same way when a rule matches.
- **An answer that cannot be delivered.** An answer containing no local placeholder is passed through unchanged, including `MAX_TOKENS`, media Parts and upstream safety blocks: such an answer needs no restoration, so it is not an error. The same applies when restoration itself cannot complete on such an answer, because the forwarded body already equals the restored one.
  If the answer does contain placeholders that could not be restored safely, or it could not be verified, the client receives HTTP 500 with `server_error` / `proxy_processing_failed` and the fixed message `The local proxy could not process the request. Please retry.` A streaming Anthropic client gets one fixed `event: error` frame and a streaming Gemini client one fixed `data: {"error":...}` frame carrying the same generic code, so the failure is never a silently broken stream. An upstream HTTP rejection keeps its own status instead and is described in the next section.

  The client projection deliberately names no cause: a restoration limitation is not a DLP-module fault and an unresolved placeholder is not something the caller can fix. The failing stage and reason stay in sanitized diagnostics; see the diagnostic section below. This is deliberately different from a request that was never sent: request-side refusals report HTTP 400 with `dlp_restore_unsupported` (see the signed-content cause above), so a 400 means "fix the request" and a 502 means "the answer could not be delivered".

- **Vendor history normalization.** Native Anthropic requests to MiMo/DeepSeek endpoints that contain signed tool history are refused rather than having their signatures stripped. Unsigned histories keep the previous normalization.

If the same request succeeds with DLP disabled, the failure is related to DLP processing: check the causes above first, then capacity, payload budget or internal processing failures. Do not disable the rule globally to work around it.

## Upstream inference HTTP errors

The gateway returns the last upstream HTTP rejection when routing stops. For example, a direct model can try Chat Completions, Responses and Anthropic Messages at the same provider. If the last HTTP response is a 429 and a later attempt disconnects before receiving headers, the client receives the 429 and any safe upstream `Retry-After` header. Ordinary error bodies are returned byte for byte after safety checks. A body that exceeds 1 MiB, cannot be checked, or contains private data is replaced with a fixed detail while preserving the upstream status. When no upstream HTTP rejection is available, the proxy returns HTTP 503 for a connection failure, 504 for a timeout, or 500 for a local response-processing failure. An upstream HTTP 502 is relayed as 502.

### Reversible DLP requests

For an initial non-success upstream HTTP response, the proxy preserves the status. A prepared DLP request, including one with no restoration references, uses a separate safety check before returning the body. Safe JSON fields are retained; safe text is wrapped in a JSON error. Sensitive values are redacted and unsafe object keys are removed. This is a JSON error even when the client requested streaming, not a successful SSE response. Ordinary Codex upstream errors no longer receive a local-failure prefix or added provider, model or endpoint details.

If reading, decoding, privacy checks or capacity limits prevent a safe return, the response keeps the upstream status and uses `type=upstream_error` with `code=upstream_error_body_unavailable`. Its message includes only the status and a fixed failure category, such as `body_read_or_decode_failed`, `body_safety_failed` or `body_read_timeout`. This fallback does not establish why the upstream rejected the request. Earlier versions always withheld the body; still older versions could replace the status with HTTP 502 and `dlp_restore_failed`.

The client-only safety-checked body is not reused in diagnostics or request-error summaries. Internal accounting retains the actual attempted provider and status without adding those private details to the client error. Prepared DLP errors do not retry or fail over, restore error text, or publish completion authority. A later independent request is not locally blocked merely because that completion record is absent, although the provider can still return its own error. A local HTTP 500 with `server_error` / `proxy_processing_failed`, or a failed 2xx success validation, is a different failure and is not evidence of an upstream HTTP rejection. Nearby timestamps alone do not link two failures to one request.

Error-body handling limits raw and each decoded layer to 1 MiB, bounds source indexing and cumulative inspection work, and checks loop deadlines. Encoding inspection covers selected JSON escapes, Base64 and percent-encoded forms; it does not guarantee detection of arbitrary encodings or private data absent from the available safety context. Synchronous decoder calls are not forcibly preemptible by the asynchronous timeout, and these limits do not prove a total-memory bound for decoder-internal allocations.

Use the status and any safe reason to guide investigation: check authentication for 401/403, request/protocol compatibility for 400/422, quota for 429, and upstream availability for 5xx. Neither status nor fallback category proves the root cause. Report only sanitized categories, checkpoints and synthetic reproductions; do not share raw upstream bodies, references, prompts, tool arguments or credentials.

## Placeholder literals and restoration authority

In protected requests and successful responses, a placeholder is replaced only when it is complete, valid and authorized by the current request's restoration lease. Malformed, partial, unmapped or unauthorized placeholders remain literal text; their appearance alone does not cause a context error or grant access to a mapping. Request literals still undergo independent DLP inspection, including blocking rules. Tool arguments must still be valid protocol JSON.

Streaming restoration buffers only a bounded possible placeholder suffix across chunks. A partial suffix is released unchanged at a valid field or response boundary. This does not synthesize a completion event, permit tool execution, or authorize a follow-up request. Explicit continuation dependencies, binding checks, tool-completion evidence, snapshot consistency and resource limits remain enforced. Initial upstream HTTP error bodies use the separate safety path described above, not this restoration path.

After verified completion, tool continuation accepts the original exact snapshot and a bounded set of exact delivered snapshots under the same binding and completion record. This includes restored arguments and validated complete SSE argument carriers whose raw text was preserved. JSON-equivalent spellings that were not delivered do not gain continuation authority. Missing completion evidence, changed tool identity or reasoning, and binding mismatches do not acquire continuation authority; budget failures remain rejection boundaries. Missing memory-only records at the HTTP boundary follow the non-blocking degradation described below.

Exact delivered-message proof supports text inspection; it does not by itself make unrelated, fully paired readable tool history depend on a prior completion. Recorded tool identities still require strict completion checks, even when their name, arguments, reasoning or one identity field changes. Identity-only candidates do not prove changed text. Authorized restoration references, explicit continuation and opaque dependencies retain their independent checks.

When readable history mixes a recorded tool continuation with unrelated, fully paired calls, completion checks apply to the recorded calls only if the original input is unchanged and has no authorized restoration references, explicit continuation or opaque dependencies. Cache-enriched or otherwise changed input keeps the full witness requirements. Once selected, a strict completion obligation cannot be removed by later eviction of optional delivered-history records. Independent DLP inspection, actual-binding checks and exact completed snapshots still apply.

Inside decoded function-call JSON arguments, business keys named `encrypted_content` or `encrypted_reasoning` are tool data, not protocol continuation dependencies. Their values still undergo DLP inspection and reference checks. Actual encrypted fields on protocol history items, explicit continuation, authorized restoration references and recorded tool calls retain their independent completion requirements; JSON parsing and resource limits are unchanged.

Restarting the application or evicting memory-only history can remove completion records needed to restore old placeholders or reconstruct guarded tool history. The HTTP recovery boundary now continues without that authority instead of interrupting the conversation. Old placeholders can remain literal and old cached tool details can be unavailable; neither outcome fabricates a completion record or grants restoration permission. Ordinary text is still inspected, and an actual provider rejection of a stale cursor is preserved. Use fixed internal checkpoint categories and synthetic reproductions for diagnosis without publishing placeholder values or private content. Source tests do not update the running application.

## Codex stream fails during reversible DLP restoration

An HTTP 200 can start a stream that subsequently fails. For protected native Responses streams, look for `response.failed`, `error` or `response.incomplete`. Vary AI checks the upstream error fields for private data before returning them. For `context_length_exceeded`, shorten the conversation or start a new one. For `rate_limit_exceeded`, wait before retrying. The incomplete reason `max_output_tokens` indicates an output limit. A long conversation alone cannot establish which event occurred.

When safety checks cannot return the upstream details, the proxy uses a recognized protocol code or reason with fixed content where possible. Otherwise it reports `upstream_error_body_unavailable`. Diagnostics record the event kind, a fixed category and whether the safety check succeeded. Older logs with only `stage=sse_event` cannot identify the upstream cause.

For a routed stream, the request log shows the failure category above the initial HTTP status. A context limit can therefore appear above `HTTP 200`. The status used for failure statistics reflects the final outcome. Vary AI records context limits as 400, rate or quota limits as 429, and output limits or filtering as 422. A local restoration failure records 500. Interrupted streams, malformed events and missing verification evidence have separate labels even when they share 502. The log keeps usage counts received before failure. Historical rows retain their original status.

Local validation failures use the generic client projection. Buffered JSON errors use HTTP 500 with `server_error` / `proxy_processing_failed` and `The local proxy could not process the request. Please retry.` SSE uses `response.failed` with the same error and neutral `resp_proxy_failed` ID, even if reasoning was already visible. The failure does not identify a particular upstream model or protocol defect. A request audit entry with `redact_restore` records the request action, not proof that the final outbound payload was redacted or the complete response was restored.

One reproducible Chat Completions conversion defect was treating `tool_calls: []` as the start of a real tool call. This prematurely closed reasoning, so later reasoning deltas failed consistency validation. The converter now ignores empty tool arrays as boundaries while preserving real tool boundaries and strict response validation. Synthetic regressions cover ordinary and inline reasoning, a placeholder split across reasoning deltas, restored text/tool arguments, and protected tool-follow-up preparation. Missing terminal evidence still prevents tool release and continuation authorization.

For an affected session, correlate sanitized timestamps and session identifiers, distinguish an initial HTTP error from a mid-stream failure, and verify outbound redaction, final response completion and follow-up preparation separately. Historical audit hits or partial reasoning cannot establish end-to-end success. Do not publish prompts, credentials or tool arguments, or disable fail-closed checks to hide the error. A running application needs a deliberately rebuilt and restarted version to use source changes; tests do not update it automatically.

### Fixed failure checkpoints

Internal diagnostic builds use fixed stages, for example `stage=sse_snapshot`. The stage identifies the failed check, **not the root cause**. These stages, the internal `dlp_restore_failed` code, and optional reasons appear only in sanitized diagnostics; Agents receive the generic projection above. Failures emit a `[DLP] restoration failure` warning containing only the fixed code, stage and optional reason; normal frames are not logged by this diagnostic.

| Stage                                        | Failed checkpoint                                                           |
| -------------------------------------------- | --------------------------------------------------------------------------- |
| `upstream_guard` / `upstream_timeout`        | Upstream response admission/decoding guard or its deadline.                 |
| `success_validation` / `response_processing` | Success-response validation or downstream decoding/conversion.              |
| `response_encoding` / `sse_init`             | Final response encoding or SSE restorer initialization.                     |
| `sse_read` / `sse_frame` / `sse_eof`         | Stream read, frame parsing/budget/UTF-8, or an unterminated frame at EOF.   |
| `sse_event`                                  | Event structure, including malformed or unsupported errors.                 |
| `token_restore`                              | Token recognition/authorized restoration operation.                         |
| `sse_snapshot`                               | Snapshot, identity, delta/done or final-output consistency checks.          |
| `completion_evidence`                        | Required original-protocol or final-response completion evidence.           |
| `tool_commit` / `context_publish`            | Preparation of buffered output for commit or completed-context publication. |
| `json_restore`                               | Buffered JSON read, parsing, restoration or serialization.                  |
| `unknown`                                    | An unspecialized failure exit; do not infer a more specific cause.          |

Internal token-restoration diagnostics also include a fixed reason. The warning uses only fixed fields, for example `[DLP] restoration failure code=dlp_restore_failed stage=token_restore reason=token_format`. A reason survives outer HTTP/SSE error wrapping and sticky failure; it can also appear with another stage when that stage invokes the same restoration helper. Unclassified `token_restore` failures use `reason=unknown`. Unsupported carriers use the same generic client projection without exposing their internal category.

| Reason                                      | Failed checkpoint or grouped error                                                                                                                                                       |
| ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `token_format`                              | A strict internal restoration operation rejected malformed input. Ordinary request and response placeholder literals do not require strict resolution.                                   |
| `token_context`                             | Request-lease authorization, exact stored category, namespace/generation or storage-context lookup. The diagnostic does not distinguish these checks.                                    |
| `restore_capacity`                          | A restoration scan/reference/count/length limit, payload budget, allocation or copy-capacity failure. Ordinary text without tokens can also reach this checkpoint.                       |
| `arguments_empty` / `arguments_size`        | Empty/whitespace-only tool arguments or arguments over the existing byte limit.                                                                                                          |
| `arguments_json`                            | Tool-argument JSON parsing/validation, including duplicate keys; parser details are not exposed.                                                                                         |
| `arguments_shape`                           | Parsed tool arguments are not a top-level JSON object.                                                                                                                                   |
| `arguments_rebuild` / `arguments_serialize` | Restored argument-tree reconstruction or serialization, including helper errors already collapsed at that boundary. These labels do not imply valid syntax or exclude capacity failures. |
| `arguments_copy`                            | Final argument text conversion/copy checkpoint, when no more specific capacity reason is available.                                                                                      |
| `unknown`                                   | No reliable subreason is available; do not infer one from partial output.                                                                                                                |

Reasons describe rejected checkpoints, not a diagnosis of a past incident. They contain no dynamic upstream error text, tokens, matched text, tool inputs or configuration. Request authorization, fail-closed behavior, original-protocol completion evidence, snapshot consistency, tool commit barriers and completed-context publication order are unchanged.

Before reproducing, explicitly agree how to build and load the new application binary. Source edits and `cargo test` do not update or restart a running application. Prefer a fresh synthetic session. Record the fixed stage/reason from sanitized logs, the model, a sanitized timestamp and whether the failure was an initial HTTP error or followed partial output. If internal diagnostics are absent, first verify the loaded build. Do not send raw upstream errors, tokens, prompts, tool arguments or private configuration. HTTP 200, an audit hit, partial reasoning or an ordinary final reply alone still does not prove end-to-end redaction and restoration.

### Reference-format migration and legacy compatibility

The approved reference-format migration is implementation-in-progress in the current working tree, not a release or live-client acceptance claim. Check the loaded build before comparing sessions. Only newly generated references use the parameterized grammar `rredact-{type}-{token}-ai`: `{token}` is exactly 20 lowercase hex characters, the first 10 bytes of HMAC-SHA-256. The namespace key and internal domain `b'vary-dlp-token-v1\0'` are unchanged. Types are exactly `cn_phone`, `cn_id_card`, `private_key`, `api_token`, `db_conn`, `password`, `infra`, `personal`, `custom` and `mixed`; inner underscores are required. `infra` labels Infrastructure, not only IP addresses. New references occupy `32 + type.len()` ASCII bytes (37–43), not the legacy fixed 31 bytes. See the [token and authorization contract](design/security-dlp-reversible-tokenization-spec.md#token-and-authorization-contract) for category meanings and historical proposal boundaries.

The legacy recognition-only grammar is `vary_<cc>_<token>_ai`, with the known two-character codes `ph`, `id`, `pk`, `ak`, `db`, `pw`, `ip`, `pi`, `cu` and `mx`. Complete legacy references remain recognized but rejected by the lower-level context check; any resulting client processing failure uses the generic 500 projection. They are never rewritten or authorized as new-format aliases, even if their digest matches a current mapping. In strict carriers, damage or incompleteness after a known new or legacy header still rejects. Unknown type/code nonmatches grant no authority.

Request admission and enriched-body checks without a captured restoration lease scan raw keys and values first, then additionally decode only `arguments` strings containing a backslash on actual `function_call` items in the top-level `input[]` array. The existing prepaid `PayloadJson` parser enforces the 1 MiB encoded-size limit and depth/node limits, reserving retained-tree and parser-scratch allocations against the shared payload budget before decoding. Decoded keys and values retain strict reference checks: unleased enriched bodies and disabled gateway/runtime paths reject references; malformed escaped JSON or capacity failures fail closed. Ordinary strings, `custom_tool_call.input` and metadata strings are not recursively JSON-decoded. This inspection grants no authorization and relaxes no budget.

A format migration cannot recover lost or legacy context. Rebuild readable context from trusted original sources under the current policy; do not manually rewrite references, infer mappings from a matching digest, or disable authorization to continue. Keep complete references and digest values out of documentation and reports; describe synthetic tests with parameterized grammar only.

### Exact recognition in ordinary output text

Production restoration recognizes only complete, exact-format references in `message.content[].output_text.text` and its corresponding Responses SSE text events. Malformed, lookalike, unknown-type and field-end incomplete text stays **exactly unchanged**, including unfinished known-header literals: it is not truncated, replaced with a notice or rejected solely for not matching. Scanning continues at nested and later starts after a nonmatch, so it cannot hide a complete reference of either recognized grammar.

A complete new-format match still requires the original request lease, the full stored mapping with exact type/spelling, and current namespace/generation/attempt authority; a matching digest alone is insufficient. An unauthorized complete match still fails, and a complete legacy match is rejected as context unavailable, not upgraded. Request admission and history, tool arguments and inputs, reasoning, refusal, metadata and keys retain strict handling. Original completion evidence, raw delta/snapshot consistency, tool commit barriers, completed-context publication, capacity limits and retry behavior are unchanged.

SSE retains only a suffix that could become a complete reference, bounded at 42 ASCII bytes (maximum new reference length minus one), and releases it unchanged at the validated field boundary if it stays incomplete. Event positions are preserved, but adjacent delta text may be buffered and coalesced; clients must concatenate deltas rather than rely on original chunk sizes. Successful authorized references are restored normally. This behavior does not activate the private whole-field projection below or grant continuation authority to nonmatching text.

Synthetic JSON, native HTTP and Chat-to-Responses SSE tests cover nonmatch preservation, split references, nested/later unauthorized matches, strict excluded carriers, snapshot/completion refusal and context isolation. Migration regressions exercise every supported type and split, the 37–43-byte length bounds, the 42-byte incomplete tail and legacy recognition without alias authorization, without publishing complete reference or digest vectors. From the repository root, use `cargo test --lib --manifest-path src-tauri/Cargo.toml reference_format_migration_` for migration regressions and `cargo test --lib --manifest-path src-tauri/Cargo.toml output_text_exact_` for ordinary output-text checks. These are suggested code-verification commands, not results of this documentation update; they do not update a running application or establish live-client, installer or release acceptance.

### Bounded token-format structure warnings

Production SSE restoration now adds at most one `token_format v=1` warning per restorer, on its first actual `token_format` failure. It uses the existing application log sink with target `token_format_diagnostics` and obeys the application's warning-level filtering; it does not add a capture file, database record, setting or request switch. Successful streams and failures with other reasons do not emit this warning. Existing stage/reason/checkpoint labels are unchanged; client errors use the generic projection described above.

The summary contains only fixed enums, booleans, a sequence counter capped at 255, and byte-length buckets. It keeps exactly four fixed-size recent-event slots, oldest first; unused slots have sequence zero. Unknown event names become `other`. It never retains or logs message text, raw deltas, token markers, matched fragments, tool inputs, content hashes, illegal-character values, session/response/provider identifiers or configuration.

- `site` distinguishes delta splitting/restoration, done-text restoration, supported snapshots, and final text/tool restoration. `carrier` names only a fixed supported field class.
- `shape` groups the first observable defect as `digest`, `suffix` or `incomplete`; `invalid` groups the character as Markdown, whitespace, ASCII, non-ASCII or end-of-input. These are observations of the rejected input, not a second acceptance decision.
- When `boundary_known=true`, `cross=true` means the observed candidate spans the pending-tail/current-delta boundary, and `cross=false` means it does not. When `boundary_known=false`, the boundary was not observed and `cross=false` cannot rule out cross-delta splitting. `partial` identifies the branch that permits a valid partial candidate; it does not excuse the actual failure.
- `input`, `pending`, and recent-event lengths use buckets: zero, 1–7, 8–15, 16–30, 31–63, 64–255, 256–1023, or 1024-plus bytes. Recent entries include `barrier_before` and `structure_known`. Before/after tail buckets describe committed state; a rejected delta leaves the tail unchanged. When `structure_known=false`, its default zero buckets do not establish an empty payload.

Some nested restoration helpers do not expose the failing decoded leaf. Their summary intentionally leaves the shape unclassified (`none`) and may use `carrier=other` or `site=unknown`; it does not scan unrelated metadata or guess from encoded tool JSON. The recent events describe admission order, not necessarily the event whose buffered content failed final validation. Transport/frame failures outside this restorer have no such structure summary. The log cannot reconstruct content or guarantee a precise explanation of a past failure.

The warning is observation only. Ordinary output-text nonmatches follow exact recognition above and do not emit a format-failure warning; strict excluded carriers still do. Authorization, snapshot checks, completion evidence, tool barriers and retry behavior remain unchanged. The private text-projection experiment remains test-only. Synthetic regressions verify bounded output, non-disclosure and sticky failures; they are not real-client acceptance and do not establish a fix for every local request-processing failure.

To see the new warning, explicitly rebuild the application, quit the old process and start the new build yourself. Tests do not update a running application. No launch, installation, replacement or automatic restart is part of these checks. Share only the bounded warning and a sanitized timestamp after reviewing surrounding log entries; do not enable raw payload capture to investigate it.

### Internal request-context diagnostics

`dlp_context_unavailable` is an internal request/continuation authority category, not a response `token_restore` failure or an Agent-visible error code. Diagnostic builds emit a warning such as `[DLP] context failure code=dlp_context_unavailable checkpoint=token_resume`. Missing completed-context resume or orphan-output verification degrades at the HTTP boundary as described above; other internal processing failures use generic HTTP 500 / `proxy_processing_failed`. Only fixed checkpoint labels are logged, on failure; no payload, token, tool input, credential, provider configuration or normal frame is attached.

| Checkpoint group                                               | Failed boundary                                                                                                                                                 |
| -------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `reference_scan` / `unleased_reference`                        | Reserved-reference scanning, or a late reference without a captured request lease.                                                                              |
| `gateway_state` / `gateway_missing` / `runtime_disabled`       | Gateway access, or a reference presented without an active restoration gateway/runtime.                                                                         |
| `namespace_admission` / `history_extract` / `history_classify` | Namespace admission, history extraction or immutable-history classification.                                                                                    |
| `admission_audit` / `admission_prepare`                        | Initial audit-summary validation or request preparation. These labels do not mean persistence failed.                                                           |
| `attempt_fork` / `attempt_binding` / `attempt_history`         | Actual-attempt lease creation, binding or enriched-history extraction.                                                                                          |
| `context_resume`                                               | Completed cursor/call/opaque context restoration, including binding, policy and snapshot checks; the label does not distinguish them.                           |
| `output_call_ids`                                              | Orphan tool-output ownership verification.                                                                                                                      |
| `token_resume`                                                 | Historical-reference authorization through the request lease or compatible completed dependencies; the label does not identify a particular missing dependency. |
| `attempt_audit` / `request_prepare`                            | Actual-attempt audit-summary validation or candidate preparation/proof.                                                                                         |
| `request_transform` / `final_validation`                       | Transformation refusal or final outbound validation.                                                                                                            |

A format-complete reserved reference in documentation or tool output is still a context dependency, not authorization. A complete legacy reference is rejected, not translated into a current mapping; unknown type/code nonmatches grant no authority. Complete recognized references can make otherwise readable history require strict continuation checks. Those checks restore call/cursor/opaque context and verify orphan outputs **before** historical-reference authorization. A sample's presence therefore does not establish which check denied authority. Namespace mappings, earlier completed turns and HTTP 200 responses are not substitutes for request-level authorization.

User-message `input_image` parts no longer invalidate otherwise complete, readable tool history at `history_classify`. This compatibility path accepts only an `image_url` string or an object containing a string `url`, with optional `detail` (`auto`, `low` or `high`); URL strings must be nonempty and additional image fields are refused. Images remain opaque: no fetching, decoding, OCR, image-content inspection or replacement is performed. Their fields are forwarded unchanged on native Responses routes. This is not general media support: files, audio, video, unknown shapes, images in other message roles, tool outputs, reasoning and refusal payloads do not gain this exception.

Readable text and tool inputs are still inspected. Reserved references (including references in image fields or keys), encrypted dependencies, prior cursors, call pairing/uniqueness, budgets, completion evidence, tool-commit barriers and context publication retain their existing checks. Synthetic classifier and dynamic-port HTTP regressions can be run with `cargo test --lib --manifest-path src-tauri/Cargo.toml image_history_`. These checks do not inspect real images, prove the exact failing client request, update a running app or establish live-client/release acceptance.

Record only the fixed checkpoint and a sanitized timestamp when correlating failures. A checkpoint is the first observed authority-refusal boundary for that attempt, not a precise root cause or a unique request identifier; retries may produce separate warnings. Some labels cover multiple internal checks. The separate HTTP recovery degradation applies only to missing completed-context resume and output-call-ID verification; it does not bypass capacity, encoding, redaction, explicit-blocking or other fail-closed checks. Source edits and local tests do not update the running application.

### Private safe-text projection is not a production fallback

A separate synthetic-only experiment can prepare a sanitized native Responses JSON/SSE projection after original completion, snapshots, identity and all complete-reference authorization checks pass. It replaces an entire damaged `output_text` field with a fixed notice; capacity, context, metadata, excluded carriers and completion errors still refuse. SSE emits nothing until clean EOF and final preparation. Projection never publishes completed cursor/reference/call/opaque authority and does not schedule a retry.

Every projection entry point is `#[cfg(test)]` only. The production exact-recognition behavior above neither replaces whole fields nor enables this experiment. There is no configuration, request flag, environment variable or production dispatch path to enable it. Fixed `stage`, `reason` and `checkpoint` contracts remain unchanged. In particular, response projection does **not** repair missing request-side completion authority, and no new evidence establishes the root cause of the observed incident.

The private regression filter discovers and passes 53 synthetic tests, including every reference boundary as semantic SSE deltas, budget/EOF refusal, zero continuation authority and dynamic-port native HTTP fixtures. Independent safety review passed only this private scope. Backend regression checks passed; the original frontend unit command still failed by discovering nested `.voidx/pr-worktree` tests, while the explicit root-only exclusion rerun passed. See the [execution and verification record](design/security-dlp-text-fallback-execution-spec.md#implementation-and-verification-record-2026-10-30) for exact commands, counts and limitations.

Real Codex notice display, automatic retries, duplicate actions and next-turn history/cursor behavior remain unverified. Converted-route projection, production activation and client/release acceptance are not established by these fixtures. No running application was updated by this work.

## Reversible Codex HTTP DLP: temporary limits

- Compressed SSE with an active restoration lease is unsupported and fails closed. Compact SSE is separately unsupported; Compact JSON coverage does not establish SSE support. Do not remove the rejection checks to enable either mode.
- New tool-risk events omit command summaries until custom-DLP policy can be carried safely through projection and persistence. Risk detection and structured events remain enabled; existing stored summaries are not rewritten.
- Full allocation accounting remains incomplete for request sanitizers, provider/model configuration, response parsers/converters, persistent Chat metadata/index snapshots, codecs and HTTP transport. Logical budgets are not a proven physical-memory or RSS cap; header allocation cleanup does not close transport accounting.
- Raw observation queues, caches, asynchronous audit/usage persistence and every diagnostic sink are not established as custom-DLP-safe end to end. Summary omission and a nonblocking queue regression do not close that wider boundary.
- Restored protocol output is not execution authorization or proof of tool-task correctness. Shell quoting, embedded JSON and patch semantics still require independent validation; no generated commands are executed by the regression tests.

These limits are deferred, not release acceptance. The local WIP and follow-up checks do not establish merge readiness or live Codex/model behavior. Earlier execution/closure records remain historical snapshots, not current test results.

## macOS launch and installation problems

Local development packages may be unsigned or use an ad-hoc signature. Gatekeeper warnings and signature failures require checking the artifact's origin, hash and signing status. Follow the [macOS build guide](guides/local-macos-build.md) for deliberate local build and signing options. Unit-test success does not establish notarization or installer acceptance.

A missing Launchpad entry does not establish that an application failed to install. Check the actual application path and package before changing system registration or replacing the installed app.

## macOS crash during a display configuration change

The crash log at `~/.varyai/crash.log` can identify this failure by an `Option::unwrap()` panic in Tao's `window_delegate.rs` under `window_did_change_backing_properties`. AppKit can deliver this callback while the window has no content view. The patched Tao skips scale and resize events while the view is absent and can report the scale change when AppKit calls back with the view attached.

The Cargo patch uses the published [Tao 0.34.6 crate](https://crates.io/crates/tao/0.34.6), with the source change confined to the macOS window delegate. Run the isolated AppKit regression on macOS with `cargo test --manifest-path src-tauri/Cargo.toml --test macos_window_backing_properties`.

## Agent installation checks

**Codex CLI reports `Missing optional dependency`.** On the Tools page, use
**Repair CLI** on the Codex row after closing active CLI sessions. This runs npm
with optional platform packages enabled, the installed version pinned, and the
existing npm global prefix specified explicitly. Vary AI checks the same
launcher with `--version` before reporting success. If the installation is
ambiguous, is not a recognized npm layout, or remains broken, Vary AI does not
install another copy or uninstall the existing one. Use the original package
manager and check which `codex` the terminal resolves. This is a CLI startup
failure, not a proxy or provider failure.

A fresh Codex CLI install uses OpenAI's standalone installer instead of npm.
An official standalone installation uses its own updater. When Codex is
configured for WSL, these operations run in the selected distro, not the
Windows host. Codex Desktop and provider settings are not changed.

Settings > About > Local environment check lists every supported agent. The eight managed CLI cards retain version checks and installation/update actions. A missing Codex CLI shows **Not installed** and an **Install** button; an installed CLI that cannot run has a separate environment warning. Failed checks show a retry message rather than an installation prompt.

Claude Desktop, WorkBuddy, Qoder CN, Doubao Work, TRAE CN, Kimi Code, Qwen Code and ZCode also display their installed version. On macOS, desktop cards read the product version from the installed application's bundle metadata without launching it. Desktop installations take precedence over CLI installations and are labeled explicitly; an embedded editor's version is not the desktop product version. Kimi can instead run a bounded `--version` check when only its CLI is installed. Qwen Code uses the same version checks, installation diagnostics and upgrade pipeline as the other managed CLI tools. A WorkBuddy launcher alone establishes presence but is not executed as a version-only CLI. Missing metadata or failed version commands leave the installation marked present and show a version-read failure. Desktop application detection currently supports macOS; unsupported checks on other platforms are labeled explicitly.

All supported Agents are checked for installation when the Tools page opens, every 30 seconds while it is active, and when its window becomes active again. Detection adds an installed Agent to the main list without enabling its connection. On macOS, presence and version checks share discovery across `/Applications`, `~/Applications`, one folder level below each, and Spotlight results for known application identities. Renamed bundles are recognized by their identity; leftover configuration directories do not establish installation. WorkBuddy desktop detection uses the China edition's bundle identity, including renamed China bundles. The international `WorkBuddy AI.app` appears as a separate WorkBuddy AI tool with its own connection, version and website; it is not evidence that WorkBuddy China is installed and is not substituted for its version or updates. CLI detection retains the existing installer-directory and PATH search for every supported CLI Agent.

Applications moved to macOS Trash are excluded from presence and version discovery, including application symlinks pointing into Trash. After uninstalling an Agent, return to Vary AI or refresh the Tools list to rerun detection. Tools confirmed as uninstalled move to **More tools** and show only installation and website actions, even if a connection was previously saved. Check-in, model selection, routing switches and connection status are shown only for installed tools.

The About page uses one shared card layout for CLI and desktop agents: current version, latest version and an Upgrade button when a newer version is available. On macOS, Claude Desktop, WorkBuddy, Qoder CN, Doubao Work, TRAE CN, Kimi Desktop and ZCode query verified publisher release sources. Missing or older remote metadata is not evidence that an installation is current. Refresh reruns detection.

Desktop upgrades run inside Vary AI and are included in Upgrade All. They download the matching official package to a temporary directory, verify any published checksum, product identity, product version, CPU architecture, code signature and the installed publisher's signing team. The updater stages the new application beside the existing installation before requesting a normal quit. It replaces only the application bundle at its existing location and restores the previous bundle if replacement fails; configuration and user data are not removed. A previously running application is reopened. Unsaved-work dialogs can prevent quitting. An update waiting for exit now appears as a muted hint beside that Agent's version, without a global red failure notice. Save work, fully quit the agent and retry its update button. macOS waits for the original process IDs to leave the kernel, avoiding stale AppKit termination metadata. Folder permission failures do not trigger elevation or installation to a different location. If both replacement and recovery fail, the previous bundle remains in a `.varyai-agent-update-` folder beside the installation for recovery. Desktop automatic upgrades currently support macOS. Installation or upgrade failures show fixed localized reasons without exposing raw command output.

TRAE's displayed product version is distinct from its editor/build version. Doubao Work packages are distinct from the standard Doubao desktop app; Kimi Code Desktop packages are distinct from the Kimi chat app. The updater preserves these identities and never substitutes a similarly named product.

## Client takeover and recovery

### An Agent reopens with the first model instead of the previous choice

Each Agent remembers its last routed model or group independently of its active connection receipt. Turning routing off restores the client configuration without clearing that choice, including after restarting VaryAI or changing between the main window and tray. Re-enabling uses the saved choice while it is still in the current catalog; a removed choice falls back to the current default. The preference contains only the canonical model or group ID in `agent-connections/model-choices/<app>.json` and does not enable routing by itself.

### Agent switches report configuration conflicts after an upgrade

Explicitly enabling an Agent applies the current connection configuration, replacing older routing fields and colliding shared model IDs. Native clients, Codex and both TRAE editions follow this behavior. Existing recovery information is saved before adopting changed files, and disconnect restores the latest external baseline. Ordinary status polling and catalog refresh do not overwrite externally changed routing fields. File access, malformed configuration and simultaneous writes can still fail; the affected Agent shows the error below its row.

Older installations can retain per-Agent takeover flags and private recovery
backups. The shared workspace previously displayed those tools as disconnected
and rejected attempts to connect them because the legacy owner still existed.
An explicit connection now validates the chosen shared model and current native
configuration, restores that Agent's legacy connection under its switch lock,
and journals the restored baseline before installing the shared connection.
Disconnecting restores that baseline. Saved providers and other Agents are not
removed or reconfigured, and the gateway stays available during the transition.

Invalid model selections, unreadable recovery data and conflicting shared
ownership still fail without discarding the legacy recovery record. Do not
delete recovery files or database backups to clear this error. TRAE retains
pending native model and endpoint restoration until its bridge is available;
the shared catalog is delivered only after that restoration succeeds. A closed
TRAE client therefore shows a pending connection instead of a legacy-owner
conflict. The transition does not change the global security-audit setting or
launch an Agent.

### Usage shows different model names or session import sources

The usage source filter includes recorded suppliers and usage imported from local
client session logs. Entries previously named `Codex (Session)`, `Claude (Session)`
or `Pi (Session)` are import placeholders, not providers created in the Providers
page. They display as `Codex`, `Claude` and `Pi` alongside the other sources,
without a separate group or import suffix. Source statistics and request logs
use the same plain names. The currently selected provider cannot establish who
served a historical session, so these records are not reassigned automatically.

Source filtering still uses the original recorded names. A real provider with a
session-like name keeps its name; if a real provider shares a placeholder's name,
the combined name filter retains that raw label. Usage totals and saved provider
configuration are unchanged.

The model filter accepts observed request, response and billing model IDs within
the selected time, application and provider range. Request logs show the billing
model and, when different, the request and response IDs below it. Cost summaries
remain grouped by the billing model; display aliases do not rewrite upstream IDs.
Models that have no usage in the selected range are not listed.

Pi records the local `varyai` adapter as its provider when using the gateway. This
adapter name does not identify the actual upstream supplier. New imports use the
Pi session placeholder, and existing Pi session detail logs display `Pi`.
Historical rollups lack source metadata and retain their recorded provider
attribution. No historical costs or provider configuration are rewritten.

### Claude Desktop refuses a shared connection

A saved or applied legacy Vary profile is not proof of a live proxy takeover.
Earlier builds blocked the switch when the old profile existed or was applied.
Disconnecting correctly restored the original profile, but that restored profile
could then block reconnection. An explicit shared connection now journals the
current Desktop documents, including an applied legacy profile, before changing
its owned fields. Disconnect restores that baseline; reconnect can acquire it
again. Pending legacy proxy backups, malformed or unreadable configuration and
conflicting external edits still fail safely rather than being discarded.

Claude Desktop 4.4212 encrypts gateway keys in its profile after startup. Earlier
Vary builds compared that ciphertext with the original plaintext, incorrectly
reported configuration drift, and refused disconnect with a configuration-conflict
message. The Desktop adapter now recognizes this at-rest sealing, preserves it
on refresh, and restores the managed profile and previous selection on disconnect.
Existing recovery receipts remain usable; do not delete them or replace the
encrypted key manually. User changes to deployment mode and unrelated profiles
are retained. A genuinely different gateway address or plaintext key still
requires explicit recovery. This compatibility check does not prove the contents
of an opaque macOS key or that an upstream request succeeds.

The Desktop model-list control remains available while disconnected. Saving a
selection only updates the private visibility preference; it does not enable
the Agent, change Desktop's active model or edit its configuration. The next
connection uses that saved list. Desktop itself remains responsible for choosing
the conversation's model.

Shared model names use Desktop's accepted Claude role prefix and a stable hash,
with the actual model name shown through `labelOverride`. Older `claude-vary-…`
aliases remain accepted by the authenticated local ingress for existing chats,
but are no longer published to Desktop's model picker. After loading the fixed
build, turn on Claude Desktop in Tools, then fully quit and reopen Desktop to
load the shared menu. Configuration success alone does not verify an upstream
model; send a new message and inspect request statistics. No login credentials
need to be deleted to resolve the inactive-profile conflict.

The **Couldn't sign in to Gateway** notice can come from Desktop's startup
connection check as well as a conversation request. Its wording alone does not
establish whether the local credential or the upstream account was rejected.
Expand **Details** and inspect the corresponding request's sanitized status
before replacing an upstream key.

Claude Desktop 4.23118 can send Electron Fetch Metadata headers and an absent,
`null`, or `app://localhost` origin during its connection check. Earlier VaryAI
builds rejected these native requests with HTTP 403
`routing_local_clients_only`, which Desktop displayed as a credential failure
before VaryAI checked the connection token. The Desktop model-list and Messages
endpoints now accept this metadata from a verified loopback peer, retaining the
connection-token check and rejecting web origins, duplicate origins, and
forwarding headers. This behavior applies to both macOS and Windows. Load the
updated VaryAI backend and use **Check again** in Desktop. A genuine upstream
rejection still follows the shared router's existing error handling, including
HTTP 502 `routing_upstream_rejected`; this compatibility fix does not replace
failed probes with success.

If **Details** instead shows HTTP 409 `routing_unknown_continuation` for the
startup probe, the rejection occurred inside VaryAI before reaching the provider.
Old conversation ownership must not be applied to a standalone connection check.
Desktop startup probes now use temporary request-local continuation state and do
not load, claim, overwrite or release saved conversation ownership, even when a
session header is supplied. Existing conversations retain their continuation
checks. A request carrying explicit continuation fields is not a startup probe.
This fixes the reproduced case where a saved probe/conversation scope referred
to a destination changed since that scope was recorded; deleting recovery state
or replacing an upstream API key is unnecessary for this compatibility fix.

Desktop can also show **Gateway returned an error** when a provider rejects its
one-token startup check because that model requires thinking. The authenticated
Desktop probe now retries once on an explicit `thinking.type must be enabled`
requirement, including nested relay errors and error-only SSE replies. It enables
the minimum reasoning setting and raises the reply limit to leave room for the
reasoning budget on Messages, Chat, Responses and Gemini upstreams. It still calls
the selected real upstream; authentication, quota and other failures remain errors.
No content-bearing or incomplete stream is replayed. Ordinary conversations and
other Agents do not receive this probe-specific adjustment. Requests bound to a
redaction/restoration security attempt retain their existing guarded handling.
This compatibility change follows Magpie's thinking-required probe recovery; it
does not establish the cause of every gateway banner. Installed-client acceptance
on macOS and Windows remains pending until tested with the updated backend.

Catalog synchronization repairs a missing or rejected readable key only in the
journaled Desktop gateway profile, while retaining the active connection token.
A changed gateway address, provider, authentication scheme, model list or applied
profile still requires explicit recovery. On macOS an encrypted key cannot be
verified from its saved ciphertext: ordinary refresh retains it only for the
existing connection. A new connection writes its own token instead of reusing a
seal that may contain a retired token. **Reapply** in Tools keeps the local
credential for an existing managed gateway profile, so an already running
Desktop can continue using it. If ownership changed, reapplying rebuilds
the connection with a fresh credential. Disconnecting and connecting again
also creates a fresh credential. Fully quit and reopen Desktop to load it.

After connecting or reapplying from the Agents page, Vary AI checks whether
the running desktop predates the new configuration and offers to restart it.
Save any work and confirm to load the current credential. If you dismiss the
prompt, the Agent row still offers **Restart** while the process is stale.
Retry the original message after Desktop reopens.

When you confirm **Restart** in Tools / Agent, the confirmation closes immediately.
The affected agent spins its restart icon, shows **Restarting…** and temporarily
disables its connection, model and restart controls. Other agents and workspace pages remain available;
returning to Tools / Agent preserves the pending restart indicator. Completion
refreshes connection status. If restart fails, VaryAI shows a sanitized error
notification and unlocks the agent so you can retry. This applies on macOS and
Windows.

**Configured model not available** can appear when Desktop checks its configured
model or routing group at startup. Earlier versions of Vary AI could test the
model last selected in Code or Cowork and report its failure under the name of
the configured model. The gateway now follows the explicit alias in Desktop's
one-token `.` request. Only an unmapped native Claude model name can use the
saved selection or first visible model. The gateway requests at least 16 output
tokens for the check and reports the upstream result. After the updated Vary AI
backend is running, click **Check again**. Expand **Details** if the requested
route still returns an error. Encrypted-profile refresh and disconnect recovery
retain user settings and the original restoration baseline.

TRAE CN does not need to be open to select or edit a provider. Vary AI saves the selection locally and shows that client delivery is pending; keep Vary AI running and connect TRAE to apply it automatically. Switching to Official while offline also queues withdrawal of previously managed models. A successful local selection does not mean the closed client has already received it. Connection setup and auditing retain their existing consent requirements.

In Settings → Advanced → Local routing, a selected TRAE CN or Doubao Work switch can be waiting for its client connection. The waiting hint means enablement was saved, but traffic is not yet protected. Open the client and follow the displayed connection instructions; deselecting the switch cancels the pending request. Waiting enablement does not show an active-routing success notification.

Gateway key budget exhaustion is a permanent policy rejection until the budget resets or its policy is changed. Vary AI returns HTTP 402 with `gateway_budget_exhausted`, `insufficient_quota` and `x-should-retry: false`, so clients do not spend minutes retrying it as temporary rate limiting. Check the key's usage and reset time in Local routing → Gateway keys. Ordinary upstream rate-limit responses retain their original handling.

For Gemini, save the selected provider again after changing its model, then restart the CLI. Active proxy takeover now refreshes both the model environment and native model selection while retaining the local routing address. Custom models are registered in the dynamic `/model` registry supported by current Gemini CLI versions. A CLI `--model` argument or an inherited `GEMINI_MODEL` can still override the saved default.

In the Gemini provider editor, **Default model** controls the startup selection. The separate **Selectable models** section contains menu entries, with distinct display-name and request-model column headers. **Fetch model list** loads candidates and checks the current default. An empty default or a default absent from the fetched catalog is replaced with its first valid model; an advertised default is preserved. **One-click setup** applies the same check and imports all fetched models into the saved model list, skipping duplicate and empty IDs while preserving existing model metadata. Codex, Grok Build, WorkBuddy and Qoder follow the same default-model rule; Claude Code checks its role defaults, and Claude Desktop checks its model-mapping roles. Save the provider and restart Gemini CLI, then open `/model`, select **Manual** and press Enter to see the imported models. The list uses Gemini's native `modelConfigs.modelDefinitions` with dynamic model configuration enabled. Changing the endpoint or API key clears fetched candidates so a later fill action cannot reuse another connection's model list.

Qwen distinguishes models by their effective API protocol, model ID and endpoint, as described in its [model-provider documentation](https://qwenlm.github.io/qwen-code-docs/en/users/configuration/model-providers/). Chat Completions and Responses can use the same model ID, and another endpoint can expose the same ID. Switching between saved Vary AI suppliers with the same protocol, ID and endpoint replaces the conflicting supplier's entire managed model group and credential environment entry before inserting the target. Both saved suppliers remain available for subsequent switches. Unrelated model groups, manual entries and MCP settings remain intact. Conflicting manual models or externally changed credentials and endpoints still require resolution. Vary AI retains the selected endpoint through takeover and recovery, and keeps model routes stable when the native list is reordered.

An OpenAI-only upstream key can work with an Anthropic-native client when the selected upstream format enables protocol conversion. That success alone does not mean the key supports Anthropic. To diagnose a mismatch, record the selected upstream format and a sanitized error; never include the key or full client configuration.

If a Claude Code upgrade reports that another instance is updating, Vary AI retries a single-tool update twice after short delays. A persistent lock still reports the native error: let the other updater finish before trying again. Vary AI also prevents concurrent installation/update commands within its backend. Other command failures and multi-tool batches are not automatically replayed.

Common configuration locations include:

| Client      | Configuration                                |
| ----------- | -------------------------------------------- |
| Codex       | `~/.codex/config.toml`, `~/.codex/auth.json` |
| Claude Code | `~/.claude/settings.json`                    |

Local proxy configuration can refer to `http://127.0.0.1:15722` or its `/v1` endpoint. If a client still points at that endpoint after an abnormal exit, review the application's takeover state and recovery options. A normal disable/exit path can restore the saved configuration; inspect the relevant backup before manual recovery. Back up the current files before editing them and preserve unrelated client settings. Do not publish authentication files or entire backups in an issue.

### The Codex connection switch stays on and its model picker is disabled

When Tools reports **Connection recovery record is missing**, Codex still selects
Vary routing fields, but Vary no longer has the receipt needed to restore the
earlier configuration. A retained inactive provider section alone does not
trigger this warning. Older builds treated that recovery warning as an enabled
connection. Disconnect revoked the runtime and cleared the saved enablement, but
the next status refresh turned the switch on again because the provider section
remained. The same warning also disabled the starting-model picker.

A missing receipt alone no longer enables the switch. Explicit disconnect saves
a private backup before removing recognized Vary routing fields at the top level
and in the selected profile. It removes a native compatibility URL only when its
local origin matches the recognized Vary menu endpoint. User-selected models,
catalogs, other endpoints and inactive profiles remain unchanged. The provider
definition stays available for sessions that name it, so its presence alone is
not an enabled connection. Unrecognized provider identities or endpoints are
refused. Supplemental provider fields are preserved and do not by themselves
block an explicit disconnect. Automatic orphan cleanup keeps its stricter
whole-definition check. Backup failure prevents configuration writes.
Background recovery without a receipt still leaves configuration untouched.

A different gateway can retain the Vary provider definition for historical
conversations. Magpie, for example, can redirect that definition to its own `/v1`
endpoint while retaining Vary's label and flags. If the effective external
provider and the retained definition use the same explicit loopback `/v1`
origin as the native Codex URL, and no Vary model, catalog or provider reference
remains, that is an external connection. Its definition alone is not a missing
Vary recovery record. **Disconnect** clears Vary's saved connection request while
preserving the external endpoint, provider definitions, model selection and
login. Unknown or ambiguous settings still require normal recovery; a `/v1`
URL alone is not proof of ownership.

If the active provider or recovery receipt changes while troubleshooting,
refresh Tools before choosing an action. Reapplying Vary may create a new receipt
whose baseline is the external connection; subsequent disconnect must preserve
that baseline. Use an updated build containing this fix. Do not delete the
retained provider or authentication/history files to suppress the warning.

The disconnect confirmation uses the same restore explanation regardless of
whether a recovery receipt is available. Codex also explains that its provider
definition is retained for existing conversations. Internal configuration-conflict
codes are not rendered as a separate instruction to inspect tool configuration.
An unsuccessful operation remains unsuccessful and can be retried.

With a receipt, explicit disconnect validates the restored configuration and any
remaining Vary routing fields before replacing the live document or deleting the
receipt. If this validation fails, both the installed configuration and the
recovery evidence remain available; a failed attempt must not create a missing
receipt state. Authentication files and unrelated settings are preserved.

Choose a shared model or use **Apply again** to back up the current configuration
and reconnect with a new receipt. Configuration drift with an existing receipt
still requires the normal recovery flow.

### Codex stays on "Loading models..." after enabling routing

Keep Vary AI and its local proxy running. On macOS and Windows, VaryAI watches the effective Codex provider, endpoint, local credential and applicable login identity for route changes, including a switch from Magpie. Once configuration settles, running turns finish and Codex requests have been quiet for ten seconds, it reloads the desktop application's old stdio app-server and waits for a replacement. A replacement already started by Magpie is adopted without another restart. Access-token refreshes, inactive-provider edits, display-name changes and ordinary model selections do not trigger this restart. A login change also leaves an account-independent custom provider running.

A model-catalog change alone never automatically restarts Codex. Its row reports that the list changed and offers **Restart** with confirmation; this queues the same idle-aware background-service reload. The row distinguishes waiting for idle, reloading and failed replacement. **Apply again** repairs configuration ownership and does not itself mean the running application loaded it.

The proxy activity check covers complete streaming responses and native context-compaction requests. Completion, cancellation or a response error starts the ten-second quiet period, so a configuration change does not restart the background service between adjacent requests in a task.

The watcher starts with the application's current configuration as its baseline. It defers invalid or incomplete configuration and unreadable activity records, and recognizes both rollout events and paginated history. It targets only desktop-owned processes using the configured Codex home; terminal daemons, editor servers and explicit listeners are excluded. A replacement-process observation does not establish successful authentication or inference. If replacement times out, or on other platforms, fully quit and reopen Codex rather than only closing its window.

Windows discovery supports the Store package, its cached Codex executable and recognized classic installations. It verifies process ownership, the desktop parent, process creation time and the process's own `CODEX_HOME` or Windows profile. After the idle check, Windows terminates the old server and its verified descendants so inherited output-pipe handles cannot prevent reconnection. Process IDs and creation times are rechecked before termination; other users, other Codex homes and replacement processes are preserved. If no app-server returns while the verified Windows Store Codex application still runs, VaryAI can close and reopen that application once, matching the reference recovery path. Unsent drafts can be lost in this fallback. macOS does not reopen the entire application automatically; a failed row offers retry and manual quit/reopen guidance.

Turning on the Codex connection preserves the built-in `openai` provider and routes through `openai_base_url` whenever Codex has a valid ChatGPT sign-in with available quota, keeping the user's logged-in session and merged official/VaryAI model list intact. When Codex is signed out, uses API-key or `ephemeral` auth, uses another custom provider, or exhausts ChatGPT quota, VaryAI selects `model_provider = "varyai"` and the local catalog without `requires_openai_auth`. Compatible existing conversations are synchronized in the background. Busy conversations are retried without disabling model selection. On disconnect, VaryAI restores the previous provider selection and retains its provider definition for historical conversations; an inactive definition alone does not mean the connection is enabled. If Codex still reports a provider mismatch after synchronization and idle reload, close that conversation and let the retry finish before reopening it.

Tools retains the requested Codex connection and selected shared model for startup recovery. Configuration receipts track ownership separately from that preference. Automatic startup recovery completes interrupted projection or conversation recovery before restoring the saved connection. A pending recovery receipt remains available until quiet conversation files and their SQLite provider rows agree. Turning a connection off restores its owned configuration fields without deleting conversation history.

If **Apply again** reports that the connection cannot be safely updated, the live configuration and the saved ownership record differ; this does not establish that the user edited them manually. An older reapply implementation disconnected first, then rejected its own deferred recovery record when reconnecting while a conversation remained busy. The corrected explicit action writes the projection directly. When adopting changed configuration, it keeps a private copy of the old recovery record and preserves external settings as the next restore baseline. Busy conversation migration remains independent of configuration reapplication. Use a build containing this fix; do not delete the configuration, history, or recovery records to bypass the check.

A partial leftover configuration can select `model_provider = "varyai"` without a valid `model_catalog_json`, while retaining a raw upstream model ID instead of a published alias. The provider label alone does not prove that model-menu takeover is active. Older disconnects restored a partial baseline adopted during reconnect, so the orphan hint could return on every reopen. Explicit disconnect now also detaches recognized Vary routes from that restored baseline after making a private backup; automatic recovery continues to preserve it. The original writer of such a baseline must be established separately. Use VaryAI's explicit Codex reconnect/recovery flow to publish a complete catalog and current local credential; automatic refresh must not claim receiptless configuration. Reconnect keeps a private baseline backup and does not change the login file. If configuration was repaired after Codex's last model-list load, fully quit/reopen Codex so it reads the new projection. Do not manually invent a catalog path or delete recovery files.

Builds from `v0.4.49` through `v0.5.5` forced `model_provider = "varyai"` and omitted `requires_openai_auth` even when Codex was signed in to ChatGPT, which made Codex display the session as signed out. Conversely, if Codex is signed out or its ChatGPT quota is exhausted and a stale `requires_openai_auth = true` or unset `model_provider` traps Codex on a login prompt, update and refresh or choose **Apply again**: signed-in sessions with available quota keep the built-in `openai` provider and `requires_openai_auth = true`, while signed-out, API-key-only, and quota-exhausted sessions use `model_provider = "varyai"` without `requires_openai_auth` (preserving an explicit `false`). Reload Codex and start a new conversation to verify the active projection without an older thread or profile override.

The local `experimental_bearer_token` remains installed on the Vary AI provider and takes precedence for forwarded request authentication; the preserved OpenAI credential is not substituted for it. Publishing and restoring the menu do not rewrite `auth.json`. Refreshing repairs a still-owned projection. Explicitly enabling or reapplying the connection also replaces externally changed routing fields and saves recovery information before writing. Do not delete authentication files, conversation databases, or recovery receipts to clear a loading indicator. A stale desktop initialization failure can still require a full Codex restart after repairing configuration.

### Codex stops connecting after many model-menu refreshes

Older builds wrote a new catalog file whenever the model menu changed and
rejected publication once the connection record contained 64 paths. Disconnect
retained those paths for existing conversations, so reconnecting could hit the
same limit. This was a VaryAI publication limit, not a Codex model or request
quota. A failed automatic refresh could leave the local menu inactive and later
requests could report `routing_session_expired`.

Updated builds reuse the latest owned catalog file across changes and reconnects,
including existing records with 64 paths. They preserve historical files, model
aliases and, for a still-authorized connection, the local credential. Catalog changes still expire the
model cache. A failed configuration write restores the previous catalog without
overwriting a concurrent edit; malformed catalog contents receive a private
recovery copy before repair. The same implementation runs on macOS and Windows.

Use a build containing this backend fix, then reconnect Codex in Tools. No
database edits or deletion of identity, catalog, authentication or conversation
files are required. If an already running Codex still shows the previous model
list, use its restart action after saving active work. This fixes catalog
publication exhaustion; an upstream sign-in rejection needs separate diagnosis.
See the [catalog reuse verification report](qa/2026-11-16-codex-catalog-reuse.md).

### Codex cannot reach local routing through a proxy

When the Codex connection is owned and configured and the local gateway is running, Tools checks whether the proxy route predicted from Codex's configuration can reach VaryAI. A warning appears only when a direct gateway health check succeeds, the explicit proxy health check fails, and a second direct check succeeds. Open **How to fix** beside the warning to see the local target, the proxy address without credentials, and whether it came from the environment or system settings. **Check again** repeats the diagnosis. A gateway outage, an unknown result, or an upstream model's HTTP 502 alone does not establish proxy interception.

The diagnostic follows the Magpie reference's Codex proxy selection, including `[features].respect_system_proxy`. Default routing can use `HTTP_PROXY`/`http_proxy`, the system HTTP proxy, or `ALL_PROXY`/`all_proxy`. An HTTPS-only proxy setting does not select a proxy for the local HTTP gateway. For a numeric loopback target, use an exact address or CIDR in `NO_PROXY`: `localhost` or `127.*` alone can be insufficient. Native system exceptions behave differently when `respect_system_proxy` is enabled. macOS checks exported proxy variables from the login shell as well as VaryAI's environment; this predicts a client route and cannot prove the environment of every already-running terminal or desktop process.

Configure the proxy engine to send `127.0.0.0/8`, `::1/128`, and `localhost` directly. In Clash/Mihomo, use Rule mode so these rules actually apply; Global mode skips them. Alternatively, append `127.0.0.1,localhost,::1` to `NO_PROXY` and `no_proxy` in the environment inherited by Codex, preserving existing exclusions. Shell profile changes affect clients that read or inherit them; they do not guarantee that every GUI application receives the variables. On Windows, set the corresponding user environment variables or an exact `127.0.0.1` proxy exception where applicable. Fully quit and reopen Codex after changes, then verify a normal conversation. See [proxy configuration examples](guides/proxy-configs/README.md).

**Disconnect and restore** uses the existing confirmation and ownership-checked recovery flow. The diagnostic itself does not rewrite Codex configuration, shell profiles, or system proxy settings. The warning describes a failed health probe through a predicted route; it does not establish an observed Codex HTTP status, a particular proxy mode, or failure of every model. This resolver is based on the pinned Magpie behavior, whose comments reference Codex 0.162.1; other client versions and process environments still require live verification.

### Codex shows only 31k context for a routing model

Earlier routing catalogs advertised a fixed 32,768-token window for every entry. With Codex's 95% effective-window reserve this appears as approximately 31k, even when an upstream has a larger window. This is a client context budget, not the account's remaining token allowance.

The corrected backend retains explicit model windows, maximum windows, effective percentages and separate compaction thresholds through official discovery and Codex publication. Select **Reload** in Routing to replace an older account discovery cache, then reload Codex configuration or fully restart Codex; existing conversations may retain their initial model metadata. This requires the updated Rust backend, not just frontend hot reload. User-set Codex `model_context_window` and `model_auto_compact_token_limit` can still override catalog behavior.

A group intentionally publishes no more than its smallest prepared destination's capacity, including inactive manual members that older conversations may still be bound to. Unknown destinations retain a conservative 32k fallback; no model capacity is inferred from its name. A relay with no exact-model capacity metadata can therefore keep both its direct entries and a mixed official/relay group at about 31k even after a successful Reload. Official discovery cannot establish the same-named relay model's capacity. Review the actual provider's exact-model catalog metadata rather than setting every model to 1M. Existing opaque continuations stay on their original account/model, and increasing a menu value never migrates them.

### Codex says "This chat uses magpie, but your current provider is varyai"

Codex refuses the resume before making an inference request when the saved
conversation provider differs from the configured provider. For paginated history,
updated VaryAI builds migrate the SQLite provider row alone, preserving the rollout
bytes and pagination offsets. Older builds tried to rewrite the rollout too;
changing a short provider ID to a longer one could therefore stay pending forever,
while the reverse switch succeeded. The standalone provider ID is now `varyai`.

Updated builds follow Magpie's provider transition independently of model
availability. Saved model IDs, conversation content, and pagination offsets
are preserved; an unavailable saved model can still require a model selection
after provider recovery. Identical displayed provider names do not establish
identical internal provider IDs. OpenAI conversations brought into a custom
provider are tracked by ID so they can return when OpenAI becomes active.
Recent writes defer migration for one minute, and writer locks defer it until
the conversation is released. Route changes reload Codex's desktop background
service after its tasks finish; replacement has a separate 30-second wait after
the old service exits. If a conversation remains locked, close it and allow the
background retry to complete before reopening it. Do not delete the
conversation, change pagination offsets, or remove recovery records.

### Codex reports routing_model_unavailable in a conversation imported from Magpie

This 404 means the request's model is absent from the authenticated VaryAI menu.
The current default model can be valid while an old conversation still sends a
provider-qualified name from a previous gateway. Restarting or retrying that
conversation preserves its saved model and can repeat the error. This is
separate from a gateway outage or expired local credential.

The error asks you to select a model from the current VaryAI model list in the
same conversation, then retry. Selecting a model preserves the conversation.
If automatic compaction blocks it before the selection takes effect, start
a new conversation and choose the model there. Keep the old conversation for
reference. Provider migration preserves saved model IDs independently of their
availability; restarting alone does not translate an old gateway's selector.

Updated builds recognize Magpie's `codex/<model>` subscription selectors when
exactly one published Codex subscription route offers that exact model. The
hidden compatibility entry uses the existing route and its account policy; an
API provider offering the same model is not a substitute. The mapping persists
across catalog refreshes and reconnection. Removing its original route makes
the old selector unavailable instead of assigning it to another account.
Multiple matching subscription routes without a retained mapping, unknown
models, and unavailable sources still require explicit selection. No saved
conversation model or history is rewritten. Load the updated backend and
refresh or reconnect the Codex model menu to publish these compatibility
entries. See the [Magpie selector verification report](qa/2026-11-14-magpie-codex-model-aliases.md).

### A scheduled Codex run reports routing_model_unavailable

A scheduled run using the legacy Vary AI connection can send an unqualified
model ID for an existing conversation. The local proxy can recover the published
route from that conversation's retained binding, or from the provider-qualified
model saved on the corresponding Codex thread. Gateway permissions are checked
against the recovered route.

If the original route is unavailable or the conversation does not establish a
unique route, open the conversation and select the model with the intended
supplier from the current list. Verify the selection with a short message, then
check the next scheduled run.

### Codex reports routing_unknown_continuation, including in a new conversation

Earlier builds required local ownership records for Responses replay items before
forwarding them. This could reject a new Codex conversation: an empty reasoning
summary, `encrypted_content: null` on a message, or a previously unobserved response
or tool ID was enough to trigger HTTP 409. Reconnecting repeatedly cannot resolve
that local validation failure, and creating another conversation is not a reliable
workaround.

Codex Responses now follows Magpie's upstream-validation approach. Optional fields,
empty reasoning, unknown response IDs, tool results, and encrypted state are sent
intact to the selected upstream. Observed ownership still pins the destination;
conflicting known owners and collided IDs remain errors. Authentication, current
account/workspace checks, lease revocation, and native checkpoint validation still
apply. This change does not require deleting conversation history.

For direct Responses forwarding, a concrete upstream refusal of encrypted state
can trigger Magpie's bounded recovery on the same destination, before any reply is
released. The first stage removes reasoning and nonempty encrypted copies of
ordinary items while retaining visible messages and tool pairs. A second stage can
remove sealed compaction history for a non-native request; native compaction and
checkpoint requests retain that history. Removing compaction loses its earlier
context. An ordinary conflict, timeout, or unrelated error never triggers this
rewrite, and there are at most two recovery mutations per request.

Bounded encrypted ownership records survive normal restarts for the same consumer
and alias. Codex can restore still-available destinations when unrelated members
change; missing destinations are treated as unavailable affinity instead of
blocking the request locally. Records expire after 24 hours and retain at most
512 conversations. Temporary editor sessions remain memory-only, and local bearer
tokens still require current authentication. Other clients retain their existing
strict continuation checks. See [continuation recovery](guides/intent-routing.md#continuation-recovery-after-restart).

### Codex Official login asks to sign in again after switching

Codex can rotate its refresh token while an Official provider card still has an older login snapshot. The fixed OpenAI Official card follows the current native login when no managed account is bound: switching only updates `config.toml` and leaves `auth.json` untouched, including imported token bundles without timestamps and a native logout. An explicitly bound managed account still supplies that account's credentials. Separately saved official account cards retain their account-switching behavior, with newer native tokens adopted only for the same user and workspace. A token already invalidated by the server requires valid login material again; this change cannot restore it.

### A configuration scheme references a removed supplier

Scheme switching changes only Agents captured in the scheme whose saved supplier references still exist. An Agent added after the scheme was saved keeps its current supplier, model and files. If a saved primary supplier or enabled supplier has been removed, the entire Agent entry is treated as uncaptured: the preview names the Agent, keeps its current configuration and lets the remaining entries switch. No replacement supplier is guessed and the saved scheme is not rewritten. Update its snapshot explicitly to adopt current selections.

Rollback and undo cover only Agents actually applied. If no entries remain applicable, the scheme does not report success or replace the current scheme or undo record. Other preparation failures name the Agent and a fixed, localized reason without exposing configuration or credentials.

### Shell command list cannot be saved

The editor distinguishes an existing match type and pattern (including disabled entries), a stale or deleted entry, and the 256-entry limit. Edit the existing item for a duplicate, reopen the latest item after a concurrent edit, or remove an unused item at the limit. Failed saves keep the draft. Other storage failures retain a generic message so database internals and command contents are not exposed. A successful regex preview validates the pattern; it does not establish that a later database write will succeed.

A successful save closes the editor and shows a success toast. If the entry was persisted but runtime application or audit recording failed, the existing warning appears instead of a success toast.

### No tool risk records after a Claude Desktop request

Enable tool risk collection and confirm the request passes through Vary AI. A text answer containing a command does not create a Shell event: the model must return a supported tool call. For Claude Code, ask it to call Bash with `pwd`, then refresh the tool risk records. A low-risk command can still produce a record.

Find low-risk calls under Security Center → Security Events → All Tool Calls. They do not increase the risk-warning total. For a Shell list pattern such as `^kubectl\s+delete\s+`, select Regex rather than Command Prefix; regex syntax in a prefix entry is treated as literal command words. Validate the regex, confirm its scope and save. The rule sandbox can verify a match without executing the command or creating a historical record.

The time-range summary counts sensitive-data records plus all saved tool-call records, including low-risk calls. Its tool-call total is independent of page filters and pagination. The warning card continues to count warnings only. A failed tool-count query displays an unavailable count and supports retry instead of substituting zero or an old warning count.

Claude Desktop uses a separate client identity. Builds missing its tool-schema registration discard otherwise supported calls. The registration fix recognizes its declared built-in Bash, Read, Write, Edit and WebFetch schemas while retaining a distinct Claude Desktop source. MCP tools and unknown schemas remain unsupported by these built-in adapters. Model-response records indicate a proposed operation, not proof of execution. Load the updated backend before testing the fix; the command-list editor can validate and save a pattern even when historical preview has no records.

Claude Code and Desktop providers using OpenAI Chat, Responses or Gemini conversion require observation before response conversion. This path binds native upstream calls to matching validated definitions from both the client request and the actual outbound request. Converted output is not promoted to trusted native evidence. A successful request or visible tool execution alone does not establish that an older backend recorded it.

### A Claude provider incorrectly shows no configured credential

Claude providers can authenticate with `env.ANTHROPIC_AUTH_TOKEN` as well as `env.ANTHROPIC_API_KEY`. The home card checks both fields and displays only the credential status. Older cards omitted the auth-token field and could report missing credentials even while proxy requests authenticated successfully.

### Qoder or WorkBuddy reports missing provider fields

Custom providers require a provider name, model ID, URL, and API key. Saving lists all empty or whitespace-only fields together and omits fields already filled in. Additional model rows also require an ID. Official login entries do not require custom model credentials unless a custom model is being added. A toast showing `providerForm.nameRequired` indicates a build with a missing translation reference; use a build containing the fix.

### Qoder asks to install the certificate after every restart

The certificate lasts 30 days and is retained across normal restarts. An older trust check supplied only the localhost server certificate, which could fail to locate its CA even when the CA was already trusted. The check now supplies the server and CA certificates together and still uses macOS SSL trust evaluation; it does not force the CA to be trusted. A valid, trusted saved certificate is reused without another installation prompt.

### Kimi shows an internal ID as the provider group

When Vary AI starts after an upgrade, it automatically renames recognized legacy `varyai-<provider-id>` groups to the corresponding saved provider names. The old display names disappear while model aliases, the selected model, credentials, custom options and unrelated native models remain intact. Repeated starts do not rewrite an already-migrated configuration. Restart Kimi if its open model list still shows a cached name.

Migration runs after route recovery and before saved routing is restored. If an old group contains unrecognized model references, uses official login, conflicts with an existing native group, or still has a routing backup awaiting recovery, Vary AI leaves the configuration unchanged and retries on a later start. Groups without a matching saved provider are preserved. Resolve any naming conflict or recovery issue before restarting Vary AI; reapplying the saved provider also retains the existing explicit migration path.

### Qwen Responses reports an invalid or inactive route

Qwen appends `/v1/responses` when its configured base URL does not end in `/v1`. Vary AI now accepts this native request path with both root and prefixed base URLs, preserving the resulting upstream path, model checks and text inspection. Older builds rejected the added `/v1` before forwarding. Load a build containing this fix and restart Qwen after applying a provider or changing its protocol so it reloads the current route.

### WorkBuddy refuses to save an alternative with an existing model ID

Saving a provider keeps it as an inactive alternative and does not require its model IDs to be unique in the native WorkBuddy configuration. Multiple saved providers can use the same model. Native conflicts are checked when applying a provider; an unrelated, differently configured native model still requires explicit conflict resolution before it can be replaced. Saving an alternative also works while the native configuration is temporarily unreadable.

### Profile management shows an action hint immediately on opening

The management dialog now focuses its heading on opening. Refresh snapshot, Rename and Delete use the same immediate tooltip style, shown on hover or keyboard focus. Opening the dialog does not refresh a snapshot or display an action tooltip automatically.

### TRAE International or TRAE CN shows no shared models after reconnecting

Use **Reapply** for the affected edition. If TRAE regenerated its launch settings, Vary AI saves the latest preferences and restores the missing random loopback port setting. Once preparation succeeds, fully quit and reopen that edition so it reads the new settings. Check model delivery in a new chat.

If setup stays pending, look for the edition and stage in the `[TraeBridge]` log entry. The stages distinguish installation discovery, Windows directory permissions, launch file reading and parsing, an existing custom port, and backup or launch file writes. Share only the edition and stage when reporting a failure.

### TRAE CN stays pending after opening the client

For either TRAE edition, **Reapply** now completes launch preparation before
returning success. A preparation failure returns an error and retains the previous
connection intent. Client/model delivery still requires the corresponding chat
window to be available and a full TRAE restart after first launch preparation.

Windows bridge directory protection uses the native file security API rather than
starting PowerShell. It preserves owner/group, denies junction targets and sets
an inheritable, protected DACL granting only the current process user full access.
An access-denied error remains a failure; the application does not silently
elevate or grant other users access.

Connection logs under the device directory `~/.varyai/logs` use `[TraeBridge]`
with `app=trae` or `app=trae-intl`, `stage`, `outcome` and optional `os_code`,
`reason` or `elapsed_ms`. `waiting` means the native client/window is not ready;
`failed` means a concrete operation failed. Repeated backend state and helper
errors are limited to once per 30 seconds, with state changes retained.

| Stage | Meaning |
| --- | --- |
| `create`, `open`, `metadata`, `directory_type` | Bridge directory creation/open/type validation |
| `token`, `token_size`, `token_user`, `initialize_acl`, `add_user_ace`, `set_dacl` | Windows user identity and private DACL application; OS code 5 is access denied |
| `read_argv`, `parse_argv`, `argv_shape`, `port_conflict`, `write_backup`, `write_argv` | Launch setting and recovery preparation |
| `reapply_prepare` | Explicit Reapply preparation completed or failed, with elapsed milliseconds |
| `debug_port_file`, `debug_port_format`, `debug_endpoint_format` | Missing/unreadable or malformed local endpoint record |
| `client_process`, `helper_runtime`, `helper_spawn`, `helper_exit` | Corresponding native executable/runtime/helper lifecycle |
| `pipe_connect`, `pipe_write`, `pipe_read`, `socket_connect` | Local bridge transport operation |
| `chat_window`, `helper_startup`, `helper_health` | Native window or bridge readiness |
| `startup`, `target_discovery`, `chat_bootstrap`, `pipe_server` | Sanitized helper failure, such as connection timeout or unsupported internal client interface |

Only fixed diagnostic fields are accepted from helper stderr. Unknown text, paths,
credentials, native payloads and chat contents are discarded. Native model rejection
logs contain allowlisted categories and numeric codes rather than raw error values.

A reachable local helper does not establish that message inspection is enabled. TRAE CN 3.4.13 renamed its private request converter, so an older bridge can connect while failing to enable inspection. The current bridge retains support for the original method and can identify a renamed converter from the native request envelope, checking the expected protocol keys in its source before attaching. Unknown or ambiguous layouts remain unsupported; they are not reported as protected.

Load a Vary AI build containing this fix. Vary AI refreshes the older resident helper and restores already-enabled auditing without restarting TRAE. The first local debugging configuration still requires one complete client restart. This integration depends on internal TRAE interfaces: method renaming alone no longer requires a name-specific patch, but structural client changes may require another compatibility update.

Agent mode also discovers the unique known container export instead of using a fixed internal module number. This preserves the archived 3.4.4 entry point and handles the renumbered 3.4.13 bundle. Interface checks and synthetic regressions do not establish complete acceptance of every client version; see the [historical compatibility evidence](qa/2026-11-03-pending-bug-review.md#historical-trae-compatibility-audit).

The helper also enables native target discovery before scanning. Without that handshake, an open workbench can be missing from the native target list and appear disconnected. A build containing the discovery fix replaces older resident helpers automatically.

TRAE may return namespaced model names and protected credential representations from its native model API. The shared catalog verifies the model suffix, owned native ID and local endpoint, then compares a one-way digest bound to the submitted connection credential and the protected native representation recorded after delivery. Plaintext credentials and protected credential values are not persisted in this verification record. External model, endpoint or credential changes still invalidate the connection. After updating an older catalog without this verification record, use **Reapply** once to record delivery without replacing the native model IDs or changing global auditing.

If a catalog write was interrupted before all ownership records were saved, **Reapply** can reuse a unique native model with the expected label, request model, provider type and exact local TRAE shared endpoint. It writes the current connection configuration to that entry and retains its native ID. Ambiguous matches and models at other endpoints are not adopted.

### TRAE CN reports HTTP 502 with security auditing off

The local-routing switch and the global security-audit policy are separate. A reproduced TRAE CN 3.4.13 failure affected follow-up turns using Responses: TRAE replayed a reasoning history item without its `summary` array. The first turn succeeded, while the next request returned upstream HTTP 502. Adding only the missing `summary: []` restored forwarding; the original reasoning text and other history fields were retained.

The same missing-summary repair applies to TRAE's shared Agent connection endpoint. It does not relax the shared router's existing continuation checks or modify other Agents' reasoning history. Replayed item IDs and opaque state must still belong to a known conversation.

The shared connection adds models whose labels end in `Vary AI`. Older provider models can remain in TRAE and in existing conversations with direct upstream addresses. Those entries do not pass through the shared gateway or its compatibility repairs. Check the conversation's selected model and the routing page before treating a repeated HTTP 502 as a missing repair; select the corresponding shared model to use Vary routing.

TRAE CN 3.4.14 also sends native requests with `Sec-Fetch-Site: none` and `Sec-Fetch-Mode: no-cors`. The shared connection accepts that combination only for TRAE on a verified loopback connection without an `Origin` header, and still requires its independent connection credential. Browser origins, cross-site requests, navigation requests, and invalid credentials remain rejected. This prevents native shared models from incorrectly returning `routing_local_clients_only` while keeping browser access restricted.

Legacy provider routing sends managed native Responses models through the local compatibility route, including when global auditing is off. It preserves native model IDs so existing conversations can continue. Turning legacy routing off restores the saved upstream address and credential. Delivery to a closed client remains pending until it connects; keep Vary AI running until restoration finishes. Official models remain unchanged. Load a build containing the fix and verify multiple turns in the failed conversation. A single successful probe or usage-accounting row with status 200 does not establish that a conversation works. See the [reproduction and regression evidence](qa/2026-11-03-pending-bug-review.md#route-only-http-502-follow-up).

### TRAE CN switching reports a model configuration failure

Shared catalog additions publish their final readable label immediately. Older bridges briefly published `VaryAI/shared_catalog_connection/<hash>` while discovering a new native model ID, then renamed it after refreshing the model list. This caused the picker to alternate between an internal marker and the readable label during synchronization. Load a build containing this fix to refresh the resident helper; shared model request IDs remain unchanged, and interrupted writes still recover through a unique native model at the exact local shared endpoint.

TRAE can keep an older model-list cache after a custom model is added. Older Vary AI bridges may then report a failed switch even though the model was saved; retrying can return a native duplicate-model error. The bridge now refreshes TRAE's native model store before matching existing models and after each addition. It recovers models carrying the provider's legacy ownership label and retains readable labels without duplicating or adopting unrelated user models. Load a build containing this fix so Vary AI refreshes the resident helper, then apply the provider again. Direct custom-provider switches also withdraw the previous managed models before adding the target, because TRAE rejects overlapping request model IDs under different labels. A failed switch attempts to restore the previous models and retains the previous provider selection; an incomplete restoration is reported explicitly.

### TRAE CN reports `routing_local_clients_only` with HTTP 403

This response comes from Vary AI's local ingress before connection authentication or an upstream model request. A native TRAE transport can attach Fetch Metadata headers with no `Origin`, or with `Origin: vscode-file://vscode-app`. Older builds reject any request carrying those browser-like headers, even over loopback. An earlier fix covered only the explicit native origin, so native requests carrying `Sec-Fetch-Site` without an origin still returned 403.

The Agent ingress permits native Fetch Metadata with either no origin or this exact, single origin only for `POST /connections/trae/v1/chat/completions` with a verified loopback TCP peer. The TRAE connection must still be enabled and its credential valid. Other origins, including the literal `null`, duplicate origin values, nonloopback callers, other Agent routes and browser preflight requests remain rejected; this does not enable CORS or identify a caller by its user agent. Fetch Metadata is not authentication. Rejection diagnostics record only fixed categories for the peer, method, route and origin, plus the presence of Fetch Metadata; they omit header values, credentials, query strings and request bodies.

Run a Vary AI build containing this fix, then retry the request. Editing an upstream key or changing models does not resolve this ingress rejection. Source changes do not update an already running installed application; installing or replacing that application is a separate explicit action. Synthetic proxy tests cover JSON and streaming requests, not live TRAE acceptance.

### TRAE CN reports `agent_connection_unavailable` with HTTP 401

This response comes from Vary AI's authenticated local Agent endpoint before an upstream model request is sent. Check the TRAE entry under Agent connections and retry delivery if it is pending. A visible Vary AI model in TRAE does not establish that its current connection has been verified.

TRAE can return provider-prefixed model names and sealed API keys in its native model list. Vary AI normalizes the model names and verifies sealed values against fingerprints captured after its own successful configuration write. The verification records contain hashes, not API keys or sealed credentials; changes to the requested credential, native credential, endpoint, protocol or model invalidate verification. Older helpers are refreshed automatically. If ownership metadata is missing, shared catalog delivery can recover an unambiguous native entry only when its model ID, protocol, full loopback Agent endpoint and expected readable label all match. Unrelated or ambiguous models are retained and require explicit resolution.

### TRAE CN reports `routing_unknown_continuation` with HTTP 409 after a tool call

TRAE can send Chat Completions history without a stable session header. Earlier builds could locate the observed tool-call owner but still reject the next request because the native Chat path required an explicit session binding. A text-only connection check does not exercise this failure: the request that returns a tool result, and later messages replaying that history, can return 409 before contacting the upstream.

TRAE also replaces upstream tool-call IDs before submitting the assistant/tool history. For the authenticated TRAE Chat endpoint, an unnamed continuation can resume through observed call IDs or hashes of complete observed function names and JSON arguments. A rewritten ID requires its matching assistant function payload in the same history; a tool result alone cannot establish ownership. Streamed arguments are assembled by choice and tool index and recorded only when the choice finishes. Only hashes enter the existing bounded, encrypted ownership store. Every call must resolve to the same exact destination within the same Agent and model-alias scope; conflicting payload owners remain rejected. The wire request retains its original IDs, tool calls, tool results, reasoning and other fields. Queued encrypted ownership records allow a compatible restart to restore that owner, including when target order or the preferred member changes. No conversation identity is guessed from prompt text. Other native protocols keep their existing session requirements.

Retry the affected conversation after the updated backend has loaded. Older records contain only the original IDs; those records cannot recover a rewritten ID whose function payload was never observed by the updated backend. Synthetic regressions cover rewritten IDs in JSON and fragmented streaming responses, interleaved tools, changed arguments, result submission, later user messages, restart recovery and rejection of foreign or ambiguous calls.

### TRAE CN reports `Connection timeout` with HTTP 500

TRAE can abandon a custom-model request after roughly 90 seconds without response headers. Its UI reports HTTP 500, while Vary AI records status 499 when the client disconnects. A routing trace containing an attempt without a connected step means the upstream has not returned its response headers; it is distinct from a continuation rejection or a completed model response.

Both TRAE editions wait for the upstream response before opening a streaming Chat response. This lets the client receive the actual HTTP status even when an upstream rejection arrives late. SSE begins when the upstream accepts the request. The client's own response-header timeout still applies while routing waits.

## Windows VC++ runtime errors

If launch fails with a missing `VCRUNTIME140_1.dll` or `VCRUNTIME140.dll`, an older artifact may still depend on the external Visual C++ runtime. Use the platform vendor's official runtime installer for the artifact's architecture when necessary; do not download individual DLL files from third-party sites.

For a new build, use `pnpm build:windows` and follow the [Windows build guide](guides/local-windows-build.md#cross-build-windows-x64-from-macos). The build helper requests `STATIC_VCRUNTIME=true` and rejects a generated EXE whose import table still contains the checked external VC++ runtime dependencies. Verify the exact public source SHA and artifact SHA-256: a version label alone cannot distinguish rebuilt packages.

Check a downloaded artifact in PowerShell, substituting its actual filename:

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath "$env:USERPROFILE\Downloads\Vary AI-Windows-setup.exe"
```

## macOS file dialogs appear in English

The Finder-style Open and Save panels use the language macOS selects for the
application. Vary AI's renderer language setting does not translate native
labels such as Open, Cancel, or the sidebar. A bundle that omits supported
localizations can fall back to English even when macOS and the renderer use
Chinese.

Current packaged and development bundles declare English, Simplified Chinese,
Traditional Chinese, and Japanese. For a development build, rebuild and restart
the native process to regenerate the bundle; a renderer refresh is insufficient.
For an installed build, verify that the package contains the corrected metadata
and fully restart the app after updating. If the panel is still English, check
Vary AI's per-app language preference under macOS System Settings > General >
Language & Region as well as the system's preferred language order. Retest the
actual installed app's file dialog; a metadata test does not establish visual
acceptance of an older or already running build.

## macOS notifications

If events and in-app messages appear but system banners do not, check the notification permission and presentation options in Vary AI settings and macOS System Settings. Test foreground and background delivery separately. System acceptance of a notification does not prove that a banner appeared.

The macOS implementation uses `UNUserNotificationCenter` for permission and delivery; it does not fall back to legacy notification APIs when the application identity is unavailable. Source changes require a rebuilt development instance or a newly packaged application. Development builds use a separate temporary app bundle and do not replace an installed application. Exit an existing instance normally before starting a separate one.

Screen sharing or mirroring can suppress notification banners and sound. Check the macOS setting that permits notifications during sharing. In-app warnings are independent of system delivery; a recorded warning does not prove that the user saw a banner.

## Windows notifications

Windows has no notification authorization prompt. Permission status is read from the per-user notification switches: the global toast switch under `HKCU\Software\Microsoft\Windows\CurrentVersion\PushNotifications` and the per-app `Enabled` switch under `HKCU\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\<identifier>`, where the key is the same Tauri identifier the notification plugin posts toasts under. An absent switch keeps the Windows default of allowed delivery; only an explicit disable reports the permission as denied. If the switches cannot be read or interpreted, the status stays unknown and the settings panel asks the user to confirm in system settings instead of guessing.

The banner and sound rows are not reported on Windows because no stable API exposes those sub-toggles. Changing the per-app switch requires the system notification settings page; the in-app "Open notification settings" action jumps there. Focus assist, do-not-disturb, and presentation modes can still suppress banners after delivery is allowed.

## TRAE starting-model selection

The TRAE CN row uses the shared model picker to choose a starting model for new
conversations in native modes that support that model. The bridge keeps explicit
selections in existing conversations. A pending bridge status means the saved
selection has not yet been acknowledged by native persistence and selection
readback. Open TRAE CN yourself, and restart it once after the initial bridge
setup if requested. The floating assistant alone is not a supported chat window.
Ordinary catalog refreshes preserve subsequent model choices made inside TRAE;
explicit reapplication applies the preference saved in Vary again.

### ChatGPT browser sign-in keeps waiting after consent

Browser consent must return to `http://localhost:1455/auth/callback` before
Vary AI can exchange the authorization code and save the account. If the browser
cannot open that final local page, paste its complete address into **Callback
URL** in the same active login panel and select **Finish sign-in**. Keep the
address private: its query contains temporary authorization material. Login
attempts expire after ten minutes; start a new attempt if it has expired.

The login panel's proxy selection controls Vary AI's authorization requests,
independently of the browser's network configuration. A successful browser page
does not establish that the token endpoint is reachable from Vary AI. Token
exchange has a 30-second request deadline, including reading the response body,
for global, direct, and custom proxy selections. Older builds inherited the
shared client's ten-minute timeout when using the global proxy selection, which
could leave the panel waiting long after consent.

The callback starts token exchange in the backend; renderer polling only reads
status. The browser reports success after the account is stored. A stale Codex
login listener is asked to release port 1455 before bounded retries; an unrelated
listener is left in place and the pasted-address fallback remains available.
Local callback aliases (`localhost`, `127.0.0.1`, and `::1`) are accepted only
with the expected port, path, and state.

This behavior follows [Magpie browser sign-in at revision
`8a7f77c`](https://github.com/yetone/magpie/blob/8a7f77cb716da80d48767b1dcd03bbe8629eec1d/internal/provider/signin.go).
Token requests send Codex originator and versioned client identity and accept
JSON, with a one-MiB response limit.

The client identity includes Codex's operating-system version, architecture, and
terminal label on macOS and Windows. Browser and device sign-in require the
three credentials and an email in the ID-token payload, as Magpie does; they
do not impose an additional JWT-header, subject, or workspace requirement.
Missing workspace IDs are kept empty and omitted from upstream headers rather
than replaced with a local account ID. Legacy imports retain their existing
identity and workspace checks.

Signing in to an existing email/workspace updates its credentials in place and
preserves its local account ID and provider bindings. Different workspace seats
remain separate. Targeted reauthentication still rejects a different account,
and cancellation or a newer login generation prevents an older commit.

A directly selected or custom login proxy is saved with the account, including
across restarts, and used for token refresh, quota, discovery, and forwarding.
Reauthentication inherits that selection unless explicitly changed. Selecting
**Global proxy** clears the account override and follows future global changes.
These account settings and credentials stay in the existing private OAuth store;
older records need no migration.

Failure pages and the login panel distinguish transport failures, the
30-second deadline, HTTP rejection, invalid credentials, account mismatch, and
storage failure. HTTP rejection shows its numeric status. Diagnostics record
fixed stage names and explicitly recognized OAuth error codes, never arbitrary
vendor descriptions. They omit callback URLs, authorization codes, PKCE
verifiers, tokens, proxy addresses, and upstream response bodies. **Device code
sign-in** is available from the panel when the browser callback cannot be
completed.

### Codex subscription plan and sign-in status disagree

The plan shown for a Codex account comes from local identity claims and can remain available after authorization is rejected. It does not establish that the credentials still work. Provider rows give known sign-in failures priority over the cached plan and show **Logged out** when a selected account needs reauthentication. Opening the list reads local observations without renewing credentials or probing the vendor.

The account editor shows **Re-login required** and a **Re-login** action for rejected, missing, or unreadable credentials. Managed accounts use targeted device login, preserving their local account ID and provider bindings. Reauthenticating a native account selects the resulting managed credential in the current provider draft; save the draft to retain that choice. This action does not overwrite Codex's native login file. Successful login refreshes allowance and model observations while retaining unsaved model choices. Temporary network and allowance-service errors do not mark an account logged out. Definitive managed refresh-token rejections and allowance HTTP 401 observations are retained locally across restarts, and stale responses cannot mark a newer token generation as rejected.

### Other subscription accounts need signing in again

Claude, ChatGPT API, GitHub Copilot, Gemini CLI, Antigravity and Grok use the same sign-in status priority as Codex: known rejected credentials override a cached plan in the provider list. Each retained account row offers **Re-login** when its local status requires authentication. Plans are shown only when observed from provider metadata; an unknown plan is not evidence of a failed sign-in. Provider-list and account-status polling reads local state and does not probe subscription vendors.

Google and ChatGPT API reauthentication validates the returned identity before updating the existing local account. Claude reauthentication runs in a separate managed home and keeps the existing provider binding only for the same login identity. The old credential remains intact if the new login fails or is cancelled. Copilot and Grok reuse their supported device login; signing in with a different identity adds that identity without silently changing the provider's account selection. Signing back into the bound account preserves selected models. Copilot's GitHub HTTP 401 responses and native subscriptions' definitive OAuth rejections are saved locally; rate limits, permission failures and service outages do not count as revocation. Known native subscription HTTP 401 responses also update the local status without changing the forwarded response.

### Subscription account allowance and model controls

The subscription provider editor reads allowance separately for each retained managed account. Claude uses its managed credential directory, Copilot and Grok use the explicit account ID, and Gemini CLI and Antigravity use the selected Google credential and project. Antigravity prefers shared quota groups when supplied and otherwise shows per-model windows. ChatGPT API has no separate allowance endpoint in this integration and says so. A missing field never implies a full allowance. Refresh failures preserve the last successful meters with a stale notice; a definitive rejected authorization clears the meters and refreshes local sign-in status. Raw vendor errors and credentials are not rendered or retained in the allowance query cache.

Each account has a refresh action and removal action. Removing a managed Copilot or Grok account clears a matching provider draft selection after removal succeeds. The model section supports selecting all, selecting none, manual model IDs, catalog refresh and existing per-model preferences. These controls retain the provider's explicit account binding; they do not enable multi-account fallback for subscription types whose routing schema supports one account.

### Provider catalogs and routing-group recovery

API key formats differ by vendor. Vary AI checks missing values, control
characters, the 16,384-byte key limit and the limit of 64 additional keys before
saving. A structurally valid key still needs vendor authentication; saving it
alone does not establish access to models.

For a Gemini-compatible gateway, model discovery first uses its native catalog.
If that endpoint is unsupported (404/405), discovery tries the OpenAI catalog
under the same URL prefix and origin. Explicit catalog overrides are not
replaced. Gemini account discovery accepts missing quota-bucket metadata without
inventing preview-model access; authentication and project errors remain errors.

Claude Code custom picker entries require a client that supports `modelPicker`
(v2.1.242 or later). An existing user model allowlist includes Vary AI's published
entries while connected. Administrator-managed restrictions still apply. See the
[official picker reference](https://code.claude.com/docs/en/settings-reference#modelpicker).

Deleting a saved routing group now retains its definition in **Removed groups**,
including when automatic discovery is off. Restoring validates its provider
references and current group limits, and advances its revision so stale edits
cannot overwrite it. A failed restore keeps the removed record. Previously
deleted manual groups have no retained definition and cannot be reconstructed.

## Desktop restart does not reopen the client

A confirmed restart requests normal termination and verifies that the original
process exited before reopening the selected installation. Save your work first.
A neutral capsule below the Agent name distinguishes an app that could not be
asked to quit, an app that remains open (check its window for a confirmation),
and an app that exited but could not be reopened. Follow the prompt to quit or
open the app manually. The normal status returns after eight seconds. Hover over
a truncated message to read it in full. Process identity and configuration
conflict checks still apply.

For DeepSeek Harness on Windows, restart identifies `DeepSeek Harness.exe`
under a supported machine-wide or per-user install location. It does not
restart the Harness CLI or a copied executable outside those locations. If
needed, save your work, fully exit Harness (including its tray instance),
and reopen it manually. Start a new session to check the configured default
model.

On Windows, Codex restart supports the Codex Store package and classic desktop
installs in the standard `Codex` folder. It does not restart the regular ChatGPT
desktop or Codex CLI. For a desktop installed elsewhere, fully exit and reopen
Codex manually.

## An Agent update result needs verification

An update command finishing does not establish that the expected version is
available. Vary checks the installed version up to three times, including when
it still reports the old version. A result awaiting verification is a neutral
message, not an update-failure alert. Use **Recheck version** to read the version
again without running the installer. A later confirmed newer version clears the
unverified result. If the version remains missing or unchanged, check the
client's installation and the CLI selected by your terminal before updating again.

## Routing groups take a long time to refresh

**Refresh** reloads routing groups and provider options from saved catalogs. It
has its own progress state and does not start an upstream catalog fetch.
**Sync models** explicitly fetches enabled upstream catalogs, then reloads the
list and schedules the existing global and Agent catalog publication queues.
Group editing and ordinary list refresh remain available during synchronization.

Catalog synchronization uses four concurrent upstream jobs, starting queued jobs
as soon as any slot completes. Official account variants inside a pool also run
with bounded concurrency. One upstream pool has an eight-second work budget;
the full round and optional public model metadata fetch share a thirty-second
network deadline. Local cache reads and persistence can add overhead after that
deadline. Jobs that have not started when the deadline expires read cached data
without issuing another network request. Output ordering remains stable.

On timeout, VaryAI reloads the currently valid identity-scoped cache, including
accounts already saved by a partially completed pool. An authentication token
refresh that has already started finishes its persistence independently of the
catalog deadline; no further catalog request starts after its waiter times out.
Missing or revoked
identities remain unavailable; synchronization never borrows another account's
catalog or changes saved model selections. The result reports updated, cached
and unavailable upstream counts. A cached result is not a successful fresh fetch.

The fixed diagnostics `Routing catalog preparation completed` and
`Routing catalog synchronization completed` record phase durations and outcome
counts without endpoints, credentials, account identities or request content.
These timings distinguish discovery from subsequent local list reads and
background Agent publication. Native Agent configuration and protocol adapters
retain their existing platform support and consent requirements.

## Export the diagnostic bundle (.zip)

Open **Settings > Advanced > Application Diagnostic Logs > Export Diagnostics (.zip)**
and choose a save location (default filename `varyai-diagnostics-YYYYMMDD-HHMMSS.zip`).
VaryAI writes a self-contained local `.zip` archive without uploading it:

- `logs/varyai.log` (optional if missing/empty): raw byte snapshot of the current
  `varyai.log` from `~/.varyai/logs/varyai.log` without export-time redaction, preserving
  exact line order, long lines, and final lines.
- `logs/<rotated>` (up to 2 newest rotated `varyai_*.log` / `varyai.log.<n>` files,
  bounded to the trailing 25 MiB each).
- `crash/crash.log` and `crash/crash.log.1` (when present under `~/.varyai/`, bounded to
  the trailing 10 MiB each).
- `diagnostics-summary.json`: sanitized summary (`schemaVersion: 1`) containing app
  version, OS/architecture, logging config, sanitized proxy metrics (excluding raw error
  strings and credentials), status of all 21 supported Agents, currently active in-flight
  requests, and the last 200 `[AgentDiag]` lines.

Non-allowlisted files (configurations, databases, third-party files, and symlinks) are
never collected. Export fails closed on unsafe destinations (live source files, hardlink
aliases, symlink destinations) or when no active, rotated, or crash log exists. Existing
logs can still be exported when logging is disabled or the settings query fails. Review
`varyai.log` before sharing externally if raw local paths or diagnostic details could be
sensitive.

New `[Diagnostics]` events include application version, OS, architecture and build
mode; connection/disconnection, configuration reapplication, confirmed desktop
restart and model-control authorization record start, outcome, duration and a
fixed failure category. Process-local operation IDs correlate each start/result
pair. These events exclude model selections, private native errors, credentials
and request bodies. Logging obeys the configured level and enable switch. A
successful connection command means the operation returned successfully, not that
the native application has been manually verified. Existing status/recovery UI
remains the source for that distinction. Export events record cancellation,
failure, source bytes, archive bytes and file count without destination paths.

The diagnostic bundle command (`export_application_log`) requires the rebuilt application
backend. A frontend connected to an incompatible legacy backend reports an update/restart
prompt instead of invoking old broad exporters. See the
[coverage ledger](qa/agent-feature-coverage.md#application-log-export-and-operation-diagnostics)
for synthetic checks and native/platform verification limits.

## Dynamic system proxy detection and fallback

When Vary AI has no explicit global proxy configured, upstream forwarding resolves
proxies dynamically in the order: process environment variables
(`HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`, `NO_PROXY`, skipping entries pointing
to Vary AI's own local listener port) followed by OS system proxy settings
(macOS `scutil --proxy` and Windows `HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings`),
cached with short TTLs (15s when a proxy is set, 2s when none).

- **Dead loopback system proxy fallback**: if a system proxy points to a
  loopback port (`127.0.0.1` / `localhost` / `::1`) where nothing is listening
  (for example after a VPN or proxy client exits without clearing system
  settings), Vary AI skips that dead entry and falls back to direct connection,
  re-probing every 2s so restarting the proxy client automatically restores
  proxied forwarding. An explicit global proxy configured inside Vary AI is
  never silently bypassed.
- **Connection pool invalidation and immediate retry**: `reqwest::Client`
  instances are keyed by the effective proxy snapshot, so changing or disabling
  a proxy rebuilds clients and drops stale idle connections, while background
  stale-while-revalidate probing keeps request hot paths non-blocking. System
  SOCKS5 proxies use `socks5h://` for remote DNS resolution. On non-DLP
  connection failures, forwarding across both `reqwest` and `hyper_client`
  forces an immediate proxy refresh and retries once if the effective proxy
  changed.
- **Loopback and LAN bypass**: loopback destinations are never proxied, and
  system proxies automatically bypass private/LAN addresses and OS `ExceptionsList` /
  `ProxyOverride` rules.

## Agent connection works, then a model update reports 401 or 503

A client may replace its configuration while Vary AI is publishing model
changes. **Connected · model list sync pending** means an existing local
credential is still admitted, not that all models remain available. Allow the
client to finish writing. Vary AI retries delivery after delays of 0.5, 1.5
and 3 seconds. If the notice remains, check the client's file format and
permissions, then use the existing retry action or republish the catalog.
A changed owner, invalid private receipt or explicit disconnect is not a
transient publication failure. Do not paste tokens into a bug report.

For T3 Code, a 503 at `/connections/t3code/v1/responses` is not proof of an
upstream outage or of an invalid token. Match its time to `[AgentDiag]
HTTP_ERROR` in the Vary AI log and check `origin`, `stage`, `code`, `detail`,
`attempts` and `upstream_status`:

| Origin | Typical code | Next step |
| --- | --- | --- |
| `local_auth` | `agent_connection_unavailable` | Check registration or client reload; see the 401 details below. |
| `catalog` | `routing_catalog_stale` | Wait for a fresh publication; withdrawn targets stay unavailable. |
| `security` | `dlp_unavailable` | Check local security initialization. Security failures are not bypassed. |
| `gateway_policy` | `gateway_policy_unavailable` | Check gateway policy storage separately from catalog health. |
| `upstream` | `routing_upstream_rejected` or `upstream_error` | Check actual upstream status, attempts and provider availability. |
| `local` | `routing_all_members_paused` | Check local routing configuration and member health. |

If there is no matching gateway request, check whether the desktop client
actually reached loopback. Managed T3 driver environments, supported native
configuration projections and Vary AI child launches merge `127.0.0.1`,
`localhost` and `::1` into proxy exclusions. Reload the affected client after
configuration changes. Independently launched shells, OS package activation,
already running applications, and tunnel or system proxy software can still
require explicit direct rules. Vary AI does not change the system proxy or
route the upstream provider outside its configured proxy.

## Pinpointing Agent HTTP 400/500 errors and stalled requests

Exported application logs (`varyai.log`) record structured `[AgentDiag]` and `[Diagnostics]`
lines with millisecond timestamps, while suppressing noisy `INFO`/`DEBUG`/`TRACE` logs from
underlying networking/UI crates (`hyper`, `h2`, `reqwest`, `rustls`, `tao`, `wry`, etc.):

- **`[AgentDiag] HTTP_ERROR`**: emitted once for every Agent HTTP `>= 400` response (`WARN` for
  4xx, `ERROR` for 5xx). Inspect `agent`, `route`, `status` (returned to client),
  `upstream_status` (returned by upstream, if contacted), `stage` (exact failing step such as
  `connection_auth`, `body_read`, `native_request_decompress`, `dlp_inspect`, `req_convert`,
  `upstream_send`, `upstream_rejected`, `resp_convert`), `code`, `detail`, `provider`, `model`,
  `proto`, `attempts`, `elapsed_ms`, `stage_elapsed_ms`, and bounded `hints=[...]` (fixed safe
  classification labels such as `tools`, `strict`, `context_length`, `html_response`,
  `server_error`, `upstream_timeout` — never raw credentials, prompts, or upstream error text).
- **Local Agent 401**: for `stage=connection_auth` and `code=agent_connection_unavailable`,
  inspect `detail` in the diagnostic log. `registration_missing` means the gateway had no
  active registration, `credential_missing` means it found no usable credential header,
  `credential_mismatch` means the supplied credential differed from the registered one, and
  `registry_unavailable` indicates a registry access failure. If the gateway removed a
  registration, search for `[AgentConnections] Registration revoked` for that Agent and check its
  `reason`. These fields contain fixed categories. The client receives the same generic 401.
  A failed shared routing catalog refresh preserves existing Agent registrations and withdraws
  the failed catalog from routing. Authenticated requests can receive 503 while refresh fails
  and retry with the same credential after publication succeeds.
- **`[AgentDiag] RETRY`**: emitted during failover/retry attempts before a request fails or
  succeeds, showing `attempt`, `provider`, `model`, `reason`, and `upstream_status`.
- **`[AgentDiag] STALLED` / `STREAM_STALLED` / `STALL_RESOLVED`**: emitted by the 2-second proxy
  watchdog when an active request blocks pre-header (`10s` / `30s` / `90s`) or mid-stream
  (`30s` / `90s` / `240s`), identifying the stuck `stage`, `provider`, `model`, and idle duration.
- **`[Diagnostics] ActiveRequest` & `diagnostics-summary.json`**: flushed into `varyai.log`
  and embedded in `diagnostics-summary.json` right before **Export Diagnostics (.zip)** runs,
  capturing any live blocked requests alongside all 21 Agents' takeover/connection status and
  the last 200 `[AgentDiag]` events.
