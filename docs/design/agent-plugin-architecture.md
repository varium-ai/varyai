# Agent Plugin Architecture (Design Specification)

> **Status:** Proposal / RFC (not implemented). This document describes a target refactoring architecture for Agent integration in Vary AI and does not represent current runtime behavior.

## 1. Problem Statement

Vary AI currently supports 22+ managed, history-only, and legacy Agent identities across macOS and Windows. The current implementation is organized **horizontally by feature** rather than **vertically by Agent**, causing high integration friction and wide blast radius when modifying any single Agent.

### Concrete Symptoms in Current Source

1. **Wide change footprint per Agent**
   - Adding a relatively lightweight Agent (such as `bosagent` or `t3code`) touches **50–63 files** across `varyai-backend`, `varyai-proxy-core`, `varyai-dlp-core`, `varyai-tool-risk-core`, `varyai-session-history`, `src-tauri/src/commands/`, and `src/`.
2. **Monolithic central dispatch files**
   - Shared orchestration files accumulate `match app` / `if app == ...` branches for every Agent:
     - `src-tauri/crates/varyai-backend/src/services/proxy.rs` (~17.2k lines)
     - `src-tauri/crates/varyai-backend/src/services/provider/mod.rs` (~7.8k lines) and `live.rs` (~3.8k lines)
     - `src-tauri/crates/varyai-backend/src/services/skill.rs` (~4.5k lines)
     - `src-tauri/crates/varyai-backend/src/services/agent_connections.rs` (~3.2k lines)
     - `src/components/agents/AgentConnectionsPage.tsx` (~2.4k lines)
     - `src-tauri/src/commands/agent_connections.rs` (~2.0k lines)
   - Fixing a single Agent frequently requires editing shared orchestration modules, creating regression risk for unrelated Agents.
3. **Fragmented identity and capability registries**
   - At least six separate Agent inventories exist and drift independently:
     - `varyai_backend::app_config::AppType` (includes `Glm`, omits `Omp`, names Grok Build `GrokBuild`)
     - `varyai_backend::session_manager::access::Agent` (omits `Glm`, includes `Omp`, serializes `Grok` as `"grok"` while `gateway_id()` returns `"grokbuild"`)
     - String slice allowlists in `services/agent_connections::APPS`, `services/agent_clients::APPS`, `varyai-tool-risk-core`, and `varyai-ops`
     - Fixed-field structs with one `bool` field per Agent in `varyai-proxy-core/src/types.rs` and frontend `VisibleApps`
     - Eight manually mirrored capability arrays in `src/config/appConfig.tsx` (`APP_IDS`, `MANAGED_APP_IDS`, `PROXY_APP_IDS`, `TAKEOVER_APP_IDS`, `ROUTING_APP_IDS`, `ADDITIVE_APP_IDS`, `MCP_APP_IDS`, `SKILLS_APP_IDS`)
4. **Top-level special-case leakage**
   - Command entry points such as `commands/agent_connections.rs` branch directly on `"codex"`, `"doubaowork"`, `"glm"`, and TRAE `Edition::parse`, bypassing uniform dispatch.

---

## 2. Design Goals and Invariants

### Goals

- **Vertical isolation:** Modifying one Agent touches only that Agent's module (or family module) and cannot silently alter other Agents.
- **Single source of truth:** Identity, aliases, lifecycle state, cross-platform metadata, and capability flags are declared once and pushed to both backend engines and the frontend.
- **Composable reuse without shared branching:** Common CLI/file-based Agents assemble behavior from reusable building blocks; complex Agents implement custom adapters without polluting shared code.
- **Automated conformance:** Adding or updating an Agent is verified by a parameterized conformance test suite over the registry rather than relying solely on manual checklist audits.

### Non-Negotiable Invariants

All plugin abstractions must preserve the repository invariants:

