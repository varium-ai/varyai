//! Shared protocol, namespace, and optimizer value types used across
//! `varyai-dlp-payload`, `varyai-protocol-bridge`, and `varyai`.

use bytes::Bytes;
use futures::Stream;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::pin::Pin;

pub type ByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, std::io::Error>> + Send>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    Anthropic,
    Chat,
    Responses,
    Gemini,
}

impl Protocol {
    pub fn from_format(format: &str) -> Option<Self> {
        match format {
            "anthropic" | "anthropic_messages" => Some(Self::Anthropic),
            "openai_chat" | "chat_completions" => Some(Self::Chat),
            "openai_responses" | "responses" => Some(Self::Responses),
            "gemini_native" => Some(Self::Gemini),
            _ => None,
        }
    }

    pub fn format(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::Chat => "openai_chat",
            Self::Responses => "openai_responses",
            Self::Gemini => "gemini_native",
        }
    }
}

/// Codex Responses -> Chat Completions reasoning capability descriptor.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct CodexChatReasoningConfig {
    #[serde(rename = "supportsThinking", skip_serializing_if = "Option::is_none")]
    pub supports_thinking: Option<bool>,
    /// Explicit compatibility for upstreams that require reasoning on tool history.
    #[serde(
        rename = "requiresToolReasoningPlaceholder",
        skip_serializing_if = "Option::is_none"
    )]
    pub requires_tool_reasoning_placeholder: Option<bool>,
    #[serde(rename = "supportsEffort", skip_serializing_if = "Option::is_none")]
    pub supports_effort: Option<bool>,
    #[serde(rename = "thinkingParam", skip_serializing_if = "Option::is_none")]
    pub thinking_param: Option<String>,
    #[serde(rename = "effortParam", skip_serializing_if = "Option::is_none")]
    pub effort_param: Option<String>,
    #[serde(rename = "effortValueMode", skip_serializing_if = "Option::is_none")]
    pub effort_value_mode: Option<String>,
    /// Declares upstream reasoning output. Only exact `thinking_tags` enables
    /// leading <thinking> compatibility; legacy <think> parsing stays unchanged.
    #[serde(rename = "outputFormat", skip_serializing_if = "Option::is_none")]
    pub output_format: Option<String>,
    /// Runtime-only field (not persisted): legal effort levels for the active model.
    #[serde(skip)]
    pub effort_levels: Option<Vec<String>>,
}

fn default_true() -> bool {
    true
}

/// Bedrock optimizer configuration (`optimizer_config`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptimizerConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub thinking_optimizer: bool,
    #[serde(default = "default_true")]
    pub cache_injection: bool,
}

impl Default for OptimizerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            thinking_optimizer: true,
            cache_injection: true,
        }
    }
}

/// Request-only flat name. Construction never allocates a full name or hex string.
#[derive(Clone, Copy)]
pub struct StackToolName {
    bytes: [u8; 64],
    len: usize,
}

impl StackToolName {
    pub fn new(namespace: &str, name: &str) -> Option<Self> {
        let length = namespace.len().checked_add(2)?.checked_add(name.len())?;
        let mut output = Self {
            bytes: [0; 64],
            len: 0,
        };
        let limit = if length <= 64 { 64 } else { 46 };
        for ch in namespace.chars().chain("__".chars()).chain(name.chars()) {
            let mut encoded = [0; 4];
            let text = ch.encode_utf8(&mut encoded);
            if output.len + text.len() > limit {
                break;
            }
            output.bytes[output.len..output.len + text.len()].copy_from_slice(text.as_bytes());
            output.len += text.len();
        }
        if length > 64 {
            let mut digest = Sha256::new();
            digest.update(namespace.as_bytes());
            digest.update(b"__");
            digest.update(name.as_bytes());
            let digest = digest.finalize();
            output.bytes[output.len..output.len + 2].copy_from_slice(b"__");
            output.len += 2;
            const HEX: &[u8; 16] = b"0123456789abcdef";
            for byte in &digest[..8] {
                output.bytes[output.len] = HEX[(byte >> 4) as usize];
                output.bytes[output.len + 1] = HEX[(byte & 15) as usize];
                output.len += 2;
            }
        }
        Some(output)
    }

    pub fn as_str(&self) -> &str {
        // Only complete UTF-8 characters and ASCII suffix bytes are written above.
        std::str::from_utf8(&self.bytes[..self.len]).unwrap_or_default()
    }
}

/// Reverse map entry: a flattened tool name resolves back to its original
/// namespace and bare child name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamespacedName {
    pub namespace: String,
    pub name: String,
}

/// Name lookup only: it conveys no DLP completion or token-restoration authority.
pub trait NamespaceLookup {
    fn lookup(&self, flat: &str) -> Option<(&str, &str)>;
    fn is_empty(&self) -> bool;
}

impl NamespaceLookup for HashMap<String, NamespacedName> {
    fn lookup(&self, flat: &str) -> Option<(&str, &str)> {
        self.get(flat)
            .map(|entry| (entry.namespace.as_str(), entry.name.as_str()))
    }

    fn is_empty(&self) -> bool {
        HashMap::is_empty(self)
    }
}
