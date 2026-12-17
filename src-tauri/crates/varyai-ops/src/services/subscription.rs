//! Subscription quota facade combining backend built-in tools with `varyai-ops`
//! subscription adapters (`grokbuild`).

pub use varyai_backend::services::subscription::*;

/// Dispatch subscription quota queries across built-in and `varyai-ops` tools.
pub async fn get_subscription_quota(tool: &str) -> Result<SubscriptionQuota, String> {
    match tool {
        "grokbuild" => super::subscription_grok::get_grok_subscription_quota().await,
        _ => varyai_backend::services::subscription::get_subscription_quota_builtin(tool).await,
    }
}
