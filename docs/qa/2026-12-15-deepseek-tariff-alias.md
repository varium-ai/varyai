# DeepSeek served-version tariff lookup

Reviewed on macOS Darwin 24.3.0, Rust 1.98.1, with `CARGO_INCREMENTAL=0`,
from `16cc8963` plus the isolated pricing working-tree changes.

The official pricing page at <https://api-docs.deepseek.com/quick_start/pricing>
was retrieved on 2026-12-15 and identifies `deepseek-flash` as served by
`DeepSeek-V4.1-Flash-1214`. The two documented V4.1 Flash labels reuse the
configured tariff, while an exact user-defined version price retains priority.
Unknown V4.2 versions remain unpriced. No supplier invoice, historical off-peak
discount or currency conversion is inferred.

The focused lookup regression and all 12 history pricing-attribution regressions
pass. Cargo check, strict Clippy and formatting pass. The full library run has
six failures outside pricing (Hermes installer, installed Qoder codec, two
Hermes/Doubao redaction cases, Codex purge and ZCode purge); these are not accepted
as passing. Full integration, remote CI and native client acceptance remain
unverified at this commit. Windows-only execution is excluded by request.

This shared lookup applies to recorded model evidence across all Agent paths;
the per-Agent native-adapter limits are recorded in the accompanying
[history pricing matrix](2026-12-15-history-pricing-attribution.md).
