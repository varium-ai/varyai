# Claude Code split native message preservation

## Scope and evidence

The existing native API-error/interruption classifier remains unchanged. A
read-only aggregate inspection of 43 local Claude Code journals found:

- Five assistant fragments outside the selected parent chain, all sharing an
  active assistant `message.id`: three thinking fragments and two text
  fragments. The tool-result row points to an earlier tool-call fragment,
  bypassing subsequent thinking/text fragments of that same native response.
- Zero ordinary user messages outside the selected parent chain: all 46
  ordinary user messages (45 string rows and 1 text-block array row) sit on
  the active `parentUuid` chain and decode as `user` turns. The remaining
  user-typed rows are 3 `tool_result` envelopes, 1 `[Request interrupted by
user]` notice, 2 `isMeta` local-command caveats, and 4 runtime-tag rows
  (`<command-name>` / `<local-command-stdout>`). Five files contain zero
  conversation turns (4 local-command/informational metadata files and 1
  `/clear` local-command session).

No transcript content, identities, configuration or source paths are included
here. Source files remain read-only; no Agent or application was launched.

The reader must preserve connected, explicitly identified text fragments of the
active assistant message and all ordinary active-chain user messages without
replaying unrelated branches, sidechains, metadata or reasoning. Compaction and
runtime-prefix handling are separate existing behaviors and are not changed by
this repair.

## Pre-implementation coverage matrix

Inventory: `src/config/appConfig.tsx`, backend connection registry, and history
Agent registry. This requested fix is restricted to Claude Code native history;
it is not a new cross-Agent policy or a tool-security feature.

| Agent / edition                         | Entry / native adapter                         | Runtime and UI state                                                                                        | Verification                                                                                                          |
| --------------------------------------- | ---------------------------------------------- | ----------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| Claude Code CLI                         | Native project JSONL / streamed Claude decoder | Restore connected fragments of selected assistant messages to existing history, export and converted copies | 10 synthetic tests passed; native read-only acceptance passed for 43 journals, 2 text fragments and 46 ordinary users |
| Claude Desktop Code / Cowork            | Separate readonly desktop adapters             | Unchanged; no new format inference                                                                          | No new native acceptance                                                                                              |
| Codex CLI / Desktop                     | Codex journal decoder                          | Source decoding unchanged; converted Claude text verified                                                   | Synthetic conversion regression passed; no new native acceptance                                                      |
| Gemini CLI                              | Existing native adapter                        | Unchanged                                                                                                   | No new native acceptance                                                                                              |
| Grok Build                              | Existing native adapter                        | Unchanged                                                                                                   | No new native acceptance                                                                                              |
| OpenCode CLI / Desktop                  | Existing native adapters                       | Unchanged                                                                                                   | No new native acceptance                                                                                              |
| OpenClaw                                | Existing native adapter                        | Unchanged                                                                                                   | No new native acceptance                                                                                              |
| Hermes                                  | Existing native adapter                        | Unchanged                                                                                                   | No new native acceptance                                                                                              |
| Pi / oh-my-pi                           | Existing separate native adapters              | Unchanged                                                                                                   | No new native acceptance                                                                                              |
| WorkBuddy China / International         | Existing separate native adapters              | Unchanged                                                                                                   | No new native acceptance                                                                                              |
| Qoder domestic / international / CLI    | Existing native adapters                       | Unchanged                                                                                                   | No new native acceptance                                                                                              |
| Doubao Work                             | Existing account adapter                       | Unchanged                                                                                                   | No new native acceptance                                                                                              |
| TRAE China / International              | Existing native adapters                       | Unchanged                                                                                                   | No new native acceptance                                                                                              |
| Kimi                                    | Existing native adapter                        | Unchanged                                                                                                   | No new native acceptance                                                                                              |
| Qwen                                    | Existing native adapter                        | Unchanged                                                                                                   | No new native acceptance                                                                                              |
| ZCode desktop / CLI                     | Existing native adapters                       | Unchanged                                                                                                   | No new native acceptance                                                                                              |
| DeepSeek Harness                        | Existing native adapter                        | Unchanged                                                                                                   | No new native acceptance                                                                                              |
| T3 Code                                 | Existing native adapter                        | Unchanged                                                                                                   | No new native acceptance                                                                                              |
| BosAgent China / International / legacy | Existing native adapters                       | Unchanged                                                                                                   | No new native acceptance                                                                                              |
| Historical GLM                          | Compatibility identity                         | Unchanged                                                                                                   | No new native acceptance                                                                                              |

