# Agent Plugin Architecture: Incremental Migration Plan

> **Status:** Proposal / Execution Plan (not started). Companion execution plan to [Agent plugin architecture](agent-plugin-architecture.md). This document defines the Strangler Fig migration sequence, per-PR boundaries, parallelization lanes, compatibility guards, and merge gates.

## 1. Migration Principles

Migrating 22+ Agents across proxy, connection, model control, history, trash, and security audit cannot be done in a big-bang rewrite. Every milestone follows five operational rules:

1. **Always shippable after every PR:** Core dispatchers run a Strangler Fig facade (`registry first -> legacy fallback`) so migrated and unmigrated Agents coexist cleanly on `main`.
2. **One-line rollback per Agent:** Until legacy cleanup in the final wave, reverting a migrated Agent's single PR (or detaching its facet in `registry.rs`) restores legacy behavior without affecting other Agents.
3. **Freeze contracts before fanning out:** Validate each capability trait against **3 contrasting pilot Agents** (standard CLI, dual-edition Desktop Helper, heavy Bridge/Custom) before migrating the remaining fleet.
4. **Parallelize by exclusive Agent ownership:** Once a capability contract is frozen, each Agent migration owns only `varyai-agents/src/<agent>/` plus one registration line, preventing merge conflicts across parallel branches.
5. **Preserve all invariants at every gate:** Zero `unwrap()`/`expect()` in `proxy/`, zero DB/FS locks in request forwarding, shared-before-extension SQLite lock order, backward-compatible serialization (`glm`, `omp`, legacy aliases, old receipts), and macOS + Windows parity.

---

## 2. Milestone Overview

```text
M0 Baseline & golden compat fixtures
 │
 ▼
M1 Foundation crate (varyai-agent-spec) + AgentFlags + get_agent_manifests
 │
 ▼
M2 Contract freeze (Integration + DefaultModel) + 3-Agent Pilot + Conformance harness
 │
 ├───────────────────────────┬───────────────────────────┐
 ▼                           ▼                           ▼
M3 Wave Migration           M4 History & Dual-Delete    M5 Security Audit Spec
(Integration, Model,        (HistoryRead + Handoff +    (Hot-path DLP + ToolRisk
 Lifecycle, Workers)         SessionTrash engines)       + Offline Correlation)
 │                           │                           │
 └───────────────────────────┴───────────────────────────┘
                             │
                             ▼
M6 WorkspaceAssets + Frontend Manifest/Slots Cutover + Legacy Decommission
```

> M3, M4, and M5 operate on separate capability axes and can overlap once M2 validates the `AgentRegistry` pattern. Within each milestone, per-Agent PRs can run in parallel.

---

## 3. Detailed Milestone Breakdown

### M0 — Baseline & Compatibility Safety Net (1 PR, zero runtime change)

Establish a regression baseline before introducing any new crate or trait.

- **Deliverables:**
  - Add golden serialization & compatibility tests in `varyai-tests` locking current behavior for:
    - All canonical IDs and legacy aliases (`grok` <-> `grokbuild`, `claude_desktop` <-> `claude-desktop`, `qoder-cn` <-> `qoder`, `deepseek_harness`, `t3-code`, `glm`, `omp`).
    - Flat JSON round-trip of proxy takeover flags (`varyai-proxy-core/src/types.rs`) and `VisibleApps` (`src/types.ts`).
    - Existing `agent-connections` receipts and `session-history-trash` visibility-only receipts.
    - Existing `get_agent_connection` / `list_agent_connections` IPC payload shapes.
- **Merge gate:** All required checks (`pnpm typecheck`, `pnpm build:renderer`, `pnpm test:unit`, `pnpm format:check`, `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`) pass on baseline.

---

### M1 — Single Source of Truth (`varyai-agent-spec`, 3 small PRs, zero behavior change)

Introduce the dependency-free spec layer without changing any Agent runtime logic.

