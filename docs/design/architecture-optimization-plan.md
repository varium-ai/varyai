# Software Architecture Optimization Plan

> **Status:** Proposal / Execution Plan (not started).  
> **Date:** 2026-12-22  
> **Baseline revision:** `908e4563f` (`main`)  
> **Companion documents:** [Agent plugin architecture](agent-plugin-architecture.md), [Agent plugin migration plan](agent-plugin-migration-plan.md), [Build, dev startup, and packaging optimization plan](build-and-startup-optimization-plan.md).  
> **Scope:** Full-repository architectural decoupling, concurrency/storage hardening, crate modularization, frontend event-driven state and preset deduplication, desktop framework decoupling, and engineering hygiene.

All work packages below preserve the non-negotiable invariants in [AGENTS.md](../../AGENTS.md): zero `unwrap()`/`expect()` in the proxy hot path, auxiliary persistence/audit must never interrupt forwarding, shared-before-extension SQLite lock ordering, macOS/Windows parity, full Agent feature coverage, and full CI verification.

---

## 1. Current Baseline and Quantified Bottlenecks

At revision `908e4563f`, the codebase comprises approximately **692.5k LOC of Rust** across 18 workspace crates, **161.6k LOC of TypeScript/React**, and **14+ runtime Node/JS helper scripts** under `src-tauri/resources/`.

Significant structural progress is already in place: pure algorithm crates (`varyai-agent-spec`, `varyai-dlp-core/payload/restoration`, `varyai-tool-risk-core`, `varyai-protocol-transforms/bridge`, `varyai-intent-core`, `varyai-proxy-core`) are isolated with zero Tauri dependency; the dual-database layout (`varyai.db` + `varyai-ext.db`) and asynchronous audit/usage queues keep persistence off the forwarding hot path; `define_invoke_groups!` splits command dispatch; and [renderer-chunks.ts](../../scripts/renderer-chunks.ts) manages dependency-aligned frontend chunking.

However, rapid expansion to 23 Agents has accumulated eight high-leverage structural bottlenecks:

| Area | Measured Baseline (`908e4563f`) | Primary Impact |
| --- | --- | --- |
| **Monolithic backend crate** | `varyai-backend` is **360,190 LOC / 397 files** (52% of all Rust): `proxy/` 216.5k (`security/` 109.8k, `intent/` 42.8k), `services/` 96.0k, `database/` 26.7k | Slow incremental compile/link; forced `debug = 0` in dev/test to avoid macOS 16 MiB compact unwind table overflow; forced `slim-macos-pr-tests` CI workaround |
| **Tauri coupling in domain crates** | 5 crates depend directly on `tauri` with full GUI features (`macos-private-api`, `tray-icon`, `protocol-asset`, `image-png`); `varyai-backend` has **92** non-test `tauri` references | Domain logic cannot build, test, or run as a headless service without the desktop shell |
| **SQLite locking & thread blocking** | **97 synchronous** `#[tauri::command] pub fn` commands + multiple `async` commands calling sync `state.db.*` directly; shared-before-extension lock order enforced only by convention | Sync Tauri v2 commands execute on the main UI thread and can stall UI when `Database.conn` mutex is contended; Tokio workers block on SQLite I/O |
| **Incomplete Strangler Fig & global hooks** | `AppType::` (**2,147** non-test refs) vs `AgentId::` (**370** refs); **13+** global `OnceLock` hook registrations in [src-tauri/src/lib.rs](../../src-tauri/src/lib.rs); **271** `OnceLock`/`LazyLock`/`once_cell` singletons across non-test Rust | Adding or modifying Agents still touches hardcoded enum switches (`McpApps`/`SkillApps`); global mutable/once state forces heavy `serial_test` usage |
| **Oversized God files** | [services/proxy.rs](../../src-tauri/crates/varyai-backend/src/services/proxy.rs) (15,905 LOC: ~6.8k prod / ~9.1k tests), [codex_config.rs](../../src-tauri/crates/varyai-agent-configs/src/codex_config.rs) (8,536), [misc_commands.rs](../../src-tauri/crates/varyai-ops/src/misc_commands.rs) (8,117), [services/provider/mod.rs](../../src-tauri/crates/varyai-backend/src/services/provider/mod.rs) (7,761), [proxy/forwarder.rs](../../src-tauri/crates/varyai-backend/src/proxy/forwarder.rs) (7,567), [ProviderForm.tsx](../../src/components/providers/forms/ProviderForm.tsx) (3,258) | High merge conflict rate, slow IDE/rust-analyzer indexing, high review cognitive load |
| **Frontend polling overhead** | **25+** `refetchInterval` timers (1s, 2s, 5s, 10s, 30s, 60s), including multiple `refetchIntervalInBackground: true` sites; backend has only 23 `.emit()` calls | Idle/minimized app wakes IPC and contends for SQLite locks continuously |
| **Untyped IPC & duplicated presets** | **309** hand-written `invoke(...)` calls in [src/lib/api/](../../src/lib/api) with no codegen; **21,183 LOC** of static presets in [src/config/](../../src/config) duplicating upstream vendor metadata across 7+ files | Runtime-only IPC contract drift; updating a vendor requires editing 7+ preset files |
| **Workspace & CI hygiene** | No `[workspace.dependencies]` in [src-tauri/Cargo.toml](../../src-tauri/Cargo.toml); `once_cell` in 4 crates despite MSRV 1.85; crate-root `#![allow(dead_code)]` in 7+ crates; 13 stale pre-refactor WSL paths in [.github/workflows/ci.yml](../../.github/workflows/ci.yml); [agent-feature-coverage.md](../qa/agent-feature-coverage.md) at 9,915 LOC | Dependency feature fragmentation, masked dead code, misleading CI path filters |

