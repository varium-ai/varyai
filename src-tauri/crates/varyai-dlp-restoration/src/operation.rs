//! Forwarder-issued routing facts for DLP restoration scopes.

/// Forwarder-issued routing facts, separate from exact actual-send authority.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DlpResponsesOperation {
    Responses,
    Compact,
}

pub struct DlpOperationDescriptor<'a> {
    pub base_prefix: &'a str,
    pub query: &'a str,
    pub route_mode: &'a str,
    pub operation: DlpResponsesOperation,
}
