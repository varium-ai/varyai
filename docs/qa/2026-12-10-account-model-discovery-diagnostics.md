# Account model discovery diagnostics

Checked tree: `d0c7f04a` plus the existing working-tree changes and this fix.
Host: macOS 15.3.1 arm64; Rust 1.98.1, Node 24.11.0, pnpm 10.12.3.

The supplied screenshot shows successful ChatGPT authentication followed by
failed model discovery. Its historical cause cannot be established: the catalog
service discarded discovery errors and the onboarding UI collapsed request
failures and empty catalogs into one message. Read-only inspection found no
retained discovery failure category in the local application logs. No live
account request was made and no credentials were changed.

The fix retains fixed discovery categories through catalog preparation and the
Codex model command. Onboarding and the regular provider editor translate exact
allowlisted codes. Network errors, timeouts, authentication failures, HTTP 403,
429, 5xx, unsupported responses and empty selectable catalogs have distinct
feedback. Logs contain only a fixed category. Unknown errors and private details
never become UI text. Existing account-scoped caching, visibility, model IDs,
request headers and forwarding remain unchanged. Failed refreshes preserve the
existing cache; onboarding still waits for successful discovery before saving.

The full Agent matrix was recorded before implementation in
[the coverage ledger](agent-feature-coverage.md#account-model-discovery-diagnostics-2026-12-10).
No Agent native adapter was changed. Native login acceptance on macOS and
Windows remains unverified; shared code and a Windows cross-check do not prove
live account access.

## Verification

- Before implementation, the new onboarding assertions reported eight failures
  and 47 passes, reproducing the collapsed feedback.
- Final focused onboarding, safe-code mapping, full Agent inventory and locale
  coverage: 100 passed. Retry uses the completed account, does not save on
  failure and does not expose unknown error details.
- Full frontend suite: 5,264 passed in 329 files. The subsequent changes only
  expanded the catalog-status TypeScript union and clarified translated
  authentication feedback; affected focused tests were rerun afterward.
- Final `pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check`, production
  dependency audit, `cargo check`, `cargo fmt --check`, strict Clippy, and
  `cargo xwin check --target x86_64-pc-windows-msvc --manifest-path
  src-tauri/Cargo.toml` passed.
- New Rust regressions passed inside the full run: safe discovery categories,
  synthetic HTTP 401/403/429/503/302 with private response-body exclusion, and
  command error-code mapping. Existing discovery parser, identity, account and
  cache regressions also passed.
- `cargo test --manifest-path src-tauri/Cargo.toml` reported 8,368 passed,
  38 ignored and one installed Qoder codec failure. The library failure stops
  Cargo before integration execution, so integrations were invoked separately.
- `cargo test --manifest-path src-tauri/Cargo.toml --test '*'` reported three
  profile bundle failures: Qwen apply rollback, Qwen saved selection restoration,
  and combined adapter application. These failures are outside the modified
  discovery files. No claim is made that the entire suite passes.
- Helper checks passed for development startup, CI policy, macOS DMG packaging,
  Trae bridge, desktop model defaults, Pi session identity, WorkBuddy check-in,
  Doubao check-in, Agent rewards and shared storage recovery. The Qoder helper
  reported `qoder_codec_unavailable` (two passed, one failed), matching the
  installed-client Rust test failure.
- Initial Rust compilation exhausted disk space. Regenerable repository-local
  Rust incremental caches were removed; subsequent checks completed.

Remote CI, Linux runtime acceptance, native Windows/macOS sign-in, installer and
packaged application acceptance were not performed. No application was launched,
installed or replaced. No commit or push was made. The screenshot's original
model-discovery failure still requires a real retry with the diagnostic build.

A final standalone `cargo test --lib --manifest-path src-tauri/Cargo.toml`
rerun could not compile because the concurrently edited
`src-tauri/src/commands/misc.rs:619` referenced Windows-only
`HERMES_INSTALL_WINDOWS_SCRIPT` and `powershell_encoded_command` on macOS
(E0425). This file is outside this fix. The earlier full Rust run did compile
and execute the discovery regressions. Its results do not validate later
unrelated working-tree edits; final whole-tree backend acceptance is incomplete.

## Discovery file fingerprints

These hashes identify this fix independently of concurrent unrelated edits.

| File | SHA-256 |
| --- | --- |
| `src-tauri/src/commands/codex_provider.rs` | `30e1f5e8d6b04d098654d1a1320c69c20082d6e8e83eeb487fdcdb3188b02f0a` |
| `src-tauri/src/services/codex_oauth_models.rs` | `26df9f43eadb105fa21561fd8b3a381942b0660cfcfab0fd6202a2e32c2c8a65` |
| `src-tauri/src/services/intent_routing/catalog.rs` | `5966ec6c5feee0e82003af47763c8ca0f575d400685d8b33ea16c58ba52ce72f` |
| `src/components/onboarding/OnboardingWizard.tsx` | `b51181483c2a6a8e6d0b4048f43b3057165c3964b077472a0df066bf9ef4eb6c` |
| `src/components/providers/providerErrorToast.ts` | `5ecd8e8f5fb65fade53f1a0ff43bf51e771289b8cdf18a8571febdb11d0ebdea` |
| `src/lib/modelDiscoveryError.ts` | `81eeed40081b9d41f0ba2f0db682dbde4124f5070f79e584ec8b7945397bd6ce` |
| `src/lib/api/intentRouting.ts` | `84bb2d8dd988ba18c6393021f2df977e1aaf82299a21b31952b2e19023edcdc8` |
| `tests/components/OnboardingWizard.test.tsx` | `b1b175ccebd650003360f30af6abc430ef82c6fadb02fd60aa82fb6e20620ef7` |
| `tests/utils/modelDiscoveryError.test.ts` | `24913711d58ab96877ddb4965b91e7986d5a17f4a33f15e1fe05a0a2778d7a6e` |
| `src/i18n/locales/en.json` | `4c61fab3433a80fe6f54c4284b87617b04f1964eeef6eee3c2e5895c909b387a` |
| `src/i18n/locales/zh.json` | `dd31914b9a2a40c2b36fd9a157b3a3d7da7e80a083350dfa1b7383fe57c96d3e` |
| `src/i18n/locales/ja.json` | `f1ec5bb3234db38418862007fce0f3cba9addb347bf556c7630c322793aaf8d9` |
| `src/i18n/locales/zh-TW.json` | `640b3a3a10456645ef688380d98aed655b267346ec8c9f7ff67c6d5c99759049` |
