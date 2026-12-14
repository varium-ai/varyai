# ZCode orphan task-index filtering

ZCode history cards previously consumed task-index summaries without inspecting
body availability. The generic empty-conversation filter deliberately preserves
unknown and missing-body states, so task-index records without a CLI session
could appear as untitled blank conversations.

List and search now check ZCode's existing read-only transcript adapter before
accepting an index summary. Confirmed missing body databases or missing selected
sessions are omitted. A supported selected session with no visible messages and
a confirmed zero prompt count is omitted as well. Untitled text, attachment
prompts and unsupported/unreadable states remain available. This does not delete
index rows, native sessions or source files, and it does not change permissions,
protocol payloads, usage counters or other Agent adapters.

The existing [empty conversation coverage matrix](agent-feature-coverage.md#empty-conversation-visibility-2026-12-14)
records the per-Agent scope before implementation. Both macOS and Windows use
the same ZCode SQLite/index reader. Native acceptance remains unverified.

A synthetic temporary-database regression covers missing databases, orphan index
entries, two blank default sessions, hidden messages, untitled text, image
attachments, body search, unsupported schemas and index preservation. Adding a
first authored prompt makes only that formerly empty session visible. The
metadata-only display path is exercised against the same disposable database to
show how the earlier index-summary behavior admitted an orphan card while list
filtering now rejects it. All six task-index rows remain stored.

## Verification for item 37

Checked main working tree over `715d6ccf` plus pre-existing changes, Darwin
arm64, Rust 1.98.1, pnpm 10.12.3. The existing filter passed before test expansion.
Removing the guard for an initial before/after check reproduced the missing-body
blank-card failure, and the guard was immediately restored. On the coordinator's
later instruction, subsequent old/new comparison stays inside the temporary-data
fixture using the metadata-only path; the main filter remains in place.

`cargo test --lib --manifest-path src-tauri/Cargo.toml -- zcode_list_filters_orphan zcode_reads_the_selected zcode_keeps_untitled missing_transcripts_are_unknown`
passed 4 tests. Results of broader applicable checks are recorded below.
Logs are under `/tmp/darter37`.

Magpie reference at `bbfa00e5f912aefb2fc9c9f43fe3ba3c3b0a604b` separates
ZCode's task-index naming from its CLI session/transcript storage
(`internal/sessions/zcode_tasks.go` and `transcript_zcode.go`), rather than using
a missing title alone as evidence of an empty conversation. This fix likewise
uses selected-session body availability; it does not delete task records.

The original attachment was unavailable, so synthetic reproduction does not
establish that these are the user's exact two default sessions. Installed
macOS/Windows client acceptance and remote CI remain pending. All mutation
fixtures use temporary SQLite stores; no real sessions or user configuration
were changed. No application was launched, replaced or installed.

Applicable check results: TypeScript, renderer build, frontend format and
production dependency audit passed; frontend unit tests passed 338 files /
6,118 tests. `cargo check` and strict `cargo clippy -- -D warnings` passed.
The broader history subset completed 235 passed, 1 failed and 28 ignored: the
failure is the concurrently added `t3_billing_tests::t3_compressed_rollout_preserves_cost_tokens_and_ledger_precedence`
(rows length 0 instead of 1 at line 48). Repository rustfmt also flags that
concurrent T3 fixture. These checks are not passed for the shared tree; the
failure and formatting were reported to its owner, without modifying the test.
The two item-owned Rust files pass rustfmt with child traversal disabled.
Full backend tests/integration were not rerun on this disk-constrained host;
focused checks do not establish full repository or cross-platform acceptance.

For diagnosis only, the history subset was rerun with the single unrelated T3
fixture explicitly skipped: 235 passed, 0 failed and 28 ignored. The result is
recorded separately in `history-isolated.log`; this does not replace the failed full-subset run above
and does not establish repository acceptance. The test remains enabled in source.
