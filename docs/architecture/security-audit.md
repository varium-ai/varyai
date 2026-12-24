# DLP architecture and safety boundaries

The DLP engine inspects supported outbound text extracted from requests handled by enabled local routing. It is not a disk scanner or a guarantee that all client traffic or every JSON field is inspected.

## Processing

1. Extract the supported text fields without changing unrelated protocol values.
2. Use a multi-pattern prefilter to select applicable built-in expressions, PII checks and configured custom rules.
3. Apply the runtime rule settings. Risk levels classify findings; they do not independently decide the action.
4. When redaction is required, update only selected text values in a copy and inspect the result again. Return a protocol-shaped error if safe redaction cannot be established.
5. Queue audit work for bounded asynchronous persistence rather than writing to SQLite in the forwarding hot path.

The RFC1918 built-in uses its regular expression only to locate candidates.
Each candidate must parse as a valid IPv4 address in `10.0.0.0/8`,
`172.16.0.0/12` or `192.168.0.0/16`. Invalid octets, noncanonical leading-zero
spellings and four-octet substrings of longer dotted numeric tokens do not yield
this finding. The sandbox, legacy inspection/redaction and reversible request
planning use the same validator. Rule identity, action overrides and masking
stay unchanged; rejecting an invalid candidate never rewrites its text.

## Native request audit isolation

Native Chat, Anthropic Messages and Gemini admission and attempt preparation use
supported conversation fields for sanitized request-action summaries. They do
not use Codex input/prompt carrier planning to collect native audit evidence.
Audit-only extraction/planning failures yield an unavailable summary and never
granted forwarding or restoration authority. Core preparation still independently
enforces explicit blocks, immutable content, mandatory redaction, reference
ownership and final actual-send validation. An empty audit summary does not mean
inspection or response restoration succeeded.

## Codex history provenance

Immutable Codex input is classified as `FreshReadable`, `ExplicitDependency`, or `UnknownPassthrough` before recovery obligations are selected. Fully recognized, unchanged readable tool history can use per-call completion checks, including when `previous_response_id` is present. The cursor itself is still strictly resumed under the same binding and policy; selection never grants authority to unrecorded calls. Authorized references, non-null encrypted context, and cache/history enrichment disable per-call selection and keep all extracted recovery obligations strict. Live recorded calls and plaintext call reasoning attached to otherwise unknown history retain strict resume and completion-witness requirements. Authorized references in unsupported or immutable carriers, capacity exhaustion, internal failures, and explicit `Block` decisions are not downgraded.

`UnknownPassthrough` covers unrecognized media, fields, item shapes, and unprovable call/output pairing. It forwards the request without granting session, cursor, cached-history, restoration, or tool-execution authority, and it does not fabricate completion evidence. Chat cache enrichment is skipped for this classification. Supported text is still inspected and existing redaction or blocking rules still apply, but unknown fields and media are not guaranteed to be inspected or redacted.

### Missing memory-only completion context

Completion records and their restoration authority are memory-only. At the HTTP recovery boundary, `ContextUnavailable` from completed-context resume or output-call-ID verification degrades to forwarding without that recovery authority instead of rejecting the conversation. This does not relax the lower-level tokenization, cursor, binding, or completion-proof checks, and it never synthesizes a completion record. Unknown historical placeholders remain literal unless an independent exact completed mapping authorizes them; guarded cached tool history is discarded when no current restoration lease exists.

This degradation is limited to missing recovery context. Supported ordinary text, including text in tool results, still undergoes DLP inspection. Images remain opaque and are not decoded for scanning. Capacity, encoding, and necessary-redaction failures still fail closed; an explicit `Block` remains the only security rule that blocks ordinary conversation. Real upstream network, authentication, and HTTP failures retain their existing behavior.

Non-blocking internal processing failures use HTTP 500 with `server_error` / `proxy_processing_failed` and the fixed message `The local proxy could not process the request. Please retry.` Local Codex SSE failures retain the `response.failed` envelope with the same generic projection and neutral `resp_proxy_failed` ID. Explicit policy blocks retain HTTP 400, `dlp_blocked`, and `Request blocked by local security policy.` Internal codes, checkpoints, stages, and reasons are diagnostic-only and are not projected to the Agent.

