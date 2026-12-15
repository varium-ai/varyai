# Codex long-session body search recheck

## Scope and existing repairs

Working branch: `codex/history-and-agent-fixes`, initially checked at `7aaa7a9b`.
The reported total-body truncation is already addressed by `5557ac0b` (ordinary
rollout search streams past 24 MiB) and `65ec1589` (same-thread page chains are
reconstructed for search). The journal also supports compressed rollouts without
a total decompressed-input cap. The intentional 24 MiB per-record guard remains;
this recheck does not remove it or make tool input/reasoning searchable.

No production code is changed without reproducing a remaining defect. Independent
synthetic regressions extend the existing tests to gzip and Zstandard tails beyond
256 MiB, both native page separators with a retained parent match beyond 24 MiB,
withdrawn suffix exclusion, a final leaf record without a newline, oversized-record
recovery and identity failure after a match. The fixtures use temporary directories
and never inspect private transcripts or launch an installed application.

## Pre-change Agent coverage matrix

Inventory: `src/config/appConfig.tsx` (`APP_IDS`), backend `access::Agent::ALL`
and the external OMP registry. The scope accepted for this task is Codex search;
all other entries are explicitly unchanged. No protocol, forwarding, policy,
permission, runtime language or UI implementation changes are planned.

| Agent                   | Entry points and native adapter                              | Runtime and UI                                              | Verification in this recheck                                                                                             |
| ----------------------- | ------------------------------------------------------------ | ----------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| Codex CLI / Desktop     | Ordinary, archived, compressed and paginated rollout journal | Existing granted-root body search and metadata-only results | Independent synthetic long-session regressions; native macOS unverified; Windows-specific execution skipped as requested |
| Claude Code             | Existing Claude reader                                       | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| Claude Desktop / Cowork | Existing desktop reader                                      | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| Gemini                  | Existing native reader                                       | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| Grok Build              | Existing native reader                                       | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| OpenCode                | Existing native reader                                       | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| OpenClaw                | Existing native reader                                       | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| Hermes                  | Existing native reader                                       | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| Pi                      | Existing native reader                                       | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| WorkBuddy China         | Existing native reader                                       | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| WorkBuddy International | Existing native reader                                       | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| Qoder                   | Existing native reader                                       | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| Doubao Work             | Existing native and desktop readers                          | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| Trae China              | Existing native reader                                       | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| Trae International      | Existing native reader                                       | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| Kimi                    | Existing native reader                                       | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| Qwen                    | Existing native reader                                       | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| ZCode                   | Existing native reader                                       | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| DeepSeek Harness        | Existing native reader                                       | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| GLM (historical ID)     | Existing compatibility mapping                               | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| T3 Code                 | Existing native reader                                       | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| BosAgent                | Existing native reader                                       | Unchanged                                                   | Not retested; no new acceptance                                                                                          |
| OMP (external)          | Existing external registry                                   | Unchanged                                                   | Not retested; no new acceptance                                                                                          |

## Verification

Host: macOS 15.3.1 arm64 (Darwin 24.3.0), Rust 1.98.1, pnpm 10.12.3.
The tree contains concurrent unrelated edits, which are not part of this task.
Verified over `192336ef` plus this task's two test files and concurrent working-tree
edits after the coordinator released the Cargo slot. Commands and results:

- `CARGO_INCREMENTAL=0 cargo test --lib --manifest-path src-tauri/Cargo.toml session_manager::history::codex_search_tests:: -- --test-threads=1`: 8 passed, 1 explicit memory probe ignored; 5.79 seconds test time. Log: `/tmp/codex-long-search-focused-20261215.log`.
- `CARGO_INCREMENTAL=0 cargo test --lib --manifest-path src-tauri/Cargo.toml session_manager::history:: -- --test-threads=1`: 270 passed, 15 failed, 30 ignored. All eight Codex search tests passed. Log: `/tmp/codex-long-search-history-20261215.log`.
- Eleven history failures occurred while spawning `std::env::current_exe()` with `ENOENT`, before the disposable-grant child fixtures ran. This points to unavailable test executable/launch state rather than missing transcript fixtures; the exact external cause is not established. A subsequent focused run rebuilt the target and passed. No test assertions were weakened.
- Four remaining failures were concurrent pricing/accounting tests: `historical_group_aliases_do_not_price_today_s_preview_model_for_any_agent`, `ledger_cache_savings_apply_the_recorded_requests_context_tier`, `ledger_estimates_do_not_replace_native_bills_but_recorded_proxy_bills_do` and `routing_group_history_requires_recorded_bills_not_current_defaults_for_every_agent`. Those edits are outside this task and were not changed. Full history acceptance remains incomplete.
- `rustfmt --check --edition 2021` for both search test files, scoped report Prettier and scoped whitespace checks passed. Repository `cargo fmt --check` failed on the concurrent `usage_pricing_attribution_tests.rs`, not these test files. Log: `/tmp/codex-long-search-fmt-20261215.log`.
- `pnpm audit --prod`: passed, no known vulnerabilities. Log: `/tmp/codex-long-search-audit-20261215.log`.

The reported ordinary-file total-size omission and page-chain omission did not
reproduce on the existing repairs, including the independent extreme-size cases;
therefore no additional production fix was justified. The per-record size guard
remains intentional and oversized records are skipped without hiding later text.

Renderer typecheck/build/unit checks, helper suites, complete library/integration
tests, Clippy and native client/remote CI acceptance were not completed for this
test-only change. Windows-specific execution was skipped as requested. These are
explicit verification gaps disclosed before the coordinator-authorized scoped
commit, not passing acceptance. No branch, push, PR or Lark operation was performed.
