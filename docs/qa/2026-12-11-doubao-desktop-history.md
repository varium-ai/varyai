# Doubao Work desktop transcript reading

## Behavior

Conversation History automatically reads the selected Doubao Work conversation through the signed-in desktop SDK. The historical `read_doubao_account_history` IPC name is retained, but its implementation no longer starts a CLI. The command returns bounded pages with a cursor and explicit completeness. The renderer orders earlier pages chronologically, offers loading earlier messages, and supports bounded in-conversation search. CLI export instructions and the CLI resume-command action are removed in all four runtime languages.

The implementation reads supported visible text blocks and ordinary `content_type=1` messages whose JSON object has a string `text` field. Task messages often have an empty legacy `content` string; ordinary chats use that field instead. Only the explicit top-level typed text field is extracted; arrays, nested tool objects, malformed JSON and unsupported content types remain partial. It does not expose thinking, raw tool inputs, attachment contents, cookies or tokens. Unsupported or omitted content keeps completeness false. Each page is limited to 20 native records, 128 KiB per message and 192 KiB of projected text. Cursors must make numerical progress and be exactly representable. Initial and subsequent page failures retain available local or previously loaded text.

The existing local-reading grant and Doubao native-connection consent are required. The selected profile's current IndexedDB snapshot supplies its account owner. The signed-in desktop account must match before and after each SDK call; the Rust command revalidates the grant, visibility, owner and connection consent before returning text. No account switch or client launch is performed. Sidebar metadata alone has unknown total turns.

Endpoint discovery covers macOS and Windows using the existing Doubao native connection implementation. The shared Chromium evaluation transport preserves the existing check-in wrapper. Desktop SDK modules are resolved by source identifiers, never fixed build module IDs.

## Verification

Host: macOS 15.3.1 arm64, Rust 1.98.1, Node.js 24.11.0, pnpm 10.12.3. Working tree over `438755c07`, with ongoing copy-feedback, subscription-login and TRAE recovery work preserved.

A read-only installed-client prototype read three conversations: two reached the native end of pagination, and one reached a deliberate six-page bound. The final helper read 16 text messages followed by 11 earlier text messages from one selected conversation. The first page contained 6,645 projected characters. Both pages conservatively remained partial because some native records contained only unsupported/nontext content. A request with a deliberately mismatched expected account was rejected; the signed-in account remained unchanged. No message text or credential was printed or persisted as a fixture. This validates the native helper on the installed macOS client, not the final installed Vary UI or Windows.

Synthetic fixtures were added for automatic renderer loading, local fallback on desktop failure, pagination, visible-text extraction, thinking/tool exclusion, account mismatch and mid-request account switches, invalid/repeated cursors, unsupported rows, Rust page validation and profile ownership. The new helper suite is registered in CI. Per the user's earlier instruction, no local test suites were executed; fixture execution remains pending.

TypeScript, renderer build, frontend formatting and JavaScript syntax checks passed. An initial Rust check found missing imports and a visibility warning; those were corrected. Another Rust check ran out of disk space; regenerable crate incremental caches were removed, and `CARGO_INCREMENTAL=0 cargo check --tests --manifest-path src-tauri/Cargo.toml` then passed. `CARGO_INCREMENTAL=0 cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` and Rust formatting checks passed. Native Windows, full renderer interaction, remote CI and signed application/release acceptance remain pending. The running application was not replaced.

## Ordinary chat follow-up

The user's subsequent screenshot identified ordinary chats not covered by the initial block-only projection. Before the fix, the final helper returned zero text messages from five matching account conversations despite successful native responses. Shape-only inspection found `content_type=1`, empty blocks and a JSON `content` object containing visible `text`. No private message text was printed.

After adding the typed JSON-text projection, the same five selected conversations returned 19, 9, 8, 20 and 5 visible messages respectively, each including user and assistant text. The eight-message sample reached the native end of history and was complete. Two samples had more pages, while the other two remained partial due to omitted unsupported/nontext content. The account remained unchanged. This directly verifies the previously missing ordinary-chat format on macOS; Windows and installed Vary UI acceptance remain pending.

The helper and fixture JavaScript syntax and formatting checks passed. New fixtures cover both roles, excluded thinking/tool fields, malformed JSON, wrong content types, arrays, nested tool inputs and nonstring/empty text. Following the user's instruction, local fixture suites were not executed. Earlier Rust compilation results predate this embedded script change; a final build of this script revision and remote CI remain pending.