---

## 2. Target Architecture

The optimization goal is a **thin desktop shell, framework-free domain crates, strictly acyclic dependency graph, type-enforced database concurrency, and event-driven typed IPC**:

```mermaid
flowchart TD
    UI["React Renderer (src/)<br/>Bridge Transport + Event Bus + Generated IPC Types + Vendor Catalog"]
    SHELL["Desktop Shell (src-tauri/src)<br/>Thin #[tauri::command] + Window/Tray + Composition Root (AppContainer)"]

    subgraph FEATURES["Feature & Runtime Crates (Zero Tauri Dep)"]
        AGENTS["varyai-agents<br/>23 Vertical Agent Plugins"]
        OPS["varyai-ops<br/>Sync/Skills/Updates/Profiles/Checkins"]
        HIST["varyai-session-history<br/>Native History & Trash"]
        SUB["varyai-native-subscription<br/>OAuth & Native Quotas"]
        PROXY["varyai-proxy-runtime<br/>Axum/Hyper Server, Forwarder, Failover"]
        DLPRT["varyai-dlp-runtime<br/>HTTP Restoration, Policy Gate, Audit Worker"]
        INTENTRT["varyai-intent-runtime<br/>Routing Runtime, Classifier, Continuation"]
    end

    subgraph DATA["Storage & Shared Runtime Boundary (Zero Tauri Dep)"]
        STORAGE["varyai-storage<br/>Typed Lock-Order DB Facade + Async Pool + DAOs"]
        DOMAIN["varyai-domain<br/>Shared DTOs, EventSink/ProgressSink Traits, AppError"]
    end

    subgraph CORE["Pure Core Crates (Zero IO / Zero Tauri)"]
        SPEC["varyai-agent-spec (Canonical AgentId & Capabilities)"]
        CFG["varyai-agent-configs"]
        DLPCORE["varyai-dlp-core / payload / restoration"]
        PROTO["varyai-protocol-transforms / bridge / proxy-core"]
        RISK["varyai-tool-risk-core / intent-core / usage-script"]
    end

    UI <-->|Typed IPC & Event Bus| SHELL
    SHELL --> AGENTS
    SHELL --> OPS
    SHELL --> HIST
    SHELL --> SUB
    SHELL --> PROXY

    AGENTS --> DOMAIN
    AGENTS --> STORAGE
    OPS --> STORAGE
    OPS --> DOMAIN
    HIST --> STORAGE
    HIST --> DOMAIN
    SUB --> DOMAIN

    PROXY --> DLPRT
    PROXY --> INTENTRT
    PROXY --> STORAGE
    PROXY --> PROTO

    DLPRT --> STORAGE
    DLPRT --> DLPCORE
    INTENTRT --> STORAGE
    INTENTRT --> RISK

    STORAGE --> DOMAIN
    DOMAIN --> SPEC
    AGENTS --> CFG
    DLPCORE --> SPEC
    RISK --> SPEC
```

