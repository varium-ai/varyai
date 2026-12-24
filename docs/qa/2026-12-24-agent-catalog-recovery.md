# Agent catalog recovery and loopback routing

Pre-implementation inventory: `src/config/appConfig.tsx`, `agent_connections::APPS`,
`agent_clients::APPS`, the TRAE edition registry and `varyai-agent-spec`. The same
admission rules apply on macOS and Windows. Native runs are separate from fixtures.

- R: receipt-backed `/connections/<agent>` credentials. Preserve already admitted
  credentials during temporary projection failure, never grant from an invalid
  receipt. Re-read on retry; explicit disconnect and security refusal take precedence.
- D: verified Vary desktop launch/restart. Only new child processes can inherit
  additional loopback exclusions. Do not edit system proxy settings.
- C: Vary-launched CLI resume. Independently launched terminals do not inherit
  the parent process environment. Native environment fields are listed separately.
- UI: existing connection controls; distinguish pending projection from invalid
  credentials. Diagnostics must not expose any credential or client payload.

| Agent / edition | Entry and native adapter | Recovery / bypass | UI / verification plan |
| --- | --- | --- | --- |
| Claude Code | Messages, settings env | R, C, env | Switch, receipt and env tests |
| Claude Desktop | Desktop Messages profile | R, D | Keep ownership conflict, receipt tests |
| Codex CLI / Desktop | Intent, native, temporary Responses | Dedicated menu recovery, D, C | Menu state, expiry and disconnect tests |
| Gemini CLI | Gemini API, dotenv | R, env | Switch, receipt and env tests |
| Grok Build | Chat / Responses TOML | R, C | Switch, receipt tests |
| OpenCode CLI / Desktop | Native provider JSONC | R, C | Switch, receipt tests |
| OpenClaw | Native provider, env.vars | R, env | Switch, receipt tests |
| Hermes CLI / Desktop | YAML profiles | R, D | Switch, receipt tests |
| Pi | Native provider / legacy gateway | R, C, dedicated gateway | Switch, receipt and disable tests |
| WorkBuddy CN | Desktop catalog | R, D | Switch, receipt and launch tests |
| WorkBuddy AI | International desktop catalog | R, D | Switch, receipt and launch tests |
| Qoder CN | Desktop provider | R, D | Switch, receipt and launch tests |
| Doubao Work | Official, audit only | No shared token or model route | Audit status, exclusion |
| TRAE CN | Local bridge | Acknowledged outbox, D | Bridge status, offline and revoke tests |
| TRAE international | Separate bridge | Acknowledged outbox, D | Bridge status, offline and revoke tests |
| Kimi Code | CLI / Desktop TOML | R, D | Switch, receipt and launch tests |
| Qwen Code | CLI JSON | R | Switch, receipt tests |
| ZCode | Desktop provider | R, D | Switch, receipt and launch tests |
| DeepSeek Harness | Profile / credential store | R, D | Switch, receipt and launch tests |
| T3 Code | Desktop Codex driver + isolated TOML | R, D, instance env | Switch, HTTP recovery and environment tests |
| BosAgent legacy / CN / global | Runtime profile / blob registry | R, D | Switch, receipt and edition tests |
| GLM | Legacy gateway identity | No shared connection | No management switch |
| OMP | History only | No shared connection | No routing switch |

Native acceptance pending on macOS and Windows for each applicable row.

## Implementation and limits

The shared scheduler separates projection health from credential admission.
A private receipt must still identify the same owner and key. No failed attempt
installs a key. A missing, malformed or changed receipt, ownership conflict or
explicit disconnect closes admission. A delayed attempt rechecks the switch,
shutdown state and freshest receipt and catalog; it never uses a saved menu as
a fallback. Global publication and per-client retries have bounded backoff.
A new edit can request another delivery after exhaustion. Codex retains its
own menu and temporary-session rules. TRAE keeps separate acknowledged outboxes
and existing two-second workers, including offline cleanup and consent checks.

Bypass injection is restricted to transports with an environment channel:
T3's isolated Codex driver, Claude Code settings, Gemini dotenv, OpenClaw
`env.vars`, direct desktop executable launches and the model-control helper,
plus supported terminal resume commands and temporary Codex commands. The
macOS launcher uses `open --env`; verified Windows executables use per-process
environment variables. Store app activation via Explorer and URL handoffs do
not supply a per-process environment. Vary AI cannot change exclusions inside
already running or independently launched clients. For clients without native
environment fields (including Qwen CLI), preserve the user's shell and use the
explicit system proxy guidance instead of writing unsupported provider keys.
Doubao audit traffic does not use a managed model endpoint.

## Verification

Working tree over `2da8f39f3`; macOS 15.3.1 arm64, Rust/Cargo 1.98.1,
Node 24.11.0, pnpm 10.12.3. Rust commands use `--manifest-path src-tauri/Cargo.toml`.

- Red: a transient T3 file parse failure revoked the in-memory registration;
  a later matrix case also identified a Claude Desktop partial file being
  treated as an ownership conflict. The T3 environment and pending-switch
  regressions also failed before their changes.
- `cargo test --test catalog_recovery`: synthetic native projections for all
  17 receipt-managed clients on macOS; partial writes, empty catalog, recovery
  without new edits, stable credentials, invalid receipt rejection and wrong-key
  rejection. T3 also covers unchanged request/response data, security and
  catalog 503s without upstream attempts, explicit revocation during backoff
  and a controlled empty-503 proxy versus a direct loopback route using both
  projected bypass names. The Linux fixture follows the platform's existing
  Claude Desktop exclusion. This is not a live Xray or T3 self-test.
- `cargo test --test connection_lifecycle_tests`, focused diagnostic, launch,
  T3, grant and UI tests; `pnpm typecheck`, `pnpm format:check`,
  `pnpm build:renderer`, `pnpm test:unit` (5,341), `pnpm audit --prod`, CI
  helpers and the shared storage recovery script passed.
- `cargo fmt --all --check`, `cargo check`, `cargo clippy --workspace -- -D warnings`,
  `cargo test --lib`, `cargo test` including the full integration suite, and offline `cargo xwin check --target x86_64-pc-windows-msvc`
  (also with `--tests`) passed. Cross-compilation is not Windows execution.
  No remote CI or live client acceptance is claimed for this working tree.
