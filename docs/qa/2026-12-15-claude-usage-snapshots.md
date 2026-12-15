# Claude usage snapshot reconciliation

This original isolated-worker record is retained as historical evidence. Current
branch migration and final-tree verification are recorded in the
[batch migration report](2026-12-15-history-batch-migration.md); the earlier check
counts below do not establish acceptance of the combined branch.

## Pre-implementation coverage matrix

Baseline: `93e2224f`, inspected on macOS arm64 with Rust/Cargo 1.98.1 and
pnpm 10.12.3. The two reported conversations are not yet available as sanitized
fixtures. Synthetic reproduction must not be described as native acceptance.
Inventory checked against `APP_IDS`, backend connection registries and
`Agent::ALL`. Shared logic applies on macOS and Windows; no Windows-only adapter
changes are in this task.

| Agent / edition | Entry and native adapter | Runtime / UI scope | Verification |
| --- | --- | --- | --- |
| Claude Code CLI | Anthropic-shaped JSONL; usage importer | Reconcile cumulative snapshots by message ID, retain fresh input/cache separation | Synthetic regression planned; native pending |
| Claude Desktop Code / Cowork | Desktop JSONL; desktop index unchanged | Same JSONL reconciliation; index adapter unchanged | Synthetic JSONL regression planned; native/index pending |
| Qwen Code CLI | Anthropic-shaped JSONL; usageMetadata unchanged | Same JSONL reconciliation; preserve total-input conversion | Synthetic regression planned; native pending |
| Qoder desktop / CLI | Anthropic-shaped JSONL; installed codec unchanged | Same JSONL reconciliation | Synthetic regression planned; native/codec pending |
| Codex desktop / CLI | Rollout journal | Existing cumulative-to-delta conversion unchanged | Existing regressions; native pending |
| Gemini CLI | Native journal / JSON | Existing visible-message reconciliation unchanged | Existing regressions; native pending |
| Grok Build CLI | Native journal | Existing cumulative-to-delta conversion unchanged | Existing regressions; native pending |
| OpenCode desktop / CLI | SQLite / JSON | Existing native usage unchanged | Existing regressions; native pending |
| OpenClaw | Native journals / SQLite | Existing per-call accounting unchanged | Existing regressions; native pending |
| Hermes CLI | SQLite model totals | Existing reconciliation unchanged | Existing regressions; native pending |
| Pi / oh-my-pi CLI | Native billing journal | Existing per-message accounting unchanged | Existing regressions; native pending |
| WorkBuddy domestic / international | Native rawUsage | Immutable request/step identity unchanged | Existing regressions; native pending |
| Doubao Work desktop | Native history | No changed accounting path | Native pending |
| TRAE domestic / international desktop | Native history | No changed accounting path | Native pending |
| Kimi CLI | Native turn usage | Session-scope totals remain excluded | Existing regressions; native pending |
| ZCode desktop / CLI | Native projection | No changed accounting path | Native pending |
| DeepSeek Harness | Native billing | No changed accounting path | Native pending |
| T3 Code desktop | Native history | No changed accounting path | Native pending |
| Bosagent CLI | Native billing | No changed accounting path | Native pending |
| Historical GLM | Retired identity | No native history adapter | Not applicable |

The history and dashboard cache-hit denominator is fresh input plus cache reads
plus cache creation, excluding output. High cache reuse is valid, particularly
when fresh Anthropic input is small; do not clamp reads to fresh input. Distinct
message IDs are separate calls, while repeated snapshots of one ID are not
incremental token deltas. Gateway-ledger precedence, pricing and forwarding
remain unchanged by the native reader repair.

## Native reader repair verification

The failing regression used real `card_usage` file reads through the Claude,
Claude Desktop JSONL, Qwen and Qoder adapters, followed by `HistoryMetrics`
serialization. Before the repair, output was 4 instead of 11 because the first
snapshot won. The repair tracks per-counter maxima for each message ID and adds
only the difference to the model tally. It rejects conflicting model identity
and counter overflow. Immutable request/step adapters retain their existing
first-record deduplication; Kimi session aggregates remain excluded.

Validation of the native reader working-tree changes on Darwin 24.3.0 arm64:

- `cargo test --lib --manifest-path src-tauri/Cargo.toml session_manager::history::`:
  232 passed, 27 ignored; this preceded the additional overflow/identity test.
- `pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check`: passed.
- `pnpm test:unit`: 339 files, 6,157 tests passed.
- Development, CI-policy, macOS DMG, TRAE bridge, model-default, Pi identity,
  WorkBuddy auth/history, Doubao check-in/history, Qoder history, agent rewards
  and shared-v23 recovery helper tests: passed.
- `pnpm audit --prod`: passed.
- `cargo fmt --check`, `cargo check`, strict `cargo clippy -- -D warnings`:
  passed using `--manifest-path src-tauri/Cargo.toml`.
- Required `cargo test --lib` and `cargo test`: each 8,531 passed, 1 failed,
  51 ignored. The sole failure is the unrelated installed Qoder codec self-test,
  which reports the installed codec as unsupported/unavailable. The independent
  `pnpm test:qoder-codec` helper has the same environment failure. No passing full
  backend result is claimed. The new overflow/identity test passed in both runs.

All Cargo commands use the existing shared target at
`/Users/guitar/projects/varyai-open-source/src-tauri/target` with
`CARGO_INCREMENTAL=0`; no application was launched, installed or replaced.
Integration targets are additionally run with `--no-fail-fast` and only the
already-observed installed-codec test excluded to prevent that unrelated lib
failure from suppressing subsequent integration execution. That supplementary
result does not replace the required failing full-suite results.

The supplementary run finished: the library passed with the one installed-codec
test excluded, and all integration targets except `profile_bundle` passed.
That target has three pre-existing Qwen apply/restore failures:
`added_agents_apply_and_undo_through_their_real_configuration_adapters`,
`profiles_capture_only_the_current_supplier_for_clients_with_one_selection`, and
`supported_file_based_agents_apply_as_one_bundle_and_undo_together`. The same
native-codec and Qwen gaps are recorded in the December 12 acceptance report.
They were disclosed to the coordinator before committing; no assertions were
weakened and no unrelated adapters were changed.
