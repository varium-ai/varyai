# Shared Catalog and Agent Connections

Vary's main application uses a resource-oriented model inspired by
[the reference implementation](../../third_party/routing-reference/NOTICE.md). Providers, model metadata, routing
plans, and Agent connections are separate resources. Adding a provider never
requires choosing an Agent, changing a current provider, or rewriting a client's
configuration.

## Resource flow

1. `routing_upstreams` stores native API providers and Codex account policies with
   revision checks and redacted control-plane responses. The retired provider
   contract is discarded, without translation or retained origins. Shared client
   configurations remain owned by their source applications. Providers enter the
   catalog only through an explicit add or external import; startup and refresh
   never register client configurations automatically.
2. The shared menu publishes direct models from every available provider, plus
   enabled routing groups. A client's current provider can prioritize its starting
   model but cannot hide other providers. Stable aliases disambiguate equal model
   names from different providers.
3. Agent connection adapters project this menu into native tool configuration.
   Claude Code, Claude Desktop, Pi, WorkBuddy, OpenCode, Gemini CLI, Grok Build,
   OpenClaw, Hermes, Qoder CN, Kimi Code, Qwen Code, and ZCode consume the authenticated
   `/connections/{agent}` ingress. Codex retains its field-owned Responses menu
   adapter and native account compatibility protections.
4. The Agent ingress resolves a shared alias directly against an immutable global
   execution snapshot. It does not look up an Agent-owned current provider. Agent
   identity, DLP inspection, optional gateway budget policy, tool observations, and
   asynchronous usage accounting remain independent of the upstream protocol.

Cross-protocol execution uses the [shared request, reply and event IR](protocol-conversion.md),
with separate readers and builders for Chat, Responses, Anthropic and Gemini.

Shared menu preparation freezes each configured subscription account's identity,
but does not refresh access tokens or wait for quota observations. A temporary
authentication outage must not remove explicitly selected account models or the
automatic groups they share with relays. Actual generation refreshes credentials
for that frozen identity and still rejects removed, changed, or expired accounts.
Single-session previews retain their eager authentication check. Account model
visibility, disabled providers, usage-only policies, and explicit group publication
continue to filter the catalog. Account entries retain their provider's name even
though their transport deliberately has no static upstream configuration.

Routing mutations invalidate the Agent model catalog as well as the gateway
catalog, so opening a picker after a group edit does not reuse an obsolete list.

The provider list header places Import Provider directly before Add Provider.
Import opens the existing preview dialog without entering provider selection;
closing it restores focus to the import action and preserves list filters and
selection. Provider selection retains subscription sign-in, vendor search and
custom provider creation.

Custom API provider editors place the icon controls above the provider name.

Batch provider deletion shows a spinner on the confirmation button and keeps the
confirmed count fixed until the batch finishes. It does not set the page-wide busy
state. Completed removals update the local list before background catalog refresh,
so deleting the last provider leaves Add Provider available immediately. A failed
batch retains only the providers that were not removed for a later retry.

Pi, Hermes, Grok Build, Kimi, Qwen and ZCode use readable native model selectors
with the same model, supplier and VaryAI labels as the shared catalog. Equal labels
receive numeric suffixes while retaining distinct internal routes. Catalog refresh
migrates earlier hash selectors and Pi model scopes without changing native model
choices. Both readable selectors and earlier internal aliases remain routable, so
existing conversations can continue after the display names are upgraded.

The Codex provider editor reconciles native and managed account rows using the
stable token subject together with the ChatGPT workspace ID. Email addresses do
not establish identity: a personal seat and a team seat may share an email.
An exact match is displayed once, preserving the first selected credential source
and its position. Local aliases prevent the managed-auth status query from adding
the duplicate row back. Opening the editor neither deletes accounts nor rewrites
the native login or saved provider policy; a later explicit save removes duplicate
selections. Identity claims and credentials remain in the backend.

The provider list shows the selected Codex accounts' observed subscription plans
(for example, ChatGPT Plus or ChatGPT Pro), including switched-off providers.
Repeated plan labels are combined; different plans remain visible in the tooltip.
Missing or unrecognized plan claims keep the generic subscription label. The
summary reads only local native and managed identity metadata, without renewing
credentials, requesting allowance or opening the editor. These display fields are
not saved in provider configuration.

Ready Codex account rows load vendor allowance independently when the editor
opens, without blocking edits or saving. Account-scoped query entries share
in-flight work and cache each completed attempt for 60 seconds, including
failures; reopening within that interval does not request again. Manual refresh
bypasses freshness. Transient refresh failures keep the last successful meters
with a stale label; unavailable credentials hide those meters. Empty results are
not zero usage. Only the allowance endpoint is called: no inference probe, login
file rewrite, or policy save is performed. Vendor error text is not retained in
the renderer's allowance cache or displayed in the editor. Reset-card controls
are not supported by the current allowance DTO.

Explicit subscription imports retain a bounded access token only when its user
and workspace match the imported identity and its expiry is known and still in
the future. Its original refresh timestamp and expiry are preserved in the
private account store, so restarting does not force an unnecessary OAuth refresh.
These credentials never enter provider DTOs. Import rollback does not publish
access-cache entries, and reimport cannot replace a different refresh-token
generation. Managed refresh uses the native Codex JSON contract without adding
scopes. Credential-generation changes invalidate retained imported access.
Refresh-token invalidation requires an explicit vendor error rather than a bare
403; allowance 403, 429 and 5xx responses report a failed read, not a logout.

Pre-fix imports with no generation timestamp may recover an existing access token
from Codex's local file in memory only, requiring the same stable user, workspace
and exact refresh token. No source account is created, selected, removed, or
rewritten, and Magpie files are not read by that recovery path. Expiry, missing
credentials, parse failures and transient OAuth/network failures have distinct
allowance states; a generic source-unavailable error is not proof of logout.

