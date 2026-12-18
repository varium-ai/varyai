//! Global routing-group configuration and deterministic planning.

pub mod catalog;
pub mod classifier;
pub mod client;
mod discovery;
pub mod execution;
pub mod membership;
pub mod menu;
pub mod model_context;
pub mod speed;

pub use discovery::{discover_groups, discover_stand_ins};
pub use varyai_intent_core::routing::{
    context, effort, folders, model_preferences, rules, types::*,
};

use crate::{app_config::AppType, provider::Provider, proxy::Protocol};

impl varyai_intent_core::routing::effort::SettingsProvider for Provider {
    fn settings_config(&self) -> &serde_json::Value {
        &self.settings_config
    }
}

impl varyai_intent_core::routing::context::SessionContextSource for crate::proxy::intent::Session {
    fn group_context_window(&self) -> Option<i64> {
        self.group.context_window
    }

    fn target_contexts(&self) -> Vec<(&context::Metadata, bool)> {
        self.menu_targets()
            .map(|target| (&target.effort.context, target.effort.typed_window))
            .collect()
    }
}

/// A configuration eligibility check, not an inference or capability probe.
pub fn eligible_provider(provider: &Provider, classifier: bool) -> bool {
    if let Some(binding) = crate::services::subscription_provider::binding(provider) {
        return !classifier
            || (binding.provider.is_workbuddy()
                && provider.settings_config["modelCatalog"]["models"]
                    .as_array()
                    .is_some_and(|models| !models.is_empty()));
    }
    if provider.category.as_deref() == Some("official")
        || provider.uses_managed_account_auth()
        || provider
            .meta
            .as_ref()
            .and_then(|m| m.auth_binding.as_ref())
            .is_some_and(|a| a.source == crate::provider::AuthBindingSource::ManagedAccount)
    {
        return false;
    }
    if static_protocol(provider).is_none() {
        return false;
    }
    let (endpoint, key) = provider.resolve_usage_credentials(&AppType::Codex);
    let Ok(url) = reqwest::Url::parse(&endpoint) else {
        return false;
    };
    !key.trim().is_empty()
        && !key.chars().any(char::is_control)
        && matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && !matches!(url.host_str(), Some("chatgpt.com" | "chat.openai.com"))
}

pub fn eligible_classifier_model(provider: &Provider, model: &str) -> bool {
    if provider
        .settings_config
        .get("routingSubscription")
        .is_none()
    {
        return eligible_provider(provider, true);
    }
    crate::services::subscription_provider::binding(provider)
        .is_some_and(|binding| binding.provider.is_workbuddy())
        && provider.settings_config["modelCatalog"]["models"]
            .as_array()
            .is_some_and(|models| {
                models
                    .iter()
                    .any(|row| row["model"].as_str() == Some(model))
            })
}

/// Pick an executable classifier from the same catalog the editor displays.
pub fn classifier_for_model(provider: &Provider, model: &str) -> Option<Provider> {
    use crate::services::{routing_upstreams, subscription_provider};
    if provider
        .settings_config
        .get("routingSubscription")
        .is_some()
    {
        if !eligible_classifier_model(provider, model) {
            return None;
        }
        return subscription_provider::for_model(provider, model).ok();
    }
    routing_upstreams::variants_for_model(provider, model)
        .into_iter()
        .find(|variant| eligible_provider(variant, true))
}

fn static_protocol(provider: &Provider) -> Option<Protocol> {
    let format = provider
        .meta
        .as_ref()
        .and_then(|m| m.api_format.as_deref())
        .or_else(|| {
            provider
                .settings_config
                .get("api_format")
                .and_then(|v| v.as_str())
        })
        .or_else(|| {
            provider
                .settings_config
                .get("apiFormat")
                .and_then(|v| v.as_str())
        })?;
    match format {
        "openai_chat" | "openai_responses" | "anthropic" | "gemini_native" => {
            Protocol::from_format(format)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
