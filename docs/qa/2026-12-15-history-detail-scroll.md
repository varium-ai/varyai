# History detail idle scroll stability

## Scope and evidence

The reported issue is identified by the title “chat history scrolls again after
wheel scrolling ends”. No original attachment has been verified. Limit this
repair to the shared detail scroll pane; do not change list scrolling, native
history readers, pagination order, search matching or protocol adapters.

Before implementation, inspection found that the detail pane changes
`scrollbar-width` from `thin` to `none` one second after its last scroll event.
On non-overlay scrollbars this changes the available message width, rewraps
text, changes content height and allows browser scroll anchoring to move the
viewport after wheel input has stopped. Verify the geometry contract without
turning off native scroll anchoring: prepended history and lazy images still
need it. Search navigation, session changes and the back-to-top button remain
intentional scroll entry points.

## Pre-implementation Agent matrix

Inventory: frontend `APP_IDS`, backend history `Agent::ALL`, including external
OMP and the retained GLM compatibility identity. Every row preserves native
adapters, raw request/response content and access-policy behavior. Shared detail
presentation is portable across macOS and Windows; Windows execution is skipped
at the user's request, not accepted. Native client acceptance remains unverified.

| Agent                | Entry points / adapters                            | Runtime / UI                                             | Verification                          |
| -------------------- | -------------------------------------------------- | -------------------------------------------------------- | ------------------------------------- |
| Claude Code          | Existing CLI native reader                         | Shared detail idle width, paging and explicit navigation | Synthetic pending; native unverified  |
| Claude desktop       | Existing desktop reader                            | Same shared detail behavior                              | Synthetic pending; native unverified  |
| Codex                | Existing CLI / desktop readers                     | Same shared detail behavior                              | Synthetic pending; native unverified  |
| Gemini               | Existing native reader                             | Same shared detail behavior                              | Synthetic pending; native unverified  |
| Grok Build           | Existing native reader (`grok`)                    | Same shared detail behavior                              | Synthetic pending; native unverified  |
| OpenCode             | Existing native reader                             | Same shared detail behavior                              | Synthetic pending; native unverified  |
| OpenClaw             | Existing native reader                             | Same shared detail behavior                              | Synthetic pending; native unverified  |
| Hermes               | Existing native reader                             | Same shared detail behavior                              | Synthetic pending; native unverified  |
| Pi                   | Existing native reader                             | Same shared detail behavior                              | Synthetic pending; native unverified  |
| WorkBuddy China      | Existing desktop / CLI native adapter              | Same shared detail behavior                              | Synthetic pending; native unverified  |
| WorkBuddy AI         | Existing international native adapter              | Same shared detail behavior                              | Synthetic pending; native unverified  |
| Qoder                | Existing native reader                             | Same shared detail behavior                              | Synthetic pending; native unverified  |
| Doubao Work          | Existing desktop account pagination                | Same idle width; preserve prepend anchoring              | Synthetic pending; native unverified  |
| Trae China           | Existing native adapter                            | Same shared detail behavior                              | Synthetic pending; native unverified  |
| Trae international   | Existing native adapter                            | Same shared detail behavior                              | Synthetic pending; native unverified  |
| Kimi                 | Existing native reader                             | Same shared detail behavior                              | Synthetic pending; native unverified  |
| Qwen                 | Existing native reader                             | Same shared detail behavior                              | Synthetic pending; native unverified  |
| ZCode                | Existing native reader                             | Same shared detail behavior                              | Synthetic pending; native unverified  |
| DeepSeek Harness     | Existing native reader                             | Same shared detail behavior                              | Synthetic pending; native unverified  |
| T3 Code              | Existing native reader                             | Same shared detail behavior                              | Synthetic pending; native unverified  |
| BosAgent CN / Global | Existing native adapters                           | Same shared detail behavior                              | Synthetic pending; native unverified  |
| External OMP         | Existing native reader                             | Same shared detail behavior                              | Synthetic pending; native unverified  |
| GLM compatibility ID | Retained gateway metadata; no native history Agent | No separate transcript path added                        | Inventory only; native not applicable |

## Verification

