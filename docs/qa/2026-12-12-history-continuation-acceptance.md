# Continue conversation acceptance

Baseline: 228284d665780fc2b9621e22ec467ba7e9894226. Inventory recorded before
implementation from APP_IDS, backend Agent::ALL and continuation registries.
The user requests checking every action shown under Continue conversation for
every Agent, diagnosing and fixing failures. Native desktop/CLI and editions
must be recorded separately; macOS results do not imply Windows/Linux acceptance.
No unavailable client counts as accepted. Do not send model prompts or copy a
conversation to a target until the specific action is being tested.

| Agent | Entry / adapter | Current surface and verification work | Status |
| --- | --- | --- | --- |
| `claude` | CLI; Messages | Native resume, command copy, terminal and five conversion targets | Command/source audit and isolated conversion passed; native GUI limitations below |
| `codex` | CLI/Desktop; Responses | Native resume, indexed desktop URL, copy, terminal and five conversion targets | Command/source audit and isolated conversion passed; native GUI limitations below |
| `opencode` | CLI/Desktop; native SQLite importer | CLI session resume and five conversion targets; desktop-specific deep link absent | Command/source audit and isolated conversion passed; native GUI limitations below |
| `grokbuild` | CLI; native journal | CLI resume and five conversion targets | Command/source audit and isolated conversion passed; native GUI limitations below |
| `pi` | CLI; native journal | CLI file resume and five conversion targets | Command/source audit and isolated conversion passed; native GUI limitations below |
| `omp` | External CLI; separate grant/root | CLI file resume and five conversion targets; installation/grant pending | Format conversion passed; native executable/grant unavailable |
| `claude-desktop` | Code/Cowork | No continuation adapter registered; verify explicit unavailable UI and native capabilities | No registered adapter; explicit unavailable explanation tested; native continuation unaccepted |
| `gemini` | CLI | No continuation adapter registered; verify explicit unavailable UI and native capabilities | No registered adapter; explicit unavailable explanation tested; native continuation unaccepted |
| `openclaw` | Native gateway | No continuation adapter registered; verify explicit unavailable UI and native capabilities | No registered adapter; explicit unavailable explanation tested; native continuation unaccepted |
| `hermes` | CLI/profiles | No continuation adapter registered; verify explicit unavailable UI and native capabilities | No registered adapter; explicit unavailable explanation tested; native continuation unaccepted |
| `workbuddy` | China desktop/CLI | No continuation adapter registered; verify explicit unavailable UI and native capabilities | No registered adapter; explicit unavailable explanation tested; native continuation unaccepted |
| `workbuddy-ai` | International desktop/CLI | No continuation adapter registered; verify explicit unavailable UI and native capabilities | No registered adapter; explicit unavailable explanation tested; native continuation unaccepted |
| `qoder` | Desktop/CLI editions | No continuation adapter registered; verify explicit unavailable UI and native capabilities | No registered adapter; explicit unavailable explanation tested; native continuation unaccepted |
| `doubaowork` | Official desktop | No continuation adapter registered; verify explicit unavailable UI and native capabilities | No registered adapter; explicit unavailable explanation tested; native continuation unaccepted |
| `trae` | China IDE/SOLO | No continuation adapter registered; verify explicit unavailable UI and native capabilities | No registered adapter; explicit unavailable explanation tested; native continuation unaccepted |
| `trae-intl` | International IDE/SOLO | No continuation adapter registered; verify explicit unavailable UI and native capabilities | No registered adapter; explicit unavailable explanation tested; native continuation unaccepted |
| `kimi` | CLI/Desktop | No continuation adapter registered; verify explicit unavailable UI and native capabilities | No registered adapter; explicit unavailable explanation tested; native continuation unaccepted |
| `qwen` | CLI | No continuation adapter registered; verify explicit unavailable UI and native capabilities | No registered adapter; explicit unavailable explanation tested; native continuation unaccepted |
| `zcode` | Desktop/CLI | No continuation adapter registered; verify explicit unavailable UI and native capabilities | No registered adapter; explicit unavailable explanation tested; native continuation unaccepted |
| `deepseek-harness` | Desktop/CLI | No continuation adapter registered; verify explicit unavailable UI and native capabilities | No registered adapter; explicit unavailable explanation tested; native continuation unaccepted |
| `t3code` | Desktop | No continuation adapter registered; verify explicit unavailable UI and native capabilities | No registered adapter; explicit unavailable explanation tested; native continuation unaccepted |
| `bosagent` | Legacy/China/International | No continuation adapter registered; verify explicit unavailable UI and native capabilities | No registered adapter; explicit unavailable explanation tested; native continuation unaccepted |
| `glm` | Historical identity | No continuation adapter registered; verify explicit unavailable UI and native capabilities | Historical ID only; no independent session continuation |


## Initial runtime findings

Read-only audit passed original command generation for real Codex, Claude Code,
OpenCode, Grok and Pi sessions with existing grants. OMP is not installed and
has no current grant, so it remains unaccepted. Other Agents have no continuation
adapter registered; their details now explicitly explain that gap.

OpenCode Terminal launch reproduced a hung macOS automation dispatch, leaving
the mutation permanently pending. Add a 15-second acknowledgement deadline to
terminal launcher processes and reap a hung dispatcher. This does not kill an
Agent that a successful dispatcher already opened. The helper is shared across
platforms, with synthetic child-process success/timeout checks. Native Terminal
observation is denied by the CUA safety policy; never treat launch acknowledgement
as proof of a resumed conversation. Windows/Linux native acceptance stays pending.

