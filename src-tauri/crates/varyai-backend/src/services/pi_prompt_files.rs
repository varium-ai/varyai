//! Shared DTO for Pi prompt templates.
//!
//! Full file management lives in `varyai_ops::services::pi_prompt_files`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PiPromptTemplate {
    pub slug: String,
    pub content: String,
    pub revision: String,
}
