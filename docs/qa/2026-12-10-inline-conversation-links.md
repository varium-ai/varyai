# Inline conversation hyperlinks

Checked working tree over `92c7afd1e6fdf9e1599966f095ba4d3b352a731a` on Darwin 24.3.0 arm64 with Node 24.11.0, pnpm 10.12.3, rustc 1.98.1 and Cargo 1.98.1. The changes are limited to the shared native-history renderer, styles, synthetic renderer tests and coverage documentation. No application was launched, installed or replaced. No native session files or configuration adapters were modified.

The original regression failed before implementation: Markdown links were removed by the Doubao renderer and displayed literally for other Agents. A second test reproduced the unlinked bare URL reported by the user. The final renderer supports Markdown labels, reference links, angle autolinks, bare HTTP(S) URLs and standalone URLs inside inline code. Inline code retains its styling. Surrounding punctuation stays outside bare link destinations, including Chinese punctuation and unmatched closing parentheses. Fenced code and historical tool records remain literal. Search highlighting stays inside the link label. Links open through the existing HTTP(S)-validated external opener on activation; errors show only the existing localized generic message. Relative, invalid and unsupported destinations have no external action. Remote images and raw HTML remain disabled.

The per-Agent fixture inventory derives from `MANAGED_APP_IDS`, maps Grok Build to its native `grok` history ID and adds external `omp`. All 22 readable identities cover user and assistant links, bare and inline-code URLs, preserved message text, invalid destinations, search marks, opener dispatch, literal tool output and disabled read grants. The inventory contract also checks the retired GLM identity and backend connection registry. These are synthetic renderer checks, not native-client acceptance.

| Check | Result |
| --- | --- |
| Initial focused regression | Failed as expected before implementation. |
| Focused renderer and inventory suite | 259 passed before the final additional per-Agent click assertions. |
| `pnpm typecheck` | Passed on final renderer code. |
| `pnpm format:check` | Passed. Changed test files formatted separately. |
| `pnpm build:renderer` | Passed. |
| `pnpm test:unit` | Final run: 330 files, 5,425 tests passed, including the final per-Agent click assertions. |
| `pnpm audit --prod` | Passed. |
| `pnpm test:dev`, CI-policy Node tests, `pnpm test:macos-dmg` | Passed. |
| `pnpm test:trae-bridge`, `pnpm test:model-default`, `pnpm test:pi-session` | Passed. |
| WorkBuddy auth, Doubao check-in, Agent rewards helper tests | Passed. |
| `python3 -B scripts/tests/recover-shared-v23.test.py` | Passed. |
| `pnpm test:qoder-codec` | Two passed, one failed: installed Qoder worker is outside the existing codec hash allowlist. Confirmed by comparing its SHA-256 with the unchanged binding registry. |
| `cargo check --manifest-path src-tauri/Cargo.toml` | Passed. |
| `cargo fmt --check --manifest-path src-tauri/Cargo.toml` | Passed. |
| `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` | Passed; existing vendored Wry warnings remain. |
| `cargo test --lib --manifest-path src-tauri/Cargo.toml` | 8,388 passed, 40 ignored, one failed: installed Qoder runtime codec test. |
| `cargo test --manifest-path src-tauri/Cargo.toml` | Same library failure; integration targets were then run separately. |
| `cargo test --manifest-path src-tauri/Cargo.toml --test '*' --no-fail-fast` | Three profile-bundle failures; other integration targets completed. Qwen profile restore/application assertions failed in unchanged backend code; cause remains unestablished. |

Rust tests used `RUST_MIN_STACK=16777216` as in CI. No checks were disabled and no assertions were weakened. The Qoder and profile-bundle failures prevent reporting full repository verification as passed. Remote CI, native macOS/Windows/Linux UI behavior, per-edition native source fidelity and actual system-browser launches remain unverified. The running application still requires the updated renderer before these working-tree changes can be observed there.

For native acceptance, compare the same conversation with the original Agent: a user-sent bare URL, an assistant inline-code URL and a named Markdown link should each stay at its original position and open the expected destination on activation. Repeat in light/dark themes, with a search match inside the link, with native reading disabled, and on macOS and Windows. Check each relevant desktop/CLI and domestic/international edition separately; recorded structured citations that do not reach `messages[].text` require an adapter-specific follow-up rather than a claim of renderer coverage.