- **Proxy hot-path safety:** Zero `unwrap()` or `expect()` on the proxy forwarding path; zero database locks, filesystem locks, or blocking work during request forwarding. Hot-path per-Agent hooks must use static, lock-free tables or pure functions.
- **Failure isolation:** Auxiliary usage accounting, audit logging, latency checks, and tool observations must never interrupt normal forwarding when their own work fails, while preserving intentional security decisions and safe-redaction failures.
- **Protocol and payload fidelity:** Preserve model parameters, headers, protocol keys, and response semantics unless an explicit protocol conversion applies.
- **Privacy and redaction:** Never echo credentials, matched sensitive plaintext, private configuration, or raw tool inputs in errors, logs, diagnostics, or tests.
- **Database lock discipline:** Shared SQLite lock first, extension SQLite lock second; audit/usage persistence runs only through asynchronous queues.
- **Cross-platform parity:** macOS and Windows behavior (plus Windows-to-WSL2 where applicable) must be modeled explicitly in the same plugin contract.
- **Backward compatibility:** Preserve existing `cc-switch` storage/crate compatibility, serialized config/DB formats, legacy IDs (`glm`, `omp`), historical aliases (`grok`, `claude_desktop`, `qoder-cn`), and legacy visibility-only trash receipts.

---

## 3. Target Architecture: Dependency Inversion & Crate Topology

Vary AI should use **compile-time static Rust plugin registration** rather than runtime dynamic libraries (`.so`/`.dylib`/WASM). Static registration preserves full Rust type safety, cross-platform packaging simplicity, zero hot-path overhead, and straightforward testing.

### Dependency Graph

Invert dependencies so core engines depend only on capability traits and static specs—never on concrete Agents:

```text
           varyai-agent-spec  (zero heavy deps: AgentId, AgentSpec, Capabilities,
             ▲      ▲      ▲   SecurityAuditSpec, PluginError, AgentFlags)
             │      │      │
  dlp-core / │      │      │  proxy-core
  tool-risk  │      │      │
             └── varyai-backend ──┘  (Agent-agnostic engines + Traits 1, 2, 5, 6, 7)
                       ▲
            varyai-session-history   (Agent-agnostic history/trash/correlation engines
                       ▲              + Traits 3, 4)
                       │
                 varyai-agents       (Vertical per-Agent plugins + shared/ templates
                       ▲              + global AgentRegistry)
                       │
                   src-tauri         (Wires AgentRegistry into AppState, thin IPC commands,
                                      publishes AgentManifest to renderer)
```

### Why This Topology Works

1. **No circular dependencies:** Engines define traits; `varyai-agents` sits above both `varyai-backend` and `varyai-session-history` and implements all capabilities for each Agent in one cohesive folder.
2. **Faster incremental builds:** Editing `varyai-agents/src/trae/` recompiles only `varyai-agents` and the final binary link, leaving `varyai-dlp-core`, `varyai-tool-risk-core`, `varyai-backend`, and `varyai-session-history` cached.
3. **Clear code ownership:** Every file inside `varyai-backend` and `varyai-session-history` becomes Agent-agnostic.

### Directory Layout for `varyai-agents`

```text
src-tauri/crates/varyai-agents/src/
├── lib.rs                 # Public AgentRegistry assembly
├── registry.rs            # Single registration list of all AgentPlugin instances
├── shared/                # Reusable composition templates (no Agent-specific branches)
│   ├── json_integration.rs
│   ├── jsonl_history.rs
│   ├── file_trash.rs
│   └── cli_installer.rs
├── claude/                # Claude Code (CLI) + shared Claude helpers
├── claude_desktop/        # Claude Desktop
├── codex/                 # Codex CLI & Desktop, app-server worker, paginated rollouts
├── trae/                  # TraeFamilyPlugin parameterized by Edition (China | International)
├── workbuddy/             # WorkBuddyFamilyPlugin parameterized by Edition (China | AI)
├── doubaowork/            # Audit-only integration, CDP/hook tool reports, cached list
├── qoder/                 # Qoder CN integration, helper control, certificate extension
├── openclaw/              # OpenClaw integration, runtime-context DLP normalization
├── hermes/                # Hermes integration, bundled installer, affinity correlation
├── pi/                    # Pi + optional external OMP history-only plugin
├── bosagent/              # Standard integration + history plugin
├── t3code/                # Managed T3 Code plugin
└── ...                    # Remaining Agents (gemini, grokbuild, opencode, kimi, qwen, zcode, deepseek_harness, glm)
```

