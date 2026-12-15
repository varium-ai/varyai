# Codex ordinary-file body search

Ordinary Codex rollout files previously searched only their first 24 MiB. A visible reply after that boundary was omitted even when detail browsing could read it. Body search now streams every record through the native text and identity decoder and discards processed turns and mirror bookkeeping. It reads through EOF to honor later rollback/identity failures, ignores tool inputs and reasoning, and returns metadata-only matches. Complete final JSON records without a newline and compressed rollouts are supported. Existing per-record size limits remain in place.

This correction changes the ordinary Codex CLI/Desktop file path shared on macOS and Windows. Existing paginated search keeps its reader; unpublished page-chain improvements remain separate and are not acceptance evidence for this commit. Claude and other Agent adapters, permissions and runtime UI retain their existing behavior. See the full per-Agent inventory in [the coverage ledger](agent-feature-coverage.md#codex-plain-file-streaming-search-2026-12-14).

## Read-only Magpie comparison

Checked yetone/magpie main revision `8e0b4906a75287a859d2dc7ec85e6b48aedb8483` through GitHub:

- [internal/sessions/search.go](https://github.com/yetone/magpie/blob/8e0b4906a75287a859d2dc7ec85e6b48aedb8483/internal/sessions/search.go): `mayHold` scans bounded buffers and `SearchSession` feeds parsed transcript parts to a matcher. Adopt the bounded streaming principle while preserving VaryAI's native text/identity rules.
- [internal/sessions/said_index.go](https://github.com/yetone/magpie/blob/8e0b4906a75287a859d2dc7ec85e6b48aedb8483/internal/sessions/said_index.go): `saidRead` incrementally indexes parts at complete-line boundaries. Persistent indexing would need separate invalidation and permission design and is outside this correction.
- [internal/sessions/codex_long_session_test.go](https://github.com/yetone/magpie/blob/8e0b4906a75287a859d2dc7ec85e6b48aedb8483/internal/sessions/codex_long_session_test.go): verifies append-only work in long rollouts.

## Verification

The ordinary-file patch was initially isolated over `8d230968` and then aligned with `eb85f460`, excluding unpublished working-tree page-chain, accounting and security changes. Host: macOS 15.3.1 arm64, Rust/Cargo 1.98.1, Node 24.11.0, pnpm 10.12.3. Tests use temporary synthetic files; no installed app or private transcript was accessed. No push or native release acceptance is claimed.

Test-first on the earlier combined working tree reproduced the >24 MiB omission, including English/Chinese tail terms and a final record without newline. Ordinary-file tests also cover compressed tails/source preservation, hidden sessions, list pagination, identity mismatch, malformed records, runtime text, tool inputs, reasoning, recovered replies and rollback. Final isolated checks and memory results are recorded below. Native client and Windows/Linux/remote CI acceptance remain pending.

### Isolated ordinary-file results

On `8d230968` plus only this ordinary-file patch:

- Ordinary-file search: 4 passed, 1 explicit memory probe ignored by default.
- `pnpm typecheck`, renderer build, frontend format, production audit: passed. Full frontend unit suite: 336 files / 6,071 passed. Required helper checks passed except the installed Qoder codec (`qoder_codec_unavailable`).
- `cargo check` and strict production Clippy passed. Changed Rust files passed standalone formatting. Repository `cargo fmt --check` reports only existing HEAD formatting in `codex_pages.rs`, `publish.rs` and history `tests.rs`; those unrelated files are excluded from the ordinary-file commit.
- Full `cargo test`: library 8,507 passed / 2 failed / 52 ignored. Failures: unavailable installed Qoder codec and `codex_unrelated_legacy_filename_does_not_block_owned_family_selection` (the earlier PR #148 CI follow-up addresses this pre-existing cleanup case). Integration does not run after a library failure.
- Separate `cargo test --test '*'`: initial integration targets passed; Profile Bundle had 30 passed / 3 failed in the same previously documented Qwen selection restoration, apply rollback and all-adapter apply cases. Targets after that stop remain unverified. No assertion was weakened.

The parent advanced to `eb85f460` (Codex cache-write fix); the isolated tree was updated to that parent and ordinary-search/cache-write checks rerun before submission. The source patch remains separate from unpublished page-chain/security/history changes. Full acceptance remains incomplete because of the failures above and unavailable native/cross-platform CI results. Logs are under `/tmp/mantaray-50-plain`.

Prior explicit semantic-reader memory probes processed 256 MiB and 1 GiB of synthetic text at approximately 21.7 MB and 22.1 MB peak RSS. These establish bounded decoder memory, not native installed-client acceptance; the ordinary-file probe remains available for independent execution.

Final isolated checks over `eb85f460` plus the exact ordinary-file patch: search 4 passed / 1 memory probe ignored by default; history 215 passed / 1 pre-existing legacy-cleanup failure / 28 ignored; cache-write compatibility 1 passed; Agent inventory matrix 1 passed. No new search failure appeared. These recorded failures were disclosed before committing.
