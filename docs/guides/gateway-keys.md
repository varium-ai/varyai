# Gateway keys, agent policies and usage

Open **Settings → Routing → Local routing → Gateway keys**. The four tabs separate key management, local agent bindings, usage and connection examples. The service activity cards below this panel describe all local routes, not an individual key's token usage.

## Create and manage a key

The Keys tab lists existing keys. Select **Create key** to open its form. Give the credential a name such as “Desktop testing” or “Project A”. This is a label, not an agent or a running model.

New keys explicitly allow all models by default. To restrict a key, turn that option off and choose models from **Models / Providers** or groups published from **Plans / Routing**. A shared provider model appears once for its provider, and selecting it saves the same route ID used by managed Agent connections. Providers that serve the same model have distinct route IDs. Choose the Agents that use the key separately under **Local agents**.

A restricted policy needs at least one model. Pick models from the catalog and review their names under **Allowed models**. Use the remove button next to a name to clear its selection. The policy saves each exact route ID and checks it before upstream provider mapping. A previously saved ID that is missing from the catalog appears as **Model missing from the catalog**. Hover over the entry to see its ID. It stays in the policy until you remove it. To authorize a shared model for an older key, select the shared provider model explicitly. Legacy Desktop routes continue to use their Claude-safe client route IDs.

Set an optional token budget and reset period. An empty budget is unlimited; zero blocks immediately. The generated secret can be copied, hidden and revealed again with **View secret** on its key card, including after restarting VaryAI. Lists do not return secrets; revealing one is a separate local action. Only its SHA-256 hash is stored in `varyai-ext.db`. New secrets have a separate device-local copy in the application configuration directory's `gateway-secrets/` folder, written atomically with Unix permissions `0600`. This is a private local file, not encryption or an OS keychain. Database exports, database backups and cloud database sync do not include this folder. Keep it private if backing up the entire configuration directory. Older hash-only keys and keys restored on a device without the local copy cannot be revealed; the UI explains this without changing existing bindings or usage. Create another key when an external client needs a lost secret.

Editing a policy does not replace its credential or clear consumption. Revocation permanently blocks that credential, including agents still bound to it, and prevents revealing its saved secret. Unbind the agent or select another key to restore its routed access. Already admitted requests can finish. Deleting an eligible key also removes its device-local secret copy.

Each key card shows its allowlist, usage in the current period, remaining tokens, reset time, bound agents and availability. **View usage** opens the filtered Usage tab.

In the Agents tab, each bound Agent reports its own route readiness. A failed status check displays an unavailable status on that Agent's row. Both TRAE editions can have a live route while their native chat window applies the starting model.

To permanently remove a key, revoke it first and remove all of its bindings in **Local agents**. Its card then offers **Delete**. The confirmation identifies the key and explains that deletion permanently removes the credential, period counters and all per-model usage records. Other keys are unaffected. Bound keys cannot be deleted, so removing a credential cannot silently remove an agent's policy. Usage arriving from an already admitted request after deletion does not recreate its history.

## Bind a local agent

In **Local agents**, choose a key for the agent. Agents sharing a key share its budget. Client credentials and provider settings remain unchanged: the gateway identifies managed requests by their existing route and applies the binding before forwarding. The secret is needed only by external clients, not by this local binding.

Enable the agent's local route below the key panel and restart the client when its integration requires it. **Start local gateway** starts the listener without rewriting every agent's configuration. The panel distinguishes binding from route activation. Direct traffic bypassing VaryAI is outside the policy. Claude Desktop needs its own routing switch enabled and a provider with configured models; starting the shared listener alone does not connect Desktop. Disabling Desktop routing also rejects requests from cached Desktop gateway connections while other agents can keep using the listener.

| Agent                          | Coverage                                                                                                                                                                  |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Claude Code                    | Routed Messages requests                                                                                                                                                  |
| Claude Desktop                 | Dedicated Desktop Messages route; existing Desktop authentication remains required                                                                                        |
| Codex                          | Routed Chat, Responses and compact requests, including unified model-menu and temporary group Responses routes                                                            |
| Gemini CLI                     | Routed generateContent and streamGenerateContent requests; model ID comes from the URL                                                                                    |
| Grok Build                     | Dedicated Responses and compact routes                                                                                                                                    |
| Pi                             | Provider-scoped Chat, Responses, Messages and Gemini routes                                                                                                               |
| WorkBuddy                      | Routed official/custom Chat requests                                                                                                                                      |
| Qoder                          | Routed custom models and the intercepted official model endpoint                                                                                                          |
| Doubao Work, Kimi, Qwen, ZCode | Existing native custom-provider routes                                                                                                                                    |
| TRAE                           | Custom-provider routes; official traffic observed only through the audit bridge cannot be blocked                                                                         |
| OpenCode, OpenClaw, Hermes     | Current provider configuration is direct. No automatic binding; the UI states this explicitly. A manually configured supported external gateway connection can use a key. |

Budget policies do not turn an observational audit bridge into a forwarding gateway. Non-chat image/search operations on a bound Codex route are refused as `gateway_operation_not_supported` rather than escaping the policy without accounting. Model-list and token-count probes do not consume the generation budget.

