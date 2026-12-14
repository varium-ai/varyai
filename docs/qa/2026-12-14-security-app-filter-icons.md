# Security application filter icons

The security center's application selector now displays the existing Agent brand
icon before each name, including the selected value. Event details and all tool
calls share the same implementation. The all-apps option remains text-only and
selection indicators retain their separate position.

All 22 `APP_IDS` entries reuse `APP_ICON_MAP`. External OMP uses the bundled
oh-my-pi logo. The OpenAI compatibility option uses the Codex/OpenAI icon.
Claude Code has one option: its query includes both `claude` and `claude_code` records.
Both stored identities display as Claude Code throughout shared labels. The
redundant legacy option and its four translations are removed; the shared name
now matches the Agent directory. Claude Desktop remains a separate Agent.
List, summary and filtered-clear queries share the same compatibility predicate;
Stored records retain their identities and direct legacy API queries stay exact.
Icons are decorative; accessible names and typeahead use the option text. Long selected
labels can truncate without shrinking the icon.

The [per-Agent matrix](agent-feature-coverage.md#security-application-filter-icons-2026-12-14)
was recorded before implementation against the renderer and backend connection
inventories. Shared renderer behavior applies to macOS and Windows. The shared
SQLite query implementation serves both platforms; native and
protocol adapters retain their existing behavior.

Verification uses the concurrent working tree over
`66120588448d6838230bf105c09d1081652c306e`, macOS 15.3.1 arm64, Node 24.11.0,
pnpm 10.12.3 and Rust/Cargo 1.98.1. Unrelated history and localization changes
were present and preserved. The combined submission is based on `a0ff6f29`;
its tracked source changes match the final validated working tree. The prior
merge updated history without changing these source files. Before committing,
all helper suites, storage recovery (five tests), CI-policy and the production
dependency audit were rerun: all passed except the installed Qoder codec
helper, which again reported `qoder_codec_unavailable`.

- Test-first: both new icon regressions failed before implementation, then passed.
  Each view checks all 24 selectable identities for an actual SVG/image in the
  dropdown,
  preserves it in the selected value, verifies the exact query ID, and clears
  back to all applications without an Agent icon.
- Focused naming, security panel, notification, Skills and routing tests: 151 passed.
- The merged-query regression failed before implementation (two records instead
  of four), then passed. It covers both security policy states, list/summary/clear, unchanged
  stored identities and isolation from Claude Desktop/Codex records.
- Final frontend suite: 336 files, 5,998 tests passed, including the naming
  follow-up and compatibility labels.
- Typecheck, renderer build, frontend formatting and production dependency audit
  passed; the audit reported no known vulnerabilities.
- Cargo formatting, Cargo check and strict production Clippy passed on the
  final tree.
- Development launcher, DMG helper, TRAE bridge, desktop model defaults, Pi
  session identity, WorkBuddy credentials, Doubao check-in, WorkBuddy history,
  Qoder history, Doubao history, Agent rewards and CI-policy helpers passed.
  The installed Qoder codec helper failed with `qoder_codec_unavailable`.
- Before the naming follow-up: full Rust library checks passed 8,494, failed one
  installed Qoder codec test and ignored 51. Full Cargo test stopped at this same
  failure. A separate all-integration run passed 164 and failed three profile
  bundle cases involving Qwen selection/restore and combined adapter apply.
  Final focused backend: the new merge test passed; the DAO group reported
  12 passed, one failure in the existing privacy-projection fixture and one
  ignored performance test. The same result reproduced with proxy variables
  removed. The final full library run passed 8,495, failed only the installed
  Qoder codec test and ignored 51; the privacy-projection fixture passed in
  that complete run. The final `cargo test --no-fail-fast` run completed all
  targets: library 8,495 passed / one Qoder codec failure / 51 ignored;
  integrations 164 passed / three profile-bundle failures, matching the earlier
  Qwen selection/restore and combined-adapter failures. Backend acceptance is
  therefore incomplete. No assertions were weakened.

Logs use `/tmp/varyai-security-icons-*.log`. Native installed UI, per-Agent native
capture, Windows/Linux runtime and remote CI acceptance remain unverified.
No application was launched, installed or replaced as a verification step.
The user subsequently requested committing and pushing all working-tree
changes; the combined submission includes the history fixes described in the
coverage ledger. Native platform and remote CI acceptance remain separate.
