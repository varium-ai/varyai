# Grok Q&A export scope and failure diagnostics

The reported Windows screenshot shows `sessionHistory.incomplete` during the Markdown preview. The preview re-reads the native snapshot, so this is independent of the 40-message display pagination. The original Windows journal was not supplied. Read-only inspection of local macOS Grok metadata confirmed the existing summary, ACP event and chat checkpoint formats, but does not identify the screenshot's exact failing branch.

A reproducible adapter defect was found: Q&A export omits all tool records, yet its Grok reader still rejected non-text or unsupported tool-result attachments. Ordinary browsing can display user/assistant text while marking that history incomplete. The old preview also reused a continuation-copy error for incomplete snapshots, unsupported input and sanitizer limits, obscuring the actual reason.

The Grok reader now omits tool-result payload inspection only for `Some(false)` (Q&A export), for both ACP events and chat checkpoint records. It still verifies native identity, journal termination, snapshot stability and checkpoint counts. Full export and ordinary browsing retain their output checks. In-progress ACP conversations still fail export completeness. No arbitrary content is serialized, no redaction check is skipped for exported text and no source file is modified.

The shared exporter now reports distinct fixed errors for an incomplete selected record, an unsupported native format, a text/document size limit and a sanitizer failure. Messages are localized in all four runtime languages. The UI maps legacy completeness errors to export-specific guidance and disables both actions on preview failure. Consent, revision, recycle-bin and file-path checks remain unchanged; no Agent gains unsupported export eligibility.

Synthetic regressions cover Grok stream and checkpoint Q&A export with non-text tool results, full-export rejection, unfinished turns, existing malformed/oversize/partial native exports and each localized preview error. Per user instruction, no tests were executed.

Verification on the working tree over `2201e03e`, macOS arm64, Rust 1.98.1, Node 24.11.0: `pnpm typecheck`, `pnpm build:renderer`, `cargo check --tests --manifest-path src-tauri/Cargo.toml`, production strict Clippy, scoped formatting and diff whitespace checks passed. Native Windows export, installed application interaction and the screenshot's exact native record remain unverified. No app was launched, installed or replaced.
