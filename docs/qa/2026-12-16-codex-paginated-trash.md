# Codex paginated history recycling

## Scope and behavior

Codex CLI and Desktop use the same native history adapter on macOS and Windows. A short greeting can use paginated storage, including a single suffixed root file; the format is independent of the number of visible turns. The reported screenshot alone does not establish its native format.

Previously, paginated histories were explicitly excluded from native recycling. Native preparation failures also silently created visibility-only receipts. Codex now reports preparation errors, retaining the source and avoiding a misleading successful recycle. Other Agents retain their existing adapters and semantics; the complete inventory is recorded in agent-feature-coverage.md.

Recycling groups physical rollout pages by logical thread identity. It captures superseded branches, verified compressed equivalents and explicit native subagents. Filenames, bounded metadata, page ancestry, duplicate identities and worker ownership are checked before mutation. Forks remain independent. Source inactivity, permission grants, no-follow access and restore collision checks remain enforced. Restore returns the captured bytes without overwriting a replacement.

Permanent deletion validates every staged rollout and matches each logical thread's native rollout selector to one of its captured pages before deleting exact thread IDs and auxiliary records. A missing staged page permits only absence checks during retry. Recreated source files or a changed selector reject deletion. Windows retains the existing guarded local-drive namespace equivalence.

Older Codex visibility receipts expose native deletion even when their source is currently missing: a missing source produces a recoverable error rather than clearing the receipt. On deletion, a valid original identity is captured and persisted with a Codex staging phase before files are detached. Interrupted staging can retry or restore. Native-only deletion therefore cannot silently fall back to removing the Vary AI record.

## Synthetic verification

All fixtures use temporary native roots and SQLite databases. No real conversation was recycled or deleted.

- Initial regression failed with VaryOnly instead of NativeRecycle.
- New end-to-end fixture covers underscore and dot page names, multiple pages, superseded roots, a single-page greeting, byte-preserving restore, native thread/read-receipt cleanup and neighboring session preservation.
- Old visibility receipts upgrade to native deletion; a missing original source retains the receipt and reports an error.
- Live source files reject recycling without creating a hidden receipt; restore collisions preserve the replacement and allow retry.
- Ownership fixtures cover compressed copies, paginated explicit workers, independent forks and malformed/missing ancestry.
- Purge fixtures cover changed selectors, missing page evidence, absence-only retries and recovery refusal after native deletion.
- Windows-only namespace regression is included but cannot run on the macOS host.
- Existing export-consent regression now expects an active Codex recycle to report nativeActive, while retaining the existing behavior for Claude.

## Verification environment and limits

Checked working tree: the Codex pagination changes on top of 5d101418c597e2bb0765ec9defe7e24aaf463913, branch codex/history-and-agent-fixes, macOS arm64, rustc 1.98.1, pnpm 10.12.3. The title-card and Gemini changes were committed separately as 5d101418; they were present during verification.

Type checking, renderer build, formatter, all 6,361 frontend tests and production dependency audit passed. The first trash regression run passed 36 tests with 2 ignored. Strict Clippy passed against the final implementation, and cargo fmt --check passed. Final cargo check passed. The final history-module run passed 318 tests, with 32 explicitly ignored native/manual tests and no failures. All eight native helper groups (TRAE bridge, model default, Pi session, WorkBuddy auth/history, Doubao check-in/history and Qoder history) passed.

Full Rust run before the export regression update: 8,662 passed, 2 failed, 58 ignored. The export test expected the removed silent fallback and has been updated; the other failure is the pre-existing installed Qoder CN codec incompatibility. Helper checks passed 22 tests and failed the installed Qoder codec test with qoder_codec_unavailable. These failures are not disabled or reported as accepted.

The subsequent full cargo test --no-fail-fast run passed 8,663 library tests, failed only the installed Qoder codec library test and ignored 58. The export regression and all three new Codex pagination tests passed in that run. Integration targets passed except profile_bundle (30 passed, 3 failed): added_agents_apply_and_undo_through_their_real_configuration_adapters, profiles_capture_only_the_current_supplier_for_clients_with_one_selection, and supported_file_based_agents_apply_as_one_bundle_and_undo_together. Logs identify Qwen apply/restore failures for the first two; these were not disabled, and their cause is not established by this Codex change. Native Codex CLI/Desktop acceptance on macOS and Windows and remote CI for this change remain unverified at commit time. Successful CI run 49773891356 applies only to the earlier b3e2d970 revision.

## Remote CI and Windows fixture follow-up

Run 49790284119 for 053d0fd1 passed frontend, Linux, macOS and Windows-to-WSL2 checks. Windows passed the new pagination tests, but its library suite failed in the separately added Codex title regression at restore. The fixture retained its capability directory handle while restore attempted to remove that bin. Release that test-owned handle before restore; retain every identity, title and restore assertion. This is a test resource-lifetime correction and does not change production behavior. The focused title regression and cargo fmt --check pass locally after this fixture-only correction. The follow-up requires a fresh remote Windows result; the initial run is not reported as passing.