A native Responses failure inside a successful HTTP stream ends restoration immediately. Only scalar error fields or an incomplete reason pass through the upstream error safety checks. The proxy shares the charged source tree and indexes conversation text only if an error occurs. Fixed protocol codes remain available when the same words occur in the request. The client receives a neutral response ID. The gateway discards buffered tool calls and withholds completion authority. Diagnostics contain only fixed categories and the safety check outcome.

The group observer classifies terminal errors from structured fields. Only the local verifier can mark a restoration failure using a private signal scoped to the current attempt. This prevents a provider from claiming a local failure by returning a matching error code. On stream completion or client disconnect after a failure event, the usage queue stores a fixed category and initial HTTP status alongside the effective failure status and any observed token counts. The category excludes free-form error messages, request data and tool arguments.

## Readable Chat reasoning delivery

Chat response `reasoning` and `reasoning_content` string fields use the same exact authorized-reference restoration policy as visible output. This applies to complete JSON and choice-local SSE streams, including markers split across deltas. Restore before publishing the exact delivered assistant snapshot so a CLI does not persist local tokens in readable reasoning and replay them into later tool turns. Original upstream completion evidence, final serialization, native delivery publication and provider/session binding gates remain required.

Unknown references stay literal and confer no authority. Opaque structured reasoning is not edited, and signed/immutable Anthropic or Gemini reasoning retains its separate handling. This change does not claim that all reasoning formats are editable, nor that old literal placeholders can acquire authority by appearance. Existing literal-collision masking remains a protective fallback for an already contaminated transcript or missing proof, rather than the normal continuation path.

## Request-literal aliases during redaction

A well-formed historical placeholder is ordinary text unless the current lease independently authorizes it. If preparing current plaintext would issue the same exact reference as an unknown literal already present in the request, the token store returns `LiteralCollision` before publishing any mapping or authority. This is distinct from a truncated digest mapping to different plaintext; all plaintext/digest pairs are checked before reporting a literal alias so one cannot hide the other.

Only the shared logical-field transaction handles this alias by rebuilding the request with every current `Restore` span changed to irreversible `Redact`. It preserves the historical literal, re-runs overlap and historical-policy checks, and runs the original final serialization and residual-text validator. The retry issues no new restoration tokens. Existing independently authorized dependencies remain subject to policy-conflict checks. Explicit blocks, signed/immutable fields, budgets, genuine digest collisions and failed final validation remain refusals. Successful fallback therefore sends masks rather than sensitive plaintext, and the affected values are not automatically restored in the response.

Fixed diagnostic categories distinguish `stored_plaintext_mismatch`, `staged_plaintext_mismatch` and `request_literal_alias`; the fallback logs `irreversible_mask_retry`. These records contain no plaintext, placeholder, digest or session identity. Routed genuine collisions now return HTTP 400 with `dlp_token_collision` and localized advice instead of the temporary-service HTTP 503. Existing generic direct-route client error projections are retained.

## Direct native routes

The unified native restoration path handles only these direct native routes: Codex `/chat/completions` as `openai_chat`, Claude and Claude Desktop `/v1/messages` as `anthropic`, and Gemini `:generateContent` or `:streamGenerateContent?alt=sse` as `gemini_native`. Routes outside it keep whatever behavior they already had. In particular, the existing Codex Responses facade and gateway Responses recovery continue to restore their own supported text; neither they nor any other route gain authority from this path.

Identity is taken only from the client's own session signal: Codex session headers or body fields, Anthropic session headers or `metadata` session values, and the Gemini `x-session-id` header. A missing or invalid identity still restores the current request, but grants no historical privilege. Gemini framing comes from the method, path and query only; `body.stream` is never a Gemini streaming signal.

Signed reasoning units are immutable. Anthropic `thinking` signatures and `redacted_thinking` blocks, and Gemini Parts carrying `thoughtSignature` or `thought_signature`, are replayed unchanged or the request is refused; they are never edited to satisfy a redaction or placeholder. Vendor history normalization for MiMo/DeepSeek is therefore refused for native Anthropic requests that carry such units.

