# BosAgent transcript projection and completion visibility

The user reported raw bosagent_input attachment context in the conversation bubble
and an assistant reply appearing only after the following user prompt.

Read-only inspection of installed BosAgent code and local journal structure found
model_usage records with a parentId pointing to the user while activeLeafId points
to the completed assistant or a later custom record on its branch. The old reader
selected the last physical record, walked parentId and omitted the completed reply.
A later semantic record rejoined the correct branch, causing delayed visibility.
Only schema keys, lengths and relative record indexes were inspected in diagnostics;
no private transcript text, tool arguments or local session paths were printed.

The BosAgent JSONL reader now keeps a separate semantic leaf. Usage-only records
do not select another conversation branch, and references through usage records
resolve to the existing semantic leaf. Non-null activeLeafId must refer to that
prior leaf; inconsistent or malformed values mark the snapshot incomplete while
preserving its last readable branch. Pi and OMP keep their existing tree semantics.
Counting ignores BosAgent usage-only nodes while preserving branch/compaction checks.
Legacy, CN and international editions share this implementation on macOS/Windows.

Display projection recognizes only a complete trailing bosagent_input envelope,
canonical UUID and the known native attachment guidance header. It renders the
preceding composer text; literal, malformed and oversized input stays intact.
SDK conversation unwrapping remains separate. Existing image blocks retain their
reader path; this does not claim recovery of unavailable images. Export retains
attachment context and is not changed to the condensed display text. Native files,
audit text inspection, forwarding and protocol parameters are not modified.

An open granted BosAgent detail refetches every five seconds in the foreground,
or thirty seconds when multiple transcript pages have been loaded. The existing
query refetches all loaded pages and revision handling prevents mixed snapshots.
Background tabs and errored queries do not poll. Other Agents keep their existing
refresh policy. The change does not watch ungranted roots or start a native client.

Regression sources cover all three BosAgent editions, a completed reply before
and after the next prompt, missing/null/invalid/cross-branch leaf references,
normal/detail/export reads, Pi/OMP preservation, SDK/attachment envelope validation,
invalid/ordinary input and frontend polling without a second user prompt. Tests
were added before implementation and extended afterward, but were not run following
the user's instruction. No native runtime self-test or repaired-client acceptance
has been performed. The format observation is not end-to-end acceptance.

Host: macOS arm64, Rust 1.98.1, Node 24.11.0, pnpm 10.12.3; shared working tree over
5e2a6ca8f with concurrent unrelated history changes. Typecheck, renderer build,
frontend formatting and cargo check -p varyai-session-history --all-targets passed.
Strict all-target Clippy was blocked by new_without_default for TestAgentDir in
varyai-agent-configs/src/pi_config/mod.rs. The final compile reports eight warnings
in the shared tree, including unrelated trash-test imports and dead code. No
assertions or lint requirements were weakened.
Windows/Linux execution and remote CI remain pending. No application was launched,
updated or replaced, and no transcript was written. The user subsequently requested commit and push without running tests. No tests
were run for submission; remote CI availability is reported separately after push.

Logs: /tmp/varyai-bosagent-typecheck-final.log, /tmp/varyai-bosagent-build.log,
/tmp/varyai-bosagent-format-check.log, /tmp/varyai-bosagent-cargo-check-final.log
and /tmp/varyai-bosagent-clippy.log.

## Referenced image blobs

Follow-up native inspection found the image block stores blob:sha256 plus a
64-character lowercase digest, not base64 data. Its corresponding raster exists
under the same edition runtime/config/blobs and matched the digest. Diagnostics
reported only scheme, byte length, signature and digest-match booleans. This is
native format evidence, not repaired-client UI acceptance.

BosAgent detail reads now resolve referenced image blocks from that runtime only,
before the shared native image parser. Directory and regular-file capability
helpers reject symlinks; digest syntax forbids traversal. The reader validates
SHA-256, declared raster MIME/signature, a 4 MiB image limit and a 24 MiB total read
budget. Missing, corrupt, unsupported or oversized blobs keep the existing image
unavailable fallback. No arbitrary attachment paths, remote URLs or other edition
directories are searched. Export and other Agent image adapters remain unchanged.

Added synthetic cases for legacy/CN/global resolution, detail image URLs, missing
files, original journal preservation, invalid digests/MIME, budget exhaustion and
Unix symlink refusal. Tests were not executed per user instruction. The portable
implementation compiles on the current macOS host, including test targets; native
Windows/Linux execution and repaired-client visual acceptance remain unverified.
The shared tree advanced to f4c5171ec during this follow-up. Command:
cargo check --manifest-path src-tauri/Cargo.toml -p varyai-session-history --all-targets
passed with seven warnings in other shared-tree files. Log:
/tmp/varyai-bosagent-blob-check.log. No application was launched or modified.

