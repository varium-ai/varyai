# Doubao Work Windows launch probe failure

## Evidence

The supplied diagnostic export identifies Windows x86_64 and Vary AI 0.5.12. On 2026-12-11, nine Doubao Work launch attempts between 10:58:15 and 11:01:45 failed during `initial_probe`. Every attempt recorded `QueryFullProcessImageNameW` Win32 error 31 followed by `agentConnections.restartFailed`. There is no corresponding Doubao `action_start`, `cold_launch` or successful launch event in that interval. The exported connection state is waiting and inactive.

The observed failure occurs while inspecting an existing matching-name process, before choosing cold launch or restart. The native enumerator treats failure to establish an owned live process image as an error. This avoids acting on unknown processes, but one unsupported image query prevents the explicit launch action from progressing. Error 31 alone does not establish whether the underlying cause is the client's process type, Windows behavior or external software. The export does not include sufficient evidence to assign that cause.

## Change

When the standard full-image query fails, query `ProcessImageFileNameWin32` through `NtQueryInformationProcess` on the same open process handle. Bound allocations to 128 KiB, validate the returned `UNICODE_STRING` length, alignment and in-buffer range before dereferencing, decode UTF-16 strictly and require an absolute path without embedded NULs. If both queries fail, the operation still fails; never substitute the snapshot basename, registry installation path or command-line executable for verified process identity.

The existing same-user/session, registered installation path, creation time, command-line exclusion and same-instance revalidation checks remain in force. Successful fallback emits only an Agent ID and fixed API name. No executable paths, command lines or credentials are added to diagnostics. The shared Windows lifecycle adapter serves all registered desktop Agents and editions; macOS continues to use its existing native bundle/process implementation. Doubao's loopback debugging launch arguments are unchanged.

## Verification

Base revision: `438755c07`. Host: macOS 15.3.1 arm64, Rust 1.98.1. An isolated worktree at `/tmp/vary-doubao-windows-launch` contains only the two lifecycle source changes, preserving ongoing work in the main checkout.

Synthetic fixtures cover primary success, error-31 fallback success, failure of both probes, invalid/relative/NUL-containing paths and invalid native string buffer ranges. The fallback policy fixture iterates the registered Windows desktop Agent inventory. Per the user's earlier instruction, no test suite was executed. Fixture compilation is distinct from execution.

A minimal extracted adapter compiled for `x86_64-pc-windows-msvc` using the installed windows-sys API definitions; this verifies API names and types, not the complete application or Windows runtime behavior. Whole-tree `cargo check --tests` encountered concurrently edited OpenCode calls to private trash helper functions; an initial fixture inventory typo was also corrected. In the isolated worktree, `CARGO_INCREMENTAL=0 cargo check --tests --manifest-path src-tauri/Cargo.toml`, strict `cargo clippy -- -D warnings` and `cargo fmt --check` passed. The checked lifecycle source files match the main worktree byte-for-byte. These isolated results do not validate unrelated combined-tree changes.

No application was launched, stopped, installed or replaced. A macOS compile cannot validate Windows launch success. The affected Windows machine must verify the new fallback and successful startup; native acceptance, the full combined working tree and remote CI remain pending.