The repair is portable parser logic with no platform-specific implementation.
Windows-specific execution is excluded by the task. Native UI acceptance,
cross-platform CI and full repository verification are not established by the
read-only evidence or synthetic fixtures.

## Verification

- Read-only aggregate structural audit of 43 local Claude Code journals
  confirmed 2 split assistant text fragments (now recovered), 3 hidden thinking
  fragments, and 46/46 ordinary user messages (45 string + 1 text-block array)
  preserved on the active chain without modifying source files.
- Independent synthetic regression
  `claude_native_preserves_ordinary_user_messages_across_formats_and_split_replies`
  and updated read-only acceptance test
  `claude_native_split_message_read_only_acceptance_without_content` added in
  `src-tauri/src/session_manager/history/claude_event_tests.rs` both passed.

### Independent working-tree verification

Checked on macOS arm64 with Rust/Cargo 1.98.1 and pnpm 10.12.3, on
`codex/history-and-agent-fixes` based on `5b90d4b0`, including the supplied
uncommitted Claude parser/tests and concurrent unrelated working-tree changes.
All Cargo commands used `CARGO_INCREMENTAL=0` and ran serially. The test module
is `session_manager::history::native::claude_event_tests`, not
`session_manager::history::claude_event_tests`; the latter filter would not
exercise this suite.

```bash
CARGO_INCREMENTAL=0 cargo test --lib --manifest-path src-tauri/Cargo.toml session_manager::history::native::claude_event_tests -- --nocapture
VARY_TEST_CLAUDE_SPLIT_HISTORY="$HOME/.claude" VARY_TEST_CLAUDE_SPLIT_EXPECTED_JOURNALS=43 CARGO_INCREMENTAL=0 cargo test --lib --manifest-path src-tauri/Cargo.toml session_manager::history::native::claude_event_tests::claude_native_split_message_read_only_acceptance_without_content -- --ignored --exact --nocapture
```

- Focused suite: 10 passed, 1 opt-in native test ignored by default. The suite
  also passed during both full library runs after final test formatting.
- Explicit native run: 1 passed, checking exactly 43 journals, 2 restored text
  fragments and 46 ordinary user messages. Source-byte equality is checked
  even for journals with no relevant turns. Only aggregate counts are printed.
- `pnpm typecheck`, `pnpm build:renderer`, `pnpm test:unit` (346 files / 6,335
  tests), `pnpm format:check`, `pnpm audit --prod`, Cargo check and Clippy with
  `-- -D warnings` passed.
- Development, macOS DMG, TRAE bridge, model-default, Pi session, WorkBuddy
  check-in/history, Doubao check-in, Agent rewards, CI policy and shared-v23
  recovery helper tests passed. `pnpm test:qoder-codec` failed in its installed
  runtime case with `qoder_codec_unavailable`; two helper cases passed.
- Both `cargo test --lib` and `cargo test` reported 8,626 passed, 4 failed and
  57 ignored, stopping before integration acceptance. Failures are outside the
  changed Claude parser: Hermes official-installer assertion, installed Qoder
  codec availability, Codex purge identity (`sessionHistory.changed`), and ZCode
  companion preview (`sessionHistory.incomplete`). They remain unresolved;
  no baseline comparison or root-cause acceptance is claimed.
- Repository `cargo fmt --check` found formatting differences in concurrent
  Hermes/Doubao and pricing test files; neither belongs to this repair. The
  owned `native.rs` and `claude_event_tests.rs` pass standalone Rust formatting.
- A later redundant focused rerun attempted recompilation after concurrent
  unrelated Rust edits and failed before running tests: rustc reported
  `No space left on device`. The preceding successful focused/native checks
  and both full runs cover the final owned Rust sources, not those later
  unrelated edits. Disk capacity must be restored before further Cargo work.

Full repository and cross-platform acceptance remain incomplete. No application
was launched, no Windows-specific execution or Lark access was performed, and
no branch, worktree, PR or push was created.
