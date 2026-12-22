//! Static, lock-free security audit and built-in tool schema specifications.

use crate::{AgentId, AgentSpec};

/// Parameter inspection strategy for a built-in native tool schema entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolFieldRule {
    /// Fixed required string parameter name (e.g. `"command"`, `"cmd"`, `"file_path"`).
    Static(&'static str),
    /// Gemini `web_fetch` selects `"prompt"` when declared required, otherwise `"url"`.
    GeminiWebFetch,
}

/// Semantic risk-analysis category for a trusted built-in native tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolSemanticKind {
    Shell(&'static str),
    Read(&'static str),
    Write(&'static str),
    GeminiReplace,
    Delete(&'static str),
    Network(&'static str),
    GeminiFetch,
    Patch,
}

/// Outbound request tool-catalog parsing style for an Agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCatalogStyle {
    /// Standard OpenAI / Anthropic / Gemini tool declarations.
    Standard,
    /// Codex declarations: `function.name` fallback, trimmed duplicate counting, `parameters`-only schema.
    CodexParametersOnly,
}

/// Client-specific runtime notice envelope appended after authored user turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeNoticePolicy {
    /// No client-appended user-role runtime notices.
    None,
    /// `<system-reminder>...</system-reminder>` blocks only (e.g. Kimi).
    SystemReminder,
    /// DeepSeek Harness runtime context snapshots plus `<system-reminder>` blocks.
    DeepSeekHarness,
    /// OpenClaw `OpenClaw runtime context:\n...\nEnd OpenClaw runtime context.` blocks.
    OpenClawContext,
}

/// Native client-report tool schema descriptor (non-proxy execution reports).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportToolSchema {
    pub schema_id: &'static str,
    pub tool_name: &'static str,
    pub semantic: ToolSemanticKind,
}

/// Static mapping from a native client tool name to its outbound validation rule and risk semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolRiskSchemaEntry {
    pub tool_name: &'static str,
    /// Outbound proxy tool-catalog validation rule (`None` for native-hook or custom-call-only tools).
    pub field: Option<ToolFieldRule>,
    /// Semantic risk-analysis category (`None` preserves Unknown evaluation).
    pub semantic: Option<ToolSemanticKind>,
}

/// Explicit tool-risk coverage declaration for every [`AgentId`].
///
/// Using an explicit enum prevents new Agents from silently falling through to
/// empty tool catalogs without recording a deliberate classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolRiskSupport {
    /// Outbound proxy request tool-schema validation and risk semantics.
    ProxySchemas {
        schema_id: &'static str,
        schemas: &'static [ToolRiskSchemaEntry],
    },
    /// Client-side native hook adapter (no proxy request tool catalog).
    NativeHook {
        schema_id: &'static str,
        schemas: &'static [ToolRiskSchemaEntry],
        report: Option<ReportToolSchema>,
    },
    /// Explicitly out of scope or legacy with a documented reason.
    Unsupported(&'static str),
}

/// Header/body extraction strategy used by `proxy::session::extract_client_session_id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientSessionPolicy {
    /// Take the first header that appears exactly once and normalizes cleanly.
    FirstUnique,
    /// Take the first present header; duplicate or invalid values stop lookup.
    StrictFirst,
    /// Take the first present non-empty trimmed header without duplicate rejection.
    FirstPresent,
    /// Take the first present non-empty header verbatim (legacy Anthropic compatibility).
    FirstPresentRaw,
    /// Responses-style extraction (header length > 20, metadata length > 10).
    Responses,
    /// Rely on metadata fallback only.
    MetadataOnly,
}

/// Unified static session-ID extraction metadata shared by routing,
/// title attribution, and usage accounting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionIdentitySpec {
    pub client_policy: ClientSessionPolicy,
    pub client_headers: &'static [&'static str],
    pub client_prefix: Option<&'static str>,
    pub client_body_session_fallback: bool,
    pub accounting_headers: &'static [&'static str],
    pub accounting_preferred_header: Option<&'static str>,
    pub accounting_body_pointers: &'static [&'static str],
    pub accounting_claude_user_id: bool,
    pub title_headers: &'static [&'static str],
    pub title_body_pointers: &'static [&'static str],
    pub title_strip_prefix: Option<&'static str>,
    pub title_strip_prefix_required: bool,
}

