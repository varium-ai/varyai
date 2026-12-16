//! Error type for pure protocol request/response transforms.
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProtocolError {
    #[error("Invalid request: {0}")]
    InvalidRequest(String),
    #[error("Transform error: {0}")]
    TransformError(String),
    #[error("Internal error: {0}")]
    Internal(String),
}

pub type ProxyError = ProtocolError;