> [!IMPORTANT]
> **Hard boundary rule:** After WP1 completes, **no library crate in `src-tauri/crates/` may depend on `tauri` or `tauri-plugin-*`**. All shell interactions flow through minimal trait abstractions in `varyai-domain` injected by the top-level shell.

---

## 3. Work Packages (WP1 – WP8)

### WP1 (P0): Decouple Domain Crates from Tauri

#### Problem
Four library crates directly import `tauri` with full GUI features:
- `varyai-backend` (92 non-test refs): event emission (`tool_risk_events.rs`, `usage_events.rs`, `failover_switch.rs`, `services/proxy.rs`), runtime spawning (`audit_logger.rs` calling `tauri::async_runtime::spawn`), state lookups (`forwarder.rs` calling `app_handle.try_state::<CopilotAuthState>()`), `app_store.rs` (`tauri_plugin_store`), and `star_invitation.rs` (`#[tauri::command]`).
- `varyai-ops`: `#[tauri::command]` definitions in [misc_commands.rs](../../src-tauri/crates/varyai-ops/src/misc_commands.rs), `tauri::ipc::Channel<DesktopUpdateProgress / DesktopInstallProgress>` in `agent_updates`, and `AppHandle` in `telemetry.rs`.
- `varyai-session-history` and `varyai-native-subscription`: event emission and thin command/plugin glue.

#### Design
1. **Introduce minimal platform-neutral traits in `varyai-domain` (or `varyai-backend::runtime_bridge` initially)**:
   ```rust
   pub trait EventSink: Send + Sync + 'static {
       fn emit_json(&self, event: &str, payload: serde_json::Value);
   }

   pub type ProgressReporter<T> = std::sync::Arc<dyn Fn(T) + Send + Sync + 'static>;

   pub trait DesktopHostBridge: Send + Sync + 'static {
       fn open_external_url(&self, url: &str) -> Result<(), String>;
       fn refresh_tray_menu(&self);
   }
   ```
2. **Remove `Option<tauri::AppHandle>` from `ProxyState` and `RequestForwarder`**:
   - Inject `Arc<CopilotAuthManager>` and `Arc<XaiOAuthManager>` directly into `ProxyState` ([server.rs](../../src-tauri/crates/varyai-backend/src/proxy/server.rs)), matching how `CodexOAuthManager` is already injected in `AppState`.
   - Replace `tauri::async_runtime::spawn` in `audit_logger.rs` with `tokio::spawn`.
3. **Move all `#[tauri::command]` wrappers and `tauri-plugin-*` adapters into `src-tauri/src/`**:
   - Relocate Tauri command shims from `varyai-backend/src/star_invitation.rs`, `varyai-backend/src/app_store.rs`, and `varyai-ops/src/misc_commands.rs` to `src-tauri/src/commands/`.
   - Pass `Option<ProgressReporter<DesktopUpdateProgress>>` into `varyai-ops::agent_updates`; the shell command wraps `tauri::ipc::Channel::send`.

#### Acceptance Criteria
- Zero `tauri` or `tauri-plugin-*` dependencies in `varyai-backend`, `varyai-ops`, `varyai-session-history`, and `varyai-native-subscription`.
- All unit tests in those crates execute without `tauri/test`.

---

### WP2 (P0): SQLite Concurrency Safety and Type-Enforced Lock Ordering

