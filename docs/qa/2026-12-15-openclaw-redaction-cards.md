# OpenClaw repeated-session redaction card counts

## Scope and pre-implementation coverage

The supplied screenshot points to the bottom-right redaction count on native
conversation cards, not a transcript masking notification. The existing card
must show only committed, attributable gateway redactions. Titles and phone-like
text are not evidence that masking occurred. Native transcript bytes and proxy
requests/responses must remain unchanged. No new local-display masking is added.

The shared history attribution path covers the complete `APP_IDS` and backend
`Agent::ALL` inventories. Existing CLI/desktop, domestic/international and native
JSONL/SQLite adapters are retained. The change is platform-independent Rust;
Windows-specific investigations are outside this assignment and no Windows
execution is claimed.

| Agent              | Entry points / adapters                                      | Runtime and UI                                                          | Verification                                                                                                                   |
| ------------------ | ------------------------------------------------------------ | ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| `claude`           | Existing CLI/native/proxy readers                            | Shared conservative headerless correlation; card uses committed count   | Synthetic only; native pending                                                                                                 |
| `claude-desktop`   | Existing desktop/native/proxy readers                        | Same; explicit identity preserved                                       | Synthetic only; native pending                                                                                                 |
| `codex`            | Existing CLI/desktop/native/proxy readers                    | Same                                                                    | Synthetic only; native pending                                                                                                 |
| `gemini`           | Existing CLI/native/proxy readers                            | Same                                                                    | Synthetic only; native pending                                                                                                 |
| `grokbuild`        | Existing CLI/native/proxy readers (`grok`)                   | Same                                                                    | Synthetic only; native pending                                                                                                 |
| `opencode`         | Existing CLI/native/proxy readers                            | Same                                                                    | Synthetic only; native pending                                                                                                 |
| `openclaw`         | Official CLI, existing desktop, JSONL/SQLite, proxy metadata | Same; delayed repeated journal must not settle on an older conversation | Six live CLI sessions; repaired-source native capture replay and renderer checks recorded below; installed repaired UI pending |
| `hermes`           | Existing CLI/native/proxy readers                            | Same; fractional timestamp handling retained                            | Synthetic only; native pending                                                                                                 |
| `pi`               | Existing CLI/native/proxy readers                            | Same; OMP ambiguity retained                                            | Synthetic only; native pending                                                                                                 |
| `omp`              | Existing external Pi-compatible/native/proxy readers         | Same                                                                    | Synthetic only; native pending                                                                                                 |
| `workbuddy`        | Existing China desktop/native/proxy readers                  | Same                                                                    | Synthetic only; native pending                                                                                                 |
| `workbuddy-ai`     | Existing international desktop/native/proxy readers          | Same                                                                    | Synthetic only; native pending                                                                                                 |
| `qoder`            | Existing CLI/desktop/native/proxy readers                    | Same                                                                    | Synthetic only; native pending                                                                                                 |
| `doubaowork`       | Existing desktop/native/proxy/account readers                | Same; account transcript path unchanged                                 | Synthetic only; native pending                                                                                                 |
| `trae`             | Existing China desktop/native/proxy readers                  | Same                                                                    | Synthetic only; native pending                                                                                                 |
| `trae-intl`        | Existing international desktop/native/proxy readers          | Same                                                                    | Synthetic only; native pending                                                                                                 |
| `kimi`             | Existing CLI/native/proxy readers                            | Same                                                                    | Synthetic only; native pending                                                                                                 |
| `qwen`             | Existing CLI/native/proxy readers                            | Same                                                                    | Synthetic only; native pending                                                                                                 |
| `zcode`            | Existing CLI/desktop/native/proxy readers                    | Same                                                                    | Synthetic only; native pending                                                                                                 |
| `deepseek-harness` | Existing desktop/native/proxy readers                        | Same                                                                    | Synthetic only; native pending                                                                                                 |
| `t3code`           | Existing desktop/native/proxy readers                        | Same                                                                    | Synthetic only; native pending                                                                                                 |
| `bosagent`         | Existing desktop/native/proxy readers                        | Same                                                                    | Synthetic only; native pending                                                                                                 |
| `glm`              | Historical compatibility identity; no native history reader  | No new entry point or acceptance claim                                  | Not a current `Agent::ALL` identity                                                                                            |

## Live reproduction

On macOS 15.3.1 arm64, the existing installed Vary AI 0.5.0 process was left
running. Official OpenClaw CLI reported `2026.6.35 (c283867)`. Six separate UUID
sessions were created using its ordinary `agent --local --agent main --session-id`
entry point and the existing loopback VaryAI connection. Configuration,
credentials and prior conversations were not changed. No channel delivery was
requested. Only synthetic phone fixtures and ordinary text were submitted.