Gemini supports only `POST` generation RPCs: `:generateContent` with an absent or `json` `alt`, and `:streamGenerateContent` with exactly one `alt=sse`. Media Parts, `countTokens`, model listing, duplicated or bare `alt` keys and other framings are not restored. When a rule would require restoration, such a request is refused instead of being forwarded unredacted.

Failures are fixed and sanitized. Internal codes, checkpoints, stage labels, matched values and credentials never reach the client.

- **Degraded, not failed.** A Gemini answer that contains no restoration placeholder cannot need restoration. Shapes the strict checker does not model (an unsupported terminal reason such as `MAX_TOKENS`, media Parts, or an upstream safety block) are returned to the caller verbatim instead of being replaced by a proxy error. Nothing is published for them, so no completion authority is created. Restoration is likewise never a gate on an answer that carries no local placeholder: forwarding that body delivers exactly what restoration would have delivered, so the redacted upstream bytes are used unchanged.
- **Actionable refusal.** Refusals whose cause is provable report it instead of a generic failure.
  - Request side, nothing was sent: HTTP 400 with `invalid_request_error` and `dlp_restore_unsupported`, for a direct native route or framing reversible DLP cannot restore, and for signed or otherwise immutable content that a mandatory edit would have to change. This covers both mandatory rules and authorized references landing on a signed carrier.
  - Response side, the upstream already answered but its answer cannot be delivered: HTTP 502 for the native Anthropic and Gemini routes with `server_error` / `proxy_processing_failed` and the fixed processing message. This covers an answer that never verified, one that carries local placeholders that could not be restored safely, and a real local resource limit.
  - These messages never name a cause. A restoration limitation is not a DLP-module fault, and a placeholder that could not be restored is not a caller mistake, so the projection stays generic and the failing stage appears only in sanitized diagnostics. No message includes a rule name, matched value, credential or internal label.

- **Failure framing.** Nothing is yielded before these failures, so a native Anthropic stream ends with one fixed `event: error` frame and a native Gemini stream ends with one fixed `data: {"error":...}` frame instead of a silently broken stream. Chat keeps its accepted transport-error delivery. Unclassified local failures outside the response path keep HTTP 500 with `server_error` / `proxy_processing_failed` and the fixed message `The local proxy could not process the request. Please retry.` Explicit `Block` keeps HTTP 400 with `dlp_blocked`.

These statements describe the tested local contract. They are not a claim of provider compatibility, live-service behavior, installer acceptance or release readiness.

## Authenticated shared model routes

Codex carrier preflight counts the complete request, including tool schemas, against its structural limits. Original and rewritten JSON snapshots each reserve their allocation estimate from the shared payload budget.

Authenticated shared connections and routing groups reuse the established restoration owners for native Chat, Anthropic Messages and Gemini generation requests when the upstream uses the same protocol. Responses requests from shared Agents reuse the existing Responses owner, including its supported Chat/Anthropic conversion facades. The original supported request text reaches actual-attempt preparation; a separately redacted canonical projection is used only for route classification. Same-protocol shared requests also pass actual-send preparation. JSON and SSE responses reuse bound completion verification and client restoration.

Native Chat error-detail preparation is optional. Large tool catalogs can exceed the bounded private-pattern collection used to sanitize a possible upstream error. That failure must not prevent an otherwise valid request from being sent. If no error-detail context is available, native SSE errors retain the existing fixed failure delivery and never release upstream error text or completion authority. Upstream HTTP errors retain their status with a fixed safe body when sanitization is unavailable. Request redaction, credential capture, attempt binding and successful-response restoration remain mandatory.

Official Codex requests through the native gateway use the existing Responses restoration owner, including auxiliary requests that select an official model independently of the chat model. The owner binds the actual upstream URL and account credentials, prepares the outbound body, sanitizes upstream failures, and verifies completion before publishing restoration context. Redirects cannot inherit that authority. Requests without active restoration retain the native byte-preserving relay.