### Family vs. Instance Modeling

Related editions or form factors must share a parameterized **Family** factory rather than duplicating files:

- `TraeFamilyPlugin::new(Edition::China)` and `TraeFamilyPlugin::new(Edition::International)`
- `WorkBuddyFamilyPlugin::new(Edition::China)` and `WorkBuddyFamilyPlugin::new(Edition::Ai)`
- Shared parsing/config helpers for CLI/Desktop pairs (`claude` / `claude-desktop`, `pi` / `omp`, `codex` CLI + Desktop)

Each registered instance still owns an isolated `AgentId`, storage namespace, per-Agent lock, and configuration paths.

---

## 4. Single Source of Truth (`varyai-agent-spec`)

### 4.1 Unified Identity and Lifecycle

Replace `AppType`, `session_manager::access::Agent`, and ad-hoc `&str` allowlists with a single canonical `AgentId` and explicit lifecycle classification:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AgentLifecycle {
    /// Actively managed in the Agent connections workspace.
    Active,
    /// Exposed in conversation history only (e.g., external `omp`).
    HistoryOnly,
    /// Retained for historical DB/usage/proxy records, hidden from management UI (e.g., `glm`).
    LegacyReadOnly,
}

pub struct AgentSpec {
    pub id: AgentId,
    pub canonical_str: &'static str,
    pub aliases: &'static [&'static str],
    pub lifecycle: AgentLifecycle,
    pub family: Option<&'static str>,
    pub capabilities: AgentCapabilities,
    pub desktop: Option<DesktopIdentitySpec>,
    pub gateway: GatewayProfileSpec,
    pub extensions: &'static [&'static str],
}
```

`AgentId::from_str` resolves canonical IDs and all declared legacy aliases (`"grok"` -> `GrokBuild`, `"claude_desktop"` -> `ClaudeDesktop`, `"qoder-cn"` -> `Qoder`, etc.).

### 4.2 Replacing Fixed-Field Boolean Structs (`AgentFlags` / `AgentMap<T>`)

Structs such as proxy takeover flags (`varyai-proxy-core/src/types.rs`) and `VisibleApps` currently define one struct field per Agent. Replace them with a map-backed wrapper (`AgentFlags` / `AgentMap<T>`) using custom `Serialize`/`Deserialize` that emits and accepts the exact same flat JSON object keys:

- Old JSON (`{"claude": true, "trae-intl": false, ...}`) continues to round-trip without migration.
- Unknown legacy keys are handled deterministically without breaking deserialization.
- Adding a new Agent no longer requires editing struct definitions across `varyai-proxy-core`, `settings.rs`, and `src/types.ts`.

### 4.3 Structured, Sanitized Errors (`PluginError`)

Replace raw `Result<_, String>` magic keys with a typed error enum owned by the framework:

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginErrorKind {
    Conflict,
    PermissionDenied,
    InvalidConfig,
    NoModelsAvailable,
    ConsentRequired,
    BridgePending,
    BridgeUnavailable,
    ActiveSessionLocked,
    StaleReference,
    Unsupported,
    Internal,
}
```

The framework maps `PluginErrorKind` to localized frontend i18n keys, retry affordances, and sanitized diagnostics—ensuring individual plugins cannot leak file contents, credentials, or raw tool arguments in client-facing errors.

---

## 5. Plugin Capability Model

Each Agent implements one top-level `AgentPlugin` composed of **5 core capabilities**, **2 optional supporting capabilities**, and **extension slots**:

