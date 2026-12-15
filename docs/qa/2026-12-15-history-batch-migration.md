# History repair batch migration

## Starting tree and scope

The starting branch is `codex/history-and-agent-fixes` at `338d84e3`, with a clean
index and working tree. Its ten commits after main `93e2224f` are retained.
Only the three requested commits and two supplied patches are imported, in order.
No branch, worktree, push, pull request, installed application or private history
is created, changed or launched. Windows-specific execution is excluded by the
task; portable implementations remain intact. Native acceptance is not inferred
from synthetic tests.

## Pre-implementation coverage matrix

Inventory checked against `src/config/appConfig.tsx`, backend history `Agent::ALL`
and the existing connection registries. Each row includes desktop/CLI entry points
where supported; domestic/international editions remain separate.

| Agent | Entry / adapter | Runtime and UI scope | Verification before migration |
| --- | --- | --- | --- |
| Claude Code CLI | Claude JSONL history and incremental usage import | Cumulative snapshots, bounded retained-row repair, shared token labels | Synthetic reader/import/rollback tests pending; native unverified |
| Claude desktop | Existing Claude-shaped native reader | Cumulative history snapshots and shared labels; no new desktop importer | Synthetic reader/renderer pending; native unverified |
| Codex desktop / CLI | Native rollout detail, paging, search and export | Attachment projection only; shared token labels | Synthetic detail/preservation/renderer pending; native unverified |
| Gemini CLI | Existing native reader | Shared image projection and labels; no usage importer changes | Shared synthetic pending; native unverified |
| Grok Build | Existing native reader | Shared image projection and labels only | Shared synthetic pending; native unverified |
| OpenCode | Existing native reader | Shared image projection and labels only | Shared synthetic pending; native unverified |
| OpenClaw | Existing native reader | Shared image projection and labels only | Shared synthetic pending; native unverified |
| Hermes | Existing native reader | Shared image projection and labels only | Shared synthetic pending; native unverified |
| Pi | Existing native reader | Shared image projection and labels only | Shared synthetic pending; native unverified |
| WorkBuddy China desktop / CLI | Existing native adapter | Shared projection and labels only | Shared synthetic pending; native unverified |
| WorkBuddy AI international desktop | Existing native adapter | Shared projection and labels only | Shared synthetic pending; native unverified |
| Qoder | Existing Claude-shaped reader | Cumulative history snapshots, shared projection and labels | Reader/shared synthetic pending; native unverified |
| Doubao Work | Existing native adapter | Shared projection and labels only | Shared synthetic pending; native unverified |
| Trae China | Existing native adapter | Shared projection and labels only | Shared synthetic pending; native unverified |
| Trae international | Existing native adapter | Shared projection and labels only | Shared synthetic pending; native unverified |
| Kimi | Existing native reader | Shared projection and labels only | Shared synthetic pending; native unverified |
| Qwen | Existing Claude-shaped reader | Cumulative history snapshots, shared projection and labels | Reader/shared synthetic pending; native unverified |
| ZCode | Existing native reader | Shared projection and labels only | Shared synthetic pending; native unverified |
| DeepSeek Harness | Existing native reader | Shared projection and labels only | Shared synthetic pending; native unverified |
| T3 Code | Existing native reader and linked Codex usage | Existing correlation retained; shared projection and labels | Shared synthetic pending; native unverified |
| BosAgent CN / Global | Existing native reader | Shared projection and labels only | Shared synthetic pending; native unverified |
| GLM compatibility ID | Existing gateway records; no separate history Agent | Shared labels for retained records; no new native source | Renderer synthetic pending; native not applicable |
| External OMP | Existing backend history adapter | Shared projection and labels only | Shared synthetic pending; native unverified |

## Screenshot contract

The supplied screenshot records uncached input `16`, cache reads `12,800` and
output `18`. With cache creation `0`, total input is `12,816` and cache hit rate
is `12,800 / 12,816 = 99.875156...%`, displayed as `99.88%`, not `100%`.
Codex attachment messages must display only the original request and attachments,
without transport envelopes, duplicate images or false missing-attachment notices.

## Verification record

Host: macOS 15.3.1 arm64; Rust/Cargo 1.98.1, Node 24.11.0, pnpm 10.12.3.
Commands use the existing Cargo cache with incremental compilation and dev/test
debug information disabled. Per-command results and logs are recorded under
`/tmp/history-batch-*`. Final results are appended after combined regression.

### Codex attachment migration