impl SessionIdentitySpec {
    pub const EMPTY: Self = Self {
        client_policy: ClientSessionPolicy::MetadataOnly,
        client_headers: &[],
        client_prefix: None,
        client_body_session_fallback: false,
        accounting_headers: &[],
        accounting_preferred_header: None,
        accounting_body_pointers: &[],
        accounting_claude_user_id: false,
        title_headers: &[],
        title_body_pointers: &[],
        title_strip_prefix: None,
        title_strip_prefix_required: false,
    };
}

/// Capability 5: Static, lock-free security audit metadata.
///
/// Hot-path consumers read immutable values from this spec without acquiring
/// locks or allocating during request forwarding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecurityAuditSpec {
    pub session_label_prefix: Option<&'static str>,
    pub audit_session_prefix: Option<&'static str>,
    pub headerless_skew_ms: i64,
    pub private_headers_to_strip: &'static [&'static str],
    pub tool_risk: ToolRiskSupport,
    pub tool_schema_id: Option<&'static str>,
    pub tool_schemas: &'static [ToolRiskSchemaEntry],
    pub report_tool_schema: Option<ReportToolSchema>,
    pub tool_catalog_style: ToolCatalogStyle,
    pub native_proxy_observation: bool,
    pub runtime_notice_policy: RuntimeNoticePolicy,
    pub session_identity: SessionIdentitySpec,
}

impl SecurityAuditSpec {
    pub const DEFAULT_HEADERLESS_SKEW_MS: i64 = 3_000;
    pub const OPENCLAW_HEADERLESS_SKEW_MS: i64 = 10_000;

    /// Build a [`SecurityAuditSpec`] deriving `session_label_prefix` from `spec`
    /// and `tool_schema_id`/`tool_schemas`/`report_tool_schema` from `tool_risk`
    /// so paired fields can never diverge.
    #[allow(clippy::too_many_arguments)]
    pub const fn new(
        spec: &AgentSpec,
        audit_session_prefix: Option<&'static str>,
        headerless_skew_ms: i64,
        private_headers_to_strip: &'static [&'static str],
        tool_risk: ToolRiskSupport,
        tool_catalog_style: ToolCatalogStyle,
        native_proxy_observation: bool,
        runtime_notice_policy: RuntimeNoticePolicy,
        session_identity: SessionIdentitySpec,
    ) -> Self {
        let (tool_schema_id, tool_schemas, report_tool_schema) = match tool_risk {
            ToolRiskSupport::ProxySchemas { schema_id, schemas } => {
                (Some(schema_id), schemas, None)
            }
            ToolRiskSupport::NativeHook {
                schema_id,
                schemas,
                report,
            } => (Some(schema_id), schemas, report),
            ToolRiskSupport::Unsupported(_) => (None, &[] as &[ToolRiskSchemaEntry], None),
        };
        Self {
            session_label_prefix: spec.gateway.session_label_prefix,
            audit_session_prefix,
            headerless_skew_ms,
            private_headers_to_strip,
            tool_risk,
            tool_schema_id,
            tool_schemas,
            report_tool_schema,
            tool_catalog_style,
            native_proxy_observation,
            runtime_notice_policy,
            session_identity,
        }
    }

    pub const fn default_for(id: AgentId) -> Self {
        crate::agents::security_by_id(id)
    }

    /// Whether this Agent declares any outbound proxy tool schemas for request-time collection.
    pub fn has_proxy_tool_schemas(&self) -> bool {
        self.tool_schemas.iter().any(|entry| entry.field.is_some())
    }

    /// Look up the required parameter rule for a native tool name during proxy collection.
    pub fn find_tool_field(&self, tool_name: &str) -> Option<ToolFieldRule> {
        self.tool_schemas
            .iter()
            .find(|entry| entry.tool_name == tool_name)
            .and_then(|entry| entry.field)
    }

    /// Look up the semantic risk-analysis adapter kind for a trusted built-in tool name.
    pub fn find_tool_semantic(&self, tool_name: &str) -> Option<ToolSemanticKind> {
        self.tool_schemas
            .iter()
            .find(|entry| entry.tool_name == tool_name)
            .and_then(|entry| entry.semantic)
    }
}
