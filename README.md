<div align="center">
  <img src="docs/assets/readme-banner.png" alt="Vary AI Local AI Coding Gateway Banner" width="100%" />

  <h1>Vary AI</h1>

  <p><strong>The Local AI Coding Gateway &amp; Security Control Plane for All Your Coding Agents.</strong></p>
  <p>
    Route any model to 16+ AI coding tools on <code>127.0.0.1:15722</code> via a 4-protocol local gateway—with outbound DLP redaction, tool-risk observation, 429 auto-failover, and one-click profile switching.
  </p>

  <p>
    <strong>English</strong> | <a href="README.zh-CN.md">简体中文</a>
  </p>

  <p>
    <a href="https://www.varyai.net/">Official Website</a> •
    <a href="https://www.varyai.net/zh/">中文官网</a> •
    <a href="https://www.varyai.net/tools/api-endpoint-checker/">Free API Endpoint Checker</a> •
    <a href="https://www.varyai.net/alternatives/cc-switch/">CC Switch Alternative</a> •
    <a href="https://www.varyai.net/docs">Documentation</a>
  </p>

  <p>
    <a href="https://github.com/varium-ai/varyai/releases"><img src="https://img.shields.io/github/v/release/varium-ai/varyai?style=flat-square" alt="Latest Release" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/github/license/varium-ai/varyai?style=flat-square" alt="MIT License" /></a>
    <img src="https://img.shields.io/badge/Platform-macOS%20%7C%20Windows%20(Linux%3A%20Source)-blue?style=flat-square" alt="Supported Platforms" />
    <img src="https://img.shields.io/badge/Loopback%20Gateway-127.0.0.1%3A15722-green?style=flat-square" alt="Loopback Gateway" />
  </p>

  <p>
    <a href="#-quick-start">Quick Start</a> •
    <a href="#-key-features">Features</a> •
    <a href="#-supported-agents-16-integrations">Supported Agents</a> •
    <a href="#-local-first--privacy-boundaries">Security &amp; Privacy</a> •
    <a href="#-develop-from-source">Development</a> •
    <a href="docs/README.md">Repo Docs</a>
  </p>
</div>

---

## ⚡ Why Vary AI?

If you work with **Claude Code, OpenAI Codex CLI, Gemini CLI, OpenCode, TRAE**, or other AI coding tools, you probably run into the same friction every day:

- **Config sprawl**: Editing JSON/TOML files and pasting API keys across half a dozen tools.
- **Protocol lock-in**: Running DeepSeek, Gemini, Ollama, or custom OpenAI-compatible relays inside Claude Code or Codex, only to hit HTTP 400 / 404 wire-protocol mismatches.
- **Rate limits & secret exposure**: Hitting HTTP 429 mid-refactor, or worrying about `.env` secrets, private keys, or database credentials slipping into outbound prompts.

**Vary AI solves this with a single, lightweight native desktop app (Rust + Tauri) listening strictly on loopback (`127.0.0.1:15722`)—pure BYOK with 0% token markup and zero Vary AI cloud relay servers.**

---

## ✨ Key Features

### 1. 🔀 4-Protocol Local Gateway (16-Way Translation)

Use **any provider with any agent**. Vary AI runs a local loopback gateway that transparently translates between all four major LLM protocols:

| Client \ Upstream           | Anthropic Messages | OpenAI Chat Completions | OpenAI Responses API | Gemini Native (`generateContent`) |
| :-------------------------- | :----------------: | :---------------------: | :------------------: | :-------------------------------: |
| **Anthropic Messages**      |       Native       |           ✅            |          ✅          |                ✅                 |
| **OpenAI Chat Completions** |         ✅         |         Native          |          ✅          |                ✅                 |
| **OpenAI Responses API**    |         ✅         |           ✅            |        Native        |                ✅                 |
| **Gemini Native**           |         ✅         |           ✅            |          ✅          |              Native               |

