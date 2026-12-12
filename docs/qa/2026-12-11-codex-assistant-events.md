# Codex assistant event history

## Finding and scope

The rollout reader previously projected assistant text only from `response_item.message`. It ignored both legacy `event_msg.agent_message.message` and current `event_msg.item_completed.item` records with `type: AgentMessage` and `content[].type: Text`. A rollout containing an assistant event without its protocol mirror therefore omitted that answer from Vary.

Read-only inspection of 90 installed Codex rollouts on macOS found the current completed-item format. All completed assistant events inspected also had protocol mirrors with matching native IDs; both event-before-response and response-before-event ordering occurred. This confirms the format and duplication risk, but does not reproduce the reported screenshot on its original host. No user transcript text or credentials were emitted. The original failing rollout still needs confirmation before attributing that particular screenshot conclusively to this parser gap.

## Implementation

Completed assistant events enter the timeline at their journal position. A final projection removes events mirrored by a protocol message using the native item ID, regardless of arrival order. Legacy ID-less events use occurrence counts scoped to each user protocol message. Different native IDs retain identical answers as distinct messages. Rollback clears both the timeline and its deduplication state. Only supported assistant text fields are read; reasoning, tool envelopes, unknown blocks and arbitrary metadata are not interpreted as chat text.

Event-only recovery keeps the snapshot incomplete. It improves reading without authorizing export or continuation from a protocol history that has not been verified. Existing grants and file revision checks are retained. The same Rust implementation serves Codex desktop and CLI on macOS and Windows.

## Verification

- Base revision: `438755c07`, with the new event module, native reader changes, module declaration and synthetic regressions copied into `/tmp/vary-codex-history-check`.
- Host: macOS 15.3.1 arm64; Cargo/Rust 1.98.1.
- `cargo check --tests` and strict production Clippy passed in the isolated checkout; final regression-only additions require the final compile recorded below.
- Synthetic regression cases cover legacy/current event-only text, mirrored records in either order, preview/export projections, repeated identical answers with different IDs, user-message scoping, rollback, malformed records and exclusion of reasoning/tools/unknown fields.
- Local test suites were not executed, following the user's existing instruction. Compilation is not a test pass.
- A check of the combined working tree was blocked by missing `json!` imports in unrelated, concurrent readonly-history tests. Isolated results validate this change over the stated base, not the combined working tree.
- Native screenshot reproduction, native Windows acceptance and remote CI for this uncommitted change remain pending. The running application was not launched, installed or replaced.