#### Problem
1. [Database](../../src-tauri/crates/varyai-backend/src/database/mod.rs) exposes `pub conn: Mutex<Connection>` and `pub extension_conn: Option<Mutex<Connection>>`. The shared-before-extension lock order is enforced only by code review.
2. **97 synchronous** `#[tauri::command] pub fn` commands (for example `get_current_provider` in [provider.rs](../../src-tauri/src/commands/provider.rs) and commands in [global_proxy.rs](../../src-tauri/src/commands/global_proxy.rs)) execute on the Tauri main UI thread while acquiring SQLite mutexes.
3. Multiple `async` commands (for example `stream_check_provider` and `stream_check_all_providers` in [stream_check.rs](../../src-tauri/src/commands/stream_check.rs)) call synchronous `state.db.*` directly on Tokio worker threads without `spawn_blocking`.

#### Design
1. **Encapsulate connections behind a lock-ordered API**:
   - Restrict `Database.conn` and `Database.extension_conn` visibility and expose only:
     - `with_main<R>(&self, f: impl FnOnce(&Connection) -> Result<R, AppError>) -> Result<R, AppError>`
     - `with_ext<R>(&self, f: impl FnOnce(&Connection) -> Result<R, AppError>) -> Result<R, AppError>`
     - `with_both<R>(&self, f: impl FnOnce(&Connection, &Connection) -> Result<R, AppError>) -> Result<R, AppError>` — **always locks `conn` first, `extension_conn` second**, making lock-order inversion impossible to compile.
2. **Provide a uniform async facade**:
   - Add `Database::run_blocking(self: &Arc<Self>, f)` backed by `tokio::task::spawn_blocking` (or a dedicated bounded DB worker pool) so commands do not duplicate `spawn_blocking` boilerplate.
3. **Eliminate main-thread sync DB commands and blocking Tokio calls**:
   - Audit all 97 sync `#[tauri::command] pub fn` functions; convert every command touching SQLite, disk I/O, or subprocesses to `pub async fn` + `run_blocking`.
   - Wrap remaining direct `state.db.*` calls inside `async` commands (`stream_check.rs`, `security.rs`, `failover.rs`, `profile.rs`, etc.).
4. **Evaluate read-only connections for heavy read queries**:
   - For high-frequency read queries (`usage_stats`, `security_events`), maintain dedicated read-only SQLite connections gated by a `RwLock` that drains readers cleanly before cross-file `ATTACH` backup/restore operations, preserving the existing `DELETE` journal + `ATTACH` transactional contract.

#### Acceptance Criteria
- Add a CI check rejecting synchronous `#[tauri::command] pub fn` handlers in `src-tauri/src/commands/` that reference `state.db` or filesystem I/O.
- Add concurrency regression tests verifying UI read commands remain responsive while a backup/write transaction holds the write lock.

---

### WP3 (P0): Split the 360k-LOC `varyai-backend` Monolith

#### Audited Reverse Dependencies Blocking Naive Extraction
Static inspection identified the exact back-edges inside `varyai-backend` that must be inverted first:
- `database/dao/proxy.rs` imports `crate::proxy::types::*` and `crate::proxy::circuit_breaker::CircuitBreakerConfig`.
- `database/dao/routing_upstreams*.rs` imports `crate::services::routing_upstreams::*`, `crate::services::provider_import::*`, `crate::services::codex_provider::*`, and `crate::services::intent_routing::*`.
- `database/dao/usage_rollup.rs` imports `crate::services::sql_helpers::*` and `crate::services::usage_stats::effective_usage_log_filter`.
- `proxy/security/` depends on `crate::database::*` plus only two `crate::services::` helpers (`tool_risk::sanitize::summarize_command_with_policy`, `trae_bridge::shared::Edition::parse`).
- `proxy/intent/` depends on `crate::services::intent_routing::*`, `crate::services::routing_upstreams::KEY_LABEL`, and `crate::services::native_subscription::claude_routing_quota`.

#### Incremental Extraction Sequence
1. **Step 3.1 — Create `varyai-domain`**:
   - Extract `AppError`, shared DTOs (`Provider`, `ProxyConfig`, `CircuitBreakerConfig`, `RoutingUpstream`, `RoutingGroup`, `AuditLogEvent`, `CustomSecurityRule`, `ToolRiskEventRecord`), `EventSink`/`DesktopHostBridge` traits, and pure helpers (`Edition::parse`, `sql_helpers`).
   - Immediately breaks all `database -> proxy/services` back-edges.
