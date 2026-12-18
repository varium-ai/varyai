//! Shared quota panel DTOs and runtime hook facade.
//!
//! File persistence, Codex reset-credit network transport, and background
//! expiry/refresh loops live in `varyai_ops::services::quota_panel`.

use crate::proxy::providers::codex_oauth_auth::CodexOAuthManager;
use crate::services::subscription::SubscriptionQuota;
use serde::{Deserialize, Serialize};
use std::{
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::{Arc, OnceLock},
};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

const FAILED: &str = "quotaPanel.failed";

pub mod network {
    use serde::Serialize;

    #[derive(Serialize)]
    pub struct Outcome {
        pub code: String,
        pub windows: u32,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreditsMode {
    #[default]
    On,
    Off,
    First,
    Last,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Policy {
    pub week: bool,
    pub expiring: bool,
    pub credits: CreditsMode,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub at: i64,
    pub remaining: f64,
    pub resets_at: i64,
    pub span: i64,
}

impl Point {
    pub fn valid(&self, now: i64) -> bool {
        self.remaining.is_finite()
            && (0.0..=100.0).contains(&self.remaining)
            && (60..=366 * 86400).contains(&self.span)
            && self.at <= now + 60
            && self.at >= now - 366 * 86400
            && self.resets_at > self.at
            && self.resets_at <= self.at + self.span + 86400
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResetCard {
    pub id: String,
    pub until: Option<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Controls {
    pub identity: String,
    pub policy: Policy,
    pub resets: Vec<ResetCard>,
    pub pending: bool,
    pub pending_credit: Option<String>,
}

/// Runtime implementation of per-device quota panel storage and Codex reset actions.
pub trait QuotaPanelRuntime: Send + Sync {
    fn account_identity<'a>(&'a self, account: &'a str) -> BoxFuture<'a, Option<String>>;
    fn observe<'a>(
        &'a self,
        account: &'a str,
        expected: Option<&'a str>,
        quota: &'a SubscriptionQuota,
    ) -> BoxFuture<'a, Option<String>>;
    fn controls<'a>(&'a self, account: &'a str) -> BoxFuture<'a, Result<Controls, String>>;
    fn policy<'a>(
        &'a self,
        account: &'a str,
        identity: &'a str,
        policy: Policy,
    ) -> BoxFuture<'a, Result<Policy, String>>;
    fn history<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Vec<Point>, String>>;
    fn note<'a>(&'a self, key: &'a str, point: Point) -> BoxFuture<'a, Result<Vec<Point>, String>>;
    fn consume<'a>(
        &'a self,
        account: &'a str,
        identity: &'a str,
        credit: &'a str,
        automatic: bool,
        week: bool,
    ) -> BoxFuture<'a, Result<network::Outcome, String>>;
}

/// Factory and hot-path query hooks registered by `varyai-ops`.
pub trait QuotaPanelHooks: Send + Sync {
    fn create(&self, path: PathBuf, auth: Arc<CodexOAuthManager>) -> Arc<dyn QuotaPanelRuntime>;
    fn credits(&self, identity: &str, exhausted: bool) -> CreditsMode;
    fn week_enabled(&self, identity: &str) -> bool;
    fn observed_week_full(&self, identity: &str) -> bool;
    fn auto_week(&self, identity: String) -> BoxFuture<'static, bool>;
}

static HOOKS: OnceLock<&'static dyn QuotaPanelHooks> = OnceLock::new();

/// Register the concrete quota panel runtime hooks during app startup.
pub fn register_hooks(hooks: &'static dyn QuotaPanelHooks) {
    let _ = HOOKS.set(hooks);
}

struct NoopRuntime;

impl QuotaPanelRuntime for NoopRuntime {
    fn account_identity<'a>(&'a self, _account: &'a str) -> BoxFuture<'a, Option<String>> {
        Box::pin(async { None })
    }

    fn observe<'a>(
        &'a self,
        _account: &'a str,
        _expected: Option<&'a str>,
        _quota: &'a SubscriptionQuota,
    ) -> BoxFuture<'a, Option<String>> {
        Box::pin(async { None })
    }

    fn controls<'a>(&'a self, _account: &'a str) -> BoxFuture<'a, Result<Controls, String>> {
        Box::pin(async { Err(FAILED.into()) })
    }