| PR | Scope | Files / Crates | Exit Criteria |
| :--- | :--- | :--- | :--- |
| **M1.1** | Create `varyai-agent-spec` with `AgentId`, `AgentLifecycle` (`Active` / `HistoryOnly` / `LegacyReadOnly`), `AgentSpec`, `AgentCapabilities`, `DesktopIdentitySpec`, `GatewayProfileSpec`, `PluginErrorKind`. Add lossless `From`/`TryFrom` bridges to `AppType` and `session_manager::Agent`. | `src-tauri/Cargo.toml`, `crates/varyai-agent-spec/` (**new**), `crates/varyai-backend/src/app_config.rs`, `crates/varyai-backend/src/session_manager/access.rs` | Compiles cleanly; round-trip unit tests prove 1:1 parity with `AppType::all()` and `Agent::ALL`. |
| **M1.2** | Add `AgentFlags` / `AgentMap<T>` with flat-JSON custom serde. Replace fixed 22-field boolean takeover structs behind backward-compatible accessors. | `crates/varyai-agent-spec/`, `crates/varyai-proxy-core/src/types.rs`, `crates/varyai-backend/src/settings.rs` | M0 golden JSON/SQLite fixtures pass byte-for-byte / semantically identically. |
| **M1.3** | Add read-only `get_agent_manifests` IPC command exposing the unified `AgentSpec` list to the renderer, plus a typed frontend hook (`useAgentManifests`) with fallback. | `src-tauri/src/commands/`, `src/lib/api/agentManifests.ts` (**new**) | Manifest parity test confirms frontend `APP_IDS` and capability arrays match backend specs 100%. |

---

### M2 — Contract Freeze & 3-Agent Pilot (4 PRs)

Prove the plugin architecture on **Integration (`ClientIntegrationAdapter`)** and **New-Session Default Model (`DefaultModelAdapter`)** across three maximally different Agent archetypes before scaling out.

| PR | Scope | Ownership Boundary | Exit Criteria |
| :--- | :--- | :--- | :--- |
| **M2.1 (`CORE-1`)** | Define `AgentPlugin`, `ClientIntegrationAdapter`, `DefaultModelAdapter`, `PlatformOps`, and `AgentRegistry`. Create `crates/varyai-agents/`. Add Strangler Fig fallback dispatch in `commands/agent_connections.rs` and `services/agent_connections.rs`. Create parameterized conformance test harness. | `crates/varyai-backend/src/services/agent_connections/`, `crates/varyai-agents/` (**new**), `src-tauri/src/commands/agent_connections.rs`, `crates/varyai-tests/tests/agent_conformance.rs` (**new**) | Empty registry passes all existing tests via legacy fallback; conformance harness compiles and runs. |
| **M2.2 (Pilot A: Standard CLI)** | Build `varyai-agents/src/shared/json_integration.rs`. Migrate **`bosagent`** and **`kimi`** Integration + Default Model into `varyai-agents/src/{bosagent,kimi}/`. | `varyai-agents/src/shared/`, `varyai-agents/src/bosagent/`, `varyai-agents/src/kimi/` | Conformance suite + existing BosAgent/Kimi tests pass; legacy branches for both removed from `agent_connections.rs`. |
| **M2.3 (Pilot B: Dual-Edition + Helper)** | Implement `WorkBuddyFamilyPlugin::new(Edition::China \| Edition::Ai)` covering Integration, `DesktopHelper` Default Model, and Check-in/Subscription extension declarations. | `varyai-agents/src/workbuddy/` | Both China and International editions pass conformance, helper consent/attach, and isolated profile tests with zero cross-edition leakage. |
| **M2.4 (Pilot C: Heavy Bridge)** | Implement `TraeFamilyPlugin::new(Edition::China \| Edition::International)` covering bridge delivery, launch prep, Windows ACL/macOS private directory via `PlatformOps`, and `BackgroundWorker` hook. | `varyai-agents/src/trae/` | Existing TRAE Rust + bridge tests pass; `Edition::parse` special cases removed from `commands/agent_connections.rs`. |

> **Architecture Checkpoint (End of M2):** Review trait ergonomics across Pilots A, B, and C. Adjust trait signatures once here if needed before opening parallel M3 lanes.

---

### M3 — Fleet Migration: Integration, Default Model, Lifecycle & Background Workers

Migrate the remaining Agents in parallel waves, then decommission the old central dispatchers.

