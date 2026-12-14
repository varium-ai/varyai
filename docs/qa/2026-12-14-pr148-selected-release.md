# PR 148 selected repair publication

The release starts at remote revision `cfb0ae5905dc4339328946a224d91b43dc2048e2` in an isolated worktree. The original local branch and all existing uncommitted changes are preserved. The remote baseline already passed its required frontend, Linux, Windows, macOS and Windows-to-WSL2 jobs. Earlier per-issue QA reports describe earlier trees; the combined results below govern this selected tree.

## Selected changes

| Original commit | Selected commit | Repair |
| --- | --- | --- |
| `9f1ee298ed57243e7cfa2a7102705645eb465ddd` | `3750189028de7fe9eafe12441d13b3411b9bd841` | fix: avoid format warnings for valid Codex worker history |
| `8d230968cb974d14c38cad78c3e660f630be4696` | `0c4594e35b402377601dded5d1a95ef477478a01` | fix: import Codex usage from dotted rollout pages |
| `eb85f460669d4323ffaac1553eac908ff96cb454` | `b6f265a34697ab22fa4e61b78ab579d1d039d57f` | fix: preserve cache writes in native Codex usage |
| `dce5e4025f5a0c27f6c64001c97fdb5ff9b5da09` | `03586cfd70eeea44e4ff67400ce8b580027ab4e4` | fix: classify Claude native errors and interruption records |
| `21a27cdab0923231d26e6ebe6d7a71a346710c4d` | `5bced5bfff22b9b4d69b43b654b3ed59bd011509` | fix: dismiss cleaned history before native list refresh |
| `715d6ccf21fb5390227c0f5e522966e3a56affbe` | `c8f57443a505b952d96ecdddc55cc8b2ca70f720` | fix: derive missing OpenCode titles from real user prompts |
| `74b72e087fff7f49de16a3925b90239840a65490` | `a506429c1a430a40425d44f8eded6dda0e550de0` | fix: hide empty and orphaned ZCode history cards |
| `268671c3ca5f847aa9b9ba0263d9558ac61c33fc` | `b8a532e8957b8141b53f27ec75104e052d6a47dd` | fix: retain OpenCode recorded costs for long replies |
| `81db9557fb175ea5ab24b58e8447b9222b231a9c` | `1a8163e3bf441834f84279694d88ce157d7a0461` | fix: invalidate tool risk sandbox verdicts when inputs change |
| `4fb24a0917278d776fd2e8a4ad14373dec0ad736` | `32b69866cecbc024b5b14bb7ff8fbbbb9c842145` | fix: validate RFC1918 IPv4 candidates before reporting |
| `60105d5225754287d89d9b51cd6ac20697b4d426` | `8ceda710b98004ebdfcf9f6aec9e742e0c784026` | fix: localize historical command preview summary badges |
| `e45d51ff4431bfe78bd1e198c0e97a077fb3e5ab` | `8804782339f0ee9ce54c5d75e4c0a1d0dc326c38` | fix: keep the last provider API key enabled |
| `42c567016115cb2253326d12585b105e4a3a2fc4` | `37db0f80eb9a3ccf67f89967e8ad1fb628b1b7e7` | fix: align recycle-bin confirmations with deletion scope |

Selection resolves reproducible worker-list warnings (58), dotted-page usage rejection (52), cache-write loss (54), Claude native error/interruption projection (61/62), stale cleaned-history selection (48), OpenCode title fallback (43), empty/orphan ZCode cards (37), oversized OpenCode recorded-cost projection (38), stale sandbox verdicts (24), invalid RFC1918 candidates (23), missing preview translations (18/8), the user-confirmed final-enabled-key guard (19), and misleading recycle-bin confirmation scope (13). These are the precise code repairs, not acceptance of unavailable attachments, all native clients or all scenarios represented by a broader issue title.

## Excluded changes

