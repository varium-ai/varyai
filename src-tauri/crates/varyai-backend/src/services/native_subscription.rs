//! Shared DTOs and runtime hook for device-local native subscription accounts.
//!
//! Full OAuth/device-login flows, account storage, quota probes, and model
//! discovery live in `varyai_native_subscription::services::native_subscription`.

use super::routing_upstreams::SubscriptionProvider;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};

const FAILED: &str = "nativeSubscription.failed";

#[derive(Clone)]
pub struct ClaudeRoutingQuota {
    pub tiers: Vec<super::subscription::QuotaTier>,
    pub short_only: bool,
}

/// Minimal resolved account view required by `subscription_provider::resolve`.
pub struct ResolvedAccount {
    pub access: String,
}

impl ResolvedAccount {
    pub fn token(&self) -> &str {
        &self.access
    }
}

pub trait NativeSubscriptionAccountService: Send + Sync {
    fn resolve<'a>(
        &'a self,
        provider: SubscriptionProvider,
        id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<ResolvedAccount, String>> + Send + 'a>>;

    fn claude_routing_quota<'a>(
        &'a self,
        account_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<ClaudeRoutingQuota, String>> + Send + 'a>>;
}

static ACCOUNT_SERVICE: OnceLock<Arc<dyn NativeSubscriptionAccountService>> = OnceLock::new();

/// Register the concrete native-subscription account service during startup.
pub fn register_account_service(service: Arc<dyn NativeSubscriptionAccountService>) {
    let _ = ACCOUNT_SERVICE.set(service);
}

pub async fn resolve(
    provider: SubscriptionProvider,
    id: &str,
) -> Result<ResolvedAccount, String> {
    let Some(service) = ACCOUNT_SERVICE.get() else {
        return Err(FAILED.into());
    };
    service.resolve(provider, id).await
}

pub async fn claude_routing_quota(account_id: &str) -> Result<ClaudeRoutingQuota, String> {
    let Some(service) = ACCOUNT_SERVICE.get() else {
        return Err(FAILED.into());
    };
    service.claude_routing_quota(account_id).await
}
