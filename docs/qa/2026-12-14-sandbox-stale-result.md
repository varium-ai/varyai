# Sandbox result invalidation

DEF-SEC-20261211-03 reports that replacing a tested Bash command with a new JSON
object still displayed the prior low_risk verdict until the user tested again.
The defect is a manual-preview display issue; it does not establish executed
commands or a forwarding authorization bypass.

Every preview input change now runs the same edit handler: reset the sandbox
mutation, clear the parse error and update the field. This applies to client,
trusted schema reference, tool name and arguments. The installed TanStack Query
MutationObserver.reset implementation removes its observer from the previous
mutation before clearing state; a delayed old response cannot repopulate the
current preview. Existing explicit test actions continue to submit current input.
No native protocol, policy or observation behavior changes, and no new UI copy
or translation is needed.

Regression source covers editing each of the four fields after a low-risk result,
clearing malformed-JSON feedback on editing, and deferred success/failure from
an obsolete request after a newer preview completes. The existing unknown-rule-ID
privacy case now establishes its result after entering the synthetic input.

Execution of these regressions, typecheck and the full verification contract is
explicitly deferred at the user's request: “不用跑测试，后面一起测试”. Only source
inspection and formatting were performed for this fix. No passing test claim or
native macOS/Windows UI acceptance is made. The shared React behavior applies to
every Agent identity and supported platform; the coverage ledger reuses the full
per-Agent matrix. No tool is executed and no live audit event is written.

## Isolated issue-24 validation

This local submission reuses the existing uncommitted implementation and its regression tests, with explicit coordinator authorization. The isolated checkout starts at `cfa8855f` and contains only editSandbox, its component/hook regressions and issue-specific documentation. The earlier combined results do not validate this isolated tree.

Test-first: the five field/parse-error regressions failed against committed HEAD; the existing fix passes. Tests use synthetic input and deferred mock requests; no tool execution, real configuration access or browser action occurs. Magpie's internal/gui/assets/riskmark.js concerns account-ban warnings, not a tool sandbox; no equivalent preview invalidation mechanism was found in the inspected source inventory, so the local TanStack MutationObserver reset contract is the relevant dependency.

Host macOS15.3.1 arm64, Node24.11.0, pnpm10.12.3. Final commands and outcomes are recorded below. Native macOS/Windows UI acceptance and remote CI remain pending. No Rust/backend production code changes, and no claim of backend or live-policy behavior acceptance.

- Isolated component/hook/inventory run: 142 passed. Full frontend: 338 files / 6,107 passed.
- Typecheck, production renderer build, frontend formatting and production dependency audit passed.
- Development, CI policy, macOS packaging, TRAE bridge, model-default, Pi session, WorkBuddy auth/history, Doubao check-in, Agent rewards and shared-v23 recovery helpers passed.
- Installed Qoder codec helper failed with `qoder_codec_unavailable`, matching the previously recorded host limitation. This unrelated installed-runtime failure was disclosed before committing; no assertion was weakened.
- This correction changes React preview state only. Cargo formatting/check/Clippy/library/integration were not rerun because backend source is unchanged and shared Cargo builds are serialized under disk constraints. Full cross-platform/backend/native acceptance remains unverified.

Logs: `/tmp/mantaray-24/red.log`, `isolated-green.log`, `results.json` and `check-*.log`. No push or installed application replacement performed.
