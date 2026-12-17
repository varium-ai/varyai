# Session usage attribution repair

## Scope

Worktree: /Users/guitar/projects/varyai-claude-tool-results. Branch: fix/claude-session-tool-results. Base: origin/main at 307328d18. This change accompanies the parallel-tool-result history fix in the same authorized worktree. Source changes span backend trace/accounting identity and usage matching, Claude usage import/retained repair, and portable usage regressions. The per-Agent matrix is in agent-feature-coverage.md.

The reproduced failure has two parts: auxiliary classification discarded an explicitly supplied parent session identity, and native import discarded a usage event after finding an unassigned successful proxy bill. The session projection then could retrieve neither record. The existing global ledger already contained the charge.

Accounting now validates explicit client identity independently of chat admission, including auxiliary/subagent requests. Unified routing persists the accounting key separately from visible trace history. Existing strict chat/audit identity checks, provider payloads and forwarding are retained. Missing or conflicting client identity remains unassigned.

Claude native import binds only a unique successful proxy witness to a valid native session. Candidates require matching counters, time window, exact Agent and concrete model/request-model. Existing nonempty identities, wildcard-only models and multiple matches are not reassigned. The proxy bill retains its request ID, provider, tokens, recorded component/total costs, status and latency. Duplicate native events remain skipped, preserving global totals. This repair runs in the native import worker transaction, without forwarding locks or blocking request transactions.

The retained-journal repair marker advances from v1 to v2 so previously scanned journals are reconsidered once. It requires the existing bounded byte cursor and tail fingerprint, consistent native session/model snapshots and a final cumulative usage witness. It updates existing proxy attribution only; it does not recreate pruned requests, rewrite source journals, advance cursors or create new charges. Files above 32 MiB, legacy cursors without byte/fingerprint evidence, malformed/ambiguous journals and unmatched requests remain explicitly unresolved.

## Verification

Host: macOS 15.3.1 arm64. Toolchain: rustc/cargo 1.98.1, Node.js 24.11.0, pnpm 10.12.3. Cargo runs against this worktree with the shared target cache and debug information disabled as in CI. Dependencies use the ignored existing node_modules symlink.

Test-first results: accounting_parent_identity_survives_auxiliary_classification failed with no accounting identity; retained_attribution_repairs_previously_skipped_proxy_without_reimporting failed with zero repaired records before implementation.

Portable regressions cover every Agent in Agent::ALL for explicit auxiliary identity, absent/conflicting IDs and repaired session/global projections. Claude integration covers native import, old skipped events, cursor/source preservation, idempotence and existing proxy authority. Ambiguous proxies, failed requests, foreign Agents, mismatched counters/model/time, preassigned identities and malformed session IDs remain unchanged. Routed HTTP coverage exercises each registered connection/edition with auxiliary headers while asserting preserved response frames and persisted usage.

Final-tree verification in progress:

- Focused session tests: backend 222 passed, ops 145 passed, history 31 passed.
- Routed HTTP auxiliary usage regression: passed across the supported connection registry and TRAE editions, preserving returned stream bytes and asynchronously persisted cost/session identity.
- pnpm typecheck, build:renderer and format:check: passed.
- pnpm test:unit: 233 files / 5,110 tests passed.
- Required helper tests and production audit rerun: all passed except test:qoder-codec, whose installed-worker case again returned qoder_codec_unavailable (2 passed, 1 failed). Production audit reported no known vulnerabilities.
- cargo check and cargo fmt --all --check: passed.
- cargo clippy --workspace --manifest-path src-tauri/Cargo.toml -- -D warnings: passed.
- cargo test --lib --manifest-path src-tauri/Cargo.toml: backend 6,163 passed, 1 failed (the installed Qoder codec test). Logs confirm the supported-installed-SDK check is unavailable; its source is unchanged.
- cargo test --workspace --no-fail-fast --manifest-path src-tauri/Cargo.toml: completed; the only failed target is varyai-backend with the same installed-Qoder test (6,163 passed, 1 failed). Ops passed 310 tests; history passed 337 with 6 existing native tests ignored; integration passed 124. Every other workspace target passed. The 6 ignored history tests require isolated CLI homes/native captures or an installed OpenCode fixture. These results apply to the final combined source changes in this worktree.

## Acceptance limits

No live application was installed, replaced or launched for verification. The exact reported native journals and application database were not modified. Native Claude Code CLI/Desktop self-tests and Windows/Linux execution remain unverified. The prior worktree verification found an installed-Qoder codec failure in both Node and Rust checks; any recurrence must remain reported. Remote CI and native acceptance are pending; no commit, push or merge is claimed.

## Submission split and combined verification

Prepared as one focused fix in a nine-commit series over fd2ffe8df, in /Users/guitar/projects/varyai-submit-fixes, on macOS 15.3.1 arm64 with Rust/Cargo 1.98.1, Node.js 24.11.0 and pnpm 10.12.3. The complete selected source tree was tested before splitting. Typecheck, renderer build, all 5,155 frontend tests, renderer formatting, Cargo check, strict workspace Clippy and workspace formatting passed. Helper tests and production audit passed except the installed Qoder codec helper (2 passed, 1 failed with qoder_codec_unavailable). The complete no-fail-fast Rust workspace run passed history 350 tests (6 native ignored), ops 311, integrations 124 and all other targets except the unchanged installed Qoder codec backend test (6,173 passed, 1 failed). A fail-fast library run on the concurrently changing original checkout is not used as acceptance for this selected tree.

The first three cumulative split points additionally run their focused Claude/session accounting and frontend scope tests to ensure dependency order and standalone compilation. Existing native/Windows/Linux acceptance limitations remain. Required remote CI will be triggered for the exact pushed tip; it is not passed or complete at commit creation. No native application or user configuration is modified by this submission. In-progress Hermes Desktop work remains outside the series.