2. **Step 3.2 — Extract `varyai-storage` (former `database/`, ~27k LOC)**:
   - Depends on `varyai-domain`, `varyai-agent-spec`, and `rusqlite`.
   - Move business validation/import orchestration out of `dao/routing_upstreams.rs` up into services so DAOs remain focused on atomic persistence.
3. **Step 3.3 — Extract `varyai-dlp-runtime` (former `proxy/security/`, ~110k LOC)**:
   - Depends on `varyai-domain`, `varyai-storage`, `varyai-dlp-core`, `varyai-dlp-payload`, and `varyai-dlp-restoration`.
   - Cuts `varyai-backend` size by ~31% in one clean slice and isolates the heaviest test suite.
4. **Step 3.4 — Extract `varyai-intent-runtime` (former `proxy/intent/` + `services/intent_routing/`, ~55k LOC)**:
   - Depends on `varyai-domain`, `varyai-storage`, `varyai-intent-core`, and `varyai-dlp-runtime`.
   - Invert `native_subscription::claude_routing_quota` via a `QuotaProvider` trait.

#### Acceptance Criteria
- No single crate exceeds **~120k LOC** (including tests).
- Re-evaluate removing the `slim-macos-pr-tests` Cargo workaround once compile/link times drop within CI budgets.

---

### WP4 (P0): Complete `AppType` -> `AgentId` Convergence and Replace Global Hooks with a Composition Root

#### Problem
1. Legacy `AppType` (2,147 non-test refs) coexists with canonical `AgentId` (370 refs). [app_config.rs](../../src-tauri/crates/varyai-backend/src/app_config.rs) still maintains per-Agent boolean fields and exhaustive `match AppType::*` branches in `McpApps` and `SkillApps`, duplicating `varyai-agent-spec::AgentFlags` and `AgentCapabilities`.
2. [src-tauri/src/lib.rs](../../src-tauri/src/lib.rs) wires **13+ global `OnceLock` hooks** across startup and `setup` (`ensure_config_host`, `varyai_agents::ensure_installed`, `register_qwen_version_detector`, two `register_controller_factory` hooks, `register_sync_to_app_handler`, `register_worker_starter`, `install_global_sender`, `register_webdav_notify`, `register_s3_notify`, `register_settler`, `register_tray_hooks`, plus `varyai_native_subscription::register` and `quota_panel::register`), alongside 271 `OnceLock`/`LazyLock`/`once_cell` singletons across the workspace.

#### Design
1. **Unify `AppType` onto `AgentId`** (building on [agent-plugin-migration-plan.md](agent-plugin-migration-plan.md)):
   - Convert `AppType` into a thin compatibility alias/newtype over `varyai_agent_spec::AgentId` while preserving exact wire strings and `FromStr` behavior.
   - Back `McpApps` and `SkillApps` with `AgentFlags` (preserving flat JSON compatibility) and replace hardcoded capability switches with `AgentId::spec().capabilities`.
2. **Introduce an explicit Composition Root (`AppContainer`)**:
   - Assemble `Arc<Database>`, `Arc<AgentRegistry>`, `Arc<dyn EventSink>`, `Arc<dyn DesktopHostBridge>`, controller factories, and sync hooks explicitly in `src-tauri/src/bootstrap.rs` and pass them into `AppState` / `ProxyServer`.
   - Retire process-global `register_*` callbacks one by one so missing wiring fails at compile time and tests construct isolated containers without `#[serial]`.

#### Acceptance Criteria
- Adding a new Agent requires zero edits to `McpApps`/`SkillApps` or manual capability switches.
- Global `register_*` startup hooks in `lib.rs` reduced to zero (retaining only OS-level panic/signal handlers).

---

### WP5 (P1): Decompose Oversized God Files (Backend & Frontend)

**Rule:** Extract inline test suites into sibling `tests.rs` / `tests/` first, then split production responsibilities without changing external behavior.

