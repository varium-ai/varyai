# Codex purge fixture path ownership

## CI evidence and cause

PR 151 revision `862078a5`, CI run `49548489483`, Windows job `152556275953`
failed only `codex_purge_removes_only_the_staged_native_thread_and_owned_rows`.
The `rollout_identity compressed=false` log precedes `sessionHistory.changed`
at `trash/tests.rs:234`, before any irreversible database cleanup.

The fixture built its manifest-owned path from `root = tmp.path().canonicalize()`
but inserted the SQLite `threads.rollout_path` using `tmp.path()`. These are not
necessarily the same lexical path. On the local macOS host, the temporary spelling
was under `/var/folders/...`, while its canonical root was under
`/private/var/folders/...`. Windows can likewise change temporary path spelling
when canonicalizing it. The test had provided contradictory ownership evidence;
this does not justify relaxing production deletion checks.

## Scoped repair and preserved protections

- Insert the rollout path using the same canonical root as manifest processing.
- Write an explicit local `sqlite_home` to isolate database discovery from any
  ambient `CODEX_SQLITE_HOME` override without mutating process environment.
- Persist and hash-read the manifest before recovery/purge, verify its selected
  path and assert the original rollout is absent while its staged evidence exists.
- Preserve repeated purge and reject same-ID replacement without entering the
  irreversible callback. The replacement's associated tool row remains intact.
- Verify the neighboring thread and foreign-key tool row, receipt, model ID and
  unrelated spawn edge survive; both owned parent/child spawn edges are removed.
- Keep the staged rollout and manifest evidence after the rejected replacement.

No production source changed. Codex CLI/desktop adapters on macOS, Linux and
Windows continue using the same exact ownership checks. All other Agent adapters
are unchanged; this test-only repair adds no native feature acceptance claim.

## Validation scope

All Cargo commands use `CARGO_INCREMENTAL=0`. The first local test link failed
with disk exhaustion (`errno=28`), and the first `cargo check --tests` also ran out
of space while compiling dependencies. Only failed generated artifacts inside
this project's `src-tauri/target` were reclaimed; user data was not removed.
The retry uses CI's zero-debug Cargo profile settings to reuse existing artifacts.

The final `cargo check --tests` retry passed with
`CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`, including the strengthened
row-count assertions; `cargo fmt --check` and `git diff --check` passed. The final
`cargo test ... codex_purge` could not execute because the library build again ran
out of disk space. It is not reported as a passing runtime test.

The original remote Linux job and frontend checks passed. The completed original
macOS log (`152556275938`) reports 8,635 passed, 2 failed, 57 ignored: the same
Codex path fixture and a separate ZCode missing-preview fixture. Fresh
exact-revision Windows/macOS/Linux CI remains required.

## Separate ZCode fixture repair

The missing-preview fixture built its companion database below the noncanonical
temporary directory. On macOS, this can include the `/var` symlink while the
metadata reader opens immutable SQLite with `SQLITE_OPEN_NOFOLLOW`; the original
job failed at the first supposedly empty-store read with
`sessionHistory.incomplete`. The fixture now canonicalizes its temporary root
before creating `.zcode/v2` and `.zcode/cli/db/db.sqlite`. No production path,
no-follow, completeness or missing-session check was relaxed.

The fixture additionally verifies the resolved companion-store location, checks
that each of the four supported tables blocks missing-session acceptance when it
contains the session, then accepts again after cleanup. Child sessions referring
to either prefixed or unprefixed parent IDs must also block acceptance. Malformed
preview checks remain, followed by a final valid empty-store check.

`cargo check --tests` and Rust formatting passed with this separate repair.
After disk space became available, the exact
`missing_preview_requires_an_empty_companion_store` runtime regression passed on
macOS (1 passed, 0 failed). Fresh remote CI remains a separate acceptance gate.

## Final runtime verification

After the earlier disk failures, both `codex_purge` runtime tests passed on macOS,
including repeated removal, replacement protection, all neighboring/associated
row checks and missing-stage retry. The complete
`session_manager::history::trash::tests` suite then passed 13/13. Both commands
used `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`.
The earlier blocked runtime attempts remain documented as infrastructure failures,
not successful runs. The source repairs were pushed independently as `f1dc313f`
(Codex fixture) and `f7ddf8db` (ZCode fixture), each with `0 / 0` divergence.
Exact final-revision remote CI remains pending; no cross-platform pass is claimed.
