# Codex attachment projection repair

## Scope and pre-implementation inventory

The original isolated repair started at `93e2224f`, which already contains
`0d04623c`. It is now migrated onto the existing `codex/history-and-agent-fixes`
branch without creating another branch or worktree. The original verification
below is historical; current combined results are recorded in the
[batch migration report](2026-12-15-history-batch-migration.md).
No installed application or real session is modified.

| Agent / editions | Entry / adapter | Runtime / UI change | Verification status |
| --- | --- | --- | --- |
| Codex desktop and CLI | Granted history detail, native rollout blocks | Recognize the complete attachment envelope; correlate native raster blocks and attachment references | macOS synthetic detail/renderer regressions passed; installed UI and Windows pending |
| Claude CLI, Claude desktop | Existing native readers, shared detail projection | Preserve ordinary text; shared attachment projection only | Shared synthetic projection/renderer/consent regressions passed; native acceptance unverified |
| Gemini, Grok Build, OpenCode, OpenClaw, Hermes, Pi, OMP | Existing native readers, shared detail projection | Preserve ordinary text; shared attachment projection only | Shared synthetic projection/renderer/consent regressions passed; native acceptance unverified |
| WorkBuddy domestic/international, Qoder, Doubao Work, Trae domestic/international | Existing native readers, shared detail projection | Preserve ordinary text; shared attachment projection only | Shared synthetic projection/renderer/consent regressions passed; native acceptance unverified |
| Kimi, Qwen, ZCode, DeepSeek Harness, T3 Code, BosAgent | Existing native readers, shared detail projection | Preserve ordinary text; shared attachment projection only | Shared synthetic projection/renderer/consent regressions passed; native acceptance unverified |
| GLM compatibility ID | Not a history source in backend `Agent::ALL` | No new source support claimed | Not applicable as a separate history source |

The inventory was checked against `APP_IDS` and `Agent::ALL`. Every applicable
source uses the same consent gate and detail projection; this does not establish
native image extraction support in adapters that do not already supply images.
macOS and Windows use the existing platform-specific attachment roots; this
repair must not authorize the general temporary directory or clipboard paths.

## Initial evidence

All three supplied screenshots were inspected. The first exposes the attachment
envelope and marker; the second shows one native image and a short user request;
the third shows one available thumbnail plus an incorrect unavailable count.
Read-only inspection of local rollout structure found the same envelope shape:
an initial newline, `# Files mentioned by the user:`, file headings,
`Image attachment: true`, the exact instruction-separation sentence, and
`## My request:`. Image markers, embedded `input_image` blocks and closing
`</image>` blocks are separate native content blocks; a two-image example uses
the same ordered structure. No private prompt, path or image data is recorded here.
The screenshot owner's sessions are not present in this machine's home directory.

## Root cause and behavior

The original projection searched arbitrary user text for `<image ...>` and
removed only the opening tag. It never recognized the desktop attachment
envelope. Native parsing had already collected the embedded raster separately,
so the failed clipboard-file lookup added another unavailable image even when
the same image was already displayed. Closing tags could also reach Markdown.

The repair validates the complete envelope, file-name/path agreement, exact
separator and ordered trailing markers before extracting the request. Ordinary
text containing similar headings or tags is preserved, not interpreted as a
filesystem request. Native block adjacency records the identity between an
opening marker, raster block and closing tag. Each correlated attachment uses
its embedded raster first, then a capability-confined local fallback. Duplicate
bytes in distinct native slots stay distinct; unrelated embedded images are
never matched merely by count. Invalid/unsupported raster blocks retain their
slot and make continuation incomplete, without fetching remote URLs.

The identity metadata is skipped by serialization, preserving existing turn
fingerprints and continuation digests. Journal text and valid image payloads,
protocol forwarding and export are not rewritten. Only the detail display copy
is unwrapped. Existing 64K display and image/page budgets remain in force.

## Before and after evidence

- An isolated detached `93e2224f` worktree with only the initial six regression
  tests imported reproduced all six failures, including the real
  `access::list` → history list → `detail` entry, old flattened history, multiple
  images, Windows-style clipboard references and ordinary literal marker text.
  The test fixtures use temporary homes and synthetic images; logs are
  `/tmp/vary-attachment-before.log`.
- The repaired projection passes 11 tests (including the consented detail-entry
  subprocess), one/two/three-image slots, pure images, valid/missing/invalid
  images, fallback permissions, literal body markers/whitespace, all 22 history
  Agents' shared projection and symlink/traversal boundaries. The detail fixture
  verifies exactly one user turn, the original short request, exactly one raster,
  denied reads after revocation and byte-identical source journal afterward.
- The real `NativeHistoryBrowser` → `HistoryTranscript` renderer entry is tested
  with the corrected detail response: one thumbnail, short request, no wrapper
  or unavailable notice. This is an API-mocked component test, not an installed
  native-app self-test. The expanded history suite passes 626 tests, including
  pure/multiple images and denied rendering for every history Agent.

## Verification record

Host: macOS 15.3.1 arm64; Rust 1.98.1, Cargo 1.98.1, Node 24.11.0,
pnpm 10.12.3. Checked changes are the isolated repair over `93e2224f`, not the
original multi-change branch. Cargo uses the existing build cache with
incremental compilation disabled and dev/test debug info disabled. An initial
build ran out of disk space; the coordinator restored free space and the checks
were rerun. No other cache or real session was deleted by this worker.

Passed: `pnpm typecheck`, `pnpm build:renderer`, `pnpm format:check`, full
`pnpm test:unit` (339 files, 6,180 tests), production dependency audit,
all ten non-codec CI helper suites, CI-policy helper, focused image tests,
`cargo fmt --check`, `cargo check` and strict production `cargo clippy`.
The changed test file additionally passes Prettier and `git diff --check`.

`cargo test --lib`: 8,538 passed, 51 ignored, one installed-Qoder-codec failure;
the CI Qoder codec helper fails with `qoder_codec_unavailable` as well. These are
outside the modified paths and were already recorded for the base submission;
no assertion, dependency or check was weakened. Full integration results and
remote revision-specific CI are recorded separately before delivery.

`cargo test --no-fail-fast` completed every target: the same library codec
failure, integration 164 passed / 3 failed (the existing Qwen profile-bundle
apply/restore failures), plus zero-test targets. All changed history regressions
passed in the complete run. Logs for all commands are
`/tmp/vary-attachment-*.log`. These existing failures are disclosed before the
isolated commit; local checks are not represented as universally passing.

## Acceptance gaps

No installed VaryAI or Agent process was launched, replaced or restarted.
The screenshot owner's private session and clipboard files cannot be reproduced
on this host; the native schema was inspected read-only locally and reconstructed
with synthetic data. Installed macOS UI, Windows UI/native acceptance, and live
native image extraction for other Agents remain unverified, not accepted by
the shared projection/component results. Cross-platform backend acceptance
requires the exact pushed revision's Linux, Windows and macOS CI jobs.
