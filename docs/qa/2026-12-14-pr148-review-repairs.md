# PR 148 independent review repairs

Frozen reviewed revision: `4c66bfe61b7792e9d5ad72db55cfbac8c1e4d2c8`.
The four findings were reproduced through the mounted history browser and actual
filesystem discovery/list, snapshot/detail, search and Markdown export functions.
All fixtures are synthetic and temporary; native application data is not used.

## Coverage recorded before implementation

Review repair pre-implementation coverage matrix
Shared cleanup restore: all APP_IDS history adapters plus external OMP, desktop/CLI and domestic/international editions, macOS/Windows shared hook and persisted receipt association; test every shared Agent identity with different native/receipt keys, nativeRecycle/nativeArchive/varyOnly, failed restore, another hidden item, same mounted browser.
Codex CLI/Desktop on macOS/Windows: metadata-aware ordinary/root/replacement/dependent-page classification; dot/underscore shared identity parser; real discovery, list/body search, load snapshot/detail, export, native usage projection and ledger precedence. Temporary synthetic roots, no native mutation; malformed identity/base/boundary, multi-page/model/cache counters verified separately.
Other Agent adapters unchanged; full inventory contracts and regression suite verify shared UI. Native macOS/Windows self-tests remain unverified and are recorded separately; synthetic checks do not establish native acceptance.

| Agent identity | Entry / native adapter | Runtime / UI | Verification |
| --- | --- | --- | --- |
| `claude` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `claude-desktop` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `codex` | Codex CLI/Desktop JSONL, dot/underscore replacement/page reader | Metadata and active-branch validation, bounded chain usage, correlated restore | Synthetic native list/detail/search/export/accounting and shared React; native macOS/Windows pending |
| `gemini` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `grokbuild` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `opencode` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `openclaw` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `hermes` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `pi` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `workbuddy` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `workbuddy-ai` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `qoder` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `doubaowork` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `trae` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `trae-intl` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `kimi` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `qwen` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `zcode` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `deepseek-harness` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `glm` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Historical compatibility identity; no history management path added |
| `t3code` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `bosagent` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |
| `omp` | Existing desktop/CLI and edition adapters; shared history cleanup UI | Correlated restore only; native protocol and cleanup capabilities retained | Shared mounted-browser synthetic restore; native macOS/Windows pending |

## Changes and compatibility

Recycle receipts optionally store the opaque original native reference key and
expose `nativeReference` separately from the random receipt reference. The hook
removes precisely the original suppression after successful restore; failed
restores retain suppression. Older receipts remain deserializable. Purged gateway
cutoff records erase the original key, preserving the existing privacy regression.
The UI fallback still accepts a receipt whose identity already equals its native
reference. Neither branch changes native deletion, archive or restore scope.

Codex page identity uses a shared filename parser in browsing and usage import.
The parser recognizes underscore/dot names and compressed forms; metadata must
still name the logical thread. Rootless independent replacements remain readable.
When old and replacement roots coexist, a validated native `rollout_path` selects
the current branch. Without an authoritative selector, ambiguous roots remain
partial rather than guessing. Dependent pages require an intact ancestor chain;
cycles, duplicate identities, foreign metadata and invalid boundaries fail safely.
Grouped and standalone replacement cleanup remains Vary-only.

List fallback extracts only metadata, model contexts and token counters from the
same validated prefix chain used for detail/export. Cumulative counters and model
switches are parsed as one logical journal, preserving request boundaries,
cache-read/write buckets, duplicate snapshots and pricing semantics. Withdrawn
suffixes never contribute. Invalid chain boundaries produce no invented fallback.
Persisted bills retain precedence; usage parsing never writes source journals.
Existing native projection checks continue to gate complete export/continuation.

The authorized item-67 commit `4175ff22db5ad9ef675450e08d8e3f60b6bc1890`
was selected independently as `45c283f6` and compiled with the isolated release.
Its four regressions cover failed observed usage, zero-usage failures, native
source deduplication, Agent/session attribution and native fallback bill priority.
The Codex chain regression also exercises its card projection with a failed
observed bill and a native copy, ensuring one bill supersedes the chain estimate.
No other dirty-workspace changes or dependencies are included.

## Verification

Host: macOS 15.3.1 arm64, Rust/Cargo 1.98.1, Node 24.11.0, pnpm 10.12.3.
Working tree: isolated `/tmp/varyai-pr148-release` over the frozen reviewed head
plus the selected item-67 commit. Logs: `/tmp/pr148-review-repair-evidence/`.

Test-first results: 22 mounted-browser restore cases failed after a successful
backend-shaped random receipt restore; the two initial Codex filesystem tests
failed on a disappearing replacement and root-only usage. An initial test used
the wrong back-button translation key; that test harness error was corrected
before the recorded 22-case red run. Expanded restore regressions cover every
shared history identity and nativeRecycle/nativeArchive/varyOnly failure/retry.
No installed app, native session, credential or production ledger was mutated.

Final checks so far: `pnpm typecheck`, renderer build, frontend formatting,
production dependency audit, 339 frontend files / 6,157 tests, and all required
helper checks except the unchanged installed Qoder codec passed. Shared-v23:
5 passed. `cargo fmt --check`, `cargo check`, strict Clippy passed. Focused
mounted-browser cleanup/restore: 53 passed. History module: 231 passed / 27 ignored,
including the selected item-67 tests; final library/all-target checks additionally
cover the final bounded-scan change. Final `cargo test --lib`: 8,529 passed,
1 failed, 51 ignored. The sole failure is the unchanged installed Qoder codec
reporting unavailable/unsupported SDK. All four review regressions and item-67
compatibility cases passed. Final `cargo test --no-fail-fast` completed all
targets: the same 8,529 passed / 1 Qoder failed / 51 ignored in the library,
and 164 integration tests passed / 3 failed in unchanged `profile_bundle`.
Those failures remain Qwen apply rollback, saved-selection restoration and
combined-adapter apply. No Qwen or Profile Bundle files, installed codec tests,
assertions or workflows were changed. These local acceptance gaps were disclosed
to the coordinator before committing; neither full suite is reported as passed.
The final checked source was the exact staged repair over `45c283f6`; only this
verification text changed after checks. Remote CI for the pushed SHA remains
required and will be handed off separately. Native macOS/Windows
self-tests, actual installed UI and original defect attachments remain unverified;
synthetic regression acceptance is recorded separately from cross-platform CI.