- Preserves streaming SSE, multimodal images, parallel tool calls, and reasoning/thinking budgets.
- **One-Click Endpoint Detection**: Automatically fetches model catalogs and probes upstream protocol compatibility so you don't have to guess suffixes.
- **Helpful Guides & Free Tool**: Validate provider URLs locally in your browser with the [Free API Endpoint Checker](https://www.varyai.net/tools/api-endpoint-checker/), or follow the [Claude Code Custom API Guide](https://www.varyai.net/guides/claude-code-custom-api/) and [Codex CLI Custom Provider Guide](https://www.varyai.net/guides/codex-cli-custom-provider/).

### 2. 🛡️ Local Outbound DLP & Tool-Risk Observation

Inspect gateway-routed requests locally before they leave `127.0.0.1` for your chosen upstream model provider:

- **Outbound DLP Redaction & Alerts**: For traffic routed through the local HTTP gateway, Vary AI ships with **9 default-active rules** (private key headers, GitHub/AWS/OpenAI/Anthropic keys, password-bearing database URIs, private IPs, and PII) plus **21 optional rules** with configurable **Redact / Alert / Allow** policies and an offline rule sandbox.
- **Optional Tool-Risk Observation**: Off by default; when enabled, **6 built-in rules** asynchronously record proposed high-risk shell/file operations in the **Security Center** as an observation and audit aid (not a command execution blocker).
- Read the full [Local DLP Security & Boundaries Guide](https://www.varyai.net/security/local-dlp-for-ai-coding/).

<div align="center">
  <img src="docs/screenshots/security-events-demo.jpg" width="48%" alt="Vary AI Local Security Center Events" />
  <img src="docs/screenshots/tool-risk-policies.jpg" width="48%" alt="Vary AI Tool-Risk Observation Policies" />
</div>

### 3. 🧠 Smart Routing, 429 Failover & Local Budgets

- **Routing Groups & 9 Failover Strategies**: Pool providers and accounts with automatic circuit breaking, round-robin load balancing, and instant backup fallback to absorb HTTP 429 rate limits ([429 Failover Guide](https://www.varyai.net/guides/claude-code-429-failover/)).
- **Gateway Keys & Quotas**: Issue local gateway keys with strict **token budgets** and **model allowlists** per agent.
- **Local Usage & Cache Analytics**: Track token consumption, prompt cache hit rates, request logs, and estimated costs across all agents in local SQLite.

<div align="center">
  <img src="docs/screenshots/usage-demo.jpg" width="48%" alt="Vary AI Local Usage and Cost Dashboard" />
  <img src="docs/screenshots/detection-rules.jpg" width="48%" alt="Vary AI Outbound DLP Detection Rules" />
</div>

### 4. 🎛️ Multi-Agent Hub & System Tray Quick Panel

- **Cross-Agent Profiles (Bundles)**: Switch your entire workspace (e.g., _Deep Architecture_ vs. _Fast & Lean_) across multiple agents at once, with diff previews and one-click rollback.
- **Unified MCP, Skills & Prompts**: Manage MCP servers, Skills, system prompts, and session histories from a single desktop interface.
- **System Tray Quick Panel**: Switch models, inspect live routing status, and review security events directly from your menu bar / system tray without opening the main window.
- **Multi-Language UI**: Built-in support for English, 简体中文, 日本語, and 繁體中文.

---

## 🤖 Supported Agents (16+ Integrations)

| Category                  | Supported Tools                                                                                         |
| :------------------------ | :------------------------------------------------------------------------------------------------------ |
| **CLI & Terminal Agents** | Claude Code, Codex, Gemini CLI, OpenCode, OpenClaw, Grok Build, Hermes, Pi, Kimi Code, Qwen Code, ZCode |
| **Desktop & IDE Agents**  | Claude Desktop (macOS / Windows), TRAE CN, Qoder CN, WorkBuddy, DoubaoWork (Audit-only), T3Code         |

> **30-Second Zero-Friction Migration**: Already using **Claude Code, Codex, OpenCode, CC Switch, or Magpie**? Import your existing providers and keys in one click during onboarding—without overwriting unmanaged native fields. See the full comparison on our [CC Switch Alternative page](https://www.varyai.net/alternatives/cc-switch/).

---

## 🚀 Quick Start

1. **Download** the official installer for **macOS** (Apple Silicon & Intel) or **Windows** (x64) from [GitHub Releases](https://github.com/varium-ai/varyai/releases) or [www.varyai.net](https://www.varyai.net/) *(Linux users can [build from source](#-develop-from-source))*.
2. **Import** your existing providers and API keys automatically via the Onboarding Wizard.
3. **Toggle On** local routing for any detected agent—Vary AI applies the configuration safely and lets you **Disconnect & Restore** your original native settings at any time.

For step-by-step client walkthroughs, visit the [Online Documentation](https://www.varyai.net/docs) ([Claude Code](https://www.varyai.net/docs/claude-code), [Codex](https://www.varyai.net/docs/codex), [Gemini CLI](https://www.varyai.net/docs/gemini-cli), [TRAE](https://www.varyai.net/docs/trae), [OpenCode](https://www.varyai.net/docs/opencode)) or browse the in-repo guides: [Onboarding Guide](docs/guides/onboarding.md), [Provider Routing Guide](docs/guides/provider-routing.md), [Cross-Agent Profiles](docs/guides/profiles.md), and [Gateway Keys](docs/guides/gateway-keys.md).

---

## 🔒 Local-First & Privacy Boundaries

- **Loopback-Only Gateway**: Binds strictly to `127.0.0.1` (default port `15722`). Prompts, source code, and API keys go directly from your machine to your configured upstream model providers—never through any Vary AI cloud relay server.
- **Explicit Inspection Scope**: Outbound DLP inspection applies only to traffic routed through the local HTTP gateway (with local message connection inspection for supported desktop IDEs such as TRAE CN). Model responses are outside inspection scope, and tool-risk rules are an observation aid rather than an execution blocker.
- **Local Storage & Transparent Controls**: Configurations, usage statistics, and security events stay in local SQLite databases, with optional user-controlled WebDAV or S3 sync. Optional anonymous install/update statistics exclude prompts, code, and keys and can be turned off anytime in **Settings → General → Privacy**.
- **Safe Recovery**: Vary AI preserves unmanaged native configurations and supports one-click disconnect and rollback.

For technical details on our security model, read [Security Architecture](docs/architecture/security-audit.md) and [SECURITY.md](SECURITY.md).

---

## 🗺️ Roadmap & Experimental

We are actively building and validating the next wave of local gateway capabilities:

- **Intent-Based Routing**: Automatically route turns to the right model based on task intent while preserving tool-call continuity.
- **Reversible Local DLP Tokenization**: Exploring safe local placeholder restoration for supported Codex workflows.

---

## 🛠️ Develop from Source

### Prerequisites

- **Node.js** & **pnpm**
- **Rust** toolchain (see `rust-toolchain.toml`)
- Platform-specific Tauri build dependencies (see [Development Guide](docs/development.md))

### Run & Verify

```bash
# Install dependencies
pnpm install

# Start desktop app in development mode
pnpm dev

# Run frontend & backend checks
pnpm typecheck
pnpm test:unit
cargo check --manifest-path src-tauri/Cargo.toml
cargo test --lib --manifest-path src-tauri/Cargo.toml
```

See [docs/development.md](docs/development.md) and [CONTRIBUTING.md](CONTRIBUTING.md) for platform build instructions (including Linux builds) and contribution guidelines.

---

## 📄 License

Vary AI is open-source software licensed under the **MIT License**. See [LICENSE](LICENSE) for details.
