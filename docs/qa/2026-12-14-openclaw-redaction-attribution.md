# OpenClaw timestamp and native redaction attribution

## Observed failure

A fresh official OpenClaw CLI conversation sent through the installed VaryAI loopback gateway produced a successful reply and a committed `redact_restore` audit. The model described seeing a phone placeholder. Audit 205 had no explicit session ID and no row in `security_history_redactions`. The background worker eventually loaded the native journal but repeatedly reported zero matched candidates.

A transient loopback forwarder observed request structure only, then forwarded the original bytes to the same VaryAI endpoint. It found the authored prompt at offset 29 in the wire user text, with a valid native timestamp prefix and no suffix. The local JSONL user text remained exactly the authored prompt. OpenClaw's official `buildTimestampPrefix` and `normalizeMessagesForLlmBoundary` implementation documents this difference: wire turns receive timestamps while persisted turns stay bare. No request body, credential or private prompt is stored in this report or regression fixtures.

## Repair

Normalize one validated leading OpenClaw timestamp when computing the history correlation fingerprint. Require a recognized weekday, valid date/time, bounded single-line timezone and nonempty remaining prompt. Leave malformed or incomplete envelopes unchanged. Other Agent identities retain their existing behavior. This shared Rust path applies to macOS and Windows and the existing JSONL/SQLite ownership adapters.

The change does not rewrite forwarded requests or native records and does not relax DLP, tool authorization, source grants, explicit session constraints, time windows or ambiguity rejection. It does not backfill the earlier unlinked audit. Only future findings captured by a process running the repaired code receive the normalized fingerprint.

## Verification and limits

Synthetic regressions added before implementation cover the real timestamp shape, string and text-block content across Chat/Responses/Gemini roots, invalid timestamps, one-envelope-only normalization, other Agent identities, native source scans and asynchronous audit persistence through native card metrics. The existing disabled-policy and explicit-identity cases remain in the shared regression. Local test execution is skipped per user instruction; compilation does not establish test or native acceptance.

The actual official CLI reproduced the installed-build failure and received replies. The temporary CLI observation patch was restored byte-for-byte, temporary forwarding configuration was removed, and the original OpenClaw config and VaryAI databases were not manually modified. No application was installed, replaced or restarted. Repaired-build native badge and Windows execution remain unverified.

Final source checks on macOS arm64, Rust/Cargo 1.98.1, working-tree changes over `5c0839ed`: `cargo check --tests --manifest-path src-tauri/Cargo.toml`, production `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`, Cargo formatting and diff whitespace checks passed. Source hashes are recorded locally in `/tmp/vary-openclaw-attribution-source-manifest.json`. No local test suite was executed. Concurrent session-selection/deletion changes were preserved and are outside this repair.


## Combined submission validation (2026-12-14)

The final combined working tree over `7ce23c97` was checked on macOS 15.3.1
arm64, Rust/Cargo 1.98.1, Node 24.11.0 and pnpm 10.12.3. Typecheck, renderer
build, Prettier, production dependency audit, Cargo formatting, Cargo check and
strict production Clippy passed. Full frontend: 335 files / 5,881 tests passed.
The earlier test-execution deferrals above describe the original individual
work; this combined submission executed those regressions.

Full `cargo test --no-fail-fast` reached all targets: library 8,492 passed,
one existing installed Qoder codec failure, 51 ignored; integration 164 passed
and three Qwen profile-bundle apply/restore failures. Eleven helper suites and
CI-policy passed; the installed Qoder codec helper retains one failure. These
local failures remain explicit and no assertions/checks were weakened. Logs:
`/tmp/vary-all-final-*.log` and `/tmp/vary-all-final-helpers/`.
Native repaired OpenClaw badge, installed image rendering, per-Agent event
capture and Windows/native platform acceptance remain unverified. Remote CI
must validate the new combined revision; earlier CI results do not validate it.