Agent connections accept Anthropic SDK token-count requests at
`/connections/{agent}/v1/messages/count_tokens`, including `?beta=true`.
Authentication, catalog freshness, gateway policy and DLP inspection still apply.
An Anthropic target uses its native count endpoint with the exact selected model
and existing request fields; the SDK beta query is omitted for counting. Other
target protocols return the local text-and-tool-schema estimate without sending
a generation request or refreshing subscription credentials. Counting does not
claim conversation continuations, run the intent classifier or record generation
usage. Unsupported query options and inputs without an available local estimate
return sanitized errors.

## Provider model selection

New API providers start with an optional comma-separated model list. Editors
keep the vendor catalog separate from explicit selections, offer vendor, picked,
best-in-family and usage-only modes, and use one searchable chip list. Fetching
models updates candidates without selecting them or opening a second picker.
Names, reasoning levels, image support and context metadata remain attached to
the exact model ID. Changes are persisted only on Save.

## Reasoning capabilities across Agents

API model discovery retains supported reasoning levels, an explicit reasoning
switch, and image input support through selection, saving and catalog caching.
The shared resolver uses exact user overrides first, then vendor declarations,
then normalized model identity in the public models.dev catalog. Maker entries
take precedence over relay votes; tied relay declarations remain unknown.
Explicit empty levels, switch-only models and disabled reasoning do not acquire
invented effort levels. A reduced models.dev maker snapshot supplies explicit
effort facts when public discovery is unavailable, including for old rows that
contain only a model ID. Fresh public facts take precedence over that snapshot.
Official account catalogs keep their own declarations; a missing declaration
can use the same exact-model effort facts without adding account models or
borrowing another account's context capacities. Reimport is not required.
Public capability refreshes do not change transport or continuation identity.

Native projections publish Codex reasoning levels, Pi thinking maps, OpenCode
variants, Claude Code model capability flags, WorkBuddy supported efforts,
Grok Build reasoning efforts, OpenClaw reasoning support, Qoder thinking
capabilities, Kimi Code effort lists and ZCode reasoning options. Client versions
must support these native fields. Gemini CLI, Qwen Code and Hermes retain their
native controls; no unsupported picker schema is invented.
Claude Desktop uses its native effort-aware gateway alias for models with
supported effort levels and publishes `maxEffort` in the profile plus
`max_effort_level` on model discovery. Previous hashed aliases remain routable,
including the `[1m]` variant, so existing conversations keep their destination.
The profile seeds an imported default effort for its first model when no Desktop
preference exists; refreshing preserves the user's existing preference. Desktop
currently chooses its native effort menu by model identity; sparse upstream
levels are fitted by the gateway rather than represented as unsupported custom
profile fields. Models with unknown efforts use a neutral `anthropic/vary-*`
compatibility alias instead of a Sonnet identity, so Desktop does not choose an
unrelated provider as its small/fast model. Older Sonnet, effort and plain
hashed aliases remain routable.
The native alias changes which model identity Desktop's embedded Claude Code
recognizes; it never changes the actual upstream model or provider.

Anthropic history with unsigned thinking text, including a missing, null or empty
signature replayed by Claude Desktop, does not require an opaque continuation
binding when selecting another model. This rule applies at the shared Agent
ingress. Nonempty signatures and redacted thinking still require their original
continuation owner; their validation is not bypassed by a model selection.

The same rule covers complete Responses `reasoning.summary` text, including the
visible Gemini summaries replayed by Grok Build. Their display item IDs do not
establish continuation ownership or collide with opaque state from another chat.
The original history is forwarded intact. Encrypted reasoning, empty or incomplete
reasoning references, tool results and previous-response references retain their
existing ownership checks.

Desktop's automatically generated titles follow the lead model. The gateway
recognizes Desktop's short tool-free requests and Claude Code's explicit title
system prompt, preserving intentional classifier and subagent model choices.
When available, bounded in-memory session bindings distinguish concurrent chats;
requests without a session binding use the latest lead model, matching the
reference fallback. Only the latest catalog alias is persisted asynchronously
in `claude-desktop.model`; caller session identifiers and prompts are not saved
there. Before a lead model exists, auxiliary calls use the first visible model.
Subagent turns do not replace the lead preference.

Connection checks resolve the model or routing group named by Desktop, including
previously published aliases. A removed alias returns a model-unavailable error.
Only a bare native Claude model name without a mapped route uses the current
Code, Cowork or Chat selection, falling back to the first visible model.
The exact one-token check receives an output-token
floor of 16 for OpenAI-compatible upstreams and bypasses paid routing
classification. Title and connection-check requests are labeled in route
history. Other protocol fields and explicit model mappings retain their values.

Their supported wire-level effort fields still pass through the shared ingress
and fit the selected upstream's declared levels. Protocol conversion retains its
existing representability checks. Reapply or refresh connected configurations
and reload the client to observe updated capabilities; this does not update an
already running installed application binary.

## External provider imports

Provider artwork is stored with the shared provider and survives editing,
duplication and export. The editor supports built-in marks, local images,
explicit image URLs and site favicon lookup. Images render without an added
background tile; unknown providers use a neutral outline cube. Local pictures
are resized to 256 pixels with transparency preserved. Explicit URL lookups
accept public HTTPS destinations, follow bounded redirects and save the image
locally; rendering never downloads the artwork again. Import preserves supported
built-in icons and images from the source's confined icon folder without network
requests. Unavailable artwork falls back to the default mark.

The add-provider sheet opens a source-tab dialog for Magpie, CC Switch, Claude Code,
Codex and OpenCode. Magpie is shown first and selected by default. It scans only
on an explicit open. The selected count and import action apply only to checked
providers in the active source tab. Switching tabs preserves each source's
choices, while a tab with no checked providers keeps the import action disabled.
Sources are read without writes or network calls. Preview
payloads contain names, endpoint hosts,
model counts, duplicate status and opaque source fingerprints; credentials and
private headers never enter the renderer. Confirmation re-reads the files and
rejects stale fingerprints before writing a batch.

