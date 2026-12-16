#[allow(unused_imports)]
pub use varyai_protocol_bridge::providers::transform_codex_responses_namespace::{
    flatten_request_namespaces, namespace_restore_map, restore_response_namespaces,
    NamespaceLookup, NamespacedName, StackToolName,
};

pub type ResponseNamespaceTable =
    varyai_protocol_bridge::providers::transform_codex_responses_namespace::ResponseNamespaceTable<
        crate::proxy::security::http_restoration::DlpResponseNamespaceTable,
    >;
