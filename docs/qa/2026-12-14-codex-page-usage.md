# Codex paginated usage import (item 52)

The original item reports insufficient Token accounting in large Codex sessions.
Its attachment, counts and reproduction steps are unavailable, so original-case
acceptance remains pending. A separate synthetic regression demonstrates a
specific loss: the history reader supports both `thread.page.jsonl` and
`thread_page.jsonl`, while usage import rejects dotted pages because their
metadata names the original thread instead of the trailing page UUID.

## Coverage recorded before the implementation change

| Agent | Entry points and native adapters | Runtime / UI | Verification |
| --- | --- | --- | --- |
| `claude` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `claude-desktop` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `codex` | CLI/Desktop rollout usage importer, macOS/Windows shared Rust | Accept dot and underscore page separators; retain logical session ID and page-scoped request IDs; accounting UI consumes existing ledger | Synthetic import/reload/append/replay and unrelated-session regressions passed on macOS; native/platform acceptance pending |
| `gemini` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `grokbuild` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `opencode` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `openclaw` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `hermes` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `pi` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `workbuddy` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `workbuddy-ai` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `qoder` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `doubaowork` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `trae` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `trae-intl` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `kimi` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `qwen` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `zcode` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `deepseek-harness` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `glm` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `t3code` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `bosagent` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |
| `omp` | Existing desktop/CLI and supported edition adapters | No native/protocol, ledger or UI changes | Inventory reviewed; no new native acceptance claimed |

No Agent was launched, installed or modified. Fixtures use temporary roots and in-memory databases. File parsing is shared on macOS and Windows; Windows execution and installed Codex Desktop/CLI verification remain pending.

## Synthetic evidence

Before the fix, `test_dotted_paginated_rollout_imports_usage_under_original_thread`
failed because the valid dotted page was deferred and imported no usage. A
separate contributor observed the same failure while running the Codex suite.
The repaired helper accepts either separator immediately before the final page
UUID; unrelated metadata still cannot consume a cursor or insert usage.

For both separators, a page imports 100 input / 50 cached-input / 10 output
Tokens under its original logical thread. A repeated sync and a cursor rebuild
insert no duplicate. Appending the next cumulative snapshot results in two rows
with totals of 200 input / 80 cached-input / 30 output Tokens. Request IDs retain
the page UUID and distinct event indices. A second session in the same database
retains its independent 500 input Tokens. Foreign metadata is rejected for dot,
underscore and unsupported hyphen separators without advancing a cursor.

## Verification

Checked working tree: `55b65bc3` (then `9f1ee298`, containing item 58) plus the main workspace's existing changes and
this item, on Darwin arm64, Rust 1.98.1, pnpm 10.12.3. Logs are under
`/tmp/darter-item57/`; `*final` files identify the final item-52 source run.

- `cargo test --lib --manifest-path src-tauri/Cargo.toml services::session_usage_codex::`: 55 passed, 1 real-corpus opt-in test ignored.
- `pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check`, `pnpm audit --prod`: passed.
- `pnpm test:unit`: 336 files and 6,087 tests passed.
- `cargo fmt --check`, `cargo check`, and strict `cargo clippy -- -D warnings` with the repository manifest: passed.
- Development, CI-policy, DMG, bridge, model-default, Pi identity, WorkBuddy auth/history, Doubao check-in/history, Agent reward, Qoder history, and shared-v23 recovery helper checks passed. `pnpm test:qoder-codec` failed with `qoder_codec_unavailable`; this host's installed native SDK is unavailable or unsupported.

- `cargo test --lib` and `cargo test` each completed the library target with 8,523 passed, 1 failed and 53 ignored. The failure is `proxy::qoder_codec::tests::qoder_installed_runtime_decodes_redacts_and_resigns_large_native_payload`, reporting an unavailable/unsupported installed SDK. The ordinary all-target command consequently stopped before integration targets.
- A separate `cargo test --test '*' --no-fail-fast` ran the integration targets: 164 passed and 3 failed. The failures are `profile_bundle::{added_agents_apply_and_undo_through_their_real_configuration_adapters, profiles_capture_only_the_current_supplier_for_clients_with_one_selection, supported_file_based_agents_apply_as_one_bundle_and_undo_together}`. The first two identify Qwen apply/restore, and the third fails the combined adapter apply assertion; these checks remain unresolved, outside the modified Codex usage parser. A standalone `profile_bundle` rerun reproduced the same 3 failures (30 passed); a Codex module rerun after item 58 again passed 55 with 1 ignored. No assertions were weakened or tests disabled.

The repository-wide verification is incomplete because of these failures.
No push or remote CI was performed. Native macOS/Windows/Linux and the
original attachment scenario remain unverified; this is acceptance of the
specific synthetic page-format loss only.