Magpie imports use the source's provider ID verbatim. Confirmation replaces a
provider already stored under that ID; it does not invent UUIDs, suffixes or
alternate names. Previously imported UUID records matching the imported API
credentials/endpoints or subscription identity are replaced with the Magpie ID.
Stored group references move to the source ID, while old client aliases are not
preserved. Invalid or missing Magpie IDs use the existing unavailable-import
state instead of generating an ID. Imported sign-ins use their source login IDs.

Magpie rows remain selectable on reimport so a fresh source configuration can
overwrite the saved configuration. The replacement is atomic with account-store
publication and respects the provider limit. Explicit key-only imports retain
the destination ID. Other source import policies are unchanged. Source files are
read-only, and the same Rust path serves macOS and Windows.

Generated local gateway entries are excluded from both the preview and the
import candidates. Detection checks every protocol endpoint against Magpie,
CC Switch and Vary defaults and configured listener ports, plus known local
takeover identities, placeholder keys and gateway paths. Loopback aliases are
normalized without DNS lookups. Standalone local model services remain eligible
when they do not match a gateway. Confirmation reads gateway settings again, so
a previously selected entry that now resolves to a gateway rejects the batch.

CC Switch imports read its SQLite database with read-only flags (or its earlier
JSON file). Stored model capabilities and manual overrides remain separate.
Claude Code imports explicit model capability flags and the selected effort;
Codex imports catalog levels and `model_reasoning_effort`, merging repeated
model IDs without losing metadata; OpenCode imports enabled reasoning variants
and model defaults. A selected effort is a default, not a claim that the model
supports only that level. These four sources follow
the reference API-provider import scope: their subscription sign-ins are not copied.
Unsupported or unresolved settings appear as unavailable, with a safe reason.

Magpie reads `providers.json` and sibling `settings.json` / `logins.json` under
its configuration directory (see the
[compatibility notice](../../third_party/routing-reference/NOTICE.md)). A file chooser supports a
portable folder or an exported `providers.json`/`logins.json`. API imports retain
exact model IDs, protocol-specific endpoints, enabled state, supported custom
headers and backup keys. Existing endpoint/credential combinations are skipped;
a matching vendor with a different credential can become another key or a
separate provider. A name collision is renamed or gets a numeric suffix. Backup
keys execute as separate immutable credential snapshots, preserving conversation
binding.

Magpie's per-model effort lists and no-reasoning choices come from
`settings.json`, keyed by the exact source provider/model identity, and embedded
`modelPrefs` when provided. Both selected models and unselected catalog candidates
retain these preferences. Its empty `efforts` list restores vendor defaults;
`reasonless: true` becomes an explicit no-reasoning override. Relevant settings
changes invalidate the preview fingerprint. Malformed or unreadable settings
fail the source read with a sanitized error. Import leaves source files intact.
Imported defaults are published where the native schema supports a model default;
an explicit current-client choice still wins and supported levels remain selectable.

Saved Codex, Claude, Copilot, ChatGPT API, Gemini CLI and Antigravity subscriptions
are selectable alongside API providers. Endpoint-free `providers.json` rows are
subscription model-policy records, not API connections with missing addresses.
They are combined with the corresponding saved authorization into one import
item per account. Hidden providers, removed logins, empty policy-only records and
unlisted plugin login history are excluded. Single-account entries use the source
provider's name; multiple accounts have distinct labels. Model counts include
subscription picks.

Tokens stay in the backend and go into Vary's service-specific private account
stores, never API-key fields or native client sign-ins. Codex authorization must
include a refresh token and an ID-token identity with a consistent workspace.
Google accounts retain their project, access-token expiry and original installed
OAuth client. Claude credentials and account profiles go into a new private CLI
home. Copilot tokens are limited to GitHub or validated GHE hosts; an imported
account's opaque binding remains stable when GitHub later supplies its numeric
identity. Reimport deduplicates without overwriting a newer local sign-in.
Import does not refresh credentials or verify a remote login; first use may
require reauthentication.
Explicit account selection is independent of the reference implementation's saved `on` rotation flag,
which can be absent for its active native login. Paused accounts and a switched-off
provider still import disabled.

Refresh tokens can rotate. Stop using the imported account in the source app before
using it in Vary; concurrently refreshing the copied authorization can invalidate
either app's session. Import leaves the source app and native client files untouched.
Provider writes are transactional. Native subscription, Copilot and Codex account
copies are rolled back when the provider batch fails, including newly created
Claude credential directories. The separate private stores do not form a
cross-file crash transaction. Treat local databases, account files and portable
exports as sensitive. Magpie API imports transfer the usable connection: endpoint,
credentials, models and supported custom headers. Advanced source-app settings
such as spending caps, rate/concurrency/queue limits, key plans and weights,
pricing multipliers, routing/fallback rules, proxies, extra request bodies and
insecure TLS are not migrated and do not block an otherwise valid connection.
The Magpie tab explains this scope before import; Vary does not enforce the
source application's omitted limits. TLS verification retains Vary's default.
Malformed addresses, missing credentials, unsafe headers and generated local
gateways remain rejected or excluded. Source files are never modified.

## Configuration ownership

Connection receipts are device-local private files under `agent-connections/`.
They contain sensitive recovery material and must not be logged, exported as
portable configuration, or committed. The control plane returns status and model
identities, never these receipts or client credentials.

The adapter journals before writes. Restore compares owned fields against the
installed, original, or interrupted-refresh generations, preserves unrelated
fields, and refuses conflicting external changes. No-clobber file replacement
uses staging and quarantine files. A partial recovery can be retried without
requiring already restored fields to match the installed generation.

Claude Desktop uses a profile-aware adapter, following the reference implementation's recovery model.
Desktop 4.4212 seals gateway credentials at rest as `__sealed__:v1:` values.
Windows opens these with the current user's DPAPI and Desktop's purpose entropy;
macOS treats an opaque seal as unknown, not evidence of a changed credential.
This exception applies only to Desktop's managed profile while its gateway
address and provider still match. Missing or different plaintext credentials,
foreign gateway addresses, and malformed documents remain conflicts. Sync keeps
sealed credentials and existing policy/user settings instead of rewriting them.
Receipts created before this compatibility fix are recognized in memory without
discarding their original recovery baseline.