| Target File | Current Size (Prod / Tests) | Target Decomposition |
| --- | --- | --- |
| [services/proxy.rs](../../src-tauri/crates/varyai-backend/src/services/proxy.rs) | 15,905 LOC (~6.8k / ~9.1k) | `services/proxy/{mod.rs, lifecycle.rs, takeover_claude.rs, takeover_codex.rs, codex_auth_tx.rs, restore.rs, tests/}` |
| [varyai-ops/src/misc_commands.rs](../../src-tauri/crates/varyai-ops/src/misc_commands.rs) | 8,117 LOC (~5.0k / ~3.1k) | Split into `agent_discovery.rs`, `external_opener.rs`, `process_control.rs`; move command shims to `src-tauri/src/commands/` |
| [proxy/forwarder.rs](../../src-tauri/crates/varyai-backend/src/proxy/forwarder.rs) | 7,567 LOC | `proxy/forwarder/{mod.rs, request_prep.rs, attempt.rs, failover.rs, response_stream.rs, tests.rs}` |
| [proxy/security/http_restoration.rs](../../src-tauri/crates/varyai-backend/src/proxy/security/http_restoration.rs) | 7,202 LOC | `http_restoration/{mod.rs, admission.rs, prepared_attempt.rs, response_guard.rs, tests.rs}` |
| [services/provider/mod.rs](../../src-tauri/crates/varyai-backend/src/services/provider/mod.rs) | 7,761 LOC | `crud.rs`, `switch.rs`, `import_export.rs`, `seed.rs` |
| [src-tauri/src/lib.rs](../../src-tauri/src/lib.rs) | 2,953 LOC (`run()` ~1.5k) | `bootstrap.rs`, `invoke_registry.rs`, `shutdown.rs`, `logging.rs` |
| [ProviderForm.tsx](../../src/components/providers/forms/ProviderForm.tsx) | 3,258 LOC | Generic form shell + registry of per-Agent `ProviderFormAdapter` modules |
| [IntentRoutingPanel.tsx](../../src/components/routing/IntentRoutingPanel.tsx) & [AgentConnectionsPage.tsx](../../src/components/agents/AgentConnectionsPage.tsx) | 2,521 / 2,461 LOC | Extract controller hooks (`useIntentRoutingController`, `useAgentConnectionsController`) and dialog/drawer subcomponents |

---

### WP6 (P1): Event-Driven Frontend Cache and Polling Governance

#### Problem
Frontend code currently runs **25+ `refetchInterval` timers**, including:
- [QoderCertificateNotice.tsx](../../src/components/QoderCertificateNotice.tsx): polls `get_qoder_certificate_status` every **2 seconds** with `refetchIntervalInBackground: true`.
- [App.tsx](../../src/App.tsx): polls `agent-connections` and `proxyKeys.status` every **5 seconds** even though it already subscribes to `agent-connections-updated`.
- [RoutingPage.tsx](../../src/components/routing/RoutingPage.tsx) (1s interval), [proxy.ts](../../src/lib/query/proxy.ts) (2s), [useSecurityProtection.ts](../../src/hooks/useSecurityProtection.ts) (2s), and background-enabled quota queries in [queries.ts](../../src/lib/query/queries.ts), [copilot.ts](../../src/lib/query/copilot.ts), and [subscription.ts](../../src/lib/query/subscription.ts).

#### Design
1. **Emit lightweight invalidation events from backend mutations** (via `EventSink`):
   - Add `proxy-status-changed`, `routing-trace-updated`, `security-policy-changed`, `qoder-cert-status-changed`, and `failover-queue-updated` (version/topic only; never emit secrets or sensitive payloads).
   - Centralize frontend invalidation in a single debounced `useDomainEventInvalidation()` bridge.
2. **Replace aggressive polling with visibility-aware adaptive polling**:
   - Disable `refetchInterval` on queries covered by backend events (keep `refetchOnWindowFocus` or a 60s safety fallback only where external processes mutate state).
   - Provide `useAdaptivePollInterval(baseMs)` wired to [windowActivity.ts](../../src/lib/windowActivity.ts) so hidden/minimized windows pause polling automatically.
   - Move scheduled remote quota refreshes to a single backend scheduler publishing via `usage-cache-updated`, eliminating duplicate main-window + tray-panel fetches.

#### Acceptance Criteria
- Idle/minimized IPC call volume reduced by **>= 80%** over a 60-second window.
- Zero `refetchIntervalInBackground: true` in UI presentation components.

