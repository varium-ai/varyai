# Combined security regression and isolated retest

Verification on the working tree over `55b65bc3`, macOS 15.3.1 arm64,
Rust/Cargo 1.98.1, Node 24.11.0 and pnpm 10.12.3. Concurrent history/provider/
routing changes were present and preserved. No commit, push or app replacement
is part of this retest.

## Automated checks

- Focused sandbox, hooks and localized command preview: 190 tests passed.
  The first run exposed two assertions observing Query mutation reset before its
  notification rendered; they now wait for state publication. No product
  assertion or timeout was relaxed.
- Full frontend: 336 files / 6,086 tests passed. Typecheck, build, formatting,
  production dependency audit and helpers passed except the existing installed
  Qoder codec helper (`qoder_codec_unavailable`).
- New backend RFC1918 cases: two passed, including sandbox/forwarding/reversible
  detector coverage and preserved invalid text beside redacted valid addresses.
- Gemini schema and proposal-storage/notification pipeline: two passed.
- Native audit inventory: one test passed across AppType::all.
- Qwen registered Anthropic route JSON/SSE contract roundtrip: passed.
- Full Rust library: 8,513 passed, one installed-Qoder-codec failure, 53 ignored.
  All integration targets completed: 164 passed, three profile-bundle failures
  involving saved Qwen selection/apply/restore and combined adapter application.
- Rust formatting initially found two concurrent history-file differences;
  formatting was applied. Strict Clippy initially found a concurrent test-only
  T3 helper compiled in production; the shared tree now gates it with cfg(test).
  Final format, Cargo check and strict production Clippy passed.
- Initial Rust compilation exhausted disk space. After shared build activity
  released space, recompilation passed. No unrelated artifacts were deleted.

## Actual native client retests

Qwen Code 0.29.5's official isolated JS entry ran with Node 24.11.0, temporary
HOME/QWEN_HOME and cwd, an in-memory database and dynamic loopback upstream.
macOS sandbox denied external networking, host HOME reads, process forks and
additional executables. Real native requests included system and tool schemas.
All three controls exited zero with exactly one upstream request each:

- redact_restore: upstream contract hidden, client contract restored.
- ordinary redact: upstream contract hidden, no plaintext restoration.
- disabled custom rule: original contract forwarded and returned.

The native test is `isolated_qwen_0295_contract_restore_native_request` and is
ignored by default. Its synthetic HTTP counterpart exercises JSON and SSE plus
explicit block rejection. This current-version result does not identify the
unique cause of the historical retained body, which is unavailable here.

Gemini native retest is still in progress. The available installed CLI is 0.71.1,
not the original report's 0.72.0. No native acceptance is claimed until complete.

Logs use `/tmp/varyai-security-retest-*.log`. Installed GUI and OS notification
delivery, Windows/WSL2 native-client acceptance and remote CI remain unverified.
Synthetic record notification checks establish emission after persistence only.