On disconnect, only a still-managed `3p` deployment mode is restored. The adapter
merges its own metadata entry back to the baseline, keeps other profiles and an
externally selected profile, and falls back to a remaining profile if the saved
selection disappeared. Existing legacy Vary profiles are restored rather than
blindly deleted; newly created managed profiles are removed. Non-connection
profile settings are privately retained for reconnect, without caching the
retired local key or model list. All documents validate before restoration, and
each write retains the no-clobber checks. Suspension uses the same recovery path.

Catalog changes synchronize active adapters. If a projection cannot be refreshed,
its local authorization is revoked rather than continuing to serve stale targets.
On startup, intact device-local connections can resume when the gateway starts.
Turning off an Agent does not delete a provider or disable global security.

Connection status distinguishes externally changed fields from an inactive
runtime or a missing recovery record. A saved connection intent alone is not
reported as a configuration edit. An externally changed connection shows a red
cross and **{{app}} no longer goes through Vary**, with a **Reconnect** button
on the same line below the tool name. Other pending connections also offer
**Reconnect**. This explicit action checks the shared
catalog before changing any connection fields, restores fields still owned by
Vary, and preserves external edits as the next connection's recovery baseline.
It then installs the current shared catalog without editing login credentials.
Receiptless Codex configuration remains a recovery warning, but does not enable
the connection without an active connection or saved intent. Explicit disconnect
backs up the configuration before removing recognized Vary route selections,
catalog references, aliases and the native compatibility URL with the same local
origin. Only the top level and selected profile are detached. External fields,
inactive profiles, login information and the provider definition remain intact.
Unknown provider definitions and backup failures block these writes. The
confirmation explains the fallback to Codex defaults rather than promising the
lost historical settings. Background recovery still leaves receiptless
configuration unchanged. Selecting a shared model is an explicit reconnect that
backs up the current configuration before acquiring it.
The same recovery warning applies when only VaryAI model, catalog or provider
references remain and the provider definition is missing. Background refresh
does not claim these fields. An explicit reconnect saves a private backup and
recreates the complete provider definition; it does not invent the lost baseline.
Background refresh continues to refuse conflicting edits. An unreadable or
malformed configuration, or externally changed owned arrays, fails without
guessing its contents or element ownership. Successful
reapplication establishes configuration and local authorization, not proof of
a real upstream response; open a new tool session to verify.
Codex's official-login compatibility channel is separate from the managed model
route. Its disabled, pending, active, unsupported, revoked or recovery state does
not establish whether the selected shared model route works. The Agent row uses
configuration ownership, gateway, reload and explicit proxy diagnostics for its
main status; native compatibility alone does not show a route failure or a
Reconnect action. Actual configuration recovery still offers Reconnect, even
when official-login compatibility is unsupported. A configured status remains
configuration evidence, not a claim of successful inference.

Gateway shutdown suspends managed native projections and restores their owned
fields while keeping connection intent. A later start or explicit reconnect
rebuilds the projections from the shared catalog. Explicit stop-and-restore
removes that intent. Codex stores its desired connection separately from its
field-owned receipt, so clean-exit recovery does not silently disconnect it on
the next launch. Explicit model selections override the previous pick; ordinary
catalog refreshes preserve it. WorkBuddy and Desktop expose a native picker,
not a fictitious application-wide default model setting. Qoder CN uses its native
model picker. TRAE CN's workspace row exposes the shared starting-model picker
without a details disclosure or a separate read-only catalog preview. Compact
tray rows retain their details disclosure and catalog preview. Its
durable outbox stores the selected catalog ID separately from catalog delivery. A connected
bridge resolves the exact owned custom model and writes a manual recent selection
for each native Agent label that supports it, without a session ID. Native
persistence and selection readback must succeed before synchronization is reported
complete. Existing explicit conversation selections remain intact. Ordinary catalog
refreshes do not overwrite later native choices; reconnect, explicit reapplication,
and selection of a different starting model apply the saved preference again.
Closed or unsupported native windows leave the selection pending. Older outboxes
without a starting-model field retain native selection behavior until an explicit
selection is made. If a selected model leaves the catalog, synchronization chooses
the first remaining catalog model.

Connection detection and native starting-model observations run independently for
each Agent through `get_agent_connection` and `get_agent_native_model`. Each row
shows Checking until its connection result is available; another Agent's slow or
failed detection does not disable a completed row. Connection mutations still
invalidate the `agent-connections` and `agent-native-models` query prefixes,
including the individual Agent queries. Background refreshes retain cached data
while requests are pending. The compact list places unresolved Agents above the
Not connected group, and initial installation discovery uses row placeholders
instead of a page-wide loading paragraph. The batch APIs remain available to
other consumers; repairing an inactive individual connection refreshes only its
own catalog rather than synchronizing every Agent.

Starting-model selection and Desktop visibility use the same `SharedModelPicker`
component and `ModelPickerPopoverContent` shell. Search, provider filtering,
keyboard navigation, placement, and close behavior are shared. The Agent menu
uses the reference's 490px-wide, at most 420px-tall surface: a full-width search
row, a 43px icon rail, quiet group headings, and 34px model rows. Routing-group
models use the generic model icon, a localized `via Vary` badge, and a source
description; native configuration has its own neutral label. Reasoning ranges
and image capability icons are not shown in these menus. Recovery and TRAE
synchronization notes appear below the list. The disconnect action opens the
existing confirmation, with receiptless Codex using its non-restoration wording.
Single selection switches the starting model; only visibility mode exposes
show/hide, future-model policy, and ordering.
Disabled native selections remain read-only and opening a picker never connects
an Agent. The embedded setup picker still requires explicit confirmation.
OpenCode's native selection labels show only the model ID, removing its leading
provider ID while preserving namespaces within the model ID. The Tools row,
tray summary, and picker share this display label; native configuration and
routing identifiers retain the complete provider/model reference.