---

### WP7 (P1): Generated IPC Bindings and Canonical Vendor Preset Catalog

#### 1. Progressive IPC Type Generation
- Introduce `ts-rs` (lowest friction for DTO generation while keeping existing `src/lib/api/` ergonomics) or `tauri-specta` (full typed command wrappers), starting with new commands and high-churn domains (`agent_connections`, `security_events`, `tool_risk`, `intent_routing`, `routing_upstreams`).
- Enforce binding freshness in CI (`cargo test export_bindings && git diff --exit-code src/lib/api/generated`).

#### 2. Deduplicate 21k LOC of Frontend Provider Presets
- Create `src/config/vendors/catalog.ts` holding canonical upstream vendor metadata (ID, display name, category, URLs, icon, model catalog, endpoint templates).
- Refactor `openclawProviderPresets.ts` (3,793 LOC), `codexProviderPresets.ts` (2,906), `opencodeProviderPresets.ts` (2,784), `piProviderPresets.ts` (2,213), `hermesProviderPresets.ts` (2,067), `claudeProviderPresets.ts` (1,873), and `claudeDesktopProviderPresets.ts` (1,518) into concise per-Agent projections over the shared catalog.
- Guard every projection with golden snapshot parity tests against existing preset outputs.

---

### WP8 (P2): Workspace Dependencies, Dead Code, CI Hygiene, and Helper Script Protocol

1. **Adopt `[workspace.dependencies]` in [src-tauri/Cargo.toml](../../src-tauri/Cargo.toml)**:
   - Centralize `serde`, `serde_json` (currently declared 17 times), `regex` (12x), `uuid` (11x), `reqwest` (10x), `chrono` (10x), `tokio` (12x with 5 divergent feature lists), `rusqlite` (7x), `axum` (7x), `hyper`, `thiserror`, `anyhow`, and `log`.
   - Remove `once_cell` from all 4 crates in favor of `std::sync::{OnceLock, LazyLock}` (stable since Rust 1.80; MSRV is 1.85.0).
   - Wrap `json5` / `json-five` usage behind a single `jsonc` helper module so semantic parsing and comment-preserving edits share one documented boundary.
2. **Remove crate-root `#![allow(dead_code)]`**:
   - Audit and remove crate-level `#![allow(dead_code)]` across `varyai-ops`, `varyai-agent-configs`, `varyai-dlp-core`, `varyai-dlp-payload`, `varyai-dlp-restoration`, and `varyai-protocol-bridge`; delete genuine dead code and scope remaining allows strictly to serialization compatibility fields.
