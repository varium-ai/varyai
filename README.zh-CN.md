<div align="center">
  <img src="docs/assets/readme-banner.png" alt="Vary AI 本地 AI 编程网关横幅" width="100%" />

  <h1>Vary AI</h1>

  <p><strong>面向 AI 编程工具的开源本地桌面网关与安全控制平面</strong></p>
  <p>
    在 <code>127.0.0.1:15722</code> 通过四协议本地网关统一接管 16+ 款主流 AI 编程工具——内置本地出站 DLP 脱敏、工具调用风险观测、9 策略 429 自动容灾与系统托盘一键切场景。
  </p>

  <p>
    <a href="README.md">English</a> | <strong>简体中文</strong>
  </p>

  <p>
    <a href="https://www.varyai.net/zh/">中文官网</a> •
    <a href="https://www.varyai.net/">English Website</a> •
    <a href="https://www.varyai.net/zh/tools/api-endpoint-checker/">免费在线 API 端点检测器</a> •
    <a href="https://www.varyai.net/alternatives/cc-switch/">CC Switch 替代对比</a> •
    <a href="https://www.varyai.net/docs">在线文档</a>
  </p>

  <p>
    <a href="https://github.com/varium-ai/varyai/releases"><img src="https://img.shields.io/github/v/release/varium-ai/varyai?style=flat-square" alt="最新版本" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/github/license/varium-ai/varyai?style=flat-square" alt="MIT 许可证" /></a>
    <img src="https://img.shields.io/badge/Platform-macOS%20%7C%20Windows%20(Linux%3A%20%E6%BA%90%E7%A0%81%E6%9E%84%E5%BB%BA)-blue?style=flat-square" alt="支持平台" />
    <img src="https://img.shields.io/badge/%E6%9C%AC%E6%9C%BA%E5%9B%9E%E7%8E%AF%E7%BD%91%E5%85%B3-127.0.0.1%3A15722-green?style=flat-square" alt="本机回环网关" />
  </p>

  <p>
    <a href="#-30-秒快速上手">快速上手</a> •
    <a href="#-核心特性">核心特性</a> •
    <a href="#-支持的-ai-工具16-集成">支持工具</a> •
    <a href="#-本地优先架构与隐私边界">安全与隐私边界</a> •
    <a href="#-从源码构建">开发构建</a> •
    <a href="docs/README.md">仓库文档</a>
  </p>
</div>

---

## ⚡ 为什么选择 Vary AI？

如果你同时在使用 **Claude Code、OpenAI Codex CLI、Gemini CLI、OpenCode、TRAE** 等 AI 编程工具，大概率每天都在经历这些痛点：

- **配置高度分裂**：不得不在五六个工具的 JSON / TOML 文件里反复复制粘贴 API Key 和 Base URL。
- **协议互不兼容**：想在 Claude Code 或 Codex 里调用 DeepSeek、Gemini、Ollama 或自定义 OpenAI 兼容渠道，却频繁遭遇 HTTP 400 / 404 接口协议报错。
- **限流中断与密钥泄露焦虑**：重构中途遇上 HTTP 429 限流被迫停工，或担心 `.env` 密钥、私钥、数据库连接串被自动夹带进出站提示词。

**Vary AI 用一款轻量级原生桌面应用（Rust + Tauri）解决这些问题——严格监听本机回环地址 `127.0.0.1:15722`，纯自备 Key（BYOK）零差价，没有任何 Vary AI 云端中继服务器。**

---

## ✨ 核心特性

### 1. 🔀 四协议本地网关（16 向全互通）

让**任意供应商的模型都能跑在任意 Agent 上**。Vary AI 在本机回环地址启动本地网关，透明完成四大主流大模型协议的双向互转：

| 客户端协议 \ 上游供应商协议 | Anthropic Messages | OpenAI Chat Completions | OpenAI Responses API | Gemini Native (`generateContent`) |
| :-------------------------- | :----------------: | :---------------------: | :------------------: | :-------------------------------: |
| **Anthropic Messages**      |      原生直连      |           ✅            |          ✅          |                ✅                 |
| **OpenAI Chat Completions** |         ✅         |        原生直连         |          ✅          |                ✅                 |
| **OpenAI Responses API**    |         ✅         |           ✅            |       原生直连       |                ✅                 |
| **Gemini Native**           |         ✅         |           ✅            |          ✅          |             原生直连              |

