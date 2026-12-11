# Daily routing counters

## Product behavior

The routing overview and group request column count requests received during the current local calendar day. Request, retried/switched and failed gateway request labels explicitly say Today in English, Simplified Chinese, Traditional Chinese and Japanese. The scope notice explains local time, restart retention and attribution of cross-midnight outcomes to the receipt day. These remain gateway-request counts, not user-message counts. One request contributes at most one retry/switch and one terminal failure.

Stopping the gateway clears live animations but keeps today's counters. Restarting Vary restores today's persisted totals. A new local date displays a fresh total. The settings-embedded group editor uses the same daily counts as the main routing page; it no longer displays lifetime group counts under a daily label.

## Implementation

The trace store maintains a bounded local-day aggregate separate from its 60-row live deque and 2,000-row history view. `routing-history/daily-counters.json` contains only dates, counts and group IDs, with a maximum of two days and 4,096 group IDs per day. Previous-day attribution is retained for requests finishing across midnight. Existing lifetime group accounting remains stored for compatibility, but is no longer the UI's daily source.

Forwarding changes aggregate memory and makes a nonblocking coalesced queue send. A dedicated worker serializes and atomically writes snapshots with private file permissions. Normal shutdown uses the existing asynchronous persistence flush boundary. Persistence errors are sanitized and never affect forwarding. Abrupt termination or storage failure can lose pending asynchronous updates; this is not synchronous transactional request accounting. Invalid aggregate files are refused rather than overwritten. No message text, tool input, credential, endpoint or native session ID is stored.

This is a new aggregate format. Earlier process-only overview totals cannot be reconstructed exactly from bounded history, and lifetime group totals cannot be attributed to dates. They are not copied into today's totals. First use of the new format starts collecting daily totals from that point.

## Verification

Host: macOS 15.3.1 arm64, Rust 1.98.1, Node 24.11.0, pnpm 10.12.3. Changes were developed over `438755c07` with other ongoing work preserved. Backend checks use isolated `/tmp/vary-routing-daily-check`; those checks do not validate unrelated main-worktree edits.

Fixtures cover restart restoration without live rows, all history Agent identities, duplicate finish/group observations, trace eviction independence, cross-midnight receipt-day attribution, day rollover, malformed storage, and counters retained while the gateway is stopped. No local test suites were executed per the user's earlier instruction. Native macOS/Windows restart behavior and remote CI remain pending.

TypeScript, renderer build and frontend formatting passed. An initial isolated `cargo check --tests` passed; strict Clippy exposed an obsolete production-only lifetime-count accessor, which was limited to its remaining compatibility tests. Final isolated `CARGO_INCREMENTAL=0 cargo check --tests --manifest-path src-tauri/Cargo.toml`, `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` and Rust formatting checks passed. All seven backend files match the main worktree byte-for-byte. The running application was not launched, stopped, installed or replaced.
