# Subagent usage accounting

## Contract and scope

Branch: fix/claude-session-tool-results. Final working directory: /Users/guitar/projects/varyai-open-source. Base revision: 307328d18. This change extends the preceding parallel-result and usage-attribution fixes; those earlier verification results do not validate this final tree.

A parent session total includes main conversation, subagent and auxiliary usage once, regardless of whether the authoritative bill came from proxy forwarding or native log import. Billing source is not a usage category. Existing totals and recorded costs remain authoritative; the breakdown uses the same deduplicated admitted ledger rows. Missing prices remain unavailable, rather than a zero-cost claim.

Native main schema v26 adds a local usage_request_scopes evidence table keyed by Agent and request ID; v24/v25 databases upgrade after backup without changing existing bills. Scope is persisted in asynchronous accounting workers, never blocking forwarding. Claude request headers retain the native agent ID; nested native journals bind parent session and child identity, including Workflow directories. A plain request classification can be refined by explicit child/auxiliary evidence in either order. Conflicting explicit identities become unclassified. Older requests without evidence remain unclassified. Scope identities are excluded from cloud sync and preserved as local usage data; deleting/pruning a request removes its scope.

The shared history projection exposes main/subagent/auxiliary/unclassified token and cost summaries without exposing child IDs to the UI. The existing token tooltip displays these categories in en, zh, ja and zh-TW. All Agent adapters use the same categories where evidence is available; separate unsupported/unknown native evidence is not inferred from routing compatibility. The coverage matrix records remaining native acceptance.

## Verification

Host: macOS 15.3.1 arm64; rustc/cargo 1.98.1; Node.js 24.11.0; pnpm 10.12.3. Tests use temporary stores, synthetic IDs and dynamic ports. No installed app is started or replaced.

- Test-first UI regression failed before the breakdown implementation.
- Focused token UI suite: 46 passed.
- Focused subagent Rust checks passed, including proxy/native source parity and nested Claude parent/child accounting; further final-tree tests pending.
- Final frontend verification: typecheck, renderer build and format check passed; 233 files / 5,111 tests passed.
- Routed HTTP regression passed for the full connection registry plus TRAE editions, including Claude/Claude Desktop child identities and unchanged response frames.
- Helper suites and production audit passed except the installed-Qoder codec round-trip (2 passed, 1 failed with qoder_codec_unavailable). No known production vulnerabilities.
- Cargo check, workspace formatting and Clippy passed before and after the v26 migration adjustment; the final complete v26 test run remains in progress.
- Pre-v26-adjustment library run: 6,165 passed, 1 failed (unchanged installed-Qoder codec SDK check). Final-tree results supersede this preliminary run.
- v26 upgrade regression passed. A complete backend run had 6,165 passes and two failures: the installed Qoder SDK and a one-second native-history binding fixture. The binding test passed independently afterward; its failure remains recorded.
- An intermediate workspace run also failed an OpenClaw extractor test from concurrent unrelated edits and the old empty-metrics assertion for a cost-only row. The accounting assertion now checks unavailable token counters plus an explicit unclassified cost. The final history crate rerun passed 340 tests with 6 native tests ignored; this count includes concurrent OpenClaw regressions.
- Final cargo test --workspace --no-fail-fast completed: backend 6,167 passed / 1 failed (installed Qoder codec); DLP core 17 passed; ops 311 passed; history 340 passed / 6 native ignored; integration 124 passed. All other workspace targets passed. The prior native-history binding and concurrent OpenClaw extractor failures did not recur in this complete run. Final workspace formatting and Clippy passed. Concurrent changes observed in extractor.rs, restoration_audit_tests.rs, OpenClaw/redaction history tests and their QA record are preserved; they are outside this usage change.

## Acceptance limits

The reported real sessions and live application database have not been modified. Native Claude CLI/Desktop self-tests, Windows/Linux execution and remote CI remain unverified. Existing native history tests requiring isolated CLI homes/captures are not accepted through synthetic tests. Prior local verification found the installed Qoder codec unavailable; any recurrence remains a failed check. No commit or push has been performed.

## Submission split and combined verification

Prepared as one focused fix in a nine-commit series over fd2ffe8df, in /Users/guitar/projects/varyai-submit-fixes, on macOS 15.3.1 arm64 with Rust/Cargo 1.98.1, Node.js 24.11.0 and pnpm 10.12.3. The complete selected source tree was tested before splitting. Typecheck, renderer build, all 5,155 frontend tests, renderer formatting, Cargo check, strict workspace Clippy and workspace formatting passed. Helper tests and production audit passed except the installed Qoder codec helper (2 passed, 1 failed with qoder_codec_unavailable). The complete no-fail-fast Rust workspace run passed history 350 tests (6 native ignored), ops 311, integrations 124 and all other targets except the unchanged installed Qoder codec backend test (6,173 passed, 1 failed). A fail-fast library run on the concurrently changing original checkout is not used as acceptance for this selected tree.

The first three cumulative split points additionally run their focused Claude/session accounting and frontend scope tests to ensure dependency order and standalone compilation. Existing native/Windows/Linux acceptance limitations remain. Required remote CI will be triggered for the exact pushed tip; it is not passed or complete at commit creation. No native application or user configuration is modified by this submission. In-progress Hermes Desktop work remains outside the series.