| Wave | Agents | Execution Mode | Notes |
| :--- | :--- | :--- | :--- |
| **Wave 3A (Standard CLIs)** | `opencode`, `openclaw`, `hermes`, `pi`, `gemini`, `grokbuild`, `qwen`, `zcode`, `deepseek-harness`, `t3code` | **Parallel** (1–2 Agents per PR) | Assemble from `shared/json_integration.rs`; keep client-specific quirks (e.g., Pi custom provider, Hermes session affinity, Grok profiles) inside each Agent's folder. |
| **Wave 3B (Desktop & Audit-Only)** | `qoder`, `claude-desktop`, `doubaowork` | **Parallel** | `qoder` uses `DesktopHelper` + certificate extension slot; `doubaowork` implements `AuditOnly` integration + `None` for `DefaultModelAdapter`. |
| **Wave 3C (Core Local-Proxy Clients)** | `claude`, `codex` | **Sequential (high traffic)** | Migrate `claude` (including live config + Codex OAuth/Kimi context defaults) and `codex` (including `codex_app_server` as `BackgroundWorker` and proxy diagnostic as extension slot). |
| **Wave 3D (Lifecycle & Decommission)** | All 22+ Agents | **Integrator PRs** | Consolidate `misc_commands/{desktop_apps,agent_versions,agent_updates}.rs` + `agent_connections/desktop.rs` into `ClientLifecycleAdapter`. Delete legacy `match app` arms from `commands/agent_connections.rs`, `services/agent_connections.rs`, `services/provider/live.rs`, and extract remaining Agent workers out of `services/proxy.rs`. |

---

### M4 — Session History Reading, Handoff & Dual-Delete Migration

Refactor `varyai-session-history` into Agent-agnostic engines (`Grant`, pagination, pricing, durable Trash `Phase` state machine, redaction correlator) driven by `HistoryReadAdapter` and `SessionTrashAdapter`.

| Step / Wave | Scope & Agents | Notes |
| :--- | :--- | :--- |
| **M4.1 (Contract Freeze)** | Define `HistoryReadAdapter`, optional `SessionHandoffAdapter`, and `SessionTrashAdapter`. Add Strangler Fig fallback in `access/mod.rs`, `history/mod.rs`, and `trash.rs`. Extend conformance harness with trash staging/restore/purge/crash-recovery tests. | Preserves existing `Phase` enum and legacy visibility-only receipt compatibility. |
| **Wave 4A (Standard JSONL + NativeRecycle)** | `claude`, `pi`, `omp` (`HistoryOnly`), `grokbuild`, `gemini`, `qwen`, `deepseek-harness`, `bosagent` | Build `shared/jsonl_history.rs` + `shared/file_trash.rs`; Grok retains locked-journal `VaryOnly` fallback rule. |
| **Wave 4B (Archive / DeferredBridge / VaryOnly)** | `workbuddy` + `workbuddy-ai` (`DeferredBridge`); `kimi`, `zcode`, `claude-desktop` (`NativeArchive`); `openclaw`, `hermes`, `opencode`, `qoder`, `trae*`, `doubaowork`, `t3code` | Move agent-specific trash title fallbacks (`qoder`, `qwen`, `kimi`) and partial-cache discovery (`doubaowork`) into their respective plugins. |
| **Wave 4C (Paginated Rollouts + Streaming Search)** | `codex` | Encapsulate legacy + paginated rollouts, subagents, `state.db` atomic staging, and bounded-memory streaming search inside `varyai-agents/src/codex/`. |
| **M4.D (Decommission)** | Cleanup | Remove legacy `match agent` blocks from `access/mod.rs`, `history/mod.rs`, `trash.rs`, and `sources/readonly.rs`. |

---

### M5 — Security Audit Spec Unification

Move per-Agent DLP normalization, tool-risk schemas, and audit correlation policies into `SecurityAuditSpec` while strictly upholding hot-path invariants.

| PR | Scope | Verification Focus |
| :--- | :--- | :--- |
| **M5.1 (Hot-Path Request Policy)** | Build immutable `Arc<AuditRegistry>` at startup from `AgentPlugin::security_audit()`. Migrate per-Agent DLP turn extractors (e.g., OpenClaw appended runtime context, Gemini context), fingerprint normalizers, and `proxy/session.rs` session-header extraction & private-header stripping rules. | Benchmark / inspect hot path: zero locks, zero `unwrap()`/`expect()`, zero parameter/header mutation; all existing DLP & reversible-tokenization tests pass. |
| **M5.2 (Tool-Risk Schema & Native Hooks)** | Move hardcoded client tool-schema lists out of `varyai-tool-risk-core` into each plugin's `ToolRiskSpec`. Register native non-proxy channels (`TRAE` `PreToolUse` hooks, `Doubao Work` pre-execution hook + CDP report fallback) declaratively. | Verify bounded 1,024-entry catalog budget, `facts_trusted` enforcement, unknown tools staying `Unknown`, and edition-specific session labels (`trae_cn_`, `trae_`, `t3code_`, `opencode_`, `hermes_`). |
| **M5.3 (Offline Correlation Cutover)** | Update `varyai-session-history/src/history/redactions.rs` to read `AuditCorrelationPolicy` (skew window, headerless rules, fallback indexers like DeepSeek Harness) and scan via `HistoryReadAdapter::recent_entries`. | All redaction-card attribution regressions (OpenClaw, Hermes, Doubao, repeated sessions) pass without `match agent` in `redactions.rs`. |

