# Active route display and cooldown telemetry

The reported Codex screenshot shows an upstream answering while its route graph seat says cooling down and omits the conversation name. RoutingStage placed model/credential `restUntil` ahead of the selected active request, then used that same cooldown flag to suppress the response title/rate and replying highlight. A stale observation or concurrent request's cooldown could therefore override an active response. This presentation defect does not depend on whether the request contains an image.

The selected request's active response now takes precedence. Unselected candidates and failed attempts retain cooldown presentation. Completed selected responses retain their native title and measured rate even when a subsequent credential cooldown is displayed. Backend cooldown admission, request identity, title lookup, image payloads and forwarding semantics are unchanged. The same renderer serves macOS and Windows.

A per-Agent fixture covers every frontend APP_IDS identity plus backend OMP, checking the active winner, unselected cooled candidate, selected title/rate/highlight and completed response details. `pnpm typecheck`, `pnpm build:renderer`, scoped Prettier and diff whitespace checks passed on the working tree over `5c0839ed` (macOS arm64). Test execution was skipped per user instruction. Installed Codex image/text reproduction, native title lookup and Windows acceptance remain pending. A truly absent backend title cannot be fabricated by this UI fix.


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
