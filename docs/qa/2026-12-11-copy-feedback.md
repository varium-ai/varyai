# Clipboard success feedback

Working tree based on `438755c07a5a6aa4ec0064b67af0c0b1b09a6320`; Darwin arm64, Node 24.11.0, pnpm 10.12.3. The implementation changes renderer controls and documentation only. No native writer, forwarding protocol, credential storage, installed application or account grant is modified.

The inventory was built from actual clipboard writes, copy callbacks and copy-icon controls across `src/`. Provider duplicate actions in HomeDashboard, ProviderActions, RoutingUpstreamsPanel and UniversalProviderCard create records rather than writing the clipboard and retain their existing behavior. Automatic device-code copying in `useManagedAuth` also retains its existing behavior.

| Clipboard entry point | Resulting feedback |
| --- | --- |
| Subscription sign-in URL and device code | Independent checks for each control; includes Claude, ChatGPT/Codex, ChatGPT API, Copilot, Gemini CLI, Antigravity, Grok, WorkBuddy China and WorkBuddy AI. New URL/code resets confirmation. |
| Existing native subscription account login URL | Shared success check and existing localized error. |
| Legacy Codex, Copilot and Grok OAuth code buttons | Shared check, reset and unmount cleanup rather than independent untracked timers. |
| Provider keys | Existing per-row animated check retained; in-flight writes from a previous provider revision cannot confirm the new source. |
| Gateway key reveal | Check only after the existing browser clipboard write succeeds; masking and error behavior retained. |
| Proxy address | Await clipboard completion before success toast/check. |
| Agent setup/help prompt | Shared check and all four runtime languages. |
| Legacy session message, project path, source path and resume command | Shared check; asynchronous clipboard result reaches the initiating control. |
| Native history export, Doubao resume and converted-command retry | Shared check after write completion; keep the existing native preparation and errors. |
| Native history direct resume command | Existing green check retained; reset standardized to two seconds. |
| Convert and copy to another Agent | Preserve busy states, reviewed conversion and deferred clipboard gesture; close the confirmation after success and show a check on the continuing trigger. Failure does not show success. |

The shared CopyButton prevents double dispatch while a write is pending, restarts the reset timer after another successful copy, ignores writes completing after source change/unmount, and adds no copied content to labels, diagnostics or DOM metadata. It preserves Radix button/tooltip composition through a forwarded ref. The check has a short scale/fade animation disabled under reduced-motion preferences.

Verification:

- Initial CopyButton test failed before implementation because the shared control did not exist.
- Focused follow-up: 302 tests passed across the shared button, sign-in panel, gateway keys, native history and provider-key tests.
- TypeScript, frontend formatting and renderer production build passed.
- Final complete renderer suite: 332 files, 5,445 tests passed. This includes nine subscription-label cases, independent URL/code feedback, deferred writes, failures, repeated-copy timing, source replacement, unmount, masked secrets, all four setup-prompt languages and existing Agent history inventory tests.
- A subsequent change only keeps a copied legacy message button visible while its success check is displayed. Final follow-up: 19 shared-button/session/inventory tests passed; TypeScript, formatting and renderer build passed again.
- Existing CI helper suites, backend checks and remote CI were not rerun for these renderer-only working-tree changes. Native macOS/Windows clipboard and each original Agent/edition UI remain unverified; shared synthetic tests are not native acceptance. No commit, push, installation or release was performed as part of this change.