    fn policy<'a>(
        &'a self,
        _account: &'a str,
        _identity: &'a str,
        _policy: Policy,
    ) -> BoxFuture<'a, Result<Policy, String>> {
        Box::pin(async { Err(FAILED.into()) })
    }

    fn history<'a>(&'a self, _key: &'a str) -> BoxFuture<'a, Result<Vec<Point>, String>> {
        Box::pin(async { Err(FAILED.into()) })
    }

    fn note<'a>(
        &'a self,
        _key: &'a str,
        _point: Point,
    ) -> BoxFuture<'a, Result<Vec<Point>, String>> {
        Box::pin(async { Err(FAILED.into()) })
    }

    fn consume<'a>(
        &'a self,
        _account: &'a str,
        _identity: &'a str,
        _credit: &'a str,
        _automatic: bool,
        _week: bool,
    ) -> BoxFuture<'a, Result<network::Outcome, String>> {
        Box::pin(async { Err(FAILED.into()) })
    }
}

pub struct Manager {
    runtime: Arc<dyn QuotaPanelRuntime>,
}

impl Manager {
    pub fn new(path: PathBuf, auth: Arc<CodexOAuthManager>) -> Arc<Self> {
        let runtime = HOOKS
            .get()
            .map(|hooks| hooks.create(path, auth))
            .unwrap_or_else(|| Arc::new(NoopRuntime));
        Arc::new(Self { runtime })
    }

    pub async fn account_identity(&self, account: &str) -> Option<String> {
        self.runtime.account_identity(account).await
    }

    pub async fn observe(
        self: &Arc<Self>,
        account: &str,
        expected: Option<&str>,
        quota: &SubscriptionQuota,
    ) -> Option<String> {
        self.runtime.observe(account, expected, quota).await
    }

    pub async fn controls(self: &Arc<Self>, account: &str) -> Result<Controls, String> {
        self.runtime.controls(account).await
    }

    pub async fn policy(
        self: &Arc<Self>,
        account: &str,
        identity: &str,
        policy: Policy,
    ) -> Result<Policy, String> {
        self.runtime.policy(account, identity, policy).await
    }

    pub async fn history(&self, key: &str) -> Result<Vec<Point>, String> {
        self.runtime.history(key).await
    }

    pub async fn note(&self, key: &str, point: Point) -> Result<Vec<Point>, String> {
        self.runtime.note(key, point).await
    }

    pub async fn consume(
        self: &Arc<Self>,
        account: &str,
        identity: &str,
        credit: &str,
        automatic: bool,
        week: bool,
    ) -> Result<network::Outcome, String> {
        self.runtime
            .consume(account, identity, credit, automatic, week)
            .await
    }
}

#[cfg(test)]
static TEST_WEEK_POLICIES: std::sync::LazyLock<
    std::sync::RwLock<std::collections::BTreeMap<String, bool>>,
> = std::sync::LazyLock::new(|| std::sync::RwLock::new(std::collections::BTreeMap::new()));

#[cfg(test)]
pub(crate) fn set_test_week_policy(identity: &str, enabled: bool) {
    if let Ok(mut guard) = TEST_WEEK_POLICIES.write() {
        guard.insert(identity.to_owned(), enabled);
    }
}

pub fn credits(identity: &str, exhausted: bool) -> CreditsMode {
    HOOKS
        .get()
        .map_or(CreditsMode::On, |hooks| hooks.credits(identity, exhausted))
}

pub fn week_enabled(identity: &str) -> bool {
    #[cfg(test)]
    if let Ok(guard) = TEST_WEEK_POLICIES.read() {
        if let Some(&enabled) = guard.get(identity) {
            return enabled;
        }
    }
    HOOKS
        .get()
        .is_some_and(|hooks| hooks.week_enabled(identity))
}

pub fn observed_week_full(identity: &str) -> bool {
    HOOKS
        .get()
        .is_some_and(|hooks| hooks.observed_week_full(identity))
}

pub async fn auto_week(identity: &str) -> bool {
    match HOOKS.get() {
        Some(hooks) => hooks.auto_week(identity.to_owned()).await,
        None => false,
    }
}