- 完整支持流式 SSE、多模态图片输入、并行工具调用（Parallel Tool Calls）与推理深度（Reasoning / Thinking）控制。
- **一键配置探测**：自动拉取上游模型目录并探测真实协议兼容性，告别盲猜接口后缀。
- **免费排错工具与实战指南**：免登录、免上传 Key 在浏览器本地校验接口路径：[免费在线 API 端点检测器](https://www.varyai.net/zh/tools/api-endpoint-checker/)；另可参考 [Claude Code 接自定义 API 指南](https://www.varyai.net/guides/claude-code-custom-api/) 与 [Codex CLI 自定义供应商指南](https://www.varyai.net/guides/codex-cli-custom-provider/)。

### 2. 🛡️ 本地出站 DLP 脱敏与工具风险观测

在网关路由请求离开 `127.0.0.1` 发往你所选的上游模型服务商之前，先在本地完成敏感凭证检查：

- **出站 DLP 脱敏与告警**：针对经过本地 HTTP 网关路由的请求，内置 **9 条默认激活规则**（私钥头、GitHub/AWS/OpenAI/Anthropic 密钥、带密码数据库连接串、内网 IP 与身份证/手机号）以及 **21 条可选目录规则**，支持按规则配置 **脱敏（Redact）/ 告警（Alert）/ 放行（Allow）**，并自带离线测试沙盒。
- **可选工具调用风险观测**：默认关闭；开启后通过 **6 条内置规则** 在 **安全中心（Security Center）** 异步记录高危删除命令与远程脚本执行链（定位为辅助审计观测，并非命令执行拦截器）。
- 完整安全与防护边界说明：[本地出站 DLP 安全架构](https://www.varyai.net/security/local-dlp-for-ai-coding/)。

<div align="center">
  <img src="docs/screenshots/security-events-demo.jpg" width="48%" alt="Vary AI 本地安全中心事件记录" />
  <img src="docs/screenshots/tool-risk-policies.jpg" width="48%" alt="Vary AI 工具调用风险观测策略" />
</div>

### 3. 🧠 智能路由、429 自动容灾与预算控制

- **路由组与 9 种调度策略**：自由编排供应商与多账号池，支持异常自动熔断、故障转移（Failover）与负载轮询，无感吸收 HTTP 429 限流（详见 [429 限流容灾指南](https://www.varyai.net/guides/claude-code-429-failover/)）。
- **本地网关密钥与配额**：按 Agent 签发本地网关 Key，强制执行 **Token 用量预算** 与 **模型白名单**。
- **统一用量与缓存面板**：在本机 SQLite 中汇总统计所有 Agent 的 Token 消耗、缓存命中率、请求日志与估算费用。

<div align="center">
  <img src="docs/screenshots/usage-demo.jpg" width="48%" alt="Vary AI 本地用量与成本统计面板" />
  <img src="docs/screenshots/detection-rules.jpg" width="48%" alt="Vary AI 出站敏感信息检测规则" />
</div>

### 4. 🎛️ 多 Agent 统一管理与原生托盘面板

- **跨工具场景配置（Profile Bundles）**：一键在多个 Agent 间整体切换工作流（如“深度架构攻坚 / 日常轻量省钱”），支持配置 Diff 预览与随时撤回。
- **统一管理 MCP、Skills 与 Prompts**：在一个界面内集中维护 MCP 服务、Skills、系统提示词以及历史会话记录。
- **原生托盘快捷面板（Quick Panel）**：无需打开主窗口，直接从菜单栏 / 系统托盘快速切模型、看实时路由状态和最新安全事件。
- **多语言界面**：内置简体中文、English、日本語与繁體中文。

---

## 🤖 支持的 AI 工具（16+ 集成）

| 类别                   | 已支持客户端                                                                                            |
| :--------------------- | :------------------------------------------------------------------------------------------------------ |
| **CLI 与终端 Agent**   | Claude Code, Codex, Gemini CLI, OpenCode, OpenClaw, Grok Build, Hermes, Pi, Kimi Code, Qwen Code, ZCode |
| **桌面端与 IDE Agent** | Claude Desktop (macOS / Windows), TRAE CN, Qoder CN, WorkBuddy, DoubaoWork（仅审计）, T3Code            |

> **30 秒零门槛迁移**：如果你已经在用 **Claude Code、Codex、OpenCode、CC Switch 或 Magpie**，首次启动引导支持一键导入现有供应商与密钥，绝不覆盖未托管的原生配置。详细对比请参阅 [CC Switch 替代对比页](https://www.varyai.net/alternatives/cc-switch/)。

---

## 🚀 30 秒快速上手

1. **下载安装**：前往 [GitHub Releases](https://github.com/varium-ai/varyai/releases) 或 [Vary AI 中文官网](https://www.varyai.net/zh/) 下载 **macOS**（Apple Silicon & Intel 通用版）或 **Windows**（x64）官方安装包（Linux 用户请参考下方[从源码构建](#-从源码构建)）。
2. **一键导入**：通过首次启动向导自动导入现有的供应商配置与 API Key。
3. **开启路由**：为已检测到的 Agent 打开本地路由开关——Vary AI 会安全写入配置，并支持随时一键**断开并还原**原始直连设置。

更多客户端实操指南可访问 [在线文档中心](https://www.varyai.net/docs)（[Claude Code](https://www.varyai.net/docs/claude-code)、[Codex](https://www.varyai.net/docs/codex)、[Gemini CLI](https://www.varyai.net/docs/gemini-cli)、[TRAE](https://www.varyai.net/docs/trae)、[OpenCode](https://www.varyai.net/docs/opencode)），或查阅仓内文档：[新手引导](docs/guides/onboarding.md)、[供应商路由指南](docs/guides/provider-routing.md)、[跨 Agent 配置方案](docs/guides/profiles.md) 与 [网关密钥管理](docs/guides/gateway-keys.md)。

---

## 🔒 本地优先架构与隐私边界

- **严格回环监听**：本地网关仅绑定 `127.0.0.1`（默认端口 `15722`）。你的提示词、源代码与 API Key 直接由本机发往你配置的上游模型服务商，不经过任何 Vary AI 云端中继服务器。
- **清晰透明的检查边界**：出站 DLP 仅适用于经本地 HTTP 网关路由的请求（TRAE CN 等支持的桌面 IDE 走本机消息连接审计）；模型返回正文不在检测范围内，工具调用风控规则属于异步观测辅助，不承诺阻断执行或覆盖全部泄露场景。
- **本地存储与隐私控制**：所有配置、用量统计与安全事件均保存在本地 SQLite 数据库中，可选开启由你自己掌控的 WebDAV 或 S3 同步。应用默认开启的轻量匿名安装/更新统计不包含任何提示词、代码或密钥，可随时在 **设置 → 通用 → 隐私** 中一键关闭。
- **安全可恢复**：完整保留客户端原有未托管配置，支持一键断开与配置无损回滚。

了解安全模型的技术细节，请参阅 [安全架构文档](docs/architecture/security-audit.md) 与 [SECURITY.md](SECURITY.md)。

---

## 🗺️ 路线图与实验性功能

我们正在持续开发并严格验证下一阶段本地网关能力：

- **意图路由（Intent-Based Routing）**：根据对话任务意图自动将新轮次分发至最合适的模型，同时严格保持工具调用的上下文连续性。
- **本地可逆 DLP 脱敏（Reversible Tokenization）**：在受支持的 Codex 工作流中探索安全可控的本地占位符还原机制。

---

## 🛠️ 从源码构建

### 环境要求

- **Node.js** 与 **pnpm**
- **Rust** 工具链（版本要求见 `rust-toolchain.toml`）
- 对应平台的 Tauri 构建依赖（详见 [开发指南](docs/development.md)）

### 运行与验证

```bash
# 安装前端依赖
pnpm install

# 启动桌面端开发模式
pnpm dev

# 运行前后端检查与单元测试
pnpm typecheck
pnpm test:unit
cargo check --manifest-path src-tauri/Cargo.toml
cargo test --lib --manifest-path src-tauri/Cargo.toml
```

各平台本地打包指引（含 Linux 源码构建说明）与贡献规范请参阅 [docs/development.md](docs/development.md) 与 [CONTRIBUTING.md](CONTRIBUTING.md)。

---

## 📄 开源协议

Vary AI 基于 **MIT 许可证（MIT License）** 开源，详见 [LICENSE](LICENSE)。
