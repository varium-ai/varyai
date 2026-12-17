# Transcript and accounting scope disclosure

Branch: fix/claude-session-tool-results. Working directory: /Users/guitar/projects/varyai-open-source, base 307328d18. This UI-only change extends the existing Claude history, attribution and subagent fixes without changing backend accounting or amounts. Concurrent OpenClaw edits remain preserved.

## Behavior

Native history detail explicitly distinguishes displayed messages from recorded requests attributed to the session. Separate subagent execution and internal requests may not appear in the transcript. Token and cost totals can include identified subagent and auxiliary consumption; missing records can leave totals incomplete. No claim is made that these are visible-message tokens or the complete native cost-state.

The token tooltip repeats the accounting scope and clarifies that main conversation means requests without identified child/auxiliary markers, rather than a count derived from visible text. Unclassified usage lacks reliable category evidence. The existing category counters and costs are retained. Scope disclosure is visible in native detail even with cost-only or unavailable token data. List cost and credit titles carry the same accounting explanation. Gateway-only history uses the accounting explanation in its token tooltip and cost title without claiming that a transcript is present.

Shared components cover every APP_IDS/backend connection Agent and the legacy omp history alias across supported native/CLI/desktop editions and platforms. Runtime copy is localized in en, zh, ja and zh-TW. No protocol, native storage or billing changes are included in this step.

## Verification

Host: macOS 15.3.1 arm64, Node.js 24.11.0, pnpm 10.12.3. All fixtures are synthetic. The test-first scope suite failed 26 new cases before implementation; the 46 existing cases passed. Focused token/browser/model suites subsequently passed 93 tests. Added cost-title coverage is included in final validation.

Final frontend checks passed on these changes: pnpm typecheck; pnpm build:renderer; pnpm test:unit (233 files, 5,137 tests); pnpm format:check; pnpm audit --prod (no known vulnerabilities); node --test scripts/tests/ci-policy.node.mjs (6 passed). New coverage spans all supported Agent detail rows, cost-only history, four runtime languages, token tooltip semantics and list cost titles. git diff --check passed. Backend checks were not repeated because this step changes only React presentation, translations, frontend tests and documentation. The preceding combined backend workspace run passed history 340 tests (6 native ignored), ops 311 and integration 124; backend had 6,167 passes and the installed-Qoder codec failure. Those results are prior backend evidence, not a new backend run for this UI-only change. Native client validation, Windows/Linux execution and remote CI remain unverified. No application launch, database edit, commit or push was performed.

## Submission split and combined verification

Prepared as one focused fix in a nine-commit series over fd2ffe8df, in /Users/guitar/projects/varyai-submit-fixes, on macOS 15.3.1 arm64 with Rust/Cargo 1.98.1, Node.js 24.11.0 and pnpm 10.12.3. The complete selected source tree was tested before splitting. Typecheck, renderer build, all 5,155 frontend tests, renderer formatting, Cargo check, strict workspace Clippy and workspace formatting passed. Helper tests and production audit passed except the installed Qoder codec helper (2 passed, 1 failed with qoder_codec_unavailable). The complete no-fail-fast Rust workspace run passed history 350 tests (6 native ignored), ops 311, integrations 124 and all other targets except the unchanged installed Qoder codec backend test (6,173 passed, 1 failed). A fail-fast library run on the concurrently changing original checkout is not used as acceptance for this selected tree.

The first three cumulative split points additionally run their focused Claude/session accounting and frontend scope tests to ensure dependency order and standalone compilation. Existing native/Windows/Linux acceptance limitations remain. Required remote CI will be triggered for the exact pushed tip; it is not passed or complete at commit creation. No native application or user configuration is modified by this submission. In-progress Hermes Desktop work remains outside the series.