Before implementation, eight of nine new projection tests fail. After importing
the target implementation, 253 history tests pass with 28 explicitly ignored,
and all 626 expanded-history renderer tests pass. The complete renderer suite
passes 339 files / 6,181 tests. Typecheck, renderer build, formatting, Cargo check,
strict Clippy, production audit and the applicable helper suites pass except
the installed Qoder codec helper (`qoder_codec_unavailable`). The library suite
passes 8,560 tests, ignores 54 and fails only the same installed Qoder codec test.
No assertion or environment-dependent native codec check is weakened.

The complete Cargo run also reproduces the three documented Qwen profile-bundle
failures: `added_agents_apply_and_undo_through_their_real_configuration_adapters`,
`profiles_capture_only_the_current_supplier_for_clients_with_one_selection` and
`supported_file_based_agents_apply_as_one_bundle_and_undo_together`. All other
integration targets pass. These gaps are disclosed before the isolated commit;
they are outside the target diff and remain open.

### Claude native reader migration

Test-first reproduction retains output `4` instead of `11` for repeated Claude
snapshots. The requested reader repair reconciles message-counter maxima for
Claude CLI, Claude desktop JSONL, Qwen and Qoder without changing other adapters.
Conflicting model identity and overflow have explicit regressions. Existing
helper/audit results remain applicable because their source and dependencies
are unchanged. Current reader backend check results are recorded in
`/tmp/history-batch-reader-*`; known installed-codec and Qwen gaps remain open.

Reader verification: all four native-reader tests pass, including adapter-loop
snapshot reconciliation and overflow/identity rejection. The full library has
8,562 passes / 54 ignored / the single existing Qoder codec failure. Renderer
checks remain 339 files / 6,181 tests passed; check, strict Clippy and rustfmt pass.
The complete integration run reproduces only the same three Qwen profile-bundle
failures plus the installed-codec library failure; all other targets pass.

### Claude incremental importer migration

All four target importer regressions fail before implementation: cross-scan
cumulative snapshots, cache-only updates, exact identity/gateway precedence and
component cost recalculation. Source changes are imported from `3a3bb518` without
unrelated adapters. Screenshot regression asserts fresh input `16`, cache read
`12,800`, total input `12,816`, output `18`, total `12,834` and `99.88%` hit rate.
The supplied tests use temporary JSONL and in-memory SQLite, preserve source
bytes and assert repeated scans do not double count. Full importer acceptance is
recorded under `/tmp/history-batch-importer-*`; known codec/Qwen gaps remain open.

Importer verification: 19 focused importer and 255 history tests pass (28 history
tests ignored). The full library has 8,566 passes, 54 ignored and only the known
installed Qoder codec failure. Typecheck/build/full renderer suite, production
audit, format checks, Cargo check and strict Clippy pass on this source revision.
Full integration reproduces only the same installed-codec library and three
Qwen profile-bundle failures; all other targets pass. These failures remain
explicitly disclosed before committing this importer migration.

### Bounded retained usage repair

The [repair contract](2026-12-15-claude-retained-repair.md) records the requested
patch and UPDATE-only integration constraints. The original helper's upsert and
gateway-mirror deletion are not allowed for this retained repair. New tests
exercise SQL INSERT/DELETE rejection, gateway/cursor/rollup preservation, exact
witness/source boundaries, multiple-row rollback and isolated real sync entry.
Native/macOS UI, Windows-specific execution and remote CI remain unverified.

Repair verification: 13 focused cases pass; Cargo check, strict Clippy and
rustfmt pass. Complete Cargo integration: 8,579 library passes / 54 ignored /
the existing Qoder codec failure, plus the three known Qwen integration failures;
other targets pass. The separate library run had one additional native callback
failure, which passes isolated retry and the subsequent complete run. Renderer
typecheck/build/format/audit and 670 focused cases pass; the two concurrent
scrollbar test-first cases currently fail (6,226 renderer tests passed), pending
that worker's implementation. Cargo is released to the parallel pricing worker.

### Input-label renderer integration

The supplied renderer patch reproduces 79 failed / 591 passed focused tests before
implementation, then passes all 670 focused tests after integration with Codex
attachment regressions. The four runtime languages explicitly distinguish fresh
input, total input and overall tokens; missing counters remain unknown and the
screenshot hit rate remains `99.88%`. Native/gateway precedence, explicit zero,
overflow/invalid values and all history Agents (including OMP) are covered.
Typecheck, build, formatting and production audit pass. Full renderer currently
has only the concurrent scrollbar worker's two test-first failures; its later CSS
implementation requires another full combined run. No native UI acceptance is
claimed. Parallel pricing/time/scroll source changes are excluded from this
task's commits and must be verified on the final combined revision separately.
