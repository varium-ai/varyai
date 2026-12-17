# PR 158 Windows legacy cleanup fixture

CI run 50013220910 at a25ad19c failed in Windows backend shard 6. The failing
test was zcode_cleanup_preserves_native_data_and_accepts_legacy_receipts, at its
restore call. The nested isolated test returned sessionHistory.readFailed.
Linux shards, Windows compilation/Clippy, the Windows-to-WSL2 contract and all
frontend jobs passed; macOS was still running when the failure was inspected.

The fixture retained its cap-std receipt-directory handle while invoking the
public restore/purge action. cap-primitives 3.4.6 deliberately opens Windows
directories without FILE_SHARE_DELETE to protect capability-relative lookups.
Deleting that directory therefore fails while the fixture holds it open.
The production ZCode legacy path does not retain that setup handle.

Release the fixture handle after manifest setup/corruption and before invoking
restore or purge on every platform. Preserve all assertions for the five legacy
phases, both actions, damaged/missing native data, receipt removal, denied access
and unchanged native database bytes. No runtime behavior, native adapter, Agent
feature coverage or security assertion changes.

Local verification uses macOS arm64, Rust 1.98.1, Node 24.11.0 and pnpm 10.12.3,
with a25ad19c plus this test/documentation change. Native Windows confirmation
must come from CI for the pushed revision. Results are recorded after execution.

Local checks passed: the isolated ZCode regression, full cargo workspace tests
(backend 6181 passed / 2 ignored; history 350 passed / 6 ignored, remaining
library/integration suites passed), cargo check, workspace Clippy with warnings
denied, Rust formatting, typecheck, renderer build, 5165 frontend tests, frontend
formatting, production dependency audit and CI-policy/sharding/installer helper
tests. Windows native acceptance remains pending for the new commit.
