# Codex native cache write compatibility

The Lark table showed P1 row 54, Codex history cache-write compatibility risk,
version 0.5.0 / PC. Its attachment and comments were not read: the shared Chrome
window changed to another table and an editable table name, after which all UI
interaction stopped. No text, rename or save was performed in this task.
Later instructions assigned browser inspection to a dedicated reader. This is a
confirmed code compatibility repair, not acceptance of the original Bug scenario.

Reference: [Magpie Codex reader at bbfa00e5](https://github.com/yetone/magpie/blob/bbfa00e5f912aefb2fc9c9f43fe3ba3c3b0a604b/internal/sessions/codex.go#L75-L99)
reads cache_write_input_tokens and excludes cache reads and writes from fresh
input. VaryAI previously dropped this native field and always inserted zero
cache_creation_tokens. A synthetic fixture with total input 100, cache read 20,
cache write 30 and output 10 reproduced cache creation 0 instead of 30.

The parser now retains native cache writes in cumulative/per-request counters,
snapshot signatures, cumulative high-water tracking, deltas and replay matching.
The history projection reports fresh input 50, read 20, write 30 and output 10.
Persistence retains inclusive input 100 and separate cache buckets, allowing the
existing Codex cost calculator to charge 50 fresh inputs and avoid double counting.
The same input through custom fixture prices 1/2/3/4 per million produces 0.00025.
Missing/invalid/negative write fields retain legacy zero behavior. Excessive cache
read/write buckets are bounded by total input. Source bytes remain unchanged.

No storage schema, protocol payload, native file, credential or user setting is
changed. Existing already-imported records are not automatically rewritten;
explicit usage rebuilding may be necessary to recover their old cache writes.
The shared Rust implementation applies on macOS and Windows; native acceptance
on either platform remains unverified. The per-Agent matrix records applicability.

## Verification

Base HEAD 8d230968 on macOS 15.3.1 arm64, Rust 1.98.1, Node 24.11.0,
pnpm 10.12.3, with concurrent unrelated working changes. The first fixture failed
before implementation with cache creation 0 versus expected 30, then passed after
the repair. The full Codex usage module passed 59 tests / 1 ignored, including four
new cache-write regressions covering exact pricing/persistence, repeated insert,
source preservation, cumulative changes/reset, signature distinction, malformed
fields, legacy fields, clamp behavior and the real file sync cursor.

Full project verification is pending. Logs are /tmp/hawkfish-p1-54-\*.log.
Original screenshot/comment acceptance, native macOS/Windows, Linux and remote CI
remain unverified. No external publication or Bug table mutation was performed.

Final `cargo test --manifest-path src-tauri/Cargo.toml`: 8,532 library tests passed,
1 failed, 54 ignored. The sole failure was
proxy::qoder_codec::tests::qoder_installed_runtime_decodes_redacts_and_resigns_large_native_payload,
whose error reports unavailable/unsupported installed Qoder codec. The command
stopped before integration targets. No assertion or environment requirement was
weakened. Integration acceptance and full backend acceptance remain incomplete.
The host had approximately 1.4 GB free after checks; no additional full rebuild was
started. The staged change excludes the pre-existing normalize_codex_model
visibility change and all other concurrent fixes.
