# Doubao Work list-source completeness (item 33)

Pre-implementation assessment: the desktop's cached overall list explicitly
reports whether more account conversations exist. A cached page with hasMore=true
or no supported completion marker cannot establish complete history discovery.
Retain cached rows and local journals, respect archived IDs and account/profile
identity, and report the list as partial rather than fabricate missing records.
No network discovery, new grants, body extraction or SDK paging changes.

| Agent | Entry points / adapters | Runtime / UI | Verification |
| --- | --- | --- | --- |
| `claude` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `claude-desktop` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `codex` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `gemini` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `grokbuild` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `opencode` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `openclaw` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `hermes` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `pi` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `workbuddy` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `workbuddy-ai` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `qoder` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `doubaowork` | Desktop profile IndexedDB and task journals, shared macOS/Windows reader | Propagate incomplete account-list source to existing partial-list UI; preserve rows, archive and account identity | Synthetic incomplete/complete/missing-marker/two-profile cases passed on macOS; native acceptance pending |
| `trae` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `trae-intl` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `kimi` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `qwen` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `zcode` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `deepseek-harness` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `glm` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `t3code` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `bosagent` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |
| `omp` | Existing desktop/CLI and supported edition/native adapters | No list/body/protocol changes | Inventory assessed; no new native acceptance claimed |

Original evidence is only the P1 0.5.0 table title, without confirmed attachment or missing conversation IDs. This change addresses a reproducible completeness-reporting gap and does not claim to retrieve every unlisted account conversation.

## Evidence and limits

The three existing profile-layout, task-request and account catalog regressions
passed before changes. Two new isolated Chromium/V8/LevelDB fixtures then failed:
`hasMore=true` and an empty incomplete profile were both incorrectly reported
complete. The fix propagates `!catalog.complete` into the existing `scan.partial`
flag before merging account rows and local journals. Complete snapshots retain
their existing authoritative archive/exclusion behavior; incomplete snapshots
retain permitted local journals and cached rows. Missing completion markers are
also treated as uncertain. Profile owners remain separate.

Magpie source inventory and the prior source review at
`bbfa00e5f912aefb2fc9c9f43fe3ba3c3b0a604b` contain no core Doubao Work native
management-list scanner for this identity; Vary's sidebar-cache and task-journal
adapter remains the source. No upstream implementation establishes complete
retrieval of a signed-in account's uncached conversation pages.

Checked working tree over `268671c3` plus existing parallel changes on Darwin
arm64, Rust 1.98.1, pnpm 10.12.3. Logs are `/tmp/darter33`. Frontend typecheck,
renderer build, format and production audit passed; unit tests passed 338 files /
6,116 tests. No native application or account API was invoked. Test mutation
uses temporary directories only. A shared Cargo test artifact unexpectedly became
a 2,928-byte non-executable file after linking, so the first repaired test run
could not execute; a single rebuild retry is recorded separately. The original
failing-before result is available in `red.log`.

Final targeted Rust results are appended below. Full backend/CI and native
macOS/Windows list acceptance remain pending; disk constraints preclude another
full Rust build. This partial-list reporting fix does not fetch missing account
pages and does not claim original attachment acceptance.

The single Cargo retry passed all 5 selected tests (two new catalog-completeness
cases and three existing list-source/identity cases). Owned Rust files pass
rustfmt. No all-platform or original attachment acceptance is inferred.

Final static checks: `cargo check`, strict `cargo clippy -- -D warnings`, and
repository `cargo fmt --check` passed. Full Rust library/integration checks were
not rerun because of disk pressure and concurrent workers; these remain a
verification gap, rather than a passing result. Prior full-tree environment
failures and unrelated tests are not reclassified by the five targeted passes.