```rust
pub trait AgentPlugin: Send + Sync {
    fn spec(&self) -> &'static AgentSpec;

    // --- 5 Core Capabilities ---
    fn integration(&self) -> Option<&dyn ClientIntegrationAdapter> { None }
    fn default_model(&self) -> Option<&dyn DefaultModelAdapter> { None }
    fn history_read(&self) -> Option<&dyn HistoryReadAdapter> { None }
    fn session_trash(&self) -> Option<&dyn SessionTrashAdapter> { None }
    fn security_audit(&self) -> &'static SecurityAuditSpec;

    // --- 2 Supporting Capabilities ---
    fn lifecycle(&self) -> Option<&dyn ClientLifecycleAdapter> { None }
    fn workspace_assets(&self) -> Option<&dyn WorkspaceAssetsAdapter> { None }
    fn background_worker(&self) -> Option<&dyn BackgroundWorker> { None }
}
```

### Capability 1: Integration & Gateway Ingress (`ClientIntegrationAdapter` + `GatewayProfileSpec`)

Agent integration spans two distinct halves that must stay cleanly separated:

1. **Client side (`ClientIntegrationAdapter`)** — how Vary AI configures or connects to the client:

| Integration Mode | Representative Agents | Mechanism |
| :--- | :--- | :--- |
| `ConfigProjection` | `claude`, `pi`, `opencode`, `gemini`, `kimi`, `qwen`, `zcode`, `bosagent`, `t3code`, `claude-desktop`, `workbuddy*`, `qoder` | Field-level receipt writes (JSON/JSONC/TOML/YAML/SQLite) with non-destructive restore |
| `ManagedBridge` | `trae`, `trae-intl`, `codex` | Consented launch preparation, private directory ACLs, async bridge/app-server delivery & reload state |
| `LocalProxySwitch` | `claude`, `codex`, `gemini`, `grokbuild` | Full local proxy switching, failover queue, live config management |
| `AuditOnly` | `doubaowork` | No model catalog projection; local audit attachment and desktop freshness tracking only |

- **Shared Engine Owns:** Per-Agent concurrency lock, startup restoration coordination, `Receipt` storage, desktop process freshness comparison, gateway active-route overlay.
- **Plugin Owns:** `connect(ctx, catalog)`, `status(ctx)`, `sync_catalog(ctx, menu)`, `disconnect_and_restore(ctx)`, and optional `prepare_launch(ctx)`.

2. **Gateway side (`GatewayProfileSpec`)** — how the local proxy serves that Agent:
   - Route binding prefix / token admission rules (consolidating `proxy/gateway/bindings.rs`).
   - Protocol dialect quirks (e.g., `/v1` suffix compatibility, native chat/responses restoration adapters such as `doubao_restoration`, dedicated proxy mount rules for `qoder`/`workbuddy`/`trae`).
   - Provider-context defaults (e.g., Claude Code context window overrides for Codex OAuth / Kimi).

---

### Capability 2: New-Session Default Model (`DefaultModelAdapter`)

Default model selection varies substantially across clients and must model its delivery semantics explicitly:

| Control Mode | Representative Agents | Semantics |
| :--- | :--- | :--- |
| `ConfigField` | Most CLI agents, `t3code`, `zcode` | Reads/writes native config model fields; effective immediately or on next session/restart |
| `DesktopHelper` | `workbuddy`, `workbuddy-ai`, `qoder` | Requires local device consent + loopback debugging attach (`--remote-debugging-port=0`) + adapter revision ACK |
| `BridgeCatalog` | `trae`, `trae-intl`, `codex` | Delivered via bridge/app-server with reload/restart freshness verification |
| `Unsupported` | `doubaowork`, `glm` | Returns `None`; frontend automatically hides model picker |

- **Shared Engine Owns:** `remembered_model` persistence, model visibility filtering, helper consent persistence, active-launch grace window tracking.
- **Plugin Owns:**
  - `mode() -> ModelControlMode`
  - `observe_native_model(ctx) -> Result<Option<NativeModel>, PluginError>` (strictly read-only; never writes or imports)
  - `apply_default_model(ctx, model) -> Result<ModelApplyOutcome, PluginError>` (`AppliedImmediate` | `RestartRequired` | `PendingAck` | `ConsentRequired`)
  - `adopt_native_selection(ctx, receipt)` (adopts manual user changes in the native client without disturbing gateway endpoint/credential ownership)
  - `helper_spec() -> Option<DesktopHelperSpec>` (profile root, launch arguments, revision number)

