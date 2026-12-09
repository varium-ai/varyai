# Agent feature coverage

## Codex dual-mode connection and sign-in preservation (2026-12-08)

Restores dual-mode Codex projection on macOS and Windows so connecting Vary AI never makes a signed-in Codex session appear logged out, while signed-out, API-key-only, `ephemeral`, custom-provider, and quota-exhausted (`codex_used_up`) sessions continue using standalone `model_provider = "varyai"` without `requires_openai_auth`. Unifies ChatGPT sign-in detection across `services::intent_routing::client` and `proxy::intent::native::signed_in`, distinguishes macOS Keychain `errSecItemNotFound` (`44`) from unreadable/unavailable storage, and respects `features.secret_auth_storage` (default `true` on Windows, `false` on macOS).

| Agent ID | Entry points and native adapter | Runtime and UI behavior | Verification status |
| --- | --- | --- | --- |
| `claude` | Independent Agent connection adapter and UI | Unchanged: does not read or write `~/.codex/config.toml` or `requires_openai_auth` | Registry and source audit; existing suites unchanged |
| `claude-desktop` | Independent Agent connection adapter and UI | Unchanged: does not read or write `~/.codex/config.toml` or `requires_openai_auth` | Registry and source audit; existing suites unchanged |
| `codex` | Shared Codex connection writer (`services::intent_routing::client`), native gateway (`proxy::intent::native::signed_in`), `services::proxy` unified activation, and `codex_app_server` reload watcher on macOS and Windows (CLI and desktop) | Signed-in ChatGPT sessions with available quota keep built-in `openai` + `openai_base_url` + `requires_openai_auth = true` on `[model_providers.varyai]`; signed-out, API-key, `ephemeral`, custom-provider, and `codex_used_up` sessions use standalone `model_provider = "varyai"` + local catalog without `requires_openai_auth`; `v0.4.49`–`v0.5.5` forced-gateway receipts upgrade back to native mode on refresh; `auto` logout with absent Keychain item and absent `auth.json` exits native mode cleanly; credentials are never rewritten | Synthetic unit and unified proxy regressions on macOS; native installed Codex desktop/CLI and Windows CI acceptance pending |
| `gemini` | Independent Agent connection adapter and UI | Unchanged: does not read or write `~/.codex/config.toml` or `requires_openai_auth` | Registry and source audit; existing suites unchanged |
| `grokbuild` | Independent Agent connection adapter and UI | Unchanged: does not read or write `~/.codex/config.toml` or `requires_openai_auth` | Registry and source audit; existing suites unchanged |
| `opencode` | Independent Agent connection adapter and UI | Unchanged: does not read or write `~/.codex/config.toml` or `requires_openai_auth` | Registry and source audit; existing suites unchanged |
| `openclaw` | Independent Agent connection adapter and UI | Unchanged: does not read or write `~/.codex/config.toml` or `requires_openai_auth` | Registry and source audit; existing suites unchanged |
| `hermes` | Independent Agent connection adapter and UI | Unchanged: does not read or write `~/.codex/config.toml` or `requires_openai_auth` | Registry and source audit; existing suites unchanged |
| `pi` | Independent Agent connection adapter and UI | Unchanged: does not read or write `~/.codex/config.toml` or `requires_openai_auth` | Registry and source audit; existing suites unchanged |
| `workbuddy` | Independent Agent connection adapter and UI | Unchanged: does not read or write `~/.codex/config.toml` or `requires_openai_auth` | Registry and source audit; existing suites unchanged |
| `workbuddy-ai` | Independent Agent connection adapter and UI | Unchanged: does not read or write `~/.codex/config.toml` or `requires_openai_auth` | Registry and source audit; existing suites unchanged |
| `qoder` | Independent Agent connection adapter and UI | Unchanged: does not read or write `~/.codex/config.toml` or `requires_openai_auth` | Registry and source audit; existing suites unchanged |
| `doubaowork` | Independent Agent connection adapter and UI | Unchanged: does not read or write `~/.codex/config.toml` or `requires_openai_auth` | Registry and source audit; existing suites unchanged |
| `trae` | Independent Agent connection adapter and UI | Unchanged: does not read or write `~/.codex/config.toml` or `requires_openai_auth` | Registry and source audit; existing suites unchanged |
| `trae-intl` | Independent Agent connection adapter and UI | Unchanged: does not read or write `~/.codex/config.toml` or `requires_openai_auth` | Registry and source audit; existing suites unchanged |
| `kimi` | Independent Agent connection adapter and UI | Unchanged: does not read or write `~/.codex/config.toml` or `requires_openai_auth` | Registry and source audit; existing suites unchanged |
| `qwen` | Independent Agent connection adapter and UI | Unchanged: does not read or write `~/.codex/config.toml` or `requires_openai_auth` | Registry and source audit; existing suites unchanged |
| `zcode` | Independent Agent connection adapter and UI | Unchanged: does not read or write `~/.codex/config.toml` or `requires_openai_auth` | Registry and source audit; existing suites unchanged |
| `deepseek-harness` | Independent Agent connection adapter and UI | Unchanged: does not read or write `~/.codex/config.toml` or `requires_openai_auth` | Registry and source audit; existing suites unchanged |
| `glm` | Historical non-managed ID (`APP_IDS` only) | Unchanged: no managed connection adapter | Registry audit |
| `t3code` | Isolated `t3code` Codex home under `userdata/settings.json` (`services::agent_connections::t3code`) | Unchanged: keeps an isolated VaryAI `homePath` alongside personal provider instances without touching `~/.codex` | Registry and source audit; existing suite unchanged |

Verification on the working tree over `af5ce548` (macOS 15.3.1 x86_64, Rust 1.98.1, Node 24.11.0, pnpm 10.12.3):

- Passed: `pnpm typecheck`, `pnpm format:check`, `pnpm build:renderer`, `cargo fmt --check --manifest-path src-tauri/Cargo.toml`, `cargo check --manifest-path src-tauri/Cargo.toml`, `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`, targeted Codex dual-mode suite (`services::intent_routing::client::`, `proxy::intent::native::`, `services::proxy::tests::codex_unified_`: 203 passed, 0 failed), and `tests/config/agentFeatureCoverage.test.ts` (1 passed).
- Full `pnpm test:unit` (5,419 passed; the single failure was the initial table-row check in `tests/config/agentFeatureCoverage.test.ts`, fixed and re-verified passing).
- Full `cargo test --lib --manifest-path src-tauri/Cargo.toml`: 8,260 passed, 33 ignored, 2 pre-existing unrelated failures (`proxy::intent::replay_tests::codex_new_conversations_forward_optional_and_unobserved_state_intact` from pre-existing uncommitted `prompt_cache_key` injection in `proxy/intent/mod.rs`, and `proxy::qoder_codec::tests::qoder_installed_runtime_decodes_redacts_and_resigns_large_native_payload` from host Qoder CN SDK version).
- Integration `cargo test --test '*' --no-fail-fast --manifest-path src-tauri/Cargo.toml -- --test-threads=1`: all non-`profile_bundle` suites passed (including `provider_service` 44/44, `mcp_commands` 23/23, `proxy_commands` 2/2, `skill_sync` 7/7); `profile_bundle` had 30 passed and 3 pre-existing unrelated Qwen failures (`added_agents_apply_and_undo_through_their_real_configuration_adapters`, `profiles_capture_only_the_current_supplier_for_clients_with_one_selection`, `supported_file_based_agents_apply_as_one_bundle_and_undo_together`).
- Native installed Codex desktop/CLI testing, Windows execution, and remote CI acceptance remain pending.

## December 4 open tracker follow-up

| Agent inventory | Entry points and behavior under review | Verification |
| --- | --- | --- |
| TRAE China, TRAE International | Shared native model bridge for connecting and disconnecting. Wake the edition worker on connection changes. Reuse the initial catalog until a mutation, persist ownership before renames, and verify deletions against a fresh native list. | Native-service fixtures for both editions. Large-catalog timing on the affected machines remains pending. |
| T3 Code, DeepSeek Harness | Agent directory and history installation checks on macOS and Windows. Recognize a standalone CLI and distinguish it from a launchable desktop application. | CLI-only and desktop fixtures. Native Windows acceptance pending. |
| Codex, WorkBuddy China, WorkBuddy AI, DeepSeek Harness | Session cost from recorded billing or priceable usage. | Existing billing fixtures; session-specific acceptance requires its usage and price data. |
| TRAE China | Local check-in receipts across account refresh and day rollover. | Existing calendar regression. |
| Doubao Work | Read the installed macOS bundle identity. Windows also checks the registered DoubaoWork.exe App Path and localized installer titles. | Native macOS bundle metadata and synthetic Windows registration, stale-file and consumer-app fixtures. The affected installation remains unverified. |
| Claude Code, Claude Desktop, Codex, Gemini, Grok Build, OpenCode, OpenClaw, Hermes, Pi, WorkBuddy China and international, Qoder CN, TRAE China and international, Kimi Code, Qwen Code, ZCode, DeepSeek Harness, T3 Code | New smart groups prefer a distinct easy-task model over a cheaper alias of the hard-task model. Agent-specific forwarding and timeout policy continue to use the saved group. | Template fixtures and existing per-Agent routing matrix. |
| Doubao Work, historical GLM, history-only oh-my-pi | No selectable smart group in these management entries. | Inventory review. |

Local verification used the working tree based on `ca2856ae` on macOS 26.6.2 arm64, Node 22.12.0 and Rust 1.98.1. Type checking, renderer build, formatting, the production dependency audit, Cargo check and Clippy passed. Vitest passed 5,338 tests, the Node helper suites passed 167, and Cargo passed 8,244 library tests and 167 additional tests with 33 library tests ignored. Both installation IPC modes returned present for the installed T3 Code, DeepSeek Harness and Doubao Work on this Mac. The 177-model fixtures measured at most two ownership writes per reconnect in each TRAE edition, down from 178. This count measures local storage writes. Wall-clock latency with the reporter's model catalog and native Windows installations still require retesting.

## Local daily check-in history

Inventory cross-checked against `APP_IDS`, the backend connection registry, and the history-only IDs. The date window and named account come from each reward adapter. The timestamp records when Vary AI confirmed the check-in on this device.

| Agent | Entry point and native adapter | Runtime and Agent UI | Verification scope |
| --- | --- | --- | --- |
| WorkBuddy China | WorkBuddy reward card, native desktop login and independent browser grants, official status and claim endpoints | Save validated daily confirmations by account. Render local dates alongside any official calendar. Keep UTC+8 dates and the official campaign total. | Loopback claims and refresh, legacy receipt, rollover, account changes and missing official dates. |
| Doubao Work | Doubao reward card, official desktop SDK through the connected bridge and its native account selector | Save confirmations for the selected account. Render seven UTC+8 dates and retain the official continuous-day summary. | Synthetic native bridge, account switching and automatic claims, legacy receipt, reopen and calendar rendering. |
| Qoder CN | Qoder reward card, macOS native login or independent browser grant, official daily benefit window | Keep locally confirmed 10:00 UTC+8 window dates and add observation timestamps. Retain earlier date-only records. | Synthetic window and identity tests, persistence and renderer regressions. |
| TRAE CN | TRAE reward card and connected native credits IPC | Keep local date history and add observation timestamps for explicit UTC+8 daily confirmations. Retain earlier date-only records. | Synthetic IPC and day-boundary tests, persistence and renderer regressions. |
| ZCode | Native login and marketing gift-plan claim | Existing receipt stores claim or confirmation time for a specific offer. A gift plan has no daily date contract. | Reward offer and receipt regressions. |
| WorkBuddy AI, TRAE International | Separate desktop editions | No daily reward adapter is registered for either edition. Each has its own account and connection. | Registry audit. |
| Claude Desktop, Claude Code CLI, Codex desktop and CLI, Gemini CLI, Grok Build, OpenCode, OpenClaw, Hermes, Pi, Kimi Code, Qwen Code, DeepSeek Harness, T3 Code, legacy GLM, history-only oh-my-pi | Registered desktop, CLI or history entry points | No claim-based daily reward adapter is registered. | Registry audit. |

The same persistence and calendar code is used on macOS and Windows. The existing native connection and authorization requirements apply to each adapter. Native claim verification and Windows execution are tracked separately from synthetic tests.

Verification on macOS 26.6.2 arm64 used the working tree based on `7ae4f7c8`, Node 20.20.2, pnpm 10.12.3, and Rust and Cargo 1.98.1.

- The 75 focused renderer tests, type check, renderer build, formatting checks, helper suites, and production dependency audit passed. The two full renderer runs each had a different packaging-test failure. The macOS notarization and Windows cross-release test files passed separately.
- Cargo check, Clippy, and the full Cargo test command passed. The Rust library suite passed 8,242 tests with 33 ignored. The integration suite passed 167 tests and both macOS harness checks.
- A native WorkBuddy status query verified that a confirmation with a missing official calendar writes the date into an isolated local store. The existing local Vary AI store also contained the current day's confirmation. Native claims, other Agents' native sessions, Windows execution, and remote CI remain unverified.


## Managed desktop package installation and updates (`agent_packages` / `install_desktop_agent`)

The desktop installer and updater (`get_desktop_agent_installers`, `install_desktop_agent`, `update_desktop_agent`, `get_agent_versions`) query `/api/v1/agent-packages/latest` on `VARYAI_AGENT_PACKAGES_BASE_URL` (default `https://www.varyai.net`), verify SHA-256 over `Range`-resumed `GET` downloads, enforce hardcoded official publisher identities (`TeamIdentifier` / `CFBundleIdentifier` on macOS, `AppxManifest.xml` `PublisherId` + `Get-AuthenticodeSignature` on Windows), and install without auto-launching so Vary AI routing can be enabled before first launch. Four-segment Windows MSIX versions (`A.B.C.D`) are supported in both `compare_semver` (Rust) and `compareVersions` (TypeScript). When the backend manifest is unavailable, installation retains official website fallback.

| Agent IDs | Entry point and runtime | Behavior | Verification |
| --- | --- | --- | --- |
| `claude-desktop`, `codex` (desktop) | `get_desktop_agent_installers`, `install_desktop_agent`, `update_desktop_agent`, `get_agent_versions`; `AgentInstallDialog` in Tools | Fetches mirrored manifest on macOS (`darwin/universal` `.dmg`) and Windows (`win32/{x64,arm64}` `.msix`), verifies SHA-256 and publisher signature (`Q6L2SF6YDW` / `pzs8sxrjxfjjc` for Claude Desktop; `2DC432GLL2` / `2p2nqsd0c76g0` for Codex), installs to `/Applications` or `~/Applications` (macOS) or via `Add-AppxPackage` (Windows), and falls back to official website when unavailable. | Synthetic Rust tests (`agent_packages::tests` manifest validation + loopback `Range` resume + SHA-256 mismatch; `agent_updates::windows::tests` `PublisherId` + MSIX archive + Authenticode parser) and Vitest renderer tests (`AgentUpdates.test.tsx` install progress, fallback, failure codes; `version.test.ts` 4-part versions). Live macOS/Windows native installation and live Windows CI acceptance remain pending. |
| `claude`, `gemini`, `grokbuild`, `opencode`, `openclaw`, `hermes`, `pi`, `qwen` | CLI lifecycle (`runToolLifecycleAction`, `get_tool_versions`) | Unchanged; CLI installation and update paths continue using package managers / official CLI installers (`codex` CLI install remains website/CLI-repair only when desktop manifest is absent; CLI repair unaffected). | Existing `AgentUpdates.test.tsx` CLI tests and Rust `tool_lifecycle` tests. |
| `workbuddy`, `workbuddy-ai`, `qoder`, `doubaowork`, `trae`, `trae-intl`, `kimi`, `zcode`, `deepseek-harness`, `t3code`, historical `glm` | Existing desktop/CLI discovery and macOS desktop updater (`agent_updates.rs`) | Unchanged; existing macOS feeds (`workbuddy`, `qoder`, `doubaowork`, `trae`, `trae-intl`, `kimi`, `zcode`, `deepseek-harness`) and website fallback behavior remain untouched (`install_desktop_agent` returns `unsupported`). | Existing `agent_updates::tests` and `AgentUpdates.test.tsx` suites. |

Windows MSIX identity verification covers these install and update paths in Tools/Agent:

| Agent | Native adapter and UI outcome | Verification scope |
| --- | --- | --- |
| `claude-desktop` | Decode the manifest publisher before comparing the Windows publisher ID. A matching identity proceeds to Authenticode verification. | Escaped publisher quotes and a mismatched publisher in synthetic MSIX archives. |
| `codex` (desktop) | The shared parser accepts the plain publisher attribute. Invalid identities surface the existing verification error. | Codex archive and signer regressions. |

macOS uses the DMG verifier. The remaining directory, CLI and historical entries in the matrix use separate install paths. On Windows x64, a read-only check of the published Claude Desktop 18.35363.0.0 package matched the catalog SHA-256 and returned a valid Anthropic Authenticode signature. The revised parser computed `pzs8sxrjxfjjc` from its embedded manifest. Native installation on both platforms remains unverified for this change.

### Windows MSIX UAC elevation

| Agent | Entry point and native adapter | Runtime and UI | Verification |
| --- | --- | --- | --- |
| Claude Desktop (`claude-desktop`) | Tools install and desktop update use the verified Windows x64/arm64 MSIX adapter. macOS uses the existing DMG adapter. | Windows requests UAC before the first `Add-AppxPackage` call. Tools keeps the installation pending until the elevated process completes and uses the existing failure message. | Synthetic failure and package validation cases. Native install/update, UAC and Windows CI pending. |
| Codex Desktop (`codex`) | Tools install and desktop update use the verified Windows x64/arm64 MSIX adapter. macOS uses the existing DMG adapter. | Same Windows UAC rules as Claude Desktop. Existing version detection and UI status apply. | Synthetic failure and package validation cases. Native install/update, UAC and Windows CI pending. |
| Claude Code (`claude`), Codex CLI, `gemini`, `grokbuild`, `opencode`, `openclaw`, `hermes`, `pi`, `qwen` | Tools CLI lifecycle adapters on supported platforms. | CLI install, repair and update do not run the MSIX adapter. | Existing CLI lifecycle and renderer regressions. |
| `workbuddy`, `workbuddy-ai`, `qoder`, `doubaowork`, `trae`, `trae-intl`, `kimi`, `zcode`, `deepseek-harness`, `t3code`, historical `glm` | Existing desktop/CLI discovery, updater and vendor website entry points on supported platforms. | These IDs do not enter the managed MSIX adapter. | Existing desktop/CLI regressions and managed installer allowlist. |

## One-time operation feedback in Tools/Agent

The full directory and compact list use the application's Sonner toaster for one-time install, repair and website results, not a history of messages above the list. An operation finishing after navigation should notify once, without replay on return. Download progress, consent, ongoing connection health and actionable update reports remain in context. This changes presentation only; no native adapter, command, protocol or platform eligibility changes.

| Agent IDs | Entry point / native runtime | Renderer verification scope |
| --- | --- | --- |
| `claude-desktop`, `codex` desktop | Signed DMG / MSIX installer or official website | Each concurrent attempt has its own completion; success, cancellation, safe failure reason, or unverified presence. |
| `claude`, `gemini`, `grokbuild`, `opencode`, `openclaw`, `hermes`, `pi`, `qwen`; `codex` CLI repair | Existing CLI lifecycle command and post-install probe | Verified install or repair, preflight, failure and missing runtime messages. |
| `workbuddy`, `workbuddy-ai`, `qoder`, `doubaowork`, `trae`, `trae-intl`, `kimi`, `zcode`, `deepseek-harness`, `t3code` | Official website shortcut | Browser-open result reports the handoff, not a successful installation. |
| `glm` (legacy), `omp` (history only) | No install or connection row | Not applicable. |

Desktop launch/restart failures use the same toast surface wherever the existing action is available; they no longer replace connection health as described in the [earlier status-line test report](2026-11-18-agent-status-line-feedback.md). The install fixtures exercise all 20 managed IDs and both overlapping signed-package installs, including completion away from the page and no replay on return. Connection fixtures exercise launch/restart with simulated macOS and Windows in both directory layouts. These renderer tests do not establish native installer, launch or Windows/macOS visual acceptance.

## Independent install rows in Tools/Agent

Inventory: [renderer directory](../../src/config/appConfig.tsx) and [backend connection registry](../../src-tauri/src/services/agent_connections.rs). The full directory and compact list share the install controls. An install must guard its own row, not disable the other missing tools. No new distribution channels are introduced.

| Agent IDs | Install entry / native adapter | Behavior to verify on macOS and Windows |
| --- | --- | --- |
| `claude-desktop`, `codex` (desktop) | Manifest-backed DMG / MSIX installer | Independent progress and Stop actions for simultaneous downloads; stopping one must leave the other running. Duplicate starts blocked until the previous task settles. No Stop action during final installation. |
| `claude`, `gemini`, `grokbuild`, `opencode`, `openclaw`, `hermes`, `pi`, `qwen`; Codex CLI repair | Existing CLI lifecycle commands | Consent and duplicate protection remain local to the tool; shared package-manager writes retain their native serialization. No download Stop action for an external CLI installer. |
| `workbuddy`, `workbuddy-ai`, `qoder`, `doubaowork`, `trae`, `trae-intl`, `kimi`, `zcode`, `deepseek-harness`, `t3code` | Product websites, also used for desktop tools without an eligible manifest | Install shortcuts remain available while another tool downloads. Vary cannot stop a download managed by a browser. |
| `glm` (legacy), `omp` (history only) | No managed install row | No new install, update or Stop action. |

Mid-download interruption uses this same matrix. For `claude-desktop` and `codex` desktop, both the DMG and MSIX adapters must retain the current private temporary file, offset and verification state while waiting for Resume or Stop. Both directory layouts should show retained bytes instead of a live rate; neither resuming nor cancelling should start another install or affect another Agent. CLI installs, external website downloads, legacy IDs, unsupported platforms and unattended updates have no interactive retry. Verification targets: a stalled loopback transport, exact Range continuation and final checksum, cancel while interrupted, and per-Agent renderer controls. This is session-only, not a persistent download cache.

Resume verification on the working tree over `204d3376` (macOS 15.3.1 arm64, Node 24.11.0, pnpm 10.12.3, Rust 1.98.1): typecheck, formatting, renderer build, 5,351 Vitest tests, production dependency audit, Cargo fmt, Cargo check and strict Clippy passed. Seven standalone downloader tests compiled from the repository module passed, including timeout with byte-exact Range continuation, full replacement when the server ignores Range, final checksum, and cancellation while waiting. Full Cargo library builds were stopped to preserve disk space; no full library or integration-test result. The installed Qoder codec helper fixture still failed with `qoder_codec_unavailable`; other development helper checks passed. No native installer or Windows CI acceptance is claimed.

Download readout coverage follows the same inventory. In both directory layouts, the `claude-desktop` and `codex` desktop rows use the existing DMG and MSIX byte counters to show downloaded size / package size and a per-attempt transfer rate. The renderer should show an unknown total as a dash, fall to zero speed on a stall, and remove the readout during verification and installation. The CLI, browser and non-managed entries above have no in-app byte stream. No native command, package validation, consent, cancellation or fallback behavior changes. Verification targets are synthetic progress events and concurrent installer rows; native macOS and Windows UI acceptance is separate.

Download readout checks (working tree over `204d3376`, macOS 15.3.1 arm64, Node 24.11.0, pnpm 10.12.3, Rust 1.98.1): typecheck, renderer build, formatting, all 5,351 Vitest tests and the production audit passed. Cargo check, fmt and strict Clippy passed; the library test build was stopped to preserve disk space, so library and integration tests were not verified. The development helper checks passed except for the installed Qoder codec fixture (`qoder_codec_unavailable`). No native installer was run on either platform.

Renderer verification on macOS 15.3.1 arm64 (working tree based on `5ebf29fe`, Node 24.11.0, pnpm 10.12.3): both directory layouts kept the other 19 managed rows enabled while Claude Desktop was downloading. In separate runs for Claude Desktop and Codex as the stopped task, overlapping downloads survived remount, a rejected Stop request could be retried, and delayed progress from a cancelled attempt did not affect a new download. All 115 install and update component tests passed. Four downloader module tests also passed on this host with Rust 1.98.1, compiling the unmodified module as a test crate against cached dependencies. Loopback tests exercised stopping before headers and during a stalled response body, plus retrying a truncated response with Range and verifying its checksum. The manifest fixture checked package identities and URLs. These tests do not replace the full Tauri build or native platform acceptance; no live package was installed on macOS or Windows.

## Codex desktop-only installation detection

Tools/Agent directory presence (`get_agent_installations(false)`) and startup eligibility (`is_agent_installed`) now require Codex Desktop (`Codex.app` / `com.openai.codex` on macOS; classic `Codex\Codex.exe`, Uninstall entries, and Store MSIX `OpenAI.Codex_*_2p2nqsd0c76g0` on Windows) instead of treating standalone `codex` CLI executables or `~/.codex/config.toml` / `$CODEX_HOME/config.toml` as installed. Conversation History (`get_agent_installations(true)`) preserves `codex` CLI executable detection via `history_cli_tool`.

| Agent IDs | Entry point and runtime | Detection behavior | Verification |
| --- | --- | --- | --- |
| `codex` | `get_agent_installations(false)` and `is_agent_installed` on macOS (`desktop_apps::find`) and Windows (`desktop_apps::windows::detect`); Conversation History `get_agent_installations(true)` | Tools/Agent and startup checks detect Codex Desktop only and ignore `codex` CLI binaries, `~/.codex/config.toml`, `$CODEX_HOME/config.toml`, and non-Codex `ChatGPT.app`; Conversation History continues detecting executable `codex` CLI binaries. | Rust unit tests (`codex_installation_checks_desktop_only_while_history_keeps_cli_executable` and `agent_installation_tests`) on macOS; Windows CI and live Windows desktop acceptance pending. |
| `claude`, `claude-desktop`, `gemini`, `grokbuild`, `opencode`, `openclaw`, `hermes`, `pi`, `workbuddy`, `workbuddy-ai`, `qoder`, `doubaowork`, `trae`, `trae-intl`, `kimi`, `qwen`, `zcode`, `deepseek-harness`, `t3code`, historical `glm`, external `omp` | Existing desktop, CLI, and config-presence checks | Unchanged across both Tools/Agent (`get_agent_installations(false)` / `is_agent_installed`) and Conversation History (`get_agent_installations(true)`). | Existing `agent_installation_tests` and `desktop_apps` suites on macOS; Windows CI pending. |

## Windows DoubaoWork installation detection

Windows desktop presence and version detection (`desktop_apps::windows::detect` and `registered_executables`) now recognize the official ByteDance Saman installer layout (`%LOCALAPPDATA%\DoubaoWork\Application\DoubaoWork.exe`, `%ProgramFiles%\DoubaoWork\Application\DoubaoWork.exe`, custom `InstallLocation`/`UninstallString` directories containing `Application\DoubaoWork.exe`, localized `DisplayName` values such as `豆包工作` / `豆包工作版` / `DoubaoWork`, and quoted `DisplayIcon` paths containing `,0`), while still rejecting the consumer Doubao desktop client (`豆包` / `Doubao`). macOS already discovers DoubaoWork by bundle identifier `com.work.pc.doubao`.

| Agent IDs | Entry point and runtime | Detection behavior | Verification |
| --- | --- | --- | --- |
| `doubaowork` | `get_agent_installations` / `get_agent_versions` via `desktop_apps::windows::detect` (Windows) and `desktop_apps::find` (macOS) | Detects `%LOCALAPPDATA%\DoubaoWork\Application\DoubaoWork.exe`, flat `DoubaoWork\DoubaoWork.exe`, and `豆包工作` / `DoubaoWork` Uninstall entries; rejects consumer `豆包` / `Doubao`. | Rust unit test `doubaowork_detects_application_subdir_local_appdata_and_chinese_registrations` on macOS. Live Windows host and Windows CI acceptance pending. |
| `claude`, `claude-desktop`, `codex`, `gemini`, `grokbuild`, `opencode`, `openclaw`, `hermes`, `pi`, `workbuddy`, `workbuddy-ai`, `qoder`, `trae`, `trae-intl`, `kimi`, `qwen`, `zcode`, `deepseek-harness`, `t3code`, historical `glm` | Existing Windows and macOS discovery adapters | Unchanged; quoted `DisplayIcon` `,0` parsing also benefits all Windows desktop entries without weakening rejection of invalid paths. | Existing `desktop_apps::windows::tests` and `agent_versions::tests` suites on macOS; Windows CI pending. |

## Desktop launch and restart diagnostic logging

Desktop launch and restart operations (`restart_agent_connection`, `desktop::restart`, `desktop::restart_manual`) share structured, sanitized `[DesktopRestart]` logging across macOS and Windows and distinct `operation.rs::safe_reason` codes (`restart_failed`, `restart_changed`, `restart_blocked`, `restart_quit_failed`, `restart_open_failed`, `model_control_consent`, `model_control_unavailable`). Background polling (`state`, `launched_since`, `running_executable`) uses non-verbose discovery so routine checks do not emit probe failures. All logged fields omit file paths, command lines, usernames, window titles, and raw errors.

| Agent IDs | Entry point and runtime | Diagnostic logging behavior | Verification |
| --- | --- | --- | --- |
| `claude-desktop`, `workbuddy`, `workbuddy-ai`, `codex`, `qoder`, `trae`, `trae-intl`, `doubaowork`, `kimi`, `zcode`, `deepseek-harness`, `t3code` | `desktop::restart` / `desktop::restart_manual` on macOS (`NSRunningApplication` / `/usr/bin/open`) and Windows (`windows::native` Win32/NTSTATUS probes and `ShellExecuteW`) | Emits phase-level `[DesktopRestart]` warnings (Win32 `GetLastError()`, `ShellExecuteW` return code, `NTSTATUS` hex, `CommandLineToArgvW`/token bounds, process/root counts, macOS `open`/AppKit exit status) only during explicit launch/restart/recovery runs, plus distinct `operation.rs` failure reasons. | Rust unit tests on macOS cover `safe_reason`, `main_process_failure_summary`, restart phase error mapping, and `supports_restart` parity. Windows native compilation/runtime verification and live macOS/Windows desktop execution remain pending Windows CI and native acceptance. |
| `claude`, `gemini`, `grokbuild`, `opencode`, `openclaw`, `hermes`, `pi`, `qwen`, historical `glm` | CLI/gateway Agents (`supports_restart == false`) | Rejected early with `agentConnections.restartUnsupported` (`reason=unsupported` in `operation.rs`). | Rust unit tests verify `supports_restart == false` and `restartUnsupported` on `restart_manual` / `restart`. |

## Desktop launch model-control short-circuit (`launch_model_control`)

`model_control::Manager::launch_model_control` checks `model_control::supports(app)` before calling `model_control_status(app)` so desktop cold launch (`open_installed`) and restart (`launch`) for non-model-control Agents proceed to native executable launch on Windows and macOS instead of failing with `agentConnections.failed` inside `control_dir`.

| Agent IDs | Entry point and runtime | Behavior | Verification |
| --- | --- | --- | --- |
| `claude-desktop`, `codex` (classic and Store), `trae`, `trae-intl`, `doubaowork`, `kimi`, `zcode`, `deepseek-harness`, `t3code` | `model_control::launch` called from Windows `windows::native` (`open_installed`, `launch`) and macOS `desktop` (`open`) | `launch_model_control` returns `Ok(false)` before reading `control_dir`, letting native launch proceed (`ShellExecuteW` / `launch_package` on Windows, `/usr/bin/open` on macOS). | Rust unit test `launch_model_control_returns_false_for_all_non_model_control_agents` on macOS; Windows compilation/runtime and live Windows desktop launch verification pending Windows CI and native acceptance. |
| `workbuddy`, `workbuddy-ai`, `qoder` | `model_control::launch` (`supports(app) == true`) | Unchanged: checks `status.authorized && status.pending` before spawning the model-control helper. | Existing `model_control` unit tests on macOS; Windows CI and live desktop acceptance pending. |
| `claude`, `gemini`, `grokbuild`, `opencode`, `openclaw`, `hermes`, `pi`, `qwen`, historical `glm` | CLI/gateway Agents (`supports(app) == false`, `supports_restart == false`) | `launch_model_control` returns `Ok(false)`; desktop restart remains unsupported. | Verified in `launch_model_control_returns_false_for_all_non_model_control_agents`. |

## WorkBuddy edition names in the Agent list

The tray and main Agent lists share localized names on macOS and Windows. Only display text changes; native adapters, connection IDs, routing and model summaries are unchanged.

| Agent IDs | List label | Verification scope |
| --- | --- | --- |
| `workbuddy` (domestic) | WorkBuddy | Four runtime locales; native tray visuals unverified. |
| `workbuddy-ai` (international) | WorkBuddy AI | Four runtime locales; native tray visuals unverified. |
| `claude`, `claude-desktop`, `codex`, `gemini`, `grokbuild`, `opencode`, `openclaw`, `hermes`, `pi`, `qoder`, `doubaowork`, `trae`, `trae-intl`, `kimi`, `qwen`, `zcode`, `deepseek-harness`, `t3code`, historical `glm` | Unchanged | No new label or native verification required. |

## Conversation History trash and gateway identity (2026-12-03)

This matrix covers the 20 managed Agent IDs and the separately supported oh-my-pi history ID. GLM is a legacy accounting identifier. Conversation History excludes it from source selection, grants, gateway observations and trash. The Agent dropdown and the local permission dialog share the same installed-client list, sorted by display name. Each managed ID uses its registered Agent logo in the project filter, the selected value, and both native and gateway-only conversation cards. Grok maps to Grok Build. The separate oh-my-pi entry uses its own logo. The installation probe checks desktop applications and CLI executables, including the separate oh-my-pi CLI. Read permission, local directory presence and historical gateway traffic do not affect filter eligibility. The global permission switch applies to every entry below. Fresh devices automatically bind readable local stores when Conversation History opens. Turning off an Agent persists across a global pause or restart. Legacy installations keep their previously granted homes. A moved home requires a new binding. The permission panel reports observed page counts and marks incomplete counts with a plus sign. The native trash column describes Vary’s behavior for newly trashed sessions. Each gateway entry requires an admitted observation with a client-supplied conversation ID. With a matching granted native row, the renderer can join its metadata using the device-scoped key. Without a match the row offers gateway metadata and gateway trash/restore. Missing or ambiguous IDs produce no gateway row. [Renderer inventory](../../src/config/appConfig.tsx) · [Backend IDs and gateway mapping](../../src-tauri/src/session_manager/access/mod.rs) · [Upstream trash decision and call path](../research/magpie-session-sources.md#trash-policy-at-magpie-main-2026-12-03)

| History ID | Client and native source | Native file trash policy | Gateway identity for the history projection |
| --- | --- | --- | --- |
| `claude` | Claude Code CLI, including a desktop Code-tab file owned by Claude | Eligible for an owned writable session | Claude Code session header or explicit metadata |
| `codex` | Codex CLI and desktop rollouts | Eligible for an owned writable rollout | Thread/session ID |
| `claude-desktop` | Desktop Code and Cowork indexes in both product profiles, embedded Cowork transcripts, and exact CLI-ID links under a separate Claude Code grant. Ordinary Chat requires identified gateway evidence | No standalone desktop file trash | Explicit desktop thread or session ID |
| `gemini` | Gemini CLI local JSON snapshots and JSONL journals | Move transcript and owned artifacts | Explicit session ID |
| `grok` | Grok Build CLI | Eligible for an owned writable session | `grokbuild` gateway, Grok conversation header or session header |
| `opencode` | OpenCode CLI/desktop, SQLite or legacy files | No. Upstream offers Forget when the CLI is missing | OpenCode session header or explicit session metadata |
| `openclaw` | OpenClaw local agent sessions | No | Explicit session ID |
| `hermes` | Hermes CLI and profile histories | No. Upstream offers Forget when the CLI is missing | Hermes session header or explicit session metadata |
| `pi` | Pi CLI JSONL | Eligible for an owned writable session | Pi session header or explicit session metadata |
| `omp` | oh-my-pi CLI JSONL, historical source outside the managed connection registry | Eligible for an owned writable session | Explicit ID on a request attributed to omp |
| `workbuddy` | WorkBuddy China desktop/CLI | Eligible for an owned writable CN session | CN gateway and conversation ID |
| `workbuddy-ai` | WorkBuddy international desktop/runtime | Eligible for an owned writable international session | International gateway and conversation ID |
| `qoder` | Qoder China desktop/CLI | Eligible under upstream `qoder-cn` | CN gateway and Qoder session ID |
| `doubaowork` | Local agent-mode task journals under Default and numbered Desktop profiles. Read-only user/assistant text from the latest run per task | No native trash | Identified request attributed to Doubao Work |
| `trae` | TRAE China IDE | No | CN gateway and explicit chat session ID |
| `trae-intl` | TRAE international IDE | No | International gateway and explicit chat session ID |
| `kimi` | Kimi Code CLI and desktop Work | No. Upstream offers Forget for CLI history when the CLI is missing | Explicit session ID from the attributed client |
| `qwen` | Qwen Code CLI | Move transcript and owned sidecars | Explicit session ID |
| `zcode` | ZCode desktop and associated CLI data | Archive and restore the local desktop task, use the native deletion protocol on purge | Explicit session ID |
| `deepseek-harness` | DeepSeek Harness CLI and desktop | Eligible under upstream `dsh` for an owned writable session | Harness session header or explicit session metadata |
| `t3code` | T3 Code desktop and provider instances | No | Explicit thread/session ID in the T3 gateway namespace |

### Native recycle bin acceptance

| Agent sources | Native action under verification | Verification required |
| --- | --- | --- |
| Claude Code, Codex CLI and Desktop, Pi, oh-my-pi, Qoder China, WorkBuddy China and International, DeepSeek Harness, Grok Build | Move owned session data to trash and restore it to its original location | Per-source artifacts, active writes, restore collisions, original client resume |
| Gemini CLI, Qwen Code | Move the session transcript and its owned artifacts | Restore the same session ID, project and history in each client |
| ZCode | Archive a local task, unarchive it for restore, purge its session data only on explicit permanent deletion | Local task identity, archived state, transcript and original client resume |
| OpenCode, Hermes, Kimi | Forget records when the corresponding CLI is absent | Preserve native data |
| Claude Desktop standalone, OpenClaw, Doubao Work, TRAE China and International, T3 Code | No native file deletion | Do not present a native delete action |
| All listed Agents with gateway-only history | Remove or restore the gateway observation | Never modify a native session; preserve usage and allow newer activity |
| Legacy GLM | Outside the history inventory | No actions |

Entries created by the earlier visibility-only implementation keep their original meaning. Clearing those entries never deletes a previously hidden native file. Native acceptance is tracked separately from fixture tests.

On 2026-12-08, isolated macOS arm64 profiles exercised the public history grant, move, restore and permanent-delete commands with Claude Code 2.1.323, Codex CLI 0.173.0, Pi 1.7.0, Grok Build 1.0.88, Gemini CLI 0.71.0, Qwen Code 0.29.5, ZCode 0.18.3, both bundled WorkBuddy runtimes (China 5.11.3 and International 5.11.4) and DeepSeek Harness 0.2.2-rc.2 headless. Each installed client created a conversation using a loopback provider. After restore, resuming the same ID sent the original question and its answer alongside a new follow-up. For ZCode the fixture paired a synthetic desktop task-index row with a real native CLI session. The bundled session server removed that session on permanent deletion. The native session and desktop task IDs were both absent afterward. Pre-migration visibility-only receipts twenty days old were separately restored and purged with the original Gemini file intact.

The WorkBuddy headless runs wrote native project transcripts. Separate SQLite fixtures covered the desktop tombstone in both editions. Grok search rows, independent forks, shared databases and recoverable restore collisions have separate fixture coverage. The upstream comparison used [Magpie session management at 003ea565](https://github.com/yetone/magpie/blob/003ea565e1e3097cc60c3c581a3c295c1b640778/internal/sessions/manage.go).

| Additional macOS acceptance, 2026-12-08 | Observed result |
| --- | --- |
| oh-my-pi 19.4.9 | The CLI created a conversation against a loopback model. After moving and restoring it, resuming the same ID sent the original question, answer and follow-up to the model. Moving it again and purging removed it from history and the bin. |
| Codex desktop app-server 0.174.0-alpha.17 | The app-server bundled with the desktop app listed the CLI-created thread initially, omitted it after the move, and resumed the same ID with both original messages after restoration. A fresh app-server omitted the thread after purge. |
| Qoder CLI CN 1.1.107 | Its native session list recognized a synthetic two-message project transcript. The CLI omitted the ID after moving it, listed it again after restore, and omitted it after purge. The restored file contained the original answer. Sending a new turn required signing in to the disposable profile, so authenticated continuation remains unverified. |
| OpenCode 1.19.5, Hermes 0.23.1 and Kimi Code 2.4.1 | Each CLI created its own conversation. With the CLI discoverable, Vary disabled native trash and rejected a direct move. With the executable hidden from discovery, Vary forgot, restored, forgot again and permanently cleared its entry. The native data survived each action. Each CLI subsequently resumed the same ID and sent the original question and answer with a new prompt to the loopback model. |
| Standalone Claude Desktop, OpenClaw, Doubao Work, TRAE China, TRAE International and T3 Code | Separate temporary native-format fixtures were listed with trash disabled. A direct native move was rejected, the bin stayed empty and the original files were byte-identical. OpenClaw 2026.2.24 also listed the original fixture through its native CLI afterward. These checks exercised Vary's native adapters. |
| All 21 history IDs | The gateway database regression exercises move, restore, purge, restart, a newer observation and cross-Agent references for each ID. Both TRAE editions and both WorkBuddy editions also use the same synthetic conversation ID across their edition pair. |

Desktop GUI and Windows native acceptance remain pending. The follow-up used the working tree based on `b89ffe46` on macOS 26.6.2 arm64, Node 22.22.0, pnpm 10.12.3 and Rust 1.98.1. Renderer type checking, formatting, build, all 5,116 unit tests, the production dependency audit and the CI helper suites passed. Cargo formatting, check, strict Clippy and the full test command passed. The library suite reported 8,278 passed and 36 ignored by default. The installed-client and read-only checks exercised the opt-in recycle helper separately. Remote CI results are outside this local run.

### Compressed native history

The history reader applies the following coverage on macOS and Windows. Supported
file adapters use the existing source paths, permissions, identity checks and
UI. Test coverage uses synthetic compressed journals or snapshots. Installed
client coverage is tracked separately.

| Agents | Native source and compression scope |
| --- | --- |
| Codex CLI and Desktop, Claude Code | Local rollout and project JSONL. |
| Claude Desktop Code and Cowork | Embedded or linked JSONL and desktop metadata JSON. |
| Gemini, Hermes, OpenClaw, Qwen | Native JSON snapshots and JSONL where the adapter already accepts them. |
| WorkBuddy CN and international, Qoder CN | Native file transcripts. Existing SQLite metadata remains a database source. |
| DeepSeek Harness | Versioned step journals, including native `.zstd` variants. |
| Pi, oh-my-pi, Grok Build | Native JSONL streams and Grok's JSON summary. |
| Kimi, Doubao Work | Kimi state and wire files, and Doubao task journals. |
| TRAE CN and international | Recognized renderer log files. |
| OpenCode CLI and Desktop | Legacy JSON session, message and part files. Modern SQLite remains a database source. |
| ZCode, T3 Code | Database sources and gateway metadata. These adapters have no file-transcript compression path. |
| GLM | Historical accounting identity. |

The macOS arm64 history suite passed 104 tests with 12 ignored. The synthetic
checks cover compressed discovery, search, transcript reads, source identity,
duplicate copies and invalid frames. A manual read-only run used the native
reader on two existing Codex Zstandard rollouts, including an archive above
64 MiB. Both verified complete reads and stable revisions. Installed-client
checks for the other Agents and native Windows verification remain pending.

The gateway index retains the device salt and explicit trash or restore actions. General observations live in bounded memory. Reads project the Agent, opaque key, last-observed milliseconds and, when available, the connected model. Moving a row checks its last observation and the one-minute activity guard. A later observation reappears. Restore preserves later activity. Receipts stay in the bin until an explicit restore or permanent deletion. [Observation projection](../../src-tauri/src/proxy/intent/trace/session_history.rs) · [Cutoff and restore](../../src-tauri/src/proxy/intent/trace/gateway_trash.rs)

Before the legacy GLM entry was removed from Conversation History, the macOS arm64 native policy regression exercised all 22 IDs with the CLI present and absent, including the refusal to trash WorkBuddy database-only rows in both editions. The gateway identity fixtures exercised all 22 namespaces, ambiguity, edition separation, and the absence of a row without a client ID. Synthetic HTTP requests through the dedicated Kimi, Qwen, ZCode, historical GLM and TRAE CN adapters preserved the forwarded request and usage accounting. Qwen Responses also succeeded with history storage unavailable. The final SQLite index passed a standalone test in the macOS system temporary directory covering read-only listing during a competing writer reservation, unrelated-session exclusion, restart, restoration with newer traffic, and expiry. [Native policy fixtures](../../src-tauri/src/session_manager/history/trash_tests.rs) · [Gateway fixtures](../../src-tauri/src/proxy/intent/trace/session_history_tests.rs) · [HTTP fixtures](../../src-tauri/src/proxy/agent_clients.rs)

These are synthetic request and storage checks. This gateway review collected no native-client traffic from installed apps, and Windows runtime verification remains pending. Gateway attribution for oh-my-pi requires a separately identified request. GLM requests remain available to historical usage accounting and produce no history row. [Gateway observation rules](../../src-tauri/src/proxy/intent/trace/session_history.rs)

### December 7 Conversation History reports

The following cases apply to both macOS and Windows. The per-client inventory above identifies the native stores and gateway identities.

| Agents and entry points | Adapter and runtime | UI and verification case |
| --- | --- | --- |
| Gemini CLI | Gemini API-key request and granted JSON / JSONL history | Check the redaction count after a committed finding, including a journal with a multipart user turn. |
| DeepSeek Harness CLI and desktop | Versioned Harness journals and committed gateway audit | Match the user prompt before trailing runtime notices and use its recorded event time even after an assistant reply. Reject stale and ambiguous matches. |
| Qwen Code CLI and desktop sessions using its project chat store | Project chat JSONL | Open a normal chat containing system bookkeeping and tool results. Read its user and assistant text. Keep unsupported branches out of the transcript. |
| Kimi Code CLI and desktop sessions using the main wire journal | Session state and main-agent wire | Prefer the saved title. If absent, show the first user prompt on the card and in the detail header. |
| Claude Code, Codex CLI / desktop, Grok Build, OpenCode CLI / desktop, Pi and oh-my-pi | Existing native handoff writers and shared clipboard operation | Show a partial-history notice when applicable. Either create button confirms the copy. Keep the popover open with the active button spinning and both actions disabled until completion. Show a toast after opening the terminal or copying the command. |
| Claude Desktop, OpenClaw, Hermes, WorkBuddy China and international, Qoder, Doubao Work, TRAE China and international, ZCode and T3 Code | Existing native or gateway readers | Read-only history has no conversion action. Existing redaction and read-permission regressions cover the shared paths. |
| Historical GLM | No history entry point | No card or continuation action. |

On macOS arm64, isolated Qwen Code 0.26.0 and 0.27.2 and Kimi Code 2.4.1 conversations with a loopback model produced readable user and assistant turns and a first-prompt title. Replays of a Gemini CLI 0.71 request and a DeepSeek Harness 0.2.2-rc.2 headless request each matched one native session. The Harness journal was compressed and already contained the assistant reply. A separate synthetic gateway regression verifies persistence and counts after reopening the database. Clipboard guidance was verified in component tests. Desktop GUI and native Windows acceptance remain pending.

The working tree based on `ab796800` passed the [development checks](../development.md#checks) on macOS 26.6.2 arm64 with Node 22.22.0, pnpm 10.12.3 and Rust 1.98.1. Vitest passed 5,420 tests. The full Cargo run passed 8,257 library tests and 167 integration tests, with 35 library tests ignored by default. Three native capture tests were also run explicitly. The dev launcher helper passed all eight cases on retry after a temporary-directory cleanup error on its first run.

After moving handoff progress onto the create buttons and success feedback into a toast, all 5,425 frontend tests, type checking, formatting and the renderer build passed. The tests cover partial history and clipboard retry for all six source Agents. Delayed creation and clipboard writes verify the popover stays open, repeat clicks issue one request, and a creation error allows retry. A clipboard retry reuses the existing converted session.

### Session attribution of gateway redactions

All 21 entries in the history inventory above use the same per-session count on cards and in the detail header. A committed `redact` or `redact_restore` finding contributes once to each identified conversation in which it occurred. A repeat notification can therefore stay aggregated while two separate conversations each show one redaction. The query also reads older audit rows that already have a session ID.

| Ingress | Session evidence and verification |
| --- | --- |
| 20 managed Agent identities in the matrix above | The forwarding adapter supplies the Agent identity. Explicit session metadata and native headers use that Agent's namespace, including both WorkBuddy editions, both TRAE editions and Doubao Work. Gateway tests exercise two sessions per managed Agent and restart the database before checking the counts. |
| Gemini CLI API-key mode and other requests without a session ID | After commit, a bounded worker compares a process-keyed fingerprint of the submitted user turn with recent messages in the Agent's granted native histories. Gemini's separately journaled setup and hook blocks are excluded from its multipart prompt. Ambiguous matches stay unassigned. With no message timestamp, only a user turn at the end of a JSONL journal is eligible using its modification time. |
| Pi and oh-my-pi | Requests on the Pi endpoint can match a unique native turn in the granted Pi or oh-my-pi journal. A cross-Agent association requires both journals to be available for comparison or an explicit matching oh-my-pi session ID. Competing native matches stay unassigned. |

The worker checks local reading permission and uses the existing native decoders on both platforms. The queue retains a keyed fingerprint only in memory. The extension database stores the audit row and session association. Closing native access, an unavailable journal, an incomplete candidate search or multiple matching sessions can leave a gateway finding unassigned. Historical events lacking session evidence have no retrospective count.

On macOS, an isolated Gemini CLI 0.71 API-key session sent a synthetic phone number to a loopback endpoint. Its model request included CLI context and the user prompt together, without a conversation ID. The native journal supplied the session ID and stored the two messages separately. Replaying that captured request and journal through the redaction engine and native matcher returned the CLI-created session ID. The cross-Agent regression uses a temporary database and disposable native homes. On the working tree based on `16d3fbe5`, macOS 26.6.2 arm64 with Rust 1.98.1 passed Cargo check, formatting, Clippy, the full Rust suite (8,230 library tests passed, 32 opt-in tests skipped) and integration tests. The capture replay also passed separately. Renderer type checking, build, formatting and 5,321 unit tests passed. Native desktop/CLI verification for the other clients and Windows is pending. [Gateway and native journal regression](../../src-tauri/src/session_manager/history/redaction_tests.rs) · [Aggregation regression](../../src-tauri/src/session_manager/history/tests.rs)

### Model and recorded cost on session cards

The history list uses the recorded model label with its original punctuation and provider suffix. The same card presents each native and gateway source across platforms. Native metadata takes precedence over an attributable gateway record; without either source the card shows an unknown model. The following matrix tracks model sources for this change.

| History Agent                  | Native model evidence                                                                  |
| ------------------------------ | -------------------------------------------------------------------------------------- |
| Claude Code, Codex CLI and App | Assistant message, rollout turn context or the matching Codex thread index                                              |
| Claude Desktop                 | Code/Cowork session metadata or an owned transcript                                    |
| Gemini CLI                     | Saved reply model in snapshots and journals                                            |
| Grok Build                     | Session summary                                                                        |
| Pi, oh-my-pi                   | Assistant response model or recorded selection                                         |
| OpenCode CLI and desktop       | Session-owned SQLite or legacy assistant messages                                      |
| OpenClaw                       | Assistant messages, model changes or the matching native session index                                                |
| Hermes                         | Sessions table or assistant journal                                                    |
| WorkBuddy CN, WorkBuddy AI     | Per-edition session metadata or assistant provider data                                |
| Qoder                          | Assistant reply or session-scoped runtime configuration                                |
| Qwen Code                      | Assistant reply or recorded execution context                                          |
| Kimi Code                      | Main agent wire usage or model request                                                 |
| DeepSeek Harness               | Assistant replay/source model or explicit session selection                            |
| T3 Code                        | Model selection in a thread projection                                                 |
| ZCode                          | Unique local task model                                                                |
| TRAE CN, TRAE International    | Session-scoped model metadata when recorded in the edition's renderer log              |
| Doubao Work                    | Assistant task-journal model when supplied; text-only records require gateway evidence |

Cards and the detail source line display the same label in the form `Model · Supplier`, adding the supplier once. DeepSeek Harness preserves the served model and reads the provider on that reply, its provider-qualified request label or its direct catalog alias. Selection-only sessions use the selection's own provider. Shared Vary AI gateway profiles do not identify an upstream supplier. All agents can use a matching connected gateway candidate or successful usage record with the same model. Historical supplier names are not inferred from a model family.

Pi-format sessions and OpenCode SQLite messages can also supply a recorded cost. The list uses attributable accounting when available. If only some requests can be priced, a positive subtotal covers those requests. Unknown amounts display as a dash unless the agent recorded credits. Cards and detail cache savings use the plain dollar sign in all four locales.

On macOS, the DeepSeek card decoder matched the recorded model in all 47 local journals in the normal list-page order. Of these, 39 supplied a reply model and eight supplied only a selection. Both opaque selections had a match in the local provider catalog. Reads are bounded. If the page has exhausted its metadata budget, a long compressed journal can yield an earlier recorded model. A read-only pass through the same 47 journals and retained direct-model labels found a supplier for 28. Four identified only the Vary AI gateway and 15 identified only Magpie. The detail names the gateway explicitly in those cases. A separate renderer fixture exercises all 21 identities. Installed-client acceptance on Windows is pending.

For every Agent in the history matrix above, the list and detail use the shared scroll layout and show only cache usage and redaction findings attributable to that Agent and session. The shared gateway view uses the same summary. All agents use the same detail pane. Its back-to-top control returns to the conversation heading in both column and stacked layouts and preserves the list position. Unpriced cache reads have no savings estimate. TRAE CN and International use separate audit namespaces. Counts represent persisted redaction findings tied to the session. Historical repeat counters can span sessions, so they are excluded. TRAE CN retains per-account UTC+8 check-in dates. Its bridge supplies one daily result at a time.

The follow-up on the working tree based on `bcaf8269` used macOS 26.6.2 arm64, Rust 1.98.1, Node 22.12.0 and pnpm 10.12.3. SQLite and renderer fixtures cover cache-normalized input, missing rates, Agent/session isolation and the check-in calendar across an account switch and month boundary. With 70 synthetic conversations in the built renderer, Chromium wheel input and isolated WKWebView scroll checks at 1260 px and 675 px verified that the document and toolbar stayed in place. The fixture produced 5,835 px of document overflow before the scroll-pane positioning fix and zero afterward. Installed-client and Windows acceptance remain pending.

The toolbar searches titles, project paths and readable user or assistant messages for each granted reader in the 21-Agent matrix above, including additional granted roots. Gateway-only records have searchable Agent/model metadata. On macOS, Claude Code and Codex fixtures exercise messages beyond the first detail page, and Hermes and T3 Code SQLite fixtures check thread isolation. Renderer tests cover later result pages, project and Agent filters, disabled access, and a delayed response to an earlier query. Both platforms share the search implementation. Native-client acceptance is pending.

DeepSeek Harness CLI and desktop share the native journal reader on macOS and Windows. List and trash cards read saved titles beyond the discovery header. The latest nonempty title in the scanned records wins, followed by the first visible user prompt. Runtime context and assistant output cannot supply a fallback title. Plain and compressed journal fixtures cover renames, missing usage, empty sessions and exhausted page usage budgets. A read-only macOS check matched the card reader against the latest native title in all 47 local journals, including with the usage budget exhausted. The first title in each journal followed the 48 KiB discovery header. Windows native validation is pending.

For handoff selection and partial consent the coverage matrix below applies to Codex (CLI and desktop rollouts), Claude Code, OpenCode, Grok Build, Pi and oh-my-pi on macOS and Windows. The six sources share target selection, revision-bound explicit opt-in and publication checks. Codex, Claude Code, Pi, oh-my-pi and Grok Build read complete JSONL streams; OpenCode streams SQLite rows and checks session identity. Codex additionally checks interruption, compaction and the native projection cursor. Read-only Agents keep their existing browsing and export paths. Native Windows verification is pending.

All six continuation sources in the matrix use the same reviewed history for terminal launch and command copy. Acceptance covers append-only activity, replacement or removal of reviewed messages, scope changes and reuse of the same target ID. Partial consent remains bound to the exact source revision. Read-only sources do not issue continuation revisions.

The six continuation-capable Agents use the same conversion clipboard action. The renderer requests clipboard access on the click and supplies the verified target command when the adapter finishes. A failed write can be retried from the receipt. OpenCode 1.x preserves configured model IDs containing spaces and middle dots.

DeepSeek Harness can match a model label carrying a supplier suffix against its base price. Codex prices unsynced, bounded standalone rollouts using the same token deltas as the usage importer. Forks rely on the replay-aware importer. Imported events with a missing historical cost can use the available model price. WorkBuddy CN and international journals can supply credits or USD ticks per provider request and step. The native SQLite credit summary takes precedence over journal credits. [USD tick definition](https://docs.x.ai/developers/cost-tracking)

Cleanup uses the current project and Agent filters for every native and gateway-only row in the matrix above. Clearing the selection leaves the filters and trash contents intact, including when a short-conversation scan is pending.

The history review covers the following paths on macOS and Windows. Native desktop acceptance is pending on both platforms.

| Agents                                                 | History behavior                                                                                                                                                                                                                     | Verification                                                                                              |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------- |
| All history Agents listed above                        | Trash shows source and Agent badges, time since moving the record, and whole days left in the seven-day restore window.                                                                                                                                                                                                 | Native and gateway records, elapsed minutes to days, final day and expiry while open.                     |
| Codex, Claude Code, OpenCode, Grok Build, Pi, oh-my-pi | A successful copy turns the resume command button green for three seconds. The menu, recommendation and command recognition stay visible.                                                                                                                                                                               | Renderer fixtures exercise the shared menu and backend command.                                           |
| DeepSeek Harness                                       | Only user-authored prompts count as turns. Older events without source metadata remain readable. With no recorded USD cost, complete per-step usage can be priced from local model rates, including cache reads and writes.          | Native-format journal fixtures cover injected events, missing usage, duplicate steps and cache pricing.   |
| Codex CLI and App                                      | Imported session costs survive when a similar proxy request has no matching session ID. Matching imports and proxy logs count once.                                                                                                  | Session-scoped SQLite fixtures with unrelated, unpriced and free requests.                                |
| WorkBuddy China and international                      | With no attributable USD amount, each edition reads its own session credit map. Missing or invalid credit data displays a dash.                                                                                                      | Native SQLite fixtures for both editions, transcript-backed and index-only rows.                          |
| Gemini CLI                                             | Saved summaries take precedence over visible prompts. Hidden session and hook context is omitted. Cards preserve the reply’s model label, including punctuation and provider text, ahead of a gateway label. Visible user turns survive snapshot and journal replay. Larger cards read metadata within the page budget. | Snapshot and journal fixtures cover visible prompts, model labels, rewinds and records beyond the header. |

Local verification on the working tree based on `bcaf8269` used macOS 26.6.2 arm64, Node 22.12.0, pnpm 10.12.3 and Cargo 1.98.1. Renderer type checking, formatting, production build, the 5,284-test renderer run, the two focused body-search regressions, the production dependency audit and 169 helper tests passed. Cargo formatting, check, Clippy with warnings denied, and the full Cargo test command passed, including integration tests and 8,214 library tests with 31 ignored. These results cover synthetic fixtures on macOS. Windows, Linux and live desktop acceptance remain pending.

## Claude Code CLI startup context window

Claude Code CLI reads a route’s declared working window on startup. When the selected route has no declared window, the connector preserves the user’s explicit `CLAUDE_CODE_MAX_CONTEXT_TOKENS` setting. Refreshing an existing connection restores a value removed by earlier projections. The shared implementation covers macOS and Windows. Claude Code 2.1.323 on macOS showed the unknown-window warning with a synthetic gateway alias and no configured window, and omitted the warning for the same alias with an explicit 1,048,576-token window. Windows native startup remains unverified.

## Native sessions and cross-Agent continuation (in progress, 2026-12-01)

The P0 table below records the initial Claude Code and Codex delivery. The current workspace reads native sessions from six continuation clients and fourteen additional read-only Agent identities. Doubao Work contributes identified gateway records. The [expanded native acceptance](session-history-self-test.md#test-six-way-continuation-and-read-only-sources) and the trash and gateway table above describe current behavior.


History titles use metadata within the granted home: Codex state or recent session index names and Claude Code custom titles, generated titles, summaries and saved prompt labels. Claude CLI ignores punctuation-only prompt placeholders when selecting a label. For both Agents, routed rows display the connected upstream model when recorded. A sampled user message is the fallback, then a localized untitled label. Session identity and resume commands never depend on those labels. Gateway-only entries and other Agents are unchanged.

The [workspace design](https://www.figma.com/design/DgaQbqyYAsgUi5n40HloXF/Vary-AI?node-id=1207-506) is implemented as a toolbar above project, conversation and transcript panes, with read permissions in a dialog. The layout applies to the existing Codex, Claude Code and metadata-only gateway entries; it introduces no additional Agent reader, writer or permission. The existing global navigation is unchanged. Dates, counts and model badges use available records, not design placeholders.

Codex and Claude Code native rows support per-project cleanup and a seven-day recycle bin scoped to the authorized local store. Vary persists visibility in its own index. A single-row menu and the project cleanup bar use the same operation. Redacted Markdown export applies to the authorized native transcript. Gateway-only rows remain metadata-only.

The header menu contains four actions and a read-only hint. Selecting a terminal in its dropdown only sets the launcher. Clicking the terminal row launches it. The original-client row opens an indexed Codex Desktop thread in the default profile when its desktop handler is installed, or resumes the original CLI in the preferred available terminal. The third item copies the original command. The fourth item offers explicit conversion followed by copying the target command or opening the selected terminal, after verifying the target CLI is installed. This applies to the two native CLI rows below. Both require a detected host terminal for launch. The Warp option uses a one-shot tab configuration to run the checked resume command. Both CLI argument paths passed in real Warp tabs on macOS with synthetic executables. Windows and Linux Warp GUI acceptance is pending. With no detected launcher, command copy and confirmed handoff remain available. Terminal opening, command copying and confirmed cross-Agent continuation use the same reference and revision on each host. Gateway-only rows have no transcript for continuation. Codex Desktop thread navigation requires native GUI acceptance. Claude Desktop conversations and redacted context export remain outside this workflow.

Filtering to one Agent keeps the other Agent available as a handoff destination. The fourth menu item shows a blocking reason or a confirmation with the target CLI and selected terminal. Codex tool catalogs and reasoning settings are omitted from converted conversations. Tool discovery calls and result counts are carried as historical text. Claude Code Bash history maps to Codex exec_command; Codex shell history maps to Claude Code Bash. Only one matching call and completed output qualify. Other tools and unresolved calls keep their text representation. The shared converter passed both native CLI directions on macOS using counted shell probes. Windows and Linux native verification remains pending. Incomplete histories and unverified projection boundaries still block conversion.

For both native CLI rows, the macOS Terminal launcher creates one command window before bringing Terminal forward. A regression checks the launch sequence for each CLI. A live warm-start probe added one window, ran a synthetic command there and preserved the existing windows. See the [window-count self-test](session-history-self-test.md#check-the-macos-terminal-window-count) for cold and warm starts.

The [per-Agent source and capability matrix](../research/magpie-session-sources.md#per-agent-coverage-and-work-queue) distinguishes native history, gateway evidence and title/usage-only adapters for every registered ID. The [final implementation plan](../design/sessions-execution-plan.md) prioritizes Codex and Claude Code. See the [self-test candidate](session-history-self-test.md) for the native CLI evidence and boundaries. The legacy global scan, raw-path read, hard-delete and free-form launch commands are not registered in the production workspace. Independent usage/accounting readers are unchanged.

| Agent ID | Entry point | Conversation History workspace and verification |
| --- | --- | --- |
| `claude` | Claude Code CLI | Per-home grant, main branch, bounded detail and confirmed fork to/from Codex. macOS Claude Code 2.1.323 read the generated copy and supplied the early turn to a loopback provider. Not a Claude Desktop grant; Windows native test pending. |
| `codex` | CLI and desktop | Per-home grant, legacy and verified complete paginated rollouts, original-ID resume and confirmed fork to/from Claude. macOS Codex CLI 0.171.0 read the generated copy and supplied the early turn to a loopback provider. Desktop creation/discovery/continuation and Windows native verification pending. |
| `claude-desktop` | Chat, Code, Cowork | No grant, native read or continuation action exposed by this slice; native verification pending. |
| `gemini` | CLI | No grant, native read or continuation action exposed by this slice; native verification pending. |
| `opencode` | CLI | Destination for Codex and Claude Code. Uses the native importer. OpenCode 1.19.5 on macOS continued copies from both source CLIs against an offline provider in fresh and configured profiles. OpenCode 2.x format coverage is synthetic. Native Windows and Linux acceptance pending. |
| `openclaw` | gateway-managed agents | No grant, native read or continuation action exposed by this slice; native verification pending. |
| `hermes` | CLI/profiles | No grant, native read or continuation action exposed by this slice; native verification pending. |
| `pi` | CLI | Destination for Codex and Claude Code. Writes a native Pi tree, including configured session directories. Tested both source CLIs with Pi 1.7.0 on macOS: export, resume RPC and a loopback follow-up retained the user prompt and paired shell output. Windows and Linux runtime acceptance pending. |
| `grokbuild` | CLI | Destination for Codex and Claude Code. Writes native chat history, UI updates and a summary, then resumes the ID. Grok Build 1.0.88 on macOS exported and continued copies from both source CLIs using a loopback provider. Windows and Linux runtime acceptance pending. |
| `deepseek-harness` | CLI/desktop | No grant, native read or continuation action exposed by this slice; native verification pending. |
| `workbuddy` | China | No grant, native read or continuation action exposed by this slice; native verification pending. |
| `workbuddy-ai` | international | No grant, native read or continuation action exposed by this slice; native verification pending. |
| `qoder` | China | No grant, native read or continuation action exposed by this slice; native verification pending. |
| `kimi` | CLI/desktop Work | No grant, native read or continuation action exposed by this slice; native verification pending. |
| `qwen` | CLI | No grant, native read or continuation action exposed by this slice; native verification pending. |
| `zcode` | desktop/CLI data | No grant, native read or continuation action exposed by this slice; native verification pending. |
| `trae` | CN IDE/Agent | No grant, native read or continuation action exposed by this slice; native verification pending. |
| `trae-intl` | international IDE/Agent | No grant, native read or continuation action exposed by this slice; native verification pending. |
| `doubaowork` | desktop | No grant, native read or continuation action exposed by this slice; native verification pending. |
| `t3code` | desktop/provider instances | No grant, native read or continuation action exposed by this slice; native verification pending. |
| `glm` | Historical accounting ID | Excluded from the Conversation History inventory. |

The external `omp` executable (oh-my-pi) is a continuation destination for both source CLIs. Its writer creates a native title slot and session tree. On macOS, 19.3.0 continued both sources against a loopback provider and 19.4.1 restored both through RPC. It has no managed Agent entry or source-reading grant. Native Windows and Linux acceptance is pending.

Home precedence: explicit Vary override, then the Agent environment variable, then the default home. The permission is keyed by Agent and canonical home, not by provider or router state; a changed home requires a new grant. Windows UNC/WSL homes are not probed. Live-provider, macOS desktop, Windows native and Windows-to-WSL2 gates remain open.

**Local checks (2026-12-01):** `codex/session-history`, working tree based on `5a6ccd21`, local history UI, permission checks, native readers/writers, gateway observations and tests. macOS 26.6.2 arm64; Node 22.12.0, pnpm 10.12.3, Rust/Cargo 1.98.1. Typecheck, formatting, renderer build, full Vitest suite (5,098 passed), eight CI helper suites and production audit passed. The final additional gateway-only UI regression passed in a focused 13-test run. Cargo fmt check, check, strict Clippy, library tests (8,058 passed, 22 ignored) and full `cargo test --no-fail-fast` passed. The opt-in native smoke ran separately and passed both directions with installed CLIs and a loopback provider. The local arm64 app bundle passed ad-hoc `codesign --verify --deep --strict`; it was not installed or launched. No release signing, remote CI or cross-platform acceptance is claimed.

## Configuration profile name input

The main-window and tray profile dialogs share the name field for single- and multi-Agent capture and for renaming saved profiles. Only committed renderer input and its counter change on macOS and Windows. The name is truncated to 20 Unicode code points; Agent selection, native adapters, requests, snapshot content, and backend validation are unchanged.

| Agent IDs | Entry point and runtime | Verification |
| --- | --- | --- |
| `claude`, `claude-desktop`, `codex` (CLI and desktop), `gemini`, `grokbuild`, `opencode`, `openclaw`, `hermes`, `pi`, `workbuddy`, `workbuddy-ai`, `qoder`, `trae`, `trae-intl`, `kimi`, `qwen`, `zcode`, `deepseek-harness` | Shared create dialog; configured Agents can be captured alone or in a bundle. Rename applies to the saved profile entity, including legacy profiles. | Synthetic renderer cases check the name and unchanged capture target for each supported ID, plus main/tray, multi-Agent, and rename behavior. |
| `doubaowork`, `t3code` | The common name field remains available, but existing restrictions prevent capturing these Agents. | Synthetic renderer cases verify overflow does not bypass capture eligibility. |
| historical `glm` | Not managed and not offered as a capture target. No change to historical data. | Existing synthetic picker coverage checks that GLM is absent. |

Native Agent clients and macOS/Windows WebViews are not exercised by these synthetic tests.

## Live routing stage: direct model rows

The same inventory below covers concurrent requests to a routing group. The renderer must share candidate rows across source Agents, retain distinct credentials and effort variants, and avoid repeating a per-request classification on the group header. Verification is synthetic; native clients and Windows rendering are unverified. No platform adapter or forwarding behavior changes.

| Trace agent IDs | Entry point and adapters | Renderer behavior on macOS and Windows | Verification scope |
| --- | --- | --- | --- |
| `claude`, `claude-desktop`, `codex` (CLI and desktop), `gemini`, `grokbuild`, `opencode`, `openclaw`, `hermes`, `pi`, `workbuddy`, `workbuddy-ai`, `qoder`, `doubaowork`, `trae`, `trae-intl`, `kimi`, `qwen`, `zcode`, `deepseek-harness`, `t3code`, historical `glm` | Live routing stage consuming existing traces; no changes to native adapters, forwarding or policy | Direct destinations connect to the hub at the same depth as routing group headers. Collapsing a group hides only its own members. Compact layout remains flat. | Synthetic mixed-route renderer test parameterized by `APP_IDS`; native clients and platform-specific rendering not exercised. |

## Pi supplier model picker

- `pi`: The managed Pi CLI connection on macOS and Windows publishes the shared menu in supplier order, with one current `model · supplier` ID/name per route. Refresh must preserve historical wire mappings and translate managed default and scoped selections. The standalone Pi provider integration is unchanged. Synthetic projection and migration checks are separate from native CLI acceptance; Windows native retest is pending.
- `gemini`: Reference behavior is a separate source-qualified entry per route; its native definitions and discovery are unchanged.

Verification on the working tree over `46ad1478` (macOS arm64, Rust 1.98.1, Node 24.11.0): the synthetic cross-Agent projection regression passed, including duplicate supplier models and Pi selection migration. The installed Pi CLI listed both supplier entries from an isolated synthetic catalog, and its picker formatter emitted no alternate name. This was not a Windows or live inference test. Renderer build, typecheck, 5,093 frontend tests, formatting, `cargo check`, strict Clippy and the production dependency audit passed. Both full Rust commands stopped at the same Codex native-menu selection assertion (8,050 passed, one failed, 21 ignored); it reproduced in isolation. Integration and remote CI acceptance remain incomplete.
- `claude`, `claude-desktop`, `codex` (CLI and desktop), `grokbuild`, `opencode`, `openclaw`, `hermes`, `workbuddy`, `workbuddy-ai`, `qoder`, `doubaowork`, `trae`, `trae-intl`, `kimi`, `qwen`, `zcode`, `deepseek-harness`, `t3code`: No change to their native projections, selection UIs or request adapters on either platform. The existing cross-Agent source-label regression covers shared-menu projection; this change does not establish new native acceptance for these Agents. `glm` remains a historical identity without a managed picker.

## Agent HTTP 4xx/5xx error and stall diagnostics

Every supported Agent route shares the outermost `request_diagnostics::observe` middleware, the 2-second in-flight stall watchdog on `ProxyServer`, millisecond timestamps, third-party dependency log filtering (`hyper`, `hyper_util`, `h2`, `reqwest`, `rustls`, `mio`, `tokio`, `tao`, `wry`, `tungstenite`, `want`, `tower`, `sqlx` capped at `WARN`), and the `.zip` diagnostic bundle exporter (`varyai-diagnostics-YYYYMMDD-HHMMSS.zip`, including raw `logs/varyai.log`, up to 2 recent rotated logs, `crash/crash.log(.1)` when present, and sanitized `diagnostics-summary.json` with all 21 Agents' status, live in-flight requests, and the last 200 `[AgentDiag]` events). Every HTTP `>= 400` response emits `[AgentDiag] HTTP_ERROR` with sanitized `req_id`, `agent`, `route`, `status`, `upstream_status`, `stage`, `code`, `detail`, `provider`, `model`, `proto`, `attempts`, `elapsed_ms`, `stage_elapsed_ms`, and bounded fixed `hints`. Active requests exceeding stall thresholds emit `[AgentDiag] STALLED` / `STREAM_STALLED` / `STALL_RESOLVED`, and bundle export flushes `[Diagnostics] ActiveRequest` snapshots before archiving.

| Agent ID           | Entry point and protocol adapter                                                                                                          | Runtime and diagnostic behavior                                                                            | Verification                                                                                                                                       |
| ------------------ | ----------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `claude`           | `/connections/claude/v1/messages`, `/v1/messages`, `/claude/v1/messages`                                                                  | `agent=claude`; records auth, policy, DLP, route, conversion, and upstream rejection hints                 | Loopback 401/400/403/404/upstream-400 and legacy 503 tests; stall/privacy suites. Native macOS/Windows client verification pending.                |
| `claude-desktop`   | `/connections/claude-desktop/v1/messages`, `/claude-desktop/v1/*`                                                                         | `agent=claude-desktop`; covers connection auth, Desktop lead resolution, and gateway auth                  | Loopback 401/400/403/404/upstream-400 tests; stall/privacy suites. Native macOS/Windows client verification pending.                               |
| `codex`            | `/intent/v1/responses(/compact)`, `/backend-api/codex/*`, `/v1/responses(/compact)`, `/v1/chat/completions`, `/alpha/search`, `/images/*` | `agent=codex`; covers native admission/decompression, official relay, failover retries, and upstream hints | Loopback 400/401/404/502/503 and stall watchdog tests. Native macOS/Windows client verification pending.                                           |
| `gemini`           | `/connections/gemini/v1beta/models/*`, `/gemini/*`, `/v1beta/*`                                                                           | `agent=gemini`; strips query keys and sanitizes `:model:op` while preserving Gemini diagnostics            | Loopback 401/400/403/404/upstream-400 and legacy 503 tests; URL sanitizer tests. Native macOS/Windows client verification pending.                 |
| `grokbuild`        | `/connections/grokbuild/v1/responses(/compact)`, `/grokbuild/v1/responses(/compact)`                                                      | `agent=grokbuild`; captures Grok conversion/upstream schema hints and connection errors                    | Loopback 401/400/403/404/upstream-400 tests. Native macOS/Windows client verification pending.                                                     |
| `opencode`         | `/connections/opencode/v1/chat/completions`                                                                                               | `agent=opencode`; captures connection, policy, conversion, and upstream rejection diagnostics              | Loopback 401/400/403/404/upstream-400 tests. Native macOS/Windows client verification pending.                                                     |
| `openclaw`         | `/connections/openclaw/v1/chat/completions`, `/gateway/*`                                                                                 | `agent=openclaw` (or `gateway`); records gateway key/policy codes and routing failures                     | Loopback 401/400/403/404/upstream-400 and gateway 401 tests. Native macOS/Windows client verification pending.                                     |
| `hermes`           | `/connections/hermes/v1/*`, `/upstream/hermes/providers/:id/*`                                                                            | `agent=hermes`; covers shared connections and native protocol conversion overrides                         | Loopback 401/400/403/404/upstream-400 tests. Native macOS/Windows client verification pending.                                                     |
| `pi`               | `/connections/pi/v1/*`, `/pi/*`, `/pi/p/:scope/*`                                                                                         | `agent=pi`; covers scoped/unscoped Pi protocols, token auth, DLP, and upstream rejection hints             | Loopback `/connections/pi` and `/pi/v1/chat/completions` 503 tests. Native macOS/Windows client verification pending.                              |
| `workbuddy`        | `/connections/workbuddy/v1/chat/completions`, `/workbuddy/*`                                                                              | `agent=workbuddy`; pinpoints config/model/key/upstream stages in dedicated and shared paths                | Loopback `/connections/workbuddy` and `/workbuddy/v1/chat/completions` 400 tests. Native macOS/Windows client verification pending.                |
| `workbuddy-ai`     | `/connections/workbuddy-ai/v1/chat/completions`                                                                                           | `agent=workbuddy-ai`; isolated international edition attribution and upstream hints                        | Loopback 401/400/403/404/upstream-400 tests. Native macOS/Windows client verification pending.                                                     |
| `qoder`            | `/connections/qoder/v1/chat/completions`, `/qoder/providers/:id/*`                                                                        | `agent=qoder`; records provider lookup, credential mismatch, protocol mismatch, and upstream status        | Loopback `/connections/qoder` and `/qoder/providers/missing` 400 tests. Native macOS/Windows client verification pending.                          |
| `doubaowork`       | `/connections/doubaowork/*`, `/private/tool-risk/doubaowork`                                                                              | `agent=doubaowork`; covers connection diagnostics and tool-risk edition checks                             | Loopback `/connections/doubaowork` and `/private/tool-risk/doubaowork` 404 tests. Native macOS/Windows verification pending.                       |
| `trae`             | `/connections/trae/v1/*`, `/upstream/trae/providers/:id/*`, `/private/trae/audit`, `/private/tool-risk/trae`                              | `agent=trae`; covers Chat/Responses, native Responses overrides, and bridge audit/tool-risk rejections     | Loopback `/connections/trae`, `/upstream/trae`, `/private/trae/audit`, `/private/tool-risk/trae` tests. Native macOS/Windows verification pending. |
| `trae-intl`        | `/connections/trae-intl/v1/*`, `/upstream/trae-intl/providers/:id/*`, `/private/tool-risk/trae-intl`                                      | `agent=trae-intl`; isolated international edition attribution across connection and bridge paths           | Loopback `/connections/trae-intl` and `/private/tool-risk/trae-intl` tests. Native macOS/Windows verification pending.                             |
| `kimi`             | `/connections/kimi/v1/chat/completions`, `/agents/kimi/providers/:id/*`                                                                   | `agent=kimi`; records disabled/missing backup, model allowlist, and upstream rejection hints               | Loopback `/connections/kimi` and `/agents/kimi` 400 tests. Native macOS/Windows client verification pending.                                       |
| `qwen`             | `/connections/qwen/v1/chat/completions`, `/agents/qwen/providers/:id/*`                                                                   | `agent=qwen`; covers shared connection and native client backup/model validation diagnostics               | Loopback 401/400/403/404/upstream-400 tests. Native macOS/Windows client verification pending.                                                     |
| `zcode`            | `/connections/zcode/v1/chat/completions`, `/agents/zcode/providers/:id/*`                                                                 | `agent=zcode`; covers shared connection and native client validation diagnostics                           | Loopback 401/400/403/404/upstream-400 tests. Native macOS/Windows client verification pending.                                                     |
| `deepseek-harness` | `/connections/deepseek-harness/v1/*`, `/agents/deepseek-harness/providers/:id/*`                                                          | `agent=deepseek-harness`; covers Chat/Anthropic/Responses routing, continuation, and upstream hints        | Loopback 401/400/403/404/upstream-400 tests. Native macOS/Windows client verification pending.                                                     |
| `glm`              | `/connections/glm/v1/chat/completions`, `/agents/glm/providers/:id/*`                                                                     | `agent=glm`; route inference and sanitizer parity retained for historical compatibility                    | Inventory parity and path inference unit tests.                                                                                                    |
| `t3code`           | `/connections/t3code/v1/responses(/compact)`                                                                                              | `agent=t3code`; covers Responses replay, continuation, and upstream rejection diagnostics                  | Loopback 401/400/403/404/upstream-400 tests. Native macOS/Windows client verification pending.                                                     |

## Check-in confirmation and inactive activity labels

The main and tray reward panels display a muted, expandable pill when the
displayed account's service response reports no activity. For daily check-ins,
the last cell reflects the confirmed current day or reward window. ZCode uses
that cell for the current gift offer. The renderer consumes the existing
account-scoped responses on macOS and Windows.

WorkBuddy China, Qoder CN, Doubao Work, TRAE China and ZCode use the same
Manage accounts disclosure on their existing reward cards. Clicking outside
closes it; interacting inside leaves it open. The shared renderer regression
covers dismissal without invoking native adapters. Installed macOS and Windows
interaction remains unverified. Rows without a reward card have no disclosure.

| Agent ID           | Entry point and adapter                                         | Runtime and UI coverage                                                                                   | Verification plan                                                        |
| ------------------ | --------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| `claude`           | Claude Code CLI                                                 | Daily check-in unavailable                                                                                | Inventory review                                                         |
| `claude-desktop`   | Claude Desktop                                                  | Daily check-in unavailable                                                                                | Inventory review                                                         |
| `codex`            | Codex CLI and desktop                                           | Daily check-in unavailable                                                                                | Inventory review                                                         |
| `gemini`           | Gemini CLI                                                      | Daily check-in unavailable                                                                                | Inventory review                                                         |
| `grokbuild`        | Grok Build CLI                                                  | Daily check-in unavailable                                                                                | Inventory review                                                         |
| `opencode`         | OpenCode CLI                                                    | Daily check-in unavailable                                                                                | Inventory review                                                         |
| `openclaw`         | OpenClaw gateway                                                | Daily check-in unavailable                                                                                | Inventory review                                                         |
| `hermes`           | Hermes CLI                                                      | Daily check-in unavailable                                                                                | Inventory review                                                         |
| `pi`               | Pi CLI                                                          | Daily check-in unavailable                                                                                | Inventory review                                                         |
| `workbuddy`        | WorkBuddy China, native and browser check-in                    | Official history plus the current day's confirmation; inactive pill follows selected account              | Calendar and account selection regressions                               |
| `workbuddy-ai`     | WorkBuddy International desktop                                 | Daily check-in unavailable                                                                                | Inventory review                                                         |
| `qoder`            | Qoder CN, native macOS and browser macOS/Windows rewards        | Calendar uses the 10:00 UTC+8 window; muted pill when the active account has no offer                     | Calendar and main/tray renderer regressions                              |
| `doubaowork`       | Doubao Work, native campaign adapter                            | The rightmost step marks a confirmed day with or without a streak; inactive pill follows selected account | Progress, account selection and panel regressions                        |
| `trae`             | TRAE China IDE and Agent, native daily Credits bridge           | Calendar retains seven UTC+8 dates per account; muted pill for inactive rewards                           | Renderer and bridge regressions, plus installed macOS and Windows review |
| `trae-intl`        | TRAE International IDE and Agent, independent connection bridge | Daily check-in unavailable                                                                                | Inventory review                                                         |
| `kimi`             | Kimi Code CLI                                                   | Daily check-in unavailable                                                                                | Inventory review                                                         |
| `qwen`             | Qwen Code CLI                                                   | Daily check-in unavailable                                                                                | Inventory review                                                         |
| `zcode`            | ZCode desktop, native gift-plan adapter                         | The last step marks a confirmed current offer; inactive pill remains expandable                           | Campaign and main/tray renderer regressions                              |
| `deepseek-harness` | DeepSeek Harness CLI and desktop                                | Daily check-in unavailable                                                                                | Inventory review                                                         |
| `glm`              | Legacy proxy and usage records                                  | Daily check-in unavailable                                                                                | Inventory review                                                         |
| `t3code`           | T3 Code desktop                                                 | Daily check-in unavailable                                                                                | Inventory review                                                         |

Verified the working tree over `4d25a673` on macOS 26.6.2 arm64 with Node
20.20.2, pnpm 10.12.3, and Rust 1.98.1. The renderer build, type checking,
formatting, 5,060 renderer tests, helper suites, and production dependency
audit passed. Cargo check, formatting, strict Clippy, and the full Cargo test
command passed with the CI debug-information settings. The renderer
regressions cover all five reward panels, compact and full activity controls,
account selection, missing history, and expired TRAE CN confirmations.

In the running macOS development app, TRAE CN and WorkBuddy China showed the
current date as complete alongside a confirmed reward. Qoder CN and ZCode
displayed the inactive pill, and Qoder CN's expanded switch showed its saved
automatic preference. Installed Windows, live Doubao Work reward confirmation,
and native tray acceptance remain pending.

## November 27 Mina view, rows 5–12

| Agent ID           | Entry point and adapter                                                                     | Runtime and UI coverage                                                                                | Verification                                                                                      |
| ------------------ | ------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------- |
| `claude`           | Claude Code CLI, managed Messages                                                           | Uses its own connection adapter. No check-in card.                                                     | Source scope review                                                                               |
| `claude-desktop`   | Claude Desktop, managed Messages                                                            | Uses its own connection adapter. No check-in card.                                                     | Source scope review                                                                               |
| `codex`            | Codex desktop and CLI, managed Responses                                                    | Uses the Codex configuration adapter. No check-in card.                                                | Source scope review                                                                               |
| `gemini`           | Gemini CLI, managed Gemini API                                                              | Uses its own connection adapter. No check-in card.                                                     | Source scope review                                                                               |
| `grokbuild`        | Grok Build CLI, managed gateway                                                             | Uses its own connection adapter. No check-in card.                                                     | Source scope review                                                                               |
| `opencode`         | OpenCode CLI, managed provider                                                              | Uses its own connection adapter. No check-in card.                                                     | Source scope review                                                                               |
| `openclaw`         | OpenClaw gateway connection                                                                 | Uses its own connection adapter. No check-in card.                                                     | Source scope review                                                                               |
| `hermes`           | Hermes CLI, managed provider                                                                | Uses its own connection adapter. No check-in card.                                                     | Source scope review                                                                               |
| `pi`               | Pi CLI, managed provider                                                                    | Uses its own connection adapter. No check-in card.                                                     | Source scope review                                                                               |
| `workbuddy`        | WorkBuddy China, native and authorized reward accounts                                      | Separate calendar and preference commands.                                                             | Source scope review                                                                               |
| `workbuddy-ai`     | WorkBuddy International, managed connection                                                 | Uses its own connection adapter. No check-in card.                                                     | Source scope review                                                                               |
| `qoder`            | Qoder China, agent and tray panels, macOS native account and macOS/Windows browser accounts | Account-scoped auto preference and official daily confirmation                                         | Account and mixed-campaign fixtures passed. Installed macOS and Windows pending.                  |
| `doubaowork`       | Doubao Work desktop, native reward accounts                                                 | Separate progress and preference commands.                                                             | Source scope review                                                                               |
| `trae`             | TRAE China IDE and Agent, shared Chat catalog and CN reward bridge                          | Publish catalog, acknowledge the starting model, disconnect, authenticate, and save account preference | Bridge, loopback authentication and account fixtures passed. Installed macOS and Windows pending. |
| `trae-intl`        | TRAE International IDE and Agent, separate shared Chat catalog                              | Same connection lifecycle with separate edition credentials. No check-in card.                         | Bridge and connection lifecycle fixtures passed. Installed macOS and Windows pending.             |
| `kimi`             | Kimi Code CLI, managed provider                                                             | Uses its own connection adapter. No check-in card.                                                     | Source scope review                                                                               |
| `qwen`             | Qwen Code CLI, managed provider                                                             | Uses its own connection adapter. No check-in card.                                                     | Source scope review                                                                               |
| `zcode`            | ZCode desktop; no check-in entry in the Tools/Agent directory | Full and compact rows keep connection controls and do not poll reward status. Other reward surfaces are unchanged. | Directory regression covers both layouts; native UI pending. |
| `deepseek-harness` | DeepSeek Harness CLI and desktop                                                            | Uses its own connection adapter. No check-in card.                                                     | Source scope review                                                                               |
| `glm`              | Historical data and proxy records                                                           | No managed connection or check-in card.                                                                | Source scope review                                                                               |
| `t3code`           | T3 Code desktop                                                                             | Uses its own connection adapter. No check-in card.                                                     | Source scope review                                                                               |

ZCode connection (Windows and macOS): install, suspend/resume and disconnect
use the provider and model rule arrays, independently of `schemaVersion`.
Existing version metadata is not owned by VaryAI. Synthetic configuration
checks cover this adapter; native connection retests are pending. Other Agent
adapters, UI controls and forwarding protocols are unchanged.

ZCode reward refresh (desktop and tray): Windows uses the registered desktop
version for packaged installations. Both Windows and macOS retain the verified
local account when a reward lookup fails, but discard it if the user switches
accounts during refresh. Claims still require an eligible status. Native tests
on both platforms are pending; the other Agent rows above are unchanged.
The ZCode 4 `enc:v2` credential envelope is not supported for identity or
claims. The panel reports protected storage rather than asking a signed-in
user to sign in again. This is an error-reporting fix, not v2 account support.

Rows 5 and 6 show Qoder CN. Saving preferences uses the account already
identified in the panel. A confirmed daily campaign can mark the current
calendar dot while a separate promotion is available. Rows 7 and 8 cover
starting-model selection and complete catalog publication. The helper selects
the starting model in ready windows and retries windows still loading. A
58-model synthetic first connection verifies every model and reduces native
refreshes from five to three. Rows 9 through 11 cover changing the model,
disconnecting TRAE CN, and connecting TRAE. Row 11's title omits the edition.
The connection action persists the choice before native synchronization in both
editions. Row 12 shows HTTP 401
`agent_connection_unavailable` in TRAE CN. A confirmed catalog can authenticate
while the bridge is briefly unavailable, and an older delivery cannot
reinstall a disconnected credential. Native connection timings and reproduction
with the reported clients and accounts remain pending.

### TRAE synchronization latency and status indicator

| Agent                               | Entry point and adapter                             | Runtime and UI                                                                                                                                           | Verification plan                                                                                                                                 |
| ----------------------------------- | --------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| TRAE CN                             | Tools/Agent and tray, China edition's native bridge | Display a loader while connecting, reapplying, publishing, or confirming the starting model. Reuse verified matching rows during shared catalog updates. | China loopback and renderer fixtures for matching and changed metadata, credentials and missing rows. Installed macOS and Windows timing pending. |
| TRAE International                  | Tools/Agent and tray, separate international bridge | Same loader and verified-row updates with international credentials and endpoint.                                                                        | International renderer and connection-state fixtures. Installed macOS and Windows timing pending.                                                 |
| Other Agents in the inventory above | Each Agent's own adapter and status row             | Source scope review of the TRAE-specific status predicate and renderer.                                                                                  | Existing Agent connection suite.                                                                                                                  |

The international desktop acknowledged a 177-model delivery in 159 seconds.
The command that saved the connection intent took 28 ms. The original shared
writer replaced every matching model even when it had evidence that the native
row already matched. Compare existing rows against the desired fields and
saved credential proof before deciding which rows to update. Use the existing
single-row native APIs in sequence for additions and changed rows.
The two editions also have independent periodic delivery and cleanup. After a
disconnect, keep the cleanup intent and model ownership until a fresh native
list confirms the managed rows are gone. A synthetic delete acknowledgment that
leaves a row behind must keep the cleanup pending. The status loader identifies
delivery, starting-model confirmation and cleanup separately.

The isolated working tree over `28b458a4` passed 82 bridge tests, 61 focused
TRAE Rust tests, 8,150 full Rust tests with 21 ignored, Cargo test compilation,
strict Clippy, the renderer build and type check, both formatting checks,
`pnpm test:dev`, and the production dependency audit on macOS arm64. The
177-model fixture for each edition went from 177 updates to zero when existing
rows matched. Two changed rows and one missing row required three native writes.
On Node 20.20.2, the full renderer run passed 5,044 tests and had one timeout
in Agent update concurrency. The complete AgentUpdates suite passed on rerun
(69 tests). The live 159-second timing describes the earlier build. Installed
macOS and Windows acceptance of the new writer and loader is pending.

Local verification used the working tree over `02109704` on macOS 26.6.2 arm64,
Rust 1.98.1, Node 20.20.2 and pnpm 10.12.3. Renderer type checking, build,
formatting, and all 5,039 unit tests passed. The 79 TRAE bridge tests, 15 reward
helper tests, development helpers, and production dependency audit passed.
Cargo check, strict Clippy, and Rust formatting passed. The library run passed
7,956 tests, including the new TRAE and reward regressions, with 21 ignored and
two gateway policy assertions failing. Those two also failed in isolation.
The subsequent full Cargo command could not import `TargetIdentity` from a
concurrent change in the gateway-policy test source. Running the integration
targets separately passed all 167 tests. Installed-client and remote CI
verification remain pending.

## Cross-Agent parity for all four routing templates

All four routing group templates (`Smart`, `Capability`, `Speed`, and `Expiry`)
share per-turn reselection after closed tool rounds, multimodal/unsigned-thinking
projection for live classification, and cross-protocol `Compaction` rule
execution across connected Agents and external gateway routes. Dispatched
intent-classification requests share asynchronous usage accounting
(`proxy_request_logs`), structured classification/skip/failure logging, and
bounded difficulty (`easy` / `hard`) + failure indicators on the live routing
stage across all supported Agents. Active tool
continuations and opaque/signed provider state remain pinned to their observed
upstream owner, and unknown tool-call continuations fail closed.

Smart routing extracts the latest explicit user task from the inspected input
at every executable entry point in this matrix. Claude Desktop and Claude Code
can append separate system instructions after the user message. Verify both difficulty choices at the
Desktop HTTP entry point, including the selected upstream and the matching
Statistics row. Tool continuations, opaque history and privacy checks retain
their existing routing contracts. The December 7 Desktop regression uses the
role order and content types confirmed in a Cowork request index, with
synthetic text and loopback upstreams. Both task difficulties, selected targets
and classifier usage records passed. On macOS arm64, Cargo check, formatting,
strict Clippy, 8,249 library tests and 167 integration tests passed, with 33
library tests ignored. A live post-fix Desktop conversation remains unverified.

The same Agent and protocol matrix applies to exported intent-routing logs.
Every path using the intent classifier shares the request trace ID across
classification, route selection, attempts and the final outcome. Loopback
coverage exercises classifier failure and successful classification followed by
an upstream rejection and fallback. On macOS arm64, strict Clippy and the
final loopback regression passed. The regression checked a classifier 500,
a successful easy verdict followed by upstream 401 and fallback 200, and
classifier timeouts across the executable Agent and protocol matrix.
Native client runs and Windows verification remain pending. Doubao Work and
historical GLM have no intent-classification path.

The matrix below also applies to the Statistics request log on macOS and Windows.
Each connected Agent uses its existing protocol adapter and consumer attribution.
A dispatched classifier has one usage row with a localized verdict. Skipping
classification produces no row. Doubao Work and the inactive GLM identity have
no routing classifier. On the working tree based on `b93dce0d`, macOS arm64
verified the loopback Agent/protocol matrix, v24 usage migration and request-log
renderer. Type checking, renderer build, formatting, helper tests, production
dependency audit, Cargo check and strict Clippy passed. The suites passed
5,416 renderer tests, 8,248 Rust library tests and 167 integration tests,
with 33 library tests ignored. Installed clients and Windows WebView still
require native acceptance.

| Agent ID           | Entry point and protocol adapter                                                                      | Runtime and template behavior                                                                                                                               | Verification                                                                                                                                      |
| ------------------ | ----------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| `claude`           | Claude Code CLI `/connections/claude/v1/messages` (Anthropic)                                         | Per-turn reselection after closed `tool_use`/`tool_result` rounds, inline image + unsigned thinking classification, and Anthropic prompt compaction routing (including billing-header prefixes and preamble leads) | Loopback cross-Agent template matrix and unit fixtures. Native macOS and Windows client verification pending. |
| `claude-desktop`   | Desktop `/connections/claude-desktop/v1/messages` (Anthropic) with Desktop lead-model resolution      | Same Anthropic per-turn reselection, multimodal classification, and compaction routing without mislabeling compaction as title generation                   | Loopback cross-Agent template matrix and unit fixtures. Native macOS and Windows client verification pending.                                     |
| `codex`            | Desktop/CLI `/backend-api/codex/responses(/compact)` and `/intent/v1/responses(/compact)` (Responses) | Per-turn replay, empty reasoning cleanup, multimodal classification, and native/endpoint/header/user-prompt compaction (including closed `custom_tool_call` history and Chat-bridged empty-tools omission) with `varyai1:` checkpoints | Loopback cross-Agent template matrix and native replay/compaction suites. Native macOS and Windows client verification pending. |
| `t3code`           | Desktop managed Codex driver `/connections/t3code/v1/responses(/compact)` (Responses)                 | Shared Codex Responses replay (empty reasoning cleanup, per-turn reselection), multimodal classification, and endpoint/header compaction                    | Loopback cross-Agent template matrix and Responses checkpoint round-trip. Native macOS and Windows client verification pending.                   |
| `grokbuild`        | CLI `/connections/grokbuild/v1/responses(/compact)` and `/v1/chat/completions` (Responses/Chat)       | Per-turn reselection after closed tool rounds, multimodal classification, and endpoint/header/prompt compaction                                             | Loopback cross-Agent template matrix across Responses and Chat. Native macOS and Windows client verification pending.                             |
| `gemini`           | Gemini CLI `/connections/gemini/v1beta/models/*:generateContent` (Gemini Native)                      | Per-turn reselection after closed `functionCall`/`functionResponse` rounds, `inlineData` image classification, and `<state_snapshot>` compaction routing    | Loopback cross-Agent template matrix and Gemini projection unit tests. Native macOS and Windows client verification pending.                      |
| `opencode`         | CLI `/connections/opencode/v1/chat/completions` (Chat)                                                | Per-turn reselection after closed tool rounds, `image_url` classification, and OpenCode summarization compaction routing                                    | Loopback cross-Agent template matrix. Native macOS and Windows client verification pending.                                                       |
| `openclaw`         | Native provider registry `/connections/openclaw/v1/chat/completions` and `/gateway` (Chat)            | Per-turn reselection after closed tool rounds, `image_url` classification, and structured checkpoint compaction routing                                     | Loopback cross-Agent template matrix. Native macOS and Windows client verification pending.                                                       |
| `hermes`           | CLI `/connections/hermes/v1/chat/completions` and `/v1/messages` (Chat/Anthropic)                     | Per-turn reselection after closed tool rounds, multimodal classification, and context-compression prompt routing across Chat and Anthropic                  | Loopback cross-Agent template matrix across Chat and Anthropic. Native macOS and Windows client verification pending.                             |
| `pi`               | CLI `/connections/pi` across Chat, Anthropic, and Responses                                           | Per-turn reselection after closed tool rounds, multimodal classification, and prompt/endpoint compaction across all three protocols                         | Loopback cross-Agent template matrix across Chat, Anthropic, and Responses. Native macOS and Windows client verification pending.                 |
| `workbuddy`        | China Desktop `/connections/workbuddy/v1/chat/completions` (Chat)                                     | Per-turn reselection after closed tool rounds, `image_url` classification, and prompt compaction routing alongside visible-history recovery                 | Loopback cross-Agent template matrix and WorkBuddy history suites. Native macOS and Windows client verification pending.                          |
| `workbuddy-ai`     | International Desktop `/connections/workbuddy-ai/v1/chat/completions` (Chat)                          | Same per-turn reselection, `image_url` classification, and prompt compaction routing in the international scope                                             | Loopback cross-Agent template matrix and WorkBuddy history suites. Native macOS and Windows client verification pending.                          |
| `qoder`            | China Desktop `/connections/qoder/v1/chat/completions` (Chat)                                         | Per-turn reselection after closed tool rounds, `image_url` classification, and prompt compaction routing                                                    | Loopback cross-Agent template matrix. Native macOS and Windows client verification pending.                                                       |
| `doubaowork`       | Desktop native audit integration                                                                      | Dedicated audit integration without selectable VaryAI routing groups                                                                                        | Outside routing-group forwarding by design; source review.                                                                                        |
| `trae`             | China IDE/Agent `/connections/trae/v1/chat/completions` and `/v1/responses(/compact)`                 | Per-turn reselection (preserving rewritten Chat tool-ID matching), multimodal classification, and prompt/endpoint compaction                                | Loopback cross-Agent template matrix across Chat and Responses, plus TRAE projection tests. Native macOS and Windows client verification pending. |
| `trae-intl`        | International IDE/Agent `/connections/trae-intl/v1/chat/completions` and `/v1/responses(/compact)`    | Same per-turn reselection, rewritten tool-ID matching, multimodal classification, and prompt/endpoint compaction in the international scope                 | Loopback cross-Agent template matrix across Chat and Responses. Native macOS and Windows client verification pending.                             |
| `kimi`             | CLI `/connections/kimi/v1/chat/completions` (Chat)                                                    | Per-turn reselection after closed tool rounds, `image_url` classification, and prompt compaction routing                                                    | Loopback cross-Agent template matrix. Native macOS and Windows client verification pending.                                                       |
| `qwen`             | CLI `/connections/qwen/v1/chat/completions` (Chat)                                                    | Per-turn reselection after closed tool rounds, `image_url` classification, and prompt compaction routing                                                    | Loopback cross-Agent template matrix. Native macOS and Windows client verification pending.                                                       |
| `zcode`            | Desktop `/connections/zcode/v1/chat/completions` (Chat)                                               | Per-turn reselection after closed tool rounds, `image_url` classification, and prompt compaction routing                                                    | Loopback cross-Agent template matrix. Native macOS and Windows client verification pending.                                                       |
| `deepseek-harness` | Desktop/CLI `/connections/deepseek-harness` across Chat, Anthropic, and Responses                     | Per-turn reselection after closed tool rounds, multimodal classification, and prompt/endpoint compaction alongside owned-tool-history recovery              | Loopback cross-Agent template matrix across Chat, Anthropic, and Responses. Native macOS and Windows client verification pending.                 |
| `glm`              | Historical inactive identity retained for stored data compatibility                                   | No active routing-group picker or connection ingress                                                                                                        | Outside routing-group forwarding by design; source review.                                                                                        |

## Live route graph titles for TRAE and WorkBuddy

| Agent ID           | Entry point and title source                                                           | Runtime and UI                                                            | Verification                                                                                                |
| ------------------ | -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| `trae`             | CN IDE and Agent windows, managed Chat/Responses, native renderer logs                 | Resolve the exact local conversation, including titles in rotated logs    | Native macOS log evidence and gateway fixtures. Windows native verification pending.                        |
| `trae-intl`        | International IDE and Agent windows, separate managed Chat/Responses and renderer logs | Accept the international chat logger and keep edition-specific titles     | Native macOS log evidence and gateway fixtures. Windows native verification pending.                        |
| `workbuddy`        | China Desktop and native SDK, managed Chat/Messages/Responses, China session database  | Match the native conversation ID and display the current title            | Both edition schemas observed on macOS. Gateway and database fixtures. Windows native verification pending. |
| `workbuddy-ai`     | International Desktop and native SDK, separate International session database          | Same graph behavior with title lookup scoped to the international edition | Both edition schemas observed on macOS. Gateway and database fixtures. Windows native verification pending. |
| `claude`           | CLI Messages and local project logs                                                    | Existing explicit session title                                           | Existing identity and graph regressions.                                                                    |
| `claude-desktop`   | Desktop Messages                                                                       | Existing session reference                                                | Existing identity and graph regressions.                                                                    |
| `codex`            | Desktop/CLI Responses and local thread index                                           | Existing explicit thread title                                            | Existing identity and graph regressions.                                                                    |
| `gemini`           | CLI Gemini Native                                                                      | Existing session reference                                                | Existing identity and graph regressions.                                                                    |
| `grokbuild`        | CLI Responses and local conversation logs                                              | Existing explicit conversation title                                      | Existing identity and graph regressions.                                                                    |
| `opencode`         | CLI shared route and local session database                                            | Existing explicit session title                                           | Existing identity and graph regressions.                                                                    |
| `openclaw`         | Native gateway and local Agent session store                                           | Existing explicit session title                                           | Existing identity and graph regressions.                                                                    |
| `hermes`           | CLI shared Chat and local session store                                                | Existing explicit session title                                           | Existing identity and graph regressions.                                                                    |
| `pi`               | CLI shared route and local session logs                                                | Existing explicit session title                                           | Existing identity and graph regressions.                                                                    |
| `qoder`            | CN Desktop shared and native gateway                                                   | Existing session reference                                                | Existing identity and graph regressions.                                                                    |
| `doubaowork`       | Desktop native audit integration                                                       | No applicable graph title adapter                                         | Source review.                                                                                              |
| `kimi`             | Native provider and shared route                                                       | Existing session reference                                                | Existing identity and graph regressions.                                                                    |
| `qwen`             | CLI shared route                                                                       | Existing session reference                                                | Existing identity and graph regressions.                                                                    |
| `zcode`            | Desktop shared route and task index                                                    | Existing explicit session title                                           | Existing identity and graph regressions.                                                                    |
| `deepseek-harness` | Desktop/CLI shared routes and local session store                                      | Existing explicit session title                                           | Existing identity and graph regressions.                                                                    |
| `glm`              | Historical identity                                                                    | No applicable graph title adapter                                         | Source review.                                                                                              |
| `t3code`           | Desktop managed Codex and shared route                                                 | Existing session reference                                                | Existing identity and graph regressions.                                                                    |

The reported TRAE CN request had a matching native title event in
`renderer.1.log`. The international client used the `trae-chat-core` log
category for its title event. Both are now accepted alongside active logs.
The title join requires an explicit session identifier and rejects conflicting
identifiers. WorkBuddy reads `sessions.id`, `custom_title` and `title` from the
edition's database in read-only mode and excludes deleted sessions.

A follow-up native TRAE CN chat showed a valid title in the active log while
the live graph still displayed the session reference. For either TRAE edition,
the managed Chat and Responses paths can correlate an otherwise unidentified
request with one native local turn using the exact user text and request time.
Multiple matching sessions leave the reference in place. In the native macOS
TRAE CN probe, the gateway extracted the exact text from `user_input`, while
the renderer recorded the same text in the serialized `query` part's
`data.content`. A second provider request for that turn arrived 10 seconds
later. The parser decodes this native envelope and the live join allows a
30-second window for additional requests. The desktop UI retest is pending.

Native macOS inspection confirmed the two TRAE log layouts and the two
WorkBuddy database schemas. The regressions reproduce the missing titles and
check the current and rotated log formats, edition isolation, invalid or
missing identifiers, and the WorkBuddy gateway-to-graph join. Actual request
headers from the reported TRAE turn and end-to-end rendering with the rebuilt
desktop remain unverified.

The macOS 26.6.2 arm64 working tree over `24aceae6` reproduced all three
focused failures and passed the three regressions after the fix. The renderer
type check, build and formatting passed, along with 5,014 unit tests, the
development helpers and the production dependency audit. The toolchain was
Rust 1.98.1, Node 20.20.2 and pnpm 10.12.3.

## TRAE provider Responses routes after restarting VaryAI

| Agent                               | Entry point and adapter                                                                   | Runtime and UI checks                                                                                                                                          | Verification                                                                                                                                                                                                                                                                      |
| ----------------------------------- | ----------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| TRAE CN                             | VaryAI-managed provider profile and the native Responses adapter in IDE and Agent windows | Startup refreshes model entries owned by the current profile. The managed endpoint routes with either official-session audit setting.                          | The migrated existing chat used native Responses after only VaryAI restarted on macOS. Its reply, route graph and redaction toast were observed. Windows native verification pending.                                                                                             |
| TRAE International                  | Separate provider namespace, edition bridge, and shared model catalog                     | The native Responses provider and shared catalog can coexist. Startup queues international delivery separately. Normal exit preserves the shared model IDs.    | The same Agent chat used the shared GLM model after only VaryAI restarted on macOS. Its reply, route graph and redaction toast were observed. The standalone Responses provider has projection and loopback restart coverage. Standalone native and Windows verification pending. |
| Other Agents in the inventory below | Their existing launch, connection and gateway entry points                                | Provider Responses projection and route delivery are scoped to the two TRAE editions. Hermes protocol conversion retains its branch of the same HTTP endpoint. | Source review and existing protocol regressions.                                                                                                                                                                                                                                  |

The previous code tied both endpoint projection and admission at the provider
Responses endpoint to the official-session audit flag. The regression failed
with the original upstream address and HTTP 400 when the flag was off. It now
exercises the existing endpoint across a local gateway restart and verifies
stream bytes, provider attribution, text audit blocking and rejected input.

The original CN chat had selected a direct model entry with a different native
ID from the VaryAI-managed entry. The chat was switched to the managed entry in
the native model picker. Normal VaryAI exit now preserves the published shared
catalogs for both editions and restores launch settings owned by VaryAI.
Explicit disconnect still withdraws the catalogs.

On November 26, 2026, the international app restarted once for first-time
connection setup. After collecting a baseline from each native chat, VaryAI
quit normally and was relaunched. Both TRAE process start times and both native
conversation IDs matched across the restart. The International shared chat at
20:06 and the original CN Responses chat at 20:07 both entered the loopback
gateway, returned the requested reply, and displayed a redaction toast for a
synthetic phone sample. The live route graph showed both editions and the
selected upstream in their respective requests. CN official-session auditing
was off during the live checks.

The working tree over `24aceae6` passed the full Cargo suite with 8,101
passes and 21 ignored, strict Clippy, Cargo check, Rust and renderer formatting,
renderer type checking and build, 5,014 renderer tests, and 74 TRAE bridge
tests on macOS 26.6.2 arm64. The production dependency audit found no known
vulnerabilities. Rust used 1.98.1, Node used 20.20.2, and pnpm used 10.12.3.
Application-crate test builds used reduced debug information and disabled
incremental compilation. Remote CI is pending.

## TRAE CN connection reports from the November 26 Mina view

The 14-report view lists five open TRAE CN issues in rows 3–7. This pass
checks publication order, connection status after a restart, connection time,
text auditing in Auto mode, and the source of conversation titles.

| Agent                               | Entry point and adapter                                       | Runtime and UI checks                                                                                                                   | Verification                                                                |
| ----------------------------------- | ------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| `trae`                              | CN Desktop, shared model catalog and official-session audit   | First publication with a non-first model, pending selection, inactive route, connection latency, text audit notification and live title | Isolated fixtures on macOS. Native macOS and Windows acceptance pending.    |
| `trae-intl`                         | International Desktop, separate outbox and shared model route | Same shared catalog and status cases, separate edition identity                                                                         | Same synthetic catalog checks. Native macOS and Windows acceptance pending. |
| Other Agents in the inventory below | Their individual desktop/CLI adapters and ingress paths       | Their connection commands do not use the TRAE outbox or its status projection                                                           | Source review for scope                                                     |

On the first catalog delivery, the saved starting model now appears first.
Changing that selection after delivery preserves the catalog order. Status
polling reads the native acknowledgment and the local route separately. An
active connection saves the model choice and lets background delivery apply
it, so the switch can return while a native acknowledgment is pending.
First-open selection, catalog completeness after a native restart, and elapsed
connection time still need measurements from the affected desktop.

The audit screenshot shows a phone number submitted in a normal chat with the
official Auto model selected. This exercises text auditing. The shared model
connection suspends CN official-session inspection. A message sent through a
VaryAI model follows the gateway text policy. A native Auto audit requires its
own enabled and connected audit mode. The picker and CN audit notice explain
the distinction. The existing compact Chinese phone fixture and shared gateway
matrix cover text recognition and routing. An Auto event and notification
from the reported desktop remain unverified.

TRAE CN's chat and SOLO clients both apply the title from
`RealtimeEventService.handleSessionUpdated` to the session identified by
`chat_session_id`. The same event writes `chat_session_id`, `title` and
`updated_at` to the window's `renderer.log`. On macOS the logs are in
`~/Library/Application Support/Trae CN/logs`. On Windows the root is
`%APPDATA%/Trae CN/logs`. The international edition has its own `Trae` root.
Three distinct title-bearing updates were observed on the installed CN client.
The production reader returned the same three pairs on its initial and
cached reads. Both installed macOS editions use the same title handler in
their chat and SOLO bundles. The separate IDE chat index contained no titles
on this machine.

The live graph joins a local request's explicit `chat_session_id` or
`metadata.session_id` to these events and uses the newest title by update
time. Tests cover concurrent requests in both editions, renamed and cleared
titles, older updates, incomplete and unrelated log records, and absent or
conflicting request IDs. Requests without a matching native ID have no
title. The available gateway records predated all three retained title
events. An end-to-end native gateway request and a Windows run are pending.

The macOS 26.6.2 arm64 working tree over `24aceae6` passed type checking,
the renderer build, both formatting checks, 5,014 renderer tests, Cargo check,
strict Clippy and the full Cargo suite (8,101 passed and 21 ignored). A
loopback test exercised the normal TRAE streaming endpoint while the
upstream was waiting. The development helpers and production dependency
audit passed. Tool versions were Rust 1.98.1, Node 20.20.2 and pnpm 10.12.3.
The Rust tests used reduced debug information and disabled incremental
compilation for the application crate after the initial build exhausted
the available disk space. Remote CI has not been run for this working tree.

## Routing group fallback after upstream HTTP 400 and 520

The shared attempt loop will advance an unbound inference request after an
explicit upstream HTTP 400, before publishing model output. The next attempt
must already be eligible under the group and caller policy. Bound continuations,
local request validation, and security decisions retain their existing behavior.
The route graph records each attempted candidate and its original status.
Native configuration and picker state continue through the existing adapters.
The November 27 TRAE CN report had five eligible members. The first member
returned HTTP 520 and the router returned 502 after one attempt. Extend the
same shared policy to advance an unpinned request after a confirmed HTTP 520.
The inventory below applies to this change. Cover managed and external gateway
admission with the bound-key regression and both TRAE editions with a native
Chat streaming fixture. The fixtures must show the original 520 in the trace
and delivery of the fallback's output. Native acceptance remains pending.

| Agent ID           | Entry point and adapter                                   | Runtime and UI                                             | Verification plan                                     |
| ------------------ | --------------------------------------------------------- | ---------------------------------------------------------- | ----------------------------------------------------- |
| `claude`           | Claude Code CLI and shared Messages                       | Shared retry and route trace                               | Managed ingress and Messages fixtures                 |
| `claude-desktop`   | Native Desktop Messages and managed connection            | Shared retry and route trace                               | Managed ingress and Messages fixtures                 |
| `codex`            | Desktop/CLI native Responses and temporary group          | Shared retry, route trace and preserved response ownership | Both Responses ingress paths and pinned continuations |
| `gemini`           | Gemini CLI connection and Gemini Native                   | Shared retry and route trace                               | Managed ingress and Gemini Native fixtures            |
| `grokbuild`        | CLI managed provider connection                           | Shared retry and route trace                               | Managed ingress and conversion fixtures               |
| `opencode`         | CLI catalog and managed connection                        | Shared retry and route trace                               | Managed ingress and conversion fixtures               |
| `openclaw`         | Native provider registry and managed/external gateway     | Shared retry and route trace                               | Managed ingress and external gateway fixtures         |
| `hermes`           | CLI managed Chat connection                               | Shared retry and route trace                               | Managed ingress and Chat fixtures                     |
| `pi`               | CLI provider-scoped ingress                               | Shared retry and route trace                               | Managed ingress and Chat fixtures                     |
| `workbuddy`        | China Desktop, managed gateway and native Chat            | Shared retry and route trace                               | Managed ingress and conversion fixtures               |
| `workbuddy-ai`     | International Desktop, managed gateway and native Chat    | Shared retry and route trace                               | Managed ingress and conversion fixtures               |
| `qoder`            | China Desktop native adapter and managed gateway          | Shared retry and route trace                               | Managed ingress and conversion fixtures               |
| `doubaowork`       | Native audit integration                                  | Dedicated audit UI without selectable routing groups       | Outside group forwarding, source review               |
| `trae`             | China IDE/Agent bridge and managed Chat/Responses         | Shared retry and route trace                               | Both managed Chat and Responses fixtures              |
| `trae-intl`        | International IDE/Agent bridge and managed Chat/Responses | Shared retry and route trace                               | Both managed Chat and Responses fixtures              |
| `kimi`             | Native provider projection and managed gateway            | Shared retry and route trace                               | Managed ingress and conversion fixtures               |
| `qwen`             | CLI model settings and managed gateway                    | Shared retry and route trace                               | Managed ingress and conversion fixtures               |
| `zcode`            | Desktop model catalog and managed gateway                 | Shared retry and route trace                               | Managed ingress and conversion fixtures               |
| `deepseek-harness` | Desktop/CLI native model catalog and managed gateway      | Shared retry and route trace                               | Managed ingress and conversion fixtures               |
| `glm`              | Historical identity retained for existing records         | No active routing-group picker                             | Outside managed group forwarding, source review       |
| `t3code`           | Desktop managed Codex instances and shared ingress        | Shared retry and route trace                               | Managed ingress and Responses fixtures                |

The loop uses the same code on macOS and Windows. Installed Agent self-tests
are tracked separately from loopback fixtures.

## Harness connection without a session helper

| Agents                                             | Entry points and adapters                                                     | Runtime and UI                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | Verification                                                                                                      |
| -------------------------------------------------- | ----------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| DeepSeek Harness                                   | Desktop Cordis projection and credential store, main/tray connect and refresh | Do not install or check a session script. Use supplied native session IDs, with off-hot-path Magpie-style read-only `$DSH_HOME/sessions/` (`Convs`, `TurnConvs`, `ResponseIDs`, and fork safety) correlation for live route graph titles and async tool-risk observations on macOS and Windows; ambiguous or uncorrelated events remain unattributed. (`harness-session-id.mjs`, `harness-session-id.node.cjs`, `deepseek_harness/session.rs`, `sessionHeader`, and `x-vary-harness-session-id` ingress support have been removed.) | Temporary profile, session-index, trace, and tool-risk worker tests; Windows and macOS native acceptance pending. |
| All other managed Agents and variants listed below | Existing native adapters and CLI/desktop entry points                         | No change to configuration, session extraction, forwarding or UI                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | Outside this Harness-only adapter; no new native acceptance claimed.                                              |

## Manual reconnect feedback

| Agent IDs                                                                                                                                                                                                      | Entry points and adapters                                                                                               | Runtime and UI                                                                                                                                                                                                                                                                                               | Verification                                                                                                                       |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------- |
| `deepseek-harness`                                                                                                                                                                                             | Main and tray Agents views, reconnect button and connection switch; shared Harness Desktop profile on Windows and macOS | Keep the recovery status and action in the row; show one result toast per explicit reconnect attempt, including retries; polling stays silent. When both managed entries are gone, rebuild from the current native files without first deleting the connection record. No forwarding or CLI protocol change. | Renderer failures and synthetic two-file reconnect, retry and disconnect regressions; native acceptance pending on both platforms. |
| `claude` | Existing entry points and native adapters in the inventory below                                                        | A reconnect button or recovery switch uses the shared manual-result toast. No change to which actions are available, native adapters or routing.                                                                                                                                                             | Parameterized renderer tests against the managed inventory; native acceptance pending.                                             |
| `claude-desktop` | Existing entry points and native adapters in the inventory below                                                        | A reconnect button or recovery switch uses the shared manual-result toast. No change to which actions are available, native adapters or routing.                                                                                                                                                             | Parameterized renderer tests against the managed inventory; native acceptance pending.                                             |
| `codex` | Existing entry points and native adapters in the inventory below                                                        | A reconnect button or recovery switch uses the shared manual-result toast. No change to which actions are available, native adapters or routing.                                                                                                                                                             | Parameterized renderer tests against the managed inventory; native acceptance pending.                                             |
| `gemini` | Existing entry points and native adapters in the inventory below                                                        | A reconnect button or recovery switch uses the shared manual-result toast. No change to which actions are available, native adapters or routing.                                                                                                                                                             | Parameterized renderer tests against the managed inventory; native acceptance pending.                                             |
| `grokbuild` | Existing entry points and native adapters in the inventory below                                                        | A reconnect button or recovery switch uses the shared manual-result toast. No change to which actions are available, native adapters or routing.                                                                                                                                                             | Parameterized renderer tests against the managed inventory; native acceptance pending.                                             |
| `opencode` | Existing entry points and native adapters in the inventory below                                                        | A reconnect button or recovery switch uses the shared manual-result toast. No change to which actions are available, native adapters or routing.                                                                                                                                                             | Parameterized renderer tests against the managed inventory; native acceptance pending.                                             |
| `openclaw` | Existing entry points and native adapters in the inventory below                                                        | A reconnect button or recovery switch uses the shared manual-result toast. No change to which actions are available, native adapters or routing.                                                                                                                                                             | Parameterized renderer tests against the managed inventory; native acceptance pending.                                             |
| `hermes` | Existing entry points and native adapters in the inventory below                                                        | A reconnect button or recovery switch uses the shared manual-result toast. No change to which actions are available, native adapters or routing.                                                                                                                                                             | Parameterized renderer tests against the managed inventory; native acceptance pending.                                             |
| `pi` | Existing entry points and native adapters in the inventory below                                                        | A reconnect button or recovery switch uses the shared manual-result toast. No change to which actions are available, native adapters or routing.                                                                                                                                                             | Parameterized renderer tests against the managed inventory; native acceptance pending.                                             |
| `workbuddy` | Existing entry points and native adapters in the inventory below                                                        | A reconnect button or recovery switch uses the shared manual-result toast. No change to which actions are available, native adapters or routing.                                                                                                                                                             | Parameterized renderer tests against the managed inventory; native acceptance pending.                                             |
| `workbuddy-ai` | Existing entry points and native adapters in the inventory below                                                        | A reconnect button or recovery switch uses the shared manual-result toast. No change to which actions are available, native adapters or routing.                                                                                                                                                             | Parameterized renderer tests against the managed inventory; native acceptance pending.                                             |
| `qoder` | Existing entry points and native adapters in the inventory below                                                        | A reconnect button or recovery switch uses the shared manual-result toast. No change to which actions are available, native adapters or routing.                                                                                                                                                             | Parameterized renderer tests against the managed inventory; native acceptance pending.                                             |
| `doubaowork` | Existing entry points and native adapters in the inventory below                                                        | A reconnect button or recovery switch uses the shared manual-result toast. No change to which actions are available, native adapters or routing.                                                                                                                                                             | Parameterized renderer tests against the managed inventory; native acceptance pending.                                             |
| `trae` | Existing entry points and native adapters in the inventory below                                                        | A reconnect button or recovery switch uses the shared manual-result toast. No change to which actions are available, native adapters or routing.                                                                                                                                                             | Parameterized renderer tests against the managed inventory; native acceptance pending.                                             |
| `trae-intl` | Existing entry points and native adapters in the inventory below                                                        | A reconnect button or recovery switch uses the shared manual-result toast. No change to which actions are available, native adapters or routing.                                                                                                                                                             | Parameterized renderer tests against the managed inventory; native acceptance pending.                                             |
| `kimi` | Existing entry points and native adapters in the inventory below                                                        | A reconnect button or recovery switch uses the shared manual-result toast. No change to which actions are available, native adapters or routing.                                                                                                                                                             | Parameterized renderer tests against the managed inventory; native acceptance pending.                                             |
| `qwen` | Existing entry points and native adapters in the inventory below                                                        | A reconnect button or recovery switch uses the shared manual-result toast. No change to which actions are available, native adapters or routing.                                                                                                                                                             | Parameterized renderer tests against the managed inventory; native acceptance pending.                                             |
| `zcode` | Existing entry points and native adapters in the inventory below                                                        | A reconnect button or recovery switch uses the shared manual-result toast. No change to which actions are available, native adapters or routing.                                                                                                                                                             | Parameterized renderer tests against the managed inventory; native acceptance pending.                                             |
| `t3code` | Existing entry points and native adapters in the inventory below                                                        | A reconnect button or recovery switch uses the shared manual-result toast. No change to which actions are available, native adapters or routing.                                                                                                                                                             | Parameterized renderer tests against the managed inventory; native acceptance pending.                                             |

Historical `glm` has no managed row or manual reconnect action.

## Routing failover after an unreadable Codex rejection

The change is scoped to an explicit retryable HTTP rejection on the native
Codex Responses path when reading its error body fails. The existing attempt
plan applies to unpinned requests. The gateway keeps the original status and
rate-limit headers for scheduling. Pinned continuations retain their existing
failure handling. No Agent picker or native configuration adapter changes.

| Agent ID           | Entry point and native adapter                                       | Runtime and UI                                                                                                      | Verification plan on macOS and Windows                            |
| ------------------ | -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------- |
| `claude`           | Shared Messages route and CLI settings                               | Existing fallback and route trace                                                                                   | Existing gateway fixtures, native pending                         |
| `claude-desktop`   | Dedicated Messages ingress and Desktop profile                       | Existing fallback and route trace                                                                                   | Existing gateway fixtures, native pending                         |
| `codex`            | Desktop/CLI managed and temporary Responses routes                   | Unpinned retries retain the rejection status when the body cannot be read. Pinned continuations retain their owner. | New loopback regression, existing replay fixtures, native pending |
| `gemini`           | Shared Gemini ingress and CLI settings                               | Existing fallback and route trace                                                                                   | Existing gateway fixtures, native pending                         |
| `grokbuild`        | CLI shared provider-selected ingress                                 | Existing fallback and route trace                                                                                   | Existing gateway fixtures, native pending                         |
| `opencode`         | CLI shared model catalog and provider-selected ingress               | Existing fallback and route trace                                                                                   | Existing gateway fixtures, native pending                         |
| `openclaw`         | Native provider and model registry or external gateway               | Existing fallback on external gateway                                                                               | Existing gateway fixtures, native pending                         |
| `hermes`           | Shared Chat ingress and CLI profile                                  | Existing fallback and route trace                                                                                   | Existing gateway fixtures, native pending                         |
| `pi`               | Shared provider-scoped ingress and CLI model registry                | Existing fallback and route trace                                                                                   | Existing gateway fixtures, native pending                         |
| `workbuddy`        | China Desktop shared and native Chat ingress                         | Existing fallback and route trace                                                                                   | Existing gateway fixtures, native pending                         |
| `workbuddy-ai`     | International Desktop shared Chat ingress                            | Existing fallback and route trace                                                                                   | Existing gateway fixtures, native pending                         |
| `qoder`            | China Desktop shared and native gateway                              | Existing fallback and route trace                                                                                   | Existing gateway fixtures, native pending                         |
| `doubaowork`       | Native audit integration                                             | Dedicated audit UI                                                                                                  | Source review, outside this forwarding path                       |
| `trae`             | China Desktop bridge and shared ingress                              | Existing fallback and route trace                                                                                   | Existing gateway fixtures, native pending                         |
| `trae-intl`        | International Desktop bridge and shared ingress                      | Existing fallback and route trace                                                                                   | Existing gateway fixtures, native pending                         |
| `kimi`             | Native provider projection and shared ingress                        | Existing fallback and route trace                                                                                   | Existing gateway fixtures, native pending                         |
| `qwen`             | CLI model settings and shared ingress                                | Existing fallback and route trace                                                                                   | Existing gateway fixtures, native pending                         |
| `zcode`            | Desktop model catalog and shared ingress                             | Existing fallback and route trace                                                                                   | Existing gateway fixtures, native pending                         |
| `deepseek-harness` | Native model catalog and shared protocol routes                      | Existing fallback and route trace                                                                                   | Existing gateway fixtures, native pending                         |
| `glm`              | Historical app identity retained for existing data and proxy records | No managed picker or affected Responses path                                                                        | Source review, outside this forwarding path                       |
| `t3code`           | Desktop managed Codex instances and shared ingress                   | Existing T3 Code route and trace                                                                                    | Existing gateway fixtures, native pending                         |

## DeepSeek Harness restart with unknown freshness

DeepSeek Harness has a desktop-only installation indicator and separate CLI
entry point. In the main and tray Agents view, an installed desktop on macOS
or Windows can offer its confirmed restart action after connection status loads
even when desktop freshness is missing or unknown. The existing bundle or
process identity checks still control the native action. Recovery-pending and
unsupported states suppress this fallback. The CLI starts a new session.
The renderer records confirmed restart success for the current workspace and
hides the fallback until another successful configuration change. A failed
restart stays retryable, and fresh restart requirements from the native state
still take precedence.

The other Agent rows in the inventory above retain their own restart or new
session entry points and native adapters. The test plan checks macOS, Windows,
unsupported hosts, and both layouts in the renderer. Native acceptance remains
pending on both desktop platforms.

## Windows desktop restart process identity

DeepSeek Harness was registered for Windows restart and installation lookup, but
its running-process scan fell back to the Claude Desktop executable name. This
could skip the quit step and prevent restart verification. This repair covers
process selection and relaunch only. Codex installation detection also accepts a
classic desktop layout that the former Store-only restart adapter did not handle.
The Windows follow-up keeps the verified package path and adds only known classic
Codex desktop paths. Confirmation, routing, configuration and payloads are unchanged.
The main and tray views continue to use the same lifecycle command. macOS
identifies apps by bundle ID, so it does not need the Windows filename fix.

| Agent ID           | Entry point and native adapter                                                             | Runtime and UI scope                                                                                                              | Verification                                                                                      |
| ------------------ | ------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| `claude`           | CLI session                                                                                | No desktop restart change                                                                                                         | Source review                                                                                     |
| `claude-desktop`   | Desktop; macOS bundle and Windows `claude.exe`                                             | Keep its own process selection, not a fallback for another Agent                                                                  | Synthetic Windows mapping passed; native not run                                                  |
| `codex`            | CLI and desktop; macOS bundle, Windows Store and classic desktop                           | Store activation for packaged Codex; verified executable relaunch for classic Codex; CLI and ChatGPT remain excluded              | Synthetic process identity, stopped/running lifecycle and launch selection passed; native pending |
| `gemini`           | CLI session                                                                                | No desktop restart change                                                                                                         | Source review                                                                                     |
| `grokbuild`        | CLI session                                                                                | No desktop restart change                                                                                                         | Source review                                                                                     |
| `opencode`         | CLI session                                                                                | No desktop restart change                                                                                                         | Source review                                                                                     |
| `openclaw`         | Service/session                                                                            | No desktop restart change                                                                                                         | Source review                                                                                     |
| `hermes`           | Service/session                                                                            | No desktop restart change                                                                                                         | Source review                                                                                     |
| `pi`               | CLI session                                                                                | No desktop restart change                                                                                                         | Source review                                                                                     |
| `workbuddy`        | China desktop; macOS bundle and Windows `WorkBuddy.exe` with edition-specific path         | Preserve edition isolation                                                                                                        | Synthetic Windows mapping passed; native not run                                                  |
| `workbuddy-ai`     | International desktop; macOS bundle and Windows `WorkBuddy.exe` with edition-specific path | Preserve edition isolation                                                                                                        | Synthetic Windows mapping passed; native not run                                                  |
| `qoder`            | Qoder CN desktop; macOS bundle and Windows `Qoder CN.exe`                                  | Preserve process selection                                                                                                        | Synthetic Windows mapping passed; native not run                                                  |
| `doubaowork`       | macOS desktop audit launch                                                                 | No Windows lifecycle selector                                                                                                     | Synthetic Windows exclusion passed; native not run                                                |
| `trae`             | TRAE CN desktop bridge; macOS bundle and Windows `Trae CN.exe`                             | Preserve edition isolation                                                                                                        | Synthetic Windows mapping passed; native not run                                                  |
| `trae-intl`        | TRAE International desktop bridge; macOS bundle and Windows `Trae.exe`                     | Preserve edition isolation                                                                                                        | Synthetic Windows mapping passed; native not run                                                  |
| `kimi`             | CLI session and macOS desktop bundle                                                       | No Windows lifecycle selector                                                                                                     | Synthetic Windows exclusion passed; native not run                                                |
| `qwen`             | CLI session                                                                                | No desktop restart change                                                                                                         | Source review                                                                                     |
| `zcode`            | Desktop; macOS bundle and Windows `ZCode.exe`                                              | Preserve process selection                                                                                                        | Synthetic Windows mapping passed; native not run                                                  |
| `deepseek-harness` | Desktop and separate CLI; macOS `com.deepseek.dsh`, Windows `DeepSeek Harness.exe`         | Select the verified desktop in the running and reopened states; do not select the CLI or same-name copies outside supported roots | Synthetic Windows lifecycle passed; macOS bundle identity regression retained; native not run     |
| `glm`              | Historical identity only                                                                   | No managed desktop restart                                                                                                        | Source review                                                                                     |
| `t3code`           | Desktop-managed Codex; macOS bundle and Windows standard/Alpha/Beta executable names       | Preserve variant selection                                                                                                        | Synthetic Windows mapping passed; native not run                                                  |

The two new regressions failed with the original executable mapping and passed
with the corrected one. On a Windows test machine, verify both supported install
locations with the desktop running and stopped. For the running case, change the
default model, confirm restart, verify the original process exits and a new
instance opens, then check the model in a new session. On macOS, repeat the
confirmed restart smoke test against the existing bundle adapter. For Codex, verify the Store and standard classic installers with the desktop
running and stopped. Only the Store path uses package activation; automatic
whole-app recovery remains Store-only. Verify that standalone and bundled CLI
processes and the regular ChatGPT desktop are not selected. No native restart
was performed for this repair.

## Gemini CLI disconnect guidance

Gemini CLI's main and tray Agents views explain that an existing terminal
session loads the restored configuration when reopened. Its native environment
and settings restoration continue through the existing Gemini projection on
macOS and Windows. The other Agents in the inventory above retain their
current disconnect guidance and adapters. The dialog test exercises Gemini,
Claude Code, Codex, and Pi. The affected Gemini terminal session is unverified.

## November 26 bug tracker follow-up

The open Chrome view contained 17 reports. Row numbers below refer to the
observed flat list order. Older reports are compared with the current branch
before deciding whether another change is needed.

| Row | Report                                                                              | Current evidence and acceptance                                                                                                                                                                                                                                                                                                                                        |
| --- | ----------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Key that permits a group rejects direct member requests                             | A selected published group grants its available exact provider/model routes to bound local Agents, including direct selection. Native retest pending.                                                                                                                                                                                                                  |
| 2   | Key that permits a direct model rejects a group containing it                       | Bound local Agents can use a published group with the key's allowed provider/model routes. The policy applies to initial attempts, fallback and the classifier. Native retest pending.                                                                                                                                                                                 |
| 3   | DeepSeek Harness has no restart button after connection or model changes            | Reproduced missing action when freshness is unknown or absent. Added the installed-desktop fallback with confirmation and unchanged identity checks. Native retest pending.                                                                                                                                                                                            |
| 4   | ZCode starts with a different default model after restart                           | The recording shows a direct model in the restarted task composer while VaryAI shows a routing group. The installed build has a managed default and a matching rule on disk. Native new-chat readback with the reported configuration is pending.                                                                                                                      |
| 5   | TRAE CN stays in the waiting state after restart with an incomplete catalog         | Existing bridge delivery and native starting-model retry are present. The failed window/catalog state has not been reproduced in the reported client.                                                                                                                                                                                                                  |
| 6   | TRAE CN produces no risk prompt or event                                            | The attachment shows a normal chat with the official Auto model. See the text-audit follow-up above.                                                                                                                                                                                                                                                                   |
| 7   | TRAE CN first opens with the wrong default model                                    | The existing startup selection retry waits for the native catalog and restored selection. The reported first-open path still needs a native retest.                                                                                                                                                                                                                    |
| 8   | TRAE CN model connection is slow                                                    | Current source separates bridge reconnect work from the local switch lock. A timing trace from the affected operation is missing.                                                                                                                                                                                                                                      |
| 9   | TRAE CN routing graph lacks conversation titles                                     | The live graph reads the native session-title updates described above. A native request without an explicit session ID still has no title.                                                                                                                                                                                                                             |
| 10  | Gemini appears disconnected in VaryAI while the existing CLI displays its old model | The two screenshots show a disconnected VaryAI row and an open CLI model label. Added the existing restart guidance to Gemini's disconnect confirmation. The terminal's effective route remains unverified.                                                                                                                                                            |
| 11  | Codex started at system login has a stale model and catalog                         | Current source has a separate desktop refresh and catalog cache lifecycle. The reported system-login startup sequence is unreproduced.                                                                                                                                                                                                                                 |
| 12  | Qoder CN calendar misses a successful daily claim                                   | The existing campaign-window parser and cache-update repair covers the reported November 17 date pattern. Native verification with the reporter's account is pending.                                                                                                                                                                                                  |
| 13  | Qoder CN automatic check-in toggle is slow                                          | Existing account-identity and settings-write changes separate preference persistence from reward observation. Native latency after the repair remains unmeasured.                                                                                                                                                                                                      |
| 14  | Easy and hard prompts use the hard-task member                                      | Existing classifier fixtures verify both choices and deadline behavior for both WorkBuddy editions. The reported group and classifier outcome need a native retest.                                                                                                                                                                                                    |
| 15  | Compaction does not use the configured member                                       | Fixed bounded-lead (`2048`-byte) Agent compaction prompt matching (including Codex user-message checkpoint compaction and Claude Code billing-header prefixes), empty-tools Chat/Anthropic `tool_choice`/`parallel_tool_calls` omission, closed `custom_tool_call` compaction portability, and agent-scoped deterministic compaction rule matching (`compaction_routes_codex_user_prompt_custom_tools_claude_billing_and_chat_bridge`). Installed-client Windows/macOS retest of the original case is pending. |
| 16  | Quota routing shows an unconfigured initial model                                   | This branch already restricts matching-protocol preference to variants of the approved member. The original recording still needs correlation with an actual upstream attempt.                                                                                                                                                                                         |
| 17  | Expiring-allowance group stops after a displayed 502                                | The attachment identifies WorkBuddy AI and shows the final gateway error. The upstream status and continuation ownership are unknown. The explicit Chat HTTP 502 loopback regression passes for both WorkBuddy editions. A separate Codex regression reproduces and repairs failover when the rejection body cannot be read. The original WorkBuddy case remains open. |

Checked working tree over `25427309` on macOS 26.6.2 arm64 with Rust 1.98.1,
Node 20.20.2, and pnpm 10.12.3. The missing Harness actions, missing Gemini
disconnect guidance, and premature Codex HTTP 502 failures reproduced before
their changes. Focused regressions passed afterward.

Type checking, renderer build, frontend formatting, 5,009 renderer tests, CI
helper checks, Agent-rewards helper checks, and the production dependency audit
passed. Cargo check, Rust formatting, strict Clippy, `cargo test --lib`, and
`cargo test --no-fail-fast` passed against the `src-tauri` manifest. The library
suite passed 7,925 tests. The full Cargo run passed 8,092 tests with 21 ignored
and no failures. The macOS linker's compact-unwind warning was nonfatal. Native
desktop acceptance, Windows/Linux execution, and remote CI are pending.

On PR #103 at `094e9831`, the macOS WorkBuddy takeover test failed while
claiming a released ephemeral port. `AddrInUse` already establishes the
contention the fixture is trying to create. Accept that result while still
holding the listener when the fixture binds it successfully. Other bind
errors still fail the test. The restoration and shared-gateway assertions
remain in place. A separate loopback fixture forced `AddrInUse` and confirmed
that the original bind panicked and the updated bind continued.
[GitHub Actions job](https://github.com/varium-ai/varyai/actions/runs/45754488994/job/139689828902)

For the combined changes over `094e9831`, the same macOS arm64 toolchain
passed the focused takeover test, `pnpm typecheck`, `pnpm format:check`,
`pnpm build:renderer`, `pnpm test:unit` (5,010 tests), the development helper
suite, and `pnpm audit --prod`. Rust formatting, `cargo check`, Clippy with
`-D warnings`, `cargo test --lib` (7,925 passed, 21 ignored), and
`cargo test --no-fail-fast` (8,092 passed, 21 ignored) passed against the
`src-tauri` manifest. Native desktop acceptance remains pending.

## Custom routing group default member

This check applies to the shared VaryAI group editor on macOS and Windows.
The Agent entry points and protocol adapters are listed in the routing-template
and model-picker matrices. The editor submits the same group definition through
one save command for every consumer. Routing, publication, and Agent picker
state are downstream of that save. Doubao Work and the historical GLM identity
have no routing-group picker.

On macOS, the reported draft showed six checked models and an empty default
member. In the isolated renderer, clearing all selections and rechecking one
supplier reproduced the validation error with gateway publication disabled.
The regression checks automatic selection, fallback order, unpublished saves,
and recovery from empty or obsolete default IDs. All four template editors
passed their focused create and edit checks. Wide and narrow isolated dialogs
were checked for aligned labels and accessible group settings. Windows native
UI verification is pending.

## Routing-group visibility in Agent model pickers

The routing-group publication switch controls the catalog used by connected
Agents on macOS and Windows. The VaryAI route picker uses the global snapshot.
Codex also publishes the same group visibility through its Responses catalogs.

| Agent ID           | Model picker and routing adapter                                        | Verification                                                            |
| ------------------ | ----------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| `claude`           | Claude Code Messages menu                                               | Shared catalog projection                                               |
| `claude-desktop`   | Claude Desktop Messages menu                                            | Shared catalog projection                                               |
| `codex`            | ChatGPT App native Responses catalog and standalone Codex model catalog | Compare both catalogs with the global snapshot after toggling one group |
| `gemini`           | Gemini CLI native model menu                                            | Shared catalog projection                                               |
| `grokbuild`        | Grok Build Responses menu                                               | Shared catalog projection                                               |
| `opencode`         | OpenCode managed model menu                                             | Shared catalog projection                                               |
| `openclaw`         | OpenClaw managed model menu                                             | Shared catalog projection                                               |
| `hermes`           | Hermes managed model menu                                               | Shared catalog projection                                               |
| `pi`               | Pi managed model menu                                                   | Shared catalog projection                                               |
| `workbuddy`        | WorkBuddy China Chat menu                                               | User confirmed the toggle in WorkBuddy                                  |
| `workbuddy-ai`     | WorkBuddy international Chat menu                                       | Shared catalog projection                                               |
| `qoder`            | Qoder CN managed model menu                                             | Shared catalog projection                                               |
| `doubaowork`       | Official audit-only connection                                          | No VaryAI routing-group picker                                          |
| `trae`             | TRAE CN bridge model menu                                               | Shared catalog projection                                               |
| `trae-intl`        | TRAE international bridge model menu                                    | Shared catalog projection                                               |
| `kimi`             | Kimi Code managed model menu                                            | Shared catalog projection                                               |
| `qwen`             | Qwen Code managed model menu                                            | Shared catalog projection                                               |
| `zcode`            | ZCode managed model menu                                                | Shared catalog projection                                               |
| `deepseek-harness` | DeepSeek Harness managed model menu                                     | Shared catalog projection                                               |
| `glm`              | GLM settings path. Shared model-menu projection missing                 | Source assessment. Installed-client acceptance pending                  |
| `t3code`           | T3 Code managed model menu                                              | Shared catalog projection                                               |

Native client and Windows acceptance remain pending, with the WorkBuddy self-test recorded above.

## Visible conversation history after routing membership changes

This fix is scoped to managed WorkBuddy and DeepSeek Harness connections. The
existing connection and route picker continue to identify the same group. The
shared proxy must handle a member being disabled and re-enabled on macOS and
Windows while preserving provider-owned conversation state.

| Agent ID           | Entry point and wire adapter                                | Runtime and verification                                                                                            |
| ------------------ | ----------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `workbuddy`        | Managed desktop and CLI, Chat Completions                   | Synthetic HTTP replay across member removal and re-enablement. Installed-client acceptance pending.                 |
| `workbuddy-ai`     | Managed desktop and CLI, Chat Completions                   | Synthetic HTTP replay across member removal and re-enablement. Installed-client acceptance pending.                 |
| `deepseek-harness` | Managed desktop, Chat Completions, Messages and Responses   | Synthetic HTTP replay across member removal and re-enablement on each adapter. Installed-client acceptance pending. |
| `claude`           | Existing adapters and routing entry points                  | Existing history policies remain in effect.                                                                         |
| `claude-desktop`   | Existing adapters and routing entry points                  | Existing history policies remain in effect.                                                                         |
| `codex`            | Existing adapters and routing entry points                  | Codex Responses retains its independent replay policy.                                                              |
| `gemini`           | Existing adapters and routing entry points                  | Existing history policies remain in effect.                                                                         |
| `grokbuild`        | Existing adapters and routing entry points                  | Existing history policies remain in effect.                                                                         |
| `opencode`         | Existing adapters and routing entry points                  | Existing history policies remain in effect.                                                                         |
| `openclaw`         | Existing adapters and routing entry points                  | Existing history policies remain in effect.                                                                         |
| `hermes`           | Existing adapters and routing entry points                  | Existing history policies remain in effect.                                                                         |
| `pi`               | Existing adapters and routing entry points                  | Existing history policies remain in effect.                                                                         |
| `qoder`            | Existing adapters and routing entry points                  | Existing history policies remain in effect.                                                                         |
| `doubaowork`       | Existing adapters and routing entry points                  | Existing history policies remain in effect.                                                                         |
| `trae`             | Existing adapters and routing entry points                  | Existing history policies remain in effect.                                                                         |
| `trae-intl`        | Existing adapters and routing entry points                  | Existing history policies remain in effect.                                                                         |
| `kimi`             | Existing adapters and routing entry points                  | Existing history policies remain in effect.                                                                         |
| `qwen`             | Existing adapters and routing entry points                  | Existing history policies remain in effect.                                                                         |
| `zcode`            | Existing adapters and routing entry points                  | Existing history policies remain in effect.                                                                         |
| `glm`              | Transparent provider ingress with an existing route receipt | Outside WorkBuddy and Harness replay scope. Installed-client acceptance pending.                                    |
| `t3code`           | Existing adapters and routing entry points                  | Existing history policies remain in effect.                                                                         |

Retained tool ownership, opaque state, and incompatible destination replacement
remain subject to the existing continuation checks. No native client restart
or UI interaction is needed for a visible-history request to observe the saved
member list.

The saved Harness Chat regression also covers an older conversation with a
completed tool call after reloading durable state. It checks that an exact
surviving owner can receive the original call and result after a membership
change. Unknown calls and a removed owner remain conflicts. This recovery uses
the managed Harness Chat entry point on both platforms. The other Agent rows
retain their existing tool-history policies.

For per-turn groups, the Harness Chat regression distinguishes a tool result
that still needs its assistant reply from a later user message after that
reply. The result stays with its observed owner. The later message must use
the group's current order and preserve the completed history.
The regression also removes the last responder and the historical tool
owner in separate catalog updates. A new user message can still use a
surviving member. A tool result that still needs its reply remains bound
to its observed owner.

## Codex per-turn routing after inline tool history (macOS and Windows)

The response item ID follow-up covers generated IDs and consistent references
in the shared Responses JSON and SSE adapters. This applies to the Agents in
the inventory below when they use those adapters, including managed Responses
clients and Codex desktop/CLI on macOS and Windows. Native pass-through keeps
provider-issued IDs, and the existing UI consumes the same protocol events.
Synthetic macOS arm64 fixtures verify JSON and SSE IDs, legacy text ID
collisions through both Codex HTTP entry points, and rejection of genuine
ownership conflicts. Installed-client and Windows verification are pending.

The same routing-group editor, model picker, and trace UI remain in place.
The change is in the Rust Codex Responses request planner. It does not alter
structured tool authorization, tool results, request payloads, native model
selection, or any Agent-specific configuration files.

| Agent ID           | Entry point and adapter                            | Runtime and verification scope                                                                                                                     |
| ------------------ | -------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `codex`            | Desktop native Responses; standalone and CLI menus | Test same-thread reorder and tool-owner continuation through both ingresses. Verify official model dispatch separately. Installed clients pending. |
| `deepseek-harness` | Managed Chat, Responses and Messages               | Existing replay policies remain unchanged. Rerun the managed Chat regression.                                                                      |
| `claude`           | Claude Code Messages                               | Existing planner and picker unchanged.                                                                                                             |
| `claude-desktop`   | Claude Desktop Messages                            | Existing planner and picker unchanged.                                                                                                             |
| `gemini`           | Gemini CLI native                                  | Existing planner and picker unchanged.                                                                                                             |
| `grokbuild`        | Grok Build Responses                               | Existing planner and picker unchanged.                                                                                                             |
| `opencode`         | OpenCode managed model registry                    | Existing planner and picker unchanged.                                                                                                             |
| `openclaw`         | OpenClaw managed model registry                    | Existing planner and picker unchanged.                                                                                                             |
| `hermes`           | Hermes managed model registry                      | Existing planner and picker unchanged.                                                                                                             |
| `pi`               | Pi managed model registry                          | Existing planner and picker unchanged.                                                                                                             |
| `workbuddy`        | WorkBuddy China desktop and CLI, Chat              | Existing planner and picker unchanged.                                                                                                             |
| `workbuddy-ai`     | WorkBuddy international desktop and CLI, Chat      | Existing planner and picker unchanged.                                                                                                             |
| `qoder`            | Qoder China managed Responses                      | Existing planner and picker unchanged.                                                                                                             |
| `doubaowork`       | Official audit-only connection                     | No routing-group selection.                                                                                                                        |
| `trae`             | TRAE China bridge, Chat                            | Existing planner and picker unchanged.                                                                                                             |
| `trae-intl`        | TRAE international bridge, Chat                    | Existing planner and picker unchanged.                                                                                                             |
| `kimi`             | Kimi Code managed connection                       | Existing planner and picker unchanged.                                                                                                             |
| `qwen`             | Qwen Code managed connection                       | Existing planner and picker unchanged.                                                                                                             |
| `zcode`            | ZCode managed connection                           | Existing planner and picker unchanged.                                                                                                             |
| `glm`              | GLM managed connection                             | Existing planner and picker unchanged; a GLM upstream is distinct from the GLM Agent.                                                              |
| `t3code`           | T3 Code independent Codex backend                  | Separate Agent identity; existing planner and picker unchanged.                                                                                    |

On macOS 26.6.2 arm64 with Rust 1.98.1, the new HTTP regression first
reproduced the stale owner, then passed after the fix. The final focused run
passed the HTTP regression and both history-classifier tests. The HTTP
fixture covers the native and standalone routes, a completed turn and a
recognized interrupted turn, a second reorder before an active tool result,
and rejection of conflicting owners without an upstream send. The native
fixture separately confirms explicit built-in model dispatch. The existing
Harness Chat regression passed in the broader routing run. The independent
GLM Agent's transparent Responses fixture already returned HTTP 400 before
this fix. Whole-worktree acceptance and installed Codex testing on both
platforms remain pending; the running application was not replaced.

### Codex compaction routing with inline history

The scope is the Codex adapter's validated legacy and Responses-v2 compaction
requests. Desktop and CLI share this backend on macOS and Windows when using
native Codex compatibility. The synthetic native HTTP test passed on macOS
arm64. It covers the compaction rule enabled and disabled, inline browser
context preserved in the summary request, an unresolved tool output kept on
its owner, and the subsequent answer's checkpoint owner. The existing route
picker, rule editor and trace UI use the same state and events. The standalone Responses adapter keeps its
existing behavior. Every other Agent listed in the matrix above uses its own
existing adapter and does not enter this Codex compaction path, including
T3 Code and Grok Build. Installed-client verification is pending.

The tool-heavy follow-up reproduces a stale owner in the native HTTP fixture
before the fix. On macOS 26.6.2 arm64 with Rust 1.98.1, the fixture passes with
completed inline call/result batches, selects the configured summary model,
and resumes the original answer owner. Pending and unmatched calls and opaque
state stay subject to the existing ownership checks.

The shared Responses-to-Chat adapter groups inline tool calls with their
assistant text and reasoning before rendering. The shared wire fixture and
the WorkBuddy DeepSeek request-preparation fixture pass on macOS. Every
Responses client in the Agent inventory uses this adapter when converting to
Chat. Existing pickers and trace UI consume the same events. Installed Codex,
Windows, and live Grok, Gemini, and WorkBuddy verification remain pending.

The follow-up switch-back fixture reproduces a 409 with text emitted before
a call result, an inline reasoning-effort update, and an interrupted native
turn. It checks the original group, a different group, and a single-model
alias on the same native thread. The protected native-model fixture tests
optional null reasoning content in JSON and SSE, including failure for
malformed content. The shared native Responses validator uses the same
field rule for any entry point that uses that response format; this does not
change other Agents' model selection or establish installed-client acceptance.
Neither fixture captures a live provider response.

The provider reactivation regression exercises a first-choice provider
removed from the native catalog and then enabled again. The backup owns the
outstanding tool result after the catalog changes. The next user turn replays
the earlier assistant text and closed tool pair and selects the restored first
choice. The same planner applies to Codex Desktop, CLI, and the standalone
Codex Responses route; the reactivation fixture runs through native ingress.
The final macOS focused run passed 103 tests, including the reactivation and
switch-back regressions, protected JSON/SSE responses, strict completion
validation, and the existing Harness Chat tool-history regression. On the
working tree based on `0ef3154c`, Rust check, strict Clippy, formatting, the
renderer build, helper tests, and the production dependency audit passed.
The full Rust library run passed 7,890 tests and reproduced the existing GLM
adapter and operation-diagnostics failures. Frontend type checking and the
full frontend suite still fail on the current Agent inventory changes. Rust
integration tests were not rebuilt with 2.4 GiB remaining on the local disk.
Installed Codex testing and Windows verification are pending.

A later retry through the macOS development build still returned HTTP 500
for an official model. The new regression runs through protected Codex native
Responses with canonical, mixed-case, and omitted SSE media types. The
missing-type fallback is specific to the official native Codex route shared
by Desktop and CLI. Authenticated standalone and managed Agent routes share
case-insensitive SSE detection and native Responses JSON diagnostics when
they enter that restoration wrapper. Other response protocols keep their own
completion checks. The original bytes still require verified terminal evidence.
On macOS 26.6.2 arm64 with Rust 1.98.1, mixed-case SSE reproduced HTTP 500
before the fix. After the fix, 114 targeted tests passed, including both
media-type variants, strict completion and transport checks, Codex routing,
and Harness Chat. A separate nine-test run passed the shared routed DLP and
native parity tests. The live upstream media type and body were unavailable
for confirmation. A follow-up native HTTP regression confirmed that omitting
Content-Type still rejects malformed reasoning with response.failed and
without a completed event or protected text. The running development build
was left in place.

A subsequent native Codex transcript contained an official completed text
reply with an empty logprobs array. The two user requests made after changing
the saved first choice retained the previous target. A comparison using the
sanitized transcript structure reproduced the rejected replay classification
on both requests before the fix and classified both as new turns after it.
Eight targeted Rust tests passed on macOS, including the native HTTP
regression for adding a first-choice target and promoting an existing member
on the same thread. This uses the existing Codex planner
and picker across Desktop and CLI. The replay classifier remains scoped to
Codex Responses, including the standalone Codex route, and requires the
same owner checks for active or opaque state. A nonempty logprobs array
remains outside the inline portability allowlist. Installed-client retesting
and Windows verification are pending.

## Shared API provider catalog discovery and selection (macOS and Windows)

Assessment against `APP_IDS`, `AppType`, the shared connection inventory and
the provider forms. Both the draft and saved shared-provider commands use the
same model-catalog service. Agent editors that call that service with either
Gemini format use the same fallback. Discovery supplies model metadata to the
existing picker. Runtime routing, selection, and status use the saved protocol.

For initial selection, the shared Add Provider editor is the entry point for
every row that can consume shared supplier models. Fetching a catalog in that
form sets the same explicit model selection already consumed by the Agent
menus and routing groups. Agent-specific editors, protocol adapters, connection
status, and route execution keep their existing contracts. Doubao Work's
official audit-only connection has no shared supplier picker. Renderer
verification covers default selection, manual removal, saving an empty
selection, and the existing catalog refresh path on the common UI. Native
Agent and Windows acceptance remain pending for this editor change.

Manual catalog discovery errors are handled in the same shared provider editor
for all applicable Agents below. The renderer regression verifies dismissal in
a new draft and retry in a saved provider. This is the form's error state.

| Agent ID           | Discovery entry point in scope                        |
| ------------------ | ----------------------------------------------------- |
| `claude`           | Shared supplier or Gemini-compatible provider editor  |
| `claude-desktop`   | Shared supplier or Gemini-compatible desktop editor   |
| `codex`            | Shared supplier or Gemini-compatible provider editor  |
| `gemini`           | Shared supplier or native Gemini provider editor      |
| `grokbuild`        | Shared supplier model menu                            |
| `opencode`         | Shared supplier or OpenCode provider form             |
| `openclaw`         | Shared supplier or OpenClaw provider form             |
| `hermes`           | Shared supplier or Hermes provider form               |
| `pi`               | Shared supplier or Gemini-compatible Pi provider form |
| `workbuddy`        | Shared supplier or China custom-provider form         |
| `workbuddy-ai`     | Shared supplier or international custom-provider form |
| `qoder`            | Shared supplier or CN custom-provider form            |
| `doubaowork`       | Official audit only                                   |
| `trae`             | CN shared supplier model menu                         |
| `trae-intl`        | International shared supplier model menu              |
| `kimi`             | Shared supplier or managed provider form              |
| `qwen`             | Shared supplier or managed provider form              |
| `zcode`            | Shared supplier or managed provider form              |
| `deepseek-harness` | Shared supplier or managed provider form              |
| `glm`              | Shared supplier editor. Native projection missing     |
| `t3code`           | Shared supplier model menu                            |

Loopback regressions cover both Gemini format names, native success and
pagination, and fallback to an authenticated OpenAI catalog. The saved-provider
editor was verified in the running macOS development build. Its Gemini mode
attempted both catalog paths at the same origin and displayed the models.
Individual installed Agent editors and Windows verification remain pending.

On the working tree over `eb416e75`, 38 model-catalog tests, `cargo check`,
Rust formatting, Clippy, and the focused renderer checks passed. The full
Cargo run failed to build its archive when local storage filled up.

## Responses reasoning stream completion (macOS and Windows)

Pre-implementation assessment against `APP_IDS`, `AppType`, the connection
registry and the gateway protocol endpoints. The shared Responses stream
decoder runs when a routed request uses a Responses upstream and the gateway
converts or collects its stream. The Agent model picker, connection status and
policy enforcement retain their existing behavior. Native passthrough retains
its original response frames. The same Rust decoder runs on both platforms.

| Agent ID           | Applicable adapter and entry point                           | Verification plan                                     |
| ------------------ | ------------------------------------------------------------ | ----------------------------------------------------- |
| `claude`           | Managed Messages and external Messages bridge                | Synthetic Anthropic output and errors                 |
| `claude-desktop`   | Managed Desktop Messages bridge                              | Synthetic Anthropic output and errors                 |
| `codex`            | Native Responses and routed Responses or Chat                | Synthetic Responses and Chat output                   |
| `gemini`           | Managed Gemini and external Gemini streaming bridge          | Live reproduction and Gemini fixture                  |
| `grokbuild`        | Managed native Responses, including converted routes         | Synthetic Responses output and errors                 |
| `opencode`         | Managed configured protocol                                  | Shared protocol fixture                               |
| `openclaw`         | Managed configured protocol                                  | Shared protocol fixture                               |
| `hermes`           | Managed configured protocol                                  | Shared protocol fixture                               |
| `pi`               | Provider-scoped Responses, Messages, Chat and Gemini         | Shared four-protocol fixture                          |
| `workbuddy`        | China managed Chat bridge                                    | Synthetic Chat output and errors                      |
| `workbuddy-ai`     | International managed Chat bridge                            | Synthetic Chat output and errors                      |
| `qoder`            | CN managed custom model route                                | Shared protocol fixture                               |
| `doubaowork`       | Existing native route and separate audit path                | Shared decoder where conversion runs                  |
| `trae`             | CN managed custom-provider bridge                            | Synthetic Chat output and errors                      |
| `trae-intl`        | International managed custom-provider bridge                 | Synthetic Chat output and errors                      |
| `kimi`             | Managed custom-provider route                                | Shared protocol fixture                               |
| `qwen`             | Managed custom-provider route                                | Shared protocol fixture                               |
| `zcode`            | Managed custom-provider route                                | Shared protocol fixture                               |
| `deepseek-harness` | Managed Chat bridge                                          | Synthetic Chat output and errors                      |
| `glm`              | Transparent Responses ingress with an existing route receipt | Synthetic replay; installed-client acceptance pending |
| `t3code`           | Managed model menu and native route                          | Shared protocol fixture                               |

The shared stream suite passed 15 tests. The Responses fixture covers an empty
summary and a distinct summary with matching typed reasoning content. All four
output protocols retain the answer, successful terminal and usage.

Native verification used Gemini CLI 0.67.0 on macOS 26.6.2 arm64. A live request
through the bound GLM-5.3-Flash route reproduced the missing terminal in the old
development process. The same routed request completed in the rebuilt process
from a temporary CLI home. Other installed clients and Windows remain pending.

## Gateway key model picker (macOS and Windows)

Assessment against `APP_IDS`, `AppType`, the shared connection registry and
the gateway binding registry. The Keys tab uses the same shared provider and
routing-group catalog on both platforms. The Agents tab keeps each entry's
binding eligibility and readiness. New picker selections save canonical route
IDs. Existing saved IDs and binding enforcement continue through their existing
paths.

| Agent ID           | Existing policy entry point and adapter                 | Verification plan                        |
| ------------------ | ------------------------------------------------------- | ---------------------------------------- |
| `claude`           | Managed or legacy Messages routing                      | Shared catalog and existing policy tests |
| `claude-desktop`   | Managed or legacy Desktop Messages and model mapping    | Shared catalog and existing policy tests |
| `codex`            | Managed or legacy Chat/Responses and temporary sessions | Shared catalog and existing policy tests |
| `gemini`           | Managed or legacy Gemini model from the URL             | Shared catalog and existing policy tests |
| `grokbuild`        | Managed or legacy Responses and compact                 | Shared catalog and existing policy tests |
| `opencode`         | Managed provider-scoped routing                         | Shared catalog and binding inventory     |
| `openclaw`         | Managed routing with no automatic gateway-key binding   | Shared catalog and unavailable binding   |
| `hermes`           | Managed provider-scoped routing                         | Shared catalog and binding inventory     |
| `pi`               | Managed/provider-scoped native protocol routing         | Shared catalog and existing policy tests |
| `workbuddy`        | China managed or legacy custom/official Chat            | Shared catalog and binding inventory     |
| `workbuddy-ai`     | International managed or legacy custom/official Chat    | Shared catalog and binding inventory     |
| `qoder`            | CN managed or legacy custom/official model routing      | Shared catalog and binding inventory     |
| `doubaowork`       | Existing native custom-provider and separate audit path | Shared catalog and binding inventory     |
| `trae`             | China native bridge and custom-provider routing         | Shared catalog and binding inventory     |
| `trae-intl`        | International native bridge and custom-provider routing | Shared catalog and binding inventory     |
| `kimi`             | Managed or legacy native custom-provider routing        | Shared catalog and binding inventory     |
| `qwen`             | Managed or legacy native custom-provider routing        | Shared catalog and binding inventory     |
| `zcode`            | Managed or legacy native custom-provider routing        | Shared catalog and binding inventory     |
| `deepseek-harness` | Managed provider-scoped Chat routing                    | Shared catalog and binding inventory     |
| `glm`              | Gateway Agents directory without a GLM binding adapter  | Source assessment. Binding unsupported   |
| `t3code`           | Managed model-menu and native route                     | Shared catalog and binding inventory     |

Selected-model list follow-up coverage uses the same entry points in the table
on macOS and Windows. For every listed Agent, the shared Keys form displays
catalog names, removes entries by exact route ID, and preserves saved IDs absent
from the catalog. Existing native adapters and policy enforcement consume the
same policy format. Renderer checks cover creation, editing, removal and the
existing binding inventory. Installed-client verification remains pending.

For bound local Agents in this matrix, a selected model grants its exact
provider/model route directly and inside published groups. Selecting a group
grants each available member route. The resulting permissions apply to initial
attempts, retries, opaque continuations and separately configured classifiers.
The same picker saves the catalog selection on macOS and Windows. OpenClaw and
GLM have no local binding. Audit-only and legacy provider-scoped requests
without a shared model route retain their existing handling. Authenticated
external gateway requests continue to use the external route allowlist.
The macOS loopback regression (26.6.2 arm64, Rust 1.98.1, working tree over
`2071adf4`) exercises the 17 bound managed connection entries over Responses
and the Codex menu and native Responses entry points. It verifies both
selection directions, same-name provider isolation, membership withdrawal,
failover and budget exhaustion. Rust check, formatting and Clippy passed, as did
7,928 library tests and 167 integration tests. The library suite reported 21
ignored tests. With Node 20.20.2 and pnpm 10.12.3, TypeScript, the renderer
build, formatting and 28 focused renderer tests passed. The full renderer run
reported 5,012 passes and two notarization fixture timeouts. All 21 tests in
that file passed on an isolated rerun. Installed-client and Windows verification
are pending.

Synthetic regressions passed for catalog identity, exact policy saves,
historical IDs absent from the picker, external connection examples and the
full Agent binding inventory. The Gemini HTTP regression verified that the
legacy upstream ID is denied on a managed connection and that the route ID
returned by the picker permits the same request.

The working tree over `ae21978f` passed TypeScript, Prettier, the renderer
build, 4,868 renderer tests, the helper checks and the production dependency
audit on macOS 26.6.2 arm64 with Node 20.20.2 and pnpm 10.12.3. Rust 1.98.1
passed `cargo check`, `cargo fmt --check`, Clippy with `-D warnings` and
the full Cargo suite (7,846 library and 165 integration tests, 21 ignored).
The installed Gemini CLI bridge smoke test passed separately with a temporary
home and loopback fixtures. Installed-app picker acceptance with real keys and
Windows verification remain pending.

## Routed security errors (macOS and Windows)

| Agent entries                                                                                                                             | Runtime and UI                                                                                                                    | Verification                                                      |
| ----------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------- |
| DeepSeek Harness, Pi, Grok Build, OpenCode, OpenClaw, Hermes, Kimi, Qwen, ZCode, Qoder, T3 Code, TRAE, TRAE Intl, WorkBuddy, WorkBuddy AI | Authenticated routing-group requests only; error envelope follows the wire protocol. Routing history records the returned status. | Synthetic protocol projections; individual native clients pending |
| Codex, Claude, Claude Desktop, Gemini                                                                                                     | Same contract on routing-group requests; direct routes unchanged                                                                  | Synthetic protocol projections; native acceptance pending         |
| Doubao Work                                                                                                                               | Audit-only, no model error projection                                                                                             | Not applicable                                                    |

## Fragmented native Chat restoration (macOS and Windows)

| Agent entry points                                                                                                         | Applicable runtime path                                                        | Verification                                                           |
| -------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ | ---------------------------------------------------------------------- |
| DeepSeek Harness, Pi                                                                                                       | Shared native Chat restoration when selected                                   | Pre-fix failures observed on macOS; post-fix native acceptance pending |
| Codex, Grok Build, OpenCode, OpenClaw, Hermes, Kimi, Qwen, ZCode, Qoder, TRAE, TRAE Intl, WorkBuddy, WorkBuddy AI, T3 Code | Only requests admitted to the native Chat finalizer; no change to other routes | Shared synthetic regression, not individual native acceptance          |
| Claude, Claude Desktop, Gemini                                                                                             | Other native protocols retain existing limits                                  | No new route or UI behavior                                            |
| Doubao Work                                                                                                                | Audit-only                                                                     | Not a model restoration path                                           |

Native Chat has no cumulative fragment-count cutoff. Shared HTTP fixtures cover an answer with 2,049 choice records and interleaved reasoning and content exceeding the old text-site cutoff. The rule UI, disabled policy, and platform adapters are unchanged. No Agent gains restoration authority from this change.

## UI consistency and text contrast

Pre-implementation assessment against `APP_IDS`, `AppType`, and the Agent
connections registry (including both TRAE bridge variants and Doubao Work's
separate audit entry). The same application-mode renderer runs on macOS and
Windows. For each row, the Tools heading and existing text use shared
presentation. VA-12 applies to the existing profile capture picker when offered.
The gateway protocol menu only selects a connection example. The existing
availability metadata, native adapters, and runtime commands own behavior.

| Agent ID           | Existing profile picker state                     | Verification plan                                                           |
| ------------------ | ------------------------------------------------- | --------------------------------------------------------------------------- |
| `claude`           | Selectable when reported available                | Synthetic picker passed; native macOS / Windows pending                     |
| `claude-desktop`   | Selectable when reported available                | Synthetic picker passed; native macOS / Windows pending                     |
| `codex`            | Selectable when reported available                | Synthetic picker passed; native macOS / Windows pending                     |
| `gemini`           | Selectable when reported available                | Synthetic picker passed; native macOS / Windows pending                     |
| `grokbuild`        | Selectable when reported available                | Synthetic picker passed; native macOS / Windows pending                     |
| `opencode`         | Selectable when reported available                | Synthetic picker passed; native macOS / Windows pending                     |
| `openclaw`         | Selectable when reported available                | Synthetic picker passed; native macOS / Windows pending                     |
| `hermes`           | Selectable when reported available                | Synthetic picker passed; native macOS / Windows pending                     |
| `pi`               | Selectable when reported available                | Synthetic picker passed; native macOS / Windows pending                     |
| `workbuddy`        | Selectable when reported available                | Synthetic picker passed; native macOS / Windows pending                     |
| `workbuddy-ai`     | Selectable when reported available                | Synthetic picker passed; native macOS / Windows pending                     |
| `qoder`            | Selectable when reported available                | Synthetic picker passed; native macOS / Windows pending                     |
| `doubaowork`       | Unavailable with existing reason                  | Synthetic picker passed; native macOS / Windows pending                     |
| `trae`             | Selectable when reported available                | Synthetic picker passed; native macOS / Windows pending                     |
| `trae-intl`        | Selectable when reported available                | Synthetic picker passed; native macOS / Windows pending                     |
| `kimi`             | Selectable when reported available                | Synthetic picker passed; native macOS / Windows pending                     |
| `qwen`             | Selectable when reported available                | Synthetic picker passed; native macOS / Windows pending                     |
| `zcode`            | Selectable when reported available                | Synthetic picker passed; native macOS / Windows pending                     |
| `deepseek-harness` | Selectable when reported available                | Synthetic picker passed; native macOS / Windows pending                     |
| `glm`              | Shared profile picker displays GLM as unavailable | Native setting schema and profile activation unavailable on macOS / Windows |
| `t3code`           | Selectable when reported available                | Synthetic picker passed; native macOS / Windows pending                     |

The application picker fixture verified all 20 displayed entries. Renderer
regressions exercised capture for each of the 19 available entries and checked
that Doubao Work was disabled with its existing availability metadata. The
gateway menu fixture exercised its four protocol examples. See the
[UI visual consistency verification](ui-visual-consistency.md) for computed
styles, color measurements and browser coverage.

## Tray Usage (macOS and Windows)

For every Agent and ledger adapter in the table below, the tray header refresh
re-reads the selected period and the activity heatmap through the same shared
renderer. The header shows a busy state and prevents duplicate clicks while
the refresh runs. The synthetic renderer regression checks both queries and
the busy state; native tray verification on macOS and Windows is pending.

For the GPT-6.2 pricing correction, each Agent row below retains its existing
entry point and adapters. The shared model catalog supplies the standard
list-price estimate to the gateway, existing session importers, and startup
backfill on both platforms. All rows display the result through the same
statistics and tray projections. The focused synthetic regression covers the
affected proxy and Codex session ledger sources, plus an unknown model and a
user-defined override. Native client and Windows verification remain pending.

For each Agent and native adapter in the matrix below, the tray heatmap uses
the same recorded ledger details and archived daily rollups. The calendar,
metric control, provider scope and keyboard navigation use the shared macOS
and Windows renderer. The synthetic fixture covers every Agent ID, the
first Monday of the 53-week window and exclusion of the preceding day.
The renderer fixture covers an empty selected period with recorded calendar
history, metric switching and keyboard navigation.

The heatmap patch over `bda7541b` passed 32 Chromium and WebKit cases across
320- and 440-point trays, both themes and all four runtime languages on
macOS 15.3.1 arm64. Type checking, formatting, the renderer build, Cargo
check and Clippy passed, using Node 24.11.0, pnpm 10.12.3 and Rust 1.98.1.
The full renderer suite passed all 4,701 tests with four Vitest workers.
The Rust suites passed 7,786 library and 165 integration tests, with 21
library tests ignored. Windows and native tray acceptance remain pending
for every Agent.

This read-only tab displays existing usage ledger records from every Agent ID.
The tray reads aggregated records without accessing client configuration.
All rows use the same entry point (tray → Usage), provider/model controls and
empty state when nothing has been recorded. Native self-tests are pending for every row.
The macOS synthetic SQLite regression covers the 20 Agent IDs below,
session deduplication, cache accounting, date boundaries and archived usage.
Chromium and WebKit renderer fixtures passed for 320- and 440-point panels in
all four runtime languages and both themes. Windows and native webview
verification remain pending.

The trend tooltip shares the same ledger projection and renderer across every
Agent row below. Hover and keyboard focus expose the selected bucket's provider
or model values and request count. On the same macOS host and base revision, the
tooltip follow-up passed 73 focused tests, all 4,697 renderer tests, TypeScript,
Prettier and the renderer build. Chromium and WebKit passed 32 synthetic tooltip
and drill-down cases across widths, themes and languages. Native webview
verification remains pending. The Rust build and test suites were not repeated
for this renderer-only follow-up.

For each Agent entry below, including the listed desktop, CLI and regional
variants, the provider label is resolved after its existing ledger adapter
records usage. The same macOS and Windows tray command feeds the picker,
ranking and trend labels. The label regression uses one routed ledger detail
for each Agent ID and also checks archived usage, saved and custom names,
disabled upstreams, malformed catalog metadata and unknown IDs. Native
self-tests remain pending for each Agent and platform.

The provider label patch over `bda7541b` passed all three tray ledger
regressions on macOS 15.3.1 arm64 with Rust 1.98.1. `cargo check`,
`cargo fmt --check` and `cargo clippy -- -D warnings` passed. The library
and full Cargo suites passed 7,786 library tests with 21 ignored and
165 integration tests. With Node 24.11.0 and pnpm 10.12.3, `pnpm typecheck`,
`pnpm format:check`, `pnpm build:renderer`, `pnpm audit --prod` and the
development helper checks passed. `pnpm test:unit` passed all 4,700 tests.
Windows and native Agent acceptance remain pending.

Verification used the local Usage patch over `bda7541b` on macOS 15.3.1 arm64
with Node 24.11.0, pnpm 10.12.3 and Rust 1.98.1. TypeScript, the renderer
build, Prettier, the production dependency audit, the helper tests, Cargo
check, Rust formatting and Clippy passed. The two focused Vitest files passed
70 tests. The full Vitest run passed 4,693 tests and failed the DeepSeek
multi-currency balance test in concurrent quota changes. The failure also
reproduced in the quota test file by itself. Cargo library and full test runs
passed 7,782 library tests with 21 ignored and 165 integration tests. Browser
checks used synthetic data. Platform CI and native Agent checks remain pending.

| Agent / entry variants     | Ledger adapter / limitation                             |
| -------------------------- | ------------------------------------------------------- |
| Claude Code                | Gateway and Claude session importer                     |
| Claude Desktop             | Recorded gateway calls; not a full desktop chat history |
| Codex CLI / Desktop        | Gateway and Codex session importer; shared identity     |
| Gemini CLI                 | Gateway and Gemini session importer                     |
| Grok Build                 | Gateway and Grok session importer                       |
| OpenCode                   | OpenCode session importer                               |
| Pi CLI                     | Pi session importer and recorded gateway calls          |
| OpenClaw                   | Ledger records only; no new native reader               |
| Hermes                     | Ledger records only; no new native reader               |
| WorkBuddy CN desktop / CLI | Recorded gateway calls                                  |
| WorkBuddy International    | Recorded gateway calls                                  |
| Qoder desktop              | Recorded gateway calls                                  |
| Doubao Work                | Recorded gateway calls                                  |
| TRAE CN                    | Recorded bridge calls                                   |
| TRAE International         | Recorded bridge calls                                   |
| Kimi CLI / desktop         | Recorded gateway calls                                  |
| Qwen CLI                   | Recorded gateway calls                                  |
| ZCode desktop              | Recorded gateway calls                                  |
| DeepSeek Harness           | Recorded gateway calls                                  |
| T3 Code                    | Ledger records only; no new native reader               |

This is a required implementation and acceptance ledger, not a declaration that every listed feature is supported. Follow the mandatory Agent coverage rules in [AGENTS.md](../../AGENTS.md). Derive the inventory from `src/config/appConfig.tsx`, `AppType` and the connection registries, including native integrations outside the shared `APPS` list.

For every Agent-facing change, assess all entries below against its entry point, protocol/native adapter, runtime behavior, UI state and supported platforms. Record implementation, synthetic regression and native acceptance separately. New Agents must be added here and assessed against existing cross-Agent features. Missing or unverified entries prevent an all-Agent completion claim unless the user explicitly accepts a narrower scope.

## WorkBuddy AI Windows custom-install discovery (2026-11-30)

This is an installation-presence fix, not a change to connection, protocol or
restart authorization. Tools' installation refresh and desktop version checks
use the same Windows discovery adapter. All connection and forwarding adapters
and renderer behavior are unchanged. macOS still identifies WorkBuddy AI by its
bundle ID, including renamed applications; Linux remains unchanged.

The installer-key follow-up is scoped to the `workbuddy-ai` row. Add a
Windows-only fallback for the international installer's own `InstallLocation`;
require the international executable, not the legacy filename shared with China.
The normal uninstall-registration path retains version reporting and takes
precedence. No other row gains a registry key; the China, macOS and Linux
adapters, connection protocols, and the Tools UI contract remain unchanged.

| Agent ID           | Installation entry point / native adapter                       | Runtime and Tools state impact              | Verification                                                                |
| ------------------ | --------------------------------------------------------------- | ------------------------------------------- | --------------------------------------------------------------------------- |
| `claude`           | CLI detection                                                   | Unchanged                                   | Inventory assessed; native not retested                                     |
| `claude-desktop`   | Desktop detection and version                                   | Unchanged                                   | Windows snapshot fixture; native not retested                               |
| `codex`            | CLI and desktop detection and version                           | Unchanged                                   | Windows snapshot fixture; native not retested                               |
| `gemini`           | CLI detection                                                   | Unchanged                                   | Inventory assessed; native not retested                                     |
| `grokbuild`        | CLI detection                                                   | Unchanged                                   | Inventory assessed; native not retested                                     |
| `opencode`         | CLI detection                                                   | Unchanged                                   | Inventory assessed; native not retested                                     |
| `openclaw`         | CLI detection                                                   | Unchanged                                   | Inventory assessed; native not retested                                     |
| `hermes`           | CLI detection                                                   | Unchanged                                   | Inventory assessed; native not retested                                     |
| `pi`               | CLI detection                                                   | Unchanged                                   | Inventory assessed; native not retested                                     |
| `workbuddy`        | China desktop and CLI detection; macOS China bundle             | Does not count the international executable | Windows edition-isolation fixture passed; macOS bundle fixture not rerun    |
| `workbuddy-ai`     | International Windows desktop detection; macOS international ID | Recognizes the registered `WorkBuddyAI.exe` | Windows custom/default path fixtures passed; macOS bundle fixture not rerun |
| `qoder`            | Desktop detection and version                                   | Unchanged                                   | Windows snapshot fixture; native not retested                               |
| `doubaowork`       | Desktop detection and version                                   | Unchanged                                   | Windows snapshot fixture; native not retested                               |
| `trae`             | China desktop detection and version                             | Unchanged                                   | Windows snapshot fixture; native not retested                               |
| `trae-intl`        | International desktop detection and version                     | Unchanged                                   | Windows snapshot fixture; native not retested                               |
| `kimi`             | CLI and desktop detection and version                           | Unchanged                                   | Windows snapshot fixture; native not retested                               |
| `qwen`             | CLI detection                                                   | Unchanged                                   | Inventory assessed; native not retested                                     |
| `zcode`            | Desktop detection and version                                   | Unchanged                                   | Windows snapshot fixture; native not retested                               |
| `deepseek-harness` | Desktop detection and version                                   | Unchanged                                   | Windows snapshot fixture; native not retested                               |
| `glm`              | Legacy provider ID; no managed installation entry               | Unchanged                                   | Inventory assessed                                                          |
| `t3code`           | Stable, alpha and beta desktop detection and version            | Unchanged                                   | Windows snapshot fixture; native not retested                               |

Verification on macOS 15.3.1 (arm64), Rust/Cargo 1.98.1, Node 24.11.0 and
pnpm 10.12.3: working tree over `41f38c83`, including pre-existing diagnostics
changes. Read-only inspection of the public WorkBuddy AI Windows installer
confirmed the executable name; no application or installer was run.

- The two new regressions failed before the fix. All 10 Windows discovery
  fixtures passed after the fix in a standalone harness on macOS. The fixtures
  do not read a live Windows registry.
- `pnpm typecheck`, `pnpm build:renderer`, `pnpm test:unit` (5,062 tests),
  `pnpm format:check`, and `pnpm audit --prod` passed. The development helper
  checks passed; the Qoder codec helper reported one skip.
- `cargo fmt --check`, `cargo check`, and `cargo clippy -- -D warnings` passed
  with `--manifest-path src-tauri/Cargo.toml`. `cargo test --lib` could not
  compile because the disk filled; `cargo test --no-fail-fast` was stopped
  during compilation to avoid filling the disk again.
- Native Windows installation and Tools rescan acceptance remain pending. No
  commit, push or CI run was made for this change.

Installer-key follow-up verification, on the same macOS version, toolchain and
base revision with the current working-tree changes: the 12 Windows discovery
fixtures passed on macOS, including the two new registry fixtures. The isolated
adapter and fixtures also passed `cargo clippy --target x86_64-pc-windows-msvc
--tests -- -D warnings` using the application's `winreg` version. This was a
cross-target compile check, not execution on Windows.

`pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check`, `pnpm audit --prod`,
`pnpm test:unit` (5,068 tests) and the documented helper checks passed (one Qoder
codec skip). Repository `cargo fmt --check`, `cargo check` and
`cargo clippy -- -D warnings` passed with `--manifest-path src-tauri/Cargo.toml`.
The library test build hit `No space left on device`; the integration suite was
not started because disk space was insufficient. No native registry or Tools
rescan was exercised on Windows, and no commit, push or CI run was made.

## Windows 0.4.0 bug-fix sweep (macOS and Windows)

This ledger covers the eight Windows tracker items 17–24. The installer,
taskbar icon and tray-panel language changes are application-wide; native
connection handlers, CLI installation and installation discovery were assessed
against the full `APP_IDS` / `AppType` inventory. macOS keeps the existing
status-bar icon family and Dock artwork; the new ICO only changes Windows
installer, taskbar and window icon density. The Windows CLI installation
subprocess now receives the same reconstructed PATH that detection already
uses. Native connection panics are contained at the Win32 callback boundary and
at the diagnostics command boundary, and DeepSeek profile writes validate model
entries before selecting one.

| Agent ID           | Entry points and applicable fixes                                                                | Verification status                                                             |
| ------------------ | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------- |
| `claude`           | CLI install/update PATH; shared connection switch; installer, taskbar and tray panel             | Synthetic regression passed; native installer and live Agent acceptance pending |
| `claude-desktop`   | Shared connection switch and detection; installer, taskbar and tray panel                        | Synthetic regression passed; native installer and live Agent acceptance pending |
| `codex`            | CLI install/update PATH; shared connection switch; installer, taskbar and tray panel             | Synthetic regression passed; native installer and live Agent acceptance pending |
| `gemini`           | CLI install/update PATH; shared connection switch; installer, taskbar and tray panel             | Synthetic regression passed; native installer and live Agent acceptance pending |
| `grokbuild`        | Grok CLI install path stays PowerShell-first; shared connection switch; installer and tray panel | Synthetic regression passed; native installer and live Agent acceptance pending |
| `opencode`         | CLI install/update PATH; shared connection switch; installer, taskbar and tray panel             | Synthetic regression passed; native installer and live Agent acceptance pending |
| `openclaw`         | CLI install/update PATH; shared connection switch; installer, taskbar and tray panel             | Synthetic regression passed; native installer and live Agent acceptance pending |
| `hermes`           | PowerShell installer path unchanged; shared connection switch; installer, taskbar and tray panel | Synthetic regression passed; native installer and live Agent acceptance pending |
| `pi`               | CLI install/update PATH; shared connection switch; installer, taskbar and tray panel             | Synthetic regression passed; native installer and live Agent acceptance pending |
| `workbuddy`        | Windows CN registration aliases, LOCALAPPDATA root, CLI discovery, model control and connection  | Synthetic Windows fixture passed; native installed-client acceptance pending    |
| `workbuddy-ai`     | Windows international registration aliases, LOCALAPPDATA root, model control and connection      | Synthetic Windows fixture passed; native installed-client acceptance pending    |
| `qoder`            | Model-control connection switch; installer, taskbar and tray panel                               | Synthetic regression passed; native installed-client acceptance pending         |
| `doubaowork`       | Audit-only connection switch; installer, taskbar and tray panel                                  | Synthetic regression passed; native installed-client acceptance pending         |
| `trae`             | TRAE China bridge connection switch; installer, taskbar and tray panel                           | Synthetic regression passed; native installed-client acceptance pending         |
| `trae-intl`        | TRAE International bridge connection switch; installer, taskbar and tray panel                   | Synthetic regression passed; native installed-client acceptance pending         |
| `kimi`             | CLI discovery; shared connection switch; installer, taskbar and tray panel                       | Synthetic regression passed; native installer and live Agent acceptance pending |
| `qwen`             | CLI install/update PATH; shared connection switch; installer, taskbar and tray panel             | Synthetic regression passed; native installer and live Agent acceptance pending |
| `zcode`            | Desktop detection; shared connection switch; installer, taskbar and tray panel                   | Synthetic regression passed; native installed-client acceptance pending         |
| `deepseek-harness` | Validated profile writes; shared connection switch; installer, taskbar and tray panel            | Synthetic regression passed; native installed-client acceptance pending         |
| `glm`              | Shared installer, taskbar and tray UI. No GLM discovery or connection adapter                    | Source assessment. Native installed-client acceptance pending                   |
| `t3code`           | Desktop detection; shared connection switch; installer, taskbar and tray panel                   | Synthetic regression passed; native installed-client acceptance pending         |

## WorkBuddy subscription upstreams

Both regional providers enter through Providers → Add → Subscription. The
shared editor binds a browser-authorized account and publishes its selected
models to the normal routing group catalog on macOS and Windows. Each row below
uses its existing setup and model selection UI. Chat completions and China
Claude Messages are the upstream protocols. The gateway adapts each consumer's
protocol and retains the existing routing and security decisions.

| Agent ID           | Agent                         | Entry and native adapter                                              | Native acceptance (macOS / Windows) |
| ------------------ | ----------------------------- | --------------------------------------------------------------------- | ----------------------------------- |
| `claude`           | Claude Code                   | Routing connection and Messages                                       | Pending / Pending                   |
| `claude-desktop`   | Claude Desktop                | Built-in gateway and Messages                                         | Pending / Pending                   |
| `codex`            | Codex CLI / Desktop           | Shared Codex catalog and Responses                                    | Pending / Pending                   |
| `gemini`           | Gemini CLI                    | Routing connection and Gemini native                                  | Pending / Pending                   |
| `grokbuild`        | Grok Build                    | Routing connection and Responses                                      | Pending / Pending                   |
| `opencode`         | OpenCode                      | Published gateway provider and Chat or native protocol                | Pending / Pending                   |
| `openclaw`         | OpenClaw                      | Published gateway provider and Chat or native protocol                | Pending / Pending                   |
| `hermes`           | Hermes                        | Published gateway provider and Chat                                   | Pending / Pending                   |
| `pi`               | Pi                            | Published routing provider and Pi wire adapter                        | Pending / Pending                   |
| `workbuddy`        | WorkBuddy China desktop / CLI | Native custom model catalog and Chat                                  | Pending / Pending                   |
| `workbuddy-ai`     | WorkBuddy AI desktop / CLI    | Native custom model catalog and Chat                                  | Pending / Pending                   |
| `qoder`            | Qoder desktop                 | Native connection and Qoder upstream projection                       | Pending / Pending                   |
| `doubaowork`       | Doubao Work                   | Audit-only native integration. No selectable routing group connection | Missing / Missing                   |
| `trae`             | TRAE China                    | Native custom model and Chat bridge                                   | Pending / Pending                   |
| `trae-intl`        | TRAE International            | Native custom model and Chat bridge                                   | Pending / Pending                   |
| `kimi`             | Kimi CLI / desktop            | Native connection and Chat                                            | Pending / Pending                   |
| `qwen`             | Qwen CLI                      | Native connection and Chat                                            | Pending / Pending                   |
| `zcode`            | ZCode desktop                 | Native connection and gateway protocol projection                     | Pending / Pending                   |
| `deepseek-harness` | DeepSeek Harness              | Native connection and Responses or Chat                               | Pending / Pending                   |
| `glm`              | GLM                           | Shared subscription editor. GLM consumer adapter missing              | Pending / Pending                   |
| `t3code`           | T3 Code                       | Published gateway provider and Responses                              | Pending / Pending                   |

The renderer fixture covers account binding and catalog discovery for each
edition. The HTTP fixture captures each edition's upstream path and checks
that structured tool calls retain their name and ID when rendered in Chat,
Messages, Responses, and Gemini. Native client verification and authenticated
vendor inference remain pending. Doubao Work lacks a native route to a global
supplier in the existing connection registry.

Local verification used the working tree based on `763ee981` on macOS 26.6.2
arm64 with Rust 1.98.1, Node 22.22.0, and pnpm 10.12.3. Type checking,
renderer build, renderer formatting, the 4,741-test renderer run, the
development helper tests, and the production dependency audit passed.
`cargo check` and `cargo clippy -- -D warnings` passed. The full Cargo run
passed 7,803 library and 165 integration tests, with 21 library tests ignored.
Rust formatting passed for the WorkBuddy patch files. The repository-wide
Rust format check reported diffs in concurrent routing-trace and protocol-probe
changes. Platform CI and native acceptance remain pending.

## Routing group creation templates

Member removal uses the shared capability, speed, and expiry editors for
every applicable Agent in the matrix on macOS and Windows. Saving publishes
the surviving IDs through the existing global group contract. The task-classification
editor derives membership from rule targets. The custom editor supports deselection.
On macOS, all 142 routing editor tests passed, including removal and save
for each of the three templates. The renderer build passed. Existing GLM
Agent type errors still block the worktree type check. Native Windows UI
verification is pending.

Pre-implementation assessment against `APP_IDS`, `AppType`, the shared Agent
registry and the separate native integrations. Creation, editing and tray state
are shared on macOS and Windows. The template builds a normal global group.
The native catalogs, wire protocols and continuation adapters feed the same
candidate planner where a global group is selectable. Routing must preserve
request parameters, replies, exact continuation ownership and per-Agent visibility.
The allowance observation is tied to the upstream credential and applies only
when a new destination can be selected.

The subscription allowance follow-up applies to each shared gateway entry
listed below, independently of the calling Agent. Codex official targets use
the frozen account's quota observations. Claude subscription targets use the
explicit managed account and model scope. Messages, Chat, Responses and Gemini
adapters must retain request and response semantics, authorization, and exact
continuation ownership. Doubao Work retains its separate audit entry. The
template help is shared by the macOS and Windows renderer.

The model order layout follow-up uses the same shared renderer for every entry
below. It changes the creation editor on macOS and Windows. Native catalogs,
Agent connections, candidate planning and protocol adapters retain their
existing behavior.

The automatic review model filter applies to the shared template editor for
every entry below on macOS and Windows. It affects default task and classifier
suggestions in new drafts. Agent protocols, manual selections and saved groups
keep their existing behavior.

The classifier timeout message uses the shared group editor for every entry
below on macOS and Windows. It displays the draft's deadline and recovery
steps. No native adapter or runtime classification behavior changes.

The gap between the classifier controls and trial uses the same shared
editor for every entry below on macOS and Windows. This spacing change
affects only the layout of those controls.

Recommended model ordering uses the shared editor for every entry below on
macOS and Windows. The capability template action reorders explicitly selected
members before save. It writes the existing default and fallback fields, so
the protocol adapters continue to consume the ordinary ordered plan.

The capability recommendation now uses model tiers and within-family versions
for both initial suggestions and reordered members. The same shared editor
applies to every entry below on macOS and Windows, and the saved plan uses
the existing member IDs, default and fallback fields.

The capability draft reapplies the recommendation after member selection
until the user moves a member manually. The same editor behavior applies
to each entry below on macOS and Windows, before the ordinary group is saved.

The shared template chooser prefers distinct model identities across suppliers
for every Agent in the matrix below on macOS and Windows. The smart template
editor wraps each rule description and moves the model picker underneath it
when the form is narrow. Every Agent continues to consume the saved provider
and model IDs through the listed entry point and protocol adapter. Doubao Work
uses its separate audit connection. Native verification is tracked separately.

This follow-up was checked on the working tree based on `ff49fdd8` using
macOS 26.6.2 arm64, Node 20.20.2, pnpm 10.12.3, and Rust 1.98.1. Chromium
reproduced clipping before the CSS change. Chromium and macOS WebKit passed
the final layout checks across six widths. Renderer regressions cover
all four templates, configured equivalents, reassignment for distinct models
and fallback with a sparse catalog. Type checking, the renderer build,
Prettier, 4,760 renderer tests, the development helpers and the production
dependency audit passed. Rust formatting and Cargo check passed. The full
Cargo run passed 7,801 library tests and 165 integration tests, with 21
library tests ignored. Strict Clippy reported a variant-naming warning on a
separate working-tree edit to the Rust `RoutingTemplate` enum. Windows
WebView and installed Agent verification remain pending.

The November 21 narrow-form follow-up places the template hint in the same
grid column as the rule editor. At a 520 px viewport the original layout
collapsed the rules column and wrapped the descriptions almost character by
character. On the working tree based on `d32c8a68`, Chromium and macOS WebKit
verified the full hard- and easy-task descriptions and usable model selectors
when creating or editing a smart group at viewport widths from 380 to 900 px.
The shared renderer applies this layout to every Agent listed below.
Windows WebView2 verification remains pending.

The classifier information button and expiry template ordering action use the
same group editor for each Agent in this matrix. The information button opens
the existing disclosure and returns keyboard focus when dismissed with Escape.
The expiry action reorders selected member IDs by the catalog-based template
ranking and saves the existing default and fallback fields. Each listed Agent
retains its regular request entry point, and live quota still ranks eligible
accounts. Renderer regressions verify opening and dismissing the explanation,
restoring a reordered draft, and saving its member order and quota policy.
Chromium and macOS WebKit verified the explanation in narrow dialog fixtures.
macOS WebKit also verified moving an expiry template row and restoring its
original position with the recommended-order button.
Windows WebView2 verification remains pending.

The three renderer fixes were checked on the working tree based on
`d32c8a68` using macOS 26.6.2 arm64, Node 20.20.2, pnpm 10.12.3, and
Rust 1.98.1. Type checking, the renderer build, Prettier, all 4,766 renderer
tests, development helpers and the production dependency audit passed.
Cargo formatting, check, strict Clippy, and the library and full test runs
passed. The full run passed 7,817 library tests and 165 integration tests,
with 21 library tests ignored.

Each new template chooser draws fresh model suggestions in the shared editor
on macOS and Windows. For each Agent in the matrix below, the editor previews
and saves the same draw through the ordinary routing-group entry point. The
existing adapters and runtime policies consume the saved models in their
template order. Doubao Work uses its separate audit connection. The renderer
regressions inject different draws to verify the four templates' constraints
and that opening a second draft saves the models previewed in its chooser.
The draw regressions ran on the working tree based on `ff49fdd8` with
macOS 26.6.2 arm64, Node 20.20.2 and pnpm 10.12.3. Type checking, the renderer
build, formatting, all 4,762 renderer tests, development helpers and the
production dependency audit passed. Rust 1.98.1 formatting and Cargo check
passed. `cargo test` passed 7,803 library tests and 165 integration tests,
with 21 library tests ignored. Strict Clippy reported the existing
`RoutingTemplate` variant-naming lint. Windows WebView and installed Agent
checks remain pending.

The shared editor hides Advanced settings while creating from the capability,
speed and expiry templates, for every entry below on macOS and Windows. The
task-classification template keeps its rules, classifier and trial visible;
Custom and saved group editors keep the remaining settings. No Agent entry
point, protocol adapter, or runtime behavior changes. Renderer checks cover
the template and regular editors; installed Agent tests do not exercise this
Vary AI editor change.

| Agent ID           | Entry point and adapter                                      | Runtime and UI                                                               | Verification                                     |
| ------------------ | ------------------------------------------------------------ | ---------------------------------------------------------------------------- | ------------------------------------------------ |
| `claude`           | Claude Code / Messages                                       | Shared group chooser and candidate planner                                   | Synthetic gateway passed; native testing pending |
| `claude-desktop`   | Claude Desktop / Messages                                    | Shared group chooser and candidate planner                                   | Synthetic gateway passed; native testing pending |
| `codex`            | Codex CLI and Desktop / Responses                            | Shared group chooser and candidate planner                                   | Synthetic gateway passed; native testing pending |
| `gemini`           | Gemini CLI / Gemini                                          | Shared group chooser and candidate planner                                   | Synthetic gateway passed; native testing pending |
| `grokbuild`        | Grok Build CLI / shared gateway                              | Shared group chooser and candidate planner                                   | Synthetic gateway passed; native testing pending |
| `opencode`         | OpenCode / shared catalog and gateway                        | Shared group chooser and candidate planner                                   | Synthetic gateway passed; native testing pending |
| `openclaw`         | OpenClaw / shared catalog and gateway                        | Shared group chooser and candidate planner                                   | Synthetic gateway passed; native testing pending |
| `hermes`           | Hermes / shared catalog and gateway                          | Shared group chooser and candidate planner                                   | Synthetic gateway passed; native testing pending |
| `pi`               | Pi custom provider / shared gateway                          | Shared group chooser and candidate planner                                   | Synthetic gateway passed; native testing pending |
| `workbuddy`        | WorkBuddy China desktop / native bridge                      | Shared group chooser and candidate planner                                   | Synthetic gateway passed; native testing pending |
| `workbuddy-ai`     | WorkBuddy international desktop / native bridge              | Shared group chooser and candidate planner                                   | Synthetic gateway passed; native testing pending |
| `qoder`            | Qoder China desktop / native TLS and gateway                 | Shared group chooser and candidate planner                                   | Synthetic gateway passed; native testing pending |
| `doubaowork`       | Doubao Work / separate native audit connection               | Audit connection only. No global model group projection in the native client | Native audit path outside group execution        |
| `trae`             | TRAE China / native Chat bridge                              | Shared group chooser and candidate planner                                   | Synthetic gateway passed; native testing pending |
| `trae-intl`        | TRAE International / native Chat bridge                      | Shared group chooser and candidate planner                                   | Synthetic gateway passed; native testing pending |
| `kimi`             | Kimi Code CLI and desktop / shared gateway                   | Shared group chooser and candidate planner                                   | Synthetic gateway passed; native testing pending |
| `qwen`             | Qwen Code CLI / shared gateway                               | Shared group chooser and candidate planner                                   | Synthetic gateway passed; native testing pending |
| `zcode`            | ZCode desktop / native adapter and shared gateway            | Shared group chooser and candidate planner                                   | Synthetic gateway passed; native testing pending |
| `deepseek-harness` | DeepSeek Harness desktop / native adapter and shared gateway | Shared group chooser and candidate planner                                   | Synthetic gateway passed; native testing pending |
| `glm`              | Shared group editor without a GLM catalog adapter            | Template UI available. Native group publication unsupported                  | Source assessment. Native testing pending        |
| `t3code`           | T3 Code desktop / managed Codex Responses                    | Shared group chooser and candidate planner                                   | Synthetic gateway passed; native testing pending |

The synthetic gateway matrix exercises Messages, Chat, Responses and Gemini
requests, including native continuations, exact provider and model selection,
request field preservation, revoked connections and malformed input. The
renderer covers the four templates, the Custom draft, model order, cancel/save,
expiry import/export and legacy groups. Validation uses fixture upstreams and
does not imply acceptance on any installed Agent or actual relay account.

The smart-template member fix applies to every row above through the shared
Vary AI editor on macOS and Windows. When a rule target changes, the ordinary
group save submits only the selected rule targets as task members. The same
save repairs oversized explicit smart groups. Each listed adapter continues
to consume the resulting group via its existing planner. Doubao Work remains
audit-only. Synthetic coverage exercises creation and saved-group edits at the
shared save boundary. Native Agent and Windows WebView checks are pending.

The November 21 follow-up covers the same Agent entries and adapters. A smart
draft with rules publishes only distinct rule targets, including when several
rules share a model. The save path applies this to explicit template groups
and legacy groups identified by their smart rules. Two renderer regressions
resave and reopen these groups with a hidden fallback and verify that the
editor shows the selected rule targets. The six focused renderer suites
passed all 199 tests on the working tree based on `d32c8a68` using macOS
26.6.2 arm64, Node 20.20.2 and pnpm 10.12.3. Type checking and targeted
formatting passed.

The routing stage uses the same renderer for all Agents in the matrix above.
It can explain an existing continuation or session affinity from the recorded
gateway step. A single candidate gives the number of destinations for the
request. The request entry points, protocol adapters and candidate planner
supply the existing trace fields. The six focused routing renderer suites
passed 300 tests, and TypeScript checking passed on macOS arm64 with Node
20.20.2 and pnpm 10.12.3 on the working tree based on `d32c8a68`. Native
WebView checks are pending.

- `workbuddy` and `workbuddy-ai` use separate authenticated Chat entries. The
  gateway keeps a surviving owner and replans a visible-text turn when the
  owner was removed. The existing native chat displays the response. Synthetic
  HTTP coverage includes both editions, retained and removed owners, streamed
  and buffered replies, and opaque history. All eight WorkBuddy history tests
  passed on macOS arm64 with Rust 1.98.1 on the same working tree. Native
  verification is pending on macOS and Windows.
- Each other Agent in the table uses its existing entry, adapter, continuation
  policy and chat UI. All ten shared continuation tests passed across Chat,
  Messages, Responses and Gemini policy paths.

The intent classifier uses the same model picker layout as the rule targets
for every row above on macOS and Windows. The shared editor still filters to
classifier-eligible providers and allows clearing the classifier. Agent
catalogs, protocol adapters and classifier execution are unchanged. The
renderer checks picker variant, search focus, scrolling, dismissal and
selection. Native WebView checks are pending.

Both changes were checked on the working tree based on `ff49fdd8` on
macOS 26.6.2 arm64 with Node 20.20.2, pnpm 10.12.3 and Rust 1.98.1.
`pnpm typecheck`, `pnpm format:check`, `pnpm build:renderer` and
`pnpm test:unit` passed, including 223 focused tests and 4,763 tests in the
full renderer suite. The production audit and 150 helper tests passed.
Cargo check passed before concurrent WorkBuddy edits. Rust formatting
reported WorkBuddy formatting differences. The library suite reported a
Pi Gemini tool-event failure. Strict Clippy and the full Cargo suite were
blocked by WorkBuddy compile errors. Platform CI and native verification
are pending.

Model picker scrolling applies to every row in this matrix through the Vary AI
Create group editor on macOS and Windows. It covers smart rule targets, the smart
default target and classifier, and adding or replacing members in the other
three templates. Each row retains its listed entry point, catalog eligibility,
adapter and runtime behavior. Doubao Work retains its audit-only projection.
The synthetic renderer checks wheel delivery inside the picker, blocking
background scrolling, selecting a model, and Escape restoring focus without
closing the editor. Without the picker scroll-lock fix, the wheel regressions
fail for all four templates and the separate smart default-target case.
Native Vary AI WebView verification on macOS and Windows is pending for every row.

The model-picker follow-up was checked on the working tree based on
`763ee981` on macOS 26.6.2 arm64 with Node 20.20.2, pnpm 10.12.3, and
Rust 1.98.1. The focused renderer run passed 123 tests and the full renderer
run passed 4,756 tests. TypeScript, renderer build, Prettier, the production
dependency audit, and the CI helper checks passed. Cargo formatting, check,
and Clippy passed. Both the library-only and full Cargo suites passed with
7,805 library tests and 21 ignored; the full suite also passed 165
integration tests. A fresh Chromium run could not start its renderer under
the local sandbox, so this check did not provide new browser wheel results.
No platform CI ran for this working tree.

Local validation used `baf1c29e` plus the routing template working-tree changes
on macOS 26.6.2 arm64, Node 20.20.2, pnpm 10.12.3 and Rust 1.98.1.
`pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check` and
`pnpm test:unit` passed (4,376 tests). The helper checks listed in Development
and `pnpm audit --prod` passed. `cargo fmt --check`, `cargo check`,
`cargo clippy -- -D warnings` and `cargo test --lib` passed against
`src-tauri/Cargo.toml` (7,749 passed and 21 ignored in the library suite).
The full `cargo test --manifest-path src-tauri/Cargo.toml` also passed, with
165 integration tests in addition to the library suite.

The subscription allowance follow-up was checked on `3226a979` with the UI
layout and allowance changes applied, using the same macOS host and toolchain.
The expanded gateway matrix passed for all four protocols, including
exhausted-account exclusion, relay expiry preference and durable continuation
after restart. Tests cover account-scoped pace, 5-hour-only confirmation,
missing or stale data, and Claude's model-specific weekly limits.
`pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check`,
`pnpm test:unit` (4,376 passed), the Development helper checks and
`pnpm audit --prod` passed. Rust formatting, `cargo check`,
`cargo clippy -- -D warnings`, and the full Cargo test suite
(7,921 passed, 21 ignored) passed. Native subscription accounts and Windows
were not exercised.

The automatic review follow-up was checked on `3226a979` with the routing
template working-tree changes on the same macOS host, Node and pnpm versions.
The fixture reproduced the incorrect classifier suggestion before the fix.
`pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check`, and
`pnpm test:unit` (4,377 passed) passed with the fix. Live classifier requests
and native clients were not exercised for this follow-up.

The timeout guidance was checked on the same revision and host with the
routing template changes. `pnpm typecheck`, `pnpm build:renderer`,
`pnpm format:check` and `pnpm test:unit` (4,378 passed) passed. Seven classifier
tests from the local Rust test binary passed, including a rule match and a
timeout fallback against synthetic HTTP upstreams. Live classifier requests
and native clients were not exercised for this follow-up.

The spacing follow-up was checked on `3226a979` with the routing template
working-tree changes on the same macOS host, Node and pnpm versions. A
Chromium layout fixture using the built renderer CSS measured both gaps at
10 px with the panels collapsed or expanded, at 490 px and 820 px dialog
widths. `pnpm build:renderer`, `pnpm format:check` and 121 focused renderer
tests passed. Native window layout was not exercised.

Recommended ordering was checked on `3226a979` with the routing template
working-tree changes on the same macOS host, Node and pnpm versions. The
renderer regression reorders 50 selected members, excludes an unselected
model, and verifies the saved default and fallback order. A unit fixture
checks equal ranks and missing catalog entries. `pnpm typecheck`,
`pnpm build:renderer`, `pnpm format:check` and `pnpm test:unit` (4,380 passed)
passed. Native clients were not exercised for this editor change.

Capability ranking was checked on `3226a979` with the routing template
working-tree changes on the same macOS host, Node and pnpm versions. Tests
cover tier precedence, numeric version segments, and independent family
ordering. `pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check` and
`pnpm test:unit` (4,382 passed) passed. The macOS dev editor also reordered
13 existing catalog selections in an unsaved draft. Live routing and the
Windows native editor were not exercised for this change.

Selection ordering was verified on the merge of `origin/main` at `815b2286`
into `3226a979` with all routing template follow-ups applied. The 50-member
fixture covers removing and reselecting a model, preserving a manual order,
resuming recommendations and saving. On macOS 26.6.2 arm64 with Node 20.20.2,
pnpm 10.12.3 and Rust 1.98.1, `pnpm typecheck`, `pnpm build:renderer`,
`pnpm format:check`, and `pnpm test:unit` (4,578 passed) passed. The helper
tests listed in Development and `pnpm audit --prod` passed. `cargo fmt
--check`, `cargo check --locked`, `cargo clippy --locked -- -D warnings`,
and `cargo test --locked --no-fail-fast` passed against `src-tauri/Cargo.toml`.
The Rust build and test checks ran with debug information and incremental
compilation disabled. The locked desktop prevented a native editor recheck.

## Codex takeover provider selection

In the per-Agent entry-point matrix below, only Codex CLI and desktop use the
Codex connection writer. On macOS and Windows, enabling or refreshing that
switch must select `varyai` and its local catalog regardless of login or quota;
disconnect restores the previous selection without touching login credentials.
Existing native compatibility routes remain available for older conversations.
All other entries retain their own configuration adapters, UI and routing.
On the macOS 15.3.1 working tree based on `46ad1478` (Rust 1.98.1), the
signed-in regression selected `openai` before the fix. After the fix, all
178 `services::intent_routing::client::` tests passed, including legacy receipt
upgrade, credential preservation, catalog repair and disconnect restoration.
`cargo check`, `cargo fmt --check` and Clippy with `-D warnings` passed.
The full library run was interrupted without a final result. Native Codex CLI
and desktop acceptance, Windows verification and CI remain pending.

## Live routing source cards

The per-Agent inventory below also applies to the provider-card and classifier
badge regression. For each entry, the existing ingress, native adapter and
forwarding behavior stay unchanged. Both stage layouts group provider-level
execution variants by destination while preserving individual key/account seats.
The group badge describes the foreground trace, not an older flight. Verification
is a synthetic renderer fixture per `APP_IDS` entry; native macOS and Windows
WebView verification is pending.

For each entry below, the shared request recorder includes the known purpose
when publishing the first snapshot on macOS and Windows. The shared renderer
labels native conversation names on request cards. The recorder fixture covers
startup under reader contention, and the renderer fixtures cover each Agent
entry and concurrent labeled cards. Native acceptance remains pending.

For the Agent inventory in this section, the workspace stage filters recorded
background activity before selecting conversation sources. The shared UI uses
the existing kind supplied by each adapter. Request history keeps those traces.
Renderer verification covers simultaneous background and chat traffic. Native
clients and Windows WebView acceptance remain pending.

The Routing workspace derives its source cards
from the existing gateway trace snapshot on macOS and Windows. `Trace` below
means one card per recorded Agent and active route, independent request
animations, and only destinations referenced by a valid gateway `attempt` step
in either layout. Candidates that were planned or skipped without an attempt have no
card or branch. Attempted fallbacks and concurrent routes retain their original
trace indices for packet motion. Each row uses its existing native or protocol
adapter. Concurrent requests to the same route share a source card. The
workspace uses the route alias to attribute each attempted upstream, including
when the same Agent has concurrent requests on different routes. Flows
outside the gateway trace recorder have no source card. The compact tray has
its own selection flow and already supports multiple live sources.

For every Agent and variant below, the workspace and compact tray share the
candidate card without a leading status dot. The exact seat pulses its fixed
border between a muted accent and a saturated violet-tinted accent while it
shows the responding state, without waiting for first content. The shared
stylesheet changes neither layout geometry nor packet motion. Reduced-motion
mode keeps a static accent border. Workspace
source names wrap rather than truncate. A parked packet is stationary at the
provider edge with only its outer half visible. The existing return and
failover motion, entry points, native adapters and trace semantics are unchanged
on macOS and Windows. Renderer checks cover both stage layouts;
native client and WebView acceptance remain pending.

On the macOS 15.3.1 arm64 working tree based on `8df4a222`, with Node
24.11.0 and Rust 1.98.1, Chromium verified the half-visible steady dot, the
border-only pulse, the return after completion, untruncated Agent names and
reduced motion. `tsc --noEmit`, `vite build`, Prettier and `vitest run` passed
(4,673 tests, including 204 focused checks). Cargo formatting, `cargo check`
and Clippy passed. The full Cargo suites were not rerun because recent runs
exhausted the disk during linking and this follow-up changes only the renderer.

The outward-outline follow-up on the same macOS working tree passed the
205 focused Vitest checks, TypeScript, the renderer build and targeted
Prettier. Chromium fixtures verified that the outline expands without
clipping or shifting the card in either layout, and that completed and
reduced-motion states are static. Full suites and native clients were not
rerun for the stylesheet-only follow-up.

The fixed-border follow-up over `ad551d25` on macOS arm64 passed 205
focused tests, TypeScript, the renderer build and targeted Prettier. It
does not change route selection, candidate retention or native adapters.
Native acceptance and full-suite verification were not repeated.

For the attempted-destination filter over `ad551d25`, the shared renderer
regression exercises each registered Agent ID in both the workspace and tray
layouts. It covers pre-dispatch hiding, a non-first attempt, response state,
and completed replay. Additional synthetic cases exercise skipped and invalid
attempt indices, fallback outcomes, concurrent paths, and packet return.
Native client and WebView acceptance on macOS and Windows remain pending.
On the `ad551d25` working tree with this renderer patch, macOS 15.3.1 arm64,
Node 24.11.0 and Rust 1.98.1, `pnpm typecheck`, `pnpm format:check`,
`pnpm build:renderer` and `pnpm test:unit` passed (4,678 tests, including 209
focused checks). Cargo formatting, `cargo check` and Clippy passed. The Rust
test suites were not rerun because prior linking exhausted available disk space
and this patch does not change Rust code.

The color-pulse stylesheet follow-up over the same `ad551d25` working tree
on macOS 15.3.1 arm64 with Node 24.11.0 passed 209 focused tests, TypeScript,
the renderer build, and Prettier. Headless Chromium fixtures verified distinct
border colors at the two animation stops, fixed card geometry, and still
completed and reduced-motion states in both layouts and themes. The full
suites and native client acceptance were not repeated for this follow-up.

All entries below share per-request rate measurements and both stage layouts.
The macOS and Windows paths use the same session readers and protocol observer.
Native title lookup requires an explicit local identity and an exact match.
For the ZCode routing graph report, the desktop task index supplies the
title. ZCode removes the `sess_` prefix before sending the native session
header. The shared stage matches the remaining identifier to a local task
and retains the short reference for missing or ambiguous titles. The other
Agent rows below document their existing sources and fallbacks.
Gemini derives its session list title from message content. It uses the same
short opaque reference as clients that lack a verified native title reader.
The reference appears when a route has a session digest. Rate availability
depends on each provider's usage events and stream timing.

| Agent ID           | Existing entry point and adapter   | Conversation display                                     | Verification                                                          |
| ------------------ | ---------------------------------- | -------------------------------------------------------- | --------------------------------------------------------------------- |
| `claude`           | Claude Code CLI                    | Exact session match: custom title, then AI-generated title, then short reference | Shared macOS/Windows transcript reader; native routing UI pending |
| `claude-desktop`   | Claude Desktop connection          | Short reference                                          | Renderer passed, native pending                                       |
| `codex`            | Codex CLI and desktop connection   | Thread title from the state DB or index                  | Renderer passed, native pending                                       |
| `gemini`           | Gemini CLI                         | Short reference                                          | Renderer passed, native pending                                       |
| `grokbuild`        | Grok Build CLI                     | Generated title from exact session match                 | Renderer passed, native pending                                       |
| `opencode`         | OpenCode connection                | Stored title from exact session match                    | Renderer passed, native pending                                       |
| `openclaw`         | OpenClaw connection                | Display name when explicit session metadata matches      | Renderer passed, native pending                                       |
| `hermes`           | Hermes CLI                         | Stored title from exact session match                    | Renderer passed, native pending                                       |
| `pi`               | Pi CLI provider connection         | Explicit session name from exact session match           | Renderer passed, native pending                                       |
| `workbuddy`        | WorkBuddy China desktop and CLI    | Short reference                                          | Renderer passed, native pending                                       |
| `workbuddy-ai`     | WorkBuddy AI international desktop | Short reference                                          | Renderer passed, native pending                                       |
| `qoder`            | Qoder CN desktop                   | Short reference                                          | Renderer passed, native pending                                       |
| `doubaowork`       | Dedicated Doubao Work connection   | Short reference                                          | Renderer passed, native pending                                       |
| `trae`             | TRAE China connection              | Short reference                                          | Renderer passed, native pending                                       |
| `trae-intl`        | TRAE International connection      | Short reference                                          | Renderer passed, native pending                                       |
| `kimi`             | Kimi Code CLI and desktop          | Short reference                                          | Renderer passed, native pending                                       |
| `qwen`             | Qwen Code CLI                      | Short reference                                          | Renderer passed, native pending                                       |
| `zcode`            | ZCode desktop on macOS and Windows | Native title from the local task index on exact ID match | macOS SQLite and stage regressions passed. Installed clients pending. |
| `deepseek-harness` | DeepSeek Harness desktop           | Short reference                                          | Renderer passed, native pending                                       |
| `glm`              | Shared routing source cards        | No GLM native title reader or routing source             | Source review. Native pending                                         |
| `t3code`           | T3 Code desktop                    | Short reference                                          | Renderer passed, native pending                                       |

The conversation and rate changes were checked on the working tree over
`fc0fe3c3`, using macOS 15.3.1 arm64, Node 24.11.0, pnpm 10.12.3 and Rust
1.98.1. TypeScript, the renderer build, Prettier and all 4,689 frontend unit
tests passed. The 88 routing card tests passed again after strengthening the
concurrent response assertion. Cargo formatting, `cargo check`, `cargo check
--tests` and Clippy passed. The Rust test executables could not be built because
the filesystem ran out of space. Native client checks on macOS and Windows
remain pending.

## Routing conversion parity (2026-11-18)

The [conversion coverage matrix](2026-11-18-routing-conversion-parity.md)
tracks Responses allowed-tool restrictions, classified conversion errors and
the unchanged native adapters for every supported Agent. Shared protocol
regressions and native acceptance are recorded separately. Native acceptance
on macOS and Windows remains pending.

## Local connection recovery (2026-11-18)

| Agents                                                                        | Credential lifecycle on macOS and Windows                                                                                                     | Verification                                          |
| ----------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------- |
| Claude Desktop                                                                | Reapply the shared profile with its current credential, including supported sealed values. An ownership conflict requires a fresh connection. | Local HTTP regression, native acceptance pending      |
| Claude Code, Pi, Gemini, Grok Build, OpenCode, OpenClaw, Hermes, Qwen         | Reapply the journaled CLI configuration through the ordinary catalog refresh.                                                                 | Shared adapter regressions, native acceptance pending |
| WorkBuddy CN and International, Qoder, Kimi, ZCode, DeepSeek Harness, T3 Code | The same refresh uses each native adapter and its existing credential store.                                                                  | Shared adapter regressions, native acceptance pending |
| TRAE CN and International, Codex CLI and Desktop, Doubao Work                 | Dedicated bridge retry, Codex reconnection and audit launch use their own commands.                                                           | Outside the shared receipt rebuild path               |

The per-Agent inventory below also covers the main and tray connection
controls on macOS and Windows. After a successful connection write, Claude
Desktop, WorkBuddy CN/International, Qoder, Kimi, ZCode, Harness, T3 Code,
TRAE CN/International and Codex Desktop use native freshness to offer a
confirmed restart. Claude Code, Gemini, Grok Build, OpenCode, OpenClaw,
Hermes, Pi, Qwen and CLI variants retain session guidance. Doubao Work uses
its dedicated audit launcher. Shared Agent ingress paths include local
recovery instructions on credential rejection. Codex and Doubao have
dedicated ingress paths. Native verification of the new UI is pending.

On the macOS arm64 working tree based on `8df4a222`, the Desktop HTTP
regression accepted the pre-reapply bearer token on the model catalog endpoint.
The shared adapter matrix retained each existing credential and detected a
changed route before reuse. The fresh connection after disconnect had a
different token. Typecheck, renderer build, 4,617 frontend tests, Prettier,
Rust formatting, Cargo check, Clippy and the full Cargo test command passed.
The Rust library suite passed 7,771 tests with 21 ignored. Windows native
acceptance and remote CI remain pending.

## Figma workspace design preview (2026-11-18)

The workspace, Agent rows and existing shared controls receive the semantic
light and dark palette. Provider list recovery applies to the shared provider
registry. The matrix uses `Shared` for the existing Agent row, including its
current availability, connection, error and disabled states. UI styling is
shared by macOS and Windows. The connection, projection and protocol adapters
use their existing entry points.

The desktop Agent directory follow-up moves each installed or recoverable Agent
into a responsive card with its existing model and connection controls. Each
row of this matrix also covers the Installed and Not installed tabs, name and
ID search, and grid ordering on macOS and Windows. Both tabs use the existing
presence results. The Installed tab keeps model and connection controls. The
Not installed tab exposes the existing install and official website actions.
The tray retains its compact entry point. Verification covers synthetic card
states, tab selection by keyboard, search in either tab, detection refresh,
horizontal and keyboard sorting, and persisted order. Native Agent and
Windows WebView2 acceptance are pending.

The List and Cards selector applies to every Agent in this matrix on macOS
and Windows. Both views use the same installed controls and installation
actions. The preview checks both tabs, the saved view, ordering and search,
and keeps the tray on its existing layout.

The List view polish applies to every installed Agent below at the shared
desktop entry point on macOS and Windows. It removes the icon backplate and
repeated control captions, and reveals the reorder handle on hover or focus,
with a visible handle on devices without hover. The model control or official
model note, connection switch, and platform adapters use their existing paths.
The reorder handle uses the leading gutter before the icon for every
sortable desktop Agent row on macOS and Windows.

| Agent ID           | Entry point and adapter                               | Runtime and UI scope                                     |
| ------------------ | ----------------------------------------------------- | -------------------------------------------------------- |
| `claude`           | Shared connection, Claude Code CLI                    | Shared                                                   |
| `claude-desktop`   | Shared connection, Claude Desktop                     | Shared                                                   |
| `codex`            | Shared connection, Codex CLI and desktop              | Shared                                                   |
| `gemini`           | Shared connection, Gemini CLI                         | Shared                                                   |
| `grokbuild`        | Shared connection, Grok Build CLI                     | Shared                                                   |
| `opencode`         | Shared connection, OpenCode                           | Shared                                                   |
| `openclaw`         | Shared connection, OpenClaw                           | Shared                                                   |
| `hermes`           | Shared connection, Hermes CLI                         | Shared                                                   |
| `pi`               | Shared connection, Pi CLI                             | Shared                                                   |
| `workbuddy`        | Shared connection, WorkBuddy China desktop and CLI    | Shared                                                   |
| `workbuddy-ai`     | Shared connection, WorkBuddy AI international desktop | Shared                                                   |
| `qoder`            | Shared connection, Qoder CN desktop                   | Shared                                                   |
| `doubaowork`       | Dedicated Doubao Work connection and launch           | Shared styling with existing dedicated controls          |
| `trae`             | Dedicated TRAE CN connection                          | Shared styling with existing dedicated controls          |
| `trae-intl`        | Dedicated TRAE International connection               | Shared styling with existing dedicated controls          |
| `kimi`             | Shared connection, Kimi Code CLI and desktop          | Shared                                                   |
| `qwen`             | Shared connection, Qwen Code CLI                      | Shared                                                   |
| `zcode`            | Shared connection, ZCode desktop                      | Shared                                                   |
| `deepseek-harness` | Shared connection, DeepSeek Harness desktop           | Shared                                                   |
| `glm`              | GLM in shared Agent list inventory                    | Installed row lacks backend presence and connection data |
| `t3code`           | Shared connection, T3 Code desktop                    | Shared                                                   |

All 20 rows rendered with synthetic connection fixtures in Chromium on macOS.
The preview exercised the light theme at 1160 × 720 and the dark theme at
900 × 650 with Windows renderer platform detection. Both runs verified the
shared provider search, editor and keyboard focus return. Native Agent and
Windows WebView2 verification remains pending for every row.

Local verification covered the `codex/figma-design-preview` working tree based
on `8df4a222` on macOS 15.3.1 arm64 with Node 24.11.0, pnpm 10.12.3 and
Rust 1.98.1.

- `pnpm typecheck`, `pnpm format:check`, `pnpm build:renderer`,
  `pnpm audit --prod` and `pnpm test:unit` passed. The unit suite passed
  4,573 tests.
- The CI merge-policy test and the development, DMG, TRAE, model-default, Pi
  session, WorkBuddy, Doubao Work, Agent rewards and Qoder helper suites passed.
- `cargo check`, `cargo fmt --check`, `cargo clippy -- -D warnings`,
  `cargo test --lib` and `cargo test` passed against `src-tauri/Cargo.toml`.
  The full run passed 7,934 tests with 21 ignored by the standard command.
- Remote CI and native cross-platform verification remain pending.

### Agent directory preview verification

The desktop directory uses Figma's raised selected tab on a shared muted
track in both themes, with equal-width tabs inset from the track edges. Each
tab shows its installation count. The Not installed
tab uses the same presence checks and install consent flow as the existing
catalog. A tool detected after a refresh or a successful CLI install appears
in the Installed tab.

Chromium on macOS verified all 20 tools across the two tabs using synthetic
responses in both themes. It exercised one-, two-, and three-column layouts,
tab selection by keyboard, search and focus recovery, installation refresh,
and pointer and keyboard card ordering. Native Agent and Windows WebView2
verification are pending.

Verification used the `codex/figma-design-preview` working tree over
`8df4a222` on macOS 15.3.1 arm64 with Node 24.11.0, pnpm 10.12.3, and
Rust 1.98.1. `pnpm typecheck`, `pnpm format:check`, `pnpm build:renderer`,
`pnpm audit --prod`, `pnpm test:unit` (4,576 tests), the CI policy and helper
suites, and diff whitespace checks passed. With the CI debug profile
settings, Rust formatting, check, Clippy, library tests and the full suite
passed (7,934 total passed and 21 ignored). The final CSS-only spacing
refinement passed renderer formatting, build and both browser previews.

### List view polish verification

The layout regression exercises the model and connection controls and the
reorder handles for all 20 Agent IDs. Chromium on macOS verified the List
and Cards views in both themes with synthetic data. It checked transparent
icon backplates, the absence of repeated control captions in List, and
reorder handle visibility at rest, on hover, on keyboard focus, during the
drag preview and with touch emulation. Native Agent and Windows WebView2
verification remain pending.

The List and Cards changes were checked in the `codex/figma-design-preview`
working tree over `8df4a222` on macOS 15.3.1 arm64 with Node 24.11.0, pnpm
10.12.3, and Rust 1.98.1. After the List polish, `pnpm typecheck`,
`pnpm format:check`, `pnpm build:renderer`, and `pnpm test:unit` passed
(4,579 tests). The Rust checks for the layout changes passed with the
CI debug profile settings. The library test run passed 7,769 tests and the
full run passed 7,934, with 21 ignored in each run.

### Leading reorder handle

Chromium on macOS verified the leading handle for all 20 installed Agent rows
with synthetic responses in both themes. The checks covered hover, keyboard
reordering, drag preview positioning, narrow windows and emulated touch.
Native Agent and Windows WebView2 verification remain pending.

On macOS 15.3.1 arm64, the `codex/figma-design-preview` working tree over
`8df4a222` passed `pnpm typecheck`, `pnpm format:check`, `pnpm build:renderer`
and 411 focused Agent tests with Node 24.11.0 and pnpm 10.12.3. The frontend
suite passed 4,612 tests and reported three failures in routing and tray
tests. A focused rerun passed the routing tests and reproduced the tray
failure. Rust 1.98.1 formatting, check and Clippy passed. Disk space blocked
compilation of the Rust library tests and the subsequent full Rust test run.

### Agent directory scrolling

Every Agent in the matrix uses the same desktop directory on macOS and Windows.
The workspace keeps the title, installation check, update notices, tabs,
search, and footer outside the scrollable area. The Installed tab scrolls its
rows and the Not installed tab scrolls its installation actions. Each panel
also contains its own empty states. The tray uses its compact entry point.
Runtime detection, connection state, and protocol and native adapters follow
the matrix above.

Chromium on macOS exercised both installation states for all 20 Agent IDs
with synthetic responses across a light 1160 × 720 viewport and a dark
900 × 600 viewport with Windows renderer detection. Wheel scrolling,
PageDown, tab navigation, empty search results, and reorder auto-scroll kept
the header controls and footer in place. Native WebKit and Windows WebView2
verification are pending.

The `codex/figma-design-preview` working tree based on `8df4a222` passed
`pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check`, and 511 focused
frontend tests on macOS 15.3.1 arm64 with Node 24.11.0 and pnpm 10.12.3.
The full frontend run passed 4,613 tests and reported eight failures. On a
focused rerun, the tray, provider, and Windows build-parser tests passed.
The coverage check still reported duplicate Agent IDs in the live routing
lanes section.

Rust 1.98.1 formatting, check, and Clippy passed on macOS. The library and
full Cargo test commands were stopped when available disk space fell below
400 MiB.

### Workspace surface and hover refinement

The shared palette and control hover styles apply to all 20 Agent IDs in
the matrix through the existing desktop UI on macOS and Windows. The shared
styles cover the Agent tabs, model controls and sort handles in both views.
The tray uses the same palette. Connection state, installation discovery,
and native and protocol adapters continue through the existing paths.

Chromium on macOS rendered the 20 Agent rows and checked navigation hover,
stable routing table headers, matching sticky and non-sticky cell colors,
keyboard focus, editor entry from a summary, and reduced motion in both
themes. Native Agent and Windows WebView2 verification remain pending.

On macOS 15.3.1 arm64, the `codex/figma-design-preview` working tree over
`8df4a222` passed TypeScript checking, renderer build, formatting, and
the full frontend suite with Node 24.11.0 and pnpm 10.12.3. Vitest ran
4,593 tests using the runner config loader, thread workers, and caching
disabled after the standard invocation ran out of disk space.
Rust 1.98.1 formatting, check, and Clippy passed. Disk space blocked a
fresh compilation of the Rust test binaries. The Rust source tree matched
`8df4a222`, and running the existing library and integration test binaries
in this checkout yielded 7,934 passed and 21 ignored.

### Card alignment

Each of the 20 Agents in the matrix above uses the shared Cards layout at
the desktop directory entry point on macOS and Windows. Installed cards
separate the name, version metadata, connection status, and secondary
actions. Model and connection controls align at the bottom of each grid
row. Installation cards anchor the install and website actions together.
The directory retains the existing installation, update, restart, rewards,
connection, and native adapter paths.

Component regressions exercise all 20 installed Agents, both connection
toggle states, restart and rewards actions, and desktop version order
with macOS and Windows renderer detection. The existing directory tests
exercise installation cards for all 20 Agents. Chromium layout fixtures
verified alignment for installed and installation cards in both themes
at 290, 600, 900, and 1200 CSS pixels. Native Agent and Windows WebView2
verification are pending.

Verification used the working tree over `8df4a222` on macOS 15.3.1
with Node 24.11.0, pnpm 10.12.3, and Rust 1.98.1. The 12 focused
component tests, TypeScript, targeted Prettier, renderer build,
repository-wide renderer formatting, Rust check and Rust formatting
passed. `pnpm test:unit` passed all 325 test files. Disk space blocked
Rust Clippy and both Rust test commands.

The card outline and density follow-up applies to every Agent in the same
matrix. In the macOS and Windows desktop directory, installed and
installation cards use transparent surfaces with complete borders.
Installed cards also remove the icon backplate and internal divider.
The shared renderer continues to use the existing version, status,
rewards, restart, model and connection controls for each Agent.

The working tree over `8df4a222` was checked on macOS 15.3.1
with Node 24.11.0, pnpm 10.12.3, and Rust 1.98.1. The 17 focused
directory, border and coverage tests passed. Chromium fixtures verified
the complete outlines, transparent backgrounds, aligned controls and
list separator at 280, 560, 900 and 1200 CSS pixels in both themes.
TypeScript, renderer build, renderer Prettier and Rust formatting passed.
Disk space interrupted the full unit suite and blocked Rust check,
Clippy, and both Rust test runs. Native WebView and Agent acceptance
remain pending.

The Cards and List transition uses the same desktop directory entry
point for every Agent in the matrix on macOS and Windows. Both installation
tabs animate explicit layout changes and respect reduced-motion preferences.
Cards use the themed surface with a white light theme. Installed cards
remove the repeated model and connection captions. The accessible controls,
runtime state, and native adapters follow their existing paths.

The Cards and List switch was verified in Chromium with synthetic native
data on macOS 15.3.1. Both layout directions, reduced motion, caption
removal and themed card surfaces passed. The workspace frontend suite
passed 4,596 tests on the checked snapshot over `8df4a222`. After the
responsive status edits, 20 focused tests, TypeScript, renderer build,
and targeted formatting passed. Rust check, formatting and Clippy
passed. Disk space blocked the Rust test builds.
Native WebView and Agent acceptance remain pending.

### Restart placement in the installed list

The 20 Agent rows in the directory matrix use the shared renderer on macOS
and Windows. Claude Desktop, Codex, WorkBuddy, WorkBuddy AI, Qoder, TRAE CN,
TRAE International, Kimi, ZCode, DeepSeek Harness, and T3 Code show Restart
immediately after the tool name when their runtime state calls for it.
Doubao Work uses its dedicated launch action. The other eight entries
do not offer desktop restart. The compact tray renders Restart in its
inline actions. Restart requires confirmation and dispatches through the
native adapter for the selected Agent.

The component regression covers placement and visibility for all 20 rows
with synthetic states under both platform detections. Chromium at a
720-pixel viewport verified Claude Desktop title alignment and confirmation
cancellation in both themes. Native restart and WebView acceptance are
pending.

The working tree over `8df4a222` was checked on macOS 15.3.1 arm64 with
Node 24.11.0, pnpm 10.12.3, and Rust 1.98.1. TypeScript, renderer build,
Prettier, production dependency audit, and frontend helper checks passed.
The installed Qoder codec helper case was skipped. The final renderer
suite passed 4,590 tests using Vitest thread workers with caching disabled.
Rust formatting, check, Clippy, and the library tests passed. The library
suite passed 7,769 tests with 21 ignored.

### List-only desktop directory

All 20 entries in the Agent matrix above use a single-column directory on
macOS and Windows. The Installed and Not installed tabs use the shared layout.
Previously saved layout preferences have no effect. Installed rows expose the
existing status, model, restart, rewards, and connection controls. Installation
rows retain the actions supplied by each Agent's existing installation adapter.
The tray uses its compact directory.

Regression coverage uses both platform detections and exercises all 20 matrix
entries in both tabs, including existing saved order, keyboard and pointer
sorting, search, and existing layout preferences. The standalone macOS
WKWebView fixture verified both lists and their row separators at 350, 820,
and 1180 CSS pixels. Windows WebView2 and live Agent verification are pending.

Verification used the working tree over `8df4a222` on macOS 15.3.1 arm64 with
Node 24.11.0, pnpm 10.12.3, and Rust 1.98.1. TypeScript, renderer build,
renderer formatting, production dependency audit, and CI helper suites passed.
The frontend unit run passed 4,590 tests, and the focused Agent and tray
suites passed 555 tests after the final test edits. Rust formatting, check,
and Clippy passed.

### Directory search empty state

Every Agent row in the matrix above uses the shared desktop directory search
on macOS and Windows. In either installation tab and either layout, a query
with no matches in a populated tab shows an illustration, localized guidance,
and a clear action that returns focus to search. The coverage uses the existing
presence, connection, installation, and protocol adapters.

Synthetic regressions cover all 20 `APP_IDS` entries in each tab and layout
under macOS and Windows renderer detection. Chromium on macOS verified the
illustration, localized guidance, layout and focus recovery in both themes
at 1160 × 720 and 900 × 650. Native WebView and Agent verification remain
pending for every row.

The new asset is
[`agent-search-empty.png`](../../src/assets/illustrations/agent-search-empty.png).
The built-in ImageGen prompt called for a small, transparent desktop search
illustration with a pale slate-blue directory tray, two stepped index tabs,
and a cobalt magnifying glass. Rounded shapes and restrained shading keep it
legible on both themes at 152 CSS pixels.

Verification used the working tree over `8df4a222` on macOS 15.3.1 arm64
with Node 24.11.0, pnpm 10.12.3, and Rust 1.98.1. `pnpm typecheck`,
`pnpm build:renderer`, `pnpm audit --prod`, the frontend CI helper suites,
targeted Prettier, and `git diff --check` passed. The Agent directory
component suite passed all 397 tests.
Repository-wide `pnpm format:check` flagged routing and design-token files.
The full `pnpm test:unit` rerun reported failures in the routing suites and
exited before producing totals. `cargo fmt --check`, `cargo check`,
`cargo clippy -- -D warnings`, and `cargo test --lib` passed against
`src-tauri/Cargo.toml`, with 7,769 library tests passed and 21 ignored.
Disk space interrupted `cargo test` and prevented the integration-only retry
from starting. Remote CI was not run.

The button-removal follow-up applies to every Agent row above on macOS and
Windows, in both installation tabs and layouts. The illustration and guidance
appear without an action in the empty state. The search input still clears
the filter and restores the list. Entry points, native adapters, and runtime
behavior use the existing paths.

On macOS 15.3.1 arm64 with Node 24.11.0, pnpm 10.12.3, and Rust 1.98.1,
the working tree over `8df4a222` passed all 16 focused tests. Chromium
verified both themes, both tabs and layouts, the search input's clear
control, and the provider list's clear action with synthetic data.
Type checking, renderer build, formatting, Rust formatting, and
`cargo check` passed. The full frontend run passed 4,588 tests and failed
five outside search recovery. Low disk space interrupted Clippy and left
Rust library and integration tests pending. Native WebView verification
and remote CI remain pending.

### Provider list search empty state

The provider list shares the illustration and layout with every Agent
directory row in the matrix. When a populated list has no search results,
the empty state suggests trying a different provider name, endpoint host,
or model ID. Clearing the search restores the list and returns focus to
the search field. Both Agent tabs and layouts use the shared component.

On the same host and toolchain, the Agent and provider component suites
passed all 490 tests against the follow-up working tree. Chromium verified
both themes and focus recovery using synthetic provider records.
`pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check`, `pnpm audit --prod`,
the frontend CI helper suites, and `git diff --check` passed. The full suite
passed 4,593 tests with `pnpm test:unit --maxWorkers=4 --pool=threads`.
`cargo fmt --check`, `cargo check`, and `cargo clippy -- -D warnings`
passed. Disk space prevented the Rust library and integration test builds.
Native WebView verification and remote CI remain pending.

The shared search empty state shows the illustration and guidance without a
button on the provider list and on both Agent tabs and layouts. The search
field clears the filter and restores results for every Agent in the matrix
on macOS and Windows. This presentation uses the existing shared directory
entry points and adapters.

On macOS 15.3.1 arm64 with Node 24.11.0, pnpm 10.12.3, and Rust 1.98.1,
the working tree over `8df4a222` passed 16 focused tests and 4,594 tests
in the full frontend suite. Chromium verified the provider search input's
clear control in both themes using synthetic data. Type checking, renderer
build, formatting, production dependency audit, Rust formatting, `cargo check`,
and Clippy passed. Insufficient disk space blocked the Rust library and
integration test builds. Native WebView verification and remote CI remain
pending.

## Windows installation discovery (2026-11-18)

Assessment started before implementation against `APP_IDS`, `AppType` and the
backend connection registry. Entry points are `get_agent_installations`,
`get_agent_versions`, Tools / Agent and Rescan installations. Discovery must
remain read-only and must never start a client. Protocol, native configuration,
security policy and forwarding behavior are unaffected. macOS bundle discovery
and Linux CLI discovery must retain their existing behavior.

| Agent ID           | Entry point and native discovery adapter                   | Runtime / UI assessment                                              | Verification                                                                       |
| ------------------ | ---------------------------------------------------------- | -------------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| `claude`           | Shared presence; Windows CLI candidates and effective PATH | Retain CLI presence independently of version execution               | Existing CLI regressions; native unverified                                        |
| `claude-desktop`   | Shared presence/version; Windows desktop adapter           | Missing Windows discovery; must show installed desktop               | Synthetic adapter and native read-only discovery passed; client execution untested |
| `codex`            | Shared presence/version; CLI and Windows desktop adapters  | Desktop-only installs must not depend on a CLI                       | Synthetic adapter and native read-only discovery passed; client execution untested |
| `gemini`           | Shared presence; Windows CLI candidates and effective PATH | Retain CLI presence                                                  | Existing CLI regressions; native unverified                                        |
| `grokbuild`        | Shared presence; `grok` CLI alias                          | Retain alias and native installer paths                              | Existing CLI regressions; native unverified                                        |
| `opencode`         | Shared presence; CLI and installer paths                   | Currently detected on this Windows host                              | Existing CLI presence evidence; native execution untested                          |
| `openclaw`         | Shared presence; Windows CLI candidates and effective PATH | Retain CLI presence                                                  | Existing CLI regressions; native unverified                                        |
| `hermes`           | Shared presence; Windows CLI/Python candidates             | Retain CLI presence                                                  | Existing CLI regressions; native unverified                                        |
| `pi`               | Shared presence; Windows CLI candidates and effective PATH | Retain CLI presence                                                  | Existing CLI regressions; native unverified                                        |
| `workbuddy`        | Shared presence/version; China desktop and CLI             | Missing Windows desktop discovery; keep editions separate            | Synthetic adapter and native read-only discovery passed; client execution untested |
| `workbuddy-ai`     | Shared presence/version; international desktop             | Missing Windows desktop discovery; keep editions separate            | Synthetic adapter passed on Windows; native unverified                             |
| `qoder`            | Shared presence/version; China desktop                     | Missing Windows desktop discovery; reject international product      | Synthetic adapter passed on Windows; native unverified                             |
| `doubaowork`       | Shared presence/version; desktop                           | Missing Windows desktop discovery                                    | Synthetic adapter passed on Windows; native unverified                             |
| `trae`             | Shared presence/version; China desktop                     | Installed on D:; fixed default roots miss custom installation        | Synthetic adapter passed; native read-only discovery passed                        |
| `trae-intl`        | Shared presence/version; international desktop             | Fixed default roots miss custom installation; keep editions separate | Synthetic adapter passed on Windows; native unverified                             |
| `kimi`             | Shared presence/version; desktop and CLI                   | Missing Windows desktop discovery; retain CLI fallback               | Synthetic adapter passed on Windows; native unverified                             |
| `qwen`             | Shared presence; Windows CLI candidates and effective PATH | Retain CLI presence                                                  | Existing CLI regressions; native unverified                                        |
| `zcode`            | Shared presence/version; desktop                           | Missing Windows desktop discovery                                    | Synthetic adapter passed on Windows; native unverified                             |
| `deepseek-harness` | Shared presence/version; desktop                           | Missing Windows desktop discovery                                    | Synthetic adapter passed on Windows; native unverified                             |
| `glm`              | GLM omitted from shared presence and version inventory     | No GLM Windows installation or version entry                         | Source assessment. Native discovery pending                                        |
| `t3code`           | Shared presence/version; stable/alpha/beta desktop         | Fixed default roots miss custom installation                         | Synthetic adapter passed on Windows; native unverified                             |

Implementation, comparison sources and check results are recorded in
[the Windows discovery report](2026-11-18-windows-agent-detection.md).

## Qoder reward-date refresh (2026-11-17)

Pre-implementation assessment: Qoder's persisted claim expires at 09:59 UTC+8,
but the date adapter requires an exact 10:00 end. Keep the exact 10:00 start
and accept an end in the following boundary's last minute. Do not derive a
date from a claim timestamp or an arbitrary campaign. The shared helper covers
native and browser Qoder accounts on every existing supported platform; this
change does not add native credential support. Verification is recorded in
[the follow-up report](2026-11-17-qoder-checkin-dot.md).

| Agent ID           | Entry point / adapter                               | Runtime and UI impact                                                                                     | Verification / native acceptance                                                                                          |
| ------------------ | --------------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| `claude`           | No reward panel or Qoder adapter                    | Unaffected                                                                                                | Inventory assessed; no native retest                                                                                      |
| `claude-desktop`   | No reward panel or Qoder adapter                    | Unaffected                                                                                                | Inventory assessed; no native retest                                                                                      |
| `codex`            | No reward panel or Qoder adapter                    | Unaffected                                                                                                | Inventory assessed; no native retest                                                                                      |
| `gemini`           | No reward panel or Qoder adapter                    | Unaffected                                                                                                | Inventory assessed; no native retest                                                                                      |
| `grokbuild`        | No reward panel or Qoder adapter                    | Unaffected                                                                                                | Inventory assessed; no native retest                                                                                      |
| `opencode`         | No reward panel or Qoder adapter                    | Unaffected                                                                                                | Inventory assessed; no native retest                                                                                      |
| `openclaw`         | No reward panel or Qoder adapter                    | Unaffected                                                                                                | Inventory assessed; no native retest                                                                                      |
| `hermes`           | No reward panel or Qoder adapter                    | Unaffected                                                                                                | Inventory assessed; no native retest                                                                                      |
| `pi`               | No reward panel or Qoder adapter                    | Unaffected                                                                                                | Inventory assessed; no native retest                                                                                      |
| `workbuddy`        | Separate check-in API and official date history     | Unaffected                                                                                                | Existing regressions; no native retest                                                                                    |
| `workbuddy-ai`     | No reward panel or Qoder adapter                    | Unaffected                                                                                                | Inventory assessed; no native retest                                                                                      |
| `qoder`            | AgentRewardsPanel; native/browser qoderCampaigns    | Manual/status/automatic claims retain the confirmed reward date; current dot updates from returned status | Helper and renderer regressions passed; macOS native account currently protected; Windows/Linux native acceptance pending |
| `doubaowork`       | Separate native check-in adapter                    | Unaffected                                                                                                | Existing regressions; no native retest                                                                                    |
| `trae`             | Shared reward panel; separate native bridge adapter | Unaffected                                                                                                | Existing regressions; no native retest                                                                                    |
| `trae-intl`        | No reward panel or Qoder adapter                    | Unaffected                                                                                                | Inventory assessed; no native retest                                                                                      |
| `kimi`             | No reward panel or Qoder adapter                    | Unaffected                                                                                                | Inventory assessed; no native retest                                                                                      |
| `qwen`             | No reward panel or Qoder adapter                    | Unaffected                                                                                                | Inventory assessed; no native retest                                                                                      |
| `zcode`            | Shared reward panel; separate plan adapter          | Unaffected                                                                                                | Existing regressions; no native retest                                                                                    |
| `deepseek-harness` | No reward panel or Qoder adapter                    | Unaffected                                                                                                | Inventory assessed; no native retest                                                                                      |
| `glm`              | No reward panel or Qoder adapter                    | Qoder reward-date handling is inapplicable                                                                | Source assessment                                                                                                         |
| `t3code`           | No reward panel or Qoder adapter                    | Unaffected                                                                                                | Inventory assessed; no native retest                                                                                      |

## Agent status-line restart feedback and update verification recovery

Updated before implementation on 2026-11-18 after the user identified the exact
Agent status line in a screenshot. Place restart feedback below its Agent name,
replacing that row's current status for eight seconds. Use a neutral capsule
and retain the phase-specific wording. Remove the footer host. Keep feedback
independent per Agent and preserve it during navigation within the same query
session. Distinguish a refused quit, a still-running app, and failure to reopen
after exit. Preserve identity and configuration conflict
checks and native process handling. Present update results awaiting verification
without failure colouring, retry stale version observations, and allow read-only
rechecking without rerunning an installer. Main/tray entry points and all four
runtime languages are included. Native acceptance is separate from synthetic tests.

The directory spacing follow-up applies to every Agent and variant below on
macOS and Windows. In the full workspace list, status text sizes to its content
so an available reconnect or restart action sits beside it. Long text can wrap
within the space available beside the action. All rows keep their existing
state, action availability, protocol and native adapter. The compact tray keeps
its existing layout. The CSS regression covers the shared full-list layout.

Spacing verification used the working tree based on `8df4a222` on macOS
15.3.1 arm64 with Node 24.11.0 and Rust 1.98.1. Chromium measured a 6px
gap in wide and narrow fixtures and verified that long text wraps. TypeScript,
the Vite build, Prettier, and all 4,608 Vitest tests passed. `cargo fmt --check`,
`cargo check`, and Clippy with `-D warnings` passed. `cargo test --lib`
encountered sandbox socket restrictions. Its retry and the full `cargo test`
run stopped with insufficient disk space. Native WebView acceptance remains
pending on macOS and Windows.

| Agent ID           | Entry point and adapter                                                                                                                         | Runtime and UI                                                                      | Verification                                                                                    |
| ------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| `claude`           | Existing session/service adapter; no desktop restart; CLI version observer                                                                      | Per-Agent status-line capsule and update-verification controls; protocols unchanged | Status-line synthetic passed; native unverified                                                 |
| `claude-desktop`   | macOS/Windows native restart phase mapping; macOS desktop updater; Windows/Linux automatic desktop updates remain unsupported                   | Per-Agent status-line capsule and update-verification controls; protocols unchanged | Status-line synthetic passed; native unverified                                                 |
| `codex`            | macOS/Windows native restart phase mapping; CLI version observer                                                                                | Per-Agent status-line capsule and update-verification controls; protocols unchanged | Status-line synthetic passed; native unverified                                                 |
| `gemini`           | Existing session/service adapter; no desktop restart; CLI version observer                                                                      | Per-Agent status-line capsule and update-verification controls; protocols unchanged | Status-line synthetic passed; native unverified                                                 |
| `grokbuild`        | Existing session/service adapter; no desktop restart; CLI version observer                                                                      | Per-Agent status-line capsule and update-verification controls; protocols unchanged | Status-line synthetic passed; native unverified                                                 |
| `opencode`         | Existing session/service adapter; no desktop restart; CLI version observer                                                                      | Per-Agent status-line capsule and update-verification controls; protocols unchanged | Status-line synthetic passed; native unverified                                                 |
| `openclaw`         | Existing session/service adapter; no desktop restart; CLI version observer                                                                      | Per-Agent status-line capsule and update-verification controls; protocols unchanged | Status-line synthetic passed; native unverified                                                 |
| `hermes`           | Existing session/service adapter; no desktop restart; CLI version observer                                                                      | Per-Agent status-line capsule and update-verification controls; protocols unchanged | Status-line synthetic passed; native unverified                                                 |
| `pi`               | Existing session/service adapter; no desktop restart; CLI version observer                                                                      | Per-Agent status-line capsule and update-verification controls; protocols unchanged | Status-line synthetic passed; native unverified                                                 |
| `workbuddy`        | macOS/Windows native restart phase mapping; macOS desktop updater; Windows/Linux automatic desktop updates remain unsupported                   | Per-Agent status-line capsule and update-verification controls; protocols unchanged | Status-line synthetic passed; native unverified                                                 |
| `workbuddy-ai`     | macOS/Windows native restart phase mapping; desktop version observation only (no update feed)                                                   | Per-Agent status-line capsule and update-verification controls; protocols unchanged | Status-line synthetic passed; native unverified                                                 |
| `qoder`            | macOS/Windows native restart phase mapping; macOS desktop updater; Windows/Linux automatic desktop updates remain unsupported                   | Per-Agent status-line capsule and update-verification controls; protocols unchanged | Status-line synthetic passed; native unverified                                                 |
| `doubaowork`       | Dedicated audit launcher on macOS/Windows; macOS desktop updater; Windows/Linux automatic desktop updates remain unsupported                    | The launcher retains its own guidance. The row has no generic restart button.       | Launcher and active connection UI covered by synthetic tests; native unverified for this change |
| `trae`             | macOS/Windows native restart phase mapping; macOS desktop updater; Windows/Linux automatic desktop updates remain unsupported                   | Per-Agent status-line capsule and update-verification controls; protocols unchanged | Status-line synthetic passed; native unverified                                                 |
| `trae-intl`        | macOS/Windows native restart phase mapping; macOS desktop updater; Windows/Linux automatic desktop updates remain unsupported                   | Per-Agent status-line capsule and update-verification controls; protocols unchanged | Status-line synthetic passed; native unverified                                                 |
| `kimi`             | macOS/Windows native restart phase mapping; CLI version-only, macOS desktop updater; Windows/Linux automatic desktop updates remain unsupported | Per-Agent status-line capsule and update-verification controls; protocols unchanged | Status-line synthetic passed; native unverified                                                 |
| `qwen`             | Existing session/service adapter; no desktop restart; CLI version observer                                                                      | Per-Agent status-line capsule and update-verification controls; protocols unchanged | Status-line synthetic passed; native unverified                                                 |
| `zcode`            | macOS/Windows native restart phase mapping; macOS desktop updater; Windows/Linux automatic desktop updates remain unsupported                   | Per-Agent status-line capsule and update-verification controls; protocols unchanged | Status-line synthetic passed; native unverified                                                 |
| `deepseek-harness` | macOS/Windows native restart phase mapping; macOS desktop updater; Windows/Linux automatic desktop updates remain unsupported                   | Per-Agent status-line capsule and update-verification controls; protocols unchanged | Status-line synthetic passed; native unverified                                                 |
| `glm`              | Shared status-line UI without a GLM version or restart adapter                                                                                  | GLM has no native launch, restart or update state in this view                      | Source assessment. Native unverified                                                            |
| `t3code`           | Existing adapter; no desktop restart; desktop version observation only (no update feed)                                                         | Per-Agent status-line capsule and update-verification controls; protocols unchanged | Status-line synthetic passed; native unverified                                                 |

See [status-line feedback verification](2026-11-18-agent-status-line-feedback.md) for the latest placement checks; [feedback and update verification](2026-11-18-agent-feedback-and-updates.md) records the unchanged native and update paths.

## Desktop restart guidance presentation

Historical presentation, superseded by the footer capsules above at the user's request.

Planned before implementation on 2026-11-18. Only the presentation of the
restart results (`restartBlocked`, `restartFailed`, `restartUnsupported`) changes: show the Agent
name, suggest checking its window for a confirmation, and explain how to quit
and reopen it. Use a neutral information icon, polite status and information
toast in the main and compact/tray views. Failures of other operations remain error alerts.
All four runtime languages are updated. Native process handling, configuration,
protocol adapters, requests and responses are unchanged on every platform.

| Agent ID           | Entry point and adapter                                                | Runtime and UI                                                                                                                           | Verification                                                                                                       |
| ------------------ | ---------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| `claude`           | Existing CLI/session or service adapter; desktop restart not supported | Existing entry points, session guidance and error styling retained                                                                       | Inventory and existing component suite passed; native unverified                                                   |
| `claude-desktop`   | Existing desktop restart/native adapter                                | Neutral manual-restart guidance; existing macOS/Windows runtime and Linux unsupported adapter retained                                   | Synthetic passed: macOS/Windows, main/compact, connected/restored, failed/unsupported/malformed; native unverified |
| `codex`            | Existing Codex desktop/CLI and app-server adapters                     | Neutral manual-restart guidance; existing macOS/Windows runtime and Linux unsupported adapter retained; CLI/app-server behavior retained | Synthetic passed: macOS/Windows, main/compact, connected/restored, failed/unsupported/malformed; native unverified |
| `gemini`           | Existing CLI/session or service adapter; desktop restart not supported | Existing entry points, session guidance and error styling retained                                                                       | Inventory and existing component suite passed; native unverified                                                   |
| `grokbuild`        | Existing CLI/session or service adapter; desktop restart not supported | Existing entry points, session guidance and error styling retained                                                                       | Inventory and existing component suite passed; native unverified                                                   |
| `opencode`         | Existing CLI/session or service adapter; desktop restart not supported | Existing entry points, session guidance and error styling retained                                                                       | Inventory and existing component suite passed; native unverified                                                   |
| `openclaw`         | Existing CLI/session or service adapter; desktop restart not supported | Existing entry points, session guidance and error styling retained                                                                       | Inventory and existing component suite passed; native unverified                                                   |
| `hermes`           | Existing CLI/session or service adapter; desktop restart not supported | Existing entry points, session guidance and error styling retained                                                                       | Inventory and existing component suite passed; native unverified                                                   |
| `pi`               | Existing CLI/session or service adapter; desktop restart not supported | Existing entry points, session guidance and error styling retained                                                                       | Inventory and existing component suite passed; native unverified                                                   |
| `workbuddy`        | Existing desktop restart/native adapter                                | Neutral manual-restart guidance; existing macOS/Windows runtime and Linux unsupported adapter retained                                   | Synthetic passed: macOS/Windows, main/compact, connected/restored, failed/unsupported/malformed; native unverified |
| `workbuddy-ai`     | Existing desktop restart/native adapter                                | Neutral manual-restart guidance; existing macOS/Windows runtime and Linux unsupported adapter retained                                   | Synthetic passed: macOS/Windows, main/compact, connected/restored, failed/unsupported/malformed; native unverified |
| `qoder`            | Existing desktop restart/native adapter                                | Neutral manual-restart guidance; existing macOS/Windows runtime and Linux unsupported adapter retained                                   | Synthetic passed: macOS/Windows, main/compact, connected/restored, failed/unsupported/malformed; native unverified |
| `doubaowork`       | Existing desktop restart/native adapter                                | Neutral manual-restart guidance; existing macOS/Windows runtime and Linux unsupported adapter retained                                   | Synthetic passed: macOS/Windows, main/compact, connected/restored, failed/unsupported/malformed; native unverified |
| `trae`             | Existing desktop restart/native adapter                                | Neutral manual-restart guidance; existing macOS/Windows runtime and Linux unsupported adapter retained                                   | Synthetic passed: macOS/Windows, main/compact, connected/restored, failed/unsupported/malformed; native unverified |
| `trae-intl`        | Existing desktop restart/native adapter                                | Neutral manual-restart guidance; existing macOS/Windows runtime and Linux unsupported adapter retained                                   | Synthetic passed: macOS/Windows, main/compact, connected/restored, failed/unsupported/malformed; native unverified |
| `kimi`             | Existing desktop restart/native adapter                                | Neutral manual-restart guidance; existing macOS/Windows runtime and Linux unsupported adapter retained                                   | Synthetic passed: macOS/Windows, main/compact, connected/restored, failed/unsupported/malformed; native unverified |
| `qwen`             | Existing CLI/session or service adapter; desktop restart not supported | Existing entry points, session guidance and error styling retained                                                                       | Inventory and existing component suite passed; native unverified                                                   |
| `zcode`            | Existing desktop restart/native adapter                                | Neutral manual-restart guidance; existing macOS/Windows runtime and Linux unsupported adapter retained                                   | Synthetic passed: macOS/Windows, main/compact, connected/restored, failed/unsupported/malformed; native unverified |
| `deepseek-harness` | Existing desktop restart/native adapter                                | Neutral manual-restart guidance; existing macOS/Windows runtime and Linux unsupported adapter retained                                   | Synthetic passed: macOS/Windows, main/compact, connected/restored, failed/unsupported/malformed; native unverified |
| `glm`              | No GLM desktop restart adapter                                         | Only the shared presentation applies. GLM has no native restart path                                                                     | Source assessment. Native unverified                                                                               |
| `t3code`           | Existing CLI/session or service adapter; desktop restart not supported | Existing entry points, session guidance and error styling retained                                                                       | Inventory and existing component suite passed; native unverified                                                   |

See [restart guidance verification](2026-11-18-restart-guidance.md) for results
and native acceptance limits.

## Application log export and operation diagnostics

On 2026-11-18 the user explicitly narrowed diagnostic export to the current
`varyai.log` only, and on 2026-11-27 directed exporting the raw `varyai.log`
source bytes directly without export-time redaction. On 2026-11-30 the user
upgraded `export_application_log` to export a strict-allowlist `.zip`
diagnostic bundle (`varyai-diagnostics-YYYYMMDD-HHMMSS.zip`) containing the raw
current `logs/varyai.log`, up to 2 newest rotated application logs, optional
`crash/crash.log(.1)`, and a sanitized `diagnostics-summary.json` (with all 21
Agents' takeover/connection status, live in-flight requests, and the last 200
`[AgentDiag]` events); native Agent logs, configurations, and databases remain
excluded.

Before implementation, the following matrix records shared operation
diagnostics and verification scope. Each row uses Settings for export and the
existing connection controls for operation logs. New fixed operation events record
start, success/failure, cancellation, elapsed time and an allowlisted reason;
model values, native error text, credentials and request content are excluded.
No protocol conversion or native configuration behavior is changed. Shared Rust
logic applies on macOS, Windows and Linux where the existing adapter is supported.

| Agent ID           | Entry point and adapter                                 | Runtime and UI                                 | Verification                                                        |
| ------------------ | ------------------------------------------------------- | ---------------------------------------------- | ------------------------------------------------------------------- |
| `claude`           | Shared connection/native adapter; existing controls     | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |
| `claude-desktop`   | Shared connection/native adapter; existing controls     | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |
| `codex`            | Codex CLI/desktop connection adapter; existing controls | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |
| `gemini`           | Shared connection/native adapter; existing controls     | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |
| `grokbuild`        | Shared connection/native adapter; existing controls     | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |
| `opencode`         | Shared connection/native adapter; existing controls     | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |
| `openclaw`         | Shared connection/native adapter; existing controls     | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |
| `hermes`           | Shared connection/native adapter; existing controls     | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |
| `pi`               | Shared connection/native adapter; existing controls     | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |
| `workbuddy`        | Shared connection/native adapter; existing controls     | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |
| `workbuddy-ai`     | Shared connection/native adapter; existing controls     | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |
| `qoder`            | Shared connection/native adapter; existing controls     | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |
| `doubaowork`       | Separate Doubao takeover adapter; existing controls     | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |
| `trae`             | Separate TRAE edition bridge; existing controls         | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |
| `trae-intl`        | Separate TRAE edition bridge; existing controls         | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |
| `kimi`             | Shared connection/native adapter; existing controls     | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |
| `qwen`             | Shared connection/native adapter; existing controls     | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |
| `zcode`            | Shared connection/native adapter; existing controls     | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |
| `deepseek-harness` | Shared connection/native adapter; existing controls     | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |
| `glm`              | Shared log export and GLM operation ID registry         | GLM connection operations remain unsupported   | Source assessment. Native unverified                                |
| `t3code`           | Shared connection/native adapter; existing controls     | Operation events; current application log only | Shared lifecycle event regression passed (macOS); native unverified |

Application export uses the actual device log directory, a blocking worker and a
private same-directory temporary destination. Publishing happens only after a
complete raw byte snapshot is written. Missing logs, empty logs, incomplete
reads and unsafe destinations produce fixed errors. The command name changes to
`export_application_log` so a hot-reloaded UI cannot accidentally invoke the old
all-Agent ZIP handler. Native save-dialog acceptance and Windows/Linux execution
remain unverified until separately tested.

Synthetic lifecycle tests cover all 20 frontend/backend Agent IDs, connection on/off
actions, malformed Agent IDs, fixed error categories and preservation of returned
success/error values. They verify the shared event boundary rather than actual
native client execution. Export fixtures use temporary files only. See the
[application log verification report](2026-11-18-application-log-export.md) for
checked source scope, host checks and remaining acceptance gaps.

## Responses history after model switching

Assessment started on 2026-11-17 before implementation against frontend `APP_IDS`,
backend `AppType`, shared `agent_connections::APPS`, and separate TRAE/Doubao
integrations. Same-conversation model changes must preserve visible messages and
tool pairs while preventing nonportable reasoning IDs from breaking Responses
replay. Official Codex normalization and named reasoning-item refusal recovery
are shared across macOS, Windows and Linux. Native applications, accounts,
configuration and UI controls are not changed. Security admission, final history
validation, restoration, account binding and response semantics remain mandatory.
The matrix distinguishes applicable Responses transports from protocols without
Responses item references; no native acceptance is implied by shared routing.

| Agent ID           | Entry point and adapter                                      | Runtime and UI state                                                            | Verification                                                                                     |
| ------------------ | ------------------------------------------------------------ | ------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| `claude`           | Messages CLI                                                 | No Responses item-reference replay on native wire; preserve existing adapter/UI | Shared Responses HTTP passed (macOS); native unverified                                          |
| `claude-desktop`   | Messages desktop                                             | No Responses item-reference replay on native wire; preserve existing adapter/UI | Shared Responses HTTP passed (macOS); native unverified                                          |
| `codex`            | Native and managed Responses; CLI and desktop                | Official filtering and named-item recovery; existing picker                     | Native/managed HTTP and reversible restoration passed (macOS); CLI/desktop self-tests unverified |
| `gemini`           | Gemini CLI                                                   | No Responses item-reference replay on native wire; preserve existing adapter/UI | Shared Responses HTTP passed (macOS); native unverified                                          |
| `grokbuild`        | Provider-selected CLI protocol                               | Responses refusal recovery where this adapter uses Responses; existing picker   | Shared Responses HTTP passed (macOS); native unverified                                          |
| `opencode`         | Provider-selected Responses/Chat/Messages                    | Responses refusal recovery where this adapter uses Responses; existing picker   | Shared Responses HTTP passed (macOS); native unverified                                          |
| `openclaw`         | Provider-selected Responses/Chat/Messages                    | Responses refusal recovery where this adapter uses Responses; existing picker   | Shared Responses HTTP passed (macOS); native unverified                                          |
| `hermes`           | Chat CLI                                                     | No Responses item-reference replay on native wire; preserve existing adapter/UI | Shared Responses HTTP passed (macOS); native unverified                                          |
| `pi`               | Provider-selected protocol; CLI                              | Responses refusal recovery where this adapter uses Responses; existing picker   | Shared Responses HTTP passed (macOS); native unverified                                          |
| `workbuddy`        | Chat/native; China desktop                                   | No Responses item-reference replay on native wire; preserve existing adapter/UI | Shared Responses HTTP passed (macOS); native unverified                                          |
| `workbuddy-ai`     | Chat/native; international desktop                           | No Responses item-reference replay on native wire; preserve existing adapter/UI | Shared Responses HTTP passed (macOS); native unverified                                          |
| `qoder`            | Native custom Responses and shared connection; desktop       | Shared named-item recovery; saved-key authentication unchanged; existing picker | Shared/native-adapter HTTP passed (macOS); native unverified                                     |
| `doubaowork`       | Separate native desktop integration                          | No Responses routing adapter; native protocol/UI unchanged                      | Not applicable to named Responses replay; native unverified                                      |
| `trae`             | Native Chat/Responses; China edition                         | Native/shared Responses recovery; existing picker                               | Shared/native-adapter HTTP passed (macOS); native unverified                                     |
| `trae-intl`        | Native Chat; international edition                           | No Responses item-reference replay on native wire; preserve existing adapter/UI | Shared Responses HTTP passed (macOS); native unverified                                          |
| `kimi`             | Native provider Responses and shared connection; CLI/desktop | Shared named-item recovery; native projection/UI unchanged                      | Shared/native-adapter HTTP passed (macOS); native unverified                                     |
| `qwen`             | Native provider Responses/Chat and shared connection; CLI    | Shared named-item recovery; native `/v1` suffix and UI preserved                | Shared/native-adapter HTTP passed (macOS); native unverified                                     |
| `zcode`            | Native provider Responses and shared connection; desktop     | Shared named-item recovery; native projection/UI unchanged                      | Shared/native-adapter HTTP passed (macOS); native unverified                                     |
| `deepseek-harness` | Native/shared provider-selected Responses/Chat/Messages      | Native/shared Responses recovery; existing picker                               | Shared/native-adapter HTTP passed (macOS); native unverified                                     |
| `glm`              | Transparent Responses ingress with an existing route receipt | Bounded retry on upstream reasoning-item rejection                              | Synthetic HTTP fixture; installed-client acceptance pending                                      |
| `t3code`           | Responses through managed Codex; desktop                     | Responses refusal recovery where this adapter uses Responses; existing picker   | Shared Responses HTTP passed (macOS); native unverified                                          |

The independent native HTTP send adapter is also covered: `kimi`, `qwen`,
`zcode`, `deepseek-harness`, TRAE China and Qoder custom Responses routes use the
same bounded recovery. Native Chat/Messages/Gemini requests do not acquire
Responses deletion behavior. Existing limitations on reversible restoration in
transparent native adapters are unchanged; native on/off checks use their
supported inspection/redaction policy rather than claiming restoration support.
Codex native and shared managed Responses separately test reversible restoration.

Synthetic regression verification passed on macOS for the final owned proxy
source recorded in `/tmp/varyai-responses-replay-fix-20261117/owned-source-final.json`.
All supported native wire protocols retain their existing UI and policy behavior;
the full shared inventory additionally exercises named/unnamed and JSON/SSE
Responses contracts. Native self-tests and Windows/Linux/remote CI remain
unverified. The exact commands, final check results, initial failures and
concurrent-checkout limitations are recorded in the
[replay verification report](2026-11-17-codex-reasoning-replay.md). This does not
claim all-Agent native acceptance.

## Tray security event localization

Assessment started on 2026-11-17 before implementation against frontend
`APP_IDS`, backend `AppType`, shared `agent_connections::APPS` and the separate
TRAE/Doubao Work integrations. The entry point is the tray Security tab's
existing event query. Reuse the security center's result and risk labels;
show warning/uncertain events in amber, blocked events in red, known successful
outcomes in green, and unknown/unchecked outcomes in neutral gray. The shared
renderer and CSS apply to macOS, Windows and Linux. Native/protocol adapters,
forwarding, collection, persistence, session correlation and notifications are
unchanged; this display fix does not establish native tool-call acceptance.

Each Agent below receives synthetic event-display checks with protection enabled
and disabled. Four real language bundles cover DLP actions (including reversible
redaction), tool verdicts, exact risk levels, and unsupported historical values.
Queries and returned event records must remain unchanged. Native client self-tests
and Windows/Linux runtime acceptance remain unverified.

| Agent ID           | Entry point                 | Protocol/native adapters and runtime                 | UI state                                                 | Verification                              |
| ------------------ | --------------------------- | ---------------------------------------------------- | -------------------------------------------------------- | ----------------------------------------- |
| `claude`           | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |
| `claude-desktop`   | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |
| `codex`            | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |
| `gemini`           | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |
| `grokbuild`        | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |
| `opencode`         | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |
| `openclaw`         | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |
| `hermes`           | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |
| `pi`               | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |
| `workbuddy`        | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |
| `workbuddy-ai`     | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |
| `qoder`            | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |
| `doubaowork`       | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |
| `trae`             | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |
| `trae-intl`        | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |
| `kimi`             | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |
| `qwen`             | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |
| `zcode`            | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |
| `deepseek-harness` | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |
| `glm`              | Tray Security event history | No verified GLM native event producer                | Shared rendering for returned records                    | Source assessment. Native unverified      |
| `t3code`           | Tray Security event history | Existing adapters unchanged; render returned records | Localized result/risk; outcome colors; protection on/off | Synthetic passed (macOS); native untested |

Verification on 2026-11-17 uses the working-tree changes to `TrayPanel.tsx`,
`tray-panel.css`, `tests/components/TrayPanel.test.tsx` and this ledger over
revision `eb24a0e3b947ba89bd9aa668148e23b0e9bbe59c`. Host: macOS 15.3.1 arm64;
Node 24.11.0, pnpm 10.12.3, Rust/Cargo 1.98.1. Rust checks use
`CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0` and
`CARGO_INCREMENTAL=0`; no application was launched or installed.

- Test-first regression: the unchanged renderer failed all 49 new display
  cases; the fix passed the focused tray, coverage-ledger and locale suites.
- Passed: `pnpm typecheck`, `pnpm format:check`, `pnpm build:renderer`,
  `pnpm test:unit` (322 files, 4,388 tests), `pnpm audit --prod`,
  `cargo fmt --check --manifest-path src-tauri/Cargo.toml`,
  `cargo check --manifest-path src-tauri/Cargo.toml`,
  `cargo test --lib --manifest-path src-tauri/Cargo.toml` (7,712 passed,
  21 ignored), and
  `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`.
- Passed helper checks: `pnpm test:dev`,
  `node --test scripts/tests/ci-policy.node.mjs`, `pnpm test:macos-dmg`,
  `pnpm test:trae-bridge`, `pnpm test:model-default`, `pnpm test:pi-session`,
  `pnpm test:workbuddy-checkin-auth`, `pnpm test:doubao-checkin`,
  `pnpm test:agent-rewards`, `pnpm test:qoder-codec`, and
  `python3 -B scripts/tests/recover-shared-v23.test.py`.
- Initial `cargo test --manifest-path src-tauri/Cargo.toml` failed one existing
  test: `commands::tool_risk::tests::event_query_omitted_and_null_verdict_preserve_all_event_pagination`.
  At `commands/tool_risk.rs:462`, repeated reads returned different sanitized
  command summaries (`public summary` versus `<redacted>`). Its standalone
  exact-filter rerun passed. The assertion and Rust implementation were unchanged.
- Full rerun passed: `cargo test --no-fail-fast --manifest-path src-tauri/Cargo.toml`
  (7,712 library tests, all integration and doc tests; 21 library tests ignored).
  The initial intermittent failure remains recorded rather than counted as a pass.
- Verification boundary: after the Rust test executable was built, concurrent
  work added `proxy/intent/native_replay_tests.rs` and its module registration.
  Those unrelated changes are preserved and are not covered by the Rust results
  above. The coverage-ledger inventory check passed again after the documentation
  update; the complete concurrently changing working tree is not accepted here.
- Unverified: native client self-tests, native tray visual acceptance,
  Windows/Linux runtime execution and remote CI. This renderer fix does not
  establish all-Agent native security acceptance.

## Statistics maintenance panel removal

The statistics dashboard removes the cost-pricing accordion and Codex usage
maintenance accordion, including the rebuild confirmation dialog. This is a
shared renderer change on macOS, Windows and Linux. Automatic session scanning,
manual synchronization when scanning is disabled, recorded costs and backend
pricing/rebuild APIs retain their existing behavior. Inventory was checked against
`src/config/appConfig.tsx` and `services/agent_connections.rs` before implementation.

Each row uses the statistics dashboard entry point. Existing protocol/native
adapters are unchanged; this UI removal does not invoke an adapter or require
native client execution. Synthetic verification passed on macOS for each Agent with
automatic scanning enabled and disabled, absent maintenance controls, visible
request logs, manual-sync visibility and the scan toggle callback. Native client
self-tests and Windows/Linux execution are not exercised by this change and are
not claimed as accepted.

| Agent ID           | Entry point                       | Protocol/native adapters and runtime                      | UI state                                                    | Verification                              |
| ------------------ | --------------------------------- | --------------------------------------------------------- | ----------------------------------------------------------- | ----------------------------------------- |
| `claude`           | Statistics; CLI                   | Unchanged Messages adapter and accounting                 | Remove both panels; retain scan controls                    | Synthetic passed (macOS); native untested |
| `claude-desktop`   | Statistics; desktop               | Unchanged desktop Messages adapter and accounting         | Remove both panels; retain scan controls                    | Synthetic passed (macOS); native untested |
| `codex`            | Statistics; CLI/desktop           | Unchanged Responses, rollout accounting and rebuild API   | Remove both panels and rebuild dialog; retain scan controls | Synthetic passed (macOS); native untested |
| `gemini`           | Statistics; CLI                   | Unchanged Gemini adapter and accounting                   | Remove both panels; retain scan controls                    | Synthetic passed (macOS); native untested |
| `grokbuild`        | Statistics; CLI                   | Unchanged provider-selected adapter and accounting        | Remove both panels; retain scan controls                    | Synthetic passed (macOS); native untested |
| `opencode`         | Statistics; CLI                   | Unchanged provider-selected adapter and accounting        | Remove both panels; retain scan controls                    | Synthetic passed (macOS); native untested |
| `openclaw`         | Statistics                        | Unchanged provider-selected adapter and accounting        | Remove both panels; retain scan controls                    | Synthetic passed (macOS); native untested |
| `hermes`           | Statistics; CLI                   | Unchanged Chat adapter and accounting                     | Remove both panels; retain scan controls                    | Synthetic passed (macOS); native untested |
| `pi`               | Statistics; CLI                   | Unchanged provider-selected adapter and accounting        | Remove both panels; retain scan controls                    | Synthetic passed (macOS); native untested |
| `workbuddy`        | Statistics; China desktop         | Unchanged Chat/native adapter and accounting              | Remove both panels; retain scan controls                    | Synthetic passed (macOS); native untested |
| `workbuddy-ai`     | Statistics; international desktop | Unchanged Chat/native adapter and accounting              | Remove both panels; retain scan controls                    | Synthetic passed (macOS); native untested |
| `qoder`            | Statistics; China desktop         | Unchanged Chat/native adapter and accounting              | Remove both panels; retain scan controls                    | Synthetic passed (macOS); native untested |
| `doubaowork`       | Statistics; desktop               | Unchanged separate native audit/launch integration        | Remove both panels; retain scan controls                    | Synthetic passed (macOS); native untested |
| `trae`             | Statistics; China edition         | Unchanged native Chat bridge and accounting               | Remove both panels; retain scan controls                    | Synthetic passed (macOS); native untested |
| `trae-intl`        | Statistics; international edition | Unchanged native Chat bridge and accounting               | Remove both panels; retain scan controls                    | Synthetic passed (macOS); native untested |
| `kimi`             | Statistics; CLI/desktop           | Unchanged native provider projection and accounting       | Remove both panels; retain scan controls                    | Synthetic passed (macOS); native untested |
| `qwen`             | Statistics; CLI                   | Unchanged Chat adapter and accounting                     | Remove both panels; retain scan controls                    | Synthetic passed (macOS); native untested |
| `zcode`            | Statistics; desktop               | Unchanged native protocol projection and accounting       | Remove both panels; retain scan controls                    | Synthetic passed (macOS); native untested |
| `deepseek-harness` | Statistics                        | Unchanged Chat/Responses/Messages adapters and accounting | Remove both panels; retain scan controls                    | Synthetic passed (macOS); native untested |
| `glm`              | Statistics dashboard              | GLM usage ID recognized. Native forwarding unverified     | Shared panel removal and scan controls                      | Source assessment. Native unverified      |
| `t3code`           | Statistics; desktop               | Unchanged Responses/managed Codex adapter and accounting  | Remove both panels; retain scan controls                    | Synthetic passed (macOS); native untested |

Verification on 2026-11-17 used the working-tree changes to `UsageDashboard.tsx`,
`UsageDashboard.test.tsx`, this ledger and `docs/usage.md` over revision
`8207f3efd7dc5eaf28ec191f7d9b2eafde6f704c`. Host: macOS 15.3.1 arm64;
Node 24.11.0, pnpm 10.12.3, Rust/Cargo 1.98.1.

- Passed: `pnpm typecheck`, `pnpm format:check`, `pnpm build:renderer`,
  `pnpm test:unit` (322 files, 4,339 tests), `pnpm audit --prod`,
  `cargo check --manifest-path src-tauri/Cargo.toml` and
  `cargo fmt --check --manifest-path src-tauri/Cargo.toml`.
- Passed helper checks: `pnpm test:dev`, `pnpm test:macos-dmg`,
  `pnpm test:trae-bridge`, `pnpm test:model-default`, `pnpm test:pi-session`,
  `pnpm test:workbuddy-checkin-auth`, `pnpm test:doubao-checkin`,
  `pnpm test:agent-rewards`, `pnpm test:qoder-codec`,
  `node --test scripts/tests/ci-policy.node.mjs` and
  `python3 -B scripts/tests/recover-shared-v23.test.py`.
- Incomplete: `cargo test --lib --manifest-path src-tauri/Cargo.toml`,
  `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` and
  `cargo test --manifest-path src-tauri/Cargo.toml` failed during compilation or
  linking with disk-full errors. Failed compilation objects were cleaned up.
  No native client self-tests or remote CI runs were performed; Windows/Linux
  verification remains untested. No application was launched or installed.

## Catalog refresh and continuation ownership

Assessment started on 2026-11-17 before implementation. The implemented fix
excludes only `modelCatalog` from a forwarding destination's continuation identity. Authentication,
actual destination changes, ambiguous owners and opaque-state checks remain in
force. Existing model pickers and connection controls remain the entry points;
no new UI action or native configuration format is required. Shared Rust behavior
applies to macOS, Windows and Linux wherever the existing Agent adapter is
supported. Native application acceptance is separate from synthetic HTTP tests.

| Agent ID           | Entry point and protocol/native adapter                        | Pre-fix runtime risk and current UI                                                  | Verification                                                 |
| ------------------ | -------------------------------------------------------------- | ------------------------------------------------------------------------------------ | ------------------------------------------------------------ |
| `claude`           | Shared connection; Messages; CLI                               | Catalog refresh can invalidate strict ownership; existing picker                     | HTTP refresh/restart passed; native unverified               |
| `claude-desktop`   | Shared connection; Messages; desktop aliases                   | Observed local 409 after catalog sync; existing picker                               | HTTP refresh/restart passed; native macOS/Windows unverified |
| `codex`            | Managed and native Responses; CLI/desktop                      | Replay avoids some 409s, but catalog changes can lose affinity                       | HTTP refresh/restart passed; native unverified               |
| `gemini`           | Shared connection; Gemini CLI                                  | Strict continuation ownership uses shared target identity                            | HTTP refresh/restart passed; native unverified               |
| `pi`               | Shared connection; provider-selected protocols; CLI            | Strict continuation ownership uses shared target identity                            | HTTP refresh/restart passed; native unverified               |
| `workbuddy`        | Shared connection; Chat; China desktop                         | Visible text recovery exists; tool/opaque history remains exposed                    | HTTP refresh/restart passed; native macOS/Windows unverified |
| `workbuddy-ai`     | Shared connection; Chat; international desktop                 | Same strict tool/opaque history as China edition                                     | HTTP refresh/restart passed; native macOS/Windows unverified |
| `qoder`            | Shared connection; Chat; China desktop                         | Strict continuation ownership uses shared target identity                            | HTTP refresh/restart passed; native macOS/Windows unverified |
| `kimi`             | Shared connection; native provider projection; CLI/desktop     | Strict continuation ownership uses shared target identity                            | HTTP refresh/restart passed; native unverified               |
| `qwen`             | Shared connection; Chat; CLI                                   | Strict continuation ownership uses shared target identity                            | HTTP refresh/restart passed; native unverified               |
| `opencode`         | Shared connection; provider-selected protocols; CLI            | Strict continuation ownership uses shared target identity                            | HTTP refresh/restart passed; native unverified               |
| `grokbuild`        | Shared connection; provider-selected protocols; CLI            | Strict continuation ownership uses shared target identity                            | HTTP refresh/restart passed; native unverified               |
| `openclaw`         | Shared connection; provider-selected protocols                 | Strict continuation ownership uses shared target identity                            | HTTP refresh/restart passed; native unverified               |
| `hermes`           | Shared connection; Chat; CLI                                   | Strict continuation ownership uses shared target identity                            | HTTP refresh/restart passed; native unverified               |
| `zcode`            | Shared connection; native protocol projection; desktop         | Strict continuation ownership uses shared target identity                            | HTTP refresh/restart passed; native unverified               |
| `deepseek-harness` | Shared connection; Chat/Responses/Messages; native credentials | Strict continuation ownership uses shared target identity                            | HTTP refresh/restart passed; native unverified               |
| `glm`              | Shared catalog editor without a GLM publication adapter        | GLM continuation ownership has no verified native path                               | Source assessment. Native unverified                         |
| `t3code`           | Shared connection; Responses; managed Codex instance           | Strict continuation ownership uses shared target identity                            | HTTP refresh/restart passed; native unverified               |
| `trae`             | Native bridge to shared Chat; China edition                    | Observed call/payload ownership still depends on target identity                     | HTTP refresh/restart passed; native macOS/Windows unverified |
| `trae-intl`        | Native bridge to shared Chat; international edition            | Strict continuation ownership uses shared target identity                            | HTTP refresh/restart passed; native macOS/Windows unverified |
| `doubaowork`       | Separate native audit/launch adapter                           | No shared model-catalog forwarding destination; not affected by this identity change | Source assessment; native unverified                         |

Implementation and verification details are recorded in
[the continuation refresh report](2026-11-17-catalog-continuation.md).

## Desktop update exit feedback

Assessment started on 2026-11-17 before implementation. An update that waits for
its target application to quit is deferred, with a neutral hint on that Agent's
version row. It does not produce a global failure banner or count as a successful
update. Existing updater eligibility, native replacement/rollback and shared
update guards remain in effect. macOS exit checks must observe kernel process
exit rather than cached AppKit termination metadata. Windows automatic desktop
replacement remains unsupported; shared feedback applies wherever an updater
returns the recognized deferred outcome.

| Agent ID           | Entry point and protocol/native adapter                                 | Runtime and UI assessment                                                                                         | Verification                                                                               |
| ------------------ | ----------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| `claude`           | Tools version row; existing CLI/native adapter                          | Preserve CLI update eligibility and genuine error handling on supported macOS/Windows/Linux paths                 | Source assessment and shared update regressions passed; native not rechecked               |
| `claude-desktop`   | Tools version row; existing macOS desktop updater and publisher adapter | Implemented deferred outcome and local neutral feedback; kernel exit detection; Windows/Linux updater unsupported | 88 frontend and 13 backend scoped tests passed on macOS; native install/quit not exercised |
| `codex`            | Tools version row; existing CLI/native adapter                          | Preserve CLI update eligibility and genuine error handling on supported macOS/Windows/Linux paths                 | Source assessment and shared update regressions passed; native not rechecked               |
| `gemini`           | Tools version row; existing CLI/native adapter                          | Preserve CLI update eligibility and genuine error handling on supported macOS/Windows/Linux paths                 | Source assessment and shared update regressions passed; native not rechecked               |
| `pi`               | Tools version row; existing CLI/native adapter                          | Preserve CLI update eligibility and genuine error handling on supported macOS/Windows/Linux paths                 | Source assessment and shared update regressions passed; native not rechecked               |
| `workbuddy`        | Tools version row; existing macOS desktop updater and publisher adapter | Implemented deferred outcome and local neutral feedback; kernel exit detection; Windows/Linux updater unsupported | 88 frontend and 13 backend scoped tests passed on macOS; native install/quit not exercised |
| `workbuddy-ai`     | Existing version row and native/regional adapter                        | No existing automatic desktop update path; retain unsupported/absent behavior on every platform                   | Source assessment and shared update regressions passed; native not rechecked               |
| `qoder`            | Tools version row; existing macOS desktop updater and publisher adapter | Implemented deferred outcome and local neutral feedback; kernel exit detection; Windows/Linux updater unsupported | 88 frontend and 13 backend scoped tests passed on macOS; native install/quit not exercised |
| `kimi`             | Tools version row; existing macOS desktop updater and publisher adapter | Implemented deferred outcome and local neutral feedback; kernel exit detection; Windows/Linux updater unsupported | 88 frontend and 13 backend scoped tests passed on macOS; native install/quit not exercised |
| `qwen`             | Tools version row; existing CLI/native adapter                          | Preserve CLI update eligibility and genuine error handling on supported macOS/Windows/Linux paths                 | Source assessment and shared update regressions passed; native not rechecked               |
| `opencode`         | Tools version row; existing CLI/native adapter                          | Preserve CLI update eligibility and genuine error handling on supported macOS/Windows/Linux paths                 | Source assessment and shared update regressions passed; native not rechecked               |
| `grokbuild`        | Tools version row; existing CLI/native adapter                          | Preserve CLI update eligibility and genuine error handling on supported macOS/Windows/Linux paths                 | Source assessment and shared update regressions passed; native not rechecked               |
| `openclaw`         | Tools version row; existing CLI/native adapter                          | Preserve CLI update eligibility and genuine error handling on supported macOS/Windows/Linux paths                 | Source assessment and shared update regressions passed; native not rechecked               |
| `hermes`           | Tools version row; existing CLI/native adapter                          | Preserve CLI update eligibility and genuine error handling on supported macOS/Windows/Linux paths                 | Source assessment and shared update regressions passed; native not rechecked               |
| `zcode`            | Tools version row; existing macOS desktop updater and publisher adapter | Implemented deferred outcome and local neutral feedback; kernel exit detection; Windows/Linux updater unsupported | 88 frontend and 13 backend scoped tests passed on macOS; native install/quit not exercised |
| `deepseek-harness` | Tools version row; existing macOS desktop updater and publisher adapter | Implemented deferred outcome and local neutral feedback; kernel exit detection; Windows/Linux updater unsupported | 88 frontend and 13 backend scoped tests passed on macOS; native install/quit not exercised |
| `glm`              | Shared version UI without a GLM desktop updater                         | No GLM updater can return the deferred-exit result                                                                | Source assessment. Native unverified                                                       |
| `t3code`           | Existing version row and native/regional adapter                        | No existing automatic desktop update path; retain unsupported/absent behavior on every platform                   | Source assessment and shared update regressions passed; native not rechecked               |
| `trae`             | Tools version row; existing macOS desktop updater and publisher adapter | Implemented deferred outcome and local neutral feedback; kernel exit detection; Windows/Linux updater unsupported | 88 frontend and 13 backend scoped tests passed on macOS; native install/quit not exercised |
| `trae-intl`        | Tools version row; existing macOS desktop updater and publisher adapter | Implemented deferred outcome and local neutral feedback; kernel exit detection; Windows/Linux updater unsupported | 88 frontend and 13 backend scoped tests passed on macOS; native install/quit not exercised |
| `doubaowork`       | Tools version row; existing macOS desktop updater and publisher adapter | Implemented deferred outcome and local neutral feedback; kernel exit detection; Windows/Linux updater unsupported | 88 frontend and 13 backend scoped tests passed on macOS; native install/quit not exercised |

See [the update feedback report](2026-11-17-desktop-update-feedback.md).

## Desktop startup probe compatibility

The December 7 follow-up uses the same per-Agent matrix. Claude Desktop on
macOS and Windows checks the model or group named in its startup request.
An unmapped bare native Claude name can still use a saved Code, Cowork or Chat
selection. Only the Claude Desktop Messages adapter makes this selection.

On macOS 26.6.2 arm64, the original backend sent the startup probe to the
saved Code selection and received HTTP 400. A synthetic regression reproduced
the wrong destination. All 22 connection tests passed on the revised working
tree based on `86455078`, including explicit group and model aliases, the
`[1m]` suffix, a removed alias, upstream rejection and native fallback.
In Claude Desktop 18.35363.2, **Check again** sent the request to a member of
the configured group and received HTTP 200. The warning and retry button
disappeared. This was a native recheck in an open window. A fresh process
launch and native Windows acceptance were not exercised.
The full macOS checks passed with 8,418 Rust tests passed, 33 ignored and
5,418 renderer tests passed. TypeScript, renderer build, formatting, Clippy,
CI helper tests and the production dependency audit also passed.

Assessment started on 2026-11-17 before implementation. The exact authenticated
Claude Desktop startup probe must be isolated from saved conversation ownership
and may retry once after an explicit upstream requirement to enable thinking. Actual upstream success remains required. Ordinary requests,
credential failures and security decisions retain their existing behavior. The
adapter runs in shared Rust on macOS and Windows; native acceptance is separate.

| Agent ID           | Entry point and protocol/native adapter                                                  | Runtime and UI assessment                                                                                                             | Verification                                                                                                                                                                                                                                            |
| ------------------ | ---------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `claude`           | Existing shared/native connection; CLI/desktop and regional variant as inventoried above | No Desktop startup probe marker; preserve request/response and UI behavior on supported platforms                                     | Source assessment and shared-ingress isolation regressions passed on macOS; native paths not rechecked                                                                                                                                                  |
| `claude-desktop`   | Authenticated native startup probe; Messages to Messages/Chat/Responses/Gemini           | Implemented isolated request-local probe state and bounded compatibility retry; native gateway banner clears only on upstream success | 22 shared-ingress/recovery regressions passed on macOS, including stale ownership, four upstream protocols and both policy states; installed old backend returned 409; updated macOS startup check accepted with banner removed; native Windows pending |
| `codex`            | Existing shared/native connection; CLI/desktop and regional variant as inventoried above | No Desktop startup probe marker; preserve request/response and UI behavior on supported platforms                                     | Source assessment and shared-ingress isolation regressions passed on macOS; native paths not rechecked                                                                                                                                                  |
| `gemini`           | Existing shared/native connection; CLI/desktop and regional variant as inventoried above | No Desktop startup probe marker; preserve request/response and UI behavior on supported platforms                                     | Source assessment and shared-ingress isolation regressions passed on macOS; native paths not rechecked                                                                                                                                                  |
| `pi`               | Existing shared/native connection; CLI/desktop and regional variant as inventoried above | No Desktop startup probe marker; preserve request/response and UI behavior on supported platforms                                     | Source assessment and shared-ingress isolation regressions passed on macOS; native paths not rechecked                                                                                                                                                  |
| `workbuddy`        | Existing shared/native connection; CLI/desktop and regional variant as inventoried above | No Desktop startup probe marker; preserve request/response and UI behavior on supported platforms                                     | Source assessment and shared-ingress isolation regressions passed on macOS; native paths not rechecked                                                                                                                                                  |
| `workbuddy-ai`     | Existing shared/native connection; CLI/desktop and regional variant as inventoried above | No Desktop startup probe marker; preserve request/response and UI behavior on supported platforms                                     | Source assessment and shared-ingress isolation regressions passed on macOS; native paths not rechecked                                                                                                                                                  |
| `qoder`            | Existing shared/native connection; CLI/desktop and regional variant as inventoried above | No Desktop startup probe marker; preserve request/response and UI behavior on supported platforms                                     | Source assessment and shared-ingress isolation regressions passed on macOS; native paths not rechecked                                                                                                                                                  |
| `kimi`             | Existing shared/native connection; CLI/desktop and regional variant as inventoried above | No Desktop startup probe marker; preserve request/response and UI behavior on supported platforms                                     | Source assessment and shared-ingress isolation regressions passed on macOS; native paths not rechecked                                                                                                                                                  |
| `qwen`             | Existing shared/native connection; CLI/desktop and regional variant as inventoried above | No Desktop startup probe marker; preserve request/response and UI behavior on supported platforms                                     | Source assessment and shared-ingress isolation regressions passed on macOS; native paths not rechecked                                                                                                                                                  |
| `opencode`         | Existing shared/native connection; CLI/desktop and regional variant as inventoried above | No Desktop startup probe marker; preserve request/response and UI behavior on supported platforms                                     | Source assessment and shared-ingress isolation regressions passed on macOS; native paths not rechecked                                                                                                                                                  |
| `grokbuild`        | Existing shared/native connection; CLI/desktop and regional variant as inventoried above | No Desktop startup probe marker; preserve request/response and UI behavior on supported platforms                                     | Source assessment and shared-ingress isolation regressions passed on macOS; native paths not rechecked                                                                                                                                                  |
| `openclaw`         | Existing shared/native connection; CLI/desktop and regional variant as inventoried above | No Desktop startup probe marker; preserve request/response and UI behavior on supported platforms                                     | Source assessment and shared-ingress isolation regressions passed on macOS; native paths not rechecked                                                                                                                                                  |
| `hermes`           | Existing shared/native connection; CLI/desktop and regional variant as inventoried above | No Desktop startup probe marker; preserve request/response and UI behavior on supported platforms                                     | Source assessment and shared-ingress isolation regressions passed on macOS; native paths not rechecked                                                                                                                                                  |
| `zcode`            | Existing shared/native connection; CLI/desktop and regional variant as inventoried above | No Desktop startup probe marker; preserve request/response and UI behavior on supported platforms                                     | Source assessment and shared-ingress isolation regressions passed on macOS; native paths not rechecked                                                                                                                                                  |
| `deepseek-harness` | Existing shared/native connection; CLI/desktop and regional variant as inventoried above | No Desktop startup probe marker; preserve request/response and UI behavior on supported platforms                                     | Source assessment and shared-ingress isolation regressions passed on macOS; native paths not rechecked                                                                                                                                                  |
| `glm`              | Native ingress guard without a Claude Desktop probe adapter                              | Claude Desktop startup probe compatibility is inapplicable                                                                            | Source assessment. Native unverified                                                                                                                                                                                                                    |
| `t3code`           | Existing shared/native connection; CLI/desktop and regional variant as inventoried above | No Desktop startup probe marker; preserve request/response and UI behavior on supported platforms                                     | Source assessment and shared-ingress isolation regressions passed on macOS; native paths not rechecked                                                                                                                                                  |
| `trae`             | Existing shared/native connection; CLI/desktop and regional variant as inventoried above | No Desktop startup probe marker; preserve request/response and UI behavior on supported platforms                                     | Source assessment and shared-ingress isolation regressions passed on macOS; native paths not rechecked                                                                                                                                                  |
| `trae-intl`        | Existing shared/native connection; CLI/desktop and regional variant as inventoried above | No Desktop startup probe marker; preserve request/response and UI behavior on supported platforms                                     | Source assessment and shared-ingress isolation regressions passed on macOS; native paths not rechecked                                                                                                                                                  |
| `doubaowork`       | Existing shared/native connection; CLI/desktop and regional variant as inventoried above | No Desktop startup probe marker; preserve request/response and UI behavior on supported platforms                                     | Source assessment and shared-ingress isolation regressions passed on macOS; native paths not rechecked                                                                                                                                                  |

See [the startup probe report](2026-11-17-desktop-startup-probe.md).

## Tool-call risk warnings: current gaps

The full feature remains incomplete. Gateway connectivity and DLP text inspection do not establish tool-call observation. Registered native shell semantics require structured tool calls and a matching enabled risk policy. Warnings and records observe proposed calls; they do not block local execution.

| Agent ID           | Agent                   | Implementation status                                                                                                                          | Native acceptance evidence                                                                                                                                                                                                                                        |
| ------------------ | ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `claude`           | Claude Code             | Registered `Bash` schema and shell semantics                                                                                                   | Not rechecked in this follow-up                                                                                                                                                                                                                                   |
| `claude-desktop`   | Claude Desktop          | Registered `Bash` schema and shell semantics                                                                                                   | Not rechecked in this follow-up                                                                                                                                                                                                                                   |
| `codex`            | Codex                   | Registered `exec_command` and `shell_command`                                                                                                  | Not rechecked in this follow-up; keep the user's route off                                                                                                                                                                                                        |
| `gemini`           | Gemini CLI              | Registered `run_shell_command`                                                                                                                 | Not rechecked in this follow-up                                                                                                                                                                                                                                   |
| `pi`               | Pi                      | Registered `bash`; native session helper delivered                                                                                             | User confirmed warning/session ID and `pi_` display acceptance                                                                                                                                                                                                    |
| `workbuddy`        | WorkBuddy China         | Registered `Bash`                                                                                                                              | A native risk event with a conversation ID was observed                                                                                                                                                                                                           |
| `workbuddy-ai`     | WorkBuddy International | Registered `Bash`                                                                                                                              | A native risk event with a conversation ID was observed                                                                                                                                                                                                           |
| `qoder`            | Qoder CN                | Registered `Bash`                                                                                                                              | Native retest remains pending                                                                                                                                                                                                                                     |
| `kimi`             | Kimi Code               | Registered native `Shell`; schema, policy and shared-routing regressions passed                                                                | User reported no warning; native retest pending                                                                                                                                                                                                                   |
| `qwen`             | Qwen Code               | Registered native `run_shell_command`; schema, policy and shared-routing regressions passed                                                    | User reported no warning; native retest pending                                                                                                                                                                                                                   |
| `opencode`         | OpenCode                | Registered native `shell` and legacy `bash` string-command schemas on shared routes                                                            | User confirmed native tool-warning and session-ID acceptance passed on 2026-11-17; nested code-mode calls and other platforms remain unverified                                                                                                                   |
| `grokbuild`        | Grok Build              | Registered `run_terminal_command`, internal compatibility alias `run_terminal_cmd` and Cursor preset `Shell`                                   | User confirmed native tool-risk acceptance passed on 2026-11-17; other platforms and presets remain unverified                                                                                                                                                    |
| `openclaw`         | OpenClaw                | Registered native `exec` string-command schema on shared routes                                                                                | User requested skipping OpenClaw on 2026-11-17; native acceptance remains unverified; nested code-mode calls remain unverified                                                                                                                                    |
| `hermes`           | Hermes                  | Registered native `terminal` string-command schema on shared routes                                                                            | User confirmed native tool-warning and session-ID acceptance passed on 2026-11-17; scheduled/delegated scope and other platforms remain unverified                                                                                                                |
| `zcode`            | ZCode                   | Registered native `Bash` string-command schema on shared routes                                                                                | User confirmed the instructed native tool-risk acceptance passed on 2026-11-17; automated regressions remain unexecuted                                                                                                                                           |
| `deepseek-harness` | DeepSeek Harness        | Registered native `bash`; added a native request-header extension and validated session-header extraction                                      | User confirmed native warning and session-ID acceptance passed on 2026-11-17; PowerShell/interactive variants remain unverified                                                                                                                                   |
| `glm`              | GLM                     | No registered GLM tool schema or supported native observation path                                                                             | Native structured calls, risk evaluation, persistence, session correlation and notifications remain unverified                                                                                                                                                    |
| `t3code`           | T3 Code                 | Registered `exec_command`/`cmd` and `shell_command`/`command` for the managed Codex driver, including Responses routing                        | User confirmed completion of native tool-warning testing on 2026-11-17; the session-header and prefix repairs are implemented, but final session-ID appearance was not separately confirmed; regressions remain unexecuted and other T3 drivers remain unverified |
| `trae`             | TRAE CN                 | Native `PreToolUse` / `RunCommand` observer with edition-bound authentication, supplied session identity and asynchronous risk persistence     | User confirmed native warning delivery after enabling Configured Hooks on 2026-11-17; `trae_cn_` session-prefix correction is implemented, awaiting new-record retest                                                                                             |
| `trae-intl`        | TRAE International      | Separate native `PreToolUse` / `RunCommand` observer; existing user hooks and permissions preserved                                            | User reported routing_unknown_continuation / 409 after a tool call on 2026-11-17; edition-parity continuation repair is implemented, awaiting new-build retest; native warning delivery remains unverified                                                        |
| `doubaowork`       | Doubao Work             | Legacy `Bash` lifecycle retained; current-runtime shell report collector added with `doubaowork_` session identity and truthful reported stage | **Implemented; new-build native notification acceptance pending.** Previous native failure reproduced; actual report schema confirmed on macOS. Windows native acceptance pending.                                                                                |

Shared Rust implementation applies across platforms, but native Windows/macOS/Linux acceptance must be recorded for each applicable path. A passed macOS fixture is not Windows acceptance. Do not infer session availability where a client supplies no recognized stable identity, and never substitute request IDs or generated per-request IDs.

Required verification for each missing adapter includes a structured native schema, JSON/SSE transport as applicable, enabled and disabled policy, malformed/duplicate/namespaced definitions, bounded collection, preserved forwarding, client identity, session correlation when supplied, persisted event and notification delivery. Native collectors must distinguish a proposed call from executed output and preserve existing security decisions and user configuration.

Kimi's native `Shell` command input is defined by its [official shell implementation](https://github.com/MoonshotAI/kimi-cli/blob/main/src/kimi_cli/tools/shell/__init__.py). Qwen's `run_shell_command` identity and string command schema are defined in its [official tool names](https://github.com/QwenLM/qwen-code/blob/main/packages/core/src/tools/tool-names.ts) and [shell implementation](https://github.com/QwenLM/qwen-code/blob/main/packages/core/src/tools/shell.ts). These contracts establish the bounded adapters; they do not prove native acceptance on the user's installed versions.

## Current follow-up evidence and limits

The seven new shared-route adapters use native string-command definitions rather than matching tool-name text in chat messages. Their schema, catalog-boundary, client-policy and shared-routing regressions were expanded, including the managed T3 Responses path. The installed ZCode `Bash` definition, DeepSeek Harness `dsh-tool-bash` packages, T3 Codex projector, OpenClaw `execSchema`, Hermes terminal schema, OpenCode shell declaration and Grok Build embedded tool/preset documentation establish these contracts. [OpenCode tools](https://opencode.ai/docs/tools/) and the [Hermes terminal implementation](https://github.com/NousResearch/hermes-agent/blob/main/tools/terminal_tool.py) provide primary references. This does not establish coverage for arbitrary JavaScript code-mode tools, PowerShell-specific syntax, interactive terminal input or other unregistered tools.

TRAE uses its [official pre-execution hook contract](https://docs.trae.cn/ide_hook-configuration-reference). With existing connection consent and live risk collection enabled, VaryAI adds an owned global `RunCommand` hook for each edition, using separately authenticated loopback endpoints. Disabled collection/consent removes the owned entry; user-edited and unrelated hooks remain untouched. The helper emits no permission decision, never rewrites tool arguments and bounds observation to 750 ms. Native Hook settings and sandbox restrictions are not overridden. Installation does not prove that the client has enabled or loaded the Hook.

Doubao Work's background bundle retains a legacy ToolCallManager lifecycle; its presence does not establish that the current native execution runtime uses it. Read-only inspection on 2026-11-17 confirmed its nine lifecycle observers and the `onBeforeExecution`/`onExecutionComplete` contract without installing an observer or executing a command. The new collector discovers that contract, observes only native-instance `Bash` calls, extracts the supported command field and supplied conversation ID, and removes its observer on shutdown/reconnect. It does not read chat histories, modify signed calls, change permissions, pause the debugger or buffer network responses. Windows uses the same observer when its existing loopback debugging connection is available; configuring or launching that connection on Windows remains outside the existing macOS-only launch helper.

The user requested no test execution in this follow-up. Added regression cases are unexecuted, and native warning delivery and applicable Windows/Linux acceptance remain pending. Do not reuse the earlier committed tree's passing results for this working tree.

Initial verification on 2026-11-17, before the subsequent Harness session-ID repair, covers the uncommitted tool-risk follow-up over `1c53f58f`, on macOS 26.6.2 / arm64, Rust 1.98.1, Node 20.20.2 and pnpm 10.12.3:

- `cargo check --lib --manifest-path src-tauri/Cargo.toml`: passed during implementation.
- `cargo check --tests --manifest-path src-tauri/Cargo.toml`: passed against that initial source snapshot, including compilation of its added regressions; no tests were executed. The existing unused `quota_panel::Manager::expiring` warning remains outside this change.
- `cargo fmt --manifest-path src-tauri/Cargo.toml`, Prettier checks for the changed helper scripts/documents, `node --check` for all four new JavaScript files, and `git diff --check`: passed.
- Full unit/integration test execution, renderer checks, Clippy, production dependency audit, platform-native warning delivery, Windows/Linux jobs and CI acceptance were not performed in this follow-up. No application was built, installed or restarted for acceptance; Codex routing was left untouched.

## Harness session-ID acceptance follow-up

The user confirmed that the native risk warning appears, but the tested build recorded no session ID. The installed agent loop passes its native session ID into pi-ai. Its configurable compatibility gate withholds automatic session-affinity switches for Chat/Anthropic, so the repair uses the supported synchronous `llm-pi-ai/request-headers` extension instead of unsupported provider configuration. The extension forwards only the actual session ID to local Harness connection URLs through `x-vary-harness-session-id`; it never reads histories or credentials, derives identity from cache/request IDs, or exports that private header upstream. Existing native session headers are also recognized, and stored audit/tool IDs retain the `deepseek-harness_` prefix.

The owned Cordis extension entry is journaled separately from foreign plugins, preserves pre-extension receipts, and is removed when the connection is restored. Its isolated module is installed without replacing unexpected content and repaired if missing for an active connection. After a new build, reconnect Harness and restart it once to load the extension, then generate a new event; historical missing IDs are not backfilled. Regression cases for the header waterfall, native schema round trips, restoration, supplied-session correlation, invalid/duplicate headers and upstream privacy were added but not executed. JavaScript syntax and diff-whitespace checks passed. `cargo check --tests --manifest-path src-tauri/Cargo.toml` passed for this follow-up on the same macOS/Rust host; tests were compiled but not executed, and the existing unrelated `quota_panel::Manager::expiring` warning remains. The user subsequently confirmed native warning and new-record session-ID acceptance passed on 2026-11-17. Windows/Linux verification remains pending.

## T3 Code session-ID follow-up

Managed T3 Code uses the native Codex Responses driver. Session correlation now recognizes its `thread-id`, `session-id`, `session_id` and `x-session-id` headers, with supported metadata as a fallback, and retains the `t3code_` audit prefix. Extraction validates bounded identities and rejects repeated header values; request IDs, response IDs and cache keys are never substituted. Shared-routing regressions now supply the native thread header instead of synthetic metadata. Existing missing IDs are not backfilled. Implementation is shared across platforms; native acceptance requires a new event after installing the updated VaryAI build.

## WorkBuddy native catalog additions (2026-11-18)

Both WorkBuddy editions previously compared the complete model array with the
connection receipt. Adding unrelated native models could therefore report a lost
connection even though every managed model remained unchanged. Receipt loading
now accepts additive native rows and row reordering while preserving these rows
in the disconnect/suspend restoration baseline. Existing row changes, removals,
duplicate IDs, newly added managed rows and unrelated object-field changes still
require recovery. Status reads do not write client configuration or advance its
application timestamp.

The inventory below was checked against `src/config/appConfig.tsx` and the
backend connection registries. Entry points are existing connection status,
reload, suspension and disconnect. The new adapter is limited to both WorkBuddy
editions and handles array/object catalogs using shared macOS/Windows code;
existing platform support is preserved. There are no changes to tool security,
forwarding protocols, model parameters, credentials, session correlation or
notifications. Other Agent adapters and their UI states are unchanged.

| Agent              | Variant                         | Adapter, runtime and UI impact                                                 | Verification / native acceptance                                                       |
| ------------------ | ------------------------------- | ------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------- |
| `claude`           | CLI                             | Existing adapter, runtime and UI behavior retained                             | Existing suite coverage; native not rechecked                                          |
| `claude-desktop`   | Desktop                         | Existing adapter, runtime and UI behavior retained                             | Existing suite coverage; native not rechecked                                          |
| `codex`            | CLI/desktop; existing WSL paths | Existing adapter, runtime and UI behavior retained                             | Existing suite coverage; native not rechecked                                          |
| `gemini`           | CLI                             | Existing adapter, runtime and UI behavior retained                             | Existing suite coverage; native not rechecked                                          |
| `grokbuild`        | CLI                             | Existing adapter, runtime and UI behavior retained                             | Existing suite coverage; native not rechecked                                          |
| `opencode`         | CLI                             | Existing adapter, runtime and UI behavior retained                             | Existing suite coverage; native not rechecked                                          |
| `openclaw`         | CLI                             | Existing adapter, runtime and UI behavior retained                             | Existing suite coverage; native not rechecked                                          |
| `hermes`           | CLI                             | Existing adapter, runtime and UI behavior retained                             | Existing suite coverage; native not rechecked                                          |
| `pi`               | CLI                             | Existing adapter, runtime and UI behavior retained                             | Existing suite coverage; native not rechecked                                          |
| `workbuddy`        | China desktop                   | Adopt native catalog additions; preserve connection, timestamp and restoration | Array/object status, reload, conflict and disconnect; array suspend; native unverified |
| `workbuddy-ai`     | International desktop           | Adopt native catalog additions; preserve connection, timestamp and restoration | Array/object status, reload, conflict and disconnect; array suspend; native unverified |
| `qoder`            | China desktop                   | Existing adapter, runtime and UI behavior retained                             | Existing suite coverage; native not rechecked                                          |
| `doubaowork`       | Desktop; separate native audit  | Existing adapter, runtime and UI behavior retained                             | Existing suite coverage; native not rechecked                                          |
| `trae`             | China native bridge             | Existing adapter, runtime and UI behavior retained                             | Existing suite coverage; native not rechecked                                          |
| `trae-intl`        | International native bridge     | Existing adapter, runtime and UI behavior retained                             | Existing suite coverage; native not rechecked                                          |
| `kimi`             | CLI/desktop                     | Existing adapter, runtime and UI behavior retained                             | Existing suite coverage; native not rechecked                                          |
| `qwen`             | CLI                             | Existing adapter, runtime and UI behavior retained                             | Existing suite coverage; native not rechecked                                          |
| `zcode`            | Desktop                         | Existing adapter, runtime and UI behavior retained                             | Existing suite coverage; native not rechecked                                          |
| `deepseek-harness` | Native harness                  | Existing adapter, runtime and UI behavior retained                             | Existing suite coverage; native not rechecked                                          |
| `t3code`           | Desktop; managed Codex          | Existing adapter, runtime and UI behavior retained                             | Existing suite coverage; native not rechecked                                          |

The new regression first failed against the old implementation. Earlier focused
validation over `2adbcd63` passed 149 connection tests with one ignored test.
Final verification uses the working tree over `81763452`, after fast-forwarding
`origin/main` and aligning `package.json`, the Rust package/lock entry and Tauri
configuration to version `0.4.0`. Host: macOS 26.6.2 arm64, Node 22.22.0,
pnpm 10.12.3, Rust/Cargo 1.98.1. Passed: `pnpm typecheck`,
`pnpm format:check`, `pnpm build:renderer`, `pnpm test:unit` (322 files,
4,376 tests), `pnpm audit --prod`, all documented helper suites (`test:dev`,
`test:macos-dmg`, `test:trae-bridge`, `test:model-default`, `test:pi-session`,
`test:workbuddy-checkin-auth`, `test:doubao-checkin`, `test:agent-rewards`,
`test:qoder-codec`, CI policy and shared-v23 recovery), Rust formatting,
`cargo check` and `cargo clippy -- -D warnings` with the application manifest.
`cargo test --lib --manifest-path src-tauri/Cargo.toml` passed 7,740 tests
with 21 ignored. `cargo test --no-fail-fast --manifest-path src-tauri/Cargo.toml`
passed 7,905 tests across 16 groups with 21 ignored and no failures.
The test build reported the existing unused-method and macOS unwind-table linker
warnings. Version consistency checks, formatting of the changed JSON manifests
and `git diff --check` also passed. This section was formatted
separately; inherited document-wide table formatting was preserved.

Native rebuilt-app acceptance remains unverified. Initial cross-platform CI
results for PR #68 are recorded in the shutdown-fixture section below. Local
checks do not establish native integration, installer or release acceptance.

## Qoder TLS shutdown regression fixture (2026-11-18)

[PR #68 CI run 44226715687](https://github.com/varium-ai/varyai/actions/runs/44226715687)
checked `51e83af94462a3cd403473556ebf16c6e5e264bd`. Frontend, macOS, Linux and
Windows-to-WSL2 jobs passed. The ordinary Windows job failed only
`proxy::qoder_tls::tests::stop_waits_for_socket_cleanup_beyond_the_old_deadline`
with Winsock 10048 / `AddrInUse`; its WorkBuddy catalog regression passed.

The shutdown fixture released an OS-assigned ephemeral port and then tried to
bind that address again, leaving a race with other parallel socket fixtures.
It now holds the original listener in an `Arc` and observes its lifetime through
a `Weak` reference. Shutdown must still wait for the 3,100 ms delayed task,
complete the original cleanup marker and release the original listener.
The resource assertions no longer depend on the address remaining unclaimed.
This only changes the test fixture; production shutdown, native adapters,
forwarding and UI behavior for all Agents in the inventory above are unchanged.

The updated fixture passed locally. A negative control temporarily restored the
historical three-second `timeout(task)` implementation and failed the retained
`cleaned` assertion as expected; the correct production implementation was then
restored byte-for-byte. The first negative-control build was interrupted by
missing shared-target artifacts, so the completed negative control and subsequent
backend checks use an independent `CARGO_TARGET_DIR`, dev/test debug information
set to zero (as in CI), and incremental compilation disabled. Host: macOS 26.6.2
arm64, Rust/Cargo 1.98.1, Node 22.22.0, pnpm 10.12.3.

Frontend typecheck, renderer build, formatting, production dependency audit and
all documented helper checks passed. The first full frontend run encountered two
10-second subprocess timeouts in the unchanged mocked notarization fixture;
its 21 tests passed independently, and the final full rerun passed all 4,376 tests
across 322 files. No notarization test or timeout was changed.

Backend formatting, compile and Clippy checks passed. `cargo test --lib` passed
7,740 tests with 21 ignored; `cargo test --no-fail-fast` passed 7,905 tests across
16 groups with 21 ignored. All Cargo commands used `--manifest-path
src-tauri/Cargo.toml`. The final production prefix of `qoder_tls.rs` matches
`51e83af9` exactly, and diff whitespace checks passed. Native Agent self-tests
remain unverified. Follow-up cross-platform acceptance must be checked on the
new head of [PR #68](https://github.com/varium-ai/varyai/pull/68), rather than
inferred from these local results.

## Restart freshness after a gateway restart

The suspended shared-connection resume path previously assigned a new application timestamp even when restoring the identical projection. This made a gateway restart look like a new configuration change and invalidated WorkBuddy and WorkBuddy AI persisted default-model confirmations. The resume path now retains the previous timestamp when startup-relevant configuration is unchanged and no client loaded the temporarily restored native configuration. Native macOS launch times and Windows process creation times detect clients opened during suspension; actual configuration changes and reopened clients still require loading the current projection. This changes automatic freshness reporting, not the unconditional explicit restart action. Previously invalidated confirmation markers require one client restart to establish current readback. Added regressions cover both WorkBuddy editions, all shared Agent configuration comparisons, mixed process ages and unknown launch times; test execution and native acceptance remain pending.

Verification for the subsequent T3 session and restart-freshness working-tree changes on the same macOS host: `cargo fmt --check --manifest-path src-tauri/Cargo.toml`, Prettier for the two updated documents and `git diff --check` passed. `cargo check --tests --manifest-path src-tauri/Cargo.toml` was delayed by another Cargo process holding the build-directory lock and then stopped during dependency compilation; this snapshot has no completed compile acceptance. No tests were executed, and Windows/Linux verification and native retests remain pending. No commit, push, application installation or Codex route change was performed.

## Explicit configuration and reconnection

Source assessment covers every entry point. Native acceptance below is pending for this follow-up. Shared reconnection archives the old receipt, retains external edits as its new baseline and writes the current managed projection. Existing native consent, credential access and platform support remain applicable. TRAE's explicit replacement intent is distinct from ordinary model selection and background refresh.

| Agent ID           | Implementation path                                                                                   | Native acceptance in this follow-up                                       |
| ------------------ | ----------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| `claude`           | Shared receipt release, rebuild and install                                                           | Not rechecked                                                             |
| `claude-desktop`   | Desktop-aware shared release, visibility validation and install                                       | Not rechecked                                                             |
| `codex`            | Explicit native Codex reconnect and durable selection                                                 | Not rechecked; keep the user's route off                                  |
| `gemini`           | Shared receipt release, rebuild and install                                                           | Not rechecked                                                             |
| `pi`               | Shared receipt release, rebuild and install                                                           | Not rechecked                                                             |
| `workbuddy`        | Desktop-aware shared release, rebuild and install                                                     | Not rechecked                                                             |
| `workbuddy-ai`     | Desktop-aware shared release, rebuild and install                                                     | Not rechecked                                                             |
| `qoder`            | Desktop-aware shared release, rebuild and install                                                     | Not rechecked                                                             |
| `opencode`         | Shared receipt release, rebuild and install                                                           | Not rechecked                                                             |
| `grokbuild`        | Shared receipt release, rebuild and install                                                           | Not rechecked                                                             |
| `openclaw`         | Shared receipt release, rebuild and install                                                           | Not rechecked                                                             |
| `hermes`           | Shared receipt release, rebuild and install                                                           | Not rechecked                                                             |
| `kimi`             | Shared receipt release, rebuild and install                                                           | Not rechecked                                                             |
| `qwen`             | Shared receipt release, rebuild and install                                                           | Not rechecked                                                             |
| `zcode`            | Shared release with native rule-envelope repair, rebuild and install                                  | Not rechecked                                                             |
| `deepseek-harness` | Native credential-aware release, rebuild and install                                                  | Not rechecked                                                             |
| `glm`              | GLM settings path registered. Shared receipt and native apply adapters missing                        | Pending                                                                   |
| `t3code`           | Shared receipt release, rebuild and install                                                           | Not rechecked                                                             |
| `trae`             | Explicit configuration/retry requests native managed-model replacement; failures retain the intention | Read-only saved/native catalog match passed; new replacement path pending |
| `trae-intl`        | Explicit configuration/retry requests native managed-model replacement; failures retain the intention | Read-only saved/native catalog match passed; new replacement path pending |
| `doubaowork`       | Native audit connection/launch path; the product exposes no editable provider/model projection        | Not rechecked                                                             |

## Default-model restart controls (2026-11-17)

Pre-implementation review found T3 Code absent from the desktop restart registry despite having a desktop configuration adapter. The shared UI also discarded the backend `restartRequired` flag and hid pending restart actions during configuration recovery. Harness has a macOS bundle adapter; process discovery, native reload and stopped clients are separate states. No running Harness desktop instance was observed during the read-only inspection, so that observation cannot establish the state at the user's model switch. This change must not claim that every model switch requires restarting or that existing conversations automatically change their model.

| Agent              | macOS entry point                          | Windows entry point                          | Model-change UI assessment                                                          |
| ------------------ | ------------------------------------------ | -------------------------------------------- | ----------------------------------------------------------------------------------- |
| Claude Code        | CLI                                        | CLI                                          | Reload/reopen CLI; no desktop process restart                                       |
| Claude Desktop     | Verified bundle                            | Native executable/package                    | Shared restart status; native retest pending                                        |
| Codex              | Verified bundle and reload state           | Native package and reload state              | Shared restart status; route untouched                                              |
| Gemini CLI         | CLI                                        | CLI                                          | Reload/reopen CLI; no desktop process restart                                       |
| Grok Build         | CLI                                        | CLI                                          | Reload/reopen CLI; no desktop process restart                                       |
| OpenCode           | CLI integration                            | CLI integration                              | Desktop lifecycle absent; not claimed supported                                     |
| OpenClaw           | CLI integration                            | CLI integration                              | Reload/reopen CLI; no desktop process restart                                       |
| Hermes             | CLI integration                            | CLI integration                              | Reload/reopen CLI; no desktop process restart                                       |
| Pi                 | CLI                                        | CLI                                          | Reload/reopen CLI; no desktop process restart                                       |
| WorkBuddy          | Verified bundle and default-model readback | Native executable and default-model readback | Shared restart status; previous user acceptance predates this follow-up             |
| WorkBuddy AI       | Separate verified bundle and readback      | Separate native executable and readback      | Shared restart status; previous user acceptance predates this follow-up             |
| Qoder CN           | Verified bundle and readback               | Native executable and readback               | Shared restart status; native retest pending                                        |
| Doubao Work        | Audit launch/restart                       | Native lifecycle adapter absent              | Audit-only; no managed default-model dropdown                                       |
| TRAE CN            | Edition-bound bridge and bundle            | Edition-bound bridge and executable          | Shared restart status and native selection readback                                 |
| TRAE International | Separate bridge and bundle                 | Separate bridge and executable               | Shared restart status and native selection readback                                 |
| Kimi Code          | Verified desktop bundle; CLI also exists   | Native desktop lifecycle absent              | Desktop/CLI runtime distinction remains necessary                                   |
| Qwen Code          | CLI                                        | CLI                                          | Reload/reopen CLI; no desktop process restart                                       |
| ZCode              | Verified bundle                            | Verified executable paths                    | Default selection carries a supported reasoning option. Native acceptance pending.  |
| DeepSeek Harness   | Verified bundle                            | Verified executable paths                    | Confirmed manual restart for current or stopped desktop. Native acceptance pending. |
| T3 Code            | Missing before this change                 | Missing before this change                   | Add verified bundle/native executable lifecycle and honor backend restart status    |

Session-label assessment: existing Agent identities remain unchanged. Pi's existing display normalization is extended to T3 Code so both historical raw IDs and new prefixed IDs display exactly one `t3code_` prefix in the event list and details. Missing IDs stay missing; filtering and persisted identity are not rewritten.

T3 Code now registers `com.t3tools.t3code` on macOS and standard Windows main/Alpha/Beta executable identities for freshness detection and explicit quit/reopen. Shared restart controls honor the backend flag independently of recovery state; configuration repair remains a separate action. No client was launched, restarted or reconfigured during this inspection. CLI-only agents still have no desktop restart adapter.

The November 24 follow-up registers per-user and per-machine Windows Harness executable paths and exposes a confirmed manual restart on macOS and Windows. Stale processes continue to show the pending configuration badge. The shared and direct ZCode projections now write a default reasoning option supported by the selected model. Installed client acceptance on both platforms remains pending.

Verification for the final uncommitted restart-control and T3 session-label follow-up over `1c53f58f`, on the same macOS 26.6.2 / arm64, Rust 1.98.1, Node 20.20.2 and pnpm 10.12.3 host: `pnpm typecheck`, `cargo check --tests --manifest-path src-tauri/Cargo.toml`, targeted Prettier checks, `cargo fmt --check --manifest-path src-tauri/Cargo.toml` and `git diff --check` passed. This supersedes the interrupted compilation recorded above for the earlier snapshot, including compilation of the prior WorkBuddy freshness and T3 session repairs. The existing unrelated `quota_panel::Manager::expiring` dead-code warning remains. Added regressions cover all UI Agent identifiers' backend restart requirement, T3 Windows installation identity boundaries and historical/already-prefixed T3 event labels in both list and details. Tests were compiled but not executed, as requested; Windows/Linux native builds, native restart/model-switch acceptance and full CI acceptance remain pending. No commit or push was made; Codex routing remains untouched.

## OpenCode session-ID follow-up (2026-11-17)

Pre-implementation assessment: the installed Homebrew OpenCode 1.19.5 binary sends `x-opencode-session-id` on inference requests, plus `x-session-affinity` and `X-Session-Id` for custom providers. Its built-in provider path also sends `x-opencode-session`. The audit extractor previously accepted only generic body metadata for OpenCode. Read-only inspection of the bundled request builder confirms these fields contain the native session ID; request, parent-session and prompt-cache identities have different scopes and must not replace it. The fix is shared across macOS, Windows and Linux, requires no client extension or account/configuration modification, and must preserve the original request.

The existing all-Agent inventory remains applicable: OpenCode alone gains recognition of its two native private headers; other Agent extractors and native collectors keep their existing contracts. Regressions must check cross-Agent isolation against `AppType::all()`, invalid/duplicate IDs, metadata compatibility, native headers on the managed shared Chat route and the `opencode_` event prefix. Event-list and detail formatting must handle existing raw OpenCode IDs without double-prefixing new records. Missing historical identities are not backfilled. Native retest remains pending. Verification results for this snapshot follow below.

Verification for the final OpenCode follow-up over the uncommitted `1c53f58f` working tree on the same macOS/Rust/Node/pnpm host: `pnpm typecheck` and `cargo check --tests --manifest-path src-tauri/Cargo.toml` passed. The existing unrelated `quota_panel::Manager::expiring` dead-code warning remains. Rust formatting and diff-whitespace checks passed; the two documentation formatting findings were corrected and targeted Prettier checks rerun. Added regressions were compiled but not executed, following the user's request. Native new-record acceptance, Windows/Linux jobs and full CI acceptance remain pending. No build artifact was installed, no client or VaryAI process was restarted, no account/configuration was changed, Codex routing was left untouched, and no commit or push was performed.

The user subsequently confirmed OpenCode native new-record acceptance passed on 2026-11-17, covering the tool warning and session-ID follow-up. This does not establish other-platform or nested code-mode acceptance. OpenClaw was subsequently skipped at the user’s request.

## Hermes session-correlation follow-up (2026-11-17)

Pre-implementation assessment: Hermes custom providers intentionally omit session identity unless the native `session_affinity_header` option is enabled. Installed source `agent/opencode_affinity.py`, `agent/chat_completion_helpers.py` and `hermes_cli/config_providers.py` establish that this option adds a client-declared conversation affinity header on Chat, Responses and Anthropic requests without a plugin. VaryAI should enable a dedicated header on its two managed provider entries and recognize that header only for Hermes. The existing all-Agent matrix remains authoritative; other Agent projections and extractors retain their contracts, with explicit cross-Agent isolation regressions.

This is native conversation affinity, which can survive compression and follow the conversation root. It is not guaranteed to equal the current physical transcript ID; native cron-job scope can group scheduled runs. VaryAI must not compute it from prompt cache keys, request IDs, histories or generated per-request identifiers. Empty native identity stays absent. Managed configuration changes must preserve foreign providers and restore the preceding header option on disconnect. New events should carry `hermes_`; existing raw IDs should display consistently, while missing historical IDs remain missing. This shared configuration/extraction covers macOS, Windows and Linux, with native acceptance recorded separately.

Hermes implementation uses the supported native option on both `varyai` and `varyai-anthropic` entries; it does not add a plugin or patch the installed Hermes source. Recognized native physical-session headers take precedence when supplied; the local affinity header is next, followed by existing supported metadata. Invalid/repeated identities stay absent and private Hermes headers do not identify other Agents. Added regressions cover both managed provider declarations, foreign-provider/header preservation and restoration, all-Agent header isolation, request/cache/token exclusion, shared-route correlation/privacy, and raw/already-prefixed labels in list and details. Rebuild VaryAI, refresh/reconnect Hermes and reopen Hermes once if its running runtime has cached provider configuration; generate a new tool event. Native new-record acceptance remains pending; compile/type/format verification results follow below.

Verification for the final Hermes follow-up over the uncommitted `1c53f58f` working tree, on the same macOS 26.6.2 / arm64, Rust 1.98.1, Node 20.20.2 and pnpm 10.12.3 host: `pnpm typecheck`, `cargo check --tests --manifest-path src-tauri/Cargo.toml`, targeted Prettier checks, `cargo fmt --check --manifest-path src-tauri/Cargo.toml` and `git diff --check` passed. The existing unrelated `quota_panel::Manager::expiring` dead-code warning remains. Installed Hermes checkout source at `3b42157858` and both managed workspace sources expose the native custom-provider affinity option and merge implementation. Tests were compiled but not executed as requested. Native identity/warning acceptance, scheduled/delegated identity scope, Windows/Linux native jobs and full CI acceptance remain unverified. No native application/configuration was changed during inspection, no app was installed or restarted, Codex routing was untouched, and no commit or push was made. Grok Build was user-confirmed passed; TRAE CN is the current native test, while OpenClaw remains skipped.

## TRAE edition parity and native Hook acceptance (2026-11-17)

Pre-implementation review: tool-call continuation normalization, durable ownership discovery, response observation and slow-header handling matched only domestic `trae`, excluding `trae-intl`. Both native editions rewrite Chat tool-call IDs; the international adapter must use the same observed-payload fingerprints while preserving edition isolation, known owners, ambiguous/unknown-call rejection and the original forwarded request. Other Agents retain their existing continuation rules; this is an edition-parity fix on shared Rust code for all supported operating systems, not a relaxation of ownership checks.

Both owned global Hook files exist with the expected RunCommand matcher. The installed native UI separately controls `global_hooks_enabled` and requires native confirmation to enable Hook commands. Merely writing hooks.json does not prove collection; enabled/disabled native Hooks and sandbox access must be distinguished from schema/rule matching. Native global and project Hook decisions remain unchanged. The user was asked to check the TRAE CN global Hook switch while the international continuation fix proceeds. Current evidence does not establish that the switch is off or that warning delivery works.

The user subsequently confirmed Hermes acceptance passed on 2026-11-17. The provided TRAE settings screenshot confirms Configured Hooks is disabled; enabling that native global switch and retesting in the existing sandbox mode is the next native step. This does not establish successful Hook delivery yet.

The continuation repair now includes both edition identities in rewritten-call normalization, persisted ownership discovery, response-payload observation and slow-header waiting. Regressions cover complete observed payloads, changed/unknown calls, authoritative known owners, original-request preservation, persisted ownership across restart and exact target selection for both JSON/SSE transports and both edition credentials. The original forwarded tool calls remain unchanged, and unknown/ambiguous ownership still fails closed. Native global Hook activation was confirmed disabled by the screenshot and the user has now enabled it; warning delivery remains pending native retest.

The user confirmed TRAE CN native warning delivery after enabling Configured Hooks and requested the domestic session label `trae_cn_` instead of `trae_`. Pre-implementation scope: retain the internal Agent ID `trae`, native schema, policy bindings and edition authentication; change only domestic event correlation prefix and historical display formatting. The subsequent international naming request is included below; other Agent prefix contracts remain unchanged. Add native collector and list/detail regressions for raw, old-prefixed and already-correct domestic IDs, preserving stored/filter identity and not filling absent IDs.

The user clarified the prefix contract: TRAE CN uses `trae_cn_`, and TRAE International uses `trae_`. Both native collector persistence and old-record list/detail formatting must follow that mapping without changing internal Agent IDs (`trae` and `trae-intl`), routing scope or policy identity. Domestic legacy audit inspection must use the same new prefix; no database migration or historical identity rewrite is required.

The final prefix implementation normalizes new native tool and audit IDs by edition (`trae_cn_` domestic, `trae_` international), including the domestic legacy audit path. List/detail display accepts raw, previous-prefix and already-correct IDs while preserving the underlying stored ID and internal client category. Added synthetic collector/audit/UI cases cover both editions and idempotent prefixing. TRAE CN warning delivery is user-confirmed passed; both new prefixes and international continuation require retest with the final build.

Final verification for the uncommitted TRAE continuation/prefix changes over `1c53f58f`, on the same macOS 26.6.2 / arm64, Rust 1.98.1, Node 20.20.2 and pnpm 10.12.3 host: `pnpm typecheck`, `cargo check --tests --manifest-path src-tauri/Cargo.toml`, targeted Prettier, `cargo fmt --check --manifest-path src-tauri/Cargo.toml` and `git diff --check` passed. An initial compilation error in the new Observer fixture's struct-update initialization was corrected before the final successful check. The existing unrelated `quota_panel::Manager::expiring` dead-code warning remains. Added regressions compiled but were not executed, following the user's request. TRAE CN native warning delivery is user-confirmed passed; domestic/international prefix changes and the international 409 repair await final-build native retest. Windows/Linux native acceptance and full CI checks remain pending. Native global Hook activation was performed by the user; no application was installed/launched/restarted, no native permission or account configuration was changed by the agent, Codex routing remained untouched, and no commit or push was performed.

## TRAE reconnect latency follow-up (2026-11-17)

Pre-implementation assessment: read-only inspection found the international helper healthy and its outbox delivered, while explicit replacement deletes and recreates every owned model and forces a native list refresh after each addition. For a large catalog this causes prolonged UI waiting despite a live connection. Both editions and supported desktop platforms use the same renderer transaction. Compatible owned models can be overwritten in place without changing wire identity or skipping the user's explicit write intent; incompatible protocols/identities and prior ownership still require the existing replacement path. Failures must restore prior editable fields and ownership without persisting credentials. Other Agent mutation paths remain unchanged. Native latency and all-platform acceptance remain unverified.

Doubao Work restart is also pending: the audit launch adds loopback-only remote-debugging arguments, while generic desktop restart currently uses a plain launch. Both explicit UI actions must launch in audit mode, with restart quitting an existing instance first. The existing macOS-only audit-launch boundary and other-Agent restart arguments must remain explicit in the inventory; this is not permission to install or restart a native app during verification.

TRAE reconnect now overwrites compatible owned rows in place while still writing every requested model's current fields. New rows are created in settled batches of at most four, followed by one shared publication refresh and strict native identity readback. Successful peers of a failed batch are discovered by exact new-row identity and rolled back only after all outstanding creates have settled; existing foreign models are excluded. Incompatible prior ownership/protocols retain the existing replacement path. Prior editable fields and ownership restore after a failed compatible overwrite. Helper revision 19 loads the new renderer instead of continuing with a resident revision-18 helper. Regression cases cover a 58-model overwrite, the four-create concurrency ceiling, batched refresh count, wait-before-rollback, original-row preservation and failed-overwrite restoration. These cases are added but not executed under the user's no-test-execution preference; native performance remains pending.

Doubao's two explicit buttons now delegate to the same consent/takeover/audit-launch command. The audit launcher uses verified desktop lifecycle handling instead of rejecting an already-running client. A running verified instance quits and reopens; a stopped client opens directly. Both use loopback-only, dynamic-port Chromium audit arguments. macOS LaunchServices and the Windows native launch branches share the argument selector, and all other Agent arguments remain unchanged. The existing automatic audit launcher is still macOS-only; Windows lifecycle/launcher acceptance is not claimed. No native application was restarted or installed during implementation.

Final verification for the uncommitted TRAE reconnect/batching and Doubao audit-restart changes over `1c53f58f`, on the same macOS 26.6.2 / arm64, Rust 1.98.1, Node 20.20.2 and pnpm 10.12.3 host: `pnpm typecheck`, `cargo check --tests --manifest-path src-tauri/Cargo.toml`, `node --check` for the four changed TRAE helper/test scripts, targeted Prettier, `cargo fmt --check --manifest-path src-tauri/Cargo.toml` and `git diff --check` passed. The existing unrelated `quota_panel::Manager::expiring` dead-code warning remains. Rust tests were compiled, JavaScript syntax was checked, and no tests were executed under the user's preference. Native concurrency/rollback performance, Doubao restart-to-audit acceptance, Windows/Linux native jobs and full CI acceptance remain pending. Read-only local helper health/list requests confirmed the international bridge was reachable and its outbox delivered; no native configuration or running client was changed during diagnosis. No commit, push, app installation or app restart was performed; Codex routing stayed untouched.

## Provider TLS compatibility and confirmed desktop restart races

Assessment for the provider TLS and pending desktop restart changes on
2026-11-17 covers the full inventory below. Provider discovery/protocol detection
uses the common Reqwest client; routed HTTP requests use its bound client or the
original-header/Hyper transports. Five synthetic TLS regressions cover these
transports, repeated connections, certificate checks and session resumption.
The live provider check establishes one authorized provider's catalog and
inference behavior, not native acceptance for every Agent.

Confirmed restart enters from the Agents row and confirmation dialog. The dialog
closes on confirmation while the row retains progress and localized failure
feedback. Supported macOS bundle and Windows process adapters resample a bounded
pre-quit discovery race, wait for a verified return, and reject unidentified
replacements. Automatic configuration guards are retained. CLI-only sessions and
unsupported native platform adapters gain no process restart action. Existing
macOS-only desktop identities remain explicit; this change does not add Windows
support for them. Synthetic lifecycle tests never inspect or restart installed
applications. Native per-Agent acceptance remains pending on every platform.

| Agent ID           | Provider TLS path and entry                                                              | Confirmed restart adapter and UI                                                     | Verification and remaining native acceptance                       |
| ------------------ | ---------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ | ------------------------------------------------------------------ |
| `claude`           | Shared API routing; provider discovery                                                   | CLI session; no desktop restart action                                               | Shared TLS fixtures; native client not rechecked                   |
| `claude-desktop`   | Shared API routing; provider discovery                                                   | Agents confirmation; macOS and Windows identity adapters; Linux unsupported          | Synthetic lifecycle/TLS; native macOS/Windows pending              |
| `codex`            | Native Responses/managed API routing; provider discovery                                 | Agents confirmation; macOS and Windows package/bundle identity; Linux unsupported    | Synthetic lifecycle/TLS; native pending; keep the user's route off |
| `gemini`           | Shared Gemini/API routing; provider discovery                                            | CLI session; no desktop restart action                                               | Shared TLS fixtures; native client not rechecked                   |
| `pi`               | Shared API routing; provider discovery                                                   | CLI session; no desktop restart action                                               | Shared TLS fixtures; native client not rechecked                   |
| `workbuddy`        | Shared API routing; provider discovery                                                   | Agents confirmation; domestic macOS bundle and Windows image; Linux unsupported      | Synthetic lifecycle/TLS; native macOS/Windows pending              |
| `workbuddy-ai`     | Shared API routing; provider discovery                                                   | Agents confirmation; international macOS bundle and Windows image; Linux unsupported | Synthetic lifecycle/TLS; native macOS/Windows pending              |
| `qoder`            | Shared API routing; provider discovery                                                   | Agents confirmation; Qoder CN macOS bundle and Windows image; Linux unsupported      | Synthetic lifecycle/TLS; native macOS/Windows pending              |
| `kimi`             | Shared API routing; provider discovery                                                   | macOS desktop bundle; CLI session separate; Windows/Linux restart unsupported        | Synthetic macOS orchestration/TLS; native pending                  |
| `qwen`             | Shared API routing; provider discovery                                                   | CLI session; no desktop restart action                                               | Shared TLS fixtures; native client not rechecked                   |
| `opencode`         | Shared API routing; provider discovery                                                   | CLI session; no desktop restart action                                               | Shared TLS fixtures; native client not rechecked                   |
| `grokbuild`        | Shared API routing; provider discovery                                                   | CLI session; no desktop restart action                                               | Shared TLS fixtures; native client not rechecked                   |
| `openclaw`         | Shared API routing; provider discovery                                                   | No native desktop lifecycle adapter                                                  | Shared TLS fixtures; native client not rechecked                   |
| `hermes`           | Shared API routing; provider discovery                                                   | CLI session; no desktop restart action                                               | Shared TLS fixtures; native client not rechecked                   |
| `zcode`            | Shared API routing; provider discovery                                                   | macOS desktop bundle; Windows/Linux restart unsupported                              | Synthetic macOS orchestration/TLS; native pending                  |
| `deepseek-harness` | Shared API routing; provider discovery                                                   | macOS desktop bundle; Windows/Linux restart unsupported                              | Synthetic macOS orchestration/TLS; native pending                  |
| `glm`              | Shared provider discovery and transparent forwarding from an existing route receipt      | No GLM desktop lifecycle adapter                                                     | Source assessment. Native pending                                  |
| `t3code`           | Shared API routing; provider discovery                                                   | No native desktop lifecycle adapter                                                  | Shared TLS fixtures; native client not rechecked                   |
| `trae`             | Existing native integration and shared provider discovery                                | Agents confirmation; domestic macOS bundle and Windows image; Linux unsupported      | Synthetic lifecycle/TLS; native integration not rechecked          |
| `trae-intl`        | Existing native integration and shared provider discovery                                | Agents confirmation; international macOS bundle and Windows image; Linux unsupported | Synthetic lifecycle/TLS; native integration not rechecked          |
| `doubaowork`       | Native audit integration has no editable provider projection; native collector unchanged | Agents confirmation on macOS; Windows/Linux restart unsupported                      | Synthetic macOS orchestration; native integration not rechecked    |

## Routing list refresh and bounded catalog synchronization

The November 23 renderer follow-up applies to the common Routing workspace
used by every Agent listed below. Cached refresh confirms completion, and the
classification deadline can remain empty while editing. Saving and trialing
require a deadline in the existing supported range. The native adapters and
stored deadline format stay on their existing paths on macOS and Windows.

The same observation path rechecks missing native session titles on its
two-second interval for every Agent with a native title reader. It still
requires an exact Agent-scoped session match and excludes titles from history.
The shared group executor applies model-entitlement fallback to requests from
every Agent that can select an explicitly bound WorkBuddy China or WorkBuddy
AI subscription. The regression covers both subscription types, a non-WorkBuddy
provider, pinned continuations, a missing fallback and unrelated refusals.
Native Agent and paid-account acceptance remain pending.

Implementation assessment before the 2026-11-17 change: the Routing page has one
shared entry for all Agents. A local list refresh must use cached catalogs;
explicit model synchronization may fetch catalogs, with bounded concurrency and
a shared network deadline. Publication continues through the existing global
and per-client queues. No native protocol, credential, configuration-consent,
or request forwarding contract changes. The common Rust and React paths apply
to macOS, Windows and Linux; native integration support remains as recorded above.

| Agent ID           | Entry and runtime path                                                   | Protocol/native adapter impact                                           | UI and planned verification                                                  | Native acceptance            |
| ------------------ | ------------------------------------------------------------------------ | ------------------------------------------------------------------------ | ---------------------------------------------------------------------------- | ---------------------------- |
| `claude`           | Shared cached list and explicit catalog sync; existing publication queue | Existing adapter and platform support retained                           | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |
| `claude-desktop`   | Shared cached list and explicit catalog sync; existing publication queue | Existing adapter and platform support retained                           | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |
| `codex`            | Shared cached list and explicit catalog sync; existing publication queue | Existing adapter and platform support retained                           | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |
| `gemini`           | Shared cached list and explicit catalog sync; existing publication queue | Existing adapter and platform support retained                           | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |
| `pi`               | Shared cached list and explicit catalog sync; existing publication queue | Existing adapter and platform support retained                           | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |
| `workbuddy`        | Shared cached list and explicit catalog sync; existing publication queue | Existing adapter and platform support retained                           | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |
| `workbuddy-ai`     | Shared cached list and explicit catalog sync; existing publication queue | Existing adapter and platform support retained                           | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |
| `qoder`            | Shared cached list and explicit catalog sync; existing publication queue | Existing adapter and platform support retained                           | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |
| `opencode`         | Shared cached list and explicit catalog sync; existing publication queue | Existing adapter and platform support retained                           | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |
| `grokbuild`        | Shared cached list and explicit catalog sync; existing publication queue | Existing adapter and platform support retained                           | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |
| `openclaw`         | Shared cached list and explicit catalog sync; existing publication queue | Existing adapter and platform support retained                           | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |
| `hermes`           | Shared cached list and explicit catalog sync; existing publication queue | Existing adapter and platform support retained                           | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |
| `kimi`             | Shared cached list and explicit catalog sync; existing publication queue | Existing adapter and platform support retained                           | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |
| `qwen`             | Shared cached list and explicit catalog sync; existing publication queue | Existing adapter and platform support retained                           | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |
| `zcode`            | Shared cached list and explicit catalog sync; existing publication queue | Existing adapter and platform support retained                           | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |
| `deepseek-harness` | Shared cached list and explicit catalog sync; existing publication queue | Existing adapter and platform support retained                           | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |
| `glm`              | Shared cached list and explicit catalog sync                             | No per-client GLM publication adapter                                    | Shared Routing page controls assessed in source                              | Pending                      |
| `t3code`           | Shared cached list and explicit catalog sync; existing publication queue | Existing adapter and platform support retained                           | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |
| `trae`             | Shared cached list and explicit catalog sync; existing publication queue | Existing adapter and platform support retained                           | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |
| `trae-intl`        | Shared cached list and explicit catalog sync; existing publication queue | Existing adapter and platform support retained                           | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |
| `doubaowork`       | Shared cached list and explicit catalog sync; existing publication queue | No editable model projection; existing native audit integration retained | Shared UI, timeout, cached-fallback and queue progression regressions passed | Not exercised in this change |

Shared synthetic regressions passed on macOS. Full host checks are recorded with the verification results; native per-Agent acceptance and remote Windows/Linux/macOS CI remain pending. This assessment does not claim per-Agent native acceptance.

## TRAE native concurrent-write correction (2026-11-17)

Assessment: both `trae` and `trae-intl` use the same renderer model writer on macOS and Windows. The other 18 Agent writers are unaffected. The revision-19 four-create batching described above is superseded: the running international client reproduced `model_apply_failed` during a user-authorized reconnect operation, with an incomplete native catalog. Helper health was ready at revision 19; this was a write/readback failure rather than an unavailable connection.

The revision-20 writer creates missing models sequentially, retaining compatible in-place updates and one post-creation publication refresh. A regression models native read/modify/write snapshots, where overlapping successful calls can lose rows; failure coverage verifies that subsequent creates stop and only new rows are rolled back. Native storage internals were not independently proven; the snapshot regression covers the observed lost-row behavior without claiming their exact implementation.

Native verification used the corrected renderer against the already-running TRAE International instance through its existing local native connection, without installing a build, restarting an application, changing Codex routing or exposing credentials. The original writer returned `model_apply_failed` in 40.84 seconds. The corrected writer completed in 15.789 seconds with all 58 requested models and `matches=true`, including native credential proofs. This confirms this live write/readback operation, not VaryAI's visible button state or full reconnection acceptance. Computer Use was unavailable; no UI click was claimed. The temporary diagnostic connection closed after completion and no background diagnostic process was retained. Domestic-edition and Windows native acceptance remain pending.

Comparison: Magpie main at [`f9492fd8ed2c6fd3c65f1dab00062771b551d7b5`](https://github.com/yetone/magpie/tree/f9492fd8ed2c6fd3c65f1dab00062771b551d7b5) has no TRAE desktop Agent writer. Its [`trae_checkin.go`](https://github.com/yetone/magpie/blob/f9492fd8ed2c6fd3c65f1dab00062771b551d7b5/internal/provider/trae_checkin.go) documents TRAE CN as a community-plugin provider with no built-in mover. Provider access/check-in does not establish desktop model-list configuration support.

Verification scope: working-tree changes over `7919f897`, macOS arm64; Node syntax checks for the four changed helper/test scripts, targeted JavaScript/architecture-document Prettier, Rust formatting and diff whitespace checks passed. The pre-existing provider-TLS table formatting in this ledger was preserved and still fails whole-file Prettier. Regression tests were updated but not executed under the user's earlier preference. Full build, CI and cross-platform acceptance are not claimed. No commit or push.

## TRAE Hook setup guidance (2026-11-17)

Scope before implementation: the `trae` and `trae-intl` connection details and setup dialog share the same Hook instructions on macOS and Windows; the existing TRAE CN audit notice also displays them. The other 18 Agent entries keep their existing instructions because this native switch is specific to TRAE. Explain the pre-execution observation purpose, the Settings > Hooks > Configured Hooks switch, independent per-edition activation, no requirement to import Claude Hooks, and retesting after activation with an enabled matching risk policy. This is guidance only: it does not toggle native permissions, change execution mode or alter tool decisions. Native UI verification remains pending.

Guidance verification: `pnpm typecheck`, targeted Prettier for both changed React components and all four locale files, JSON parsing and `git diff --check` passed. No tests, application build, installation or native UI interaction was performed for this text-only follow-up. No commit or push.

## Doubao single audit-launch action (2026-11-17)

Pre-implementation coverage: only `doubaowork` uses the dedicated audit launcher; the other 19 Agent restart paths retain their existing controls. Both compact and full layouts must suppress the generic restart control for Doubao, expose one audit-launch action while disconnected, label a known running instance as an audit restart, and show audit-waiting status instead of stale model/configuration language. The shared frontend applies on every platform; the existing macOS-only native audit-launch boundary remains unchanged. An active audit connection must hide the launcher even if a stale restart flag arrives.

Implemented the single-action condition and localized running/stopped labels in all four runtime languages. Added compact/full-layout regressions for pending audit with stale restart flags, audit-launch dispatch, and active audit suppressing both launcher and generic restart even with stale flags. `pnpm typecheck`, targeted component/test/locale Prettier and `git diff --check` passed. Regression execution and native UI acceptance remain pending; no commit, push, build or native restart was performed.

## Doubao native tool-risk acceptance failure (2026-11-17)

The user ran the synthetic `kubectl delete pod vary-test-nonexistent --dry-run=client` command in the actual client and confirmed a native tool result. The current background collector installed successfully after audit-mode launch, but a temporary metadata-only lifecycle observer received zero callbacks during this execution; the risk-event database contained no Doubao records. Missing Kubernetes configuration affects the command result, not whether risk observation should occur.

Read-only runtime inspection confirmed dispatcher mode and an uninitialized legacy tool-context source in the background webview. The installed client separately hosts `entry-moa` in its native JSRuntime utility process. This exposes a missing adapter path, not successful tool-risk acceptance. The native `jsRuntime.enableDebuggingPort` API rejected requests from the existing background origin with `INVALID_ORIGIN`; no origin change, security-policy override or signed tool mutation was attempted, and no new inspector listener was established. A supported native observation interface is still required. Do not relabel model prose or post-execution text as a pre-execution tool call.

The temporary lifecycle diagnostic recorded only tool names and field-presence metadata, had an automatic three-minute cleanup, and was explicitly removed after the user's test. An attempted invocation of the Doubao executable as a JavaScript host unexpectedly launched extra native processes; that diagnostic process tree was stopped, and the user subsequently opened the client in audit mode. Later scripts ran under standalone Node and closed their debugging connections. No tool-risk implementation fix or acceptance is claimed from this investigation. All other Agent coverage remains as recorded above; no commit or push.

## Disconnect and restart presentation

Pre-implementation comparison: Magpie `3ec89c52` puts the reopen note in the
Codex and Claude Code disconnect dialog. A Codex route change is handled by the
desktop app-server worker after turns finish. For desktop Agents with a supported
lifecycle adapter, the disconnected row can offer a confirmed restart alongside
its normal status when the running instance predates restoration.

Both the full Agents page and compact panel use the same row and dialog.
Disconnect and restart continue to use their existing commands. Planned
synthetic coverage checks each row after disconnect, the dialog notes, enabled
restart, recovery, and unsupported or stale status. Native verification is
pending on all platforms.

| Agent              | Entry and adapter                                                         | Runtime and UI after disconnect                                                                                                    |
| ------------------ | ------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| `claude`           | Shared switch or model menu. Claude Code config.                          | Reopen note in confirmation. No process restart action.                                                                            |
| `claude-desktop`   | Shared switch or model menu. Desktop profile.                             | Confirmed status-line restart for a stale instance on macOS and Windows.                                                           |
| `codex`            | Shared switch or model menu. Codex config and desktop app-server monitor. | Reopen note in confirmation. Route changes refresh the idle app-server on macOS and Windows. Failure gives manual reopen guidance. |
| `gemini`           | Shared switch or model menu. Gemini CLI config.                           | Normal disconnected status. No process restart action.                                                                             |
| `grokbuild`        | Shared switch or model menu. Grok Build config.                           | Normal disconnected status. No process restart action.                                                                             |
| `opencode`         | Shared switch or model menu. OpenCode config.                             | Normal disconnected status. No process restart action.                                                                             |
| `openclaw`         | Shared switch or model menu. OpenClaw config.                             | Normal disconnected status. No process restart action.                                                                             |
| `hermes`           | Shared switch or model menu. Hermes profile.                              | Normal disconnected status. No process restart action.                                                                             |
| `pi`               | Shared switch or model menu. Pi config and helper.                        | Normal disconnected status. No process restart action.                                                                             |
| `workbuddy`        | Shared switch or model menu. WorkBuddy CN catalog.                        | Confirmed status-line restart for a stale instance on macOS and Windows.                                                           |
| `workbuddy-ai`     | Shared switch or model menu. International catalog.                       | Confirmed status-line restart on macOS and through Vary's existing verified Windows identity.                                      |
| `qoder`            | Shared switch or model menu. Qoder CN adapter.                            | Confirmed status-line restart on macOS or Windows when native freshness requires it.                                               |
| `doubaowork`       | Shared switch. Official-session audit adapter.                            | Dedicated audit launch action. No generic restart action.                                                                          |
| `trae`             | Shared switch. Domestic native bridge.                                    | Confirmed status-line restart for a stale instance on macOS and Windows. Bridge cleanup status takes precedence.                   |
| `trae-intl`        | Shared switch. International native bridge.                               | Confirmed status-line restart for a stale instance on macOS and Windows. Bridge cleanup status takes precedence.                   |
| `kimi`             | Shared switch or model menu. CLI profile and macOS desktop adapter.       | Confirmed status-line restart for a stale macOS desktop instance.                                                                  |
| `qwen`             | Shared switch or model menu. Qwen Code config.                            | Normal disconnected status. No process restart action.                                                                             |
| `zcode`            | Shared switch or model menu. ZCode config.                                | Confirmed status-line restart for a stale instance on macOS and Windows. Use known Windows install paths for process identity.     |
| `deepseek-harness` | Shared switch or model menu. Harness projection.                          | Confirmed status-line restart for a stale macOS desktop instance.                                                                  |
| `t3code`           | Shared switch or model menu. T3 Code projection.                          | Confirmed status-line restart for a stale instance on macOS and Windows.                                                           |

Linux and WSL have no native restart path in this change. OpenMausBot exists in
Magpie's restart registry and has no Vary Agent entry.

Verification used working-tree changes over `8df4a222` on macOS 15.3.1 arm64
with Rust 1.98.1, Node 24.11.0 and pnpm 10.12.3. Type checking, renderer build,
frontend and Rust formatting, production dependency audit, CI helper suites,
`cargo check`, and Clippy with `-D warnings` passed. The full frontend unit run
passed 4,605 tests across 325 files, including the compact and full Agents
layouts with macOS, Windows and Linux status fixtures. Isolated Rust harnesses
passed 23 Windows lifecycle tests and the Codex idle refresh regression.

The full Rust library and integration runs stopped during compilation with
`ENOSPC`. Native desktop restart and cross-platform CI acceptance remain
pending.

## Doubao current-runtime observation follow-up

Pre-implementation assessment: retain the legacy native lifecycle for older Doubao versions and investigate a passive structured-event feed for the current JSRuntime execution path. Do not bypass the native `INVALID_ORIGIN` decision or infer tool calls from chat prose. Both macOS and Windows collectors must use the same validated adapter where their existing audit connection is available; automatic audit launch remains macOS-only. The other 19 Agent collectors and their recorded acceptance are unaffected. New transport/source/stage claims require actual native schema evidence, bounded parsing, supplied-session correlation and preservation of normal execution.

### Current-runtime implementation

The user repeated the native terminal test while a bounded, metadata-only Network diagnostic was attached. Live completion SSE contained native file-operation cards; read-only inspection of the current rendered card confirmed `block_type=10019`, `file_type=file_content_type=shell`, `operation_type=1`, `scene=1`, and a separate `display_content.operation` exactly matching the synthetic test command. Output remained a different field and was not copied into observations. The actual endpoints were `/chat/completion` and `/chat/completion/action`. Temporary diagnostics detached and exited.

Added a separate bounded CDP Network collector and shell-report parser, retaining the old background hook. Reports use `client_report` / `reported`, a distinct schema, validated field conversion and the actual supplied conversation ID with `doubaowork_`. The collector does not claim a pre-execution warning or block. Ordinary prose, history echoes, unsupported cards, oversized input and invalid session changes are excluded. Split streams, duplicates, replacement/deletion, native-source validation, enabled/disabled queue ingress, sanitized persistence and frontend source/stage labels have regression coverage. Other Agent collectors keep their original behavior and source/stage contracts; no new acceptance is inferred for them. The parser/transport is shared by the macOS and Windows code paths; Windows compilation and native connection/launch acceptance remain pending. No native application was rebuilt, replaced or relaunched for this implementation; Codex routing stayed untouched.

### Commit verification for this follow-up

Checked working-tree changes over `f010e2b3` on macOS arm64, Rust 1.98.1, Node 20.20.2 and pnpm 10.12.3. `pnpm typecheck`, `pnpm build:renderer`, `pnpm test:unit` (322 files, 4,376 tests), `pnpm format:check`, production dependency audit, targeted helper/document formatting and diff whitespace checks passed. TRAE's 72 helper tests passed. The development runner, CI policy, macOS DMG, default-model, Pi session, WorkBuddy authentication, Doubao check-in, Doubao legacy tool hook, Agent rewards, Qoder codec and shared-v23 recovery helper suites also passed. Renderer generation did not build, install or launch the desktop application.

The initial full Rust run found a fixture pinned to TRAE helper revision 19 after the production helper moved to 20. The fixture now reads the bundled revision and retains its assertion that configuration synchronization must not enable auditing. The initial frontend run found an outdated generic Doubao restart-button expectation; the all-Agent recovery test now expects Doubao's dedicated audit launcher, while the other Agents retain generic restart expectations. Full frontend regression passed after that correction. Final `cargo check`, `cargo fmt --check`, `cargo clippy -- -D warnings` and full `cargo test` (all with `--manifest-path src-tauri/Cargo.toml`) passed: 7,904 tests passed and 21 intentionally ignored, including 7,739 library tests passed. The existing test-only unused-method and macOS unwind-table linker warnings remain. Native new-build notifications, Windows/Linux CI and installer acceptance are not inferred from local checks. Earlier no-test notes above describe earlier revisions, not this final verification run.

## WorkBuddy China check-in account labels

The workspace and tray use the same WorkBuddy China card. On macOS and Windows, the current desktop login and browser grants use the same account list. Standalone WorkBuddy CLI sessions have no separate rewards account source.

| Agent ID           | Connection or rewards source                       | WorkBuddy China account picker                   | Verification                                                                |
| ------------------ | -------------------------------------------------- | ------------------------------------------------ | --------------------------------------------------------------------------- |
| `claude`           | Claude Code CLI                                    | Unavailable                                      | Source inspection                                                           |
| `claude-desktop`   | Claude Desktop                                     | Unavailable                                      | Source inspection                                                           |
| `codex`            | Codex desktop and CLI                              | Unavailable                                      | Source inspection                                                           |
| `gemini`           | Gemini CLI                                         | Unavailable                                      | Source inspection                                                           |
| `grokbuild`        | Grok Build CLI                                     | Unavailable                                      | Source inspection                                                           |
| `opencode`         | OpenCode                                           | Unavailable                                      | Source inspection                                                           |
| `openclaw`         | OpenClaw                                           | Unavailable                                      | Source inspection                                                           |
| `hermes`           | Hermes                                             | Unavailable                                      | Source inspection                                                           |
| `pi`               | Pi                                                 | Unavailable                                      | Source inspection                                                           |
| `workbuddy`        | China desktop login and independent browser grants | Six-character account reference for blank labels | Account list and renderer fixtures passed. Native macOS and Windows pending |
| `workbuddy-ai`     | WorkBuddy international                            | Unavailable                                      | Source inspection                                                           |
| `qoder`            | Qoder CN rewards card                              | Separate account picker                          | Source inspection                                                           |
| `doubaowork`       | Doubao Work rewards card                           | Separate account picker                          | Source inspection                                                           |
| `trae`             | TRAE CN rewards card                               | Separate account picker                          | Source inspection                                                           |
| `trae-intl`        | TRAE International                                 | Unavailable                                      | Source inspection                                                           |
| `kimi`             | Kimi Code desktop and CLI                          | Unavailable                                      | Source inspection                                                           |
| `qwen`             | Qwen Code CLI                                      | Unavailable                                      | Source inspection                                                           |
| `zcode`            | ZCode rewards card                                 | Separate account picker                          | Source inspection                                                           |
| `deepseek-harness` | DeepSeek Harness                                   | Unavailable                                      | Source inspection                                                           |
| `glm`              | GLM has no WorkBuddy China reward source           | Unavailable                                      | Source assessment                                                           |
| `t3code`           | T3 Code                                            | Unavailable                                      | Source inspection                                                           |

## November 23 tray and provider regressions

The tray reads persisted Security Events without changing collection, policies,
event identity or gateway framing. It renders DLP and tool events in local time
using the stored Unix milliseconds. The compact Agents tab uses the same
check-in cards and account actions as the workspace and gives each expanded card
the full tray row. The provider editor pages its API chat catalog and allows
scrolling to continue into the surrounding form at the catalog boundary. Only
the editor's presentation changes. Saved selection, discovery, protocol
adapters and Agent catalogs keep their existing contracts on macOS and Windows.
When a saved API provider uses automatic selection and has no saved model rows,
its provider-list count and search use the prepared catalog already read by
the routing editor. This is a read-only fallback before the per-Agent adapters.
The workspace and tray profile dialogs share the capture entry points in the
UI consistency matrix. A capture error belongs to the submitted draft name.
When the name changes, the dialog checks the current value and allows a retry
through the existing per-Agent capture adapter.

| Agent              | Existing event and provider entry point                      | Compact check-in entry point | Native macOS / Windows |
| ------------------ | ------------------------------------------------------------ | ---------------------------- | ---------------------- |
| `claude`           | Claude Code Messages through the gateway                     | Unavailable                  | Pending / pending      |
| `claude-desktop`   | Claude Desktop Messages through the desktop gateway          | Unavailable                  | Pending / pending      |
| `codex`            | CLI and Desktop Responses through the managed gateway        | Unavailable                  | Pending / pending      |
| `gemini`           | Gemini CLI native gateway                                    | Unavailable                  | Pending / pending      |
| `grokbuild`        | Grok Build CLI gateway                                       | Unavailable                  | Pending / pending      |
| `opencode`         | OpenCode native provider and gateway                         | Unavailable                  | Pending / pending      |
| `openclaw`         | OpenClaw provider registry and gateway                       | Unavailable                  | Pending / pending      |
| `hermes`           | Hermes profile and Chat gateway                              | Unavailable                  | Pending / pending      |
| `pi`               | Pi provider and native gateway                               | Unavailable                  | Pending / pending      |
| `workbuddy`        | WorkBuddy China desktop and CLI connection                   | WorkBuddy account card       | Pending / pending      |
| `workbuddy-ai`     | WorkBuddy International connection                           | Unavailable                  | Pending / pending      |
| `qoder`            | Qoder China desktop connection and gateway                   | Qoder rewards card           | Pending / pending      |
| `doubaowork`       | Doubao native audit adapter, outside the API provider editor | Doubao account card          | Pending / pending      |
| `trae`             | TRAE China bridge and native audit collector                 | TRAE rewards card            | Pending / pending      |
| `trae-intl`        | TRAE International bridge and native audit collector         | Unavailable                  | Pending / pending      |
| `kimi`             | Kimi CLI and desktop provider projection                     | Unavailable                  | Pending / pending      |
| `qwen`             | Qwen CLI provider projection                                 | Unavailable                  | Pending / pending      |
| `zcode`            | ZCode desktop provider projection                            | ZCode rewards card           | Pending / pending      |
| `deepseek-harness` | DeepSeek Harness native provider and gateway                 | Unavailable                  | Pending / pending      |
| `t3code`           | Managed T3 Code Responses connection                         | Unavailable                  | Pending / pending      |

Renderer verification exercises event time for all 20 Agent IDs, protection
enabled and disabled, both event types, and all four locales. The compact
check-in fixtures cover the five existing cards. The provider fixture covers
catalogs that exceed a single page, model filtering and selection.

## November 20 bug-list regression coverage

The Agent picker and key binding status use the following paths on macOS and
Windows. Each platform needs a native self-test in addition to fixture tests.

For the November 23 key-status follow-up, each policy-capable row below reads
the same per-Agent status as the Agents page when a key is bound and the
gateway is running. A failed status read is local to that row. TRAE China and
International can have an active managed route while native starting-model
selection is pending. Binding, authentication, and inference admission still
use the existing per-Agent adapters. The external OpenClaw row has no managed
key status. Synthetic coverage includes both TRAE editions, Gemini, Codex, and
the other policy-capable rows. Native acceptance is tracked separately.

TRAE startup selection is applied after the native model catalog and saved
selection are ready. The durable retry handles a window that is still loading.
The Agent page continues to show pending selection until native confirmation.

| Agent              | Entry point and adapter                                                                          | macOS and Windows verification                                                                                                                                                   |
| ------------------ | ------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| TRAE CN            | Agent starting-model picker, native IDE and Agent window adapters                                | macOS readback identified an Auto-only mode interrupting delivery. Saved model delivery to newly opened windows and workspace scopes needs a native retest on macOS and Windows. |
| TRAE International | Agent starting-model picker, separate edition bridge with the same IDE and Agent window adapters | Same native policy and scope handling. Native macOS and Windows acceptance pending.                                                                                              |

The TRAE adapter skips modes with a forced native selection other than Manual
and attempts each applicable label and window independently. A ready window
or workspace scope receives the saved default when it has no acknowledgement
for that model. Acknowledged scopes keep their native selection until another
explicit VaryAI selection or scope change. The bridge writes new-session
defaults without a conversation ID. Other Agents use the entry points listed
below and do not use the TRAE starting-model adapter.

The November 23 gateway publication check covers the same Agent inventory
through its existing native routes. The publication flag controls the external
key-authenticated gateway catalog and inference for Chat, Messages, Responses
and Gemini. The per-Agent adapters and their own key bindings continue to use
the local catalog. Doubao Work's audit integration has no local model route.
The routing page's status filter names the gateway publication state on macOS
and Windows. Loopback gateway tests verify publication changes independently
of native-client acceptance.

Supplier grouping in the VaryAI Agent picker uses the shared catalog for the
applicable Agents in this matrix. Numbered supplier labels follow the same
provider identities as the model labels. The renderer uses those labels for
the provider filter, while selection submits the original model route ID.
Doubao Work uses its native audit path. Per-Agent native picker verification
for this grouping change remains pending on both platforms.

Claude Code gateway discovery sends an authenticated
`GET /connections/claude/v1/models?limit=1000`. This read uses the same
catalog and route aliases as its unparameterized model listing. The loopback
fixture checks query admission and catalog payloads across the shared Agent
connections. Live native picker validation for the updated backend is pending.

| Agent              | Picker entry point and adapter                       | Policy status entry point and runtime                    | Verification |
| ------------------ | ---------------------------------------------------- | -------------------------------------------------------- | ------------ |
| `claude`           | `/model`, Claude Code settings, Messages             | Settings key binding, shared or legacy Messages route    | Pending      |
| `claude-desktop`   | Native Desktop catalog and Messages                  | Settings key binding, Desktop connection or legacy route | Pending      |
| `codex`            | CLI and Desktop model pickers, managed Responses     | Settings key binding, managed or legacy Responses route  | Pending      |
| `gemini`           | `/model`, Gemini settings and native Gemini requests | Settings key binding, shared or legacy Gemini route      | Pending      |
| `grokbuild`        | CLI model profiles and provider-selected protocol    | Settings key binding, shared or legacy route             | Pending      |
| `opencode`         | CLI provider catalog and provider-selected protocol  | Settings key binding, shared connection                  | Pending      |
| `openclaw`         | Native provider and model registry                   | Settings displays external key setup                     | Pending      |
| `hermes`           | CLI provider catalog and Chat                        | Settings key binding, shared connection                  | Pending      |
| `pi`               | CLI model registry and provider-selected protocol    | Settings key binding, shared or native Pi routing        | Pending      |
| `workbuddy`        | China Desktop model registry and Chat                | Settings key binding, shared or native route             | Pending      |
| `workbuddy-ai`     | International Desktop model registry and Chat        | Settings key binding, shared connection                  | Pending      |
| `qoder`            | China Desktop provider and Chat                      | Settings key binding, shared or Qoder gateway            | Pending      |
| `doubaowork`       | Native model picker and separate audit adapter       | Settings key binding, native route readiness             | Pending      |
| `trae`             | China bridge catalog and Chat                        | Settings key binding, China bridge readiness             | Pending      |
| `trae-intl`        | International bridge catalog and Chat                | Settings key binding, international bridge readiness     | Pending      |
| `kimi`             | Native Kimi selection and provider projection        | Settings key binding, shared or native route             | Pending      |
| `qwen`             | CLI model settings and Chat                          | Settings key binding, shared or native route             | Pending      |
| `zcode`            | Desktop model registry and native projection         | Settings key binding, shared or native route             | Pending      |
| `deepseek-harness` | Native model registry and Chat/Responses/Messages    | Settings key binding, shared or native route             | Pending      |
| `t3code`           | Managed Codex instance picker and Responses          | Settings key binding, shared connection                  | Pending      |

## WorkBuddy subscription upstream 400 handling

For every Agent that can target the WorkBuddy China or WorkBuddy AI
subscription upstream, the change is inside the shared native subscription
adapter. Routing entry points, per-Agent protocol adapters and UI state are
unchanged; each Agent inherits the same classification and tool-compatibility
behavior through its existing routing entry point. Upstream error carriers are
classified into fixed codes only and surface in the Agent's client error body;
no application UI state changed.

| Agent              | Entry point and adapter                                        | Runtime behavior inherited                                                                                                                  | Verification                                                                   |
| ------------------ | -------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| `claude`           | Intent/group routing → shared subscription adapter (unchanged) | Bounded `11128`/`11133` classification, tool-name grammar, schema completions, stream name restoration                                      | Shared adapter fixtures; live subscription verification pending                |
| `claude-desktop`   | Same shared adapter (unchanged)                                | Same                                                                                                                                        | Shared adapter fixtures; live subscription verification pending                |
| `codex`            | Same shared adapter (unchanged)                                | Same                                                                                                                                        | Chat-source fixtures cover its wire shape; live verification pending           |
| `gemini`           | Same shared adapter (unchanged)                                | Same                                                                                                                                        | Shared adapter fixtures; live subscription verification pending                |
| `grokbuild`        | Same shared adapter (unchanged)                                | Same                                                                                                                                        | Chat-source fixtures cover its wire shape; live verification pending           |
| `opencode`         | Same shared adapter (unchanged)                                | Same                                                                                                                                        | Chat-source fixtures cover its wire shape; live verification pending           |
| `openclaw`         | Same shared adapter (unchanged)                                | Same                                                                                                                                        | Shared adapter fixtures; live subscription verification pending                |
| `hermes`           | Same shared adapter (unchanged)                                | Same                                                                                                                                        | Chat-source fixtures cover its wire shape; live verification pending           |
| `pi`               | Same shared adapter (unchanged)                                | Same                                                                                                                                        | Shared adapter fixtures; live subscription verification pending                |
| `workbuddy`        | Same shared adapter, China edition (unchanged)                 | Same, plus shared Chat fingerprint, Kimi, tool-result, and content-filter repairs; fixed carriers for 11140, 11153, 11158, 11159, and 14018 | China and international transport fixtures cover both editions; native pending |
| `workbuddy-ai`     | Same shared adapter, international edition (unchanged)         | Same shared Chat repairs, edition-specific User-Agent, growth event, activity reports, and the same fixed numeric carriers                  | China and international transport fixtures cover both editions; native pending |
| `qoder`            | Same shared adapter (unchanged)                                | Same                                                                                                                                        | Chat-source fixtures cover its wire shape; live verification pending           |
| `doubaowork`       | Same shared adapter (unchanged)                                | Same                                                                                                                                        | Shared adapter fixtures; live subscription verification pending                |
| `trae`             | Same shared adapter (unchanged)                                | Same                                                                                                                                        | Chat-source fixtures cover its wire shape; live verification pending           |
| `trae-intl`        | Same shared adapter (unchanged)                                | Same                                                                                                                                        | Chat-source fixtures cover its wire shape; live verification pending           |
| `kimi`             | Same shared adapter (unchanged)                                | Same                                                                                                                                        | Chat-source fixtures cover its wire shape; live verification pending           |
| `qwen`             | Same shared adapter (unchanged)                                | Same                                                                                                                                        | Chat-source fixtures cover its wire shape; live verification pending           |
| `zcode`            | Same shared adapter (unchanged)                                | Same                                                                                                                                        | Shared adapter fixtures; live subscription verification pending                |
| `deepseek-harness` | Same shared adapter (unchanged)                                | Same                                                                                                                                        | Anthropic and Chat source fixtures cover both upstream protocols               |
| `t3code`           | Same shared adapter (unchanged)                                | Same                                                                                                                                        | Shared adapter fixtures; live subscription verification pending                |

The prompt-slicing regression uses the entry point, protocol adapter, and
model selection UI listed for each Agent in the WorkBuddy subscription matrix
above. Both regional Chat upstreams share the affected system and assistant
text processing. The regression checks the outgoing text at the shared
adapter and in loopback transport. China Anthropic Messages uses a separate
preparation path. Doubao Work has no selectable subscription route.
On macOS arm64, Claude Code CLI and the Code tab in Claude Desktop both
received streamed replies through WorkBuddy China after the fix. Native
verification for the other Agents, WorkBuddy AI, and Windows remains pending.

A loopback HTTP fixture sends a named tool through China Chat Completions,
China Anthropic Messages and international Chat Completions. It collects the
stream, renders it as Chat, Messages, Responses and Gemini, and checks the
restored client name and call ID. Other fixtures cover named choices, tool
history, schema conversion and safe error classification. Native acceptance
with each Agent and real subscription on macOS and Windows is pending.

On macOS 26.6.2 arm64 with Rust 1.98.1 and pnpm 10.12.3, the local working
tree over `ff49fdd8` passed all 15 WorkBuddy adapter fixtures, `cargo check`,
Rust formatting, 7,803 library tests (21 ignored), and 165 integration tests. Type checking,
Prettier, the renderer build, all 4,760 renderer tests, the development
helper tests and the production dependency audit passed. Strict Clippy
reported a shared `Template` prefix on the `RoutingTemplate` enum in
concurrent routing changes. Remote platform CI and live Agent checks are pending.

## Full names in the Codex model picker

The change publishes the complete VaryAI model or routing-group label as
Codex picker description metadata after any source and collision suffixes.
The Codex picker owns the row width and displays the description on hover.
Names are presentation metadata. Wire IDs, request adapters, default
selection and historical aliases retain their existing roles.

| Agent ID           | Entry point and adapter                                                     | Picker behavior and verification scope                                                                 |
| ------------------ | --------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| `claude`           | Claude Code / Messages model list                                           | Separate native projection                                                                             |
| `claude-desktop`   | Claude Desktop / Messages model list                                        | Separate native projection                                                                             |
| `codex`            | Desktop and CLI, local and native Responses catalogs, temporary CLI catalog | Full description in published fixtures and the macOS CLI. Desktop tooltip and Windows checks pending   |
| `gemini`           | Gemini CLI / Gemini model registry                                          | Separate native projection                                                                             |
| `grokbuild`        | Grok Build / model profiles                                                 | Separate native projection                                                                             |
| `opencode`         | OpenCode / provider catalog                                                 | Separate native projection                                                                             |
| `openclaw`         | OpenClaw / provider and model registry                                      | Separate native projection                                                                             |
| `hermes`           | Hermes / CLI provider catalog                                               | Separate native projection                                                                             |
| `pi`               | Pi / custom provider registry                                               | Separate native projection                                                                             |
| `workbuddy`        | WorkBuddy China / Desktop registry                                          | Separate native projection                                                                             |
| `workbuddy-ai`     | WorkBuddy AI / Desktop registry                                             | Separate native projection                                                                             |
| `qoder`            | Qoder China / Desktop registry                                              | Separate native projection                                                                             |
| `doubaowork`       | Doubao Work / audit adapter                                                 | Native model picker outside this catalog                                                               |
| `trae`             | TRAE China / bridge catalog                                                 | Separate native projection                                                                             |
| `trae-intl`        | TRAE International / bridge catalog                                         | Separate native projection                                                                             |
| `kimi`             | Kimi Code / provider projection                                             | Separate native projection                                                                             |
| `qwen`             | Qwen Code / CLI model settings                                              | Separate native projection                                                                             |
| `zcode`            | ZCode / Desktop registry                                                    | Separate native projection                                                                             |
| `deepseek-harness` | DeepSeek Harness / native registry                                          | Separate native projection                                                                             |
| `glm`              | GLM settings path without a Codex catalog projection                        | Codex picker descriptions are inapplicable. Native GLM picker unverified                               |
| `t3code`           | T3 Code / independent Codex instance and Responses                          | Full description in the instance catalog and full name in custom model settings. Native checks pending |

On macOS, Codex CLI 0.171.0 ran against a temporary configuration and
synthetic catalog. Its app-server `model/list` returned the complete
`displayName` and `description` for long Chinese and English labels, including
a numbered provider suffix. The native `/model` picker displayed both
distinguishing suffixes in a 160-column terminal. The running desktop app
was left out of the smoke test.

On the working tree based on `d32c8a68`, macOS 26.6.2 arm64 with Rust 1.98.1,
Node 20.20.2 and pnpm 10.12.3 passed Rust formatting, check, strict Clippy
and 7,817 library tests (21 ignored), along with 4,766 renderer tests, the
renderer build, type checking, formatting, helper tests and the production
dependency audit. The full Cargo run first exhausted disk space. During the
retry the local target directory disappeared and 32 subprocess-dependent
tests reported missing executables. Full integration and remote CI acceptance
remain pending.

## Routing group names and intent classifier responses

Codex Desktop, CLI, and authenticated standalone Codex Responses use the
same classifier eligibility check on macOS and Windows. The native browser
context adjustment applies to the Codex Responses paths in the Agent matrix
below. Other adapters keep their existing eligibility checks. The picker and
group configuration contract are shared. The regression checks that only the
current user text reaches the classifier and that the business request still
carries its browser context. The fixture also checks an opaque continuation
stays on its owner without a second classifier call. In a sanitized replay of
the reported Codex turn, the previous extractor returned no user text and the
updated extractor returned only the new question. On macOS arm64 with Rust
1.98.1, 23 targeted tests passed, including the authenticated Responses HTTP
fixture under conversation affinity, unit coverage for routing and privacy
boundaries, and the existing Codex and Harness continuation regressions.
The shared routed DLP and native parity run passed nine tests. Rust check,
strict Clippy, formatting and the renderer build passed. The complete Rust
library run passed 7,897 tests and reproduced two existing GLM adapter and
Agent diagnostics failures. The frontend baseline still reports GLM type
errors and unrelated Agent picker failures. The installed client, real
classifier and Windows runtime were not exercised.

### GLM Agent registration and transparent routing

GLM is excluded from the macOS and Windows Agent management directory,
workspace tabs, visibility settings, and profile creation picker, including
when older settings or connection responses contain its ID. The existing
canonical ID still identifies stored data and transparent routing, accounting,
and DLP. Provider catalogs continue to list any GLM models they offer. The
other Agents in the matrix use the same directory and workspace entry points.
The UI regression exercises an old GLM record and visibility setting.

GLM uses the canonical application ID across the renderer, transparent proxy,
DLP, diagnostics, and usage. Stored provider records remain readable. The
managed connection getter reports a read-only status.
An existing transparent route receipt can forward requests and report its
own status. The repository provides a settings path but no verified native
settings schema. Native configuration changes, managed model publication,
and profile activation are unavailable. The synthetic Chat fixture covers
redaction, preserved request fields, disabled-route refusal and attributed
usage. The existing Responses fixture covers bounded retry and preserved tool
history. Installed-client verification on macOS and Windows is pending.

The follow-up working tree based on `0761e631` passed Rust formatting,
Cargo check, strict Clippy, and `cargo test --locked --no-fail-fast` on macOS
26.6.2 arm64 with Rust 1.98.1. The library run passed 7,901 tests with 21
ignored, and the integration suites passed. This includes the previously
failing transparent Responses and Agent diagnostics regressions. With Node
20.20.2 and pnpm 10.12.3, renderer type checking, formatting, the build, and
all 5,006 tests across 338 files passed. The development helpers and production
dependency audit also passed.

The shared Agent picker consumes canonical IDs and catalog labels. Gemini's
native footer reads the configured model ID, and Grok Build's native default
refers to a profile key. Intent classification is shared across executable
group routes. Classifier output, classification-disabled fallback, and
continuation ownership are checked separately from client display. A shared
renderer regression covers installed Tools rows for all 19 picker-capable
Agents while the executable catalog lacks the saved group.

The routing group editor also uses the Agent inventory below for saved model
order. The shared editor opens legacy ranked groups, updates their default
and fallback IDs, and reapplies catalog ranking when requested. Each
executable adapter consumes those saved IDs through the existing group
route. Doubao Work retains its audit-only path. Renderer fixtures cover the
editor and saved order on the shared macOS and Windows code path. Native
verification remains separate for the adapters listed below.

For each executable entry below, the capability editor and shared planner
use the visible saved member order if older default and fallback IDs differ.
The same planning path runs on macOS and Windows. The fixtures cover editing
and runtime plan selection. Native acceptance remains pending.

For each executable entry below, the shared conversion path on macOS and
Windows can advance an unpinned attempt after a WorkBuddy China or WorkBuddy
AI subscription reports account restriction or exhausted quota. The fixture
covers both subscriptions, a different provider, pinned requests, missing
fallbacks, and other request errors. Native acceptance remains pending.

The expiry template uses the recommendation when creating or explicitly
reordering a draft. The shared editor saves the visible order, and the group
planner reads that order even for older definitions with different fallback
IDs. The shared runtime excludes accounts with confirmed exhausted quota.
This applies to every executable adapter below on macOS and Windows. Doubao
Work stays on its audit path. The renderer regression saves a manual reorder.
Loopback fixtures exercise saved order, exhausted accounts, native wire
preservation and continuations. Native acceptance remains pending.

For every executable Agent listed below, the shared expiry-template creation
and edit dialogs show the provider-reported subscription expiry beside each
model on macOS and Windows. The same editor shows the observed reset dates
for configured quota windows and the nearest observed WorkBuddy credit expiry.
Missing observations show an unknown date.
The detail is read from the shared catalog, separate from the native adapters
and candidate execution. Renderer fixtures verify both editor entry points.

The routing group model count uses the shared workspace table for each
Agent listed below on macOS and Windows. It includes a separately
configured classifier once per supplier and model. The existing Agent
adapters continue to receive the same task member order and classifier
configuration. Renderer fixtures cover the table count.

Verified the count change on the working tree based on `21dceb85`, using
macOS 26.6.2 arm64, Node 20.20.2 and pnpm 10.12.3. TypeScript, Prettier
and the renderer build passed. The full renderer suite passed 4,844 tests,
including the new cases for repeated supplier and model pairs, matched
members and separate suppliers. Installed-client verification is pending.

For each Agent in the matrix below, the Custom routing group's rule editor
uses the same renderer on macOS and Windows. The layout groups the match
conditions, preferred member and ordered fallbacks. The editor continues to
save the same rule fields, which feed the existing native adapter and runtime
listed for each Agent. Doubao Work remains audit-only. Editor verification
covers condition editing, pause rules, disabled rules, keyboard ordering and
saved targets with synthetic fixtures. Native status remains as listed below.

On the working tree based on `21dceb85`, Chromium on macOS 26.6.2 arm64
verified the editor at 544 and 900 px in both themes across Simplified Chinese,
Traditional Chinese, English and Japanese. The fixtures exercise long model
IDs, conditions covering the full Agent inventory, mouse and keyboard rule
ordering, and focus on the intent field after adding a rule. The full renderer
suite passed 4,848 tests with Node 20.20.2 and pnpm 10.12.3 after the concurrent
classifier changes and before the alignment follow-up. Windows WebView2 and
installed-client verification remain pending.

The alignment follow-up reproduced the rules starting at the form's left
edge and the live trial starting in a separate column. At 900 and 544 px,
Chromium verified a common left edge for rules, live trial, offline plan
validation and advanced execution settings, with empty and populated rules.
TypeScript, Prettier, the renderer build and all 136 routing panel tests passed
after the alignment change.

The rules title now uses the same label styling and column as the other
advanced settings. Chromium verified the label's position, font and color,
the adjacent **Add rule** button and the help popover at both widths, for
empty and populated rules. The popover opens by mouse or keyboard and returns
focus to the information button on Escape. All 137 routing panel tests,
TypeScript, Prettier and the renderer build passed after this change.

The Custom rule model picker uses the same renderer as the template picker
for every Agent in the matrix below. It selects existing group member IDs,
including effort variants. Primary, fallback and pause selections still feed
the same saved rule fields and the same native adapters.
Chromium on macOS verified wheel scrolling within a 44-member list at 900 and
544 px, along with search, model replacement and saved fallback order.
The renderer regressions cover retained effort variants and changing the
member selected by a pause rule. On the working tree based on `21dceb85`,
macOS 26.6.2 arm64, Node 20.20.2 and pnpm 10.12.3 passed TypeScript, Prettier,
the renderer build and all 4,849 renderer tests. Windows WebView2 was not
exercised for this change.

The Fastest and intent-rule regressions use the same inventory. Each
executable adapter uses the shared exact-upstream measurements, candidate
pool, continuation ownership and live rule selection. The classifier sees
the latest supported user text through each adapter's canonical request
projection. Codex Responses fixtures also exercise replayed reasoning
summaries. Native acceptance remains pending on both platforms.

The classifier protocol and deadline update applies to each executable Agent
below through the listed adapter and shared runtime. The editor uses the same
provider picker, deadline and trial on macOS and Windows. The classifier's
outbound protocol is independent of the incoming Agent protocol. WorkBuddy
China and international have a dedicated incoming Chat regression for deadline
fallback and easy-rule selection. Doubao Work has no executable intent route.

On macOS 26.6.2 arm64, the working tree based on `21dceb85` passed the
classifier protocol and privacy tests with Rust 1.98.1. Loopback tests used the
WorkBuddy China and international Chat entry points with the same short task
and a classifier that returned after 2,300 ms. A 2,000 ms deadline recorded a
timeout and selected the default model. A 5,000 ms deadline recorded a match
and selected the easy model. Renderer tests covered the same outcomes and
verified that changing a saved deadline survives reopening the editor.

TypeScript, Prettier and the renderer build passed with Node 20.20.2 and
pnpm 10.12.3. The renderer suite passed 4,848 tests. Cargo check, formatting
and Clippy with warnings denied passed. The full Rust suite passed 7,993
tests with 21 ignored. Installed clients and Windows remain pending.

The longer opt-in classifier deadline and Gemini 3 classification effort
apply through the same shared runtime and editor for every executable Agent
below on macOS and Windows. Conversation ownership stays with each adapter's
existing continuation path. Doubao Work has no executable intent route.

The follow-up loopback regression verifies `MINIMAL` on the classifier's
Gemini Native request. In both WorkBuddy editions a synthetic 5,300 ms
classifier response caused a fallback with a 5,000 ms deadline and selected
the easy model with a 10,000 ms deadline. Unknown Gemini models in the
protocol fixture use their upstream thinking default. Renderer fixtures
cover timeout guidance below and at the new 15,000 ms limit.
The updated renderer suite passed 4,849 tests on macOS. Cargo check and
Clippy with warnings denied passed for the follow-up.

New hard/easy drafts use a 10,000 ms classification deadline in the shared
editor for every executable Agent below. The editor regression checks the
default in the draft and the saved configuration. Existing groups keep
their saved deadlines.

The routing tracker follow-up covers the shared group editor, publication
switches and live routing stage for each Agent below on macOS and Windows.
The publisher retains each existing adapter's catalog and request paths.
The native Codex HTTP fixtures check the unavailable-group response,
per-turn priority after a provider returns or the order changes, and
ownership for explicit response continuations. Installed-client acceptance
remains pending for these scenarios.

On the working tree based on `53abd075`, macOS 26.6.2 arm64 with Node
20.20.2, pnpm 10.12.3 and Rust 1.98.1 passed the renderer type check,
formatting, build and 4,849 unit tests. Cargo check, formatting, strict Clippy,
and the Rust library and integration suites passed with 7,994 tests passed
and 21 ignored. The development helper checks and production dependency
audit also passed. Windows and installed-client verification remain pending.

The next routing reports use the same Agent inventory below. The live stage
uses the same trace projection on macOS and Windows. The scheduler shares
cooldown and fallback behavior across Responses, Chat, Messages and Gemini.
Codex Responses has a separate read-only projection check for empty reasoning
items. Chat and Gemini terminal-event fixtures check per-turn routing and
error handling. WorkBuddy and WorkBuddy AI loopback fixtures route a hard
turn and an easy turn to different configured members in the same streaming
conversation. The Codex HTTP fixture checks that the configured summary
member compacts plain history and the original answer member resumes from
the local checkpoint. Other adapters retain their existing request formats.
Installed-client verification remains pending for the new scenarios.

The final macOS run on the working tree based on `53abd075` passed 4,851
renderer tests and 7,995 Rust library and integration tests, with 21 ignored.
An earlier run and an isolated retry failed the existing Pi Gemini tool
observation regression. The regression passed in the final full run.

For the Agent entries in the matrix below, both the editor trial and eligible
live group turns use the same selected classifier transport on macOS and
Windows. Chat classification uses the provider's supported reasoning switch.
An explicit output-limit response has its own fallback reason on each of
the four classifier protocols. Verification for this change uses synthetic
classifier responses and renderer tests. Native Agent acceptance is pending.
The same tests cover compatible Chat providers that return an array of text
parts, including CRLF-fenced JSON and rejection of non-text parts. The editor
trial and live route use the same decoder for every applicable row.
The shared request builder sets the classifier output budget to 4,096 tokens
for every executable row in the matrix. Loopback fixtures cover the budget
field sent by Chat, Responses, Messages, and Gemini. Native acceptance is pending.

For each Agent below on macOS and Windows, refreshing a managed ChatGPT
account catalog invalidates the shared default-model menu. Forgetting a
managed login removes it from saved ChatGPT account pools before the next
menu is used. The provider editor can also move an account to the front of
the shared account order with **Set as preferred**. Provider deletion and
native Codex login are separate operations.
Real-account and installed-client verification for this change is pending.

For every Agent in the following matrix, the hard/easy and custom editors,
saved classifier target, and live classifier dispatch share the same path
on macOS and Windows. WorkBuddy China and WorkBuddy AI are selectable upstream
accounts independently of the calling Agent. Verification covers both regional
catalogs and the native Chat and Messages transports with synthetic fixtures.
Installed-client and real-account acceptance for this change is pending.

The hard/easy rule descriptions use the same routing group editor for every
Agent below on macOS and Windows. The editor renders built-in descriptions
in the selected language and keeps saved rule text available to each existing
classifier path. Renderer verification exercises the four supported locales
with saved rules. On macOS, type checking, formatting, the renderer build,
and all 4,857 renderer tests passed. Installed WebView verification is pending.

For each Agent in the matrix below, macOS and Windows use the same hard/easy
template editor. Pricing affects automatic suggestions. The editor always
shows the compaction, hard task, easy task, and classifier controls, including
for saved groups with missing rules. Choosing a rule target writes the existing
rule schema through the shared save path. Each listed native adapter consumes
the saved group through its existing runtime path where routing applies.
Verification uses renderer fixtures for creation, editing, and saving.
Installed WebView verification is pending.

Protocol format is part of the selected upstream transport for each executable
Agent in the following matrix. The shared scheduler on macOS and Windows
applies protocol priority within a provider, model and reasoning-effort run.
The shared editor saves the same order and rules, and the existing routing
stage shows the resulting attempt order. The mixed-protocol loopback
regression exercises each shared connection, the Codex menu and native
Responses entry points, and all four API formats. It checks both member
order and selection of a matching endpoint within a member. Doubao Work has
audit-only integration. GLM retains a legacy app ID without a managed
model-routing entry. On the working tree based on `1b00444f`, the loopback
regression and the four-protocol probe and endpoint fixtures passed on macOS
26.6.2 arm64 with Rust 1.98.1. Cargo formatting, check, strict Clippy and
`cargo test --no-fail-fast` passed with 7,924 library and 167 integration
tests passed and 21 library tests ignored. Renderer type checking, formatting,
build and 5,005 unit tests passed with Node 20.20.2 and pnpm 10.12.3.
The development and CI helper suites and `pnpm audit --prod` passed.
Installed-client and Windows verification for this change are pending.

| Agent ID           | Entry point and native adapter                                        | Verification scope                                                                                                                        |
| ------------------ | --------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| `claude`           | Claude Code CLI, Messages catalog and shared runtime                  | Shared classifier tests. Native pending                                                                                                   |
| `claude-desktop`   | Claude Desktop, Messages catalog and shared runtime                   | Shared classifier tests. Native pending                                                                                                   |
| `codex`            | Codex desktop and CLI, Responses catalogs and shared runtime          | Shared classifier tests and native HTTP fixtures for availability and per-turn priority. Installed clients pending                        |
| `gemini`           | Gemini CLI, dotenv, JSON model definitions, Gemini URL routing        | Alias migration and gateway fixtures passed. macOS CLI footer and synthetic inference passed. Native picker rendering and Windows pending |
| `grokbuild`        | Grok Build CLI, TOML profiles, shared Agent status and picker         | Profile adoption, status and refresh passed with fixtures. Installed client pending                                                       |
| `opencode`         | OpenCode, provider model registry and shared runtime                  | Shared classifier tests. Native pending                                                                                                   |
| `openclaw`         | OpenClaw, provider model registry and shared runtime                  | Shared classifier tests. Native pending                                                                                                   |
| `hermes`           | Hermes, provider model registry and shared runtime                    | Shared classifier tests. Native pending                                                                                                   |
| `pi`               | Pi, custom provider registry and shared runtime                       | Shared classifier tests. Native pending                                                                                                   |
| `workbuddy`        | WorkBuddy China desktop, native model list and shared runtime         | Shared classifier tests and Chat deadline regression passed with loopback fixtures. Native pending                                        |
| `workbuddy-ai`     | WorkBuddy international desktop, native model list and shared runtime | Shared classifier tests and Chat deadline regression passed with loopback fixtures. Native pending                                        |
| `qoder`            | Qoder China desktop, provider registry and shared runtime             | Shared classifier tests. Native pending                                                                                                   |
| `doubaowork`       | Doubao Work desktop, audit-only integration                           | No executable model picker or intent route in this integration                                                                            |
| `trae`             | TRAE China desktop, Chat bridge and shared runtime                    | Shared classifier tests. Native pending                                                                                                   |
| `trae-intl`        | TRAE International desktop, Chat bridge and shared runtime            | Shared classifier tests. Native pending                                                                                                   |
| `kimi`             | Kimi Code CLI, provider model registry and shared runtime             | Shared classifier tests. Native pending                                                                                                   |
| `qwen`             | Qwen Code CLI, JSONC model registry and shared runtime                | Shared classifier tests. Native pending                                                                                                   |
| `zcode`            | ZCode desktop, native model registry and shared runtime               | Shared classifier tests. Native pending                                                                                                   |
| `deepseek-harness` | DeepSeek Harness, CLI model and credentials registry                  | Shared classifier tests. Native pending                                                                                                   |
| `glm`              | Shared group editor includes GLM in the Agent-condition selector      | Shared editor and rule configuration apply. Native GLM classifier routing is pending                                                      |
| `t3code`           | T3 Code desktop, independent Codex backend and shared runtime         | Shared classifier tests. Native pending                                                                                                   |

The projection and classifier paths are shared on macOS and Windows.
Gemini CLI 0.67.0 on macOS displayed and sent the ASCII alias for a Chinese
group using temporary configuration and a loopback upstream. The generated
model definitions retain the original label. Passing a literal Chinese
model ID directly breaks this CLI version's HTTP User-Agent construction.
The exact reported Codex upstream rejection, Fastest selection and GLM
classification request were unavailable in the local routing history.
The GLM recording shows Codex set to High reasoning and includes a short
follow-up in an existing conversation. The recording does not expose the
classifier result or continuation decision.

The Gemini model-label follow-up applies to the Gemini row above on macOS and
Windows. It uses managed dotenv and model definitions, the existing alias map
and the Gemini URL ingress. Other Agent entries above keep their existing
model projection and protocol paths. Regression coverage includes qualified
Unicode names, duplicate names, previous aliases, key policy checks, and
restoration of existing environment fields. Native macOS
and Windows acceptance of the VaryAI integration remains pending.

Verification on the working tree over `d32c8a68`, macOS 26.6.2 arm64,
Rust 1.98.1, Node 20.20.2 and pnpm 10.12.3. The renderer build, TypeScript,
Prettier, all 4,771 renderer tests, 137 CI helper tests and the production
pnpm audit passed. Cargo formatting, check, strict Clippy, 7,821 library tests
and 165 integration tests passed. The Rust suite reported 21 ignored library
tests. Remote CI and native Windows acceptance are pending.

Before committing, the branch fast-forwarded to `6c2c0e9f`. The base tree
and the pending patch were identical across the fast-forward. The remaining
development checks, `pnpm test:agent-rewards` and
`python3 -B scripts/tests/recover-shared-v23.test.py`, passed with 13 and 5
tests respectively.

The ranked editor follow-up was verified on the working tree based on
`868cf24b` on macOS 26.6.2 arm64 with Rust 1.98.1, Node 20.20.2 and
pnpm 10.12.3. The legacy capability fixture reopens the saved group, moves
a member that is missing from the current catalog, checks the default and
fallback IDs sent on save, and reopens the edited order. The recommendation
fixture restores the same priority after a manual swap between tied models.
TypeScript, Prettier, the renderer build and all 4,785 renderer tests passed.
The Cargo library tests filtered by `intent` passed 588 tests with two
ignored. The recorded Fastest and custom-rule requests still need live
reproduction. Native Windows verification remains pending.

The next routing follow-up compared the Fastest report with the saved
group shown in its recording. The standalone Gemini measurement and the
selected Gemini member used different upstreams. A synthetic three-member
loopback fixture checks the saved order before measurements, distinct
upstreams that share a model ID, and the fifth eligible request rotating
to a member with first-content timing and no output rate. The original
single-candidate trace does not show why the other members were absent.

The Codex Responses loopback fixture runs translation and arithmetic in
one named conversation and verifies different rule targets. The classifier
receives only the current user text. A request carrying a known prior
response ID retains the upstream that owns the response. Focused fixtures
also reject encrypted or incomplete reasoning history, and reject actual
or malformed tool fields in classifiers' output.

Verified the updated working tree based on `868cf24b` on macOS 26.6.2
arm64 with Rust 1.98.1. Cargo formatting, check and strict Clippy passed.
The full Cargo test command passed 7,825 library and 165 integration tests
with 21 library tests ignored. The Agent coverage inventory test passed.
The reported upstreams and native Windows clients still need live
verification.

## First-run sign-in and automatic check-in settings

The first-run wizard receives the confirmed account ID and uses each
provider's own model catalog. This shared flow also supports ChatGPT API,
GitHub Copilot, and Antigravity. The daily check-in settings validate the
selected account and persist its preference. The renderer retains the last
reward observation until the next refresh. These paths are shared by macOS
and Windows, with Qoder's native account adapter on macOS and browser
authorization available on both platforms. The entries with only the shared
wizard have no automatic check-in adapter.

The Qoder CN calendar summarizes locally confirmed dates for the selected
native or browser account in the shared main and tray panel. The settings
command for Qoder CN, TRAE CN, and ZCode persists a verified account's
preference independently of an in-flight reward observation. The store merge
preserves preferences changed during a reward request. The coverage rows
below identify the native paths. Installed-client acceptance is pending.

The Qoder CN, TRAE CN, and ZCode cards share the same main and tray mutation
path on macOS and Windows. A completed claim supersedes an in-flight status
refresh. The renderer regression checks the Qoder CN calendar dot as well as
the confirmed claim in the shared cache. Installed-client acceptance is pending.

| Agent ID           | Entry point and adapter                                                                        | Verification scope                                                                       |
| ------------------ | ---------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| `claude`           | Claude Code CLI, Claude subscription                                                           | Claude first-run fixture passed. Installed client pending                                |
| `claude-desktop`   | Claude Desktop, shared first-run wizard                                                        | Shared first-run fixtures passed. Installed client pending                               |
| `codex`            | Codex desktop and CLI, Codex browser and device sign-in                                        | Codex browser, device and first-run fixtures passed. Installed client pending            |
| `gemini`           | Gemini CLI, Gemini CLI subscription                                                            | Gemini CLI first-run fixture passed. Installed client pending                            |
| `grokbuild`        | Grok Build CLI, Grok device sign-in                                                            | Grok device and first-run fixtures passed. Installed client pending                      |
| `opencode`         | OpenCode, shared first-run wizard                                                              | Shared first-run fixtures passed. Installed client pending                               |
| `openclaw`         | OpenClaw, shared first-run wizard                                                              | Shared first-run fixtures passed. Installed client pending                               |
| `hermes`           | Hermes, shared first-run wizard                                                                | Shared first-run fixtures passed. Installed client pending                               |
| `pi`               | Pi, shared first-run wizard                                                                    | Shared first-run fixtures passed. Installed client pending                               |
| `workbuddy`        | WorkBuddy China desktop, WorkBuddy subscription and existing account-scoped preference command | First-run and check-in renderer fixtures passed. Installed client pending                |
| `workbuddy-ai`     | WorkBuddy international desktop, WorkBuddy AI subscription                                     | WorkBuddy AI first-run fixture passed. Installed client pending                          |
| `qoder`            | Qoder China desktop, native macOS and browser reward accounts                                  | Native and browser identity fixtures and renderer tests passed. Installed client pending |
| `doubaowork`       | Doubao Work desktop, native account list and account-scoped preference                         | Check-in renderer and account preference fixtures passed. Installed client pending       |
| `trae`             | TRAE China desktop, native account identity through the rewards bridge                         | Identity IPC fixture and check-in renderer tests passed. Installed client pending        |
| `trae-intl`        | TRAE International desktop, shared first-run wizard                                            | Shared first-run fixtures passed. Installed client pending                               |
| `kimi`             | Kimi Code CLI, shared first-run wizard                                                         | Shared first-run fixtures passed. Installed client pending                               |
| `qwen`             | Qwen Code CLI, shared first-run wizard                                                         | Shared first-run fixtures passed. Installed client pending                               |
| `zcode`            | ZCode desktop, native rewards credentials and account identity                                 | Native identity fixtures and check-in renderer tests passed. Installed client pending    |
| `deepseek-harness` | DeepSeek Harness CLI, shared first-run wizard                                                  | Shared first-run fixtures passed. Installed client pending                               |
| `glm`              | Shared application settings without a GLM reward adapter                                       | Source assessment. Native GLM sign-in and check-in unverified                            |
| `t3code`           | T3 Code desktop, shared first-run wizard                                                       | Shared first-run fixtures passed. Installed client pending                               |

Verified the working tree based on `868cf24b` on macOS 26.6.2 arm64 with
Rust 1.98.1, Node 20.20.2, and pnpm 10.12.3. `pnpm typecheck`,
`pnpm build:renderer`, `pnpm format:check`, and `pnpm test:unit` passed.
The renderer suite passed 4,783 tests. `pnpm test:agent-rewards` and
`pnpm test:trae-bridge` passed 14 and 73 tests respectively. Cargo
formatting, check, strict Clippy, and the full Cargo test command passed
against the `src-tauri` manifest. Cargo reported 7,821 library tests and
165 integration tests passed with 21 library tests ignored. The original
reporter's subscription accounts and the installed Windows clients still
need live verification.

## Codex browser ambient context (`browser_tabs`), Chat tool media, and routing diagnostics

2026-11-21

Codex desktop injects unsolicited `agent.browser_tabs` (`function_call_output`
without `call_id`) notifications alongside `codex_apps_open_page` and
`codex_apps_selected_page_part_<N>_of_<M>`, and browser/screenshot tools return
multimodal `function_call_output` arrays (`input_text` + `input_image`, or
`input_image` / `input_file` alone). Across macOS and Windows,
`is_unsolicited_page_context`, the IR Responses parser, the legacy Codex-to-Chat
and Codex-to-Anthropic converters, routed DLP history classification, and Intent
tool-continuation tracking now recognize `browser_tabs` as user-level context,
while the IR Chat builder extracts `Part::Image` and `Part::File` from
`Part::ToolResult` into a trailing `role: "user"` message after contiguous
`role: "tool"` string replies. Intent conversion/forwarding rejection logs also
emit safe fixed-label diagnostics (`Conversion rejected`, `Upstream rejected
converted call`, and `Upstream rejected forwarded call`) that bypass the log
exporter's `request:` payload redaction regex without logging raw payloads or
secrets. All changes are platform-independent across macOS and Windows.

| Agent ID           | Entry point and adapter                                                                                     | Verification scope                                                                                    |
| ------------------ | ----------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| `claude`           | Claude Code CLI (Anthropic `/v1/messages` ingress; IR Chat tool-result media extraction and Intent logging) | Synthetic IR Anthropic-to-Chat media extraction (`tool_result` + mixed text) passed. Native pending   |
| `claude-desktop`   | Claude Desktop (Anthropic `/v1/messages` ingress; shared IR Chat builder and Intent logging)                | Covered by shared Anthropic IR builder regressions. Installed client pending                          |
| `codex`            | Codex desktop and CLI (`browser_tabs` context, Responses-to-Chat tool media, DLP admission, Intent logging) | Synthetic IR, HTTP proxy edge, legacy Chat/Anthropic, DLP, and Intent fixtures passed. Native pending |
| `gemini`           | Gemini CLI (Gemini ingress; shared Intent conversion/forwarding diagnostics and IR Chat builder)            | Shared Intent and 12-edge IR routing regressions passed. Installed client pending                     |
| `grokbuild`        | Grok Build CLI (Responses ingress/classic handlers, IR builder, and Intent rejection hints)                 | Shared IR Responses edge and Intent rejection hint fixtures passed. Installed client pending          |
| `opencode`         | OpenCode (Chat/Responses/Anthropic IR routing and Intent rejection logging)                                 | Shared IR routing and diagnostics regressions passed. Installed client pending                        |
| `openclaw`         | OpenClaw (Chat/Anthropic IR routing and Intent rejection logging)                                           | Shared IR routing and diagnostics regressions passed. Installed client pending                        |
| `hermes`           | Hermes (Chat/Anthropic/Responses IR routing and Intent rejection logging)                                   | Shared IR routing and diagnostics regressions passed. Installed client pending                        |
| `pi`               | Pi (Responses/Chat/Anthropic IR routing and Intent rejection logging)                                       | Shared IR routing and diagnostics regressions passed. Installed client pending                        |
| `workbuddy`        | WorkBuddy China desktop (shared IR Chat builder, `completed_tool_history`, and Intent rejection logging)    | Shared IR and Intent unit regressions passed. Installed client pending                                |
| `workbuddy-ai`     | WorkBuddy international desktop (shared IR Chat builder, `completed_tool_history`, and Intent logging)      | Shared IR and Intent unit regressions passed. Installed client pending                                |
| `qoder`            | Qoder China desktop (shared Intent routing and diagnostics export redaction)                                | Shared diagnostics and IR regressions passed. Installed client pending                                |
| `doubaowork`       | Doubao Work desktop (shared Intent routing and diagnostics export redaction)                                | Shared diagnostics and IR regressions passed. Installed client pending                                |
| `trae`             | TRAE China desktop (shared Intent routing and diagnostics export redaction)                                 | Shared diagnostics and IR regressions passed. Installed client pending                                |
| `trae-intl`        | TRAE International desktop (shared Intent routing and diagnostics export redaction)                         | Shared diagnostics and IR regressions passed. Installed client pending                                |
| `kimi`             | Kimi Code CLI (shared Chat/Anthropic IR builder and Intent rejection logging)                               | Shared IR and Intent regressions passed. Installed client pending                                     |
| `qwen`             | Qwen Code CLI (shared Chat/Responses IR builder and Intent rejection logging)                               | Shared IR and Intent regressions passed. Installed client pending                                     |
| `zcode`            | ZCode desktop (shared Intent routing and diagnostics export redaction)                                      | Shared diagnostics and IR regressions passed. Installed client pending                                |
| `deepseek-harness` | DeepSeek Harness CLI (shared Chat/Responses IR builder and Intent rejection logging)                        | Shared IR and Intent regressions passed. Installed client pending                                     |
| `glm`              | Shared diagnostics export and canonical GLM Agent identity                                                  | Codex ambient context is inapplicable. Native GLM tool-media and trace verification pending           |
| `t3code`           | T3 Code desktop (shared Intent routing and diagnostics export redaction)                                    | Shared diagnostics and IR regressions passed. Installed client pending                                |

Verified the working tree based on `a8d0e03e` on macOS 15.3.1 (`24D70`)
`arm64` with `rustc 1.98.1 (48a229cea 2026-09-01)`, Node `v24.11.0`, and pnpm
`10.12.3`. `cargo fmt --check --manifest-path src-tauri/Cargo.toml`,
`cargo check --manifest-path src-tauri/Cargo.toml`,
`cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`,
`cargo test --no-fail-fast --manifest-path src-tauri/Cargo.toml` (with
`NO_PROXY=127.0.0.1,localhost` to bypass an inactive host system proxy on
`127.0.0.1:7897`), and `pnpm format:check` all passed. Cargo reported 7,849
library tests passed with 21 ignored and 165 integration tests passed. Live
verification with native Codex desktop, live Chat upstream gateways, and
Windows clients remains pending.

## One-way DLP on routed subscription transports

The client entry point selects the inspection protocol. The chosen upstream
determines whether Vary AI can restore the reply. On managed ChatGPT and
specialized subscription routes, the security center describes the placeholder
and the request audit records the effective action as `redact`.

| Agent entry points | Entry point and adapter | Verification |
| --- | --- | --- |
| Codex CLI and desktop | Native Responses routing to managed ChatGPT | Local HTTP, current and historical matches |
| Claude Code, Claude Desktop, Gemini CLI, Grok Build, OpenCode, OpenClaw, Hermes, Pi | Shared Chat, Anthropic, Gemini and Responses adapters | Local HTTP with masked payload capture |
| WorkBuddy China and international, Qoder, TRAE China and international, Kimi, Qwen, ZCode, DeepSeek Harness, T3 Code | Shared Chat, Anthropic, Gemini and Responses adapters | Local HTTP with masked payload capture |
| Doubao Work, GLM, Oh My Pi | Audit-only capture, catalog identity and history import, respectively | Inventory review. These entry points are outside intent model dispatch. |

Synthetic macOS tests covered Codex Responses converted to WorkBuddy DeepSeek
Chat, WorkBuddy gzip and native Anthropic bodies, and the final encoder after
a WorkBuddy retry moves instructions into a user message. Separate regressions
covered explicit blocks, signed content, restoration dependencies and audit
deduplication. Installed-client sessions on macOS and Windows and live
subscription-provider verification are pending.

Verified the DLP changes against `736b6da2` in an isolated source copy on
macOS 26.6.2 arm64 with Rust 1.98.1, Node 20.20.2 and pnpm 10.12.3. Rust
compilation, Clippy with warnings denied, 8,290 library tests and 167 integration
tests passed (36 library tests ignored). Renderer build, type checking, formatting
and all 5,120 frontend tests passed. The live shared working tree also passed
`cargo check` and the six focused backend regressions.

## Conversation-only DLP scope and password-assignment regex (macOS and Windows)

Request-side DLP scanning, redaction, tokenization, and final-payload validation
inspect conversational `user` and `assistant` text only (plus Responses
`prompt` and `reasoning` summary/content) by default across Chat, Anthropic,
Gemini, and Responses protocols. System/developer instructions
(`system`, `developer`, `instructions`, `systemInstruction` /
`system_instruction`), tool-call arguments (`tool_calls`, `tool_use`,
`functionCall`, `function_call`, `custom_tool_call`), and tool results
(`tool`, `tool_result`, `functionResponse`, `function_call_output`,
`custom_tool_call_output`) are excluded from request DLP inspection while
retaining structural history-pairing checks.

The `catalog:password-assignment` built-in rule excludes `>` as the first
character of a matched secret (`[^\s>,\[\]"'}][^\s,\[\]"'}]*`) so `=>`
assignments (for example `Password => "[REDACTED]"`) do not backtrack to `=`
and fail final validation with `400 dlp_redaction_failed`.

| Agent IDs                                                                                                                                                                                                                          | Entry point and adapter                                                    | Verification scope                                                                |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| `claude` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |
| `claude-desktop` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |
| `codex` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |
| `gemini` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |
| `grokbuild` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |
| `opencode` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |
| `openclaw` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |
| `hermes` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |
| `pi` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |
| `workbuddy` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |
| `workbuddy-ai` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |
| `qoder` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |
| `doubaowork` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |
| `trae` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |
| `trae-intl` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |
| `kimi` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |
| `qwen` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |
| `zcode` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |
| `deepseek-harness` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |
| `t3code` | Shared Chat, Anthropic, Gemini, and Responses DLP adapters and `extractor` | Shared macOS synthetic HTTP and adapter regressions; native macOS/Windows pending |

## Shared intent selection after a tool round

The stream accounting follow-up applies to every executable Agent below on
macOS and Windows. Each wire adapter feeds its actual usage frames through the
shared route observation and asynchronous usage queue. The live graph and the
usage dashboard retain the same request identity and observed model. The
regression covers a client closing after terminal usage, closing with partial
usage, and closing before any usage. Native acceptance remains pending.

The interrupted-answer follow-up applies to every executable Agent in the
matrix below through the same shared gate on macOS and Windows. The four
protocol adapters supply their canonical history, and the existing routing
graph displays the choice. The follow-up fixtures cover a new user query
after a complete tool result and an interrupted answer. Native acceptance
and the synthetic regressions remain pending manual verification.

All Agents that execute a per-turn intent group use the shared turn classifier
on macOS and Windows. Chat Completions, Messages, Responses and Gemini Native
project their supported request fields into the shared planner. After a
verified closed tool round, the classifier receives the new user text. Live
tool results retain their observed owner. The model picker identifies the
group and the routing graph shows the selected upstream.

| Agent ID           | Entry point and adapter                                                | Runtime and UI                                                                                                                         | Verification                                                                     |
| ------------------ | ---------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| `workbuddy`        | WorkBuddy China desktop and CLI, managed Chat                          | Classify the next user turn after a closed tool round, keep active tool rounds pinned, show the resulting choice in the existing graph | Authenticated Chat with synthetic tool history, native macOS and Windows pending |
| `workbuddy-ai`     | WorkBuddy international desktop, separate managed Chat connection      | Same planner and graph, with separate conversation scope                                                                               | Authenticated Chat with synthetic tool history, native macOS and Windows pending |
| `claude`           | Claude Code, Messages                                                  | Shared planner and routing graph                                                                                                       | Shared regression and native acceptance pending                                  |
| `claude-desktop`   | Claude Desktop, native Messages                                        | Shared planner and routing graph                                                                                                       | Shared regression and native acceptance pending                                  |
| `codex`            | CLI and desktop, Responses                                             | Responses replay, shared planner and routing graph                                                                                     | Shared regression and native acceptance pending                                  |
| `gemini`           | Gemini CLI, Gemini Native                                              | Shared planner and routing graph                                                                                                       | Shared regression and native acceptance pending                                  |
| `grokbuild`        | Grok Build CLI, Responses                                              | Shared planner and routing graph                                                                                                       | Shared regression and native acceptance pending                                  |
| `opencode`         | OpenCode CLI and desktop, shared model catalog                         | Shared planner and routing graph                                                                                                       | Shared regression and native acceptance pending                                  |
| `openclaw`         | OpenClaw, managed Chat                                                 | Shared planner and routing graph                                                                                                       | Shared regression and native acceptance pending                                  |
| `hermes`           | Hermes Agent, managed Chat                                             | Shared planner and routing graph                                                                                                       | Shared regression and native acceptance pending                                  |
| `pi`               | Pi, shared model catalog                                               | Shared planner and routing graph                                                                                                       | Shared regression and native acceptance pending                                  |
| `qoder`            | Qoder desktop, Qoder China provider registry and native transport      | Shared planner and routing graph                                                                                                       | Shared regression and native acceptance pending                                  |
| `doubaowork`       | Doubao Work desktop                                                    | No executable intent route                                                                                                             | Inventory check                                                                  |
| `trae`             | TRAE China desktop, managed Chat and Responses                         | Shared planner and routing graph                                                                                                       | Shared regression and native acceptance pending                                  |
| `trae-intl`        | TRAE international desktop, managed Chat and Responses                 | Shared planner and routing graph                                                                                                       | Shared regression and native acceptance pending                                  |
| `kimi`             | Kimi CLI, managed Chat                                                 | Shared planner and routing graph                                                                                                       | Shared regression and native acceptance pending                                  |
| `qwen`             | Qwen CLI, managed Chat                                                 | Shared planner and routing graph                                                                                                       | Shared regression and native acceptance pending                                  |
| `zcode`            | ZCode desktop, managed Chat                                            | Shared planner and routing graph                                                                                                       | Shared regression and native acceptance pending                                  |
| `deepseek-harness` | DeepSeek Harness desktop and CLI, managed Chat, Messages and Responses | Owned Chat tool history, shared planner and routing graph                                                                              | Shared regression and native acceptance pending                                  |
| `t3code`           | T3 Code desktop, managed Responses                                     | Shared planner and routing graph                                                                                                       | Shared regression and native acceptance pending                                  |
| `glm`              | Historical GLM identifiers                                             | No active Agent connection                                                                                                             | Inventory check                                                                  |

The macOS WorkBuddy China request and conversation records showed a matched
classification, a tool result, and then a user message after the assistant
reply. The new question retained the earlier route. The loopback regression
reproduced the same failure before the code change. It uses synthetic inputs,
compares the forwarded Chat transcript, and checks classification through the
routing trace.

On the working tree based on `24aceae6`, macOS 26.6.2 arm64 with Rust
1.98.1 passed all 14 WorkBuddy history tests on the initial correction.
The final revision adds a third user turn, metadata-only session identity
coverage, and a mismatched tool-result check. Cargo check and strict Clippy
passed on that revision. The final Rust tests were stopped at the user's
request for manual verification. The installed-client results for the final
revision remain pending for both editions and platforms.

The macOS DeepSeek Harness Chat records showed three user turns after a
completed tool round recording `no_user_text` and selecting the default
Grok member. The usage records and selected upstream agreed. The shared
regression now exercises the registered managed Agent entries, the Codex
menu and the Chat Completions, Messages, Responses, and Gemini Native
adapters. It checks hard/easy selection, live tool ownership, repeated
classification in the same conversation and preservation of the Chat
transcript. The updated regressions and installed clients remain unverified
on macOS and Windows at the user's request for manual testing.

The 21:28 macOS Harness session included a paired tool call and result,
followed by an interrupted assistant reply. The next two user requests
received local HTTP 409 before any upstream attempt. The shared follow-up
recognizes the new user boundary once all earlier calls have inline results
and their recorded owners are known. The managed Chat and native protocol
fixtures cover the missing final reply. The parser regression also covers
a repeated question and a missing result. These tests were added for later
verification and were not run.

## Large routing catalogs and Agent row error layout

The shared catalog is prepared before any native projection, and the Agent
directory uses one sortable row for all managed Agents on macOS and Windows.
The catalog regressions exercise the shared list and Codex's native projection.
The browser check exercises an off-to-error transition for each managed row
and checks the handle against the switch and the inline alert.

| Agent ID           | Entry point and native adapter                                         | Runtime and UI coverage                                                    |
| ------------------ | ---------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| `claude`           | Claude Code CLI, Messages                                              | Shared catalog, starting model, sortable row                               |
| `claude-desktop`   | Claude Desktop, native Messages                                        | Shared catalog, large model visibility and order persistence, sortable row |
| `codex`            | Codex CLI and desktop, Responses                                       | Shared catalog, native configuration publication and restore, sortable row |
| `gemini`           | Gemini CLI, Gemini Native                                              | Shared catalog, starting model, sortable row                               |
| `grokbuild`        | Grok Build CLI, Responses                                              | Shared catalog, starting model, sortable row                               |
| `opencode`         | OpenCode CLI and desktop, native provider projection                   | Shared catalog, native picker, sortable row                                |
| `openclaw`         | OpenClaw, managed Chat                                                 | Shared catalog, starting model, sortable row                               |
| `hermes`           | Hermes Agent, managed Chat                                             | Shared catalog, starting model, sortable row                               |
| `pi`               | Pi, native provider projection                                         | Shared catalog, native picker, sortable row                                |
| `workbuddy`        | WorkBuddy China desktop and CLI, managed Chat                          | Shared catalog, authorized starting model, sortable row                    |
| `workbuddy-ai`     | WorkBuddy international desktop, managed Chat                          | Shared catalog, authorized starting model, sortable row                    |
| `qoder`            | Qoder desktop, native provider registry                                | Shared catalog, authorized starting model, sortable row                    |
| `doubaowork`       | Doubao Work desktop, audit-only                                        | Official models, audit toggle, sortable row                                |
| `trae`             | TRAE China desktop, managed Chat and Responses                         | Shared catalog, bridge starting model, sortable row                        |
| `trae-intl`        | TRAE international desktop, managed Chat and Responses                 | Shared catalog, bridge starting model, sortable row                        |
| `kimi`             | Kimi CLI, managed Chat                                                 | Shared catalog, starting model, sortable row                               |
| `qwen`             | Qwen CLI, managed Chat                                                 | Shared catalog, starting model, sortable row                               |
| `zcode`            | ZCode desktop, managed Chat                                            | Shared catalog, unsupported default-model control, sortable row            |
| `deepseek-harness` | DeepSeek Harness desktop and CLI, managed Chat, Messages and Responses | Shared catalog, starting model, sortable row                               |
| `t3code`           | T3 Code desktop, managed Responses                                     | Shared catalog, starting model, sortable row                               |
| `glm`              | Historical GLM identifiers                                             | Inactive connection and excluded from the Agent directory                  |

On macOS 26.6.2 arm64 with Rust 1.98.1, the isolated Codex connection
reproduced `intentRouting.invalid` with 256 visible models and one hidden
compatibility alias. The same fixture connected after the fix. The larger
fixture connected with 302 visible entries and 301 hidden compatibility
aliases, selected its saved group and restored the original configuration.

Headless Chrome 158 and WebKit 27.2 verified all 20 Agent rows at 1200px and
660px, including the generic connection error and the no-models action.
The drag handle stayed to the right of the switch and the alert occupied
the line below.

Local verification used the working tree based on `bc0dd64b` with Node
20.20.2 and pnpm 10.12.3. The 24 routing-menu tests passed, and the final
targeted run passed the two large-catalog regressions and the 302-entry
Claude Desktop visibility round trip. Type checking, the renderer build,
all 5,014 frontend unit tests, formatting, the production dependency audit,
CI helper tests, Cargo check and strict Clippy passed. The full Cargo test
run was stopped at the user's request. Native application acceptance on macOS
and Windows remains pending.

The 21:41 macOS Harness record showed a normal HY reply with provider usage
and a Vary AI trace ending before transport EOF. The trace request ID had
no usage row. Shared stream observation now finalizes received usage on
either EOF or close. The focused regression records the upstream model and
token counts, preserves the terminal status when observed, and covers
partial and unavailable usage. The regression was added for later manual
verification and was not run.

## Model-level gateway key expansion across all Agents and external gateway routes

The first four rows of the filtered November 27 browser view cover overlapping
Expiry and Smart groups, upstream quota failover within the key's scope,
custom group saving, and direct model selection with a group allowlist. The
per-Agent inventory below records normal entry points and verification. All
managed rows use the shared route catalog and group editor on macOS and
Windows. The editor must offer models that pass the saved-group validator.
For a bound Agent, a direct model listed in an allowed group uses the same
permission as the group's routed attempt. The gateway reports a denied direct
model with `403 model_not_allowed` and guidance to choose a permitted model.
How each native client surfaces that response still requires native acceptance.

| Agent              | Entry point for the reported policy or catalog       | Verification                                                                                          |
| ------------------ | ---------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| `claude`           | Claude Code Messages and managed reasoning           | Shared allowlist and gateway regressions. Native pending.                                             |
| `claude-desktop`   | Claude Desktop Messages and native model IDs         | Shared allowlist regressions and Desktop alias fixtures. Native pending.                              |
| `codex`            | CLI and desktop native, menu and temporary Responses | Shared allowlist and Codex request fixtures. Native pending.                                          |
| `gemini`           | Gemini CLI native model URL and managed Responses    | Shared allowlist and Gemini URL fixtures. Native pending.                                             |
| `grokbuild`        | Grok Build native Responses and managed connection   | Shared allowlist and Grok routing fixtures. Native pending.                                           |
| `opencode`         | OpenCode managed Chat and Responses                  | Shared allowlist fixtures. Native pending.                                                            |
| `openclaw`         | OpenClaw managed or external gateway                 | Shared external allowlist fixtures. Native pending.                                                   |
| `hermes`           | Hermes managed Chat, Messages and Responses          | Shared allowlist fixtures. Native pending.                                                            |
| `pi`               | Pi managed and provider-scoped routes                | Shared allowlist and Pi route fixtures. Native pending.                                               |
| `workbuddy`        | WorkBuddy China shared and native Chat               | Shared allowlist and native adapter fixtures. Native pending.                                         |
| `workbuddy-ai`     | WorkBuddy International shared and native Chat       | Separate client adapters with shared allowlist fixtures. Native pending.                              |
| `qoder`            | Qoder China managed and native model path            | Shared allowlist and native adapter fixtures. Native pending.                                         |
| `doubaowork`       | Doubao Work native audit and provider catalog        | Audit-only traffic retains its existing adapter and the shared catalog uses the same save validation. |
| `trae`             | TRAE China managed Chat and Responses                | Shared allowlist fixtures. Native pending.                                                            |
| `trae-intl`        | TRAE International managed Chat and Responses        | Separate client credentials with shared allowlist fixtures. Native pending.                           |
| `kimi`             | Kimi Code managed connection                         | Shared allowlist fixtures. Native pending.                                                            |
| `qwen`             | Qwen Code managed connection                         | Shared allowlist fixtures. Native pending.                                                            |
| `zcode`            | ZCode managed connection                             | Shared allowlist fixtures. Native pending.                                                            |
| `deepseek-harness` | DeepSeek Harness CLI/desktop managed connection      | Shared allowlist and direct model fixtures. Native pending.                                           |
| `glm`              | Historical route identity with no managed connection | Source assessment.                                                                                    |
| `t3code`           | T3 Code managed Responses                            | Shared allowlist fixtures. Native pending.                                                            |

Gateway keys treat individual `(provider_id, model_id)` pairs as the atomic
permission unit across local bound Agents, Codex menu/native/temporary
sessions, side requests, and external `/gateway` endpoints on macOS and Windows.
Selecting a published routing group (such as an Expiry group) authorizes all of
its available member models and permits calling any other published group (such
as a Smart hard/easy group) that shares at least one member model, while
filtering initial attempts, fallbacks, and classifiers strictly to authorized
members. Unpublished groups remain rejected with `404 routing_model_unavailable`
on `/gateway`, and disjoint groups fail closed with `403 model_not_allowed`
alongside rejection logs containing the Agent, code and selection category.
An upstream HTTP 402 advances to the next authorized group member when the
request permits a retry. An exhausted gateway-key budget returns
`402 gateway_budget_exhausted` before an upstream attempt. Temporary Codex
drafts receive permissions from explicit models and the published catalog.
The picker regression builds and validates a three-member group from a
provider containing both real models and imported route aliases.

| Entry / Agent                                                                                                                                                                                                                | Path & adapter                                                                                                                  | Policy behavior verified                                                                                                                                                                              | Verification                                                                                                                                                                                                                       |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| External `/gateway`                                                                                                                                                                                                          | `/gateway/v1/models`, `/gateway/v1beta/models`, `/gateway/v1/{messages,responses,chat/completions}`, `/gateway/v1beta/models/*` | Expands group/member allowlists, enforces `GroupMemberPolicy` per target/classifier, keeps unpublished groups as 404                                                                                  | Loopback regression (`agent_bound_model_allowlist_supports_groups_and_direct_members`, `gateway_key_expiry_group_permits_overlapping_smart_group_across_all_ingresses`)                                                            |
| `codex`                                                                                                                                                                                                                      | `/intent/v1/responses(/compact)`, `/backend-api/codex/responses(/compact)`, temporary session token                             | Refreshes stale menu/native projection before policy check, resolves side requests (`side_session_alias`), enforces member allowlists on temporary sessions                                           | Loopback regressions (`codex_enforce_agent_refreshes_stale_menu_before_policy_check`, `gateway_key_side_requests_authorize_active_session_group`, `gateway_key_expiry_group_permits_overlapping_smart_group_across_all_ingresses`) |
| Managed Agents (`claude`, `claude-desktop`, `gemini`, `grokbuild`, `opencode`, `openclaw`, `hermes`, `pi`, `workbuddy`, `workbuddy-ai`, `qoder`, `trae`, `trae-intl`, `kimi`, `qwen`, `zcode`, `deepseek-harness`, `t3code`) | `/connections/{app}/...`, `/agents/{app}/...`, `/upstream/{app}/...`, Qoder official adapter                                    | Expands member permissions across overlapping groups, resolves side requests to active session group, reroutes portable pinned continuations when permitted while failing opaque continuations closed | Loopback regressions (`agent_bound_model_allowlist_supports_groups_and_direct_members`, `gateway_key_side_requests_authorize_active_session_group`, `gateway_key_portable_pinned_continuation_reroutes_while_opaque_fails_closed`) |

The November 27 working tree over `02109704` was checked on macOS 26.6.2
arm64 with Rust 1.98.1, Node 20.20.2 and pnpm 10.12.3. The Rust gateway
filter passed 81 tests with three native tests ignored. The Agent-bound
upstream 402 and routing-picker save regressions also passed independently.
The full `cargo test --no-fail-fast` run passed 8,130 tests with 21 ignored
across the library and integration targets.
`cargo check`, strict Clippy, Rust and renderer formatting, `git diff --check`,
renderer type checking and build, 5,039 renderer unit tests, the development
helper suites in the verification contract, and the production dependency audit
passed. The Rust test build used package-level debug information disabled and
incremental compilation disabled for `varyai` after exhausting disk space.
Installed-client acceptance on macOS and Windows and remote CI are pending.

## Dynamic system proxy switching and dead loopback fallback

2026-11-27

Shared upstream forwarding (`proxy::system_proxy`, `proxy::http_client`,
`proxy::intent`, `proxy::intent::native_gateway`, and `proxy::forwarder`)
resolves explicit Vary AI global proxies, process environment variables, and OS
system proxy configurations dynamically with non-blocking stale-while-revalidate
short-TTL caching (15s active / 2s inactive), `socks5h://` remote DNS for OS
SOCKS5 proxies, dead loopback system-proxy fallback to direct connection,
proxy-fingerprint-keyed client pool invalidation, and one-shot `connect_failed`
proxy-refresh retries on non-DLP `reqwest` and `hyper_client` paths.

| Agent ID           | Entry point and adapter                                                                          | Verification scope                                                                                |
| ------------------ | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------- |
| `claude`           | Shared `http_client`, `forwarder`, and Intent `Session::resolve_client()`                        | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |
| `claude-desktop`   | Shared `http_client`, `forwarder`, and Intent `Session::resolve_client()`                        | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |
| `codex`            | Shared `http_client`, `forwarder`, `intent::Session::resolve_client()`, and `native_gateway`     | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |
| `gemini`           | Shared `http_client`, `forwarder`, and Intent `Session::resolve_client()`                        | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |
| `grokbuild`        | Shared `http_client`, `forwarder`, and Intent `Session::resolve_client()`                        | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |
| `opencode`         | Shared `http_client`, `forwarder`, and Intent `Session::resolve_client()`                        | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |
| `openclaw`         | Shared `http_client`, `forwarder`, and Intent `Session::resolve_client()`                        | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |
| `hermes`           | Shared `http_client`, `forwarder`, and Intent `Session::resolve_client()`                        | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |
| `pi`               | Shared `http_client`, `forwarder`, and Intent `Session::resolve_client()`                        | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |
| `workbuddy`        | Shared `http_client`, `forwarder`, `native_subscription`, and Intent `Session::resolve_client()` | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |
| `workbuddy-ai`     | Shared `http_client`, `forwarder`, `native_subscription`, and Intent `Session::resolve_client()` | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |
| `qoder`            | Shared `http_client`, `forwarder`, and Intent `Session::resolve_client()`                        | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |
| `doubaowork`       | Shared `http_client`, `forwarder`, and Intent `Session::resolve_client()`                        | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |
| `trae`             | Shared `http_client`, `forwarder`, and Intent `Session::resolve_client()`                        | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |
| `trae-intl`        | Shared `http_client`, `forwarder`, and Intent `Session::resolve_client()`                        | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |
| `kimi`             | Shared `http_client`, `forwarder`, and Intent `Session::resolve_client()`                        | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |
| `qwen`             | Shared `http_client`, `forwarder`, and Intent `Session::resolve_client()`                        | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |
| `zcode`            | Shared `http_client`, `forwarder`, and Intent `Session::resolve_client()`                        | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |
| `deepseek-harness` | Shared `http_client`, `forwarder`, and Intent `Session::resolve_client()`                        | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |
| `glm`              | Shared `http_client` and `forwarder` (retained historical Agent identity)                        | Shared unit regressions (macOS); native GLM client unsupported                                    |
| `t3code`           | Shared `http_client`, `forwarder`, and Intent `Session::resolve_client()`                        | Shared synthetic proxy-switch and unit regressions (macOS); Windows/Linux and live client pending |

## Installation presence after sign-in-only leftovers (2026-11-30)

Installation discovery is presence-only. It never launches a client, writes a
config, or prompts for a certificate. A sign-in file is not installation
evidence: Codex `auth.json` no longer puts an otherwise absent Agent in the
installed group, while `config.toml` still does. The renderer invalidates
`agent-installations` after every connection mutation, so a Disconnect that
restores or removes Vary's configuration immediately moves the row to the
not-installed group instead of waiting for the 30-second poll. The existing
Codex orphan-configuration path remains the explicit cleanup for a config that
points at Vary's gateway without a recovery receipt.

Entry points are `get_agent_installations`, the Tools / Agent installed and
not-installed directory, Rescan installations, and the connection switch /
Disconnect dialog. No protocol key, model parameter, header, or response
semantic changes. The matrices below use synthetic fixtures only; no live
credential, private config, or running application was used.

| Agent ID | Presence source | Renderer refresh after a connection mutation | Verification |
| --- | --- | --- | --- |
| `claude` | CLI executable; `settings.json` under `CLAUDE_CONFIG_DIR`, `~/.claude/settings.json`, or `~/.claude.json` | Shared installation-query invalidation | Synthetic config fixture; native pending |
| `claude-desktop` | Desktop app only; no sign-in-only config mapping | Shared installation-query invalidation | UI fixture; native pending |
| `codex` | CLI executable; desktop app; `config.toml` under `CODEX_HOME` or `~/.codex`; `auth.json` excluded | Shared invalidation plus existing orphan-config disconnect | Synthetic sign-in-only, config, and disconnect fixtures; native pending |
| `gemini` | CLI executable; `~/.gemini/settings.json` or `.env` | Shared installation-query invalidation | Synthetic config fixture; native pending |
| `grokbuild` | `grok` CLI executable; `config.toml` under `GROK_HOME` or `~/.grok` | Shared installation-query invalidation | Synthetic config fixture; native pending |
| `opencode` | CLI executable; `opencode.json` / `opencode.jsonc` under `OPENCODE_CONFIG_DIR` or `~/.config/opencode` | Shared installation-query invalidation | Synthetic config fixture; native pending |
| `openclaw` | CLI executable; `~/.openclaw/openclaw.json` | Shared installation-query invalidation | Synthetic config fixture; native pending |
| `hermes` | CLI executable; `config.yaml` under `HERMES_HOME` or `~/.hermes` | Shared installation-query invalidation | Synthetic config fixture; native pending |
| `pi` | CLI executable; `settings.json` under `PI_CODING_AGENT_DIR` or `~/.pi/agent` | Shared installation-query invalidation | Synthetic config fixture; native pending |
| `workbuddy` | Desktop app only; no sign-in-only config mapping | Shared installation-query invalidation | UI fixture; native pending |
| `workbuddy-ai` | Desktop app only; no sign-in-only config mapping | Shared installation-query invalidation | UI fixture; native pending |
| `qoder` | Desktop app only; its config directory is explicitly not presence evidence | Shared installation-query invalidation | Synthetic no-config assertion; native pending |
| `doubaowork` | Desktop app only; no sign-in-only config mapping | Shared installation-query invalidation | UI fixture; native pending |
| `trae` | Desktop app / registered edition; no sign-in-only config mapping | Shared installation-query invalidation | UI fixture; native pending |
| `trae-intl` | Separate international desktop edition; no sign-in-only config mapping | Shared installation-query invalidation | UI fixture; native pending |
| `kimi` | CLI executable; `~/.kimi/config.toml` | Shared installation-query invalidation | Synthetic config fixture; native pending |
| `qwen` | CLI executable; `~/.qwen/settings.json` | Shared installation-query invalidation | Synthetic config fixture; native pending |
| `zcode` | Desktop app only; no sign-in-only config mapping | Shared installation-query invalidation | UI fixture; native pending |
| `deepseek-harness` | Desktop app only; no sign-in-only config mapping | Shared installation-query invalidation | UI fixture; native pending |
| `t3code` | Desktop app only; no sign-in-only config mapping | Shared installation-query invalidation | UI fixture; native pending |
| `glm` | Omitted from the Agent presence inventory by design | Not applicable; excluded from the Tools directory | Source assessment |

Verification was run on Windows on a working tree based on `a69be4c3` with Node
`v22.22.2`, pnpm `10.12.3`, and Rust/Cargo `1.100.0`. `pnpm typecheck`,
`pnpm format:check`, the renderer build in a fresh temporary output directory,
and the full 449-test `AgentConnectionsPage` suite passed. The two new Rust
regressions passed in isolation. `cargo fmt --check`, `cargo check`, and
`cargo clippy -- -D warnings` passed. The first full `cargo test --lib` run
reported one unrelated Pi tool-event test failing; that test passed on an
isolated rerun, and a complete `cargo test --lib` rerun passed with 7,846 tests
and no failures. The full `cargo test` could not compile the untouched `import_export_sync`
integration test because rustc `1.100.0` hit an internal compiler error in
`tests/support.rs`; this is a toolchain defect, not a source failure.
`pnpm test:unit` had 23 pre-existing build-script failures on this host
(macOS signing fixtures and a Windows cross-build PATH assertion); no Agent,
installation, or connection suite failed. A real uninstalled Codex client,
native macOS behavior, and CI cross-platform acceptance remain unverified.

## Side-request session following and speculative session-binding rollback

2026-11-30

Intent routing (`proxy::intent::mod`, `proxy::intent::native`, and `proxy::intent::trace`) aligns Codex background side turns (`thread_title`, `thread_title_reconsideration`, `title_generation`, `title`, `thread_description`, `thread_summary`, `composer_predictions`) and speculative pre-dispatch session bindings with Magpie semantics:

- `Menu::resolve_group` resolves both `vary-provider/{id}` direct-model keys and `vary-auto/{id}` routing-group keys (preferring exact matches), and `execute()` records the caller's direct alias when present so side requests follow direct models as well as routing groups across `/intent/v1/responses`, `/backend-api/codex/responses`, and `/connections/<agent>/*` while enforcing `GroupMemberPolicy`.
- `Native::configured_codex_model` provides a cold-start fallback from Codex `config.toml` when no main turn has run yet, and `Runtime::record_native_session` clears managed side-request redirection when a session moves to an official native model so official passthrough threads are never hijacked.
- `execute()` snapshots prior session bindings and rolls back speculative pre-dispatch `bind_session` writes on definite pre-execution/HTTP rejections (`401`/`403`/non-2xx, `connect_failed`, exhausted failover loops), while preserving pinning on ambiguous mid-flight network or post-header failures.

| Agent ID           | Entry point and adapter                                                                     | Runtime and policy behavior                                                                 | Verification                                                                                                      |
| ------------------ | ------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| `claude`           | `/connections/claude/v1/messages` -> `handle_global` -> `execute`                           | Shared `resolve_group`, `GroupMemberPolicy` check, speculative `bind_session` rollback      | Shared `publication_tests` & `tests` loopback/unit regressions (macOS); native macOS/Windows client pending       |
| `claude-desktop`   | `/connections/claude-desktop/v1/messages` -> `handle_global` -> `execute`                   | Shared `resolve_group`, `GroupMemberPolicy` check, speculative `bind_session` rollback      | Shared `publication_tests` & `tests` loopback/unit regressions (macOS); native macOS/Windows client pending       |
| `codex`            | `/intent/v1/responses`, `/backend-api/codex/responses`, `/connections/codex/*` -> `execute` | Active direct/group side following, cold-start `config.toml` fallback, native clearing, rollback | Loopback `/intent/v1/responses` & `/backend-api/codex/responses` regressions (macOS); native macOS/Windows pending |
| `gemini`           | `/connections/gemini/v1beta/models/*` -> `handle_global` -> `execute`                       | Shared `resolve_group`, `GroupMemberPolicy` check, speculative `bind_session` rollback      | Shared `publication_tests` & `tests` loopback/unit regressions (macOS); native macOS/Windows client pending       |
| `grokbuild`        | `/connections/grokbuild/v1/responses` -> `handle_global` -> `execute`                       | Direct-model side following, `GroupMemberPolicy` non-bypass, speculative rollback           | Loopback `/connections/grokbuild/v1/responses` & policy regressions (macOS); native macOS/Windows client pending  |
| `opencode`         | `/connections/opencode/v1/chat/completions` -> `handle_global` -> `execute`                 | Shared `resolve_group`, `GroupMemberPolicy` check, speculative `bind_session` rollback      | Shared `publication_tests` & `tests` loopback/unit regressions (macOS); native macOS/Windows client pending       |
| `openclaw`         | `/connections/openclaw/v1/chat/completions`, `/gateway/*` -> `handle_global` -> `execute`   | Shared `resolve_group`, `GroupMemberPolicy` check, speculative `bind_session` rollback      | Shared `publication_tests` & `tests` loopback/unit regressions (macOS); native macOS/Windows client pending       |
| `hermes`           | `/connections/hermes/v1/*` -> `handle_global` -> `execute`                                  | Shared `resolve_group`, `GroupMemberPolicy` check, speculative `bind_session` rollback      | Shared `publication_tests` & `tests` loopback/unit regressions (macOS); native macOS/Windows client pending       |
| `pi`               | `/connections/pi/v1/*` -> `handle_global` -> `execute`                                      | Shared `resolve_group`, `GroupMemberPolicy` check, speculative `bind_session` rollback      | Shared `publication_tests` & `tests` loopback/unit regressions (macOS); native macOS/Windows client pending       |
| `workbuddy`        | `/connections/workbuddy/v1/chat/completions` -> `handle_global` -> `execute`                | Shared `resolve_group`, `GroupMemberPolicy` check, speculative `bind_session` rollback      | Shared `publication_tests` & `tests` loopback/unit regressions (macOS); native macOS/Windows client pending       |
| `workbuddy-ai`     | `/connections/workbuddy-ai/v1/chat/completions` -> `handle_global` -> `execute`             | Shared `resolve_group`, `GroupMemberPolicy` check, speculative `bind_session` rollback      | Shared `publication_tests` & `tests` loopback/unit regressions (macOS); native macOS/Windows client pending       |
| `qoder`            | `/connections/qoder/v1/chat/completions` -> `handle_global` -> `execute`                    | Shared `resolve_group`, `GroupMemberPolicy` check, speculative `bind_session` rollback      | Shared `publication_tests` & `tests` loopback/unit regressions (macOS); native macOS/Windows client pending       |
| `doubaowork`       | `/connections/doubaowork/*` (dedicated audit integration)                                   | Outside shared intent-routing group forwarding by design                                    | Inventory check                                                                                                   |
| `trae`             | `/connections/trae/v1/*` -> `handle_global` -> `execute`                                    | Shared `resolve_group`, `GroupMemberPolicy` check, speculative `bind_session` rollback      | Shared `publication_tests` & `tests` loopback/unit regressions (macOS); native macOS/Windows client pending       |
| `trae-intl`        | `/connections/trae-intl/v1/*` -> `handle_global` -> `execute`                               | Shared `resolve_group`, `GroupMemberPolicy` check, speculative `bind_session` rollback      | Shared `publication_tests` & `tests` loopback/unit regressions (macOS); native macOS/Windows client pending       |
| `kimi`             | `/connections/kimi/v1/chat/completions` -> `handle_global` -> `execute`                     | Shared `resolve_group`, `GroupMemberPolicy` check, speculative `bind_session` rollback      | Shared `publication_tests` & `tests` loopback/unit regressions (macOS); native macOS/Windows client pending       |
| `qwen`             | `/connections/qwen/v1/chat/completions` -> `handle_global` -> `execute`                     | Shared `resolve_group`, `GroupMemberPolicy` check, speculative `bind_session` rollback      | Shared `publication_tests` & `tests` loopback/unit regressions (macOS); native macOS/Windows client pending       |
| `zcode`            | `/connections/zcode/v1/chat/completions` -> `handle_global` -> `execute`                    | Shared `resolve_group`, `GroupMemberPolicy` check, speculative `bind_session` rollback      | Shared `publication_tests` & `tests` loopback/unit regressions (macOS); native macOS/Windows client pending       |
| `deepseek-harness` | `/connections/deepseek-harness/v1/*` -> `handle_global` -> `execute`                        | Shared `resolve_group`, `GroupMemberPolicy` check, speculative `bind_session` rollback      | Shared `publication_tests` & `tests` loopback/unit regressions (macOS); native macOS/Windows client pending       |
| `glm`              | Historical GLM identity                                                                     | No active intent-routing ingress                                                            | Inventory check                                                                                                   |
| `t3code`           | `/connections/t3code/v1/responses` -> `handle_global` -> `execute`                          | Shared `resolve_group`, `GroupMemberPolicy` check, speculative `bind_session` rollback      | Shared `publication_tests` & `tests` loopback/unit regressions (macOS); native macOS/Windows client pending       |

## Cache-inclusive token accounting, cross-source dedup, and failed-request logging

2026-11-30

Usage accounting (`proxy::intent::mod`, `proxy::intent::native`, `proxy::pi::mod`, `proxy::pi::usage`, `proxy::usage::logger`), cross-source session deduplication (`services::usage_stats`, `database::mod`), and frontend log presentation (`src/components/usage/RequestLogTable.tsx`, `src/types/usage.ts`) align token semantics, deduplication, and failure visibility:

- `StreamObservation::finish` and classifier usage emission call `normalize_usage_for_storage` so cache-inclusive apps (`codex`, `gemini`, `grokbuild`) store `input_tokens` inclusive of `cache_read_tokens + cache_creation_tokens` matching `INPUT_TOKEN_SEMANTICS_TOTAL (1)`, while fresh-input apps preserve `INPUT_TOKEN_SEMANTICS_FRESH (2)`. Frontend `getFreshInputTokens` subtracts `cacheReadTokens + cacheCreationTokens` for cache-inclusive apps.
- `effective_usage_log_filter` and `has_matching_proxy_usage_log` normalize cache-inclusive `input_tokens` differences across historical fresh-only proxy rows, protocol-converted `cache_creation_tokens` rows, and session-log rows; `Database::repair_intent_cache_inclusive_proxy_logs` runs once on startup (`Database::init`) to repair historical dirty cache-inclusive proxy rows and recalculate costs.
- Failed requests across Intent Routing (`/intent/v1/responses`, `/connections/<agent>/*`, `/backend-api/codex/responses`), Native Codex official passthrough (`native-codex-official`), and Pi legacy gateway (`/pi/v1/*`) emit sanitized failure rows to `proxy_request_logs` (while recovered failovers log only the successful 2xx row, unobserved `Cancelled` client closes remain unlogged, and scoped `/pi/p/*` remains session-accounted).

| Agent ID           | Token semantics & cross-source dedup                                                      | Failure logging entry point & adapter                                                       | Verification                                                                                                      |
| ------------------ | ----------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| `claude`           | `FRESH (2)`; unchanged input, `effective_usage_log_filter` preserves fresh semantics      | `/connections/claude/*` -> `execute` -> `emit_failed_usage_log`                             | `StreamObservation` & `usage_stats` dedup/repair unit regressions (macOS); native macOS/Windows client pending    |
| `claude-desktop`   | `FRESH (2)`; folded into `claude` display semantics                                       | `/connections/claude-desktop/*` -> `execute` -> `emit_failed_usage_log`                     | Shared `execute` & `usage_stats` regressions (macOS); native macOS/Windows client pending                         |
| `codex`            | `TOTAL (1)`; `normalize_usage_for_storage` + `codex_session` dedup + one-time repair      | `/intent/v1/responses`, `/backend-api/codex/responses` (`native-codex-official`), `_routing`| `tests`, `publication_tests`, and `usage_stats` loopback/unit regressions (macOS); native macOS/Windows pending   |
| `gemini`           | `TOTAL (1)`; `normalize_usage_for_storage` + `gemini_session` dedup + one-time repair     | `/connections/gemini/v1beta/models/*` -> `execute` -> `emit_failed_usage_log`               | `StreamObservation` & `usage_stats` regressions (macOS); native macOS/Windows client pending                      |
| `grokbuild`        | `TOTAL (1)`; `normalize_usage_for_storage` + grok session guard + one-time repair         | `/connections/grokbuild/v1/responses` -> `execute` -> `emit_failed_usage_log`               | `StreamObservation` & `publication_tests` `403` failure-row regression (macOS); native macOS/Windows pending      |
| `opencode`         | `FRESH (2)`; `opencode_session` dedup preserved                                           | `/connections/opencode/v1/chat/completions` -> `execute` -> `emit_failed_usage_log`         | Shared `execute` regressions (macOS); native macOS/Windows client pending                                         |
| `openclaw`         | `FRESH (2)`                                                                               | `/connections/openclaw/*`, `/gateway/*` -> `execute` -> `emit_failed_usage_log`             | Shared `execute` regressions (macOS); native macOS/Windows client pending                                         |
| `hermes`           | `FRESH (2)`                                                                               | `/connections/hermes/v1/*` -> `execute` -> `emit_failed_usage_log`                          | Shared `execute` regressions (macOS); native macOS/Windows client pending                                         |
| `pi`               | `FRESH (2)`; `pi_session` accounts scoped `/pi/p/*`                                       | `/connections/pi/v1/*` -> `execute`; `/pi/v1/*` -> `proxy::pi::mod`; `/pi/p/*` skipped      | `proxy::pi::tests` legacy vs scoped failure logging regression (macOS); native macOS/Windows client pending       |
| `workbuddy`        | `FRESH (2)`                                                                               | `/connections/workbuddy/v1/chat/completions` -> `execute` -> `emit_failed_usage_log`        | Shared `execute` regressions (macOS); native macOS/Windows client pending                                         |
| `workbuddy-ai`     | `FRESH (2)`                                                                               | `/connections/workbuddy-ai/v1/chat/completions` -> `execute` -> `emit_failed_usage_log`     | Shared `execute` regressions (macOS); native macOS/Windows client pending                                         |
| `qoder`            | `FRESH (2)`                                                                               | `/connections/qoder/v1/chat/completions` -> `execute` -> `emit_failed_usage_log`            | Shared `execute` regressions (macOS); native macOS/Windows client pending                                         |
| `doubaowork`       | Dedicated audit integration (outside shared Intent/Pi gateway accounting)                 | Dedicated `forwarder` error logging                                                         | `handlers.rs` existing forwarder path; inventory check                                                            |
| `trae`             | `FRESH (2)`                                                                               | `/connections/trae/v1/*` -> `execute` -> `emit_failed_usage_log`                            | Shared `execute` regressions (macOS); native macOS/Windows client pending                                         |
| `trae-intl`        | `FRESH (2)`                                                                               | `/connections/trae-intl/v1/*` -> `execute` -> `emit_failed_usage_log`                       | Shared `execute` regressions (macOS); native macOS/Windows client pending                                         |
| `kimi`             | `FRESH (2)`                                                                               | `/connections/kimi/v1/chat/completions` -> `execute` -> `emit_failed_usage_log`             | Shared `execute` regressions (macOS); native macOS/Windows client pending                                         |
| `qwen`             | `FRESH (2)`                                                                               | `/connections/qwen/v1/chat/completions` -> `execute` -> `emit_failed_usage_log`             | Shared `execute` regressions (macOS); native macOS/Windows client pending                                         |
| `zcode`            | `FRESH (2)`                                                                               | `/connections/zcode/v1/chat/completions` -> `execute` -> `emit_failed_usage_log`            | Shared `execute` regressions (macOS); native macOS/Windows client pending                                         |
| `deepseek-harness` | `FRESH (2)`                                                                               | `/connections/deepseek-harness/v1/*` -> `execute` -> `emit_failed_usage_log`                | `StreamObservation` `deepseek-harness` regression (macOS); native macOS/Windows client pending                    |
| `glm`              | Historical GLM identity                                                                   | No active intent-routing ingress                                                            | Inventory check                                                                                                   |
| `t3code`           | `FRESH (2)`                                                                               | `/connections/t3code/v1/responses` -> `execute` -> `emit_failed_usage_log`                  | Shared `execute` regressions (macOS); native macOS/Windows client pending                                         |

## Codex CLI distribution and repair

Scope: the approved Codex CLI install and repair change. Inventory checked
against `src/config/appConfig.tsx`, `VALID_TOOLS`, and the Agent connection
registry. No provider, gateway, protocol, or desktop lifecycle changes.

| Agent / platform | Entry and native adapter | Runtime and UI | Verification |
| --- | --- | --- | --- |
| Codex CLI, Windows | Tools Install/Repair; PowerShell or existing npm prefix | Verify the same repaired entry | Windows shim fixture and renderer passed on macOS; Windows native pending |
| Codex CLI, macOS | Tools Install/Repair; POSIX installer or existing npm prefix | Same; Homebrew remains Homebrew | POSIX fixtures passed; real npm repair in a temporary prefix passed; standalone and desktop UI-to-CLI native run pending |
| Codex CLI, Linux | POSIX installer and npm | Same as macOS | Renderer and shared POSIX fixtures passed on macOS; Linux native pending |
| Codex CLI, Windows-to-WSL | Configured distro, POSIX via `wsl.exe` | Never repair host npm for WSL | Bash repair fixture and renderer passed on macOS; Windows-to-WSL2 runtime pending |
| Codex Desktop / ChatGPT | Existing desktop lifecycle | Unchanged | Inventory review |
| Claude Code | Existing CLI lifecycle | Unchanged | Inventory review |
| Claude Desktop | Existing desktop lifecycle | Unchanged | Inventory review |
| Gemini CLI | Existing CLI lifecycle | Unchanged | Inventory review |
| Grok Build | Existing CLI lifecycle | Unchanged | Inventory review |
| OpenCode | Existing CLI lifecycle | Unchanged | Inventory review |
| OpenClaw | Existing CLI lifecycle | Unchanged | Inventory review |
| Hermes | Existing CLI lifecycle | Unchanged | Inventory review |
| Pi | Existing CLI lifecycle | Unchanged | Inventory review |
| WorkBuddy China | Existing desktop lifecycle | Unchanged | Inventory review |
| WorkBuddy AI International | Existing desktop lifecycle | Unchanged | Inventory review |
| Qoder CN | Existing desktop lifecycle | Unchanged | Inventory review |
| Doubao Work | Existing desktop lifecycle | Unchanged | Inventory review |
| TRAE China | Existing desktop lifecycle | Unchanged | Inventory review |
| TRAE International | Existing desktop lifecycle | Unchanged | Inventory review |
| Kimi Code CLI / Desktop | Existing discovery and desktop lifecycle | Unchanged | Inventory review |
| Qwen Code | Existing CLI lifecycle | Unchanged | Inventory review |
| ZCode | Existing desktop lifecycle | Unchanged | Inventory review |
| DeepSeek Harness CLI / Desktop | Existing discovery and connection | Unchanged | Inventory review |
| GLM | Legacy records only | No lifecycle controls | Inventory review |
| T3 Code | Existing desktop lifecycle | Unchanged | Inventory review |

Local verification used the working tree over `41f38c83` (including unrelated
local changes) on macOS 15.3.1 arm64 with Node 24.11.0, npm 11.6.1, pnpm
10.12.3, and Rust 1.98.1. `pnpm typecheck`, `pnpm format:check`,
`pnpm build:renderer`, `pnpm test:unit` (5,068 tests), the CI helper suites and
`pnpm audit --prod` passed. Cargo formatting, check, strict Clippy, and the
library suite (8,033 passed, 21 ignored) and full `cargo test --no-fail-fast`
passed with CI debug settings. The
first library attempt ran out of disk space; a retry after clearing disposable
build output passed. The native npm check removed the platform package from a
temporary Codex 0.172.0 prefix, reproduced the startup error, and verified that
an optional-dependency reinstall restored the original launcher without changing
its version. This was not a native test of the Vary AI UI or official installer.
Windows, Linux, and Windows-to-WSL2 CI acceptance is pending; no revision was
committed or pushed for this change.

## Agent installation detection for ZCode, Kimi, Qoder, and Qwen

2026-11-30

Scope: `desktop_apps` (macOS `ids`), `desktop_apps::windows` (`layouts`, `registration_matches`, `%LOCALAPPDATA%` fallback, NSIS/Electron-builder GUID `InstallLocation` fallback), `commands::misc::agent_versions` (`AGENTS`), and `commands::misc` (`agent_desktop_bundles`, `agent_cli_tool`, `build_tool_search_paths`, `qwen_extra_search_paths`, `cli_config_installed_with_env`) aligned with Magpie presence semantics across Windows and macOS while preserving empty-directory, sign-in-only, JetBrains-plugin-only, consumer-app, and international-edition exclusions.

| Agent ID | Entry point and adapter | Desktop, CLI, and config presence behavior | Verification |
| --- | --- | --- | --- |
| `claude` | CLI executable + `$CLAUDE_CONFIG_DIR/settings.json`, `~/.claude/settings.json`, `~/.claude.json` | Unchanged existing CLI and config detection | `agent_installation_tests` (`all_installable_cli_agents`, `every_mapped_cli_config`) on macOS; native Windows pending |
| `claude-desktop` | Desktop bundle / Squirrel / Store package / Uninstall registry | Unchanged existing desktop detection; not substituted with CLI | `desktop_apps::windows::tests` on macOS; native Windows pending |
| `codex` | Desktop bundle / Store / Uninstall + CLI executable + `$CODEX_HOME/config.toml` | Unchanged existing desktop, CLI, and config detection | `desktop_apps::windows::tests`, `agent_installation_tests` on macOS; native Windows pending |
| `gemini` | CLI executable + `~/.gemini/settings.json`, `~/.gemini/.env` | Unchanged existing CLI and config detection | `agent_installation_tests` on macOS; native Windows pending |
| `grokbuild` | `grok` CLI executable + `$GROK_HOME/config.toml`, `~/.grok/config.toml` | Unchanged existing `grok` mapping and config detection | `agent_installation_tests` on macOS; native Windows pending |
| `opencode` | CLI executable + `$OPENCODE_CONFIG_DIR` / `~/.config/opencode/opencode.json(c)` | Unchanged existing CLI and config detection | `agent_installation_tests` on macOS; native Windows pending |
| `openclaw` | CLI executable + `~/.openclaw/openclaw.json` | Unchanged existing CLI and config detection | `agent_installation_tests` on macOS; native Windows pending |
| `hermes` | CLI executable (including Python User `bin`/`Scripts`) + `$HERMES_HOME/config.yaml` | Unchanged existing CLI and config detection | `agent_installation_tests` on macOS; native Windows pending |
| `pi` | CLI executable + `$PI_CODING_AGENT_DIR/settings.json`, `~/.pi/agent/settings.json` | Unchanged existing CLI and config detection | `agent_installation_tests` on macOS; native Windows pending |
| `workbuddy` | China Desktop bundle / Uninstall / `%LOCALAPPDATA%` + CLI launcher | Unchanged CN-only registration matching and edition isolation | `desktop_apps::windows::tests`, `agent_installation_tests` on macOS; native Windows pending |
| `workbuddy-ai` | International Desktop bundle / Uninstall / `%LOCALAPPDATA%` / installer key | Unchanged International-only matching and `WorkBuddyAI.exe` checks | `desktop_apps::windows::tests` on macOS; native Windows pending |
| `qoder` | China Desktop (`Qoder CN` / `QoderCN` / `Qoder-CN`), `qoderclicn` CLI (`~/.qoder-cn/.bin`, Windows `%LOCALAPPDATA%\qoderclicn`), `$QODERCN_CONFIG_DIR` / `~/.qoder-cn` | Accepts versioned/variant Uninstall `DisplayName`s, `%LOCALAPPDATA%`, and NSIS GUID `Software\f160a86b-5726-553b-9fff-d78743c4373f\InstallLocation` on Windows, maps `qoder` -> `qoderclicn`, points UI download link to `https://qoder.cn/`, and detects Qoder app status files or non-plugin-only `settings.json`; rejects empty `.qoder-cn`, `{"enabledPlugins":...}` only, and international `Qoder` | `desktop_apps::windows::tests`, `agent_installation_tests` on macOS; native Windows client verification pending |
| `doubaowork` | Desktop bundle / Uninstall registry | Unchanged existing desktop detection | `desktop_apps::windows::tests` on macOS; native Windows pending |
| `trae` | China Desktop (`Trae CN`) bundle / Uninstall | Unchanged existing CN desktop detection | `desktop_apps::windows::tests` on macOS; native Windows pending |
| `trae-intl` | International Desktop (`Trae`) bundle / Uninstall | Unchanged existing International desktop detection | `desktop_apps::windows::tests` on macOS; native Windows pending |
| `kimi` | Desktop (`Kimi Code` / `KimiCode` / `Kimi-Code`), CLI (`~/.kimi-code/bin`, Python `bin`/`Scripts`), config TOML | Accepts versioned/variant Windows Uninstall `DisplayName`s and `%LOCALAPPDATA%`, searches Windows/macOS Python script dirs, and checks `$KIMI_CODE_HOME`, `~/.kimi-code`, `$KIMI_SHARE_DIR`, `~/.kimi` `config.toml`; rejects sign-in-only files | `desktop_apps::windows::tests`, `agent_installation_tests` on macOS; native Windows client verification pending |
| `qwen` | Qwen Code Desktop (`Qwen Code Desktop.app` / `com.alibaba.qwen-code`; Windows `qwen-code-desktop.exe` / `Qwen Code Desktop.exe`), CLI (`qwen` + `$QWEN_INSTALL_BIN_DIR`, `$QWEN_INSTALL_ROOT\bin`, Windows `%LOCALAPPDATA%\qwen-code\bin`, `~/.qwen/bin/qwen`, `~/.qwen/bin`), `$QWEN_HOME/settings.json`, `~/.qwen/settings.json` | Adds Qwen Code Desktop detection across macOS and Windows (Uninstall `DisplayName` prefix matching, `%LOCALAPPDATA%`, Electron GUID `Software\821b18a9-7c63-5bb4-9e20-51ba63d5ecc3`), Windows standalone CLI paths, and `$QWEN_HOME/settings.json`; rejects sign-in-only `oauth_creds.json` and unrelated consumer `Qwen` (`Qwen.exe` / `Qwen.app`) | `desktop_apps::tests`, `desktop_apps::windows::tests`, `agent_installation_tests`, `agent_versions::tests` on macOS; native Windows client verification pending |
| `zcode` | Desktop (`ZCode` / `Z-Code`) + `$ZCODE_PERSONAL_PROVIDER_CONFIG_FILE` + `<home_or_dataBaseDir>/.zcode/v2/{provider_config,config}.json` | Accepts versioned/variant Windows Uninstall `DisplayName`s and `%LOCALAPPDATA%`, Windows `$HOME` override when `home == %USERPROFILE%`, and `setting.json` `dataBaseDir` (absolute only); rejects empty `.zcode/v2` and relative paths | `desktop_apps::windows::tests`, `agent_installation_tests` on macOS; native Windows client verification pending |
| `deepseek-harness` | Desktop bundle / Uninstall + fallback installer key | Unchanged existing desktop detection | `desktop_apps::windows::tests` on macOS; native Windows pending |
| `glm` | Historical identity | No active installation indicator | Inventory check |
| `t3code` | Desktop bundle / Uninstall registry | Unchanged existing desktop detection | `desktop_apps::windows::tests` on macOS; native Windows pending |

## Stopped and first-launch desktop restart discovery parity

The December 7 update-backup regression applies to each macOS desktop launch entry in the matrix below. The launcher must skip updater staging directories even when their bundles are executable, reject incomplete launch candidates and continue to the installed app. Installation and version discovery must also ignore staged copies, including Qwen Code Desktop. CLI detection uses separate executable probes. Windows uses its own executable discovery and has no macOS updater staging directory. The two macOS regression tests reproduced the old selection and passed after the fix across 12 launch identities and 13 installation identities. On macOS 26.6.2 arm64 at 15:22 UTC+8 on December 7, the Tools/Agent audit-launch button opened the installed Doubao Work 2.38.21 while its 2.36.3 backup was still present. Vary AI then reported the official session audit connected. Other desktop clients and native Windows execution were not tested in this run.

2026-12-01

Scope: `services::agent_connections::desktop` (macOS `installed_bundle_in`, 30s `wait_back`, timeout logging), `services::agent_connections::desktop::windows` + `desktop::windows::native` (`process_names`, `installed_images`, `matches_image_with_registered`, `select_installed_image`, `%ProgramFiles(x86)%`, `%LOCALAPPDATA%` fallback, 30s `wait_back`), and `commands::misc::desktop_apps::windows::registered_executables`. Aligns stopped-desktop launch and running-process identity verification with installation detection while preserving edition isolation, symlink rejection, and non-desktop exclusions.

| Agent ID | Entry point and adapter | Stopped / cold-start restart discovery and runtime behavior | Verification |
| --- | --- | --- | --- |
| `claude` | CLI-only (`supports_restart == false`) | Intentionally unsupported for desktop restart (`agentConnections.restartUnsupported`) | `desktop::tests` and `desktop::windows::tests` on macOS |
| `claude-desktop` | Desktop (`Claude.app`, `Claude\Claude.exe`, Squirrel `AnthropicClaude`, Uninstall registry); Store `WindowsApps` | Windows aligns `%ProgramFiles%`, `%ProgramFiles(x86)%`, `%LOCALAPPDATA%\Programs`, Squirrel `AnthropicClaude`, and verified Uninstall paths; macOS scans `/Applications` and `~/Applications` including 1-level subfolders. For a stopped MSIX installation, Launch activates the Claude desktop entry in the registered official package family. Classic installations use the verified executable. | Synthetic cold-launch selection covers both family names, classic fallback and query errors. Windows x64 registration and the main `!Claude` entry were verified locally for 18.35363.0.0. Native launch from the UI and the historical package remain unverified. |
| `codex` | Desktop (`Codex.app`, `Codex\Codex.exe`, Store AUMID `OpenAI.Codex_2p2nqsd0c76g0!App`, Uninstall registry) | Windows preserves Store package activation + classic `%ProgramFiles%`, `%ProgramFiles(x86)%`, `%LOCALAPPDATA%\Programs`, and Uninstall paths; macOS scans top-level and 1-level subfolders | `desktop_apps::windows::tests`, `desktop::windows::tests`, `desktop::tests` on macOS; native Windows/macOS client verification pending |
| `gemini` | CLI-only (`supports_restart == false`) | Intentionally unsupported for desktop restart | `desktop::tests` and `desktop::windows::tests` on macOS |
| `grokbuild` | CLI-only (`supports_restart == false`) | Intentionally unsupported for desktop restart | `desktop::tests` and `desktop::windows::tests` on macOS |
| `opencode` | CLI-only (`supports_restart == false`) | Intentionally unsupported for desktop restart | `desktop::tests` and `desktop::windows::tests` on macOS |
| `openclaw` | CLI-only (`supports_restart == false`) | Intentionally unsupported for desktop restart | `desktop::tests` and `desktop::windows::tests` on macOS |
| `hermes` | CLI-only (`supports_restart == false`) | Intentionally unsupported for desktop restart | `desktop::tests` and `desktop::windows::tests` on macOS |
| `pi` | CLI-only (`supports_restart == false`) | Intentionally unsupported for desktop restart | `desktop::tests` and `desktop::windows::tests` on macOS |
| `workbuddy` | China Desktop (`com.tencent.workbuddy.mac`, `WorkBuddy.exe` + `model_control` launch) | Windows adds `%LOCALAPPDATA%\Programs`, `%LOCALAPPDATA%`, `%ProgramFiles(x86)%`, and verified CN Uninstall registry paths; rejects `WorkBuddyAI.exe` and `WorkBuddy AI` folders; macOS scans top-level and 1-level subfolders | `desktop_apps::windows::tests`, `desktop::windows::tests`, `desktop::tests` on macOS; native Windows/macOS client verification pending |
| `workbuddy-ai` | International Desktop (`com.workbuddy.workbuddy-ai`, `WorkBuddyAI.exe` / `WorkBuddy.exe` + `model_control` launch) | Windows adds `WorkBuddyAI.exe` process/image matching, `%LOCALAPPDATA%\Programs`, `%LOCALAPPDATA%`, `%ProgramFiles(x86)%`, Uninstall registry, and NSIS `Software\C02C88CB-5DAE-4330-AEC1-572CFD048A59\InstallLocation` (`WorkBuddyAI.exe` only); rejects CN `WorkBuddy` paths; macOS scans top-level and 1-level subfolders | `desktop_apps::windows::tests`, `desktop::windows::tests`, `desktop::tests` on macOS; native Windows/macOS client verification pending |
| `qoder` | China Desktop (`com.qodercn.app`, `Qoder CN.exe` / `QoderCN.exe` + `model_control` launch) | Windows adds `QoderCN.exe` and `QoderCN`/`Qoder-CN` folder variants across `%ProgramFiles%`, `%ProgramFiles(x86)%`, `%LOCALAPPDATA%\Programs`, `%LOCALAPPDATA%`, and verified CN Uninstall paths; macOS scans top-level and 1-level subfolders | `desktop_apps::windows::tests`, `desktop::windows::tests`, `desktop::tests` on macOS; native Windows/macOS client verification pending |
| `doubaowork` | Desktop audit launcher (`com.work.pc.doubao` on macOS; Windows unsupported in `desktop/windows.rs`) | macOS `installed_bundle_in` scans top-level and 1-level subfolders; Windows audit launcher remains macOS-only by design | `desktop::tests` and `desktop::windows::tests` on macOS |
| `trae` | China Desktop (`cn.trae.app`, `Trae CN.exe`) | Windows adds `%ProgramFiles(x86)%` and verified CN Uninstall paths alongside `%ProgramFiles%` and `%LOCALAPPDATA%\Programs`; macOS scans top-level and 1-level subfolders | `desktop_apps::windows::tests`, `desktop::windows::tests`, `desktop::tests` on macOS; native Windows/macOS client verification pending |
| `trae-intl` | International Desktop (`com.trae.app`, `Trae.exe`) | Windows adds `%ProgramFiles(x86)%` and verified International Uninstall paths alongside `%ProgramFiles%` and `%LOCALAPPDATA%\Programs`; macOS scans top-level and 1-level subfolders | `desktop_apps::windows::tests`, `desktop::windows::tests`, `desktop::tests` on macOS; native Windows/macOS client verification pending |
| `kimi` | Desktop (`com.kimi.code.desktop`, `Kimi Code.exe` / `KimiCode.exe`) | Windows adds `kimi` desktop support matching `Kimi Code` / `KimiCode` / `Kimi-Code` layouts across `%ProgramFiles%`, `%ProgramFiles(x86)%`, `%LOCALAPPDATA%\Programs`, `%LOCALAPPDATA%`, and verified Uninstall paths; macOS scans top-level and 1-level subfolders | `desktop_apps::windows::tests`, `desktop::windows::tests`, `desktop::tests` on macOS; native Windows/macOS client verification pending |
| `qwen` | CLI-only (`supports_restart == false`) | Intentionally unsupported for desktop restart | `desktop::tests` and `desktop::windows::tests` on macOS |
| `zcode` | Desktop (`dev.zcode.app`, `ZCode.exe` / `Z-Code.exe`) | Windows adds `Z-Code.exe`/`Z-Code` folder variants, `%ProgramFiles(x86)%`, `%LOCALAPPDATA%`, and verified Uninstall paths; macOS scans top-level and 1-level subfolders | `desktop_apps::windows::tests`, `desktop::windows::tests`, `desktop::tests` on macOS; native Windows/macOS client verification pending |
| `deepseek-harness` | Desktop (`com.deepseek.dsh`, `DeepSeek Harness.exe`) | Windows adds `%ProgramFiles(x86)%` and verified Uninstall / Electron-builder `InstallLocation` paths; macOS scans top-level and 1-level subfolders | `desktop_apps::windows::tests`, `desktop::windows::tests`, `desktop::tests` on macOS; native Windows/macOS client verification pending |
| `glm` | Historical identity | No desktop restart support | Inventory check |
| `t3code` | Desktop (`com.t3tools.t3code`, `T3 Code*.exe`) | Windows adds `%ProgramFiles(x86)%` and verified Uninstall paths alongside `%ProgramFiles%` and `%LOCALAPPDATA%\Programs`; macOS scans top-level and 1-level subfolders | `desktop_apps::windows::tests`, `desktop::windows::tests`, `desktop::tests` on macOS; native Windows/macOS client verification pending |

### Model-control desktop launch environment

Of the entries above, only `workbuddy` (China), `workbuddy-ai` (international)
and `qoder` (Qoder CN) use the Node helper for consented desktop launches with
a model plan on Windows and macOS. The helper preserves each verified image
and private pipe. A Windows international startup timeout was observed; native
restart acceptance is pending for all three clients.

Without consent or a plan the existing normal launch path is unchanged. Other
Agents and CLI entry points in the inventory do not use this helper. Process
identity, UI readiness, model readback and protocol traffic are unchanged.

Windows verification for the launcher changes over `33ba431a` (Node 24.22.1,
pnpm 10.12.3): `pnpm test:model-default` passed all 20 tests. A separate
synthetic Windows child using UCRT `getenv_s` detected the previous empty
`ELECTRON_RUN_AS_NODE` value as present, and the omitted value as absent.
No installed client was launched for this verification.

## Desktop Launch-vs-Restart guidance and model-control reliability

2026-12-01

Scope: `AgentConnectionsPage` (`src/components/agents/AgentConnectionsPage.tsx`), `model-default` helpers (`src-tauri/resources/model-default/agent.cjs`, `renderer.cjs`), and runtime localization (`en.json`, `zh.json`, `ja.json`, `zh-TW.json`) for desktop Agents on macOS and Windows.

| Agent ID | Entry point and adapter | Launch-vs-restart and model-control behavior | Verification |
| --- | --- | --- | --- |
| `claude` | CLI (`supports_restart == false`) | No desktop launch/restart action; unaffected | Inventory check |
| `claude-desktop` | `AgentConnectionsPage` (`desktopState` from `desktop.rs` / `desktop/windows.rs`) | When `desktopState === "stopped"` and the desktop action button is rendered, the button, confirmation dialog (`launchConfirmHint`), spinning busy state (`launching`), and failure feedback (`launchFailed`) use Launch wording; running/unknown/unsupported states continue using Restart wording | `AgentConnectionsPage.test.tsx` on macOS; native Windows and live client verification pending |
| `codex` | `AgentConnectionsPage` (`desktopState` from `desktop.rs` / `desktop/windows.rs`) | When `desktopState === "stopped"` and the desktop action button is rendered, uses Launch wording; running/unknown/unsupported states continue using Restart wording (`codexRestartConfirmHint*`) | `AgentConnectionsPage.test.tsx` on macOS; native Windows and live client verification pending |
| `gemini` | CLI (`supports_restart == false`) | No desktop launch/restart action; unaffected | Inventory check |
| `grokbuild` | CLI (`supports_restart == false`) | No desktop launch/restart action; unaffected | Inventory check |
| `opencode` | CLI (`supports_restart == false`) | No desktop launch/restart action; unaffected | Inventory check |
| `openclaw` | CLI (`supports_restart == false`) | No desktop launch/restart action; unaffected | Inventory check |
| `hermes` | CLI (`supports_restart == false`) | No desktop launch/restart action; unaffected | Inventory check |
| `pi` | CLI (`supports_restart == false`) | No desktop launch/restart action; unaffected | Inventory check |
| `workbuddy` | `AgentConnectionsPage` + `model_control` (`agent.cjs` / `renderer.cjs` / `conversations.cjs`) | Shows **Launch** (`agentConnections.launch`, `launchTitle`, `launchModelControlHint`, `modelControlLaunchRequired`, `launching`, `launchFailed`) when `desktopState === "stopped"` and **Restart** when running; transitions through `modelControlApplying` while `model_control` tracks an active helper launch (`applying: true`) without flashing **Restart**; auto-opens the launch or restart confirmation dialog after saving/authorizing a default model while `modelControl.pending` is true and `!applying`; `renderer.cjs` accepts `@`/`#` in model/provider names | `AgentConnectionsPage.test.tsx` (synthetic), `model_control::tests`, `test:model-default` (22 tests) on macOS; native Windows and live WorkBuddy CN retest pending |
| `workbuddy-ai` | `AgentConnectionsPage` + `model_control` (`agent.cjs` / `renderer.cjs` / `conversations.cjs`) | Same stopped-vs-running Launch/Restart guidance, `modelControlApplying` grace-window state, status text, and auto-opening confirmation when `modelControl.pending` is true and `!applying`; `renderer.cjs` accepts `@`/`#` in model/provider names | `AgentConnectionsPage.test.tsx` (synthetic), `model_control::tests`, `test:model-default` (22 tests) on macOS; native Windows and live WorkBuddy AI retest pending |
| `qoder` | `AgentConnectionsPage` + `model_control` (`agent.cjs` / `renderer.cjs`) | Shows **Launch** (`agentConnections.launch`, `launchTitle`, `launchModelControlHint`, `modelControlLaunchRequired`, `launching`, `launchFailed`) when `desktopState === "stopped"` and **Restart** when running; transitions through `modelControlApplying` while `model_control` tracks an active helper launch (`applying: true`) without flashing **Restart**; auto-opens the launch or restart confirmation dialog after saving/authorizing a default model while `modelControl.pending` is true and `!applying`. `agent.cjs` queries `listChatComposerModels` with `"cache"` first and falls back to `"live"` under a 15s timeout; `renderer.cjs` accepts `@`/`#` in names and valid Qoder `byok:` keys up to 517 chars | `AgentConnectionsPage.test.tsx` (synthetic), `model_control::tests`, `test:model-default` (22 tests) on macOS; native Windows and live Qoder CN retest pending |
| `doubaowork` | Audit launcher (`launchDoubao`) | Uses its own `doubaoLaunch` / `doubaoRestart` controls and is unaffected by the `restartButton` flow | `AgentConnectionsPage.test.tsx` on macOS |
| `trae` | `AgentConnectionsPage` (`desktopState` from `desktop.rs` / `desktop/windows.rs`) | When `desktopState === "stopped"` and the desktop action button is rendered, uses Launch wording (`launch`, `launchTitle`, `launchConfirmHint`, `launching`, `launchFailed`); running/unknown/unsupported states continue using Restart wording | `AgentConnectionsPage.test.tsx` (synthetic TRAE stopped/current transitions) on macOS; native Windows and live TRAE CN verification pending |
| `trae-intl` | `AgentConnectionsPage` (`desktopState` from `desktop.rs` / `desktop/windows.rs`) | When `desktopState === "stopped"` and the desktop action button is rendered, uses Launch wording; running/unknown/unsupported states continue using Restart wording | `AgentConnectionsPage.test.tsx` on macOS; native Windows and live TRAE International verification pending |
| `kimi` | `AgentConnectionsPage` (`desktopState` from `desktop.rs` / `desktop/windows.rs`) | When `desktopState === "stopped"` and the desktop action button is rendered, uses Launch wording; running/unknown/unsupported states continue using Restart wording | `AgentConnectionsPage.test.tsx` on macOS; native Windows and live client verification pending |
| `qwen` | CLI (`supports_restart == false`) | No desktop launch/restart action; unaffected | Inventory check |
| `zcode` | `AgentConnectionsPage` (`desktopState` from `desktop.rs` / `desktop/windows.rs`) | When `desktopState === "stopped"` and the desktop action button is rendered, uses Launch wording; running/unknown/unsupported states continue using Restart wording | `AgentConnectionsPage.test.tsx` on macOS; native Windows and live client verification pending |
| `deepseek-harness` | `AgentConnectionsPage` (`desktopState` from `desktop.rs` / `desktop/windows.rs`) | When connected (`enabled`) or recently disconnected in-session, uses Launch wording (`launch`, `launchTitle`, `launchConfirmHint`, `launching`, `launchFailed`) when `desktopState === "stopped"` and Restart wording when running; hides manual Launch/Restart buttons when never connected (`enabled === false` and `desktopState !== "restart_required"`) | `AgentConnectionsPage.test.tsx` (synthetic DeepSeek Harness connected, disconnected, and never-connected states) on macOS; native Windows and live client verification pending |
| `glm` | Historical identity | No desktop launch/restart action; unaffected | Inventory check |
| `t3code` | `AgentConnectionsPage` (`desktopState` from `desktop.rs` / `desktop/windows.rs`) | When `desktopState === "stopped"` and the desktop action button is rendered, uses Launch wording; running/unknown/unsupported states continue using Restart wording | `AgentConnectionsPage.test.tsx` on macOS; native Windows and live client verification pending |

Verification scope: synthetic frontend component tests (`pnpm test:unit`, 338 files / 5115 tests), Node helper tests (`pnpm test:model-default`, 22 tests, plus CI helper tests), typecheck, renderer build, formatting, `cargo fmt --check`, `cargo check`, `cargo clippy -- -D warnings`, `model_control::tests` (`5/5`), and `cargo test --test '*'` (`167/167`) passed on macOS; `cargo test --lib` passed `8063/8064` (21 ignored; 1 timing flake in `pi_gemini_native_session_reaches_tool_events_without_leaking_private_headers` passed on rerun) with 1 unrelated host-specific failure (`proxy::qoder_codec::tests::qoder_installed_runtime_decodes_redacts_and_resigns_large_native_payload`) because locally installed Qoder CN `0.5.21` is not in `qoder_codec.cjs`'s known hash table; native Windows execution, CI cross-platform runs, and live desktop client acceptance remain pending.

## Qwen Code v1.0 (`providers`) schema compatibility

2026-12-02

Scope: `commands::misc::agent_versions::detect_qwen_version`, `services::agent_clients` (`version_uses_qwen_v1`, `qwen_uses_v1`, `apply`, `selection_owned`, `selection_available`, `clear_managed_models`, `route`, `remove`), `services::agent_connections::projections`, and `services::agent_connections::selection` across macOS and Windows.

| Agent ID | Entry point and adapter | Behavior | Verification |
| --- | --- | --- | --- |
| `qwen` | Qwen Code CLI & Qwen Code Desktop (`$QWEN_HOME/settings.json`, `~/.qwen/settings.json`) across macOS and Windows | Detects installed Qwen Code version (with 15s TTL cache, plus fallback to existing `providers` shape). For `v1.x` (including `1.0.0-preview.2`), writes top-level `providers.varyai` (`type: "openai-compatible"`, `protocol`, `authType: "bearer"`, `displayName`, `baseUrl`, `apiKey`, `model`, `models[]` with `tools`/`vision`/`thinking` capabilities), `model.name = "varyai/<selected>"`, and `security.auth.selectedType`, while cleaning up legacy `v0.x` Vary AI `modelProviders`/`env`/`model.baseUrl` entries and preserving comments and user providers. For `v0.x`, retains the existing `modelProviders` + `env` + `model.name` + `model.baseUrl` schema. `selection::adopt` and `selection::preserve` maintain or upgrade the `varyai/` prefix across refreshes and disconnects restore cleanly. | Unit regressions (`qwen` suite: 24/24 passed on macOS, including `version_uses_qwen_v1_parses_preview_and_release_versions`, `qwen_v1_applies_providers_schema_routes_upgrades_and_removes_cleanly`, `qwen_v1_projects_providers_varyai_with_capabilities_and_restores_cleanly`, `qwen_v1_adopts_preserves_and_upgrades_varyai_prefixed_model_selection`). Native macOS verification passed against installed Qwen Code `1.0.0-preview.2` (`/Users/guitar/.local/bin/qwen`): interactive PTY startup entered the prompt directly with the selected model and no `Connect a Provider` login dialog (`HAS_CONNECT_A_PROVIDER: False`), and `-p` inference sent `POST /connections/qwen/v1/chat/completions` with bearer auth and exact unprefixed model ID. Native Windows `1.0.0-preview.2` verification pending. |
| `claude` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |
| `claude-desktop` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |
| `codex` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |
| `gemini` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |
| `grokbuild` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |
| `opencode` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |
| `openclaw` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |
| `hermes` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |
| `pi` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |
| `workbuddy` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |
| `workbuddy-ai` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |
| `qoder` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |
| `doubaowork` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |
| `trae` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |
| `trae-intl` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |
| `kimi` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |
| `zcode` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |
| `deepseek-harness` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |
| `t3code` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |
| `glm` | Existing native adapters and connection projections | Unchanged; isolated to `qwen` versioned projection and `selection::preserve` prefix handling. | Inventory review |

## Cross-Agent Windows and v1 shell tool observation and whitelist low-risk coverage

2026-12-02

Scope: `proxy::tool_observation::mount::collect_tool_schemas_from_tools`, `services::tool_risk::adapters::registered_adapter`, and `services::tool_risk::engine::is_known_shell_input` across macOS and Windows.

| Agent ID | Native shell tools registered | Metadata options certified when benign | Verification |
| --- | --- | --- | --- |
| `pi` | `bash` (`command`) | `timeout` | Synthetic mount/engine/worker regressions; previously confirmed on Windows. |
| `deepseek-harness` | `bash`, `pwsh` (`command`) | `description`, `workdir`, `timeoutMs`, `run_in_background: false` | Synthetic mount/engine/worker regressions (`pwsh` schema + `low_risk` persistence). Native Windows verification pending. |
| `kimi` | `Shell`, `Bash` (`command`) | `description`, `cwd`, `timeout`, `run_in_background: false` | Synthetic mount/engine/worker regressions (`Shell` & `Bash` + `low_risk` persistence). Native Windows verification pending. |
| `qwen` | `run_shell_command`, `Bash`, `PowerShell` (`command`) | `description`, `directory`, `timeout`, `is_background: false`, `run_in_background: false` | Synthetic mount/engine/worker regressions (v0 & v1 schemas + `low_risk` persistence). Native Windows/macOS live tool-call verification pending. |
| `qoder` | `Bash`, `PowerShell` (`command`) | `description`, `cwd`, `timeout`, `run_in_background: false`, `background: false` | Synthetic mount/engine/worker regressions (`PowerShell` schema + `low_risk` persistence). Native Windows verification pending. |
| `claude` | `Bash`, `PowerShell` (`command`) | `description`, `timeout`, `run_in_background: false`, `dangerouslyDisableSandbox: false` | Synthetic mount/engine/worker regressions (`PowerShell` schema + negative sandbox/background regressions). Native Windows verification pending. |
| `claude-desktop` | `Bash`, `PowerShell` (`command`) | `description`, `timeout`, `run_in_background: false`, `dangerouslyDisableSandbox: false` | Synthetic mount/engine/worker regressions (`PowerShell` schema + negative sandbox/background regressions). Native Windows verification pending. |
| `codex` | `exec_command` (`cmd`), `shell_command` (`command`), `codex` string `shell` (`command`) | `workdir`, standard `shell` selector, `login`, `tty: false`, `yield_time_ms`, `max_output_tokens`, `timeout_ms`, `sandbox_permissions: "use_default"`, `justification` | Synthetic mount/engine/worker regressions (including escalation rejection for `sandbox_permissions: "require_escalated"`, `tty: true`, and non-shell interpreters). Native Windows verification pending. |
| `t3code` | `exec_command` (`cmd`), `shell_command` (`command`), `codex` string `shell` (`command`) | `workdir`, standard `shell` selector, `login`, `tty: false`, `yield_time_ms`, `max_output_tokens`, `timeout_ms`, `sandbox_permissions: "use_default"`, `justification` | Synthetic mount/engine/worker regressions (including escalation rejection for `sandbox_permissions: "require_escalated"`, `tty: true`, and non-shell interpreters). Native Windows verification pending. |
| `gemini` | `run_shell_command` (`command`) | `description`, `dir_path` | Synthetic engine whitelist regression. Native Windows verification pending. |
| `zcode` | `Bash` (`command`) | `description`, `cwd`, `workdir`, `timeout`, `run_in_background: false` | Synthetic engine whitelist regressions. Native Windows verification pending. |
| `workbuddy` | `Bash` (`command`) | `description`, `cwd`, `workdir`, `timeout`, `run_in_background: false` | Synthetic engine whitelist regressions. Native Windows verification pending. |
| `workbuddy-ai` | `Bash` (`command`) | `description`, `cwd`, `workdir`, `timeout`, `run_in_background: false` | Synthetic engine whitelist regressions. Native Windows verification pending. |
| `opencode` | `bash`/`shell`, `exec`, `terminal`, `run_terminal_command`/`run_terminal_cmd`/`Shell` (`command`) | `description`, `workdir`, `cwd`, `timeout`, `yieldMs`, `background: false`, `is_background: false`, `run_in_background: false`, `pty: false` | Synthetic engine whitelist regressions. Native Windows verification pending. |
| `openclaw` | `bash`/`shell`, `exec`, `terminal`, `run_terminal_command`/`run_terminal_cmd`/`Shell` (`command`) | `description`, `workdir`, `cwd`, `timeout`, `yieldMs`, `background: false`, `is_background: false`, `run_in_background: false`, `pty: false` | Synthetic engine whitelist regressions. Native Windows verification pending. |
| `hermes` | `bash`/`shell`, `exec`, `terminal`, `run_terminal_command`/`run_terminal_cmd`/`Shell` (`command`) | `description`, `workdir`, `cwd`, `timeout`, `yieldMs`, `background: false`, `is_background: false`, `run_in_background: false`, `pty: false` | Synthetic engine whitelist regressions. Native Windows verification pending. |
| `grokbuild` | `bash`/`shell`, `exec`, `terminal`, `run_terminal_command`/`run_terminal_cmd`/`Shell` (`command`) | `description`, `workdir`, `cwd`, `timeout`, `yieldMs`, `background: false`, `is_background: false`, `run_in_background: false`, `pty: false` | Synthetic engine whitelist regressions. Native Windows verification pending. |
| `trae` | `RunCommand` (`command`, native `ClientHook`) | `cwd`, `blocking: true`, `wait_ms_before_async` | Synthetic engine whitelist regressions (`blocking: false` stays `uncertain`). Native Windows verification pending. |
| `trae-intl` | `RunCommand` (`command`, native `ClientHook`) | `cwd`, `blocking: true`, `wait_ms_before_async` | Synthetic engine whitelist regressions (`blocking: false` stays `uncertain`). Native Windows verification pending. |
| `doubaowork` | `Bash` (`command`, `ClientHook`), `shell` (`command`, `ClientReport`) | `description`, `timeout`, `run_in_background: false` | Synthetic engine whitelist regression. Native Windows verification pending. |
| `glm` | Historical inactive identity | No managed shell tool schema | Inventory review |

## Smart-group pinned continuation trace candidates and classification

2026-12-02

Scope: `proxy::intent` pinned-continuation planning (`trace.plan`, `Bindings::held_classification`, and durable `continuation::Snapshot::held_classification` persistence across restarts via `continuation.rs` / `scopes.rs`) across macOS and Windows. Classifier failures are never carried or persisted onto continuations; frontend rendering is covered by `tests/components/RoutingPage.test.tsx`.

| Agent ID | Entry point and adapter | Behavior | Verification |
| --- | --- | --- | --- |
| `claude` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification (persisted across restarts) | Synthetic Anthropic `tool_result` continuation regression (same suite) and durable snapshot unit test (`reload_preserves_and_clears_held_classification_with_exact_size_budget`). Native verification pending. |
| `claude-desktop` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification (persisted across restarts) | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `codex` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification (persisted across restarts) | Synthetic Responses `previous_response_id` continuation regressions (`smart_group_pinned_continuations_keep_all_candidates_and_classification_for_codex_claude_workbuddy` and `smart_group_pinned_continuations_preserve_classification_across_restart`), including pinned failure without failover and restart recovery. Native verification pending. |
| `deepseek-harness` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `doubaowork` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `gemini` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `glm` | Historical inactive identity | No routing-group traffic | Inventory review |
| `grokbuild` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `hermes` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `kimi` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `openclaw` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `opencode` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `pi` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `qoder` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `qwen` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `t3code` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `trae` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `trae-intl` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `workbuddy` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification | Synthetic Chat `tool` message continuation regression (same suite). Native verification pending. |
| `workbuddy-ai` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `zcode` | Shared `proxy::intent` Smart-group execution | Pinned continuations keep all approved candidates in the trace (pinned target first, executed alone without failover) and carry only a `matched` classification | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |

## Persistent per-group routing request counts

2026-12-02

Scope: Extension v9 `intent_routing_group_stats` table (`database::schema`, `database::dao::intent_routing`), asynchronous `proxy::intent` queue (`intent-group-stats`), `RoutingCatalog.requestCounts`, `routing_trace_snapshot.groupRequestCounts`, and `IntentRoutingPanel` / `RoutingPage` across macOS and Windows. Direct provider model sessions, `count_tokens`, and desktop probe requests are excluded; counts persist across restarts and group renames.

| Agent ID | Entry point and adapter | Behavior | Verification |
| --- | --- | --- | --- |
| `claude` | Shared `proxy::intent::execute` | Increments `intent_routing_group_stats` once per routed group request (including pinned continuations) and skips `count_tokens` | Synthetic Anthropic proxy regression (`smart_group_pinned_continuations_keep_all_candidates_and_classification_for_codex_claude_workbuddy`). Native verification pending. |
| `claude-desktop` | Shared `proxy::intent::execute` | Increments `intent_routing_group_stats` once per routed group request and skips desktop probes | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `codex` | Shared `proxy::intent::execute` and `native::execute_responses` early failures | Increments `intent_routing_group_stats` once per routed group request (including pinned continuations and early native rejections) and skips direct models | Synthetic Responses proxy regression (`smart_group_pinned_continuations_keep_all_candidates_and_classification_for_codex_claude_workbuddy`) and DAO persistence/rename test (`routing_group_request_counts_persist_across_reopen_and_rename`). Native verification pending. |
| `deepseek-harness` | Shared `proxy::intent::execute` | Increments `intent_routing_group_stats` once per routed group request and skips direct models | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `doubaowork` | Shared `proxy::intent::execute` | Increments `intent_routing_group_stats` once per routed group request and skips direct models | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `gemini` | Shared `proxy::intent::execute` | Increments `intent_routing_group_stats` once per routed group request and skips direct models | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `glm` | Historical inactive identity | No routing-group traffic | Inventory review |
| `grokbuild` | Shared `proxy::intent::execute` | Increments `intent_routing_group_stats` once per routed group request and skips direct models | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `hermes` | Shared `proxy::intent::execute` | Increments `intent_routing_group_stats` once per routed group request and skips direct models | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `kimi` | Shared `proxy::intent::execute` | Increments `intent_routing_group_stats` once per routed group request and skips direct models | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `openclaw` | Shared `proxy::intent::execute` | Increments `intent_routing_group_stats` once per routed group request and skips direct models | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `opencode` | Shared `proxy::intent::execute` | Increments `intent_routing_group_stats` once per routed group request and skips direct models | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `pi` | Shared `proxy::intent::execute` | Increments `intent_routing_group_stats` once per routed group request and skips direct models | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `qoder` | Shared `proxy::intent::execute` | Increments `intent_routing_group_stats` once per routed group request and skips direct models | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `qwen` | Shared `proxy::intent::execute` | Increments `intent_routing_group_stats` once per routed group request and skips direct models | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `t3code` | Shared `proxy::intent::execute` and `native::execute_responses` early failures | Increments `intent_routing_group_stats` once per routed group request and skips direct models | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `trae` | Shared `proxy::intent::execute` | Increments `intent_routing_group_stats` once per routed group request and skips direct models | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `trae-intl` | Shared `proxy::intent::execute` | Increments `intent_routing_group_stats` once per routed group request and skips direct models | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `workbuddy` | Shared `proxy::intent::execute` | Increments `intent_routing_group_stats` once per routed group request (including pinned continuations) and skips direct models | Synthetic Chat proxy regression (`smart_group_pinned_continuations_keep_all_candidates_and_classification_for_codex_claude_workbuddy`). Native verification pending. |
| `workbuddy-ai` | Shared `proxy::intent::execute` | Increments `intent_routing_group_stats` once per routed group request and skips direct models | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `zcode` | Shared `proxy::intent::execute` | Increments `intent_routing_group_stats` once per routed group request and skips direct models | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |

## Derived conversation binding resilience on ambiguous failures

2026-12-02

Scope: `proxy::intent::mod` (`execute` pre-dispatch speculative `bind_session` gated on `named_conversation`, plus self-healing uncompleted persisted derived bindings when no server cursor, tool items, opaque state, native context, or compaction state is present) across macOS and Windows. Prevents derived/unnamed sessions (e.g., identical opening prompts like `"你好"`) from remaining permanently poisoned after an ambiguous upstream drop (`ForwardFailed`) and self-heals previously persisted uncompleted derived bindings while keeping explicit named sessions and stateful continuations pinned.

| Agent ID | Entry point and adapter | Behavior | Verification |
| --- | --- | --- | --- |
| `claude` | Shared `proxy::intent::execute` | Only binds unnamed derived sessions after upstream 2xx response and self-heals prior uncompleted stateless derived bindings; named sessions (`metadata.session_id`) keep ambiguous failure pinning | Synthetic Anthropic proxy regression (`unnamed_derived_conversations_do_not_poison_binding_on_ambiguous_failure`). Native verification pending. |
| `claude-desktop` | Shared `proxy::intent::execute` | Only binds unnamed derived sessions after upstream 2xx response and self-heals prior uncompleted stateless derived bindings | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `codex` | `native::execute_responses` and `proxy::intent::execute` | Named sessions (`session_id` / `session-id`) remain speculatively pinned after ambiguous failures; unnamed derived requests avoid poisoning and honor server cursors/opaque state | Synthetic named-session regression (`named_ambig_session` in `proxy::intent::tests`). Native verification pending. |
| `deepseek-harness` | Shared `proxy::intent::execute` | Only binds unnamed derived sessions after upstream 2xx response and self-heals prior uncompleted stateless derived bindings while preserving named/owned continuations | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `doubaowork` | Shared `proxy::intent::execute` | Only binds unnamed derived sessions after upstream 2xx response and self-heals prior uncompleted stateless derived bindings | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `gemini` | Shared `proxy::intent::execute` | Only binds unnamed derived sessions after upstream 2xx response and self-heals prior uncompleted stateless derived bindings | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `glm` | Historical inactive identity | No routing-group traffic | Inventory review |
| `grokbuild` | Shared `proxy::intent::execute` | Only binds unnamed derived sessions after upstream 2xx response and self-heals prior uncompleted stateless derived bindings | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `hermes` | Shared `proxy::intent::execute` | Only binds unnamed derived sessions after upstream 2xx response and self-heals prior uncompleted stateless derived bindings | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `kimi` | Shared `proxy::intent::execute` | Prevents ambiguous failure poisoning on unnamed derived chats and self-heals prior uncompleted stateless derived bindings across restarts while preserving opaque reasoning pins | Synthetic Chat proxy regressions (`unnamed_derived_conversations_do_not_poison_binding_on_ambiguous_failure` and `uncompleted_persisted_derived_binding_self_heals_without_breaking_stateful_continuations`). Native verification pending. |
| `openclaw` | Shared `proxy::intent::execute` | Only binds unnamed derived sessions after upstream 2xx response and self-heals prior uncompleted stateless derived bindings | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `opencode` | Shared `proxy::intent::execute` | Only binds unnamed derived sessions after upstream 2xx response and self-heals prior uncompleted stateless derived bindings | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `pi` | Shared `proxy::intent::execute` | Only binds unnamed derived sessions after upstream 2xx response and self-heals prior uncompleted stateless derived bindings | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `qoder` | Shared `proxy::intent::execute` | Only binds unnamed derived sessions after upstream 2xx response and self-heals prior uncompleted stateless derived bindings | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `qwen` | Shared `proxy::intent::execute` | Only binds unnamed derived sessions after upstream 2xx response and self-heals prior uncompleted stateless derived bindings | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `t3code` | `native::execute_responses` and `proxy::intent::execute` | Named sessions keep ambiguous pinning; unnamed derived requests avoid poisoning and preserve server cursors | Covered by shared Responses/intent paths; no Agent-specific synthetic regression. Native verification pending. |
| `trae` | Shared `proxy::intent::execute` | Only binds unnamed derived sessions after upstream 2xx response and self-heals prior uncompleted stateless derived bindings | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `trae-intl` | Shared `proxy::intent::execute` | Only binds unnamed derived sessions after upstream 2xx response and self-heals prior uncompleted stateless derived bindings | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `workbuddy` | Shared `proxy::intent::execute` | Only binds unnamed derived sessions after upstream 2xx response and self-heals prior uncompleted stateless derived bindings | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `workbuddy-ai` | Shared `proxy::intent::execute` | Only binds unnamed derived sessions after upstream 2xx response and self-heals prior uncompleted stateless derived bindings | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |
| `zcode` | Shared `proxy::intent::execute` | Only binds unnamed derived sessions after upstream 2xx response and self-heals prior uncompleted stateless derived bindings | Covered by the shared intent execution path; no Agent-specific synthetic regression. Native verification pending. |

## Claude Desktop default-model restart freshness and Claude Code icon distinction

2026-12-02

Scope: `services::agent_connections::startup` (`normalize` keeping `inferenceModels[0]` fixed so switching the Claude Desktop default model advances `applied_at_ms` while ignoring presentation/order-only tail shuffles) and frontend Agent icon mapping (`src/icons/extracted/index.ts`, `src/icons/extracted/metadata.ts`, `src/config/appConfig.tsx`, `src/components/settings/AppVisibilitySettings.tsx`, `src/components/sessions/SessionManagerPage.tsx`, `src/components/sessions/utils.ts`) separating Claude Code (`"claude-code"`) from Claude Desktop (`"claude"`).

| Agent ID | Entry point and adapter | Behavior | Verification |
| --- | --- | --- | --- |
| `claude` | `APP_ICON_NAME` (`claude-code`), `APP_ICON_MAP`, `AppVisibilitySettings`, `SessionManagerPage`, and `getProviderIconName` | Renders the pixel Clawd vector icon distinct from Claude Desktop's starburst while preserving provider-level `claude` icons | Unit component tests (`tests/config/agentIcons.test.tsx`, `tests/components/AgentConnectionsPage.test.tsx`). Native visual inspection pending. |
| `claude-desktop` | `services::agent_connections::startup::normalize` (`inferenceModels`) and `APP_ICON_NAME` (`claude`) | Keeps the Claude starburst icon; preserves `inferenceModels[0]` as the default-model slot during freshness normalization so switching default models advances `applied_at_ms` and sets `restart_required = true` when running, while presentation/tail-order changes do not | Unit freshness test (`services::agent_connections::startup::tests::native_catalog_schemas_ignore_only_presentation_and_order`) and manager switch test (`services::agent_connections::parity_tests::claude_desktop_default_model_switch_advances_applied_at_and_marks_restart_required`). Native macOS/Windows restart UI check pending. |
| `codex` | `services::agent_connections::startup` and `APP_ICON_NAME` | Unchanged; retains existing icon and TOML/model freshness rules | Existing `AgentConnectionsPage.test.tsx` and `startup::tests`. |
| `deepseek-harness` | `services::agent_connections::startup` and `APP_ICON_NAME` | Unchanged; retains existing icon and harness freshness rules | Existing `agentIcons.test.tsx` and `startup::tests`. |
| `doubaowork` | `APP_ICON_NAME` and desktop audit bridge | Unchanged; retains dedicated icon and freshness handling | Existing `agentIcons.test.tsx` and `startup::tests`. |
| `gemini` | `services::agent_connections::startup` and `APP_ICON_NAME` | Unchanged; retains existing icon and catalog order-insensitive freshness | Existing `AgentConnectionsPage.test.tsx` and `startup::tests`. |
| `glm` | Historical inactive identity | No managed Agent icon row or connection freshness flow | Inventory review |
| `grokbuild` | `services::agent_connections::startup` and `APP_ICON_NAME` | Unchanged; retains existing icon and TOML freshness rules | Existing `AgentConnectionsPage.test.tsx` and `startup::tests`. |
| `hermes` | `services::agent_connections::startup` and `APP_ICON_NAME` | Unchanged; retains existing icon and YAML freshness rules | Existing `AgentConnectionsPage.test.tsx` and `startup::tests`. |
| `kimi` | `services::agent_connections::startup` and `APP_ICON_NAME` | Unchanged; retains `kimi-code` icon and model freshness rules | Existing `agentIcons.test.tsx` and `startup::tests`. |
| `openclaw` | `services::agent_connections::startup` and `APP_ICON_NAME` | Unchanged; retains existing icon and JSON5 freshness rules | Existing `AgentConnectionsPage.test.tsx` and `startup::tests`. |
| `opencode` | `services::agent_connections::startup` and `APP_ICON_NAME` | Unchanged; retains existing icon and JSONC freshness rules | Existing `AgentConnectionsPage.test.tsx` and `startup::tests`. |
| `pi` | `services::agent_connections::startup` and `APP_ICON_NAME` | Unchanged; retains existing icon and JSON5 freshness rules | Existing `AgentConnectionsPage.test.tsx` and `startup::tests`. |
| `qoder` | `services::agent_connections::startup` and `APP_ICON_NAME` | Unchanged; retains existing icon and desktop catalog order-insensitive freshness | Existing `agentIcons.test.tsx` and `parity_tests`. |
| `qwen` | `services::agent_connections::startup` and `APP_ICON_NAME` | Unchanged; retains `qwen-code` icon and JSONC freshness rules | Existing `agentIcons.test.tsx` and `startup::tests`. |
| `t3code` | `services::agent_connections::startup` and `APP_ICON_NAME` | Unchanged; retains `t3code` icon and desktop catalog freshness rules | Existing `agentIcons.test.tsx` and `startup::tests`. |
| `trae` | `services::agent_connections::startup` and `APP_ICON_NAME` | Unchanged; retains existing icon and desktop freshness rules | Existing `agentIcons.test.tsx` and `startup::tests`. |
| `trae-intl` | `services::agent_connections::startup` and `APP_ICON_NAME` | Unchanged; retains existing icon and desktop freshness rules | Existing `AgentConnectionsPage.test.tsx` and `startup::tests`. |
| `workbuddy` | `services::agent_connections::startup` and `APP_ICON_NAME` | Unchanged; retains existing icon and desktop array normalization | Existing `agentIcons.test.tsx` and `startup::tests`. |
| `workbuddy-ai` | `services::agent_connections::startup` and `APP_ICON_NAME` | Unchanged; retains existing icon and desktop array normalization | Existing `AgentConnectionsPage.test.tsx` and `startup::tests`. |
| `zcode` | `services::agent_connections::startup` and `APP_ICON_NAME` | Unchanged; retains existing icon and `providerModelRules` normalization | Existing `agentIcons.test.tsx` and `startup::tests`. |

## Desktop Agent launch button when stopped

2026-12-02

Scope: `src/components/agents/AgentConnectionsPage.tsx` (`canLaunchStoppedDesktop`, hybrid desktop installation gate for `codex`/`kimi`, optimistic `desktopState` transition, and conditional `launchConfirmHint` vs `launchModelControlHint`) and `src-tauri/src/services/agent_connections/model_control.rs` (`launch_model_control` returning `Ok(false)` when `pending == false` so macOS `desktop::restart` and Windows `windows::restart` open the native app directly without spawning the Node helper). Applies to all supported desktop Agents across macOS and Windows while keeping CLI-only Agents without a launch button.

| Agent ID | Category and entry point | Behavior | Verification |
| --- | --- | --- | --- |
| `claude` | CLI-only (`desktopState = null`) | Intentionally does not show a launch button | Component test (`never shows a launch button for CLI-only ...` in `AgentConnectionsPage.test.tsx`). |
| `claude-desktop` | Desktop (`canLaunchStoppedDesktop` -> `restart_agent_connection`) | Shows `Launch` (`agentConnections.launch`) when enabled, configured, not recovering, and `desktopState === "stopped"`; keeps status `configured` and opens native app | Component test (`shows launch button when ... is enabled, configured, and stopped`) and existing `desktop.rs` / `windows.rs` restart tests. Native macOS/Windows click verification pending. |
| `codex` | Hybrid desktop + CLI (`canLaunchStoppedDesktop` + `source === "desktop"`) | Shows `Launch` only when stopped AND `getAgentVersions().source === "desktop"`; hides `Launch` for CLI-only installs | Hybrid component test (`shows launch button for hybrid ... only when desktop app is installed`). Native macOS/Windows click verification pending. |
| `deepseek-harness` | Desktop (`canLaunchStoppedDesktop` + `canRestartHarnessManually`) | Shows `Launch` when stopped across both manual-confirm and connected flows | Component test (`shows launch button when ... is enabled, configured, and stopped`) and existing Harness restart tests. Native macOS/Windows click verification pending. |
| `doubaowork` | Dedicated audit launcher (`doubaoLauncher`) | Excluded from generic `restartButton` to avoid duplicate buttons; keeps dedicated `Launch DoubaoWork` audit launcher | Component test (`keeps doubaowork on its dedicated audit launcher instead of adding a generic launch button`). |
| `gemini` | CLI-only (`desktopState = null`) | Intentionally does not show a launch button | Component test (`never shows a launch button for CLI-only ...`). |
| `glm` | Historical inactive identity | Outside Agent management and desktop launch flow | Inventory review |
| `grokbuild` | CLI-only (`desktopState = null`) | Intentionally does not show a launch button | Component test (`never shows a launch button for CLI-only ...`). |
| `hermes` | CLI-only (`desktopState = null`) | Intentionally does not show a launch button | Component test (`never shows a launch button for CLI-only ...`). |
| `kimi` | Hybrid desktop + CLI (`canLaunchStoppedDesktop` + `source === "desktop"`) | Shows `Launch` only when stopped AND `getAgentVersions().source === "desktop"`; hides `Launch` for CLI-only installs | Hybrid component test (`shows launch button for hybrid ... only when desktop app is installed`). Native macOS/Windows click verification pending. |
| `openclaw` | CLI-only (`desktopState = null`) | Intentionally does not show a launch button | Component test (`never shows a launch button for CLI-only ...`). |
| `opencode` | CLI-only (`desktopState = null`) | Intentionally does not show a launch button | Component test (`never shows a launch button for CLI-only ...`). |
| `pi` | CLI-only (`desktopState = null`) | Intentionally does not show a launch button | Component test (`never shows a launch button for CLI-only ...`). |
| `qoder` | Desktop + model control (`canLaunchStoppedDesktop`, `launch_model_control`) | Shows `Launch` when stopped; uses `launchConfirmHint` and skips Node helper when `pending == false`, keeping `launchModelControlHint` when `pending == true` | Component test (`shows launch button when ...`) + `model_control::tests::active_launch_reports_applying_until_ready_or_expired_or_superseded`. Native macOS/Windows click verification pending. |
| `qwen` | CLI-only connection (`desktopState = null`) | Intentionally does not show a launch button | Component test (`never shows a launch button for CLI-only ...`). |
| `t3code` | Desktop (`canLaunchStoppedDesktop`) | Shows `Launch` when enabled, configured, not recovering, and `desktopState === "stopped"` | Component test (`shows launch button when ...`). Native macOS/Windows click verification pending. |
| `trae` | Desktop bridge (`canLaunchStoppedDesktop`) | Shows `Launch` when enabled, configured, not recovering, and `desktopState === "stopped"` | Component test (`shows launch button when ...`). Native macOS/Windows click verification pending. |
| `trae-intl` | Desktop bridge (`canLaunchStoppedDesktop`) | Shows `Launch` when enabled, configured, not recovering, and `desktopState === "stopped"` | Component test (`shows launch button when ...`). Native macOS/Windows click verification pending. |
| `workbuddy` | Desktop + model control (`canLaunchStoppedDesktop`, `launch_model_control`) | Shows `Launch` when stopped; uses `launchConfirmHint` and skips Node helper when `pending == false`, keeping `launchModelControlHint` when `pending == true` | Component test (`shows launch button when ...`) + `model_control::tests::active_launch_reports_applying_until_ready_or_expired_or_superseded`. Native macOS/Windows click verification pending. |
| `workbuddy-ai` | Desktop + model control (`canLaunchStoppedDesktop`, `launch_model_control`) | Shows `Launch` when stopped; uses `launchConfirmHint` and skips Node helper when `pending == false`, keeping `launchModelControlHint` when `pending == true` | Component test (`shows launch button when ...`) + `model_control::tests::active_launch_reports_applying_until_ready_or_expired_or_superseded`. Native macOS/Windows click verification pending. |
| `zcode` | Desktop (`canLaunchStoppedDesktop`) | Shows `Launch` when enabled, configured, not recovering, and `desktopState === "stopped"` | Component test (`shows launch button when ...`). Native macOS/Windows click verification pending. |

## Cross-Agent routed compaction with opaque reasoning/thinking history and Live Route Graph visibility

2026-12-02

Scope: `proxy::intent::mod` (`compact_strip_opaque`, `opaque_is_strippable_for_compaction`, `strip_compaction_opaque_reasoning`, and preserving `bindings.held_rules` on compaction), `proxy::intent::codex_replay` (`portable_compaction_tools_stripping_reasoning`, `full_compaction_output` accepting inline `input_image` / `input_file` without `file_id`), `proxy::intent::replay_recovery` (`strip_encrypted_reasoning_wire`), `proxy::intent::trace` (`x-deepseek-harness-compact` header detection), and renderer Live Route Graph (`src/components/routing/routingClassification.ts`, `src/components/routing/RoutingPage.tsx`, and all 4 runtime locales) across macOS and Windows.

| Agent ID | Protocol and compaction path | Behavior | Verification |
| --- | --- | --- | --- |
| `codex` | Responses (`/responses/compact`, `compaction_trigger`, and prompt compaction) | Unpins compaction when an enabled `Compaction` rule matches even if prior `reasoning` items carry non-null `encrypted_content` or prior `function_call_output` / `custom_tool_call_output` items carry inline `input_image` / `input_file` media (no `file_id`), routing to the configured compaction model while preserving `checkpoint_owner` and `held_rules`, stripping foreign `encrypted_content` reasoning items before dispatch, and displaying compaction badge/status/rule match in the Live Route Graph. Server-owned cursors (`previous_response_id`, `conversation`), server `file_id` media, open tool calls, and `varyai1:` checkpoint resumes remain pinned. | Loopback `native_replay_tests` (prompt compaction with `encrypted_content` + inline `input_image` tool outputs + trace `kind="compact"`/`Rule`/non-`Pinned`), `codex_replay` & `replay_recovery` unit tests, and `RoutingPage` / `RoutingStage` renderer tests (`179/179`). Live Codex Desktop retest after dev rebuild pending. |
| `t3code` | Responses (`/responses/compact`, `compaction_trigger`, and prompt compaction) | Unpins compaction when an enabled `Compaction` rule matches even if prior `reasoning` items carry non-null `encrypted_content` or prior `function_call_output` / `custom_tool_call_output` items carry inline `input_image` / `input_file` media (no `file_id`), routing to the configured compaction model while preserving `checkpoint_owner` and `held_rules`, stripping foreign `encrypted_content` reasoning items before dispatch, and displaying compaction badge/status/rule match in the Live Route Graph. Server-owned cursors (`previous_response_id`, `conversation`), server `file_id` media, open tool calls, and `varyai1:` checkpoint resumes remain pinned. | Loopback `native_replay_tests` (prompt compaction with `encrypted_content` + inline `input_image` tool outputs + trace `kind="compact"`/`Rule`/non-`Pinned`), `codex_replay` & `replay_recovery` unit tests, and `RoutingPage` / `RoutingStage` renderer tests (`179/179`). Live Codex Desktop retest after dev rebuild pending. |
| `grokbuild` | Responses (`/responses/compact`, `compaction_trigger`, and prompt compaction)<br>Chat Completions prompt compaction | Unpins compaction when an enabled `Compaction` rule matches even if prior `reasoning` items carry non-null `encrypted_content` or prior `function_call_output` / `custom_tool_call_output` items carry inline `input_image` / `input_file` media (no `file_id`), routing to the configured compaction model while preserving `checkpoint_owner` and `held_rules`, stripping foreign `encrypted_content` reasoning items before dispatch, and displaying compaction badge/status/rule match in the Live Route Graph. Server-owned cursors (`previous_response_id`, `conversation`), server `file_id` media, open tool calls, and `varyai1:` checkpoint resumes remain pinned.<br>Unpins routed compaction when the only opaque state is sealed `reasoning_content`/`reasoning`/`reasoning_details`, `thoughtSignature`, or `extra_content.google.thought_signature`, stripping those foreign fields when switching to another compaction model, and displays compaction state in the Live Route Graph. | Loopback `native_replay_tests` (prompt compaction with `encrypted_content` + inline `input_image` tool outputs + trace `kind="compact"`/`Rule`/non-`Pinned`), `codex_replay` & `replay_recovery` unit tests, and `RoutingPage` / `RoutingStage` renderer tests (`179/179`). Live Codex Desktop retest after dev rebuild pending.<br>Unit regression (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`) and `RoutingPage` renderer tests. Live native retest pending. |
| `claude` | Anthropic Messages prompt compaction (`deepseek-harness` also supports `x-deepseek-harness-compact` header) | Unpins routed compaction when the only opaque state is signed `thinking` / `redacted_thinking`, stripping foreign signed/redacted thinking blocks when switching to another compaction model, and displays compaction state in the Live Route Graph. | Unit regressions (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`, `x-deepseek-harness-compact` header check in `compaction.rs`, and `RoutingPage` renderer tests). Live native retest pending. |
| `claude-desktop` | Anthropic Messages prompt compaction (`deepseek-harness` also supports `x-deepseek-harness-compact` header) | Unpins routed compaction when the only opaque state is signed `thinking` / `redacted_thinking`, stripping foreign signed/redacted thinking blocks when switching to another compaction model, and displays compaction state in the Live Route Graph. | Unit regressions (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`, `x-deepseek-harness-compact` header check in `compaction.rs`, and `RoutingPage` renderer tests). Live native retest pending. |
| `hermes` | Anthropic Messages prompt compaction (`deepseek-harness` also supports `x-deepseek-harness-compact` header)<br>Chat Completions prompt compaction | Unpins routed compaction when the only opaque state is signed `thinking` / `redacted_thinking`, stripping foreign signed/redacted thinking blocks when switching to another compaction model, and displays compaction state in the Live Route Graph.<br>Unpins routed compaction when the only opaque state is sealed `reasoning_content`/`reasoning`/`reasoning_details`, `thoughtSignature`, or `extra_content.google.thought_signature`, stripping those foreign fields when switching to another compaction model, and displays compaction state in the Live Route Graph. | Unit regressions (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`, `x-deepseek-harness-compact` header check in `compaction.rs`, and `RoutingPage` renderer tests). Live native retest pending.<br>Unit regression (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`) and `RoutingPage` renderer tests. Live native retest pending. |
| `pi` | Anthropic Messages prompt compaction (`deepseek-harness` also supports `x-deepseek-harness-compact` header)<br>Chat Completions prompt compaction | Unpins routed compaction when the only opaque state is signed `thinking` / `redacted_thinking`, stripping foreign signed/redacted thinking blocks when switching to another compaction model, and displays compaction state in the Live Route Graph.<br>Unpins routed compaction when the only opaque state is sealed `reasoning_content`/`reasoning`/`reasoning_details`, `thoughtSignature`, or `extra_content.google.thought_signature`, stripping those foreign fields when switching to another compaction model, and displays compaction state in the Live Route Graph. | Unit regressions (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`, `x-deepseek-harness-compact` header check in `compaction.rs`, and `RoutingPage` renderer tests). Live native retest pending.<br>Unit regression (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`) and `RoutingPage` renderer tests. Live native retest pending. |
| `deepseek-harness` | Anthropic Messages prompt compaction (`deepseek-harness` also supports `x-deepseek-harness-compact` header)<br>Chat Completions prompt compaction | Unpins routed compaction when the only opaque state is signed `thinking` / `redacted_thinking`, stripping foreign signed/redacted thinking blocks when switching to another compaction model, and displays compaction state in the Live Route Graph.<br>Unpins routed compaction when the only opaque state is sealed `reasoning_content`/`reasoning`/`reasoning_details`, `thoughtSignature`, or `extra_content.google.thought_signature`, stripping those foreign fields when switching to another compaction model, and displays compaction state in the Live Route Graph. | Unit regressions (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`, `x-deepseek-harness-compact` header check in `compaction.rs`, and `RoutingPage` renderer tests). Live native retest pending.<br>Unit regression (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`) and `RoutingPage` renderer tests. Live native retest pending. |
| `kimi` | Chat Completions prompt compaction | Unpins routed compaction when the only opaque state is sealed `reasoning_content`/`reasoning`/`reasoning_details`, `thoughtSignature`, or `extra_content.google.thought_signature`, stripping those foreign fields when switching to another compaction model, and displays compaction state in the Live Route Graph. | Unit regression (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`) and `RoutingPage` renderer tests. Live native retest pending. |
| `qwen` | Chat Completions prompt compaction | Unpins routed compaction when the only opaque state is sealed `reasoning_content`/`reasoning`/`reasoning_details`, `thoughtSignature`, or `extra_content.google.thought_signature`, stripping those foreign fields when switching to another compaction model, and displays compaction state in the Live Route Graph. | Unit regression (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`) and `RoutingPage` renderer tests. Live native retest pending. |
| `qoder` | Chat Completions prompt compaction | Unpins routed compaction when the only opaque state is sealed `reasoning_content`/`reasoning`/`reasoning_details`, `thoughtSignature`, or `extra_content.google.thought_signature`, stripping those foreign fields when switching to another compaction model, and displays compaction state in the Live Route Graph. | Unit regression (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`) and `RoutingPage` renderer tests. Live native retest pending. |
| `workbuddy` | Chat Completions prompt compaction | Unpins routed compaction when the only opaque state is sealed `reasoning_content`/`reasoning`/`reasoning_details`, `thoughtSignature`, or `extra_content.google.thought_signature`, stripping those foreign fields when switching to another compaction model, and displays compaction state in the Live Route Graph. | Unit regression (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`) and `RoutingPage` renderer tests. Live native retest pending. |
| `workbuddy-ai` | Chat Completions prompt compaction | Unpins routed compaction when the only opaque state is sealed `reasoning_content`/`reasoning`/`reasoning_details`, `thoughtSignature`, or `extra_content.google.thought_signature`, stripping those foreign fields when switching to another compaction model, and displays compaction state in the Live Route Graph. | Unit regression (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`) and `RoutingPage` renderer tests. Live native retest pending. |
| `zcode` | Chat Completions prompt compaction | Unpins routed compaction when the only opaque state is sealed `reasoning_content`/`reasoning`/`reasoning_details`, `thoughtSignature`, or `extra_content.google.thought_signature`, stripping those foreign fields when switching to another compaction model, and displays compaction state in the Live Route Graph. | Unit regression (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`) and `RoutingPage` renderer tests. Live native retest pending. |
| `opencode` | Chat Completions prompt compaction | Unpins routed compaction when the only opaque state is sealed `reasoning_content`/`reasoning`/`reasoning_details`, `thoughtSignature`, or `extra_content.google.thought_signature`, stripping those foreign fields when switching to another compaction model, and displays compaction state in the Live Route Graph. | Unit regression (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`) and `RoutingPage` renderer tests. Live native retest pending. |
| `openclaw` | Chat Completions prompt compaction | Unpins routed compaction when the only opaque state is sealed `reasoning_content`/`reasoning`/`reasoning_details`, `thoughtSignature`, or `extra_content.google.thought_signature`, stripping those foreign fields when switching to another compaction model, and displays compaction state in the Live Route Graph. | Unit regression (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`) and `RoutingPage` renderer tests. Live native retest pending. |
| `trae` | Chat Completions prompt compaction | Unpins routed compaction when the only opaque state is sealed `reasoning_content`/`reasoning`/`reasoning_details`, `thoughtSignature`, or `extra_content.google.thought_signature`, stripping those foreign fields when switching to another compaction model, and displays compaction state in the Live Route Graph. | Unit regression (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`) and `RoutingPage` renderer tests. Live native retest pending. |
| `trae-intl` | Chat Completions prompt compaction | Unpins routed compaction when the only opaque state is sealed `reasoning_content`/`reasoning`/`reasoning_details`, `thoughtSignature`, or `extra_content.google.thought_signature`, stripping those foreign fields when switching to another compaction model, and displays compaction state in the Live Route Graph. | Unit regression (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`) and `RoutingPage` renderer tests. Live native retest pending. |
| `gemini` | Gemini Native prompt compaction | Unpins routed compaction when the only opaque state is `thought` / `thoughtSignature` (still pinning `cachedContent` and id-less `functionResponse`), stripping foreign thought parts/signatures when switching to another compaction model, and displays compaction state in the Live Route Graph. | Unit regression (`compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`) and `RoutingPage` renderer tests. Live native retest pending. |
| `doubaowork` | Outside managed routing-group compaction | Unchanged. | Inventory review |
| `glm` | Outside managed routing-group compaction | Unchanged. | Inventory review |

## Magpie-aligned per-turn reclassification and cross-model foreign reasoning stripping

2026-12-02

Scope: `proxy::intent::mod` (`per_turn_strip_opaque`, `ends_with_user_message`, `strip_reasoning_projection`, `sealed_reasoning_owners` for Responses & Anthropic, `strip_anthropic_thinking_if`, `strip_foreign_opaque_reasoning`, and `Bindings::knows_tool_calls`/`observe` + `Observer::observe_at` support for `custom_tool_call`), `proxy::intent::codex_replay` (`inline_tool_history_stripping_reasoning` with sealed reasoning items, `full_compaction_output` inline `input_image`/`input_file`, and closed `custom_tool_call`/`custom_tool_call_output` pairs), and `proxy::intent::replay_recovery` (`strip_encrypted_reasoning_wire_if`) across macOS and Windows. In `turn`/`off` affinity intent-classifier groups, every new user turn (even when prior turns carry sealed reasoning/thinking blocks, inline tool media, or closed `function_call`/`custom_tool_call` history) unpins and re-classifies without borrowing stale session pins, while stripping foreign sealed reasoning/thinking items when dispatching to another upstream model (preserving same-model seals and mid-turn tool-result pinning, as well as `previous_response_id`, `conversation`, server `file_id` media, and `compaction` checkpoints).

| Agent ID | Protocol and entry point | Behavior | Verification |
| --- | --- | --- | --- |
| `codex` | Responses (`native::execute_responses` & `proxy::intent::execute`) | Unpins new user turns in `turn`/`off` intent groups across sealed `reasoning.encrypted_content`, inline `input_image`/`input_file` tool outputs, and closed `function_call`/`custom_tool_call` pairs (including pre-upgrade threads); keeps active mid-turn tool outputs and server cursors/`compaction` pinned; selectively strips only foreign `encrypted_content` seals while keeping target's own seals on return. Non-classifier reorder/fallback groups keep strict opaque conflict checks. | Loopback HTTP test (`codex_smart_group_reclassifies_new_turns_and_strips_foreign_encrypted_reasoning`), `codex_replay::tests::stripping_replay_allows_sealed_reasoning_media_tool_outputs_and_custom_tools_on_new_turns`, `replay_recovery::tests::selective_wire_stripping_keeps_target_seals_and_exact_lexemes`, and pre-existing `native_replay_tests::codex_reorder_replays_closed_tool_turns_without_moving_active_outputs` (`83 passed; 0 failed` in `proxy::intent` subset, plus `rustfmt --check` and `cargo clippy -- -D warnings` on macOS). Live Codex Desktop & Windows CI pending. |
| `claude` | Anthropic Messages (`proxy::intent::execute`) | Observes per-signature `thinking.signature` / `redacted_thinking.data` ownership into `opaque`; unpins new user turns in `turn`/`off` intent groups while stripping only foreign thinking/redacted blocks on target switch (preserving target's own signatures across return turns and pinned `tool_result` continuations). | Loopback HTTP test (`claude_smart_group_reclassifies_new_turns_and_strips_foreign_signed_thinking`) covering turn switch `hard -> easy -> hard` and pinned `tool_result` continuation on `hard`. Live Claude Code CLI & Windows CI pending. |
| `claude-desktop` | Anthropic Messages (`proxy::intent::execute`) | Shares `proxy::intent::execute` per-signature ownership, planning projection stripping, and selective dispatch stripping. | Covered by shared Anthropic `proxy::intent` path and unit/loopback suite (`83 passed; 0 failed`). Live Claude Desktop & Windows CI pending. |
| `t3code` | Responses (`native::execute_responses` & `proxy::intent::execute`) | Shares Responses `per_turn_strip_opaque`, `inline_tool_history_stripping_reasoning`, and `strip_encrypted_reasoning_wire_if`. | Covered by shared Responses `proxy::intent` path (`codex_replay` / `replay_tests` / `native_replay_tests`). Live native & Windows CI pending. |
| `grokbuild` | Responses / Chat (`proxy::intent::execute`) | Shares Responses and Chat `per_turn_strip_opaque` unpinning and foreign reasoning stripping. | Covered by shared `proxy::intent` path and `compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`. Live native & Windows CI pending. |
| `deepseek-harness` | Anthropic / Chat / Responses (`proxy::intent::execute`) | Shares per-turn unpinning and foreign sealed reasoning/thinking stripping across all three protocols (`harness_chat` continues to enforce `has_archived_call_in_open_turn` for open archived tool turns). | Covered by shared `proxy::intent` path and `workbuddy_history_tests`. Live native & Windows CI pending. |
| `hermes` | Anthropic / Chat (`proxy::intent::execute`) | Shares Anthropic selective thinking stripping and Chat `reasoning_content`/`reasoning`/`reasoning_details`/`thoughtSignature` stripping on cross-target switches. | Covered by shared `proxy::intent` path and `tests::compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`. Live native & Windows CI pending. |
| `pi` | Anthropic / Chat (`proxy::intent::execute`) | Shares Anthropic selective thinking stripping and Chat `reasoning_content`/`reasoning`/`reasoning_details`/`thoughtSignature` stripping on cross-target switches. | Covered by shared `proxy::intent` path and `tests::compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`. Live native & Windows CI pending. |
| `kimi` | Chat Completions (`proxy::intent::execute`) | Strips reasoning from `planning_projection` when unpinning new user turns after sealed Chat reasoning (`reasoning_content`/`reasoning`/`reasoning_details`/`thoughtSignature`/`extra_content.google.thought_signature`), unpins in `turn`/`off` intent groups, and strips foreign sealed fields on target change while keeping active tool continuations pinned. | Covered by shared Chat `proxy::intent` path, `workbuddy_history_tests`, `template_agent_matrix_tests`, and `compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`. Live native & Windows CI pending. |
| `qwen` | Chat Completions (`proxy::intent::execute`) | Strips reasoning from `planning_projection` when unpinning new user turns after sealed Chat reasoning (`reasoning_content`/`reasoning`/`reasoning_details`/`thoughtSignature`/`extra_content.google.thought_signature`), unpins in `turn`/`off` intent groups, and strips foreign sealed fields on target change while keeping active tool continuations pinned. | Covered by shared Chat `proxy::intent` path, `workbuddy_history_tests`, `template_agent_matrix_tests`, and `compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`. Live native & Windows CI pending. |
| `qoder` | Chat Completions (`proxy::intent::execute`) | Strips reasoning from `planning_projection` when unpinning new user turns after sealed Chat reasoning (`reasoning_content`/`reasoning`/`reasoning_details`/`thoughtSignature`/`extra_content.google.thought_signature`), unpins in `turn`/`off` intent groups, and strips foreign sealed fields on target change while keeping active tool continuations pinned. | Covered by shared Chat `proxy::intent` path, `workbuddy_history_tests`, `template_agent_matrix_tests`, and `compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`. Live native & Windows CI pending. |
| `workbuddy` | Chat Completions (`proxy::intent::execute`) | Strips reasoning from `planning_projection` when unpinning new user turns after sealed Chat reasoning (`reasoning_content`/`reasoning`/`reasoning_details`/`thoughtSignature`/`extra_content.google.thought_signature`), unpins in `turn`/`off` intent groups, and strips foreign sealed fields on target change while keeping active tool continuations pinned. | Covered by shared Chat `proxy::intent` path, `workbuddy_history_tests`, `template_agent_matrix_tests`, and `compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`. Live native & Windows CI pending. |
| `workbuddy-ai` | Chat Completions (`proxy::intent::execute`) | Strips reasoning from `planning_projection` when unpinning new user turns after sealed Chat reasoning (`reasoning_content`/`reasoning`/`reasoning_details`/`thoughtSignature`/`extra_content.google.thought_signature`), unpins in `turn`/`off` intent groups, and strips foreign sealed fields on target change while keeping active tool continuations pinned. | Covered by shared Chat `proxy::intent` path, `workbuddy_history_tests`, `template_agent_matrix_tests`, and `compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`. Live native & Windows CI pending. |
| `zcode` | Chat Completions (`proxy::intent::execute`) | Strips reasoning from `planning_projection` when unpinning new user turns after sealed Chat reasoning (`reasoning_content`/`reasoning`/`reasoning_details`/`thoughtSignature`/`extra_content.google.thought_signature`), unpins in `turn`/`off` intent groups, and strips foreign sealed fields on target change while keeping active tool continuations pinned. | Covered by shared Chat `proxy::intent` path, `workbuddy_history_tests`, `template_agent_matrix_tests`, and `compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`. Live native & Windows CI pending. |
| `opencode` | Chat Completions (`proxy::intent::execute`) | Strips reasoning from `planning_projection` when unpinning new user turns after sealed Chat reasoning (`reasoning_content`/`reasoning`/`reasoning_details`/`thoughtSignature`/`extra_content.google.thought_signature`), unpins in `turn`/`off` intent groups, and strips foreign sealed fields on target change while keeping active tool continuations pinned. | Covered by shared Chat `proxy::intent` path, `workbuddy_history_tests`, `template_agent_matrix_tests`, and `compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`. Live native & Windows CI pending. |
| `openclaw` | Chat Completions (`proxy::intent::execute`) | Strips reasoning from `planning_projection` when unpinning new user turns after sealed Chat reasoning (`reasoning_content`/`reasoning`/`reasoning_details`/`thoughtSignature`/`extra_content.google.thought_signature`), unpins in `turn`/`off` intent groups, and strips foreign sealed fields on target change while keeping active tool continuations pinned. | Covered by shared Chat `proxy::intent` path, `workbuddy_history_tests`, `template_agent_matrix_tests`, and `compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`. Live native & Windows CI pending. |
| `trae` | Chat Completions (`proxy::intent::execute`) | Strips reasoning from `planning_projection` when unpinning new user turns after sealed Chat reasoning (`reasoning_content`/`reasoning`/`reasoning_details`/`thoughtSignature`/`extra_content.google.thought_signature`), unpins in `turn`/`off` intent groups, and strips foreign sealed fields on target change while keeping active tool continuations pinned. | Covered by shared Chat `proxy::intent` path, `workbuddy_history_tests`, `template_agent_matrix_tests`, and `compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`. Live native & Windows CI pending. |
| `trae-intl` | Chat Completions (`proxy::intent::execute`) | Strips reasoning from `planning_projection` when unpinning new user turns after sealed Chat reasoning (`reasoning_content`/`reasoning`/`reasoning_details`/`thoughtSignature`/`extra_content.google.thought_signature`), unpins in `turn`/`off` intent groups, and strips foreign sealed fields on target change while keeping active tool continuations pinned. | Covered by shared Chat `proxy::intent` path, `workbuddy_history_tests`, `template_agent_matrix_tests`, and `compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`. Live native & Windows CI pending. |
| `gemini` | Gemini Native (`proxy::intent::execute`) | Unpins new user turns when only `thought` / `thoughtSignature` seals exist (`cachedContent` and id-less `functionResponse` stay pinned), stripping foreign thought parts/signatures on cross-target switch. | Covered by shared Gemini `proxy::intent` path and `tests::compaction_opaque_reasoning_stripper_covers_all_four_protocols_and_keeps_non_reasoning_opaque`. Live native & Windows CI pending. |
| `doubaowork` | Outside managed intent routing-group traffic (`doubaowork` non-grouped / `glm` inactive historical ID) | Unchanged. | Inventory review |
| `glm` | Outside managed intent routing-group traffic (`doubaowork` non-grouped / `glm` inactive historical ID) | Unchanged. | Inventory review |

## Classification deadline and hard-task fallback (2026-12-02)

For the following managed entries on macOS and Windows, new groups start with a configurable 15-second classification budget. Live routing and trials prefer the eligible Hard task rule on timeout. The routing stage labels the original turn as timed out. The matrix below lists the synthetic loopback coverage targets. Native self-tests and platform CI are pending.

The 60-second maximum applies to every executable entry below through the existing group validator and shared classifier timer. The shared editor and native Vary group import accept the same range on macOS and Windows; existing values, defaults, classifier-disabled behavior and native request/response adapters are unchanged. Synthetic verification covers the editor, import, and validation boundaries, a slow loopback trial, and live group routing with the new maximum through the listed protocol paths. Native client acceptance is tracked separately and remains unverified.

Verification on the working tree over `a50babb7` (macOS 15.3.1 arm64, Node 24.11.0, pnpm 10.12.3, Rust 1.98.1): a synthetic classifier replied after 16 seconds and matched with the 60-second budget. The loopback Agent matrix and budget validation passed. The 5,181 renderer tests passed, including cross-Agent row deduplication and mixed classification badges. Typecheck, renderer build, formatting, Cargo check, strict Clippy, and the production audit passed. The Rust library suite had 8,099 passes, 21 ignored and one installed Qoder CN codec failure; the standalone Qoder helper also reported the codec unavailable. Full Rust integration and remote cross-platform acceptance are not established.

Running every Rust integration target with `cargo test --no-fail-fast --test '*' --manifest-path src-tauri/Cargo.toml` on the same working tree yielded 164 passes and three failures in `profile_bundle`. The same three failed in a serial rerun: applying a Qwen profile rolled back, restoring its saved supplier selection failed, and applying a multi-Agent bundle failed. These assertions do not exercise the classifier deadline or the stage renderer; their underlying cause has not been established.

| Agent ID | Routing entry / protocol |
| --- | --- |
| `codex` | Responses (CLI and desktop) |
| `t3code` | Responses |
| `claude` | Anthropic Messages |
| `claude-desktop` | Anthropic Messages |
| `grokbuild` | Chat and Responses |
| `trae` | Chat and Responses |
| `trae-intl` | Chat and Responses |
| `pi` | Chat, Messages and Responses |
| `deepseek-harness` | Chat, Messages and Responses |
| `hermes` | Chat and Messages |
| `gemini` | Gemini native |
| `opencode` | Chat |
| `openclaw` | Chat |
| `workbuddy` | Chat |
| `workbuddy-ai` | Chat |
| `qoder` | Chat |
| `kimi` | Chat |
| `qwen` | Chat |
| `zcode` | Chat |
| `doubaowork` | Official-session auditing only; no managed group classifier or deadline behavior to change |
| `glm` | Inactive historical identity; no managed group classifier or deadline behavior to change |


### December 7 conversation history fixes

The list scroll control applies to every row rendered by NativeHistoryBrowser, including gateway-only rows. The following matrix identifies the native entry points targeted on macOS and Windows. Native verification and fixture verification are tracked separately.

| Agent | Native entry / runtime | History UI and verification target |
| --- | --- | --- |
| Claude Code, Codex CLI and Desktop, Grok, Pi, OMP | Existing native journals | Independent list scrolling, existing visibility policy |
| Claude Desktop / Cowork | Desktop metadata plus embedded CLI transcript | User and assistant turns from the selected session |
| DeepSeek Harness | Journal selection and reply provenance | Recorded supplier for the displayed model |
| Gemini, OpenCode, Qwen, Kimi | Granted history files or indexes | Select, hide and restore from Vary |
| ZCode, Doubao Work, Hermes, T3 Code | Granted index or journal | Select, hide and restore from Vary. Hermes supports message and activity columns and session JSON exports. |
| OpenClaw | Per-agent session store | Discover and open local conversation |
| TRAE China | Edition-specific session events | Show user turns and sort by conversation activity |
| TRAE International | Edition-specific session events and connection state | Discover sessions, verify interrupted delivery and offer to restore missing launch settings |
| WorkBuddy China, WorkBuddy International, Qoder | Existing native files or indexes | Shared list control, existing visibility policy |
| Other gateway-only identities | Gateway session rows | Shared list control |

On macOS, read-only native inspection found 5 OpenClaw sessions and 11 Hermes sessions with visible assistant replies. Claude Desktop had 41 cards across its two product profiles. All 35 transcripts containing visible assistant text yielded a reply. Five linked transcripts contained no visible assistant text, and one card had no linked transcript. DeepSeek Harness had 48 journals. Historical supplier attribution requires a named provider, a matching catalog label, a matching ledger entry or a uniquely identified completed reply in the current routing history.

The installed TRAE clients emitted recognized session inventory events for 71 CN and 9 international sessions. Their retained renderer logs contained no user task payloads or assistant text. The tests cover typed user task text on versions that emit it, log rotation and ordering without activity timestamps. Automatic retrieval of assistant replies from those installed clients remains open. The connection repair has isolated two-edition coverage. A live reconnect and Windows native verification remain pending.

Local verification of the history changes over `058aaf5b` used arm64 macOS 26.6.2, Rust 1.98.1, Node 22.22.0 and pnpm 10.12.3. Renderer type checking, formatting, the production build and all 5,430 unit tests passed. Cargo formatting, checking, strict Clippy and the integration suites passed. The final Rust library run passed 8,266 tests and ignored 35. The CI helper suites and production dependency audit passed locally. Linux and Windows CI have not been run for this working tree.

### History model labels across Agents

History cards and details resolve recorded Vary model IDs against the local model catalog. An unmapped selection keeps its original recorded ID, including its client prefix. An absent model uses the existing unknown-model state. Normal text safety checks still apply. The following entry points use the shared history display on macOS and Windows.

| Agents | History source and model identity | Verification |
| --- | --- | --- |
| Claude Desktop Code and Cowork | Session metadata, current and historical Desktop model IDs | Native-format fixtures for both entry points. The reported macOS selection matched the local routing group and Desktop model map. |
| Claude Code, Codex CLI and Desktop, Gemini, Grok | Native journals, CLI selection suffixes and Codex retained selectors | Shared native and gateway label regression for each Agent |
| OpenCode, OpenClaw, Pi, OMP, Qwen | Journals or native index, provider-qualified references | Shared native and gateway label regression for each Agent |
| Hermes, Kimi, T3 Code, ZCode | Native index or journal model field. ZCode stores the provider namespace in the selector. | Shared native and gateway regression for each Agent, plus a ZCode SQLite task fixture with current, legacy and unmapped selectors |
| Qoder, WorkBuddy China and International, DeepSeek Harness | Native session fields, catalog selectors and earlier hashed IDs | Shared native and gateway label regression for each Agent |
| TRAE China and International, Doubao Work | Available session metadata and gateway observations | Shared native and gateway label regression for each Agent |
| GLM | Inactive identity with no standalone history adapter | Inventory review |

On macOS, all seven inspected ZCode shared-catalog task records matched a saved model and supplier, including the three records with a legacy gateway suffix. All nine official-account records matched a supplier in ZCode's bundled catalog. Eleven older provider-scoped selectors had no corresponding configured supplier and kept their recorded IDs. Native Windows verification and a live selection in each other client remain pending.

The working tree based on `4ca9de08` passed the renderer build, type and format checks, 5,105 frontend tests, CI helper tests and production dependency audit on arm64 macOS 26.6.2 with Node 22.22.0 and pnpm 10.12.3. Rust 1.98.1 passed formatting, Cargo check, strict Clippy and the integration suites. The library run passed 8,271 tests and ignored 35. Linux and Windows CI results are unavailable for this revision.

### TRAE connection, local history, and conversation cost

Both TRAE editions deliver recovery requests through the existing background worker. Missing launch configuration is reported before the first provider write. The shared helper initializes independent windows concurrently and reuses ready windows until their renderer contexts clear. The disconnect outbox retains unacknowledged cleanup.

| Starting-model recovery | Native entry points and client state | Verification |
| --- | --- | --- |
| TRAE International (macOS, Windows) | Resume an enabled connection or select a model after VaryAI has restored the client's launch preferences. A delivered catalog can still require launch setup. After setup, a running client that predates the change needs a restart before it can receive the selection. | On macOS the requested model was available in the native catalog, while the new task and saved default used the previous model and the launch setting was missing. Native acceptance after the fix is pending on both platforms. |
| TRAE China (macOS, Windows) | Use the China Agent window's native model services to save the initial selection. The China IDE uses the same model service layout as the International IDE. Launch recovery uses each edition's own preferences and consent. | On macOS the requested model was selectable, the launch setting was present and the saved native default still pointed to the previous model. The installed China Agent bundle uses different model module IDs from the other three windows. A fixture covers this layout. New-task acceptance is pending on both platforms. |

The full and compact Agent connection pages use the shared Launch confirmation and desktop action for both installed TRAE editions when an enabled client is stopped. They show the stopped state without a background spinner when its connection is configured or its bridge delivery or starting-model acknowledgement is pending. A running client with a pending starting-model acknowledgement shows a static connected status. The existing platform desktop adapter opens the corresponding edition. The TRAE edition and rendering-mode matrix in `AgentConnectionsPage.test.tsx` exercises these states, confirmation and dispatch without launching a real client.

History uses the existing edition-specific connection and history grant to read local native sessions and conversation text. The helper accepts both direct and nested native history responses. It reads the user-visible summary from native `finish` and `response_to_user` replies. Offline history falls back to supported renderer log events. Replayed titles do not count as conversation activity. No native application is launched by the history reader.

| Agents | Entry point and runtime | Verification |
| --- | --- | --- |
| TRAE China, TRAE International | IDE and Agent windows, local native inventory and messages, edition-scoped bridge setup and background retry, renderer log fallback | Both-edition Rust fixtures for setup, offline cleanup, merge by session ID, and activity ordering. Native IPC fixtures for local project fallback, nested responses and failures, paginated messages, and visible replies. The updated history reader was exercised against both signed-in macOS clients. Updated Vary AI UI and native Windows acceptance remain pending. |
| Claude Code, Gemini CLI, Qwen Code, Kimi Code | Granted native transcripts and direct or managed proxy usage. When an attributable charge is absent, supported native token records and known rates provide a cost estimate. | Native-format cost fixtures test cache accounting and duplicate records. Kimi cumulative session snapshots are excluded. |
| Codex CLI and Desktop, DeepSeek Harness, WorkBuddy China and International | Existing native usage or credits, and matching gateway charges. DeepSeek Harness can also associate a completed request with a native session using its established response ownership rules. | Existing native usage fixtures, explicit-accounting regression, and gateway costs for every supported Agent. |
| Claude Desktop and Cowork, Grok, OpenCode, OpenClaw, Pi, OMP, Hermes, ZCode, Doubao Work, Qoder, T3 Code | Existing protocol and native adapters. Shared accounting uses the Agent and the validated conversation identity while forwarding keeps the client's original identity. | Cross-Agent accounting keys, conflicting or absent IDs, auxiliary requests, and current native coverage above. |
| GLM | Inactive identity without standalone history access | Inventory review |

Historical proxy entries without a uniquely attributable session or sufficient native pricing data can remain without a conversation cost. The local macOS inspection confirmed native token formats for Claude Code, Gemini, Qwen and Kimi. The updated history reader returned 10 titled sessions from TRAE International and 72 from TRAE China. The reported TRAE International session returned the original user message and one assistant reply. Older International sessions without a saved visible reply contained empty message groups or tool events. Native connection timing has not been measured.

Local verification of changes based on `b89ffe46` used arm64 macOS 26.6.2, Rust 1.98.1, Node 22.22.0 and pnpm 10.12.3. Renderer type and format checks, the build, 5,105 frontend tests, 85 TRAE helper tests, the remaining CI helper suites and the production dependency audit passed. The full Cargo suite passed with 8,275 library tests and 35 ignored. Remote CI and native Windows validation are pending.

After the TRAE Launch, stopped-state, and starting-model acknowledgement UI changes, the renderer type and format checks, production build, and all 5,115 frontend tests passed on the same host and Node toolchain.

The history response and visible reply regressions passed all 87 TRAE helper tests on the same host and Node toolchain. The updated Rust working tree passed formatting, Cargo check, strict Clippy, and the full Cargo suite (8,275 library tests passed, 35 ignored, integration tests passed).

### December 8 conversation-history retest

For a granted TRAE history page, cards still missing a model after inventory and log matching look through up to six pages of 20 local messages, newest page first. The reader accepts either a structured object or JSON text for the saved message context and the smart-selection metadata. It returns only the recorded model name or ID. An unavailable source leaves the card eligible for existing gateway evidence.

| Recorded history model (macOS and Windows) | Evidence used for a history card | Native checks |
| --- | --- | --- |
| TRAE China | Local session inventory, identified task and stream events, and model metadata on the session's own messages. | On macOS the native list returned 75 sessions without a model. Retained logs had model evidence for four December sessions and one November session. The previous message reader recovered none. Windows and post-change native UI acceptance are pending. |
| TRAE International | The same sources in the International history grant and logs. Selection changes and the current client default do not establish which model served an old conversation. | On macOS the native list returned 14 sessions without a model. Retained logs had model evidence for five December sessions. The previous message reader recovered none. Windows and post-change native UI acceptance are pending. |

The history registry contains 21 identities. Each identity uses the same search-result cards on macOS and Windows. Search highlights literal matches in titles, project paths, and displayed messages. A body-only result identifies the matched term without copying message content into the list response.

| History identities | Native entry points and behavior | Verification |
| --- | --- | --- |
| TRAE China, TRAE International | Merge global and paged local-project inventories by native ID. Use message activity or creation time for ordering. Read visible typed text blocks from IDE messages. The Agent page shows a required restart when an old instance cannot finish connecting. Initial setup runs in the background. A model change reuses a running gateway. A pending disconnect still observes whether the client has exited. | Both-edition bridge, history merge, pending setup/disconnect and Agent-page fixtures. Live connection latency and Windows client retests pending. |
| Gemini | Replay the same snapshot, replacements, patches and rewinds for journal usage as for conversation display. Apply recorded model pricing to the surviving token counts. | Journal cost regression, including cached tokens, edited token counts and a removed reply. |
| Qwen Code | Follow the active leaf's parent links after resume or rewind. Exclude artifact and managed-session side channels from leaf selection. | Synthetic rewind with a new branch and trailing artifact. Installed macOS CLI conversation replay using a loopback model. |
| Kimi Code | Use the native session-specific prompt cache identifier for accounting and redaction attribution. Check for conflicting carriers. | Installed macOS CLI initial and resumed requests checked against the native session directory. Synthetic carrier and persisted audit regressions. |
| Doubao Work | Render saved assistant Markdown, including headings, lists, emphasis and code, without fetching linked content. Task journals provide only the conversations written by agent mode. | Transcript rendering and literal search highlight fixture. Native project names, account-synced conversations, recommended prompts, archive propagation and reversible trash still require a verified account-scoped adapter. |
| Codex CLI/Desktop, Claude Code, WorkBuddy China, WorkBuddy International, DeepSeek Harness | Shared search highlighting and existing native or gateway cost attribution. | Shared history tests. The reported missing costs on individual installations need native retesting. |
| Claude Desktop/Cowork, Grok, OpenCode, OpenClaw, Hermes, Pi, oh-my-pi, Qoder CN, ZCode, T3 Code | Shared search highlighting with each existing Agent's access grant and transcript projection. | Cross-Agent history fixtures. Native search interaction was not exercised for these clients. |

The legacy GLM accounting identity has no standalone conversation browser. Desktop visual acceptance and Windows verification are pending for this revision.

On the macOS host, the two Doubao Work profiles had 10 and 16 conversation IDs in their respective account lists and only 8 and 3 matching task journals. Doubao CLI 2.39.2 documents listing active conversations and exporting one conversation. Its help does not establish access to the same desktop account or reversible native trash. No sign-in, archive or deletion was performed in that client.

The working tree based on `97b604bc63` passed renderer type checking, formatting, production build, all 5,118 frontend tests, CI helper suites (including 90 TRAE bridge tests), and the production dependency audit on arm64 macOS 26.6.2. Rust 1.98.1 passed Cargo format, check, strict Clippy and the full test command. The library suite passed 8,283 tests with 36 ignored by default. The installed Qwen and Kimi CLI replay also passed when run separately against the disposable conversations.

### December 8 reopened history reports

| Agent or entry point on macOS and Windows | History behavior | Verification scope |
| --- | --- | --- |
| Qwen Code | Read the active parent chain across bookkeeping records and use native session titles. | Qwen 0.26.0 CLI transcript replay on macOS and a branched-journal fixture. |
| OpenClaw | Discover both legacy journals and per-agent SQLite stores. Read the current window, active branch and most recent reset, including entries explicitly retained by that reset. | Fixtures for compressed events, stale projections, reset boundaries and mixed legacy/native stores. Native TUI acceptance is pending. |
| Claude Code and Claude Desktop | Loading another page expands the transcript. Empty sessions have no continue action. Cleanup indicates read-only records. | Renderer states and native storage ownership. |
| WorkBuddy China and International | Extract the authored request from its native envelope. Use per-step token totals when a priced model is available. | Both editions have fixtures for tool mirrors, prompt envelopes and billing. |
| Qoder CN, Kimi, Hermes, ZCode | Read Qoder's authored prompt, Kimi's prompt timestamp, Hermes activity and reported price, and untitled ZCode index rows. Short selection counts native prompts where reversible cleanup is supported. | Format-specific fixtures and session IDs. |
| ZCode desktop | Conversation detail and body search use the local task index and its companion CLI message database on macOS and Windows. Read visible user and assistant text from the exact indexed session. | On macOS, replaying a copy of the reported session returned the question and expected reply and excluded five injected reminders. Fixtures cover live WAL rows, message order, ID collisions, edits, reverts, deleted sessions, body search and the expanded access grant. Windows desktop verification is pending. |
| Kimi Code CLI and Desktop | On macOS and Windows, the shared gateway attributes a phone redaction to the authored prompt when Kimi appends consecutive user-role system reminders. Resent older turns do not increase the current conversation's count. | The saved 2.4.1 CLI journal and the 2.9.1 macOS CLI request both contained two trailing reminders. The installed CLI passed the loopback block, redact and alert checks. Regression fixtures verified routed audit events and the persisted conversation count. Desktop UI and native Windows acceptance are pending. |
| Doubao Work | Read timestamped requests assigned by the user to the same main task agent, including tasks with only a reply in the journal. Keep the native journal order when message alignment is ambiguous. | Main-task assignment and dialogue fixtures. Native project listing, archive propagation and account-synced history were deferred for this batch. Both local profiles had empty project snapshots. |
| Codex CLI/Desktop, Gemini, DeepSeek Harness | Known direct model aliases can resolve to their priced model when the journal records usage. | Billing fixtures. A journal with insufficient accounting evidence can still lack a price. |
| Hermes CLI | When Hermes has no recorded price, estimate the main conversation using each model's input, output and cache counters. Require the counters to add up to the session totals and every model to have a price. | All five unpriced sessions with usage in the local macOS store had matching counters. Four had a direct price match for every model. A two-model fixture covers auxiliary calls, mismatched totals and the estimate. Native Windows acceptance is pending. |
| OpenCode CLI and Desktop | Read new-format messages linked to the shared session table, including visible replies. Keep reading legacy messages for sessions without a new-format transcript. Detail and card pricing use the same source. | Confirmed the shared-header layout in macOS Desktop 1.17.15. A mixed-format fixture covers both conversation bodies, duplicate prompts, model and cost. The installed macOS CLI 1.19.5 passed an isolated import, export and history read. The reported conversation and native Windows UI still need acceptance. |
| Grok, OpenCode, Pi, oh-my-pi, T3 Code, TRAE China and International | Search opens the matching page and scrolls to the highlighted text. Short selection reports when there are no eligible records. | Shared renderer coverage. |
| Model and supplier import | Successful standalone import returns to the supplier list. CC Switch previews compare configured models with saved catalogs for the same vendor. A protocol probe alone leaves the editor clean. | Dialog, save, discard and local catalog fixtures. |
| Routing templates (shared renderer) | Close the new-route template chooser without creating a route. Member pickers disable and dim models already in the route. | Renderer fixtures cover dismissal and which models remain selectable when editing the route. |

On macOS, 11 local Doubao Work task runs had a user-owned main-agent assignment. Two journals had no user message although their assignments each contained one timestamped request. Desktop acceptance on the affected machines and Windows verification remain pending for this batch.

### Desktop history cleanup and Doubao account history

ZCode Desktop on macOS and Windows orders local tasks by their own desktop or CLI update and creation times. Rows without any of these timestamps remain undated and sort last. A list fixture covers opening a recently written shared index containing both dated and undated tasks. On the reported Mac, 24 of 54 local rows lacked all four timestamps. Native Windows UI acceptance is pending.

| Agent and entry point | Storage and UI behavior | Verification |
| --- | --- | --- |
| Claude Desktop Code, standard and third-party profiles | Cleanup archives the native card. Restore preserves its session identity and previous archive state. Purge removes the Desktop card and any matching compressed copies. Independent Claude Code project journals remain with their owner. | An isolated profile test exercises list, select, recycle, list trash, restore and purge through the public history operations. The installed macOS third-party profile contained 13 Code cards during read-only inspection. |
| Claude Desktop Cowork, standard and third-party profiles | The same actions cover the native card and its uniquely identified workspace. Short selection requires a readable branch with one user turn. Metadata alone cannot establish the turn count. | Fixtures cover archive flags, preserved fields, chat content after restore and overlapping workspace prefixes. The installed macOS third-party profile contained 29 Cowork cards. Native UI continuation and Windows acceptance remain pending. |
| Claude Desktop cloud Chat | No native Chat archive or restore operation is exposed by these local Code and Cowork sources. | Cloud Chat is outside the verified storage formats. |
| Doubao Work desktop profiles | Join local task journals with current sidebar lists by profile and conversation ID. Include device-specific cards and project names. Honor archived entries and removals from complete lists. | The macOS installation returned 28 active cards across two profiles, including 15 with only sidebar metadata. Project grouping and archive filtering use native-format fixtures. Both installed project lists were empty. |
| Doubao Work official CLI | The user can explicitly read the selected conversation through the signed-in CLI account and copy its resume command. The account must list the selected ID. Local browsing works independently. | Export and renderer fixtures cover questions, replies and explicit user initiation. Signed-in cross-device reading and continuation, and native Windows behavior, await acceptance. Reversible bulk cleanup of Doubao account sessions is pending. |

## Local Agent authentication during catalog outages (2026-12-08)

Scope: keep an existing shared Agent registration separate from catalog readiness. A failed publication must not make the old targets executable; explicit disconnect and configuration ownership failures must still revoke admission. On `/connections`, authentication errors remain identical in the client response; only private diagnostics distinguish missing registration, missing credential, credential mismatch, and registry failure. Agent settings, native process launch, picker, and UI contracts remain unchanged. TRAE editions keep their dedicated admission lifecycle; this change adds diagnostics to their shared HTTP authentication, not a TRAE recovery change. Other routing surfaces retain their own credentials and admission; the shared publication still fails closed. Native incident reproduction and acceptance are pending.

| Agent ID | Entry / native variant | Runtime and UI scope | Synthetic coverage |
| --- | --- | --- | --- |
| `claude` | Claude Code CLI; Messages | Shared lifecycle and auth diagnostics; UI unchanged | Shared lifecycle and native-protocol HTTP fixture |
| `claude-desktop` | Claude Desktop; Messages | Shared lifecycle and auth diagnostics; UI unchanged | Shared lifecycle and native-protocol HTTP fixture |
| `codex` | CLI / desktop; Responses | Separate local token/session and native worker unchanged; shared publication can be retried independently | Existing Codex HTTP and publication fixtures |
| `gemini` | Gemini CLI; Gemini native | Shared lifecycle and auth diagnostics; UI unchanged | Shared lifecycle and native-protocol HTTP fixture |
| `grokbuild` | Grok Build CLI; Chat and Responses | Shared lifecycle and auth diagnostics; UI unchanged | Shared lifecycle and Responses HTTP fixture; shared Chat regression |
| `opencode` | OpenCode CLI / desktop; Chat | Shared lifecycle and auth diagnostics; UI unchanged | Shared lifecycle and Chat HTTP fixture |
| `openclaw` | OpenClaw; Chat | Shared lifecycle and auth diagnostics; UI unchanged | Shared lifecycle and Chat HTTP fixture |
| `hermes` | Hermes CLI; Chat and Messages | Shared lifecycle and auth diagnostics; UI unchanged | Shared lifecycle and Chat HTTP fixture; shared Messages regression |
| `pi` | Pi CLI; managed Chat, Messages and Responses, plus independent Pi route | Shared lifecycle and auth diagnostics on `/connections`; dedicated Pi authentication unchanged | Shared lifecycle and Chat HTTP fixture; existing Pi and protocol fixtures |
| `workbuddy` | WorkBuddy desktop; Chat | Shared lifecycle and auth diagnostics; UI unchanged | Shared lifecycle and Chat HTTP fixture |
| `workbuddy-ai` | WorkBuddy AI desktop; Chat | Independent registration, same lifecycle and diagnostics as other shared Agents; UI unchanged | Shared lifecycle and Chat HTTP fixture |
| `qoder` | Qoder CN CLI / desktop; Chat | Shared lifecycle and auth diagnostics; UI unchanged | Shared lifecycle and Chat HTTP fixture |
| `doubaowork` | Doubao Work desktop; official-session adapter | No `/connections` registration or client-facing change | Existing dedicated route diagnostic fixture |
| `trae` | TRAE China desktop; Chat and Responses | Shared auth diagnostics only; native bridge and UI unchanged | TRAE-specific admission fixtures and shared HTTP diagnostics |
| `trae-intl` | TRAE International desktop; Chat and Responses | Shared auth diagnostics only; native bridge and UI unchanged | TRAE-specific admission fixtures and shared HTTP diagnostics |
| `kimi` | Kimi Code CLI; Chat | Shared lifecycle and auth diagnostics; UI unchanged | Shared lifecycle and Chat HTTP fixture |
| `qwen` | Qwen Code CLI; Chat | Shared lifecycle and auth diagnostics; UI unchanged | Shared lifecycle and Chat HTTP fixture |
| `zcode` | ZCode CLI / desktop; Chat | Shared lifecycle and auth diagnostics; UI unchanged | Shared lifecycle and Chat HTTP fixture |
| `deepseek-harness` | DeepSeek Harness CLI; Chat, Messages and Responses | Shared lifecycle and auth diagnostics; UI unchanged | Shared lifecycle and Chat HTTP fixture; shared Messages/Responses regressions |
| `glm` | Historical identity only | No active managed connection or client-facing change | Inventory check |
| `t3code` | T3 Code Desktop / standalone server, isolated Codex instance; Responses | Shared lifecycle and auth diagnostics; existing provider config and UI unchanged | Native-format receipt and localhost HTTP fixtures; live T3 reproduction pending |

Verification is synthetic across the portable runtime; macOS and Windows native runs are tracked separately and have not been accepted. Linux-native desktop runs are not inferred from the portable tests.

The T3 regression exercises the actual isolated configuration in a temporary home. It reproduces loss of registration on the previous implementation, then verifies HTTP 503 for discovery and generation while publication is unavailable, on-demand republication with the existing credential, and HTTP 401 after explicit disconnect. The HTTP diagnostics test covers registered credentials, missing and mismatched credentials, removed registrations, malformed requests and untrusted origins. The shared continuation fixtures cover Chat, Messages, Responses and Gemini. Both TRAE bridge test suites and the Codex publication tests passed.

Local verification used the working tree over `af5ce548` on macOS 15.3.1 arm64 with Rust 1.98.1, Node.js 24.11.0 and pnpm 10.12.3. Typecheck, renderer build, frontend formatting, 5,420 frontend unit tests, Rust formatting, Cargo check, strict Clippy and the production dependency audit passed. Development and packaging helpers, TRAE bridge, model default, Pi session, WorkBuddy credentials, Doubao check-in, Agent rewards, CI policy and shared-storage recovery checks passed. The installed Qoder CN codec test failed in both the standalone helper and Rust library. The Rust library run reported 8,256 passes, two failures and 33 ignored tests. Its other failure was the Codex replay fixture, which observed an extra `prompt_cache_key` from pre-existing working-tree changes. `cargo test --no-fail-fast` repeated those library results and reported 164 integration passes and three previously documented `profile_bundle` failures. Native T3 and other Agent acceptance on macOS and Windows, and remote Linux, Windows and macOS CI, remain pending.

### Short conversation selection

The detail header and the cleanup selector count user submissions. Assistant replies, tools and leading assistant messages add no turns. The selector operates on eligible rows in the displayed project and Agent scope. A source with an unknown count cannot contribute a match.

| Agent entry points (macOS and Windows) | Source and check |
| --- | --- |
| Claude Code, Codex CLI/Desktop, Grok Build, Pi, oh-my-pi, OpenCode CLI/Desktop | Check the native journal or database, including branch and completeness safeguards. OpenCode follows its existing CLI-dependent cleanup eligibility. |
| Claude Desktop Code and Cowork | Check the linked or embedded journal. An index-only desktop card counts as zero when no transcript or initial message is present. |
| Gemini CLI, Qwen Code | Check the active Gemini message collection or Qwen parent chain, including generated context and multipart messages. |
| WorkBuddy China and International, DeepSeek Harness | Check the complete native message journal for user-authored submissions. WorkBuddy database-only rows have no selectable transcript. |
| Kimi Code, Qoder China | Count native main-user prompt events and exclude tool results. Keep inherited or ambiguous history out of bulk selection. |
| Hermes | Check native messages in the session journal, export or SQLite database under the existing CLI-dependent cleanup policy. |
| ZCode Desktop | Check the exact native session in the companion message database. An index entry without a native session counts as zero. A failed read or a partially readable transcript has an unknown count. |
| OpenClaw, Doubao Work, TRAE China and International, T3 Code | Local history is read-only for cleanup. Gateway-only observations across all Agents count as zero for cleanup. |
| Legacy GLM | Outside the conversation history inventory. |

A read-only check of the reported macOS ZCode stores found 54 indexed local conversations. The native message records identified 14 with fewer than two user submissions and 16 with at least two. The other 24 had no matching live session in the message database and count as zero, giving 38 short local entries. Native client UI acceptance on macOS and Windows is pending.

### Kimi Code cleanup and Agent switching

| Entry point | Native storage and runtime | History UI and verification scope |
| --- | --- | --- |
| Kimi Code CLI and Desktop on macOS and Windows | A session owns one directory under its workspace. Its state file stores the native archive flag. | Single and bulk cleanup, restore by original ID and permanent removal. The installed macOS CLI 2.9.1 hid the disposable session from its active list, resumed it with the earlier prompt and reply after restore, and dropped it from both lists after purge. Desktop UI and native Windows acceptance are pending. |
| Doubao Work desktop and account CLI on macOS and Windows | Local task journals cover a subset of the synchronized account list. Several conversations share a sidebar database. | Switching here exits cleanup. Local Doubao rows keep their existing read-only status. Account cleanup is deferred. |
| Claude Code, Claude Desktop, Codex CLI/Desktop, Gemini, Grok, OpenCode, OpenClaw, Hermes, Pi, oh-my-pi, WorkBuddy China and International, Qoder, TRAE China and International, Qwen, ZCode, DeepSeek Harness, T3 Code, legacy GLM | Existing native or gateway adapters and grants. | Changing the Agent filter exits cleanup and clears the selection and pending scans. |

### Hermes redaction counts in Conversation History

| Entry point | Audit and native identifiers | Verification |
| --- | --- | --- |
| Hermes CLI local gateway, macOS and Windows | The gateway can send its declared CLI cache scope for a local direct chat. Match the scope derived from the owning native session to an existing audit finding. | A read-only comparison on macOS matched one existing finding to the reported conversation and zero to its neighboring conversation. Native Windows acceptance is pending. |
| Other Hermes transports and all other history Agents listed above | Existing explicit native identity and consented turn matching. | Shared history fixtures. |