For both bound local Agents and external `/gateway` requests, permissions apply to exact `(provider, model)` pairs.
Selecting a model in **Allowed models** authorizes direct use and use through
any published routing group that contains it. Selecting a published routing group
authorizes its currently available member models, including direct use and use
through any other published routing group that shares them. A group's
membership changes take effect when its published catalog updates. Initial
attempts, fallbacks and classifiers use only authorized `(provider, model)` pairs.
An upstream account's HTTP 402 lets a routing group try its next eligible,
authorized member. When using a model allowlist, include each fallback model
the key should be able to reach. A gateway key's own exhausted token budget
applies to the entire request and returns `gateway_budget_exhausted` before any
upstream attempt.

Codex group and direct model-menu requests use their published alias as the policy's request model ID. Their usage records retain that alias and the exact selected upstream model separately. Temporary Codex sessions use the same binding, which authorizes targets from the published catalog or explicit model selections. Temporary drafts cannot add targets to a key's permissions.

## External client connection

The **Connect** tab generates a request example using the chosen key's model policy and selected client protocol. Direct shared provider routes are for managed local Agents and are skipped when selecting an example model. Replace `YOUR_GATEWAY_KEY` with the saved secret and `MODEL_ID` with a permitted request model. It does not change a provider or agent configuration.

The default local origin is `http://127.0.0.1:15722` (use the configured port). First add a global provider in **Models / Providers**, or manually import a supported existing Agent configuration. Saved Agent configurations are never imported automatically. In **Plans / Routing**, you can optionally create a group using these global providers, enable **Publish to gateway** on the group and save it. An authenticated `GET /gateway/v1/models` or `GET /gateway/v1beta/models` returns the executable published routing group aliases and listed direct provider models (`vary-provider/...`) permitted by that key's expanded `(provider, model)` policy (or all of them when **Allow all models** is enabled), without charging a generation. Unpublished routing groups and unlisted/groups-only/usage-only models remain excluded. This catalog is independent of Codex's routing switch.

Use that group alias with any supported POST protocol. VaryAI selects the concrete upstream first, then preserves native wire semantics or validates an explicit conversion. Non-group request models retain the existing provider namespaces shown below. Other agents must be configured manually with this authenticated gateway base URL and key; saving a provider or group never rewrites every agent's configuration.

Supported POST endpoints:

| Endpoint                                                       | Provider namespace |
| -------------------------------------------------------------- | ------------------ |
| `/gateway/v1/messages`                                         | Claude             |
| `/gateway/v1/chat/completions`                                 | Codex              |
| `/gateway/v1/responses`                                        | Codex              |
| `/gateway/v1beta/models/<model>:generateContent`               | Gemini             |
| `/gateway/v1beta/models/<model>:streamGenerateContent?alt=sse` | Gemini             |

Use `Authorization: Bearer <key>`, `x-api-key: <key>` or `x-goog-api-key: <key>`. Gateway authentication headers are removed before existing provider routing supplies upstream credentials. No supplier credential is needed in the script. This namespace always requires a gateway key. Existing local client routes retain their native authentication behavior and are limited only when bound to a policy. The listener stays loopback-only.

## Usage and budget semantics

The **Usage** tab filters by key and shows up to 200 recent aggregate rows by key, admission period, agent, client request model and forwarded model: completed request count, reported tokens, requests without usable usage, and last observation time. For a Desktop mapping such as `claude-sonnet-fixture → synthetic-upstream`, the forwarded model is `synthetic-upstream`; the client request model remains the ID checked by the allowlist. Forwarding records the resolved outbound model after mapping and successful provider selection, independently of a supplier's echoed model name. Changing a mapping later creates a separate aggregate rather than relabeling past usage.

The client request model shows its catalog name when one is available. Hover over the name to see the exact request ID. The forwarded model shows the value recorded for the request.

Updates poll every five seconds. Missing usage is visible but cannot be charged an accurate token amount. Older totals and detail rows remain intact after migration. Records that did not capture a forwarded model display **Not recorded**; the current configuration is never used to guess a historical model. Only identities, model IDs, counters and timestamps are persisted, not prompts, responses or secrets.

Budgets count input + output + cache creation tokens, plus cache read tokens only when input excludes them (Anthropic Messages). OpenAI prompt/input counts already include cache reads. Reasoning tokens included in output are not added twice. Counters work independently of ordinary proxy logging.

Daily periods reset at 00:00 UTC. Monthly periods reset at 00:00 UTC on the first calendar day. Never-reset counters have no expiry. UI timestamps use the local display timezone. Usage belongs to the period in which a request was admitted. Changing only a limit preserves consumption; changing its period selects that period's counter.

This remains a completed-usage admission limit, not prepaid reservation or a hard cap during generation. In-flight requests, long responses and asynchronous persistence can exceed the budget. Subsequent requests are refused after completed consumption is persisted at or above the limit. Streaming bytes pass through without waiting for accounting. Disconnects queue usage already observed. Responses or SSE lines beyond the observer's 1 MiB bound may be unmetered. Process exit or persistence failure can lose pending observations; accounting failure does not interrupt forwarding. These local token observations are not supplier invoices or monetary spending guarantees.

## Errors

- `401 invalid_gateway_key`: invalid/revoked external credential, or a revoked key still bound to an agent.
- `403 model_not_allowed`: the request model is outside the key's allowlist.
- `403 gateway_operation_not_supported`: the bound policy cannot account for this operation.
- `402 gateway_budget_exhausted`: completed usage reached the limit. `error.resets_at` is a Unix timestamp or null for a never-reset budget.
- `503 gateway_policy_unavailable`: the policy store cannot be read; nothing is forwarded.

Errors contain no credential, request content or supplier configuration.
