# Complete security event application filters

The security center used a separate fixed application list. It omitted Hermes,
TRAE International, DeepSeek Harness, T3 Code, BosAgent and historical GLM, and did
not offer external OMP. The unfiltered backend query already included their
persisted records; the defect prevented selecting these identities individually.

Both event details and all tool calls now build their managed application options
from `APP_IDS`. They include hidden workspace Agents, since historical records
remain useful after hiding a client. External OMP and the existing `claude_code`
and `openai` identities remain separate options with their original query values.
The old Claude identity displays a localized legacy-record label in English,
Simplified Chinese, Traditional Chinese and Japanese. List rows use the same
labels as the filter. Stored records and backend predicates are unchanged.

The [per-Agent matrix](agent-feature-coverage.md#security-event-application-filter-inventory-2026-12-14)
was recorded before implementation. Shared React code serves macOS and Windows;
no native security adapter or collection behavior is changed or newly accepted.

Verification on the concurrent working tree over
`5c0839ed144a39903f2edc0bae7e40f847aab592`, macOS arm64, Node 24.11.0,
pnpm 10.12.3 and Rust 1.98.1:

- The two new inventory regressions failed before the fix, then passed. Each view
  selects every registered ID and compatibility option, verifies the exact query
  identity and clears the filter back to all applications.
- Focused security panel/label tests: 50 passed.
- Full frontend suite: 5,881 passed across 335 files.
- `pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check` passed.
- `pnpm audit --prod`: no known vulnerabilities.
- `cargo check --manifest-path src-tauri/Cargo.toml` passed.

Additional backend checks: Rust formatting and strict production Clippy passed.
`cargo test --lib` passed 8,492, failed one and ignored 51. The failed installed
Qoder codec fixture reports an unavailable/unsupported local SDK. This is outside
the changed filter; no assertion or native adapter was changed to bypass it.
The full `cargo test --no-fail-fast` run could not build the static archive:
`No space left on device` while writing `libcc_switch_lib.a`, before integration
tests ran. Full backend/remote acceptance remains incomplete. No shared build
artifacts or unrelated work were deleted to bypass this environment failure.
Logs use
`/tmp/varyai-security-app-filter-*.log`. Unrelated concurrent changes are preserved.
No installation, native application restart, database mutation, commit or push is
part of this fix. Installed UI, per-Agent native event capture, Windows/Linux
runtime and remote CI acceptance are not established by these local checks.


## Combined submission validation (2026-12-14)

The final combined working tree over `7ce23c97` was checked on macOS 15.3.1
arm64, Rust/Cargo 1.98.1, Node 24.11.0 and pnpm 10.12.3. Typecheck, renderer
build, Prettier, production dependency audit, Cargo formatting, Cargo check and
strict production Clippy passed. Full frontend: 335 files / 5,881 tests passed.
The earlier test-execution deferrals above describe the original individual
work; this combined submission executed those regressions.

Full `cargo test --no-fail-fast` reached all targets: library 8,492 passed,
one existing installed Qoder codec failure, 51 ignored; integration 164 passed
and three Qwen profile-bundle apply/restore failures. Eleven helper suites and
CI-policy passed; the installed Qoder codec helper retains one failure. These
local failures remain explicit and no assertions/checks were weakened. Logs:
`/tmp/vary-all-final-*.log` and `/tmp/vary-all-final-helpers/`.
Native repaired OpenClaw badge, installed image rendering, per-Agent event
capture and Windows/native platform acceptance remain unverified. Remote CI
must validate the new combined revision; earlier CI results do not validate it.
