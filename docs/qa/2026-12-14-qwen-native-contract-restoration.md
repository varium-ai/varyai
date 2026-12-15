# Qwen native Anthropic contract restoration follow-up

DEF-SEC-20261210-07 reports actual Qwen Code 0.29.5 native Anthropic requests
failing repeatedly with HTTP 500 at dlp_inspect when a custom contract regex uses
redact_restore. Ordinary redaction and Chat/Responses controls succeeded. The
screenshot also reports that removing both tools and system let a minimized body
through; removing either alone did not establish recovery. Neither the full
retained native body nor its sanitized error code is available in this checkout.
The reported failure's exact root cause is therefore still unconfirmed.

Source inspection found a separate forwarding invariant violation in the named
path: native admission and attempt preparation propagated failures from
PendingRequestAudit::capture_with_history, a Codex-carrier audit planner. Its
Codex input/prompt carrier set omits native Messages contents. Native request
audit now uses supported conversation fields directly, preserves action planning
and lease-authorized reference exclusions, and returns an empty summary on
auxiliary extraction/planning failure. It no longer copies a Codex carrier tree
for native audit. The normal core request preparation still independently owns
explicit blocks, immutable-content refusal, required redaction, token ownership,
actual-send binding and final outbound validation. No ordinary-redaction fallback
or plaintext-forwarding bypass was added.

This is a focused audit-isolation correction and a regression harness, not a
claim that the photographed 500 is definitively repaired. The remaining native
request copying/preflight can still reject structural or resource failures, and
only the actual retained body/replay can assign that original failure.

Regression source includes:

- Native contract audit rows for every AppType with Messages and Gemini text,
  untouched system/tool metadata and an audit-only exhausted-budget control.
- The actual Qwen registered native route through the HTTP handler to a dynamic
  loopback upstream with an in-memory database. Both JSON and SSE fixtures carry
  a synthetic contract regex, large system instructions, tool definitions, cache
  hints and metadata. Assertions require masked upstream text, restored client
  text and unchanged non-message fields.
- A subsequent explicit block control must not reach the mock upstream.

These regressions are synthetic: they do not execute a native Qwen process or
establish Qwen 0.29.5 native acceptance. Windows/WSL2, other native clients,
installed UI and response-restoration acceptance remain unverified. Shared Rust
serves macOS and Windows; the coverage ledger lists every Agent and keeps the
Responses planner unchanged.

No tests, builds, Cargo check or Clippy were run, as requested by the user.
Only source review and formatting were performed. Combined verification must run
these cases and replay the retained Qwen body with the original contract rule,
disabled-rule and ordinary-redaction controls before closing the external defect.
No application was launched/replaced and no production audit/configuration data
or external tracker status was changed.

## Authorized isolated retest

The user later authorized testing. Qwen Code 0.29.5 ran against the current
native handler with temporary HOME/QWEN_HOME, an in-memory database and dynamic
loopback mock. RedactRestore, ordinary Redact and disabled-rule controls each
exited zero with one upstream request, actual system and tool schemas present.
Restore hid upstream plaintext and restored the client result; ordinary redact
kept the result hidden; disabling the rule preserved literal text. The synthetic
JSON/SSE roundtrip and explicit block control also passed. See the [combined
record](2026-12-14-security-combined-retest.md). Windows/WSL2, installed GUI and
the original retained-body replay remain unverified; no historical-root-cause
claim is made.