3. **CI and documentation hygiene**:
   - Remove the 13 stale pre-refactor `src-tauri/src/*` paths from the `wsl` filter in [.github/workflows/ci.yml](../../.github/workflows/ci.yml#L83-L96).
   - Split [docs/qa/agent-feature-coverage.md](../qa/agent-feature-coverage.md) (9,915 LOC) into a current-state matrix plus quarterly archives under `docs/qa/archive/`.
   - Review and either move or remove the root-level [fix_config.py](../../fix_config.py) script.
4. **Standardize `src-tauri/resources/` Node/JS helper scripts**:
   - Define a uniform JSON envelope (`{ version, ok, code, data, diagnostics }`) and a shared Rust `NodeHelperRunner` (timeout, stdout cap, sanitized error mapping, cross-platform path resolution) across the 14+ helper/bridge scripts.

---

## 4. Desktop Framework Decoupling and Migration Optionality

Executing WP1 alongside a thin frontend transport abstraction provides **framework independence as a strategic architectural option**, even if Tauri remains the primary desktop shell:

- **Current friction motivating optionality:** [src-tauri/Cargo.toml](../../src-tauri/Cargo.toml#L277-L281) currently carries vendored patches for `vendor/tao-0.34.6` and `vendor/wry-0.54.3`, plus custom AppKit/Windows/Linux workarounds (`macos_dev_bundle.rs`, `macos_quit.rs`, `linux_fix.rs`, `tray_panel/macos.rs`).
- **Two lightweight rules unlock portability:**
  1. **Backend:** Keep all crate interfaces pure serde Request/Response + `EventSink` / `ProgressReporter` (never expose `tauri::Window`, `AppHandle`, or `tauri::ipc::Channel` below `src-tauri/src/`).
  2. **Frontend:** Confine all `@tauri-apps/*` imports (`invoke`, `listen`, dialog, notification, updater, process) inside a dedicated `src/lib/bridge/` adapter layer so React views never import Tauri APIs directly.
- **Resulting migration cost profile:**
  - **~97% of Rust (~670k LOC)** becomes reusable verbatim across Tauri, Electron (Rust sidecar or N-API), a headless CLI/daemon for WSL2/Linux servers, or native UI shells (SwiftUI/WinUI/GPUI).
  - **~90% of React UI (~150k LOC)** becomes reusable verbatim across Tauri, Electron, or a local Axum-served Web console by swapping only `src/lib/bridge/`.
  - Only the **~22k-LOC desktop shell** (window lifecycle, tray panel, single-instance lock, deep links, updater, OS notifications) remains framework-specific.

---

## 5. Phased Implementation Roadmap

```mermaid
flowchart LR
    P1["Phase 1: Quick Wins (1-2 Weeks)<br/>WP8 Deps/CI/Hygiene + WP6 High-Risk Polling + Inline Test Extraction"]
    P2["Phase 2: Core Hardening (2-4 Weeks)<br/>WP2 Typed DB Lock Order & Async Commands + WP1 Zero-Tauri Domain Crates"]
    P3["Phase 3: Modularity at Scale (4-6 Weeks)<br/>WP3 Split varyai-backend + WP4 AgentId/AppContainer + WP5/WP7 God Files/IPC/Presets"]

    P1 --> P2 --> P3
```

| Phase | Work Packages | Risk | Exit Criteria |
| --- | --- | --- | --- |
| **Phase 1 (1–2 weeks)** | WP8 (workspace deps, `once_cell`, stale CI paths, dead code), WP6 (eliminate background 2s polling & duplicate 5s polling), WP5 (split inline test modules) | Low | `[workspace.dependencies]` active; zero `once_cell`; `QoderCertificateNotice` & `App.tsx` redundant polling removed; CI green on all platforms |
| **Phase 2 (2–4 weeks)** | WP2 (typed DB lock facade + eliminate sync DB commands), WP1 (`EventSink` + remove `tauri` from 4 library crates) | Medium | Zero sync DB Tauri commands (enforced by CI check); 4 library crates build & test with zero `tauri` dependency; macOS/Windows/Linux CI green |
| **Phase 3 (4–6 weeks)** | WP3 (`varyai-domain`, `varyai-storage`, `varyai-dlp-runtime`, `varyai-intent-runtime`), WP4 (`AppType` -> `AgentId` + `AppContainer`), WP5 (production God-file splits), WP7 (generated IPC bindings + vendor catalog) | Medium-High | Every crate <= 120k LOC; zero global startup `register_*` hooks in `lib.rs`; preset LOC reduced >= 50%; core IPC domains type-generated |

---

## 6. Risk Controls and Verification Gate

1. **Small, independently shippable PRs:** No big-bang rewrites. Each extraction step (for example Step 3.1 `varyai-domain`, or batches of 10–15 async command conversions) must land cleanly on `main` with full rollback clarity.
2. **Golden parity tests before structural refactors:** Lock serialization outputs, preset projections, and proxy/DLP behavior before splitting `services/proxy.rs`, `forwarder.rs`, or `src/config/*Presets.ts`.
3. **Preserve all safety boundaries:** Never introduce `unwrap()`/`expect()` or blocking DB calls into request forwarding; never log credentials, sensitive plaintext, or raw tool inputs in new events or diagnostics.
4. **Required verification gate per milestone** (plus applicable Node helper suites and remote Linux/Windows/macOS/WSL CI):
   ```bash
   pnpm typecheck
   pnpm build:renderer
   pnpm format:check
   pnpm test:unit
   cargo fmt --check --manifest-path src-tauri/Cargo.toml
   cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
   cargo test --manifest-path src-tauri/Cargo.toml
   ```
