//! Pure protocol request/response transforms, SSE framing/streaming adapters,
//! canonical JSON / tool-media helpers, and token usage parsing.

pub mod error;
pub mod gemini_schema;
pub mod gemini_shadow;
pub mod json_canonical;
pub mod reasoning_bridge;
pub mod shared_types;
pub mod sse;
pub mod streaming;
pub mod streaming_gemini;
pub mod streaming_responses;
pub mod tool_media;
pub mod transform;
pub mod transform_gemini;
pub mod transform_responses;
pub mod usage_parser;

pub use error::ProtocolError;