---

### M6 — Workspace Assets, Frontend Cutover & Legacy Decommission

| PR | Scope | Exit Criteria |
| :--- | :--- | :--- |
| **M6.1 (Workspace Assets Facet)** | Extract optional `WorkspaceAssetsAdapter` for MCP (`claude`, `codex`, `gemini`, `grokbuild`, `opencode`, `hermes`), Skills, Prompts, Profile Bundles, and Provider Import. | `services/mcp.rs`, `services/skill.rs`, and `prompt_files.rs` dispatch through `AgentRegistry`. |
| **M6.2 (Frontend Cutover)** | Replace hardcoded `*_APP_IDS` subsets in `src/config/appConfig.tsx` with `get_agent_manifests` selectors. Split `src/components/agents/AgentConnectionsPage.tsx` into generic capability-driven rows + `AGENT_UI_EXTENSIONS` slot registry. | `pnpm typecheck`, `pnpm build:renderer`, and all Vitest suites pass; adding a mock Agent manifest renders correctly without editing page logic. |
| **M6.3 (Final Cleanup & CI Gate)** | Remove deprecated `AppType` / `session_manager::Agent` duplicates (or keep thin type aliases if external IPC/DB naming requires it), delete dead `APPS` slices, and make `varyai-tests/tests/agent_conformance.rs` a required CI job across Linux, macOS, and Windows. | `rg "match app|match agent"` in engine crates returns zero concrete Agent names; full CI green across all OS targets. |

---

## 4. Per-Agent Rollout Tracker

Track migration completion across the 5 core capability axes per Agent (status starts at `Legacy` for all rows until each PR merges):

| Agent ID | Lifecycle | Integration | Default Model | History Read | Dual-Delete | Security Audit | Target Wave |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :--- |
| `bosagent` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | M2.2 (Pilot A) / 4A |
| `kimi` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | M2.2 (Pilot A) / 4B |
| `workbuddy` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | M2.3 (Pilot B) / 4B |
| `workbuddy-ai` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | M2.3 (Pilot B) / 4B |
| `trae` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | M2.4 (Pilot C) / 4B |
| `trae-intl` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | M2.4 (Pilot C) / 4B |
| `opencode` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | 3A / 4B |
| `openclaw` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | 3A / 4B |
| `hermes` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | 3A / 4B |
| `pi` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | 3A / 4A |
| `gemini` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | 3A / 4A |
| `grokbuild` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | 3A / 4A |
| `qwen` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | 3A / 4A |
| `zcode` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | 3A / 4B |
| `deepseek-harness` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | 3A / 4A |
| `t3code` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | 3A / 4B |
| `qoder` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | 3B / 4B |
| `claude-desktop` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | 3B / 4B |
| `doubaowork` | Active | Legacy | N/A | Legacy | Legacy | Legacy | 3B / 4B |
| `claude` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | 3C / 4A |
| `codex` | Active | Legacy | Legacy | Legacy | Legacy | Legacy | 3C / 4C |
| `omp` | HistoryOnly | N/A | N/A | Legacy | Legacy | N/A | 4A |
| `glm` | LegacyReadOnly | N/A | N/A | N/A | N/A | Legacy | M1.1 (Spec only) |

---

## 5. Verification & Acceptance Contract

Every migration PR must satisfy the repository verification contract before merging:

1. **Local checks on final tree:**
   ```bash
   pnpm typecheck
   pnpm build:renderer
   pnpm test:unit
   pnpm format:check
   cargo fmt --check --manifest-path src-tauri/Cargo.toml
   cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
   cargo test --manifest-path src-tauri/Cargo.toml
   ```
2. **Conformance suite:** Every migrated Agent must pass the parameterized `agent_conformance` tests using isolated temporary directories, in-memory SQLite, and dynamic loopback ports (never binding `127.0.0.1:15722` or launching/replacing the user's installed app).
3. **Cross-platform CI:** Backend acceptance requires passing Linux, Windows, and macOS CI jobs (plus Windows-to-WSL2 where applicable).
4. **Separate native acceptance:** Passing synthetic conformance tests proves architectural equivalence and regression safety; live native-client verification on macOS and Windows remains recorded separately in [Agent feature coverage](../qa/agent-feature-coverage.md).