The visibility popover follows the reference implementation's compact 380px layout
(580px with more than two catalog groups and a viewport at least 600px wide).
Two groups intentionally retain the single column; model count does not control
the provider rail. List rows reserve an empty maker-icon slot when no maker logo
is known; they do not repeat provider initials or add capability badges to the
visibility list. Context windows remain visible in the quiet right column.
The visibility surface, typography, grouped spacing, segmented controls, switch, arrow,
and enter/exit motion follow the same reference. Placement selects the room
above or below the trigger, keeps an eight-pixel gap and edge inset, and limits
only the scrollable model list while retaining the header and footer.
Desktop uses immediate, serialized saves
instead of a draft Save/Cancel form. Search spans all providers, including when
a provider is selected in the rail. All/Shown/Order views share grouped counts;
newly hidden rows remain in Shown until the view changes. Bulk show/hide across
every provider requires a second click within four seconds. The footer controls
whether future models are automatically shown, preserving the current subset
when the policy changes. Failures restore the last confirmed snapshot and show
only a fixed localized error.

Model order is device-local per Agent, validated and persisted alongside
visibility. Dragging or Alt+Up/Down reorders shown models; unlisted/new models
follow the saved order. Default order clears the preference. Both the Desktop
profile's `inferenceModels` and authenticated model-list response use this
order. Hidden aliases remain routable for existing conversations. Editing the
disconnected model list does not connect the Agent or rewrite native settings.

### Additional native adapters

Installed tools belong in the main list regardless of their delivery mechanism.
Only missing tools remain in the installation fold. Gemini projects a URL-safe
model alias and uses the native Gemini wire protocol, including authenticated
model listing, generation, SSE generation, and local token estimation. Query
credentials are rejected. Grok and Kimi use TOML, Hermes uses YAML, Gemini uses
dotenv plus JSON settings, and OpenClaw uses JSON5. Private receipts carry the
format with a JSON default for existing receipts. TOML formatting, unrelated YAML
sections, dotenv lines, and top-level JSON5 comments are retained. Arrays are
conservative ownership units: conflicting external edits require intervention.
Unknown context capacity is not replaced with a guessed 200k limit.

TRAE uses a separate private delivery outbox, not Agent-owned provider records.
Explicit consent prepares its local bridge without launching the client or
enabling official-session audit hooks. The user opens/restarts TRAE; Vary can set
the starting model, and TRAE retains its native picker for conversation changes.

TRAE bridge revision 11 discovers the initialized workbench container through
its exported contract and resolves model services by their native identifiers,
rather than using build-specific module numbers. The native helper and extension
renderer share this resolver. Legacy starting-model verification discovers its
Agent-type mapper through a unique matching factory; ambiguous or unavailable
bindings remain unsupported. This covers the module renumbering in TRAE CN
3.4.17 without loading unrelated module candidates.

An acknowledgement is required before configuration is
reported as delivered. Offline cleanup remains pending; only this connection's
model namespace is removed. Authorization is revoked on failed refresh or stop.
An unchanged catalog is checked against native model ownership, endpoint and
credential inside the bridge; only a boolean returns. External native edits
revoke authorization and require explicit reapplication instead of silent writes.
An unavailable bridge is kept distinct from a verified configuration mismatch:
normal delivery waiting does not offer an Apply again action. Only a confirmed
mismatch exposes configuration repair. The page does not add a client-launch
button; users open Agents normally. Restart is offered only for a verified
running client whose launch predates its launch-settings change. TRAE uses
`argv.json` freshness for this check, so retrying delivery does not make a newly
opened client look stale. Connection queries refresh every five seconds and
remove the restart action after observing a manual reopen. The existing
background bridge refresh continues to deliver the saved connection automatically.
These adapters are tested with synthetic documents and bridge callbacks, not by
changing a real installation or account.

Doubao Work has no supported third-party model injection API. Its main row is
explicitly audit-only, delegates to the existing consent-protected official
session inspection, and offers no misleading shared-model picker. Audit waiting
and active states do not imply that its model or account was replaced.

The reference was checked against the reference implementation commit
`3bce283df43c3ce733e457daa16a69ac38bbb5fd`. This is an architectural adaptation
to Vary's Rust/Tauri runtime, not a claim of matching every reference adapter,
authentication integration, or native-account relay.

## Tool versions and explicit updates

The Tools page reads CLI versions asynchronously, independently of connection
state and model catalogs. Supported installed CLIs use the existing allowlisted
lifecycle commands. Codex's desktop App version is read separately from bundle
metadata on macOS, without launching the application; ChatGPT is not reported as
the Codex App. The Tools list hides Codex's desktop App version to keep its row
compact, while retaining the CLI version and explicit CLI updater. Other desktop
tools retain their App version labels. Other platforms omit desktop metadata that
cannot be read safely.

Update buttons are explicit user actions, never a consequence of version probing
or connecting an Agent. Two or more available CLI updates expose an Update all
bar. Background update tasks run concurrently, with backend coordination for
shared package-manager writes. A synchronous guard prevents duplicate lifecycle
starts through preflight, confirmation and execution. Connection and model writes
are guarded per selected tool, from preflight through its own version check;
unrelated tools remain usable and completed tools unlock independently. Workspace
navigation stays available, and returning to the page restores progress and
results. Multiple or unanchored installations require confirmation. Failed
preflight does not start an update. The backend generates commands from its
allowlist, not renderer input. See [Agent updates](../guides/agent-updates.md).

Each update is followed by a fresh version probe, including after command
failure. Success requires a readable installed version newer than the original;
an unchanged or unreadable version is explicitly unverified. Batches continue
after individual failures and retain a result summary with verified version
transitions. Raw process output, installation paths and commands are not surfaced
in the Tools page. Synthetic acceptance tests never execute an actual updater.

Missing tools expose an Install action directly in the expanded More tools list.
The nine allowlisted CLIs reuse the existing lifecycle installer after explicit
consent; the UI never accepts an arbitrary command. Installation rechecks presence
before running, does not replace an installation discovered during confirmation,
and shares the lifecycle-start guard for the full operation while only its target
tool's connection controls are locked. Fresh presence and a readable,
working CLI version are required before reporting success. Installation never
connects an Agent, imports its provider configuration, or writes connection fields.
Presence-only scans cover OpenCode, Pi, OpenClaw and Hermes without executing them.

