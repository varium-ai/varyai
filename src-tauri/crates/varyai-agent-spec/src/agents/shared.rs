//! Shared static fragments reused across sibling Agent editions.

use crate::{ToolFieldRule, ToolRiskSchemaEntry, ToolSemanticKind};

pub(super) const LOOPBACK_DEBUG_ARGS: &[&str] = &[
    "--remote-debugging-port=0",
    "--remote-debugging-address=127.0.0.1",
];

pub(super) const CLAUDE_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[
    ToolRiskSchemaEntry {
        tool_name: "Bash",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "PowerShell",
        field: Some(ToolFieldRule::Static("command")),
        semantic: Some(ToolSemanticKind::Shell("command")),
    },
    ToolRiskSchemaEntry {
        tool_name: "Read",
        field: Some(ToolFieldRule::Static("file_path")),
        semantic: Some(ToolSemanticKind::Read("file_path")),
    },
    ToolRiskSchemaEntry {
        tool_name: "Write",
        field: Some(ToolFieldRule::Static("file_path")),
        semantic: Some(ToolSemanticKind::Write("file_path")),
    },
    ToolRiskSchemaEntry {
        tool_name: "Edit",
        field: Some(ToolFieldRule::Static("file_path")),
        semantic: Some(ToolSemanticKind::Write("file_path")),
    },
    ToolRiskSchemaEntry {
        tool_name: "WebFetch",
        field: Some(ToolFieldRule::Static("url")),
        semantic: Some(ToolSemanticKind::Network("url")),
    },
];

pub(super) const BASH_COMMAND_SCHEMAS: &[ToolRiskSchemaEntry] = &[ToolRiskSchemaEntry {
    tool_name: "Bash",
    field: Some(ToolFieldRule::Static("command")),
    semantic: Some(ToolSemanticKind::Shell("command")),
}];

pub(super) const TRAE_HOOK_TOOL_SCHEMAS: &[ToolRiskSchemaEntry] = &[ToolRiskSchemaEntry {
    tool_name: "RunCommand",
    field: None,
    semantic: Some(ToolSemanticKind::Shell("command")),
}];
