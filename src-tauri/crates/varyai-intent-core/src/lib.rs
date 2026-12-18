//! Standalone intent routing domain core, Codex thread storage, and pure
//! proxy intent protocol/continuation/compaction/checkpoint engines.
//!
//! Positioned below `varyai-backend` so intent core logic compiles in parallel
//! with zero runtime hook overhead on the proxy hot path.

pub mod proxy;
pub mod routing;
