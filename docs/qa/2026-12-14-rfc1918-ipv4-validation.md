# RFC1918 IPv4 validation

The reported sandbox sequence correctly recognized `192.168.250.17` and ignored
`203.0.113.17`, but incorrectly reported `192.168.250.999` as a private IPv4
address. The built-in regex accepted one to three decimal digits per octet,
without range validation.

`BuiltinRule::sensitive_match` now validates RFC1918 candidates with Rust's strict
IPv4 parser and `is_private`. This rejects out-of-range and leading-zero octets.
A boundary check rejects a private four-octet substring embedded in a longer
dotted numeric token while retaining sentence punctuation, URLs and Markdown.
The same helper is called by sandbox/request inspection, legacy redaction and
reversible request-span detection. A valid address keeps the original rule ID,
mask, action and policy behavior. Invalid version text is neither reported by
this rule nor changed during redaction, including beside a valid private address.
Other built-ins and custom rules retain their contracts.

Regression source was added before the implementation. It covers all three
RFC1918 ranges and endpoints, public and adjacent nonprivate ranges, invalid
octets in every variable position, oversized octets, leading zeros and longer
dotted numeric tokens. Plain text, HTTP URLs and Markdown feed both the sandbox
engine and reversible detector. Messages, Responses and Gemini request fixtures
cover audit/redact/block behavior, disabled inspection and unchanged payloads;
a mixed-input case checks that redaction preserves the invalid text and that
reversible detection includes only the valid address.

The [per-Agent matrix](agent-feature-coverage.md#rfc1918-ipv4-validation-2026-12-14)
was recorded before implementation against frontend and backend inventories.
The shared Rust validator serves macOS and Windows; native/protocol adapters
and supported-text extraction remain unchanged. This does not establish that
all native clients or unsupported carriers are covered by DLP.

Per the user's instruction to defer tests until combined verification, no tests,
Cargo check, Clippy or builds were run for this change. Only source review and
formatting were performed. All new regressions and native macOS/Windows sandbox
acceptance remain pending. Existing concurrent changes were preserved.

## Combined retest

The user subsequently authorized execution. The prior shared-tree combined verification was recorded separately in the local `2026-12-14-security-combined-retest.md` report; those results do not validate this handoff revision. The earlier deferral describes the implementation stage only.

## Item 23 handoff verification

This delivery reuses the existing uncommitted implementation and its two
regressions with coordinator authorization; it adds no second validator or
broader rule change. The checked base is `cfa8855f` on macOS Darwin 24.3.0 arm64,
Rust 1.98.1, Node 24.11.0 and pnpm 10.12.3, with unrelated shared-tree changes
preserved. An isolated executable compiled the exact current validator against
existing regex artifacts: the original HEAD regex reproduced the invalid
`192.168.250.999` match, and the validator passed 206 address/punctuation/URL
cases. This is an isolated reproduction of the code defect; the original issue
attachment and reported Windows 0.5.0 session remain unavailable.

Actual current-tree checks: the two `rfc1918_` Rust regressions passed;
`cargo check`, strict production Clippy, `cargo fmt --check`, the changed Rust
files' formatting and the full Agent coverage-inventory regression passed.
Logs and source hashes are under `/tmp/vary-p1-23/`. Cargo commands ran serially
in the existing shared target. No application, browser, production client or
private prompt was used.

Magpie reference at `bbfa00e5`: gateway/redact.go delegates to internal/masking,
which delegates to internal/redact. Review of internal/redact/redact.go and
rules.go did not establish an equivalent RFC1918 validator. Its broader masking
pipeline is not evidence of this exact IPv4 contract; the synthetic strict-parser
and request-preservation regressions are the evidence for this repair.

Full renderer/build/unit suites, all-target Rust/integration tests, helper suites
and the dependency audit were not repeated for this narrow backend handoff under
the requested disk/build constraints. Earlier combined results above describe a
different working tree and do not establish final-revision acceptance. Native
macOS/Windows sandbox verification, Windows/Linux/WSL CI as applicable and the
original attachment scenario remain pending. No push is part of this task.
