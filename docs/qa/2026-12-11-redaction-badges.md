# Native conversation redaction badges

The reported Qwen conversation has no badge because a committed redaction finding is not necessarily associated with its native conversation. Read-only local metadata inspection found four Qwen `redact_restore` audit rows without a supplied session ID and no persisted Qwen native links. This establishes missing attribution, not missing masking. Historical unmatched rows cannot be safely reconstructed from stored audit snippets: prompt fingerprints are process-keyed and raw private prompts are not persisted for correlation.

Every active history Agent already uses the same card badge, transcript count, distinct committed-audit projection and payload-free `security-audit-recorded` refresh. The implementation audit compared frontend `APP_IDS`, managed connection registries and all 22 history owners, including oh-my-pi and both WorkBuddy/TRAE editions. Legacy GLM is explicitly excluded from native cards because it has no active native-history adapter.

Correlation now receives the gateway Agent identity in ordinary inspection, reversible native Chat/Messages/Gemini admission and Responses admission. Qwen's complete standalone `qwen:user-prompt-submit-context` blocks are omitted only from its correlation fingerprint. WorkBuddy China and International fingerprints unwrap a complete `user_query` envelope after optional complete system reminders, matching their native journal reader. These operations do not rewrite the forwarded body or native history. Unrecognized, incomplete and trailing user text remain part of the fingerprint. Another Agent cannot acquire these normalization rules.

The shared scanner now recognizes compressed JSONL names when dating a final undated user turn. It still refuses to date an earlier user prompt using a later assistant write, or a database/index timestamp alone. Existing consent, maximum candidate/text limits, timestamp window, explicit identity checks and ambiguous-match rejection remain in force. The tests first reproduced wrapper and compressed-name failures before the fixes.

| Agent / edition | Badge state and native attribution | Synthetic verification in this change |
| --- | --- | --- |
| Claude Code | Existing shared badge and Claude journal scan | Native JSONL scan, exact owner, stale turn |
| Claude Desktop Code / Cowork | Existing shared badge; available embedded transcripts or explicit identity | Desktop embedded journal scan; metadata-only records still need explicit identity |
| Codex CLI / Desktop | Existing shared badge and Responses/rollout identity | Rollout response-item scan |
| Gemini CLI | Existing shared badge; request context normalization | Inspection, asynchronous commit, JSONL matching, persisted metric, ambiguity and consent |
| Grok Build | Existing shared badge and checkpoint/event reader | Native ACP user-message scan |
| OpenCode CLI / Desktop | Existing shared badge and native store reader | SQLite message/part scan |
| OpenClaw | Existing shared badge and active native store/journal | Journal and partial-index scan |
| Hermes CLI | Existing shared badge, explicit identity/cache scope and native reader | Native journal scan; fractional timestamp regression |
| Pi CLI | Existing shared badge and native tree | Native journal scan; explicit-ID pipeline and disabled policy |
| oh-my-pi | Existing shared badge; Pi gateway findings resolve to OMP owner | Native journal through asynchronous committed audit correlation |
| WorkBuddy China | Fixed complete `user_query`/reminder fingerprint mismatch | Real inspection, asynchronous commit, native journal, reopened DB and card metric |
| WorkBuddy International | Same fix with separate edition owner/root | Separate edition pipeline, native journal and persisted metric |
| Qoder CLI / Desktop | Existing shared badge and native transcript reader | Direct content journal scan; installed codec acceptance remains separate |
| Doubao Work desktop / CLI | Existing shared badge; explicit identity or consented local task | Timestamped main-agent assignment scan; cloud-only metadata cannot establish a headerless match |
| TRAE China | Existing shared badge and edition-scoped identity/log reader | Timestamped native log scan despite partial sibling source |
| TRAE International | Same behavior with separate edition owner | Separate edition log fixture |
| Kimi Code CLI / Desktop | Existing shared badge; cache/session identity and reminder handling | Native state/wire scan, cache identity through committed-audit pipeline |
| Qwen Code CLI / Desktop | Fixed context fingerprint; both legacy and preview readers | Legacy parts and 1.x content/active-leaf scan, committed pipeline and metric; installed macOS CLI replay below |
| ZCode desktop | Existing shared badge and task-to-CLI session ownership | Native task-index and message/part DB scan, normalized disposable paths |
| DeepSeek Harness CLI / Desktop | Existing shared badge; runtime notices and versioned journals | Actual inspection plus compressed journal correlation and persisted audit |
| T3 Code desktop | Existing shared badge and native thread projection | Thread/message SQLite scan |
| BosAgent legacy / China / International | Existing shared badge and SDK-envelope/OMP correlation | Per-edition native scans; delayed journal, asynchronous commit, consent and persisted metric |
| Retired GLM provider | No native history owner/card exists | No native acceptance claimed; gateway audit remains available |

All 22 active owners have synthetic card-count, transcript-count and delayed-refresh coverage: 66 focused renderer tests passed. The Rust correlation module passed 13 tests, with three optional native replays ignored by default. The new cross-adapter scan fixtures verify timestamp and wrong-explicit-ID rejection; the common audit pipeline separately checks all active gateway identities, disabled policy, committed counts, duplicate notifications and persistence. These are synthetic results, not installed-client acceptance for all Agents.

An isolated installed Qwen Code `1.0.0-preview.2` on macOS created a synthetic conversation against a dynamic loopback model endpoint. The captured request included two standalone system reminders and the authored prompt. Its request passed DLP inspection and matched the exact generated native session in `replay_native_qwen_redaction_capture` (one test passed when explicitly selected). No production provider, existing configuration, native user history or running desktop application was changed. Desktop GUI and native Windows/Linux acceptance remain unverified. This replay proves request inspection and native matching, not a complete installed Vary AI GUI notification test.

A supported Agent can still lack a native badge when history consent is disabled, the request bypasses Vary AI, a cloud-only/metadata-only conversation supplies no identity, the journal arrives after the bounded retry period, or candidates remain ambiguous. Such cases must not be shown as an invented zero or a fabricated success. The security audit remains the evidence for committed masking; old unmatched rows are not rewritten.

Validation on macOS 15.3.1 arm64, Node 24.11.0, pnpm 10.12.3 and Rust 1.98.1: renderer typecheck/build/format and production dependency audit passed. Cargo check, format and production strict Clippy passed. The working tree changed concurrently from `438755c0` to `2201e03e`; final native-fixture path normalization remains an additional local change. Full frontend testing reported 5,534 passes and 48 failures across session copy/handoff/trash and selection-copy tests; the 66 focused redaction tests passed separately. The CI helper suites passed except the installed Qoder codec test (`qoder_codec_unavailable`). Full Cargo testing reported 8,435 library passes, four failures and 43 ignored tests, plus 164 integration passes and three failures. Library failures were the installed Qoder codec and three Profile Bundle tests without a Tokio reactor. Integration failures were the three Profile Bundle Qwen selection/rollback/combined-adapter cases. All redaction module regressions passed in the full run; the installed Qwen replay passed again separately on the final source. No remote CI or native cross-platform acceptance is claimed.
