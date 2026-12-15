# Kimi recycle-bin title preservation

## Scope and pre-implementation coverage matrix

The requested correction is limited to Kimi Code title preservation during native
history recycling, including existing receipts. The Agent inventory was checked
against `src/config/appConfig.tsx` and the backend `access::Agent` registry.

| Agent / entry points                                                                                  | Native adapter and runtime                                                                          | UI state                                                                           | Verification                                                             |
| ----------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| Kimi Code CLI and desktop                                                                             | Shared state.json and agents/main/wire.jsonl; archive receipts and legacy moved/suppressed receipts | Preserve saved title or first main user prompt through recycle, reload and restore | Isolated synthetic regression planned; live native acceptance unverified |
| Claude Code, Claude Desktop Code, Codex CLI/desktop                                                   | Existing native readers and receipts unchanged                                                      | Unchanged                                                                          | Existing regressions to run; native acceptance unverified                |
| Gemini, Qwen, Grok, Pi, OMP, Hermes, OpenClaw                                                         | Existing native readers and receipts unchanged                                                      | Unchanged                                                                          | Existing regressions to run; native acceptance unverified                |
| OpenCode, Qoder domestic/international, WorkBuddy domestic/international, TRAE domestic/international | Existing native readers and receipts unchanged                                                      | Unchanged                                                                          | Existing regressions to run; native acceptance unverified                |
| ZCode, DeepSeek Harness, Doubao Work, T3 Code, BosAgent domestic/international                        | Existing native readers and receipts unchanged                                                      | Unchanged                                                                          | Existing regressions to run; native acceptance unverified                |
| Gateway-only / legacy GLM                                                                             | No new native recycle adapter                                                                       | Unchanged                                                                          | Out of correction scope                                                  |

The implementation uses shared platform-independent Rust. Windows-specific
verification is excluded by the task; no Windows or live application acceptance
is claimed. No installed application, real session or user grant is modified.

## Reproduction and compatibility

The normal card reader has a metadata budget for extracting the first main user
prompt when state.json has no saved title. Native recycling instead constructs
its receipt with a zero metadata budget, persisting a null title. Existing
receipts must remain readable and restorable without rewriting their manifests
or integrity hashes. Title recovery is optional and must not break recycling,
listing or restoration when the journal is missing or malformed.

## Implementation

Only Kimi receives a bounded prompt-title budget when constructing recycle
receipts and listing old Vary-only suppression records. Existing saved titles
retain precedence. Receipts that already persisted a null title derive an
optional title from their original archived session or their moved `item-0`
directory. Recovery validates the known Kimi layout, session identity and, when
available, creation timestamp before reading the main wire journal. Child-agent
and internal prompts do not become titles.

Recovery does not rewrite the old manifest, its integrity hash, the trash index
or native state. Missing, malformed or replaced sources simply retain the
existing unnamed fallback. Restore and purge semantics are unchanged, including
the original archive flags retained by legacy moved/Vary-only receipts.

## Verification

Checked on macOS 15.3.1 / Darwin 24.3.0 arm64 with Rust/Cargo 1.98.1, Node
24.11.0 and pnpm 10.12.3, starting at revision
`3b4a5df3d7ec73b15a537c293c05fb891556b6ab` on
`codex/history-and-agent-fixes`. Concurrent Claude, pricing/attribution and
Hermes/Doubao redaction changes are not part of this correction.

- Test-first isolated regression reproduced `None` in a newly saved manifest
  where the normal list card had `Synthetic question new`.
- The first two compile attempts were blocked by concurrent test-module path
  errors in Claude and Hermes/Doubao tests; their owners corrected those files.
- `CARGO_INCREMENTAL=0 cargo test --lib --manifest-path src-tauri/Cargo.toml
session_manager::history::trash -- --nocapture`: 28 passed / 1 ignored,
  including the final compressed-receipt regression. The ignored test is an
  existing opt-in native cleanup test, not native acceptance.
- Targeted Rust formatting, report Prettier and `git diff --check`: passed.
- Whole-tree `cargo fmt --check --manifest-path src-tauri/Cargo.toml`: failed
  in concurrent Claude, Hermes/Doubao and pricing test files; those changes are
  not formatted or staged here. Existing coverage-document formatting also
  remains a whole-file Prettier gap outside the added section.
- `CARGO_INCREMENTAL=0 cargo check --manifest-path src-tauri/Cargo.toml`:
  passed against the final implementation and regression files.
- Renderer typecheck/build/unit tests, full library/integration tests, Clippy,
  CI helper tests and the production dependency audit were not run for this
  bounded backend correction. These gaps were disclosed to the coordinator
  before the task-only commit; full repository and remote CI acceptance remain
  incomplete.

All mutation tests run in a marker-guarded child process with disposable HOME,
device configuration, XDG and APPDATA directories. The test asserts these roots
before creating grants, and preserves wire bytes, child-agent content and custom
state fields. It covers new, archived legacy, moved legacy and suppression-only
receipts, compressed legacy receipts, saved titles, empty/malformed/missing journals, identity replacement,
repeated reload and restoration. Native GUI, Linux, Windows, WSL2, installer and
release acceptance remain unverified; nothing is pushed.

Final implementation/regression SHA-256 values:

- `trash.rs`: `0f2c95dfe235e3156f2091bd87b1802aceaaf2ecb5f1aa389beab34936b328c0`
- `trash/kimi.rs`: `c1ee0b73e6294a9d76ffd4306eceaefe148dbae8739f386a531194ceed2f00f6`
- `trash/kimi_tests.rs`: `287620cd95a25d37354feb94ffe320d3c8527681ab0234fb88377f251f955aab`
