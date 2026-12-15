# History input token labels

This original renderer-worker record is integrated on the existing batch branch.
Current combined-tree acceptance and known backend gaps are recorded in the
[batch migration report](2026-12-15-history-batch-migration.md). Historical check
counts below are not substituted for final integrated-tree results.

## Scope and reference material

The supplied local screenshot was opened and visually checked on 2026-12-15.
Its first example records fresh input 16, cache read 12,800, cache write 0,
output 18 and cache hit rate 99.88%. Total input is 12,816; total tokens are
12,834. The screenshot describes a presentation ambiguity, not proof of a
collection defect. This change is renderer-only; backend collection belongs to
task 20. Windows-specific acceptance is explicitly excluded by the request.

## Source semantics checked before implementation

- `HistoryMetrics.inputTokens` is normalized uncached input, not the raw
  provider's potentially cache-inclusive input counter.
- Native Claude-style input excludes cache; OpenCode records separate input,
  cache read and cache write counters. Codex history events subtract cached
  input and cache writes before producing `TokenUsage`.
- Gateway history uses `fresh_input_sql` to normalize legacy cache-inclusive
  Codex/Gemini/Grok and explicit total/fresh semantics before serializing
  `HistoryMetrics`. Gemini local accounting reaches this shared normalization.
- The renderer must not normalize a second time or infer semantics from the
  Agent name. It adds fresh input, cache reads and cache writes exactly once.
- Native row counters take precedence as one set; route counters are only a
  fallback when the row has no counters. They are never added or field-merged.
- Missing counters are unknown, not zero. Complete input components permit a
  total input; all four components permit an overall total. Partial components
  may show a clearly labeled recorded-token subtotal, never a complete total.

## Pre-implementation Agent coverage matrix

Inventory checked against `src/config/appConfig.tsx`, `HistoryAgent` and backend
`AppType`. Every applicable entry uses native transcript and attributed gateway
detail entry points, unchanged native/protocol adapters, and the same normalized
renderer contract. No collection, security policy or persistence changes apply.
Planned synthetic checks cover each history Agent; no native live Agent
acceptance is claimed. Both domestic/international editions remain explicit.

| Agent | Entry / native adapter | Runtime / UI | Verification status |
| --- | --- | --- | --- |
| Claude Code | Native / gateway, unchanged | Fresh + read + write once | Pending synthetic; native unverified |
| Claude Desktop | Native / gateway, unchanged | Same shared display | Pending synthetic; native unverified |
| Codex CLI / desktop | Native / gateway, unchanged | Already normalized; no second subtraction | Pending synthetic; native unverified |
| Gemini CLI | Native / gateway, unchanged | Already normalized; no second subtraction | Pending synthetic; native unverified |
| Grok Build | `grok` history / gateway, unchanged | Already normalized; no second subtraction | Pending synthetic; native unverified |
| OpenCode | Native / gateway, unchanged | Fresh + separate cache components | Pending synthetic; native unverified |
| OpenClaw | Native / gateway, unchanged | Missing fields stay unknown | Pending synthetic; native unverified |
| Hermes | Native / gateway, unchanged | Missing fields stay unknown | Pending synthetic; native unverified |
| Pi | Native / gateway, unchanged | Same shared display | Pending synthetic; native unverified |
| External oh-my-pi | Native / gateway, unchanged | Same shared display | Pending synthetic; native unverified |
| WorkBuddy domestic | Native / gateway, unchanged | Same shared display | Pending synthetic; native unverified |
| WorkBuddy AI international | Native / gateway, unchanged | Same shared display | Pending synthetic; native unverified |
| Qoder domestic / CLI | Native / gateway, unchanged | Same shared display | Pending synthetic; native unverified |
| Doubao Work | Native / gateway, unchanged | Missing fields stay unknown | Pending synthetic; native unverified |
| TRAE domestic | Native / gateway, unchanged | Missing fields stay unknown | Pending synthetic; native unverified |
| TRAE international | Native / gateway, unchanged | Missing fields stay unknown | Pending synthetic; native unverified |
| Kimi | Native / gateway, unchanged | Same shared display | Pending synthetic; native unverified |
| Qwen | Native / gateway, unchanged | Same shared display | Pending synthetic; native unverified |
| ZCode | Native / gateway, unchanged | Same shared display | Pending synthetic; native unverified |
| DeepSeek Harness | Native / gateway, unchanged | Same shared display | Pending synthetic; native unverified |
| T3 Code | Native / gateway, unchanged | Missing fields stay unknown | Pending synthetic; native unverified |
| BosAgent | Native / gateway, unchanged | Same shared display | Pending synthetic; native unverified |
| Historical GLM | No native history entry | No invented history record; gateway shared display unchanged | Native not applicable |

## Verification

Working tree based on `93e2224f`, verified on macOS arm64 with Node v24.11.0,
pnpm 10.12.3 and rustc 1.98.1. No Rust source, native adapter or dependency
version was changed. The initial focused test-first run reproduced 31 failures
and 12 passes before implementation.

- Focused `HistoryTokenUsage` and `ExpandedHistory` regressions: 647 passed.
  This completes the pending synthetic renderer status in every applicable
  matrix row above, including external oh-my-pi; native status remains unverified.
- Four-language regression: the supplied 16 / 12,800 / 0 / 12,816 / 18 example
  renders correctly, with hit rate 99.88% and overall total 12,834.
- Missing/null counters, invalid/unsafe values, explicit zeros, cache writes,
  native/gateway source precedence and no mutation: synthetic regressions passed.
- `pnpm typecheck`, `pnpm format:check`, `pnpm build:renderer`: passed.
- `pnpm test:unit`: 340 files, 6,201 tests passed.
- Narrow-screen CSS supports wrapping and allows flex children to shrink, but
  actual narrow-viewport visual acceptance has not run; this remains pending.
- Backend checks, helper suites and production audit have not run. Backend
  collection is unchanged and remains task 20's responsibility. Windows-specific
  checks were excluded by request. No live native Agent acceptance is claimed.

Development stopped on coordinator instruction before independent commit, push
or PR creation. A patch including new files is handed to the main workspace for
integration on `codex/history-and-agent-fixes`; rerun applicable checks on that
final integrated tree. No CI or review acceptance is claimed.

Integrated-tree results: 670 focused renderer tests pass, including the Codex
attachment regressions. Typecheck, renderer build, formatting and production
audit pass. The full renderer run passes 6,226 cases and fails two concurrent
scrollbar-worker test-first cases, pending that worker's CSS implementation.
The backend repair's full Cargo run retains only the documented Qoder codec and
three Qwen profile-bundle failures. Native UI and remote CI remain unverified.