Installation presence is read-only and counts a desktop app, a CLI executable,
or an Agent's configuration file. Sign-in files such as Codex `auth.json` are
not installation evidence; `config.toml` still is. A connected Agent whose
configuration was restored by Disconnect moves out of the installed group
immediately because connection operations invalidate the installation query.

Desktop-only or otherwise unsupported installers use a separate consent message
and open the tool's official installation page. This is not reported as a completed
installation; the user installs it there and explicitly rescans afterward. Failed
or unknown presence checks never offer a potentially destructive reinstall.

## UI and verification boundaries

The main sidebar separates Tools, Routing, Models,
Statistics, and Security Center. The former provider-oriented application shell
is retained only as a test fixture for legacy configuration compatibility; it is
not bundled as an alternative production entry point.

A configured connection is not proof that the client restarted, sent a request,
or successfully called an upstream. The UI says so explicitly. The adapters never
launch or restart user applications merely to verify configuration.

The provider list places Add provider in the upper-right page header. It switches
to a dedicated searchable vendor/relay page within Models / Providers, replacing
the list. Back restores the list's search and fold state and returns focus to
Add provider. Choosing a preset opens its editor; canceling returns to the
selection page, while successful saves or imports return to the provider list.
The provider page follows the reference implementation's compact rows, host/model summaries,
separate switched-off fold, unframed vendor tiles, and a centered provider dialog.
Both new and existing providers use the same framed editor.
The upper form follows Magpie's field order across API, Codex and subscription
providers. Model filtering and bulk selection sit above the chat chips; manual
IDs, discovery, testing and model preferences sit below them. Image-generation
models have a separate field and selection, unaffected by chat filtering or bulk
selection. Image input on a chat model does not move it into that section.
Explicit model kind and output modalities take precedence over recognized
image-generation model families. Saved media choices and the full editor catalog
remain intact, but image-generation rows are excluded from Agent chat catalogs
and chat-model tests, before applying vendor-list limits. The frontend and Rust
classification share synthetic fixtures on macOS and Windows.
New API providers show a single API-key input with Show/Hide, matching Magpie's
new-provider state. Saved providers expose their key-account list. The new form
omits primary/preferred-key actions and saved-key replacement instructions.
Custom Name, ID, model IDs and Base URL have reference placeholders; the URL
example follows the selected protocol. The storage hint identifies Vary AI's
local database rather than an unrelated Magpie file.
The extra Notes and Codex Agent rows are omitted. Existing API providers expose
an editable public ID, normalized with Magpie's lowercase ASCII slug rules. Saving
a rename atomically updates owned routing-group members, classifier targets and
auto-group exclusions. A private execution identity preserves published Agent
model aliases and active transport snapshots across the rename. Reusing a retired
public ID creates a distinct owner. Existing notes remain stored unchanged.
Advanced settings and the separate endpoint section are omitted from this form;
custom API providers retain the main Base URL and protocol controls. Preset
providers use their preset connection settings. New preset forms omit custom
name, icon and model controls unless another instance needs a name. Existing transport and
authentication settings are preserved when the upper form is saved.
Search includes names, safe endpoint hosts, and model IDs; matching switched-off
providers appear without changing the user's fold preference. Credential status
indicates whether a key is saved, without retrieving or displaying that key.
The dialog header and footer stay fixed while its fields scroll. The background
list remains in place and cannot be filtered or folded while editing.
Focus returns to the provider row or add sheet when editing ends. Selected model
chips can be removed without dropping metadata from the remaining models.
The catalog view retains deselected models and their metadata for reselection.
Protocol detection and selected-model tests require an explicit click; opening
the form never sends inference requests. Saved-key probes resolve the exact
stored revision privately, and changed draft endpoints require a newly entered
key. Showing a key reveals only newly entered text.
Duplicate stages a separate provider and uses a revision-checked private key
copy on Save. Cancelling creates no resource. Unsaved edits require confirmation
before opening a copy of the saved provider.
An existing provider's header switch applies immediately, retaining unsaved form
fields and advancing the draft's revision. A new provider stages its enabled
state until Save. Selected-model protocol tests are limited to 30 models and
run in batches of three.
The inline Names & levels list stages display names, offered reasoning levels
and image support alongside the provider draft. Save applies them to the shared
menu and the actual request capability fitting; Cancel discards them. Clearing
all reasoning levels suppresses the wire reasoning field, including in groups.
Restore default removes only these overrides, preserving vendor facts, exact
model IDs and capacity metadata. Overrides have a bounded validated schema;
unknown capabilities remain unknown rather than being inferred from a name.
Account catalog refresh keeps overrides only for models still visible in that
account. Display-name changes do not change opaque continuation identity;
reasoning/image policy changes still invalidate the affected destination.
Deletion requires confirmation and leaves the editor open on failure.
Deleting an imported provider records a durable exclusion: catalog refreshes,
proxy startup, source edits, and restoration of a backup made after deletion
preserve that deletion. The original configuration remains available as an import source.
Only an explicit import restores the deleted resource, retaining its identity
with a newer revision so stale edits and deletions still fail.
Preset identity and regional choice survive redacted saves and reopening the
editor. A saved preset retains its protocol-specific regional endpoints while
preserving an explicitly customized endpoint for its active protocol.
API keys and model selection are primary fields. Authentication overrides and
raw model metadata are not exposed in the upper form. First-save discovery
preserves vendor context metadata. Large catalogs require an explicit selection
of at most 256 models. Importing an existing configuration does not connect an
Agent. Provider enablement defaults to true for older records; disabling keeps
the identity and credential but withdraws its executable models.

Each Agent chooses independently from the shared model picker. A missing catalog
links directly to the provider-add flow. Routing groups open inline, start with
no members, and use a persistent multi-picker grouped by provider. Selected
members remain checked until the picker closes. Moving a member changes the
fallback order while preserving the previous default as a fallback. Group
publication, context settings, classification and diagnostics remain available
in folded sections. Switching editors or navigating away from unsaved changes
requires explicit discard. Saving is blocked while an operation is pending.

