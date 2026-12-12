# TRAE gateway registration recovery

## Evidence and cause

The installed macOS log recorded International TRAE returning HTTP 401 at `connection_auth`, with `registration_missing` and zero upstream attempts. Both saved edition outboxes were enabled and delivered. Subsequent read-only checks returned HTTP 200 for both authenticated local model-list endpoints and confirmed native configuration matches. These later observations show recovery, not acceptance of the original failed request.

The generic startup loader enumerated the shared connection registry, which excludes both dedicated TRAE editions. Their credentials were restored only during native catalog synchronization. That synchronization restored admission before native calls only when the entire projected catalog was unchanged. Catalog changes therefore made credential restoration depend on successful native delivery. A failed update also saved `delivered=false`, losing evidence that the unchanged credential had previously been delivered. The outer sync discarded its error.

This is a code-level recovery gap consistent with the observed failure. The old diagnostic log did not record the failed delivery reason, so the exact catalog delta and failing native operation from that incident cannot be reconstructed.

## Change

Persist a separate optional `admission_acknowledged` flag. Existing outboxes fall back to their delivered flag. After successful delivery, an ordinary pending catalog update preserves credential acknowledgement. Explicit repair, suspension, disable and detected configuration conflicts clear or reject it. Recovery validates the edition-specific loopback URL, provider identity, protocol, matching credential and nonempty model metadata.

Restore acknowledged admission during service construction with edition-specific consent and before catalog synchronization while the gateway is running and clients are unpaused. The delivery transaction also restores admission before attempting an updated native catalog. Current routing still checks models and provider availability against the live catalog. No provider credentials or model requests are changed. Delivery failures now emit a fixed, credential-free pending diagnostic.

Both domestic and international editions use the shared implementation on macOS and Windows. No application is launched, restarted or replaced; no installed account/configuration file is edited by this work.

## Verification

Base: `438755c07`; isolated worktree `/tmp/vary-trae-admission-recovery`. Host: macOS 15.3.1 arm64, Rust 1.98.1. Other ongoing workspace changes are preserved.

Regression fixtures cover initial versus acknowledged delivery, gateway restart, an offline catalog change, persistence across another restart, suspension, explicit repair, legacy outboxes, disabled intent, changed configuration, invalid credential/endpoint/protocol and malformed storage for both editions. Added fixtures were not executed, following the user's instruction to stop local tests. Native restart recovery, Windows execution and remote CI remain unverified. The read-only authenticated endpoint checks used no model inference and do not establish forwarding acceptance.

`cargo check --manifest-path src-tauri/Cargo.toml` passed. `cargo check --tests --manifest-path src-tauri/Cargo.toml` passed, compiling the regression fixtures without executing them. `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` and `cargo fmt --check --manifest-path src-tauri/Cargo.toml` passed. Frontend checks are not applicable to these Rust-only changes. Full test execution remains intentionally pending.