Installed Pi and Grok offline exporters accepted both Codex and Claude generated
history fixtures. The broad opt-in test selector also attempted unavailable OMP
and failed due to the missing executable; OMP is not passed or silently skipped.


OpenCode cross-Agent publication reproduced `openCodeVersionUnsupported` with
installed CLI banner `opencode v2.3.2`. The parser previously accepted only a bare
version. Normalize the known program prefix and optional v before selecting the
native v1/v2 import schema; retain rejection of unsupported majors and malformed
banners. This is shared on macOS/Windows. The fresh isolated all-target native smoke passed after the change, as recorded
below.


## Verified outcomes after repairs

The isolated `scripts/test-session-history.py --all-targets` run passed after
normalizing the OpenCode v2.3.2 banner. Every directional publication among the
six registered source/target formats was read back and repeated without duplicate
publication. Real Codex and Claude CLI resumes then answered from the earlier
native history, including copied OpenCode/Grok/Pi/OMP sources, without replaying
historical shell commands. These use temporary profiles and a dynamic-port
loopback provider; no real session was copied or sent to a provider.

Installed Pi and Grok exporters separately accepted copies from both native
Codex/Claude sources. OMP format/publication coverage is synthetic; its missing
local executable and absent real grant remain blockers to native OMP acceptance.
The opt-in read-only real-session audit generated original commands successfully
for Codex, Claude, OpenCode, Grok and Pi. It did not launch clients.

Development UI: OpenCode command copy resolved the absolute CLI path. A terminal
request reproduced hanging automation. After the 15-second dispatch fix, a Codex
request returned the manual-command fallback and re-enabled Continue rather than
staying pending. No osascript dispatcher remained. Codex Desktop URL dispatch
returned and its registered process appeared, but CUA policy disallows observing
both Terminal and `com.openai.codex`; successful native navigation is unverified.
Do not use another UI technology to bypass that restriction.

| Agent group | Original/copy command | Target conversion | Native launch acceptance |
| --- | --- | --- | --- |
| Codex | Real session generation passed | All other five formats passed; native Codex resume passed on isolated fixture | Desktop dispatched, window blocked by tool policy; Terminal timeout fallback passed |
| Claude Code | Real session generation passed | All other five formats passed; native Claude resume passed on isolated fixture | GUI terminal observation blocked by tool policy |
| OpenCode | Real command and UI copy resolved | Installed v2 importer now passes publication/readback and onward Codex/Claude resume | GUI terminal observation blocked; no desktop adapter |
| Grok Build | Real session generation passed | Native export plus all other five formats passed | GUI terminal observation blocked |
| Pi | Real session generation passed | Native export plus all other five formats passed | GUI terminal observation blocked |
| OMP | No installed executable or granted real source | All format publications/readbacks and onward Codex/Claude resumes passed | Not accepted |
| Every other managed Agent/edition | No registered continuation adapter | No registered writer; explicit localized detail explanation | Not accepted; not hidden from inventory |

These results are narrower than all-Agent native continuation. Gemini and Qwen
CLIs advertise resume options, but VaryAI has no identity-bound continuation
adapter for those formats yet. Desktop/CLI and domestic/international variants
remain explicit in the inventory; this audit does not imply those adapters exist.


## Final submission verification

Checked working tree based on `228284d6`, macOS 15.3.1 arm64, Rust/Cargo 1.98.1,
Node 24.11.0 and pnpm 10.12.3. Only source, regression fixtures and this report
are included; native audit output and built binaries remain local.

- `pnpm typecheck`, `pnpm format:check`, `pnpm build:renderer`: passed.
- `pnpm test:unit`: 335 files / 5,695 tests passed.
- `cargo check`, strict production Clippy and `cargo fmt --check`: passed.
- Focused session-manager suite: 305 passed, 24 ignored.
- Launcher tests: 13 passed, including timeout/reaping and successful dispatch.
- Handoff suite: 21 passed, four opt-in checks ignored.
- `python3 scripts/test-session-history.py --all-targets`: passed using real
  Codex/Claude CLIs and the installed OpenCode v2 importer with temporary profiles.
- Full `cargo test --manifest-path src-tauri/Cargo.toml --no-fail-fast`: library
  8,479 passed, one installed Qoder codec failure, 47 ignored; integration targets
  164 passed and the same three Qwen profile-bundle apply/restore failures. These
  are retained as failures; no clean-baseline or all-backend pass is claimed.
- Debug development build: passed. UI verified timeout/manual fallback, restored
  Continue button, desktop dispatch return and absolute command resolution for
  OpenCode, Claude Code, Pi and Grok. Terminal/Codex native windows are disallowed
  by the computer-use policy and remain unverified.

Windows/Linux native launch acceptance, unavailable OMP runtime and continuation
adapters absent from the registry remain open. This commit does not claim
all-Agent continuation support.

Exact pushed revision `d46f68f4e607642da84369666eaa7aae461c8295` completed
[CI run 48993873888](https://github.com/varium-ai/varyai/actions/runs/48993873888)
successfully: frontend, Linux, macOS, Windows, Windows-to-WSL2 and CI Required.
This does not imply native GUI acceptance for blocked clients.