On a successful protected official Responses request with `stream: true`,
VaryAI treats a missing response media type as SSE and verifies the original
frames. The response guard and final wrapper use the same case-insensitive
SSE media-type check. A declared JSON response still requires a valid completed
JSON object. Fixed log reasons distinguish JSON parsing, event framing, the
completed response envelope, and supported output items. Those reasons are
local diagnostics. Codex continues to receive the generic processing error.

Prepared Responses-to-Chat conversion retains the ordinary bridge's Grok tool-schema compatibility before final outbound validation. Local schema references are expanded by the same bounded normalizer; enabling reversible redaction must not send a different, incompatible tool schema to the same upstream.

Native shared requests have a separate `Shared` ingress namespace in both token identity and delivered-evidence authentication. Shared Responses use a separate per-Agent namespace. Equal session identifiers cannot reuse direct or other-Agent recovery records. The ordinary direct/gateway admission functions retain their existing route checks; client headers cannot grant shared authority.

Gemini framing is selected by the generation endpoint and query. The selected upstream model replaces the catalog alias in the URL, and internal group model metadata is removed from the Gemini body. Existing generation parameters remain unchanged.

External group requests, specialized account transports, native official targets, Responses namespace flattening and other unsupported protocol conversions do not gain restoration authority. Managed ChatGPT seats and specialized subscription targets apply one-way masking on each routed attempt. The proxy checks the client protocol and the outgoing protocol, including enriched history and repaired WorkBuddy requests. A reply may contain `[REDACTED]`. A request that depends on an existing restoration reference or requires an edit to signed content still fails before dispatch. Other unsupported restoration routes retain their existing refusal. Explicit policy blocks and safe-redaction failures retain their enforcement. Doubao Work's audit-only connection is not a shared model restoration route.

Request notifications report current-turn findings only. Historical supported text remains subject to inspection, redaction and blocking even when repeated historical findings are omitted from audit notifications. This also applies to refused requests and decoded carriers. Failures while building optional audit summaries do not interrupt forwarding.

OpenClaw 2026.12.4 can append a separate user-role runtime-context message after the authored input. Its complete native header/footer keeps the preceding authored input within the current-turn audit boundary; the context itself remains inspectable. Native history correlation removes the wire timestamp and a complete, ordered runtime suffix only for fingerprint comparison, so the request can match the original JSONL or SQLite user message. This does not rewrite the request, native transcript or response. Incomplete envelopes and suffixes remain ordinary text. Notifications and card counts require committed audits; older findings omitted before this repair are not reconstructed from conversation content.

The local HTTP matrix exercises 18 shared connection identities across four native protocols, JSON/SSE and sensitive-first-turn/safe-follow-up cases. Codex's existing shared Responses conversion tests remain separate. These use synthetic upstreams and do not establish acceptance by installed Agent clients or remote providers.

## Prepared-request target boundary

A prepared DLP attempt is bound to its final upstream target and sending authority, even when it has no active token mappings. The reqwest path disables automatic redirects for these attempts. Both reqwest and Hyper reject upstream 3xx responses with a fixed status-only DLP error before parsing the response body; neither follows `Location` with the original request body or inherited history permission. Configure the final upstream endpoint directly. Requests without a prepared DLP attempt retain the existing redirect behavior.

This boundary does not establish complete implementation acceptance. See the [history provenance execution specification](../design/security-dlp-history-provenance-spec.md) for the full contract and required verification.

## Current actions

The base credential/PII rules, including private-key material, default to redaction; private RFC1918 IPs default to audit-only. Optional catalog rules default to allow. The persistence boundary normalizes saved/imported `block` settings to `redact`; historical audit events retain their original action. The engine still has protective error paths when redaction fails.

New custom rules in Security Center default to **No Action** (`allow`). Each new draft starts with this selection, including after cancelling another draft. Editing an existing rule retains its saved action under the existing legacy-block normalization.