Connected tools expose their starting-model picker directly in the row. Selecting
a model updates the actual connection. Main workspace rows have no Details
button or expandable content. Long-conversation settings are always available
in Settings; compact tray rows retain their disclosure for quick controls.
Configuration drift with a receipt cannot reconnect through
that picker. Receiptless Codex settings can reconnect through it, with the backup
and restoration limits explained in the picker. Choosing a starting model while off connects directly; switching
off asks for confirmation before restoring the tool's owned configuration.
Pi's model entries preserve image support and reasoning choices instead of
declaring every shared model text-only and reasoning-disabled.

Supported preset protocols use their own endpoint rather than reusing the last
protocol's path. Paired Global/China sites retain the entered, unsaved key while
changing the endpoint, clear stale discovery and reset selected models. Protocol
changes clear stale discovery but preserve explicit model selections. These
controls also distinguish Z.ai and Zhipu pay-as-you-go and Coding Plan endpoints,
including the plan's own Responses URL, and persist the plan for later edits.
Changing the plan preserves a user-renamed provider rather than overwriting it.
The key is retained locally, not sent while choosing a region or plan. The
controls currently store one active protocol and endpoint, not the reference implementation's complete
independent multi-protocol resource schema or account/key-pool lifecycle.

The routing page follows the reference implementation's routing plugin layout: live source/gateway/
candidate stage, the selected request's ordered decision story, request and
account columns, day/session/metric filters, recorded-decision replay, and the
inline group list below. See [Routing observations](routing-observations.md) for
retention, privacy, import compatibility, and verification boundaries.

Only implemented adapters are offered as connectable. Additional tools may link
to their official installation instructions; that is not a claim of complete
reference feature or Agent coverage. JSON-only adapters reject unsupported JSONC,
JSON5, malformed, or externally changed configuration rather than rewriting it.
WorkBuddy's managed model array is owned conservatively: external edits require
recovery instead of automatic merging. Desktop's metadata has explicit profile
identities, allowing its adapter to merge only its managed entry on disconnect
without replacing other entries.

## Automatically discovered groups

Group discovery reads only explicitly registered global providers. It never imports
Agent configurations. Two distinct providers serving the same normalized model
identity produce an enabled, derived group; an explicit per-model `sameAs` override
can supply that identity without changing the wire model ID. Provider registration
order defines group/member order. Disabled providers remain in derived membership
and are marked off in executable snapshots.

The discovery preference defaults to enabled when absent; explicit off values are
retained. Saving a derived group makes it user-owned. Deletion stores a durable
hidden record with safe group name/ID metadata, and restoration removes that
record. Legacy boolean tombstones remain supported. Removed records stay visible
even when their provider models disappear.

Global refresh includes derived groups, not only persisted group rows. When
discovery is off, unlisted compatibility aliases reuse one existing direct model
snapshot and do not consume picker capacity. Shared-Agent and Codex projections
reseat selected automatic aliases to that exact direct model. Continuation state
is not transferred to a different upstream destination. This control-plane work
does not launch a listener, acquire an unowned client configuration, or introduce
request-time database transactions.

## Imported provider editing

Every provider row opens the shared provider dialog, including imported resources.
The production shell does not dispatch imported rows to the historical Agent
provider form. Import already creates an independent native resource; opening an
API connection resolves a redacted snapshot at the requested registry revision.
Opening and canceling do not change source files or credentials.

The API editor presents a key pool with masked credential labels, selection
checkboxes, copy/edit actions, per-key model scopes, live concurrency status,
unrestricted-spend status, inline enable/remove actions and an In use/First
marker. Disabled keys do not expose Make first. There is no separate API
allowance row in this form.
Per-key model scopes are optional lists in the private transport configuration.
An absent list serves every provider model; an explicit empty list serves none.
Magpie imports preserve `accountModels` by the source key fingerprint, or per-key
catalog membership when present. Model filtering applies to direct menus,
routing-group targets and classifiers. Reusable transport templates retain their
scope until model retargeting checks it, then discard that internal marker from
the executable snapshot. The provider-wide model choices are independent.
Concurrency and spend labels describe the current unrestricted engine; this
form does not add limit editors or claim that Magpie's advanced caps are imported.

Enabling, preference, replacement, removal and additions are provider draft edits;
cancel discards them, and saving applies them atomically with revision checks.
Disabling every key removes the provider from executable catalogs without
deleting its credentials. Preferred keys lead ordered execution; other group
strategies retain their existing scheduling rules.

A separate revision-checked summary command returns only masked labels and live
request counts. Counts are bounded, best-effort in-memory observations of Vary
requests, never activity in Magpie or another client. Each attempted key replaces
the previous attempt's observation, and request completion/cancellation releases
it. Observation failures never interrupt forwarding. Credential observation
fingerprints remain in memory and are excluded from persisted routing traces and
execution configuration, preserving existing continuation identities. An explicit copy action retrieves
only the selected secret and writes it directly to the clipboard; normal editor
and list responses remain redacted. Editing starts with an empty replacement
input beside the masked label in the selected row, with keyboard focus moved to
that input. Adding a key opens its input in the new row. Only one row is edited
at a time; switching rows retains draft values. Show/Hide applies only to the
newly entered value. Leaving it blank keeps the selected key. Opening the editor
never sends an inference probe.

Saving retains existing route references; editing the public ID migrates them
atomically as described above. The private
key stays in backend storage. Reusing it requires an unchanged trusted endpoint,
protocol and authentication mode; an imported protocol endpoint may be selected
when the retained key is unrestricted. Changing the destination requires an
explicitly entered replacement key, and retained private headers or backup keys
cannot silently move to another destination. Retired origin records are not
retained. Shared names, including account names, belong to the native resource
rather than following source-name changes. Reimport compares current endpoint,
credential and account identities, not historical ownership records.

