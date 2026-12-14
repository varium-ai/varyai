# Native transcript original image display

The transcript previously reduced supported embedded images to a count and rendered Tideport `<image ... path="...">` markers as ordinary text. The shared detail response now includes validated raster data URLs. Existing native raster images and explicit user attachment markers can render as thumbnails with a modal full-size view. Missing or unsupported files retain a localized unavailable count; attachment filesystem markers are omitted from the display copy only.

Local resolution accepts only paths inside the granted native history roots or the known Tideport/Preview `agent-session-attachments` directories. Capability-relative reads reject traversal and symlink escapes. Only PNG, JPEG, GIF and WebP signatures are accepted, with bounded file and aggregate payload sizes. No HTTP fetch, arbitrary local path, SVG/HTML, direct file URL or executable content is exposed. The renderer independently restricts sources to raster data URLs. Original journal text, export and continuation parsing remain unchanged.

macOS and Windows use their respective application-data attachment directories; Linux retains the equivalent configuration directory. Existing source adapters that do not extract native image content remain explicitly unverified; this does not claim new extraction support for every native schema. The per-Agent coverage matrix records the shared UI behavior separately from source acceptance.

Synthetic regressions cover embedded/native marker projection, unauthorized roots, traversal, non-image bytes and Unix symlink escapes, plus shared renderer attachment display for the history Agent inventory. Local tests are not executed per user instruction. The screenshot's original attachment was found on disk with a PNG filename and 248,147 bytes. The running installed application has not been restarted or replaced; native UI and Windows acceptance remain pending.

Verification on macOS arm64, Rust 1.98.1 and Node 24.11.0: TypeScript, renderer production build, frontend formatting, Cargo formatting, Cargo check including test targets, strict production Clippy and diff whitespace checks passed. No local tests executed. Concurrent unrelated session and routing edits were preserved.


## Combined submission validation (2026-12-14)

The final combined working tree over `7ce23c97` was checked on macOS 15.3.1
arm64, Rust/Cargo 1.98.1, Node 24.11.0 and pnpm 10.12.3. Typecheck, renderer
build, Prettier, production dependency audit, Cargo formatting, Cargo check and
strict production Clippy passed. Full frontend: 335 files / 5,881 tests passed.
The earlier test-execution deferrals above describe the original individual
work; this combined submission executed those regressions.

Full `cargo test --no-fail-fast` reached all targets: library 8,492 passed,
one existing installed Qoder codec failure, 51 ignored; integration 164 passed
and three Qwen profile-bundle apply/restore failures. Eleven helper suites and
CI-policy passed; the installed Qoder codec helper retains one failure. These
local failures remain explicit and no assertions/checks were weakened. Logs:
`/tmp/vary-all-final-*.log` and `/tmp/vary-all-final-helpers/`.
Native repaired OpenClaw badge, installed image rendering, per-Agent event
capture and Windows/native platform acceptance remain unverified. Remote CI
must validate the new combined revision; earlier CI results do not validate it.
