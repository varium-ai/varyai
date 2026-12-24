# Vary AI documentation

## Use the application

- [Usage guide](usage.md)
- [First-run connection guide](guides/onboarding.md)
- [Agent updates and background progress](guides/agent-updates.md)
- [Default models for Agents](guides/agent-default-models.md)
- [Agent configuration freshness](guides/agent-configuration-freshness.md)
- [T3 Code integration](guides/t3code.md)
- [BosAgent integration](guides/bosagent.md)
- [Provider setup and local routing](guides/provider-routing.md)
- [Subscription accounts and provider execution](guides/subscription-providers.md)
- [Global upstreams and routing groups](guides/intent-routing.md)
- [Routing page and live observations](architecture/routing-observations.md)
- [Codex model catalogs](guides/codex-model-catalog.md)
- [Qoder integration](guides/qoder.md)
- [WorkBuddy integration](guides/workbuddy.md)
- [Doubao Work integration](guides/doubao-work.md)
- [DeepSeek Harness Desktop integration](guides/deepseek-harness.md)
- [Daily rewards and account selection](guides/daily-checkin.md)
- [Multi-client profiles](guides/profiles.md)
- [Gateway keys and token budgets](guides/gateway-keys.md)
- [Local gateway and VPN bypass](guides/proxy-configs/README.md)
- [Provider preset requests](guides/provider-preset-requests.md)
- [Troubleshooting](troubleshooting.md)
- [Data and network behavior](data-and-network.md)

## Develop and build

- [Development](development.md)
- [Contributing](../CONTRIBUTING.md)
- [Local macOS builds](guides/local-macos-build.md)
- [Local Windows builds](guides/local-windows-build.md)
- [Local Linux builds](guides/local-linux-build.md)
- [Release distribution](guides/release-distribution.md)

## Implementation references

- [Protocol conversion and the shared IR](architecture/protocol-conversion.md)
- [DLP architecture](architecture/security-audit.md)
- [Tool observations and risk evaluation](architecture/tool-risk.md)
- [Independent storage, recovery and backups](architecture/storage.md)
- [Storage isolation design and shared-file inventory](design/varyai-storage-isolation.md)
- [Upstream provenance](upstream-provenance.md)
- [Security policy](../SECURITY.md)
- [Synthetic security sandbox testing guide](guides/security-testing-guide.md)

## Design specifications (not release promises)

- [Software architecture optimization plan](design/architecture-optimization-plan.md)
- [Agent plugin architecture (RFC)](design/agent-plugin-architecture.md) — [Incremental migration plan](design/agent-plugin-migration-plan.md)
- [Sessions: final implementation plan](design/sessions-execution-plan.md) — [Magpie source analysis and per-Agent matrix](research/magpie-session-sources.md)
- [Multi-agent profiles](design/profile-schemes.md)
- [Unified Security Events](design/security-events-unified-entry-spec.md)
- [Reversible DLP tokenization proposal — not implemented](design/security-dlp-reversible-tokenization-spec.md)

## Messaging and research (review before external use)

- [Qualified security features brief](marketing/security-features.md)
- [VaryAI and bos-api commercialization proposal](marketing/varyai-bos-api-commercialization-proposal.md)
- [aaPanel business model research](research/aapanel-ai-products-business-model-research.md)

Implementation references and the testing guide describe current source, not a certified release. Design, messaging and research separate proposals and unverified hypotheses from current behavior. Historical CC Switch manuals and release notes remain in retained upstream Git history. Runtime localization remains available independently of documentation language.

## Routing workspace

- [Intent recognition design](design/intent-routing.md)
- [Shared catalog and Agent connections](architecture/shared-catalog.md)
- [Routing observations](architecture/routing-observations.md)