| Input shape                                                         | Live response | Audit / native link                              |
| ------------------------------------------------------------------- | ------------- | ------------------------------------------------ |
| Explicit synthetic phone, 138 prefix                                | Success       | Audit 212, link present                          |
| Chinese text and colon followed by bare synthetic phone, 152 prefix | Success       | Audit 213, link present                          |
| Same bare shape, 138 prefix                                         | Success       | Audit 212, link present                          |
| Explicit synthetic phone, 152 prefix                                | Success       | Audit 213, link present                          |
| Another new session repeating the bare 152 input                    | Success       | Audit 213 updated, link **missing**              |
| Ordinary text                                                       | Success       | No phone finding and no redaction link (correct) |

Seven OpenClaw proxy requests returned HTTP 200 (one session performed an
additional request). The two synthetic phone identities aggregated to audit
212 (`trigger_count=2`) and 213 (`trigger_count=4`). Aggregation itself did not
lose the finding. The local metadata-only gateway history had no explicit wire
session IDs, making native fingerprint correlation necessary.

The failed repeated session had a user timestamp at 07:15:21.456Z, while its
journal was not discoverable at the 07:15:22.279Z attribution scan. That scan
matched the older identical input and logged `inserted=0`; the old mapping
already existed. The journal's final write completed around 07:15:26.318Z.
The background worker had already stopped retrying, so the new card never
received an attributable count. Neither the 152 prefix nor Chinese punctuation
prevented actual gateway masking.

## Repair and limits

Retain the existing 60-second candidate scan and five-second ambiguity margin,
including all runner-up candidates. For an absent explicit session identity,
the default limit is three seconds. For OpenClaw, a timestamped user turn
can precede its gateway finding by up to ten seconds. Journal modification
times and future timestamps retain the three-second bound.
A stale identical prompt is insufficient evidence and remains
pending for bounded background retries. Explicit session IDs retain the existing
strict identity constraint and time window. Millisecond, second, fractional and
RFC3339 timestamp parsing is unchanged.

An existing mapping (`INSERT OR IGNORE` inserts zero rows) no longer terminates
headerless correlation retries. Ambiguous headerless candidates also remain
pending within the existing retry budget. The existing primary key keeps
retries idempotent and the card count remains per distinct committed audit.
Near-simultaneous indistinguishable sessions remain unaccepted/ambiguous rather
than receiving invented counts. Old unlinked audit rows cannot safely be
backfilled from titles or matched masked snippets; they remain a compatibility
gap, not a false masking claim.

## Verification

The regression was executed before implementation and failed by selecting the
older session before the current journal was available. Log:
`/tmp/vary-openclaw-card-before.log`.

The six live journals were copied read-only into temporary storage and replayed
through the repaired native scan with delayed discovery, in-memory audit
persistence and production native-card metric projection. Source journals were
byte-compared afterward. The synthetic ordinary-text control remains zero.
The capture manifest and raw CLI outputs remain local-only under a private
temporary directory and are not committed or printed in reports. This is
native-capture replay, not an installed repaired-build live UI acceptance.

Local verification used macOS 15.3.1 arm64, Rust/Cargo 1.98.1, Node 24.11.0 and
pnpm 10.12.3, with `CARGO_INCREMENTAL=0`, on the shared working tree based on
`7aaa7a9b` plus this repair and concurrent pricing changes. The checked repair
files are this report, the coverage-ledger section, `redactions.rs`,
`openclaw_redaction_tests.rs` and `OpenClawRedactionCards.test.tsx`.

- Typecheck, renderer build, frontend formatting and production dependency audit
  passed; the full frontend suite passed 345 files / 6,329 tests.
- Shared attribution regressions and the opt-in real-journal replay passed;
  explicit identity, enabled/disabled inspection (existing regression), byte
  preservation, same-request idempotency and close-session ambiguity remain
  covered. Direct isolated `settle` regression passed in the full library run.
- Cargo check, production strict Clippy and Rust formatting passed. The exact
  unfiltered full Cargo run reported 8,599 passed / one installed Qoder codec
  failure / 55 ignored, and stopped before integration targets. A supplemental
  run explicitly skipping that known failure passed the library and reached
  integration, where three existing profile-bundle failures remained. Neither
  failing assertions nor required checks were weakened. Full backend acceptance
  is incomplete, not passed.
- Development, CI policy, macOS packaging helper, TRAE bridge, model default, Pi,
  WorkBuddy auth/history, Doubao checkin/history, Qoder history, rewards and shared
  recovery helpers passed. The installed Qoder codec helper failed with
  `qoder_codec_unavailable`, consistent with the library failure.
- Logs are `/tmp/vary-openclaw-{typecheck,build,unit,format,audit,cargo-check,clippy,lib,all,all-except-known}.log`,
  `/tmp/vary-openclaw-card-{before,after,replay,render,fmt}.log` and
  `/tmp/vary-openclaw-helpers/`. Concurrent pricing edits are not included in this
  repair commit and these results do not establish acceptance of later edits.

No application was
installed, replaced, restarted or launched as a verification step. Cross-platform
CI, repaired installed UI and the reporter's original PC remain unverified.