---

### Capability 3: Session History Reading & Handoff (`HistoryReadAdapter`)

Consolidates root discovery, transcript reading, streaming search, title extraction, usage attribution, and optional continuation handoff:

- **Shared Engine (`varyai-session-history`) Owns:** Device-local consent grants and scope hashing (`Grant`), `cap_std::fs::Dir` containment and local-absolute path guards (rejecting UNC/WSL escapes), pagination cursor assembly, normalized `Row`/`Detail`/`HistoryMetrics` projection, pricing scheduler.
- **Plugin Owns:**
  - `resolve_roots(env) -> Result<HistoryRoots, PluginError>` (primary root, optional `additional_roots` such as `claude-desktop`, optional external metadata scope such as `bosagent`/`zcode`)
  - `list_entries(grant, cursor) -> Result<EntryPage, PluginError>` (may report `partial: true` for paginated caches like `doubaowork`)
  - `read_transcript(grant, entry) -> Result<NormalizedTranscript, PluginError>` (turns, image links, shell/tool records, native usage events)
  - `stream_search(grant, entry, matcher) -> Result<bool, PluginError>` (bounded-memory streaming scan for large transcripts like Codex rollouts)
  - `extract_title(grant, entry)` and `match_keys(entry)` (gateway trace correlation keys)
  - `recent_entries(grant, since_epoch_secs)` (reused directly by Capability 5 audit correlation)
  - Optional `handoff(&self) -> Option<&dyn SessionHandoffAdapter>` (resume in terminal or open in desktop app)

---

### Capability 4: Session Dual-Delete (`SessionTrashAdapter`)

Separates the **shared durable recycle-bin state machine** from **Agent-specific storage operations**:

| Trash Effect | Representative Agents | Behavior |
| :--- | :--- | :--- |
| `NativeRecycle` | `claude`, `codex`, `grokbuild`, `pi`, `omp`, `gemini`, `qwen`, `deepseek-harness`, `qoder` | Stage files/pages into trash, restore with collision checks, purge native files & DB rows (e.g., Codex multi-page rollouts + subagents + `state.db`) |
| `NativeArchive` | `claude-desktop`, `kimi` | Archive/unarchive native records and stage owned files for permanent cleanup |
| `DeferredBridge` | `workbuddy`, `workbuddy-ai` | Offline local trash move/restore; confirmed permanent purge verifies identity and deletes via desktop bridge with in-place retry |
| `VaryOnly` | `zcode`, `openclaw`, `trae`, `trae-intl`, `doubaowork`, `t3code`, `bosagent`, DB-backed `opencode`/`hermes` | Device-local visibility suppression + gateway cutoff only; never mutates native data. ZCode legacy receipts also finish locally and retain suppression after clear. |

- **Shared Engine Owns:** Trash index persistence, crash-recoverable `Phase` state machine (`Ready` -> `StagingPurge` -> `Purging` -> `Purged`/`Restored`), gateway cutoff suppression, legacy visibility-only receipt validation/upgrade, open-session continuation warnings.
- **Plugin Owns:**
  - `classify_effect(grant, entry) -> TrashEffect` (dynamic per-entry classification, e.g., legacy file vs. SQLite state)
  - `stage_to_trash(ctx, entry) -> Result<StageOutcome, PluginError>` (ownership & active-handle guards; explicit fallback to `VaryOnly` only when permitted, e.g., Grok locked journal)
  - `restore(ctx, receipt) -> Result<(), PluginError>` (rejects replacement collisions)
  - `purge_native(ctx, receipt) -> Result<(), PluginError>` (atomic staged purge or bridge deletion)
  - `resolve_trash_title(ctx, receipt)` (reconstructs consistent titles for trashed/legacy receipts)

---

### Capability 5: Security Audit (`SecurityAuditSpec`)

Security audit spans both the **synchronous proxy hot path** and **asynchronous background workers**. To honor hot-path invariants, it is split into three distinct layers:

```rust
pub struct SecurityAuditSpec {
    /// Tier A: Synchronous proxy hot path (pure functions / static config, lock-free, panic-free)
    pub request_policy: RequestAuditPolicy,

    /// Tier B: Tool-call observation & risk semantics
    pub tool_risk: ToolRiskSpec,

    /// Tier C: Asynchronous post-commit attribution to native session history
    pub correlation: AuditCorrelationPolicy,
}
```

1. **Tier A — Hot-Path Request Policy (`RequestAuditPolicy`)**
   - `extract_current_turn`: identifies the active user turn for DLP inspection (e.g., recognizing OpenClaw's appended user-role runtime-context envelope while still inspecting its text).
   - `normalize_fingerprint`: strips Agent-specific timestamp/runtime suffixes so request fingerprints align with native transcript text.
   - `extract_session_identity`: ordered header/body extraction (e.g., OpenCode native header precedence, Hermes `x-vary-hermes-session-id` affinity, Pi local `varyai-session-id` header) and explicit list of **private headers to strip before upstream forwarding**.
2. **Tier B — Tool-Risk Semantics (`ToolRiskSpec`)**
   - Static registry of trusted native `ToolSchemaAdapter` entries (`tool_name`, required argument schema, normalized `Operation` mapping, `facts_trusted` boundary).
   - Explicit admission of non-proxy evidence channels where applicable:
     - Native `PreToolUse` hooks (e.g., TRAE CN / International `RunCommand` with edition-bound credentials and `trae_cn_`/`trae_` labels).
     - Native runtime hooks / read-only CDP execution reports (e.g., Doubao Work `client_hook` and `client_report` fallback).
   - Unrecognized or free-text tool inputs remain `Unknown` and are never inferred merely from protocol compatibility or similar tool names.
3. **Tier C — Offline Audit Correlation (`AuditCorrelationPolicy`)**
   - Request skew tolerance window (e.g., default `3s`, `10s` for OpenClaw delayed dispatch).
   - Headerless matching rules and off-hot-path fallback indexers (e.g., DeepSeek Harness read-only `$DSH_HOME/sessions/` lookup).
   - Candidate scanning delegates directly to the plugin's `HistoryReadAdapter::recent_entries`, eliminating duplicate `match agent` blocks in `redactions.rs`.

---

### Supporting Capabilities & Extension Slots

To avoid leaving secondary Agent-specific code scattered outside the plugin boundary:

- **Capability 6 — `ClientLifecycleAdapter`:** Single owner of macOS bundle IDs, Windows executables/versioned process paths, launch arguments, install detection, version checking, bundled/package install & upgrade (including Windows-to-WSL2 for CLI tools like Hermes), and `override_dir` resolution. Backed by shared OS primitives (`PlatformOps`: private directory ACLs/DACLs, process launch-time probes, atomic file replacement, file-lock checks).
- **Capability 7 — `WorkspaceAssetsAdapter` + `BackgroundWorker`:**
  - Optional adapters for MCP sync, Skills sync, System Prompts, Profile Bundles, and Provider Import.
  - Optional `BackgroundWorker` hook managed by a central `AgentRuntime` (receives a `CancellationToken` tied to gateway lifecycle, isolates failures, and moves Codex `app_server`, TRAE bridge delivery, and Doubao transport workers out of `services/proxy.rs`).
- **Per-Agent Locks & Storage Scope:** The runtime provides each plugin an isolated `AgentStorageScope` and per-Agent lock so polling or repairing one Agent never blocks another.
- **Extension Slots (`spec.extensions`):** Agent-specific verticals that do not generalize across the fleet—such as Doubao/WorkBuddy daily check-in, Qoder certificate management, Agent Rewards, WorkBuddy native subscriptions, and Codex proxy diagnostics—register as named extensions inside the Agent's own module and mount via UI slots instead of adding methods to core traits.

---

## 6. Reuse Without Coupling (`varyai-agents/src/shared/`)

Roughly 60–70% of supported Agents follow common file-based patterns. Reuse should happen via **composable structs** rather than conditional branches inside engines:

- `JsonFileIntegration`: declarative config path + format (JSON/JSONC/TOML) + field mapping for standard CLI integrations and `DefaultModelAdapter` (`ConfigField`).
- `JsonlHistorySource` + `FileRecycleTrash`: reusable transcript reader, streaming searcher, and staging recycle backend for standard JSONL-per-session Agents.
- `StandardCliLifecycle`: reusable npm/Homebrew/winget/binary version & install helper.

Heavy or atypical Agents (`codex`, `trae`, `doubaowork`, `zcode`, `workbuddy`) implement the relevant traits directly without adding special cases to `shared/`.

---

## 7. Backend-Driven Frontend Architecture

1. **Single Manifest IPC:** Expose a read-only Tauri command (`get_agent_manifests`) returning the serialized `AgentSpec` list from `AgentRegistry`.
2. **Eliminate duplicated capability lists:** `src/config/appConfig.tsx` drops manually maintained `PROXY_APP_IDS`, `TAKEOVER_APP_IDS`, `ADDITIVE_APP_IDS`, `MCP_APP_IDS`, `SKILLS_APP_IDS`, and `isManagedAgentApp`, retaining only pure visual assets (icons, badge styles, i18n keys).
3. **Capability-driven UI + Extension Slots:** Decompose `src/components/agents/AgentConnectionsPage.tsx` (~2.4k lines) into:
   - A generic connection row driven strictly by manifest capabilities (`integration`, `defaultModel.mode`, `lifecycle.supportsRestart`, `history`, `trash`).
   - A frontend `AGENT_UI_EXTENSIONS` registry mapping extension IDs to specialized components (`CodexProxyWarning`, `WorkBuddyCheckinPanel`, `DoubaoWorkCheckinPanel`, `QoderCertificatePanel`, `AgentRewardsPanel`).

---

## 8. Automated Conformance Test Suite

With all Agents registered in `AgentRegistry`, add a parameterized conformance suite (`varyai-tests`) that automatically iterates over every registered `AgentPlugin`:

1. **Manifest-to-Adapter integrity:** Every declared capability flag in `AgentSpec` must return `Some(...)` from the corresponding adapter method (and vice versa).
2. **Cross-platform completeness:** Every Agent declaring desktop restart or desktop helper control must define both macOS and Windows identity metadata.
3. **Integration & default-model round-trip:** Using isolated temporary directories, verify `connect -> status -> idempotent reapply -> adopt_native_selection -> disconnect_and_restore` leaves non-owned user fields intact.
4. **Dual-delete durability:** Verify `classify_effect -> stage_to_trash -> restore -> stage_to_trash -> purge_native`, collision rejection, and interrupted-phase recovery.
5. **Security audit contract:** Verify hot-path parameter/header preservation, private correlation header stripping, structured tool-schema trust boundaries (unknown tools stay `Unknown`), and sanitized `PluginError` output (no leaked secrets or raw tool arguments).

This suite complements—rather than replaces—separate native-client acceptance records in [Agent feature coverage](../qa/agent-feature-coverage.md).

---

## 9. Existing Codebase Mapping

| Current Location | Target Layer | Migration Disposition |
| :--- | :--- | :--- |
| `varyai-backend/src/app_config.rs` (`AppType`), `session_manager/access.rs` (`Agent`), `varyai-proxy-core/src/types.rs` (bool structs) | `varyai-agent-spec` | Unify into `AgentId`, `AgentSpec`, `AgentFlags`/`AgentMap` with serde alias & flat-JSON compatibility |
| `src-tauri/src/commands/agent_connections.rs` | Thin IPC layer | Remove per-Agent `if/match`; delegate to `AgentRegistry` + `ConnectionEngine` |
| `varyai-backend/src/services/agent_connections.rs` + `selection.rs` + `native.rs` + `model_control.rs` | `varyai-backend` (engines) + `varyai-agents` (adapters) | Keep Receipt/Helper engines in `varyai-backend`; move per-Agent projections & model rules into `varyai-agents/src/<agent>/` |
| `varyai-backend/src/services/agent_connections/desktop.rs` + `misc_commands/desktop_apps.rs` + `agent_versions.rs` + `agent_updates.rs` | `varyai-backend` (`PlatformOps`) + `varyai-agents` (`ClientLifecycleAdapter`) | Deduplicate macOS/Windows process and install metadata into one `DesktopIdentitySpec` |
| `varyai-backend/src/services/proxy.rs` (17k lines) | `varyai-backend` (gateway runtime) + `varyai-agents` (`BackgroundWorker`, `GatewayProfileSpec`) | Extract per-Agent background workers (`codex_app_server`, `trae_bridge`, `doubao_work`) and route sync hooks into plugin hooks |
| `varyai-backend/src/services/provider/mod.rs` & `live.rs` | `varyai-backend` (provider store) + `varyai-agents` (`ClientIntegrationAdapter`) | Move Agent-specific live-config file writers out of `live.rs` |
| `varyai-session-history/src/history/` (`mod.rs`, `sources/`, `trash.rs`, `redactions.rs`, `handoff/`) | `varyai-session-history` (engines) + `varyai-agents` (`HistoryReadAdapter`, `SessionTrashAdapter`) | Keep Grant, Pagination, Trash `Phase` state machine, and Redaction correlator in engine; move per-Agent readers/trashers to plugins |
| `varyai-dlp-core`, `varyai-tool-risk-core`, `proxy/tool_observation/` | Core engines driven by `SecurityAuditSpec` | Move per-Agent envelope normalizers, session header specs, and native tool schema tables into `SecurityAuditSpec` |
| `src/config/appConfig.tsx`, `src/components/agents/AgentConnectionsPage.tsx` | Renderer | Consume `get_agent_manifests`; replace hardcoded Agent branches with capability checks and UI extension slots |

---

## 10. Phased Migration Plan (Strangler Fig)

For the PR-by-PR milestone schedule, parallelization lanes, per-Agent rollout tracker, rollback rules, and merge gates, see [Agent plugin architecture: incremental migration plan](agent-plugin-migration-plan.md).

Avoid a big-bang rewrite. Migrate incrementally so every phase keeps CI green on Linux, macOS, and Windows:

| Phase | Scope | Exit Criteria |
| :--- | :--- | :--- |
| **Phase 1: Core Spec & Registry Skeleton** | Introduce `varyai-agent-spec`, unified `AgentId`/`AgentSpec`, serde-compatible `AgentFlags`, and `get_agent_manifests`. Bridge existing `AppType`/`Agent` enums during transition. | Zero behavior change; all legacy JSON/SQLite compatibility tests pass; frontend consumes manifest for capability checks. |
| **Phase 2: Pilot 3 Representative Agents (Integration + Default Model)** | Create `varyai-agents` with `ClientIntegrationAdapter` and `DefaultModelAdapter`. Migrate 3 contrasting Agents first: (1) a standard CLI (`bosagent` or `kimi`) using `shared/`, (2) a dual-edition helper client (`workbuddy` / `workbuddy-ai`), and (3) a heavy custom client (`codex` or `trae`). | `commands/agent_connections.rs` dispatches piloted Agents via `AgentRegistry`; conformance tests pass for all 3 without touching unrelated Agents. |
| **Phase 3: Domain-by-Domain Extraction** | Migrate remaining Agents into `varyai-agents` one capability axis at a time: (a) remaining Integration & Default Model, (b) `HistoryReadAdapter` & `SessionTrashAdapter`, (c) `SecurityAuditSpec`, (d) `ClientLifecycleAdapter` & `BackgroundWorker` (shrinking `services/proxy.rs`), (e) `WorkspaceAssetsAdapter`. | No concrete Agent `match` branches remain in core engine crates (`varyai-backend`, `varyai-session-history`, `varyai-dlp-core`, `varyai-tool-risk-core`). |
| **Phase 4: Frontend Decomposition & CI Gating** | Refactor `AgentConnectionsPage.tsx` to capability-driven + slot extensions; remove legacy enum bridges and mirrored TS arrays; make the full conformance test suite a required CI check. | Adding a new Agent requires only adding a `varyai-agents/src/<agent>/` module, registering it in `registry.rs`, adding localization/icons, and passing the conformance suite. |