- `cfa8855f` / item 33: marks incomplete cached Doubao catalogs as partial but does not recover missing account conversations. A completeness hint is not resolution of list completeness.
- `7b2066fc` / item 50: searches all ordinary-file content, while paginated-chain search improvements remain unsubmitted. The broader search issue is not resolved.
- `07e02aa0` / item 26: Gemini prompt-based fetch has partial semantic coverage and native CLI/OS-notification acceptance remains unverified.
- All pre-existing uncommitted backend, security, routing, history, model-default and documentation changes. In particular Qwen restoration and later Codex page-chain/usage changes are not silently included.
- No item 12 native-deletion repair is claimed: the confirmation change does not implement additional native deletion.

## Dependency and conflict review

The original local branch diverged before the remote CI fixes. Selecting directly onto the remote baseline preserves rustfmt corrections, `walk_files` raw cleanup discovery and the existing unrelated-legacy-name regression. The worker filter runs in grouped display discovery only. Documentation conflicts were resolved to retain only selected feature matrices and avoid claims for excluded features. OpenCode recorded costs depend on the selected title/card-metadata helper. Cache-write and dotted-page usage changes compose in the same importer. No workflow, dependency lockfile, native codec, Qwen configuration adapter or cleanup capability was changed.

## Combined verification

Host: macOS 15.3.1 / Darwin arm64, Rust and Cargo 1.98.1, Node 24.11.0, pnpm 10.12.3. Checked source tree: `37db0f80eb9a3ccf67f89967e8ad1fb628b1b7e7`; the publication-report commit only adds this report. Logs and command/result JSON: `/tmp/pr148-release-evidence/`. Frontend dependencies are reused without changing manifests or lockfiles. Cargo uses the existing shared artifact directory with incremental compilation disabled. No installed VaryAI application was launched, installed or replaced.

- `pnpm typecheck`, `pnpm format:check`, `pnpm build:renderer`, and `pnpm audit --prod`: passed; no known production dependency vulnerabilities.
- `pnpm test:unit`: 339 files / 6,131 tests passed, including Agent coverage-inventory contracts.
- Development launcher, CI policy, macOS DMG helper, TRAE bridge, model defaults, Pi identity, WorkBuddy authentication/history, Doubao check-in/history, Qoder history and Agent rewards: passed. Shared-v23 recovery: 5 passed.
- `pnpm test:qoder-codec`: 2 passed / 1 failed because this host's installed native SDK reports `qoder_codec_unavailable`. The codec and its tests are unchanged from the verified remote baseline. No installed application or assertions were changed to bypass this result.
- `cargo fmt --check`, `cargo check`, and strict `cargo clippy -- -D warnings`: passed.
- `cargo test --lib`: 8,522 passed / 1 failed / 51 ignored. The sole failure is the unchanged installed-Qoder-codec test, reporting unavailable/unsupported SDK. All selected repair regressions passed. This is not a passing full backend suite.
- `cargo test --no-fail-fast`: completed all targets. Library: 8,522 passed / the same 1 Qoder failure / 51 ignored. Integration targets: 164 passed / 3 failed, all in unchanged `profile_bundle`: Qwen apply rollback, Qwen saved selection restoration, and combined-adapter application. The Qwen adapter, configuration contract and these tests are byte-identical to the remote baseline; the installed-host failures were also recorded in earlier per-issue reports. No tests were skipped or assertions weakened. The source repair for Qwen under active development is excluded from this release.
- Original source workspace HEAD remains `42c567016115cb2253326d12585b105e4a3a2fc4`. Existing changes were preserved; a concurrent worker added its separate untracked Claude accounting test during verification. One inactive, reproducible Rust incremental cache directory was removed to avoid disk exhaustion; no source or application data was removed.

The Qoder and Qwen local acceptance gaps were disclosed to the coordinator before the publication-report commit. The authorized release includes only the selected repair regressions; local full-suite acceptance remains incomplete. The report is added after checks, with no further source changes. The resulting remote SHA and CI outcome will be handed off separately.

Remote CI acceptance is pending and native-client acceptance remains separate. No original defect attachment, Windows native application, OS notification delivery, signing, installer or release acceptance is inferred from synthetic checks.