Official Codex/OAuth imports now use a subscription editor rather than the
name-and-ID placeholder. Opening reads safe local account summaries and the
identity-scoped model cache; it does not renew tokens, query allowance or send an
inference request. Login, bounded Codex auth-JSON import, allowance refresh, model
discovery and model tests are separate explicit actions. Inference tests require
a completed Responses stream with the expected text, not merely HTTP success;
only the result and elapsed time return to the renderer.

Account selection/order, model mode, exact-model preferences and groups-only are
revisioned extension policy on the existing global resource. Saving does not
convert OAuth to an API key, copy credentials or overwrite the source provider.
Vendor and best-family modes publish at most 24 models; picked mode publishes
the exact selection. Usage-only and an empty account selection publish no routes.
Groups-only removes direct listings while permitting explicit group members.
Known per-account catalogs constrain that account's targets. Catalog discovery
is account-scoped; changing the first account never relabels the previous
account's discovered list. Explicitly typed model IDs remain possible when no
authoritative catalog is available.

Selected accounts expand into immutable targets of the same provider/model.
New requests retain the selected strategy order, moving known exhausted accounts
behind the remaining accounts without resetting rotation or weights. Explicit
credential rejection and transient failures can try another approved account before
any reply is delivered. A response or tool continuation retains its exact
answering account and never silently follows a changed default login. Official
subscription traffic retains its Responses-only, stream/store requirements.

Other custom transports retain their original authentication and connection
settings in the shared frame. Imported connections must be saved before they can
be duplicated as independent API resources. Editor failures expose only sanitized
codes; no source configuration, credential, response text or vendor error body
returns to the renderer.

This does not establish complete subscription parity with the reference. Separate image-generation model
selection, account caps/concurrency, reset-credit actions, per-account model
restrictions and the full advanced account controls remain unimplemented. Native
Codex keyring/ephemeral stores are not treated as readable file credentials.
Synthetic acceptance uses temporary stores and dynamic-port inference fixtures;
it does not sign in, consume a real subscription or restart an installed app.

### Managed subscription entries

The Add provider page separates subscription sign-ins from API-key vendors and
relays, following the reference application's category layout. ChatGPT / Codex,
GitHub Copilot and Grok are available. Copilot and Grok use the existing managed
device-login lifecycle; their native routing records store a provider kind, an
explicit account ID, selected models and the observed catalog. They never store
access or refresh tokens in the routing registry or expose tokens to the editor.

Each dispatch resolves and refreshes that same account through its existing
manager. Copilot also resolves the account's API endpoint and supplies its client
headers. Native and cross-protocol requests share the same credential boundary;
unresolved accounts fail before dispatch. Unbound automatic groups can advance
to another approved target; pinned continuations and manual selections retain
their destination. Account changes clear the draft model
catalog and selection, and changing the manager default does not change a saved
binding. Model discovery is an explicit account-scoped action in this editor.

Claude, Gemini CLI, Antigravity and the reference's separate ChatGPT API mode
remain outside this entry set: quota observation, CLI configuration and API-key
support do not by themselves provide a complete subscription forwarding lifecycle.
This change does not establish live vendor acceptance or subscription parity.

### Native projection and transport parity

A receipt reserves each allocated readable request ID for its original catalog
alias. Refresh and suspend/resume retain these reservations, including removed
entries, so a rename or duplicate-label deletion cannot redirect an old selector.
Each account contributes its own image, context and reasoning capabilities;
display catalog unions do not enlarge an account's executable capabilities.

Known output ceilings and complete input/output/cache price tables are carried
through the shared model metadata. Pi, OpenCode and WorkBuddy receive their native
output-limit fields. Unknown limits and incomplete prices remain unknown;
group output limits require known values for every executable member, and a
shared price table requires all members to agree.

OpenCode discovery and projection use the same JSONC-first path and preserve
comments. OpenClaw accepts scalar and object model selections, retaining native
fallbacks and extending restrictive allow policies. Claude Code uses the native
model picker and top-level model choice; receipt-owned cloud switches are
shadowed while an administrator's conflicting cloud policy is rejected.

Desktop carries missing local MCP server names and locale into its separate 3p
configuration. Existing 3p settings win, and native edits or deletions become user
ownership on refresh. Tool search is seeded once; client tool references survive
supported protocol conversion. Windows discovery includes classic directories
and both MSIX package families, and writes both directory sets. Actual Windows
builds and hosted tool compatibility still require separate acceptance.

Before any visible stream content, an explicit semantic failure can advance to
another approved candidate. A single candidate retains immediate response
headers. Partial content, pinned continuations and ambiguous network failures
never trigger replay, and HTTP success alone does not clear failure cooldown.
Unsupported source spending, concurrency, account-cap/weight and queue/RPM
controls make an imported resource unavailable in preview rather than disappearing
from an executable copy.

## Claude Desktop context presentation

Claude Desktop always uses Magpie's largest-window representation. Models with
known input capacity of at least 1,000,000 tokens advertise a single `[1m]`
entry, and managed native profiles set both `supports1m` and `prefer1m`.
The legacy provider discovery endpoint uses the same single long-ID representation.
Smaller and unknown capacities remain unchanged. Actual input limits are
retained, including capacities above 1M. Plain, long and historical aliases
remain valid for existing chats.

The Agent list retains the Claude Desktop connection switch, but has no separate
context-window switch. Opening or refreshing the list does not connect Desktop
automatically. Turning the connection switch on explicitly connects it; turning
it off requires confirmation before restoring the previous configuration. An
explicitly disabled connection stays off when the list is reopened. Recovery
conflicts remain available through the explicit recovery action. This does not
launch or restart the installed client. The same React connection flow and Rust
profile/discovery logic serve macOS and Windows.

API provider chips retain capacity metadata when sparse selected rows are merged
with the discovered catalog. Vendor and explicit selected capacities take
precedence. Missing values use cached public model facts and a reduced licensed
models.dev snapshot, without changing saved model IDs or context overrides.
Following Magpie, only capacities of at least 1M receive a tag, integral millions
use `1M`/`2M`, and other values use one decimal, for example `1.0M` for 1,048,576.
Names that already include a token such as `1M` do not receive a duplicate tag.