The table above records pre-implementation status. Final synthetic renderer
coverage passes separately for all 22 native-history identities: page append and
background content updates do not assign a stale `scrollTop`; a search hit is
located only once across refresh; denied access never reads a transcript.
Additional tests cover Doubao account-page prepends, original message ordering,
session changes, explicit back-to-top, idle width/colors and unchanged list
behavior. GLM is explicitly excluded from executable history cases because it
has no backend native-history identity. Request/response and source bytes are
not modified by this CSS-only implementation.

The scrollbar regression fails before the four-line implementation: idle
computed width is `none` instead of `thin`. Afterward all 71 isolated cases pass.
The stylesheet test loads only the actual pane CSS rules because unrelated
complex selectors exceed jsdom's selector implementation. jsdom cannot validate
layout or browser scroll anchoring; these tests assert no application-driven
offset writes and retain native anchoring, rather than claiming layout proof.

### Browser geometry causality

On macOS, headless Google Chrome 159.0.8154.59 loads the actual stylesheet and
180 synthetic wrapping messages in a 330px-wide, 450px-high detail pane. Apply
`scrollbar-gutter: stable` only to this diagnostic fixture to exercise reserved
classic-scrollbar geometry on an overlay-scrollbar host; it is not added to the
application. Set `data-scrolling="true"` and `scrollTop=3800`, wait two animation
frames, clear the attribute and measure again after two frames.

| Styles        | State  | Client width | Content height | Scroll top |
| ------------- | ------ | ------------ | -------------- | ---------- |
| Before repair | Active | 321          | 28,440         | 3,800      |
| Before repair | Idle   | 332          | 28,160         | 3,520      |
| After repair  | Active | 321          | 28,440         | 3,800      |
| After repair  | Idle   | 321          | 28,440         | 3,800      |

The same fixed-style scan over widths 320–498px, in 2px increments, has no
active-to-idle geometry or offset changes. Without the diagnostic reserved
gutter, this host's overlay scrollbar does not change width or offset before
the repair either. Thus the non-overlay layout/anchoring cause is reproduced,
but the original installed application's scroll mode and exact incident remain
unverified. Temporary probes and logs are `/tmp/history-detail-scroll-*.mjs` and
`/tmp/history-detail-scroll-*.log`; no installed application was launched.

Only the indicator timeout removes `data-scrolling`; it does not write the
scroll offset. Ordinary wheel events do not trigger transcript pagination.
Search navigation is guarded by its located-query reference; session resets
and the explicit back button are intentional writes. Do not disable browser
anchoring or add a delayed saved-offset restoration: earlier-page prepends,
disclosure changes and lazy-image height updates still need normal anchoring.

### Checked tree and commands

Host: macOS 15.3.1 arm64; Node 24.11.0; pnpm 10.12.3. Checked base revision
`77d7e9cc` plus the four intended scroll files and the contemporaneous pricing
and timestamp workers' unstaged renderer/backend changes in the same workspace.
No implementation files changed after these checks; final documentation records
the results only. Logs use `/tmp/history-detail-scroll-` prefixes.

- `pnpm typecheck`: passed, including explicit GLM inventory exclusion.
- `pnpm build:renderer`: passed.
- `pnpm format:check`: passed.
- `pnpm audit --prod`: passed, no known vulnerabilities.
- `pnpm test:unit`: 344 files / 6,328 tests passed, including the final 71 scroll cases.
- Adjacent history/coverage run: 4 files / 715 tests passed.
- `pnpm test:dev`, `test:macos-dmg`, `test:trae-bridge`, `test:model-default`,
  `test:pi-session`, `test:workbuddy-checkin-auth`, `test:doubao-checkin`,
  `test:workbuddy-history`, `test:qoder-history`, `test:doubao-history` and
  `test:agent-rewards`: passed.
- `node --test scripts/tests/ci-policy.node.mjs`: passed.
- `python3 -B scripts/tests/recover-shared-v23.test.py`: 5 tests passed.
- `pnpm test:qoder-codec`: 2 passed / 1 failed with the already documented
  installed-client `qoder_codec_unavailable`; no helper assertions weakened.
- Cargo checks, Rust formatting, Clippy and integration tests were not rerun by
  this worker: the task forbids competing Cargo runs, and this repair changes no
  Rust source. Backend verification belongs to the coordinated backend workers.
- Windows-specific execution is skipped by explicit request. Native WebKit and
  installed Agent self-tests, original attachment, other platforms and remote CI
  remain unverified; no push or cross-platform acceptance is claimed.