The generic `sk-` notice supports audit, allow, redaction and local restoration,
matching the other key rules. Its default remains allow. Redaction replaces
matching text with an irreversible placeholder; local restoration uses the same
captured-policy admission, token authority and supported-route checks as other
restoration rules. Explicit action changes invalidate the previous restoration
policy generation. Its prefix pattern remains broad and does not attribute a key
to a particular provider.

Confirm behavior in `builtin_rules.rs`, `runtime.rs`, and the security DAO before changing settings or documentation.

## DLP rule sandbox

The Security Center runs the manual sandbox against the text submitted with
**Run Test**. Editing the input clears the previous verdict and any masked
matches. If a test was run, the sandbox prompts the user to run it again once
there is text to check. A response from an earlier edit cannot populate the
current result, even if the user restores the earlier text. This state is
shared by the macOS and Windows renderers and has no Agent or protocol input.

## Unified security events

The Security Center reads DLP audit rows and tool-risk observations from the Vary extension database through `get_security_events`, `get_security_events_summary`, and `clear_security_events`. These bounded, filtered read/clear operations run in a blocking worker, not in the request-forwarding path. The default security-events view combines DLP rows with risky tool observations; the tool-calls view also includes unchecked, uncertain, low-risk, and historical observations. Prefixed keys distinguish the sources. The existing DLP and tool-risk APIs remain available.

Filtering and clearing share validated predicates. Clearing event rows does not remove policies, rules, or settings; database failures return fixed codes rather than stored content or query details. Tool summaries retain the existing read-time privacy projection, including for imported rows. Event results describe observations and DLP actions, not enforcement of tool execution. The queries cannot guarantee every observation was recorded.

## Privacy and persistence

Client errors and notifications must not contain matched sensitive plaintext. Stored audit summaries are masked; masking is not a proof of complete anonymity. Event aggregation and asynchronous notifications do not establish that every attempted event was persisted or displayed.

The Chat-to-Responses streaming converter's dropped-tool warning records only structural facts (index, empty-ID status, argument byte count, finish-reason presence and tool count). It does not log upstream model names, finish-reason strings or tool arguments. Final response rejection cannot undo an earlier diagnostic disclosure, so this restriction applies before completion validation and with or without active restoration mappings.

The detector itself executes locally. That statement does not describe the whole application's network behavior: see the [statistics and update review](../data-and-network.md). No performance benchmark is asserted here.

Large-payload regression tests verify clean-text passthrough and detection/redaction of trailing credentials. They do not assert wall-clock thresholds, which vary with shared CI runner load; performance measurement requires a separate controlled benchmark.

## Implementation references

- [Rules](../../src-tauri/crates/varyai-dlp-core/src/builtin_rules.rs)
- [Extraction](../../src-tauri/crates/varyai-dlp-core/src/extractor.rs)
- [Engine and redaction](../../src-tauri/src/proxy/security/engine.rs)
- [Runtime policy](../../src-tauri/src/proxy/security/runtime.rs)
- [Audit worker](../../src-tauri/src/proxy/security/audit_logger.rs)
- [Persistence normalization](../../src-tauri/src/database/dao/security.rs)
- [History classification](../../src-tauri/src/proxy/security/request_preparation.rs)
- [HTTP recovery admission](../../src-tauri/src/proxy/security/http_restoration.rs)
- [Regression tests](../../src-tauri/src/proxy/security/tests.rs)

Pattern literals, private-IP examples and synthetic credentials in tests are intentional detector fixtures. They must not be replaced with live credentials or removed merely because a secret scanner flags their shape. Existing third-party notices remain applicable.

## Local processing resources

Production reversible DLP no longer imposes fixed conversation, mapping, reference, text-site, tool-count, response-frame, entity-byte, history-record or comparison-work quotas. These quotas could reject a small new prompt because the client resubmits historical messages and tool catalogs, or because retained security state had reached a separate limit. There is no automatic quota adjustment. The ordinary allocator and checked integer/address-space arithmetic remain authoritative. JSON structural recursion guards, protocol shape validation, exact session/provider/policy binding, completion evidence and secret-safe errors remain in force. A resource error never bypasses required redaction or releases unverified output. Explicit reduced budgets in synthetic tests continue to exercise reservation rollback and ownership cleanup.
