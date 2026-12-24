//! Global group execution and explicit Codex projections, isolated from provider switching.
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod capacity_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod catalog_continuation_http_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod catalog_continuation_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod chat_usage_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod codex_replay_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod concurrency_tests;
pub(super) mod identity;
mod images;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod images_tests;
mod legacy_codex;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod legacy_codex_tests;
mod trae;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod trae_tests;
pub use codex_replay::{is_instruction_message, is_page_context as is_codex_page_context};
pub use compaction::is_anthropic_compaction;
pub use length::{empty_reasoning, visible_reasoning};
pub use varyai_intent_core::proxy::{
    chat_usage, checkpoint, codex_replay, compaction, continuation, length, replay_recovery,
};
pub mod native;
mod native_gateway;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod native_replay_tests;
mod official_bridge;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod parity_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod publication_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod replay_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod resume_tests;
pub mod scheduling;
mod scopes;
mod subscription_budget;
pub mod trace;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod trace_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod workbuddy_history_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod workbuddy_official_tests;
use super::usage::stream_failure::{LocalFailure, StreamFailure};
use super::{handler_context::RequestIngress, protocol_bridge::Protocol};
use crate::services::intent_routing::{classifier, RoutingGroup};
use axum::{
    body::Body,
    extract::{Request, State},
    response::{IntoResponse, Response},
};
use futures::StreamExt;
use http::{header, StatusCode};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
    time::{Duration, Instant},
};

pub type CatalogRefresher = Arc<
    dyn Fn() -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send>>
        + Send
        + Sync,
>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SideSessionRoute {
    Managed(String),
    Native,
    Unknown,
}

#[derive(Default)]
pub struct Runtime {
    pub codex_activity: Arc<super::client_activity::Activity>,
    pub traces: Arc<trace::Store>,
    pub connections: super::connections::Connections,
    sessions: RwLock<HashMap<String, TemporarySession>>,
    menu: RwLock<Option<PublishedMenu>>,
    // Recognize a temporarily unavailable client without retaining any destinations.
    pending_menu_token: RwLock<Option<String>>,
    global: RwLock<GlobalCatalog>,
    global_refresher: std::sync::OnceLock<CatalogRefresher>,
    menu_refresher: RwLock<Option<CatalogRefresher>>,
    reserved: RwLock<std::collections::HashSet<String>>,
    conversations: scopes::Conversations,
    session_models: RwLock<HashMap<(String, String), Option<String>>>,
    pub native: native::Native,
    ephemeral_checkpoints: std::sync::OnceLock<Result<Arc<checkpoint::Store>, &'static str>>,
    continuations: RwLock<Option<Arc<continuation::Store>>>,
    native_protocol_preferred: RwLock<std::collections::HashSet<(String, String, &'static str)>>,
    protocol_variant_demoted: RwLock<std::collections::HashSet<(String, String, &'static str)>>,
}
pub const TEMPORARY_SESSION_TTL: Duration = Duration::from_secs(3600);

#[derive(Default)]
enum GlobalCatalog {
    #[default]
    Empty,
    Unavailable,
    Published(PublishedMenu),
}

struct TemporarySession {
    snapshot: Arc<Session>,
    _catalog: Option<tempfile::TempPath>,
    expiry: tokio::task::AbortHandle,
}
impl Drop for TemporarySession {
    fn drop(&mut self) {
        self.expiry.abort();
    }
}
#[derive(Clone)]
pub struct MenuModel {
    pub alias: String,
    pub label: String,
    pub description: &'static str,
    pub order: usize,
}
/// Keep the resource version with the exact menu used to build a client catalog.
#[derive(Clone)]
pub struct PublishedMenu {
    pub menu: Arc<Menu>,
    pub generation: Option<u64>,
}
impl PublishedMenu {
    pub fn new(menu: Arc<Menu>, generation: u64) -> Self {
        Self {
            menu,
            generation: Some(generation),
        }
    }
    pub fn current(&self, generation: u64) -> bool {
        self.generation
            .is_none_or(|published| published == generation)
    }
}
impl std::ops::Deref for PublishedMenu {
    type Target = Menu;
    fn deref(&self) -> &Menu {
        &self.menu
    }
}
#[cfg(any(test, feature = "test-support"))]
impl From<Arc<Menu>> for PublishedMenu {
    fn from(menu: Arc<Menu>) -> Self {
        Self {
            menu,
            generation: None,
        }
    }
}
#[derive(Clone)]
pub struct Menu {
    pub token: String,
    pub models: HashMap<String, MenuModel>,
    pub default_model: Option<String>,
    pub omitted_entries: usize,
    pub context_settings: crate::services::intent_routing::context::Settings,
    pub groups: HashMap<String, Arc<Session>>,
}
impl Menu {
    pub fn resolve_group_entry(&self, alias: &str) -> Option<(String, Arc<Session>)> {
        if let Some(session) = self.groups.get(alias) {
            return Some((alias.to_owned(), session.clone()));
        }
        // Direct models are keyed under `vary-provider/{id}` in `groups` while `RoutingGroup::alias()`
        // returns `vary-auto/{id}` when `model_alias` is unset.
        if let Some(id) = alias.strip_prefix("vary-auto/") {
            let key = format!("vary-provider/{id}");
            if let Some(session) = self.groups.get(&key) {
                return Some((key, session.clone()));
            }
        }
        if let Some(id) = alias.strip_prefix("vary-provider/") {
            let key = format!("vary-auto/{id}");
            if let Some(session) = self.groups.get(&key) {
                return Some((key, session.clone()));
            }
        }
        None
    }
    pub fn resolve_group(&self, alias: &str) -> Option<Arc<Session>> {
        self.resolve_group_entry(alias).map(|(_, session)| session)
    }
    pub fn stand_in_direct(&self, alias: &str) -> Option<&str> {
        if !alias.starts_with("auto/") || self.models.values().any(|model| model.alias == alias) {
            return None;
        }
        let session = self.groups.get(alias)?;
        if session.targets.len() != 1 || !session.group.auto_generated {
            return None;
        }
        let target = session.targets.first()?;
        self.models.values().find_map(|model| {
            if !model.alias.starts_with("vary-provider/") {
                return None;
            }
            let direct = self.groups.get(&model.alias)?.targets.first()?;
            (target.provider_id == direct.provider_id && target.model == direct.model)
                .then_some(model.alias.as_str())
        })
    }
    pub fn listed_aliases(&self) -> impl Iterator<Item = &String> {
        // Legacy internally constructed menus did not carry display metadata.
        let mut aliases = self
            .groups
            .keys()
            .filter(|alias| {
                self.models.is_empty() || self.models.values().any(|model| &model.alias == *alias)
            })
            .collect::<Vec<_>>();
        aliases.sort_by_key(|alias| (self.order_of(alias), *alias));
        aliases.into_iter()
    }
    pub fn order_of(&self, alias: &str) -> usize {
        self.models
            .values()
            .find(|model| model.alias == alias)
            .map_or(usize::MAX, |model| model.order)
    }
    fn share_scheduling(&mut self, previous: &Self) {
        let mut carried: Vec<_> = previous
            .groups
            .values()
            .flat_map(|s| s.targets.iter().cloned())
            .collect();
        for session in self.groups.values_mut() {
            for target in &mut Arc::make_mut(session).targets {
                if let Some(old) = carried.iter().find(|old| old.same_destination(target)) {
                    old.scheduling.merge_quota(&target.scheduling);
                    target.scheduling = old.scheduling.clone();
                } else {
                    if let Some(old) = carried.iter().find(|old| old.same_account(target)) {
                        old.scheduling.merge_quota(&target.scheduling);
                        target.scheduling = Arc::new(old.scheduling.for_model());
                    }
                    carried.push(target.clone());
                }
            }
        }
    }
    pub fn preserve_from(&mut self, previous: &Self) {
        self.token = previous.token.clone();
        let mut carried: Vec<_> = previous
            .groups
            .values()
            .flat_map(|s| s.targets.iter().cloned())
            .collect();
        for (alias, session) in &mut self.groups {
            let next = Arc::make_mut(session);
            if let Some(old) = previous.groups.get(alias).filter(|old| {
                old.group
                    .members
                    .iter()
                    .map(|m| (&m.id, &m.provider_id, &m.model_id, &m.effort))
                    .eq(next
                        .group
                        .members
                        .iter()
                        .map(|m| (&m.id, &m.provider_id, &m.model_id, &m.effort)))
                    && old.targets.len() == next.targets.len()
                    && old
                        .targets
                        .iter()
                        .zip(&next.targets)
                        .all(|(a, b)| a.same_destination(b))
            }) {
                next.bindings = old.bindings.clone();
            }
            for target in &mut next.targets {
                if let Some(old) = carried.iter().find(|old| old.same_destination(target)) {
                    old.scheduling.merge_quota(&target.scheduling);
                    target.scheduling = old.scheduling.clone();
                } else {
                    if let Some(old) = carried.iter().find(|old| old.same_account(target)) {
                        old.scheduling.merge_quota(&target.scheduling);
                        target.scheduling = Arc::new(old.scheduling.for_model());
                    }
                    carried.push(target.clone());
                }
            }
        }
    }
}
#[derive(Clone)]
pub struct Target {
    pub provider_id: String,
    pub model: String,
    pub fixed_effort: Option<String>,
    pub upstream: Option<crate::provider::Provider>,
    pub effort: crate::services::intent_routing::effort::Capability,
    pub url: reqwest::Url,
    pub headers: http::HeaderMap,
    pub official: bool,
    pub credentials: Option<Arc<crate::services::intent_routing::catalog::ExecutionCredentials>>,
    pub scheduling: Arc<scheduling::Scheduling>,
}
impl Target {
    fn continuation_settings(provider: &crate::provider::Provider) -> std::borrow::Cow<'_, Value> {
        // Discovery changes model visibility/capabilities, not the account or
        // transport that owns existing calls. Keep every other setting exact.
        match provider.settings_config.as_object() {
            Some(settings) if settings.contains_key("modelCatalog") => {
                std::borrow::Cow::Owned(Value::Object(
                    settings
                        .iter()
                        .filter(|(key, _)| key.as_str() != "modelCatalog")
                        .map(|(key, value)| (key.clone(), value.clone()))
                        .collect(),
                ))
            }
            _ => std::borrow::Cow::Borrowed(&provider.settings_config),
        }
    }
    fn matches_member(&self, member: &crate::services::intent_routing::Member) -> bool {
        self.provider_id == member.provider_id
            && self.model == member.model_id
            && self.fixed_effort == member.effort
    }
    fn continuation_destination(&self) -> Option<String> {
        self.continuation_fingerprint(false)
    }
    fn legacy_continuation_destination(&self) -> Option<String> {
        self.continuation_fingerprint(true)
    }
    fn continuation_fingerprint(&self, include_catalog: bool) -> Option<String> {
        use sha2::{Digest, Sha256};
        let mut headers = self
            .headers
            .iter()
            .filter(|(name, _)| !self.official || name.as_str() != "authorization")
            .map(|(name, value)| (name.as_str(), value.as_bytes()))
            .collect::<Vec<_>>();
        headers.sort();
        let account = match &self.credentials {
            Some(credentials) => Some(credentials.continuation_identity()?),
            None if self.official => return None,
            None => None,
        };
        let provider = self.upstream.as_ref().map(|p| {
            let settings = if include_catalog {
                std::borrow::Cow::Borrowed(&p.settings_config)
            } else {
                Self::continuation_settings(p)
            };
            (settings, &p.meta)
        });
        let mut snapshot = serde_json::to_value((
            "continuation-destination-v1",
            &self.provider_id,
            &self.model,
            self.url.as_str(),
            self.official,
            account,
            provider,
            headers,
        ))
        .ok()?;
        // Keep pre-existing continuation identities for ordinary, unfixed seats.
        if let (Some(fixed), Some(fields)) = (&self.fixed_effort, snapshot.as_array_mut()) {
            fields.push(json!({"fixedEffort": fixed}));
        }
        snapshot.sort_all_objects();
        let bytes = serde_json::to_vec(&snapshot).ok()?;
        Some(format!("{:x}", Sha256::digest(bytes)))
    }
    pub fn same_destination(&self, other: &Self) -> bool {
        self.provider_id == other.provider_id
            && self.model == other.model
            && self.fixed_effort == other.fixed_effort
            && self.url == other.url
            && match (&self.upstream, &other.upstream) {
                (Some(a), Some(b)) => {
                    Self::continuation_settings(a) == Self::continuation_settings(b)
                        && match (serde_json::to_value(&a.meta), serde_json::to_value(&b.meta)) {
                            (Ok(a), Ok(b)) => a == b,
                            _ => false,
                        }
                }
                (None, None) => true,
                _ => false,
            }
            && self.same_account(other)
    }
    pub fn same_account(&self, other: &Self) -> bool {
        let subscription = |target: &Self| {
            target
                .upstream
                .as_ref()
                .and_then(crate::services::subscription_provider::binding)
        };
        match (subscription(self), subscription(other)) {
            (Some(a), Some(b)) if a.provider != b.provider || a.account_id != b.account_id => {
                return false
            }
            (Some(_), None) | (None, Some(_)) => return false,
            _ => {}
        }
        let same_url = if let (Some(a), Some(b)) = (&self.upstream, &other.upstream) {
            let gemini = |provider: &crate::provider::Provider| {
                provider
                    .meta
                    .as_ref()
                    .and_then(|meta| meta.api_format.as_deref())
                    .and_then(Protocol::from_format)
                    == Some(Protocol::Gemini)
            };
            let account_url = |url: &reqwest::Url| {
                let mut url = url.clone();
                if let Some((base, _)) = url.path().split_once("/models/") {
                    let path = base.to_owned();
                    url.set_path(&path);
                }
                url
            };
            if gemini(a) && gemini(b) {
                Self::continuation_settings(a) == Self::continuation_settings(b)
                    && account_url(&self.url) == account_url(&other.url)
            } else {
                self.url == other.url
            }
        } else {
            self.url == other.url
        };
        same_url
            && self.official == other.official
            && match (&self.credentials, &other.credentials) {
                (Some(a), Some(b)) => a.same_identity(b),
                (None, None) => self.headers == other.headers,
                _ => false,
            }
    }
}
#[derive(Clone)]
pub struct Session {
    pub group: RoutingGroup,
    pub targets: Vec<Target>,
    pub classifier: Option<crate::provider::Provider>,
    pub client: reqwest::Client,
    pub created: Instant,
    pub bindings: Arc<tokio::sync::Mutex<Bindings>>,
}
impl Session {
    pub fn resolve_client(&self) -> reqwest::Client {
        super::http_client::forwarding_client_or(&self.client)
    }

    pub fn default_reasoning_level(&self) -> Option<String> {
        let mut defaults = self
            .menu_targets()
            .map(|target| target.effort.default_level.as_deref());
        let level = defaults.next()??;
        defaults
            .all(|other| other == Some(level))
            .then(|| level.to_owned())
    }
    pub fn offered_levels(&self) -> Vec<String> {
        use crate::services::intent_routing::effort;
        if !self.group.levels.is_empty() {
            return effort::offered(&self.group, std::iter::empty());
        }
        let unfixed = self
            .menu_targets()
            .filter(|target| target.fixed_effort.is_none())
            .collect::<Vec<_>>();
        let shared = effort::shared(unfixed.iter().map(|target| &target.effort));
        if unfixed
            .iter()
            .any(|target| !target.effort.quiet && !target.effort.levels.is_empty())
        {
            return shared;
        }
        let fixed = self
            .menu_targets()
            .filter(|target| !target.effort.quiet && !target.effort.levels.is_empty())
            .filter_map(|target| target.fixed_effort.as_deref())
            .collect::<std::collections::HashSet<_>>();
        ["none", "minimal", "low", "medium", "high", "xhigh", "max"]
            .into_iter()
            .filter(|level| fixed.contains(level))
            .map(str::to_owned)
            .collect()
    }

    pub fn service_tiers(&self) -> Vec<crate::services::intent_routing::speed::Tier> {
        use crate::services::intent_routing::speed;
        let mut members = self
            .menu_targets()
            .map(|target| speed::for_model(target.effort.service_tiers.as_deref(), &target.model));
        let Some(mut common) = members.next() else {
            return Vec::new();
        };
        for tiers in members {
            common.retain(|tier| tiers.iter().any(|other| other.id == tier.id));
        }
        common
    }

    pub fn model_entry(&self, alias: &str) -> Value {
        let context = crate::services::intent_routing::context::Metadata::for_session(self);
        let mut model = json!({"id":alias,"object":"model","owned_by":"varyai","context_window":context.context_window});
        crate::services::intent_routing::effort::advertise(
            &mut model,
            &self.offered_levels(),
            self.default_reasoning_level().as_deref().unwrap_or(""),
        );
        crate::services::intent_routing::speed::advertise(&mut model, &self.service_tiers());
        model
    }
    fn target_indices(&self, member: &crate::services::intent_routing::Member) -> Vec<usize> {
        self.targets
            .iter()
            .enumerate()
            .filter_map(|(index, target)| target.matches_member(member).then_some(index))
            .collect()
    }
    pub fn menu_targets(&self) -> impl Iterator<Item = &Target> {
        self.targets.iter().filter(|target| {
            self.group
                .members
                .iter()
                .any(|member| target.matches_member(member) && self.group.includes_in_menu(member))
        })
    }
}
impl Runtime {
    fn checkpoint_store(&self) -> Result<Arc<checkpoint::Store>, &'static str> {
        if let Ok(store) = self.native.checkpoints() {
            return Ok(store);
        }
        self.ephemeral_checkpoints
            .get_or_init(|| checkpoint::Store::ephemeral().map(Arc::new))
            .clone()
    }

    pub async fn prepare_continuations(&self, path: std::path::PathBuf) {
        if self.continuations.read().is_ok_and(|store| store.is_some()) {
            return;
        }
        let key = path.with_extension("key");
        match continuation::Store::load(path, key).await {
            Ok(store) => {
                if let Ok(mut slot) = self.continuations.write() {
                    if slot.is_none() {
                        *slot = Some(store);
                    }
                }
            }
            Err(_) => log::warn!("[Routing] Continuation recovery unavailable"),
        }
    }
    pub async fn flush_continuations(&self) {
        let traces = self.traces.clone();
        let flushed = if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            matches!(
                runtime
                    .spawn_blocking(move || traces.flush_daily_counters())
                    .await,
                Ok(Ok(()))
            )
        } else {
            // Native profile switching can flush through a synchronous executor.
            traces.flush_daily_counters().is_ok()
        };
        if !flushed {
            log::warn!("[Routing] daily_counter_flush_unavailable");
        }
        let store = self
            .continuations
            .read()
            .ok()
            .and_then(|store| store.clone());
        if let Some(store) = store {
            if store.flush().await.is_err() {
                log::warn!("[Routing] Continuation persistence unavailable");
            }
        }
    }
    pub fn global_snapshot(&self) -> Result<Option<Arc<Menu>>, String> {
        self.global_publication()
            .map(|publication| publication.map(|published| published.menu))
    }
    pub fn global_publication(&self) -> Result<Option<PublishedMenu>, String> {
        let catalog = self.global.read().map_err(|_| "intentRouting.failed")?;
        Ok(match &*catalog {
            GlobalCatalog::Published(menu) => Some(menu.clone()),
            GlobalCatalog::Empty | GlobalCatalog::Unavailable => None,
        })
    }
    pub fn reserve_global_aliases(
        &self,
        aliases: impl IntoIterator<Item = String>,
    ) -> Result<(), String> {
        let mut reserved = self.reserved.write().map_err(|_| "intentRouting.failed")?;
        for alias in aliases {
            if !reserved.contains(&alias) && reserved.len() >= 16384 {
                return Err("intentRouting.limit".into());
            }
            reserved.insert(alias);
        }
        Ok(())
    }
    pub fn global_alias_reserved(&self, alias: &str) -> Result<bool, String> {
        if alias.starts_with("vary-auto/")
            || alias.starts_with("vary-provider/")
            || alias.starts_with("auto/")
        {
            return Ok(true);
        }
        self.reserved
            .read()
            .map(|set| set.contains(alias))
            .map_err(|_| "intentRouting.failed".into())
    }
    pub fn global_current(&self, generation: u64) -> bool {
        self.global.read().is_ok_and(|catalog| match &*catalog {
            GlobalCatalog::Empty => true,
            GlobalCatalog::Unavailable => false,
            GlobalCatalog::Published(menu) => menu.current(generation),
        })
    }
    pub fn record_session_model(&self, consumer: &str, named: Option<&str>, alias: &str) {
        self.record_session_route(consumer, named, Some(alias.to_owned()));
    }
    pub fn record_native_session(&self, consumer: &str, named: Option<&str>) {
        self.record_session_route(consumer, named, None);
    }
    fn record_session_route(&self, consumer: &str, named: Option<&str>, alias: Option<String>) {
        let Ok(mut map) = self.session_models.write() else {
            return;
        };
        if map.len() >= 2048 {
            map.clear();
        }
        if let Some(id) = named.filter(|id| !id.is_empty()) {
            map.insert((consumer.to_owned(), id.to_owned()), alias.clone());
        }
        map.insert((consumer.to_owned(), String::new()), alias);
    }
    pub fn side_session_route(&self, consumer: &str, named: Option<&str>) -> SideSessionRoute {
        self.session_route(consumer, named, true)
    }
    fn session_route(
        &self,
        consumer: &str,
        named: Option<&str>,
        allow_last: bool,
    ) -> SideSessionRoute {
        let Ok(map) = self.session_models.read() else {
            return SideSessionRoute::Unknown;
        };
        let entry = map
            .get(&(consumer.to_owned(), named.unwrap_or_default().to_owned()))
            .or_else(|| {
                if allow_last && named.is_some() {
                    map.get(&(consumer.to_owned(), String::new()))
                } else {
                    None
                }
            });
        match entry {
            Some(Some(alias)) => SideSessionRoute::Managed(alias.clone()),
            Some(None) => SideSessionRoute::Native,
            None => SideSessionRoute::Unknown,
        }
    }
    pub fn side_session_alias(&self, consumer: &str, named: Option<&str>) -> Option<String> {
        match self.side_session_route(consumer, named) {
            SideSessionRoute::Managed(alias) => Some(alias),
            SideSessionRoute::Native | SideSessionRoute::Unknown => None,
        }
    }
    pub fn set_global_refresher(&self, refresher: CatalogRefresher) {
        let _ = self.global_refresher.set(refresher);
    }
    pub fn set_menu_refresher(&self, refresher: Option<CatalogRefresher>) {
        if let Ok(mut slot) = self.menu_refresher.write() {
            *slot = refresher;
        }
    }
    pub fn trigger_menu_refresh(&self) {
        let refresher = self
            .menu_refresher
            .read()
            .ok()
            .and_then(|slot| slot.clone());
        let Some(refresher) = refresher else {
            return;
        };
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                if let Err(err) = refresher().await {
                    log::warn!("[Routing] Codex menu refresh failed: {err}");
                }
            });
        }
    }
    pub fn maybe_probe_codex_recovery(self: &Arc<Self>) {
        if !self
            .native
            .should_probe_codex_recovery(std::time::Duration::from_secs(60))
        {
            return;
        }
        let runtime = Arc::clone(self);
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let client = super::http_client::get();
                if runtime
                    .native
                    .probe_codex_recovery_with_url(
                        "https://chatgpt.com/backend-api/wham/usage",
                        &client,
                    )
                    .await
                    == Some(true)
                {
                    runtime.trigger_menu_refresh();
                }
            });
        }
    }
    pub fn temporary_session(&self, token: &str) -> Option<Arc<Session>> {
        self.sessions
            .read()
            .ok()
            .and_then(|sessions| sessions.get(token).map(|entry| entry.snapshot.clone()))
            .filter(|session| session.created.elapsed() < TEMPORARY_SESSION_TTL)
    }
    pub async fn ensure_global_current(&self, db: &crate::database::Database) -> bool {
        if self.global_current(db.routing_generation()) {
            return true;
        }
        let Some(refresher) = self.global_refresher.get().cloned() else {
            return false;
        };
        if let Err(err) = refresher().await {
            log::warn!("[Routing] On-demand global catalog refresh failed: {err}");
        }
        self.global_current(db.routing_generation())
    }
    pub async fn ensure_menu_current(&self, db: &crate::database::Database) -> bool {
        let generation = db.routing_generation();
        let stale = self
            .menu
            .read()
            .ok()
            .and_then(|slot| slot.as_ref().map(|m| !m.current(generation)))
            .unwrap_or(false)
            || self.native.is_stale(generation);
        if !stale {
            return true;
        }
        let refresher = self
            .menu_refresher
            .read()
            .ok()
            .and_then(|slot| slot.clone());
        let Some(refresher) = refresher else {
            return false;
        };
        if let Err(err) = refresher().await {
            log::warn!("[Routing] On-demand menu catalog refresh failed: {err}");
        }
        let menu_current = self
            .menu
            .read()
            .ok()
            .and_then(|slot| slot.as_ref().map(|m| m.current(generation)))
            .unwrap_or(true);
        menu_current && !self.native.is_stale(generation)
    }
    pub fn set_global(&self, mut menu: Menu, generation: u64) -> Result<(), String> {
        self.reserve_global_aliases(menu.groups.keys().cloned())?;
        let mut slot = self.global.write().map_err(|_| "intentRouting.failed")?;
        let generation_changed = if let GlobalCatalog::Published(previous) = &*slot {
            menu.preserve_from(previous);
            !previous.current(generation)
        } else {
            true
        };
        if let Some(local) = self.menu_snapshot()? {
            menu.share_scheduling(&local);
        }
        *slot = GlobalCatalog::Published(PublishedMenu::new(Arc::new(menu), generation));
        drop(slot);
        if generation_changed {
            if let Ok(mut demoted) = self.protocol_variant_demoted.write() {
                demoted.clear();
            }
        }
        Ok(())
    }
    pub fn clear_global(&self) {
        self.reset_global(GlobalCatalog::Empty);
    }
    pub fn invalidate_global(&self) {
        self.reset_global(GlobalCatalog::Unavailable);
    }
    fn reset_global(&self, catalog: GlobalCatalog) {
        if let Ok(mut slot) = self.global.write() {
            *slot = catalog;
        }
        if let Ok(mut demoted) = self.protocol_variant_demoted.write() {
            demoted.clear();
        }
    }
    pub fn menu_snapshot(&self) -> Result<Option<Arc<Menu>>, String> {
        self.menu_publication()
            .map(|menu| menu.map(|published| published.menu))
    }
    pub fn menu_publication(&self) -> Result<Option<PublishedMenu>, String> {
        self.menu
            .read()
            .map(|menu| menu.clone())
            .map_err(|_| "intentRouting.failed".into())
    }
    #[cfg(test)]
    pub fn menu_images(&self, token: &str) -> Result<HashMap<String, bool>, String> {
        let menu = self.menu.read().map_err(|_| "intentRouting.failed")?;
        Ok(menu
            .as_ref()
            .filter(|m| m.token == token)
            .map(|menu| {
                menu.groups
                    .values()
                    .map(|session| {
                        (
                            session.group.id.clone(),
                            session
                                .menu_targets()
                                .any(|t| t.effort.images != Some(false)),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    #[cfg(test)]
    pub fn menu_efforts(&self, token: &str) -> Result<HashMap<String, Vec<String>>, String> {
        let menu = self.menu.read().map_err(|_| "intentRouting.failed")?;
        Ok(menu
            .as_ref()
            .filter(|m| m.token == token)
            .map(|menu| {
                menu.groups
                    .values()
                    .map(|session| (session.group.id.clone(), session.offered_levels()))
                    .collect()
            })
            .unwrap_or_default())
    }

    pub fn menu_active(&self) -> bool {
        self.menu.read().map(|v| v.is_some()).unwrap_or(false)
    }
    pub fn menu_refresh_pending(&self) -> bool {
        self.pending_menu_token
            .read()
            .is_ok_and(|key| key.is_some())
    }
    pub fn pending_menu_matches(&self, token: &str) -> bool {
        self.pending_menu_token
            .read()
            .is_ok_and(|key| key.as_deref() == Some(token))
    }
    pub fn suspend_menu(&self) {
        self.native.reset_status();
        self.native.clear_menu();
        if let Ok(mut slot) = self.menu.write() {
            if let Some(previous) = slot.take() {
                if let Ok(mut pending) = self.pending_menu_token.write() {
                    *pending = Some(previous.token.clone());
                }
            }
        }
    }
    fn forget_pending_menu(&self) {
        if let Ok(mut pending) = self.pending_menu_token.write() {
            *pending = None;
        }
    }
    pub fn clear_menu(&self) {
        self.forget_pending_menu();
        self.native.reset_status();
        self.native.clear_menu();
        if let Ok(mut v) = self.menu.write() {
            *v = None;
        }
    }
    pub fn set_menu(
        &self,
        menu: impl Into<PublishedMenu>,
    ) -> Result<Option<PublishedMenu>, String> {
        let mut published = menu.into();
        let global = self.global_snapshot()?;
        if let Some(global) = global {
            Arc::make_mut(&mut published.menu).share_scheduling(&global);
        }
        let mut slot = self.menu.write().map_err(|_| "intentRouting.failed")?;
        self.forget_pending_menu();
        Ok(slot.replace(published))
    }
    pub fn restore_menu(&self, menu: Option<PublishedMenu>) {
        if let Ok(mut slot) = self.menu.write() {
            *slot = menu;
        }
    }

    pub fn install(
        self: &Arc<Self>,
        session: Session,
        catalog: Option<tempfile::TempPath>,
    ) -> Result<String, String> {
        let mut sessions = self.sessions.write().map_err(|_| "intentRouting.failed")?;
        sessions.retain(|_, s| s.snapshot.created.elapsed() < TEMPORARY_SESSION_TTL);
        if sessions.len() >= 16 {
            return Err("intentRouting.limit".into());
        }
        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let deadline = session.created + TEMPORARY_SESSION_TTL;
        // The timer must not keep the runtime or its temporary files alive at shutdown.
        let runtime = Arc::downgrade(self);
        let expiring_token = token.clone();
        let expiry = tokio::spawn(async move {
            tokio::time::sleep_until(deadline.into()).await;
            if let Some(runtime) = runtime.upgrade() {
                runtime.revoke(&expiring_token);
            }
        });
        sessions.insert(
            token.clone(),
            TemporarySession {
                snapshot: Arc::new(session),
                _catalog: catalog,
                expiry: expiry.abort_handle(),
            },
        );
        Ok(token)
    }
    pub fn revoke(&self, token: &str) {
        if let Ok(mut sessions) = self.sessions.write() {
            sessions.remove(token);
        }
    }
}
#[derive(Default)]
pub struct Bindings {
    responses: HashMap<String, usize>,
    calls: HashMap<String, usize>,
    sessions: HashMap<String, usize>,
    opaque: HashMap<String, usize>,
    items: HashMap<String, usize>,
    pool: scheduling::Pool,
    durable: Option<scopes::Durable>,
    completed_sessions: std::collections::HashSet<String>,
    held_rules: Vec<String>,
    held_classification: Option<(&'static str, Option<&'static str>)>,
    last_input_tokens: u64,
}
fn remember(map: &mut HashMap<String, usize>, kind: &str, key: &str, target: usize) -> bool {
    let key = continuation::hash(kind, key);
    match map.entry(key) {
        std::collections::hash_map::Entry::Vacant(entry) => {
            entry.insert(target);
            true
        }
        std::collections::hash_map::Entry::Occupied(mut entry)
            if *entry.get() != target && *entry.get() != usize::MAX =>
        {
            entry.insert(usize::MAX);
            true
        }
        _ => false,
    }
}
impl Bindings {
    fn continuation_projection<'a>(
        &self,
        consumer: &str,
        body: &'a Value,
    ) -> std::borrow::Cow<'a, Value> {
        if matches!(consumer, "agent:trae" | "agent:trae-intl") {
            std::borrow::Cow::Owned(trae::projection(body, |id| {
                self.calls.contains_key(&continuation::hash("call", id))
            }))
        } else {
            std::borrow::Cow::Borrowed(body)
        }
    }
    fn persist(&self) {
        if let Some(durable) = &self.durable {
            durable.persist(self);
        }
    }
    fn session_snapshot(&self, key: &str) -> Option<(usize, bool)> {
        let hashed = continuation::hash("session", key);
        self.sessions
            .get(&hashed)
            .copied()
            .map(|target| (target, self.completed_sessions.contains(&hashed)))
    }
    fn rollback_session(&mut self, key: &str, attempted: usize, previous: Option<(usize, bool)>) {
        let hashed = continuation::hash("session", key);
        if self.sessions.get(&hashed) != Some(&attempted)
            || self.completed_sessions.contains(&hashed)
        {
            return;
        }
        match previous {
            Some((target, completed)) => {
                self.sessions.insert(hashed.clone(), target);
                if completed {
                    self.completed_sessions.insert(hashed);
                } else {
                    self.completed_sessions.remove(&hashed);
                }
            }
            None => {
                self.sessions.remove(&hashed);
                self.completed_sessions.remove(&hashed);
            }
        }
        self.persist();
    }
    fn bind_session(&mut self, key: &str, target: usize) {
        // A received retryable failure may advance an unbound request's plan.
        self.sessions
            .insert(continuation::hash("session", key), target);
        self.completed_sessions
            .remove(&continuation::hash("session", key));
        self.persist();
    }
    fn complete_session(&mut self, key: &str) {
        self.completed_sessions
            .insert(continuation::hash("session", key));
        self.persist();
    }
    fn session(&self, key: &str) -> Option<usize> {
        self.sessions
            .get(&continuation::hash("session", key))
            .copied()
    }
    fn knows_tool_calls(&self, body: &Value) -> bool {
        body["input"].as_array().is_some_and(|items| {
            items
                .iter()
                .filter(|item| {
                    matches!(
                        item["type"].as_str(),
                        Some("function_call" | "custom_tool_call")
                    )
                })
                .all(|item| {
                    item["call_id"].as_str().is_some_and(|id| {
                        let key = continuation::hash("call", id);
                        match self.calls.get(&key) {
                            Some(owner) => *owner != usize::MAX,
                            None => self
                                .calls
                                .contains_key(&continuation::archived_call_key(&key)),
                        }
                    })
                })
        })
    }
    fn has_archived_call_in_open_turn(&self, body: &Value) -> bool {
        body["input"].as_array().is_some_and(|items| {
            items
                .iter()
                .rev()
                .take_while(|item| item["type"] != "message" || item["role"] != "assistant")
                .any(|item| {
                    item["call_id"].as_str().is_some_and(|id| {
                        let key = continuation::hash("call", id);
                        self.calls
                            .contains_key(&continuation::archived_call_key(&key))
                    })
                })
        })
    }
    fn remember_call(&mut self, id: &str, target: usize) -> bool {
        let key = continuation::hash("call", id);
        let target = if self
            .calls
            .contains_key(&continuation::archived_call_key(&key))
        {
            usize::MAX
        } else {
            target
        };
        remember(&mut self.calls, "call", id, target)
    }
    /// Responses replay follows observed affinity. Unknown vendor state is
    /// forwarded intact for the vendor to validate, as in Magpie.
    fn resolve_replay(&self, body: &Value, session: Option<&str>) -> Result<Option<usize>, ()> {
        self.resolve_replay_from(body, session, 0)
    }

    fn resolve_replay_from(
        &self,
        body: &Value,
        session: Option<&str>,
        current_turn_start: usize,
    ) -> Result<Option<usize>, ()> {
        let mut selected = None;
        let mut merge = |candidate: Option<usize>| -> Result<(), ()> {
            if let Some(candidate) = candidate {
                if candidate == usize::MAX || selected.is_some_and(|owner| owner != candidate) {
                    return Err(());
                }
                selected = Some(candidate);
            }
            Ok(())
        };
        merge(session.and_then(|name| self.session(name)))?;
        if let Some(id) = body["previous_response_id"].as_str() {
            merge(
                self.responses
                    .get(&continuation::hash("response", id))
                    .copied(),
            )?;
        }
        if let Some(items) = body["input"].as_array() {
            for item in items.iter().skip(current_turn_start) {
                if length::visible_reasoning(item) {
                    continue;
                }
                if let Some(id) = item["call_id"].as_str() {
                    merge(self.calls.get(&continuation::hash("call", id)).copied())?;
                }
                if let Some(id) = item["id"].as_str() {
                    let owner = self.items.get(&continuation::hash("item", id)).copied();
                    // Old bridge IDs used only an output index. An ambiguous ID
                    // on fully inline text is not a server-side reference.
                    if owner != Some(usize::MAX)
                        || !codex_replay::legacy_inline_assistant_id(item, id)
                    {
                        merge(owner)?;
                    }
                }
                if let Some(seal) = item["encrypted_content"].as_str() {
                    merge(
                        self.opaque
                            .get(&continuation::hash("opaque", seal))
                            .copied(),
                    )?;
                }
            }
        }
        Ok(selected)
    }

    fn resolve(&self, body: &Value, session: Option<&str>) -> Result<Option<usize>, ()> {
        self.resolve_from(body, session, 0)
    }

    fn resolve_from(
        &self,
        body: &Value,
        session: Option<&str>,
        current_turn_start: usize,
    ) -> Result<Option<usize>, ()> {
        let mut selected = session.and_then(|s| self.session(s));
        if selected == Some(usize::MAX) {
            return Err(());
        }
        let mut merge = |candidate: Option<usize>| -> Result<(), ()> {
            let candidate = candidate.filter(|v| *v != usize::MAX).ok_or(())?;
            if selected.is_some_and(|s| s != candidate) {
                return Err(());
            }
            selected = Some(candidate);
            Ok(())
        };
        if let Some(previous) = body.get("previous_response_id").filter(|v| !v.is_null()) {
            merge(
                self.responses
                    .get(&continuation::hash(
                        "response",
                        previous.as_str().ok_or(())?,
                    ))
                    .copied(),
            )?;
        }
        if let Some(items) = body.get("input").and_then(Value::as_array) {
            for item in items.iter().skip(current_turn_start) {
                if length::visible_reasoning(item) {
                    continue;
                }
                if matches!(
                    item["type"].as_str(),
                    Some("function_call_output" | "function_call")
                ) && !super::providers::codex_chat_common::is_unsolicited_page_context(item)
                {
                    merge(
                        self.calls
                            .get(&continuation::hash(
                                "call",
                                item["call_id"].as_str().ok_or(())?,
                            ))
                            .copied(),
                    )?;
                }
                if let Some(ciphertext) = item.get("encrypted_content").and_then(Value::as_str) {
                    let key = continuation::hash("opaque", ciphertext);
                    if let Some(index) = self.opaque.get(&key) {
                        merge(Some(*index))?;
                    }
                }
                if matches!(
                    item["type"].as_str(),
                    Some("item_reference" | "reasoning" | "compaction" | "compaction_summary")
                ) && item.get("encrypted_content").is_none()
                {
                    merge(
                        self.items
                            .get(&continuation::hash("item", item["id"].as_str().ok_or(())?))
                            .copied(),
                    )?;
                }
            }
            if items.iter().skip(current_turn_start).any(|v| {
                !length::visible_reasoning(v)
                    && (v.get("encrypted_content").is_some()
                        || !matches!(
                            v.get("type").and_then(Value::as_str),
                            None | Some("message" | "function_call_output")
                        ))
            }) && selected.is_none()
            {
                return Err(());
            }
        }
        Ok(selected)
    }
    #[cfg(test)]
    fn known_opaque(&self, body: &Value) -> bool {
        body.get("input")
            .and_then(Value::as_array)
            .is_none_or(|items| {
                items.iter().all(|item| {
                    if length::visible_reasoning(item) {
                        return true;
                    }
                    if let Some(ciphertext) = item.get("encrypted_content").and_then(Value::as_str)
                    {
                        let key = continuation::hash("opaque", ciphertext);
                        return self
                            .opaque
                            .get(&key)
                            .is_some_and(|index| *index != usize::MAX);
                    }
                    if matches!(
                        item["type"].as_str(),
                        Some("reasoning" | "compaction" | "compaction_summary" | "item_reference")
                    ) {
                        return item["id"]
                            .as_str()
                            .and_then(|id| self.items.get(&continuation::hash("item", id)))
                            .is_some_and(|index| *index != usize::MAX);
                    }
                    true
                })
            })
    }
    fn full(&self) -> bool {
        self.responses.len()
            + self.calls.len()
            + self.sessions.len()
            + self.opaque.len()
            + self.items.len()
            >= 4096
    }
    fn observe(&mut self, value: &Value, target: usize) {
        if self.full() {
            return;
        }
        let mut changed = false;
        let response = value.get("response").unwrap_or(value);
        if let Some(id) = response
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| id.len() <= 256)
        {
            changed |= remember(&mut self.responses, "response", id, target);
        }
        let native_calls = response
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|item| item["type"] == "tool_use")
            .filter_map(|item| item["id"].as_str())
            .chain(
                value
                    .get("content_block")
                    .filter(|item| item["type"] == "tool_use")
                    .and_then(|item| item["id"].as_str()),
            );
        for id in native_calls.filter(|id| id.len() <= 256) {
            if self.full() {
                break;
            }
            changed |= self.remember_call(id, target);
        }
        let anthropic_seals = response
            .get("content")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .chain(value.get("content_block"))
            .filter_map(|block| match block["type"].as_str() {
                Some("thinking") => block["signature"].as_str(),
                Some("redacted_thinking") => block["data"].as_str(),
                _ => None,
            })
            .chain(
                value
                    .get("delta")
                    .filter(|delta| delta["type"] == "signature_delta")
                    .and_then(|delta| delta["signature"].as_str()),
            );
        for seal in anthropic_seals.filter(|seal| !seal.is_empty() && seal.len() <= 256 * 1024) {
            if self.full() {
                break;
            }
            changed |= remember(&mut self.opaque, "opaque", seal, target);
        }
        if let Some(choices) = response.get("choices").and_then(Value::as_array) {
            for call in choices
                .iter()
                .flat_map(|choice| choice.get("message").or_else(|| choice.get("delta")))
                .flat_map(|message| message.get("tool_calls").and_then(Value::as_array))
                .flatten()
            {
                if self.full() {
                    break;
                }
                if let Some(id) = call["id"].as_str().filter(|id| id.len() <= 256) {
                    changed |= self.remember_call(id, target);
                }
            }
        }
        let items = response
            .get("output")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .chain(value.get("item"));
        for id in response["candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|candidate| candidate["content"]["parts"].as_array())
            .flatten()
            .filter_map(|part| part["functionCall"]["id"].as_str())
            .filter(|id| !id.is_empty() && id.len() <= 256)
        {
            if self.full() {
                break;
            }
            changed |= self.remember_call(id, target);
        }
        for item in items {
            if self.full() {
                break;
            }
            if let Some(id) = item["id"].as_str().filter(|id| id.len() <= 256) {
                changed |= remember(&mut self.items, "item", id, target);
            }
            if let Some(ciphertext) = item["encrypted_content"]
                .as_str()
                .filter(|text| text.len() <= 256 * 1024)
            {
                changed |= remember(&mut self.opaque, "opaque", ciphertext, target);
            }
            if matches!(
                item["type"].as_str(),
                Some("function_call" | "custom_tool_call")
            ) {
                if let Some(id) = item["call_id"].as_str().filter(|id| id.len() <= 256) {
                    changed |= self.remember_call(id, target);
                }
            }
        }
        if changed {
            self.persist();
        }
    }
}
#[derive(Default)]
struct Observer {
    trae: bool,
    trae_calls: trae::Calls,
    scheduling: Option<Arc<scheduling::Scheduling>>,
    started: Option<Instant>,
    first_content: Option<Instant>,
    first_text: Option<Instant>,
    last_observed: Option<Instant>,
    flow: Vec<(Instant, u64)>,
    flow_bytes: u64,
    flow_overflow: bool,
    tokens: u64,
    output_tokens: u32,
    reasoning_tokens: u32,
    buffer: String,
    remainder: Vec<u8>,
    oversized: bool,
    completed: bool,
    trace_terminal: bool,
    failed: bool,
    failure: Option<StreamFailure>,
    local_failure: Option<LocalFailure>,
    pending_tools: bool,
    response_id: Option<String>,
}
impl Observer {
    fn stream_failure(&self) -> Option<StreamFailure> {
        self.local_failure
            .as_ref()
            .and_then(|signal| signal.get().copied())
            .or(self.failure)
    }

    fn push(&mut self, bytes: &[u8], bindings: &mut Bindings, target: usize) {
        if self.oversized {
            return;
        }
        if self.buffer.len() + bytes.len() > 2 * 1024 * 1024 {
            self.oversized = true;
            self.buffer.clear();
            return;
        }
        super::sse::append_utf8_safe(&mut self.buffer, &mut self.remainder, bytes);
        while let Some(block) = super::sse::take_sse_block(&mut self.buffer) {
            self.failed |= block.lines().any(|line| {
                super::sse::strip_sse_field(line, "event").is_some_and(|event| {
                    matches!(event, "error" | "response.failed" | "response.incomplete")
                })
            });
            let data = block
                .lines()
                .filter_map(|l| super::sse::strip_sse_field(l, "data"))
                .collect::<Vec<_>>()
                .join("\n");
            if data == "[DONE]" {
                self.completed = true;
            }
            if let Ok(value) = serde_json::from_str::<Value>(&data) {
                self.observe_at(&value, bindings, target, Instant::now());
            }
        }
    }
    fn finish(&mut self, bindings: &mut Bindings, target: usize) {
        if let Ok(value) = serde_json::from_str::<Value>(&self.buffer) {
            self.completed = value.get("error").is_none_or(Value::is_null);
            self.observe_at(&value, bindings, target, Instant::now());
        }
    }
    fn observe_at(&mut self, value: &Value, bindings: &mut Bindings, target: usize, now: Instant) {
        self.last_observed = Some(now);
        if let Some(scheduling) = &self.scheduling {
            scheduling.observe_event(value, chrono::Utc::now().timestamp());
        }
        bindings.observe(value, target);
        if self.response_id.is_none() {
            if let Some(id) = value
                .pointer("/response/id")
                .or_else(|| value.pointer("/message/id"))
                .or_else(|| value.get("id"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty() && id.len() <= 256 && !id.chars().any(char::is_control))
            {
                self.response_id = Some(id.to_owned());
            }
        }
        if self.trae {
            self.trae_calls.observe(value, bindings, target);
        }
        let kind = value["type"].as_str().unwrap_or("");
        self.pending_tools |= value.get("response").unwrap_or(value)["output"]
            .as_array()
            .is_some_and(|items| {
                items.iter().any(|item| {
                    matches!(
                        item["type"].as_str(),
                        Some("function_call" | "custom_tool_call")
                    )
                })
            })
            || matches!(
                value["item"]["type"].as_str(),
                Some("function_call" | "custom_tool_call")
            )
            || value["content_block"]["type"] == "tool_use"
            || value["content"]
                .as_array()
                .is_some_and(|items| items.iter().any(|item| item["type"] == "tool_use"))
            || value["choices"].as_array().is_some_and(|choices| {
                choices.iter().any(|choice| {
                    ["message", "delta"].iter().any(|key| {
                        choice[*key]["tool_calls"]
                            .as_array()
                            .is_some_and(|calls| !calls.is_empty())
                    })
                })
            });
        self.pending_tools |= value["candidates"].as_array().is_some_and(|candidates| {
            candidates.iter().any(|candidate| {
                candidate["content"]["parts"]
                    .as_array()
                    .is_some_and(|parts| parts.iter().any(|part| part["functionCall"].is_object()))
            })
        });
        self.completed |= matches!(kind, "response.completed" | "message_stop");
        for reason in value["choices"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|choice| choice["finish_reason"].as_str())
        {
            self.trace_terminal |= !reason.is_empty();
            self.completed |= matches!(reason, "stop" | "length");
            self.pending_tools |= matches!(reason, "tool_calls" | "function_call");
            self.failed |= reason == "error";
        }
        for reason in value["candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|candidate| candidate["finishReason"].as_str())
        {
            self.trace_terminal |= !reason.is_empty();
            self.completed |= matches!(reason, "STOP" | "MAX_TOKENS");
            self.failed |= matches!(reason, "MALFORMED_FUNCTION_CALL" | "UNEXPECTED_TOOL_CALL");
        }
        let failed_event = value.get("error").is_some_and(|error| !error.is_null())
            || matches!(value["status"].as_str(), Some("failed" | "incomplete"))
            || matches!(kind, "error" | "response.failed" | "response.incomplete")
            || matches!(
                value["response"]["status"].as_str(),
                Some("failed" | "incomplete")
            );
        if failed_event {
            self.failed = true;
            self.failure
                .get_or_insert_with(|| StreamFailure::upstream(value));
        }
        if self.started.is_some() {
            let nonempty = |value: &Value| value.as_str().is_some_and(|s| !s.is_empty());
            let mut text_bytes = 0u64;
            let mut content = false;
            if nonempty(&value["delta"]) {
                if matches!(
                    kind,
                    "response.output_text.delta" | "response.function_call_arguments.delta"
                ) {
                    text_bytes += value["delta"].as_str().map_or(0, str::len) as u64;
                }
                content |= matches!(
                    kind,
                    "response.output_text.delta"
                        | "response.function_call_arguments.delta"
                        | "response.reasoning_text.delta"
                        | "response.reasoning_summary_text.delta"
                );
            }
            if kind == "content_block_delta" {
                text_bytes += value["delta"]["text"].as_str().map_or(0, str::len) as u64;
                content |= ["text", "thinking", "partial_json"]
                    .iter()
                    .any(|key| nonempty(&value["delta"][*key]));
            }
            content |=
                kind == "content_block_start" && value["content_block"]["type"] == "tool_use";
            content |=
                kind == "response.output_item.added" && value["item"]["type"] == "function_call";
            if let Some(choices) = value["choices"].as_array() {
                for choice in choices {
                    let delta = &choice["delta"];
                    text_bytes += delta["content"].as_str().map_or(0, str::len) as u64;
                    content |= nonempty(&delta["content"])
                        || nonempty(&delta["reasoning_content"])
                        || delta["tool_calls"]
                            .as_array()
                            .is_some_and(|calls| !calls.is_empty());
                }
            }
            if let Some(candidates) = value["candidates"].as_array() {
                for part in candidates
                    .iter()
                    .filter_map(|candidate| candidate["content"]["parts"].as_array())
                    .flatten()
                {
                    content |= nonempty(&part["text"]) || part["functionCall"].is_object();
                    if part["thought"] != true {
                        text_bytes += part["text"].as_str().map_or(0, str::len) as u64;
                    }
                }
            }
            if content {
                self.first_content.get_or_insert(now);
            }
            if text_bytes > 0 {
                self.first_text.get_or_insert(now);
                self.flow_bytes = self.flow_bytes.saturating_add(text_bytes);
                if let Some((_, bytes)) = self.flow.last_mut().filter(|(at, _)| *at == now) {
                    *bytes = self.flow_bytes;
                } else if self.flow.len() < 65536 {
                    self.flow.push((now, self.flow_bytes));
                } else {
                    self.flow_overflow = true;
                }
            }
        }
        let usage = &value.get("response").unwrap_or(value)["usage"];
        let input = usage["input_tokens"]
            .as_u64()
            .or_else(|| usage["prompt_tokens"].as_u64())
            .or_else(|| value["message"]["usage"]["input_tokens"].as_u64())
            .or_else(|| value["usageMetadata"]["promptTokenCount"].as_u64())
            .unwrap_or(0);
        let output = usage["output_tokens"]
            .as_u64()
            .or_else(|| usage["completion_tokens"].as_u64())
            .or_else(|| value["usageMetadata"]["candidatesTokenCount"].as_u64())
            .unwrap_or(0);
        self.tokens = self.tokens.max(input.saturating_add(output));
        bindings.last_input_tokens = bindings.last_input_tokens.max(input);
        self.output_tokens = self
            .output_tokens
            .max(output.min(u64::from(u32::MAX)) as u32);
        self.reasoning_tokens = self.reasoning_tokens.max(
            usage["output_tokens_details"]["reasoning_tokens"]
                .as_u64()
                .unwrap_or(0)
                .min(u64::from(u32::MAX)) as u32,
        );
    }
    fn live_sample(
        &self,
        previous_output: u32,
        last_sample: &mut Option<Instant>,
    ) -> Option<(f64, u32)> {
        let now = self.last_observed?;
        if self.failed
            || self.oversized
            || self.first_text.is_none()
            || self.output_tokens == previous_output
            || last_sample.is_some_and(|last| {
                now.saturating_duration_since(last) < Duration::from_millis(250)
            })
        {
            return None;
        }
        *last_sample = Some(now);
        let (_, _, decode_ms, output_tokens) = self.sample();
        Some((decode_ms, output_tokens))
    }

    fn sample(&self) -> (u64, f64, f64, u32) {
        let ttft = self
            .started
            .zip(self.first_content)
            .map(|(a, b)| b.saturating_duration_since(a).as_secs_f64() * 1000.0)
            .unwrap_or(0.0);
        // Middle 80% of content, scaled to the full reply, detects a vendor-held burst.
        let flow = if self.flow_overflow || self.flow_bytes == 0 {
            0.0
        } else {
            let mark = |share: u64| {
                self.flow
                    .iter()
                    .find(|(_, bytes)| {
                        bytes.saturating_mul(100) >= self.flow_bytes.saturating_mul(share)
                    })
                    .map(|(at, _)| *at)
            };
            mark(10)
                .zip(mark(90))
                .map(|(a, b)| b.saturating_duration_since(a).as_secs_f64() * 1250.0)
                .unwrap_or(0.0)
        };
        let mut decode = self
            .first_text
            .zip(self.last_observed)
            .map(|(a, b)| b.saturating_duration_since(a).as_secs_f64() * 1000.0)
            .unwrap_or(0.0);
        let output = self.output_tokens.saturating_sub(self.reasoning_tokens);
        // Do not learn a decode rate from a held/burst reply or hidden reasoning.
        let thinking = self
            .first_content
            .zip(self.first_text)
            .map(|(a, b)| b.saturating_duration_since(a).as_secs_f64() * 1000.0)
            .unwrap_or(0.0);
        if decode < 100.0
            || flow <= 0.0
            || flow * 4.0 < decode
            || f64::from(output) * 1000.0 > 10000.0 * decode
            || (self.reasoning_tokens > 0
                && f64::from(output) * thinking > 20.0 * f64::from(self.reasoning_tokens) * decode)
        {
            decode = 0.0;
        }
        (self.tokens, ttft, decode, output)
    }
}
impl Drop for Observer {
    fn drop(&mut self) {
        if let Some(scheduling) = &self.scheduling {
            let (tokens, ttft, decode, output) = self.sample();
            scheduling.served(tokens, ttft, decode, output, chrono::Utc::now().timestamp());
        }
    }
}

struct StreamObservation {
    observer: Observer,
    trace: trace::Request,
    collector: super::pi::usage::Collector,
    job: Option<super::pi::usage::Job>,
    started: Instant,
    upstream_status: u16,
    finished: bool,
}

impl StreamObservation {
    fn finish(&mut self, status: u16, state: trace::State) {
        let failure = if state == trace::State::Failed
            && self.observer.started.is_some()
            && (200..300).contains(&self.upstream_status)
        {
            self.observer.stream_failure()
        } else {
            None
        };
        let status = failure.map_or(status, |cause| cause.status);
        self.collector.finish();
        if self.collector.observed {
            self.trace
                .usage(&self.collector.usage, self.observer.first_content);
        }
        if self.collector.observed || state == trace::State::Failed {
            if let Some(mut job) = self.job.take() {
                if self.collector.observed {
                    job.usage = std::mem::take(&mut self.collector.usage);
                    normalize_usage_for_storage(job.app_type, &mut job.usage);
                }
                job.latency_ms = self.started.elapsed().as_millis().min(u64::MAX as u128) as u64;
                job.status = status;
                if state == trace::State::Failed {
                    job.error_message = Some(failure.map_or_else(
                        || format!("routing_upstream_stream_failed ({status})"),
                        |cause| cause.summary(self.upstream_status),
                    ));
                }
                super::pi::usage::emit(job);
            }
        }
        self.trace.finish(status, state);
        self.finished = true;
    }
}

struct FailedAttempt {
    provider_id: String,
    model: String,
    upstream_status: Option<u16>,
}

pub(super) fn normalize_usage_for_storage(
    app_type: &str,
    usage: &mut super::usage::parser::TokenUsage,
) {
    if crate::services::sql_helpers::is_cache_inclusive_app(app_type) {
        usage.input_tokens = usage
            .input_tokens
            .saturating_add(usage.cache_read_tokens)
            .saturating_add(usage.cache_creation_tokens);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn emit_failed_usage_log(
    db: Arc<crate::database::Database>,
    request_id: String,
    app_type: &'static str,
    provider_id: String,
    model: String,
    request_model: String,
    status: u16,
    error_message: String,
    latency_ms: u64,
    streaming: bool,
) {
    super::pi::usage::emit(super::pi::usage::Job {
        scope: None,
        classification: None,
        app_type,
        db,
        request_id,
        provider_id,
        request_model,
        session_id: None,
        usage: super::usage::parser::TokenUsage {
            model: Some(model),
            ..Default::default()
        },
        latency_ms,
        status,
        streaming,
        error_message: Some(error_message),
    });
}

enum GroupStatMessage {
    Increment {
        db: Arc<crate::database::Database>,
        group_id: String,
    },
    #[cfg(test)]
    Flush(std::sync::mpsc::Sender<()>),
}

static GROUP_STAT_SENDER: std::sync::OnceLock<
    std::sync::Mutex<Option<tokio::sync::mpsc::Sender<GroupStatMessage>>>,
> = std::sync::OnceLock::new();

fn start_group_stat_worker() -> Option<tokio::sync::mpsc::Sender<GroupStatMessage>> {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<GroupStatMessage>(1024);
    std::thread::Builder::new()
        .name("intent-group-stats".into())
        .spawn(move || {
            while let Some(message) = rx.blocking_recv() {
                match message {
                    GroupStatMessage::Increment { db, group_id } => {
                        if let Err(err) = db.record_routing_group_request(&group_id) {
                            log::warn!(
                                "[Intent] stage=group_stats category=write_failed group_id={group_id} error={err}"
                            );
                        }
                    }
                    #[cfg(test)]
                    GroupStatMessage::Flush(done) => {
                        let _ = done.send(());
                    }
                }
            }
        })
        .ok()?;
    Some(tx)
}

fn enqueue_group_stat_message(message: GroupStatMessage) -> Result<(), &'static str> {
    let Ok(mut slot) = GROUP_STAT_SENDER
        .get_or_init(|| std::sync::Mutex::new(None))
        .lock()
    else {
        return Err("locked");
    };
    if slot.as_ref().is_none_or(|tx| tx.is_closed()) {
        *slot = start_group_stat_worker();
    }
    let Some(sender) = slot.as_ref() else {
        return Err("unavailable");
    };
    sender.try_send(message).map_err(|_| "unavailable")
}

pub(super) fn should_count_group_request(
    group: &crate::services::intent_routing::RoutingGroup,
    count_tokens: bool,
    desktop_probe: bool,
) -> bool {
    !group.is_direct_model()
        && !count_tokens
        && !desktop_probe
        && crate::services::intent_routing::valid_id(&group.id)
}

pub(super) fn record_group_request_async(db: Arc<crate::database::Database>, group_id: String) {
    if let Err(category) = enqueue_group_stat_message(GroupStatMessage::Increment { db, group_id })
    {
        log::warn!("[Intent] stage=group_stats category={category}");
    }
}

#[cfg(test)]
pub fn flush_group_stats_for_test() {
    let (tx, rx) = std::sync::mpsc::channel();
    if enqueue_group_stat_message(GroupStatMessage::Flush(tx)).is_ok() {
        let _ = rx.recv_timeout(Duration::from_secs(5));
    }
}

impl Drop for StreamObservation {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        // Clients can close immediately after receiving the terminal frame,
        // without polling the upstream body to EOF.
        let (status, state) = if self.observer.failed {
            (502, trace::State::Failed)
        } else if self.observer.completed || self.observer.trace_terminal {
            (self.upstream_status, trace::State::Completed)
        } else {
            (499, trace::State::Cancelled)
        };
        self.finish(status, state);
    }
}

fn conversion_failure_reason(error: &super::ProxyError) -> &'static str {
    let super::ProxyError::InvalidRequest(message) = error else {
        return "other";
    };
    match message.as_str() {
        "Missing request model" => "missing_request_model",
        "Invalid protocol object" => "invalid_protocol_object",
        "Invalid protocol array" => "invalid_protocol_array",
        "Invalid protocol string" => "invalid_protocol_string",
        "Missing protocol string" => "missing_protocol_string",
        "Missing protocol string: tool_choice.custom.name" => {
            "missing_protocol_string:tool_choice.custom.name"
        }
        "Missing protocol string: tool_choice.function.name" => {
            "missing_protocol_string:tool_choice.function.name"
        }
        "Missing protocol string: tool_choice.allowed_tools.name" => {
            "missing_protocol_string:tool_choice.allowed_tools.name"
        }
        "Missing protocol string: tool_choice.type" => "missing_protocol_string:tool_choice.type",
        "Missing protocol string: tool_choice.name" => "missing_protocol_string:tool_choice.name",
        "Missing protocol string: format.type" => "missing_protocol_string:format.type",
        "Missing protocol string: thinking.type" => "missing_protocol_string:thinking.type",
        "Missing protocol string: tools.type" => "missing_protocol_string:tools.type",
        "Missing protocol string: tools.function.name" => {
            "missing_protocol_string:tools.function.name"
        }
        "Missing protocol string: input.tool_search_output.call_id" => {
            "missing_protocol_string:input.tool_search_output.call_id"
        }
        "Missing protocol string: messages.tool_call_id" => {
            "missing_protocol_string:messages.tool_call_id"
        }
        "Missing protocol string: messages.tool_calls.id" => {
            "missing_protocol_string:messages.tool_calls.id"
        }
        "Missing protocol string: messages.tool_calls.function.name" => {
            "missing_protocol_string:messages.tool_calls.function.name"
        }
        "Missing protocol string: messages.content.text" => {
            "missing_protocol_string:messages.content.text"
        }
        "Missing protocol string: messages.content.thinking" => {
            "missing_protocol_string:messages.content.thinking"
        }
        "Missing protocol string: messages.content.source.type" => {
            "missing_protocol_string:messages.content.source.type"
        }
        "Missing protocol string: messages.content.source.data" => {
            "missing_protocol_string:messages.content.source.data"
        }
        "Missing protocol string: messages.content.source.url" => {
            "missing_protocol_string:messages.content.source.url"
        }
        "Missing protocol string: messages.content.tool_use.id" => {
            "missing_protocol_string:messages.content.tool_use.id"
        }
        "Missing protocol string: messages.content.tool_use.name" => {
            "missing_protocol_string:messages.content.tool_use.name"
        }
        "Missing protocol string: messages.content.tool_result.tool_use_id" => {
            "missing_protocol_string:messages.content.tool_result.tool_use_id"
        }
        "Missing protocol string: messages.content.tool_reference.tool_name" => {
            "missing_protocol_string:messages.content.tool_reference.tool_name"
        }
        "Missing protocol string: contents.parts.inline_data.data" => {
            "missing_protocol_string:contents.parts.inline_data.data"
        }
        "Missing protocol string: contents.parts.function_call.name" => {
            "missing_protocol_string:contents.parts.function_call.name"
        }
        "Missing protocol string: contents.parts.function_response.name" => {
            "missing_protocol_string:contents.parts.function_response.name"
        }
        "Invalid protocol boolean" => "invalid_protocol_boolean",
        "Invalid protocol token limit" => "invalid_protocol_token_limit",
        "Invalid protocol thinking budget" => "invalid_protocol_thinking_budget",
        "Invalid protocol number" => "invalid_protocol_number",
        "Invalid protocol string list" => "invalid_protocol_string_list",
        "Invalid tool arguments JSON" => "invalid_tool_arguments_json",
        "Tool arguments must be an object" => "tool_arguments_not_object",
        "Invalid tool schema" => "invalid_tool_schema",
        "Invalid message role" => "invalid_message_role",
        "File source is missing" => "missing_file_source",
        "Invalid tool choice" | "Unsupported WorkBuddy tool choice" => "invalid_tool_choice",
        "Unsupported response format" => "unsupported_response_format",
        "Missing response schema" => "missing_response_schema",
        "Multiple choices are unsupported across protocols" => "multiple_choices_unsupported",
        "Invalid assistant reasoning" => "invalid_assistant_reasoning",
        "Invalid allowed-tools mode" => "invalid_allowed_tools_mode",
        "Unsupported allowed-tool type" => "unsupported_allowed_tool_type",
        "Required allowed-tools choice has no callable tools" => "allowed_tools_empty",
        "Invalid instructions" => "invalid_instructions",
        "Missing tool call ID" => "missing_tool_call_id",
        "Unresolved response item reference" => "unresolved_item_reference",
        "Unsupported attachment source" => "unsupported_attachment_source",
        "Invalid thinking type" => "invalid_thinking_type",
        "Missing file URL" => "missing_file_url",
        "Invalid function calling mode" => "invalid_function_calling_mode",
        "Content cannot be represented in the selected protocol" => "unsupported_protocol_content",
        "Unsupported official instructions" => "unsupported_official_instructions",
        "Invalid Chat request" => "invalid_chat_request",
        "Invalid official request" => "invalid_official_request",
        "Hosted tools are unavailable for ChatGPT plan inference" => "hosted_tools_unavailable",
        "Subscription token counting is unavailable" => "subscription_count_tokens_unsupported",
        "Invalid WorkBuddy request" => "invalid_workbuddy_request",
        "Missing WorkBuddy messages" => "missing_workbuddy_messages",
        "Invalid WorkBuddy message" => "invalid_workbuddy_message",
        "Native group requests require byte-preserving execution" => "native_requires_passthrough",
        "Group execution requires an exact target model" => "missing_target_model",
        "Invalid Gemini target model identifier" => "invalid_gemini_model",
        "Group inspection requires a JSON object" => "invalid_json_object",
        _ => "other",
    }
}

fn protocol_pair_label(input: Protocol, output: Protocol) -> &'static str {
    match (input, output) {
        (Protocol::Responses, Protocol::Responses) => "Responses",
        (Protocol::Responses, Protocol::Chat) => "Responses->Chat",
        (Protocol::Responses, Protocol::Anthropic) => "Responses->Anthropic",
        (Protocol::Responses, Protocol::Gemini) => "Responses->Gemini",
        (Protocol::Chat, Protocol::Chat) => "Chat",
        (Protocol::Chat, Protocol::Responses) => "Chat->Responses",
        (Protocol::Chat, Protocol::Anthropic) => "Chat->Anthropic",
        (Protocol::Chat, Protocol::Gemini) => "Chat->Gemini",
        (Protocol::Anthropic, Protocol::Anthropic) => "Anthropic",
        (Protocol::Anthropic, Protocol::Responses) => "Anthropic->Responses",
        (Protocol::Anthropic, Protocol::Chat) => "Anthropic->Chat",
        (Protocol::Anthropic, Protocol::Gemini) => "Anthropic->Gemini",
        (Protocol::Gemini, Protocol::Gemini) => "Gemini",
        (Protocol::Gemini, Protocol::Responses) => "Gemini->Responses",
        (Protocol::Gemini, Protocol::Chat) => "Gemini->Chat",
        (Protocol::Gemini, Protocol::Anthropic) => "Gemini->Anthropic",
    }
}

fn error(status: StatusCode, code: &'static str) -> Response {
    let message = super::error_i18n::routing_message(code);
    let error_type = if status == StatusCode::TOO_MANY_REQUESTS {
        "rate_limit_error"
    } else if status.is_server_error()
        || matches!(
            code,
            "routing_conversion_misconfigured" | "routing_response_conversion_failed"
        )
    {
        "server_error"
    } else {
        "invalid_request_error"
    };
    let mut response = Response::new(Body::from(
        json!({"error":{"type":error_type,"code":code,"message":message}}).to_string(),
    ));
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        http::HeaderValue::from_static("application/json"),
    );
    response
}
pub async fn handle(State(state): State<super::server::ProxyState>, request: Request) -> Response {
    let started = Instant::now();
    let diag = super::request_diagnostics::from_request(&request);
    if let Some(diag) = &diag {
        diag.set_agent("codex");
        diag.set_stage("auth");
    }
    let fail = |status: StatusCode, code: &'static str| {
        if let Some(diag) = &diag {
            diag.record_error_if_unset("intent_ingress", code);
        }
        error(status, code)
    };
    if request
        .extensions()
        .get::<std::net::SocketAddr>()
        .is_some_and(|peer| !peer.ip().is_loopback())
        || request.headers().contains_key("origin")
        || request.headers().contains_key("sec-fetch-site")
    {
        return fail(StatusCode::FORBIDDEN, "routing_local_clients_only");
    }
    let token = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "));
    let mut menu = state.intent_runtime.menu.read().ok().and_then(|slot| {
        slot.as_ref()
            .filter(|m| token == Some(m.token.as_str()))
            .cloned()
    });
    if menu.is_some() {
        state.intent_runtime.maybe_probe_codex_recovery();
    }
    let session = state
        .intent_runtime
        .sessions
        .read()
        .ok()
        .and_then(|s| token.and_then(|t| s.get(t).map(|entry| entry.snapshot.clone())))
        .filter(|s| s.created.elapsed() < TEMPORARY_SESSION_TTL);
    if session.is_none() && menu.is_none() {
        if token.is_some_and(|key| state.intent_runtime.pending_menu_matches(key)) {
            return fail(StatusCode::SERVICE_UNAVAILABLE, "routing_catalog_stale");
        }
        return fail(StatusCode::UNAUTHORIZED, "routing_session_expired");
    }
    if let Some(diag) = &diag {
        diag.set_stage("catalog");
    }
    if menu
        .as_ref()
        .is_some_and(|menu| !menu.current(state.db.routing_generation()))
    {
        if !state.intent_runtime.ensure_menu_current(&state.db).await {
            if let Some(diag) = &diag {
                diag.record_error("catalog", "routing_catalog_stale", None, None, Vec::new());
            }
            return catalog_stale();
        }
        menu = state.intent_runtime.menu.read().ok().and_then(|slot| {
            slot.as_ref()
                .filter(|m| token == Some(m.token.as_str()))
                .cloned()
        });
        if menu
            .as_ref()
            .is_some_and(|menu| !menu.current(state.db.routing_generation()))
        {
            if let Some(diag) = &diag {
                diag.record_error("catalog", "routing_catalog_stale", None, None, Vec::new());
            }
            return catalog_stale();
        }
    }
    let generation = menu.as_ref().and_then(|menu| menu.generation);
    crate::codex_client::observe(request.headers());
    if request.method() == http::Method::POST {
        if let Some(endpoint) =
            super::forwarder::CodexStandaloneEndpoint::takeover_image(request.uri().path())
        {
            return images::handle(state, request, endpoint, menu, session, None).await;
        }
    }
    if request.uri().query().is_some() {
        return fail(StatusCode::BAD_REQUEST, "routing_query_unsupported");
    }
    if request.method() == http::Method::GET && request.uri().path() == "/intent/v1/models" {
        let aliases = if let Some(menu) = &menu {
            menu.listed_aliases().cloned().collect::<Vec<_>>()
        } else {
            session.iter().map(|s| s.group.alias()).collect()
        };
        let data = aliases
            .into_iter()
            .filter_map(|id| {
                menu.as_ref()
                    .and_then(|menu| menu.groups.get(&id))
                    .or(session.as_ref())
                    .map(|session| session.model_entry(&id))
            })
            .collect::<Vec<_>>();
        return axum::response::IntoResponse::into_response(axum::Json(
            json!({"object":"list","data":data}),
        ));
    }
    let legacy_compact = request.uri().path() == "/intent/v1/responses/compact";
    if request.method() != http::Method::POST
        || !(request.uri().path() == "/intent/v1/responses" || (legacy_compact && menu.is_some()))
    {
        return fail(StatusCode::NOT_FOUND, "routing_endpoint_unsupported");
    }
    if let Some(diag) = &diag {
        diag.set_stage("body_read");
    }
    let (mut parts, body) = request.into_parts();
    let bytes = match super::read_request_body(body).await {
        Ok(b) => b,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "routing_invalid_encoding"),
    };
    let bytes = match super::handlers::decode_codex_request_body(&mut parts.headers, bytes) {
        Ok(b) => b,
        Err(_) => return fail(StatusCode::BAD_REQUEST, "routing_invalid_encoding"),
    };
    let mut original = match super::pi::json::parse(&bytes) {
        Ok(v) if v.is_object() => v,
        _ => return fail(StatusCode::BAD_REQUEST, "routing_invalid_json"),
    };
    let bytes = if menu.is_some() {
        match state
            .intent_runtime
            .native
            .canonicalize_model(bytes, &mut original)
        {
            Ok(bytes) => bytes,
            Err(code) => return fail(StatusCode::BAD_REQUEST, code),
        }
    } else {
        bytes
    };
    let recovered = match (menu.as_ref(), original["model"].as_str()) {
        (Some(menu), Some(model)) if menu.resolve_group(model).is_none() => {
            state
                .intent_runtime
                .recover_legacy_codex_model(menu, model, &parts.headers, &original)
                .await
        }
        _ => None,
    };
    let bytes = if let Some((alias, _)) = &recovered {
        match native::rewrite_model(bytes, &mut original, alias) {
            Ok(bytes) => bytes,
            Err(code) => return fail(StatusCode::BAD_REQUEST, code),
        }
    } else {
        bytes
    };
    if super::gateway::codex_model_changed(&parts.extensions, &original) {
        if let Some(diag) = &diag {
            diag.record_error("catalog", "routing_catalog_stale", None, None, Vec::new());
        }
        return catalog_stale();
    }
    let group_policy = parts.extensions.get::<super::gateway::GroupMemberPolicy>();
    let session = if trace::is_side_request(&parts.headers) {
        let side_session = match state
            .intent_runtime
            .side_session_route("local-codex", identity::named(&parts.headers))
        {
            SideSessionRoute::Managed(alias) => menu
                .as_ref()
                .and_then(|m| m.resolve_group(&alias))
                .filter(|s| group_policy.is_none_or(|p| p.permits_session(s))),
            SideSessionRoute::Unknown => state
                .intent_runtime
                .native
                .configured_codex_model()
                .and_then(|alias| menu.as_ref().and_then(|m| m.resolve_group(&alias)))
                .filter(|s| group_policy.is_none_or(|p| p.permits_session(s))),
            SideSessionRoute::Native => None,
        };
        side_session.or_else(|| {
            menu.as_ref()
                .and_then(|m| {
                    original["model"]
                        .as_str()
                        .and_then(|id| m.resolve_group(id))
                })
                .or(session.clone())
        })
    } else {
        menu.as_ref()
            .and_then(|m| {
                original["model"]
                    .as_str()
                    .and_then(|id| m.resolve_group(id))
            })
            .or(session)
    };
    let requested_model = original["model"].as_str().filter(|model| !model.is_empty());
    if let Some(diag) = &diag {
        diag.set_route_target(None, requested_model, None);
    }
    let Some(session) = session else {
        return match requested_model {
            Some(model) => {
                if let Some(diag) = &diag {
                    diag.record_error(
                        "route_select",
                        "routing_model_unavailable",
                        None,
                        None,
                        Vec::new(),
                    );
                }
                reject_unrouted(&state, "codex", model)
            }
            None => fail(StatusCode::NOT_FOUND, "routing_model_unavailable"),
        };
    };
    if menu.is_none()
        && original["model"] != session.group.alias()
        && original["model"] != format!("vary-auto/{}", session.group.id)
    {
        return match requested_model {
            Some(model) => {
                if let Some(diag) = &diag {
                    diag.record_error(
                        "route_select",
                        "routing_model_unavailable",
                        None,
                        None,
                        Vec::new(),
                    );
                }
                reject_unrouted(&state, "codex", model)
            }
            None => fail(StatusCode::NOT_FOUND, "routing_model_unavailable"),
        };
    }
    native::execute_responses(
        state,
        session,
        parts,
        bytes,
        original,
        legacy_compact,
        "local-codex".into(),
        menu.is_some(),
        false,
        generation,
        started,
    )
    .await
}

pub fn is_side_request(headers: &http::HeaderMap) -> bool {
    trace::is_side_request(headers)
}

pub fn named_conversation(headers: &http::HeaderMap) -> Option<&str> {
    identity::named(headers)
}

pub fn catalog_stale() -> Response {
    error(StatusCode::SERVICE_UNAVAILABLE, "routing_catalog_stale")
}
/// Record a request whose model matched no routing group, so the routing page
/// still shows the attempt. Routing semantics are unchanged: the caller still
/// receives the same `routing_model_unavailable` rejection.
fn reject_unrouted(
    state: &super::server::ProxyState,
    agent: &'static str,
    model: &str,
) -> Response {
    let rejected =
        state
            .intent_runtime
            .traces
            .begin(agent, model, model, "unrouted", Instant::now());
    if agent != "external" {
        emit_failed_usage_log(
            state.db.clone(),
            rejected.id.clone(),
            agent,
            "_routing".to_string(),
            model.to_string(),
            model.to_string(),
            StatusCode::NOT_FOUND.as_u16(),
            "routing_model_unavailable".to_string(),
            0,
            false,
        );
    }
    rejected.step(trace::Kind::Rejected, None, None);
    rejected.finish(StatusCode::NOT_FOUND.as_u16(), trace::State::Failed);
    error(StatusCode::NOT_FOUND, "routing_model_unavailable")
}
pub async fn handle_global(
    state: super::server::ProxyState,
    request: Request,
    consumer: String,
    alias: &str,
    ingress: RequestIngress,
) -> Response {
    let diag = super::request_diagnostics::from_request(&request);
    if let Some(diag) = &diag {
        diag.set_stage("catalog");
        diag.set_route_target(None, Some(alias), None);
    }
    if !state.intent_runtime.ensure_global_current(&state.db).await {
        if let Some(diag) = &diag {
            diag.record_error("catalog", "routing_catalog_stale", None, None, Vec::new());
        }
        return error(StatusCode::SERVICE_UNAVAILABLE, "routing_catalog_stale");
    }
    let generation = state.db.routing_generation();
    let group_policy = request
        .extensions()
        .get::<super::gateway::GroupMemberPolicy>();
    let side_alias = if trace::is_side_request(request.headers()) {
        state
            .intent_runtime
            .side_session_alias(&consumer, identity::named(request.headers()))
    } else {
        None
    };
    let session = match state.intent_runtime.global_snapshot() {
        Ok(Some(menu)) => side_alias
            .as_deref()
            .and_then(|effective| menu.resolve_group_entry(effective))
            .filter(|(resolved, session)| {
                (ingress == RequestIngress::Direct
                    || super::gateway::gateway_exposed(resolved, session))
                    && group_policy.is_none_or(|policy| policy.permits_session(session))
            })
            .map(|(_, session)| session)
            .or_else(|| {
                menu.resolve_group_entry(alias)
                    .filter(|(resolved, session)| {
                        ingress == RequestIngress::Direct
                            || super::gateway::gateway_exposed(resolved, session)
                    })
                    .map(|(_, session)| session)
            }),
        Ok(None) => None,
        Err(_) => {
            if let Some(diag) = &diag {
                diag.record_error(
                    "catalog",
                    "routing_catalog_unavailable",
                    None,
                    None,
                    Vec::new(),
                );
            }
            return error(
                StatusCode::SERVICE_UNAVAILABLE,
                "routing_catalog_unavailable",
            );
        }
    };
    let Some(session) = session else {
        let agent = request
            .extensions()
            .get::<super::connections::Agent>()
            .map(|agent| agent.0)
            .unwrap_or("external");
        if let Some(diag) = &diag {
            diag.record_error(
                "route_select",
                "routing_model_unavailable",
                None,
                None,
                Vec::new(),
            );
        }
        return reject_unrouted(&state, agent, alias);
    };
    let (mut parts, body) = request.into_parts();
    let endpoint = parts
        .uri
        .path_and_query()
        .map(|v| v.as_str())
        .unwrap_or(parts.uri.path())
        .to_owned();
    let protocol = if matches!(
        parts.uri.path(),
        "/v1/messages" | "/v1/messages/count_tokens"
    ) {
        Protocol::Anthropic
    } else if parts.uri.path() == "/v1/chat/completions" {
        Protocol::Chat
    } else if parts.uri.path().starts_with("/v1beta/models/") {
        Protocol::Gemini
    } else {
        Protocol::Responses
    };
    if !super::protocol_bridge::supported_query(parts.uri.path(), parts.uri.query()) {
        if let Some(diag) = &diag {
            diag.record_error(
                "query_validate",
                "routing_query_unsupported",
                None,
                None,
                Vec::new(),
            );
        }
        return error(StatusCode::BAD_REQUEST, "routing_query_unsupported");
    }
    if let Some(diag) = &diag {
        diag.set_stage("body_read");
    }
    let bytes = match super::read_request_body(body).await {
        Ok(bytes) => bytes,
        Err(_) => {
            if let Some(diag) = &diag {
                diag.record_error(
                    "body_read",
                    "routing_invalid_encoding",
                    None,
                    None,
                    Vec::new(),
                );
            }
            return error(StatusCode::BAD_REQUEST, "routing_invalid_encoding");
        }
    };
    let bytes = match super::handlers::decode_codex_request_body(&mut parts.headers, bytes) {
        Ok(bytes) => bytes,
        Err(_) => {
            if let Some(diag) = &diag {
                diag.record_error(
                    "body_read",
                    "routing_invalid_encoding",
                    None,
                    None,
                    Vec::new(),
                );
            }
            return error(StatusCode::BAD_REQUEST, "routing_invalid_encoding");
        }
    };
    let original = match super::pi::json::parse(&bytes) {
        Ok(value) if value.is_object() => value,
        _ => {
            if let Some(diag) = &diag {
                diag.record_error("json_parse", "routing_invalid_json", None, None, Vec::new());
            }
            return error(StatusCode::BAD_REQUEST, "routing_invalid_json");
        }
    };
    let external = parts
        .extensions
        .get::<super::connections::Agent>()
        .is_none();
    let keep_trae_waiting = protocol == Protocol::Chat
        && original["stream"] == true
        && parts
            .extensions
            .get::<super::connections::Agent>()
            .is_some_and(|agent| matches!(agent.0, "trae" | "trae-intl"));
    let legacy_compact =
        protocol == Protocol::Responses && parts.uri.path() == "/v1/responses/compact";
    let pending = async move {
        if protocol == Protocol::Responses {
            native::execute_responses(
                state,
                session,
                parts,
                bytes,
                original,
                legacy_compact,
                consumer,
                true,
                external,
                Some(generation),
                Instant::now(),
            )
            .await
        } else {
            execute(
                state,
                session,
                parts,
                bytes,
                original,
                protocol,
                endpoint,
                consumer,
                true,
                external,
                Some(generation),
                Instant::now(),
            )
            .await
        }
    };
    if keep_trae_waiting {
        trae::waiting_response(pending).await
    } else {
        pending.await
    }
}

#[allow(clippy::too_many_arguments)]
async fn execute(
    state: super::server::ProxyState,
    session: Arc<Session>,
    parts: http::request::Parts,
    bytes: bytes::Bytes,
    original: Value,
    protocol: Protocol,
    endpoint: String,
    consumer: String,
    refresh_credentials: bool,
    external: bool,
    _generation: Option<u64>,
    started: Instant,
) -> Response {
    let consumer_app = parts
        .extensions
        .get::<super::connections::Agent>()
        .map(|agent| agent.0);
    let agent = consumer_app.unwrap_or(if external { "external" } else { "codex" });
    let diag = super::request_diagnostics::from_extensions(&parts.extensions);
    if let Some(diag) = &diag {
        diag.set_agent(agent);
        diag.set_stage("canonical_parse");
    }
    let compact = parts.extensions.get::<native::Compact>().copied();
    let desktop_purpose = parts
        .extensions
        .get::<super::connections::desktop::Purpose>()
        .copied();
    let kind = desktop_purpose
        .map(|purpose| purpose.label())
        .or_else(|| trace::request_kind(&parts.headers, compact.is_some()));
    let trace = state.intent_runtime.traces.begin_with_kind(
        agent,
        &session
            .group
            .model_alias
            .clone()
            .unwrap_or_else(|| format!("vary-auto/{}", session.group.id)),
        &session.group.name,
        match session.group.routing {
            crate::services::intent_routing::RoutingStrategy::Ordered => "ordered",
            crate::services::intent_routing::RoutingStrategy::Fastest => "fastest",
        },
        started,
        kind,
    );
    let log_classification = session.group.uses_classifier()
        || session.group.template == Some(crate::services::intent_routing::RoutingTemplate::Smart);
    if let Some(diag) = diag.as_ref().filter(|_| log_classification) {
        diag.set_route_trace(&trace.id);
    }
    let count_tokens =
        protocol == Protocol::Anthropic && parts.uri.path() == "/v1/messages/count_tokens";
    if should_count_group_request(
        &session.group,
        count_tokens,
        desktop_purpose == Some(super::connections::desktop::Purpose::Probe),
    ) {
        trace.count_group(&session.group.id);
        record_group_request_async(state.db.clone(), session.group.id.clone());
    }
    let streaming = !count_tokens
        && (original["stream"] == true
            || (protocol == Protocol::Gemini
                && endpoint
                    .split('?')
                    .next()
                    .is_some_and(|p| p.ends_with(":streamGenerateContent"))));
    let fallback_request_model = original["model"]
        .as_str()
        .filter(|model| !model.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| session.group.alias());
    let emit_failure = |failed: Option<&FailedAttempt>, status: StatusCode, code: &str| {
        if external || count_tokens {
            return;
        }
        let app_type = consumer_app.unwrap_or("codex");
        let (provider_id, model, effective_status) = match failed {
            Some(attempt) => (
                attempt.provider_id.clone(),
                attempt.model.clone(),
                attempt.upstream_status.unwrap_or_else(|| status.as_u16()),
            ),
            None => (
                "_routing".to_string(),
                fallback_request_model.clone(),
                status.as_u16(),
            ),
        };
        let message = match failed.and_then(|attempt| attempt.upstream_status) {
            Some(up) if !code.contains(&up.to_string()) => format!("{code} (upstream {up})"),
            _ => code.to_string(),
        };
        emit_failed_usage_log(
            state.db.clone(),
            trace.id.clone(),
            app_type,
            provider_id,
            model,
            fallback_request_model.clone(),
            effective_status,
            message,
            started.elapsed().as_millis().min(u64::MAX as u128) as u64,
            streaming,
        );
    };
    let fail_with = |failed: Option<&FailedAttempt>,
                     status: StatusCode,
                     code: &'static str,
                     reason: Option<trace::FailureReason>| {
        if let Some(diag) = &diag {
            diag.record_error_if_unset("intent_execute", code);
        }
        emit_failure(failed, status, code);
        let reason = reason.or_else(
            || match failed.and_then(|attempt| attempt.upstream_status) {
                Some(408 | 504) => Some(trace::FailureReason::UpstreamTimeout),
                _ => None,
            },
        );
        trace.finish_failure(status.as_u16(), reason);
        error(status, code)
    };
    let fail = |status: StatusCode, code: &'static str| fail_with(None, status, code, None);
    let group_policy = parts.extensions.get::<super::gateway::GroupMemberPolicy>();
    if group_policy.is_some_and(|policy| !policy.current(state.db.routing_generation())) {
        return fail(StatusCode::SERVICE_UNAVAILABLE, "routing_catalog_stale");
    }
    let policy_rejected = || {
        if let Some(diag) = &diag {
            diag.record_error_if_unset("agent_policy", "model_not_allowed");
        }
        emit_failure(None, StatusCode::FORBIDDEN, "model_not_allowed");
        trace.finish(StatusCode::FORBIDDEN.as_u16(), trace::State::Failed);
        let alias = session
            .group
            .model_alias
            .as_deref()
            .unwrap_or(&session.group.id);
        super::gateway::policy_error_for(agent, alias, super::gateway::GatewayError::Forbidden)
    };
    if group_policy.is_some_and(|policy| !policy.permits_session(&session)) {
        return policy_rejected();
    }
    let target_permitted = |index: usize| {
        group_policy.is_none_or(|policy| {
            session
                .targets
                .get(index)
                .is_some_and(|target| policy.allows(&target.provider_id, &target.model))
        })
    };
    let native_request = parts.extensions.get::<Arc<native::Context>>().is_some();
    let responses_replay = protocol == Protocol::Responses && matches!(agent, "codex" | "t3code");
    let mut projection =
        match super::group_forward::canonical_request(protocol, &original, &endpoint) {
            Ok(value) => match compact.filter(|c| c.native) {
                Some(compact) => match compaction::history(&value, compact.operation) {
                    Ok(history) => history,
                    Err(code) => return fail(StatusCode::BAD_REQUEST, code),
                },
                None => value,
            },
            Err(_) => return fail(StatusCode::BAD_REQUEST, "routing_invalid_input"),
        };
    if responses_replay && compact.is_none() {
        if let Some(items) = projection.get_mut("input").and_then(Value::as_array_mut) {
            items.retain(|item| !length::empty_reasoning(item));
        }
    }
    let prompt_compact = compact.is_none()
        && desktop_purpose.is_none()
        && !count_tokens
        && compaction::is_prompt_compaction(&parts.headers, &projection);
    if prompt_compact {
        trace.mark_kind("compact");
    }
    let is_compact = compact.is_some() || prompt_compact;
    if is_compact || count_tokens || external {
        if let Some(diag) = &diag {
            diag.exclude_from_star_invitation();
        }
    }
    // ImageGen may identify the same thread with session_id instead of thread-id.
    let codex_session = ((consumer == legacy_codex::CONSUMER && refresh_credentials)
        || consumer.starts_with("native-codex:"))
    .then(|| legacy_codex::session_id(&parts.headers, &original))
    .flatten();
    let named_conversation = codex_session.or_else(|| identity::named(&parts.headers));
    let desktop_probe = desktop_purpose == Some(super::connections::desktop::Purpose::Probe);
    let conversation = (!desktop_probe).then(|| {
        codex_session.map_or_else(|| identity::affinity(&parts.headers, &bytes), str::to_owned)
    });
    if !count_tokens && !desktop_probe && !trace::is_side_request(&parts.headers) {
        let recorded_alias = original["model"]
            .as_str()
            .filter(|model| {
                ["vary-provider/", "vary-auto/", "auto/"]
                    .iter()
                    .any(|prefix| {
                        model
                            .strip_prefix(prefix)
                            .is_some_and(|suffix| suffix == session.group.id)
                    })
                    || *model == session.group.alias()
            })
            .map(str::to_owned)
            .unwrap_or_else(|| session.group.alias());
        state
            .intent_runtime
            .record_session_model(&consumer, named_conversation, &recorded_alias);
    }
    let named_conversation = named_conversation.is_some();
    if let Some(key) = &conversation {
        trace.session(key, &consumer);
    }
    let mut dsh_tool_hint = None;
    let history_usage_session = (!external && !count_tokens)
        .then(|| {
            state
                .intent_runtime
                .traces
                .accounting_history_id(agent, &parts.headers, &original)
        })
        .flatten();
    if !external && !count_tokens && desktop_purpose.is_none() {
        if !is_compact {
            trace.observe_history(agent, &parts.headers, &original);
        }
        if let Some(id) = identity::title_session(agent, &parts.headers, &original, true) {
            trace.native_session(&id);
        } else if let Some(digest) = (!is_compact)
            .then(|| identity::trae_title_turn(agent, &parts.headers, &original))
            .flatten()
        {
            trace.trae_title_turn(digest);
        } else if let Some(conv) = identity::dsh_opening_conv(agent, &parts.headers, &bytes) {
            let last_convs = identity::dsh_last_convs(agent, &bytes);
            if !is_compact {
                trace.dsh_correlation(conv.clone(), last_convs.clone());
            }
            dsh_tool_hint = Some(super::tool_observation::channel::DshCorrelationHint {
                opening_conv: conv,
                last_convs,
            });
        }
    }
    let durable = if external || refresh_credentials {
        state
            .intent_runtime
            .continuations
            .read()
            .ok()
            .and_then(|store| store.clone())
    } else {
        None
    };
    let opaque_state = opaque_continuation(protocol, &original);
    let has_tool_items = projection["input"].as_array().is_some_and(|items| {
        items.iter().any(|item| {
            matches!(
                item["type"].as_str(),
                Some(
                    "function_call"
                        | "function_call_output"
                        | "custom_tool_call"
                        | "custom_tool_call_output"
                )
            )
        })
    });
    let per_turn_routing = matches!(session.group.affinity.as_str(), "off" | "turn");
    let per_turn_intent = per_turn_routing && session.group.uses_classifier();
    let per_turn_strip_opaque = !count_tokens
        && !desktop_probe
        && !is_compact
        && per_turn_intent
        && (!opaque_state || opaque_is_strippable_reasoning(protocol, &original));
    let stripped_planning_projection = (protocol != Protocol::Responses
        && opaque_state
        && opaque_is_strippable_reasoning(protocol, &original))
    .then(|| strip_reasoning_projection(protocol, &original, &endpoint))
    .flatten();
    let planning_projection = stripped_planning_projection.as_ref().unwrap_or(&projection);
    let turn_tool_replay = (!count_tokens
        && !desktop_probe
        && !is_compact
        && per_turn_routing
        && (!opaque_state || per_turn_strip_opaque)
        && has_tool_items)
        .then(|| {
            if per_turn_intent {
                codex_replay::inline_tool_history_stripping_reasoning(planning_projection, true)
            } else {
                codex_replay::inline_tool_history(&projection, true)
            }
        })
        .flatten();
    let closed_inline_tool_turn = turn_tool_replay.as_ref().is_some_and(|history| {
        history.new_user_turn
            && history.closed_tool_calls
            && (responses_replay || !history.follows_interruption)
    });
    let visible_history_agent = matches!(
        (agent, protocol),
        ("workbuddy" | "workbuddy-ai", Protocol::Chat)
            | (
                "deepseek-harness",
                Protocol::Chat | Protocol::Anthropic | Protocol::Responses
            )
    );
    let visible_history_replay =
        visible_history_agent && !is_compact && !opaque_state && length::portable(&projection);
    let portable_tool_history = (matches!(agent, "workbuddy" | "workbuddy-ai")
        || session.targets.iter().all(|target| target.official))
        && protocol != Protocol::Responses
        && session.targets.len() == 1
        && !opaque_state
        && completed_tool_history(&projection);
    let harness_chat = agent == "deepseek-harness" && protocol == Protocol::Chat;
    let harness_tool_history =
        harness_chat && !is_compact && !opaque_state && completed_tool_history(&projection);
    let harness_next_user_turn = harness_tool_history
        && named_conversation
        && per_turn_routing
        && if per_turn_routing {
            closed_inline_tool_turn
        } else {
            user_follow_up_after_tool_reply(&projection)
        };
    let previous_response_required = visible_history_agent
        && projection
            .get("previous_response_id")
            .is_some_and(|id| !id.is_null());
    let requires_owner = previous_response_required || harness_tool_history;
    // Counts and standalone startup probes cannot claim or change conversation ownership.
    let scoped = if count_tokens || desktop_probe {
        Arc::new(scopes::Conversation::default())
    } else {
        let policy = if responses_replay {
            scopes::HistoryPolicy::ResponsesReplay
        } else if visible_history_replay {
            scopes::HistoryPolicy::VisibleHistoryReplay
        } else if harness_tool_history {
            scopes::HistoryPolicy::OwnedToolHistory {
                next_user_turn: harness_next_user_turn,
            }
        } else if portable_tool_history {
            scopes::HistoryPolicy::Portable
        } else {
            scopes::HistoryPolicy::Strict
        };
        let scoped = state.intent_runtime.conversations.acquire_named(
            &consumer,
            &session,
            scopes::Name {
                key: conversation.as_deref(),
                derived: !named_conversation,
            },
            &projection,
            durable,
            policy,
        );
        match scoped {
            Ok(scoped) => scoped,
            Err("routing_unknown_continuation") if !requires_owner => {
                Arc::new(scopes::Conversation::default())
            }
            Err(code) => return fail(StatusCode::CONFLICT, code),
        }
    };
    let route_compaction = (compact.is_some_and(|compact| !compact.native) || prompt_compact)
        && parts.extensions.get::<native::ForcedTarget>().is_none()
        && session.group.rules.iter().any(|rule| {
            rule.enabled
                && !rule.pause
                && rule.description.is_empty()
                && rule.conditions.as_ref().is_some_and(|conditions| {
                    conditions.compact
                        && (conditions.agents.is_empty()
                            || conditions.agents.iter().any(|allowed| allowed == agent))
                })
        });
    let compact_strip_opaque =
        route_compaction && (!opaque_state || opaque_is_strippable_reasoning(protocol, &original));
    let compact_inline_tools_shape = route_compaction
        && codex_replay::portable_compaction_tools_stripping_reasoning(planning_projection);
    let portable_reroutable = length::portable(&projection)
        && !opaque_state
        && !native_request
        && session.group.affinity != "strict";
    let codex_per_turn = responses_replay
        && !is_compact
        && named_conversation
        && matches!(session.group.affinity.as_str(), "off" | "turn");
    let codex_inline_replay = codex_per_turn
        .then(|| {
            if per_turn_intent {
                codex_replay::inline_tool_history_stripping_reasoning(&projection, false)
            } else {
                codex_replay::inline_tool_history(&projection, false)
            }
        })
        .flatten();
    let (
        mut pinned,
        mut affinity,
        checkpoint_owner,
        previous_owner,
        sealed_reasoning_owners,
        known_owners,
        last_input_tokens,
        closed_tool_turn,
        prior_session_binding,
        native_recovery_eligible,
    ) = {
        let bindings = match scoped.bindings.lock() {
            Ok(bindings) => bindings,
            Err(_) => return fail(StatusCode::SERVICE_UNAVAILABLE, "routing_state_unavailable"),
        };
        if bindings.full() {
            return fail(StatusCode::CONFLICT, "routing_session_capacity");
        }
        let session_owner = conversation
            .as_deref()
            .and_then(|name| bindings.session(name));
        let compact_inline_tools = compact_inline_tools_shape
            && (responses_replay
                || (session_owner != Some(usize::MAX)
                    && bindings.knows_tool_calls(
                        &bindings.continuation_projection(&consumer, &projection),
                    )));
        let closed_tool_turn = closed_inline_tool_turn
            && session_owner != Some(usize::MAX)
            && ((per_turn_strip_opaque && responses_replay)
                || bindings
                    .knows_tool_calls(&bindings.continuation_projection(&consumer, &projection)));
        let resolution = if count_tokens || closed_tool_turn {
            Ok(None)
        } else if let Some(replay) = turn_tool_replay
            .as_ref()
            .filter(|replay| !responses_replay && !replay.new_user_turn)
        {
            // Closed turns stay on the wire. Only the active turn supplies
            // ownership evidence for tool results after a model switch.
            let owned = bindings.continuation_projection(&consumer, &projection);
            match bindings.resolve_from(&owned, conversation.as_deref(), replay.current_turn_start)
            {
                Ok(Some(owner)) => Ok(Some(owner)),
                _ => return fail(StatusCode::CONFLICT, "routing_unknown_continuation"),
            }
        } else if harness_chat && bindings.has_archived_call_in_open_turn(&projection) {
            Err(())
        } else if protocol != Protocol::Responses {
            let pinned = session_owner;
            if !per_turn_routing
                && harness_next_user_turn
                && pinned != Some(usize::MAX)
                && bindings.knows_tool_calls(&projection)
            {
                Ok(None)
            } else if requires_owner {
                bindings.resolve(
                    &projection,
                    conversation.as_deref().filter(|_| named_conversation),
                )
            } else if portable_tool_history {
                // An existing named scope still pins its destination. A self-contained
                // transcript can start a new single-target scope after a model switch.
                Ok(pinned)
            } else if has_tool_items && !named_conversation {
                // A derived opening is affinity, not tool-call ownership. Resolve
                // every call so unknown, colliding or mixed owners still fail closed.
                bindings.resolve(
                    &bindings.continuation_projection(&consumer, &projection),
                    None,
                )
            } else if (has_tool_items
                || (opaque_state && !compact_strip_opaque && !per_turn_strip_opaque))
                && pinned.is_none()
            {
                Err(())
            } else {
                Ok(pinned)
            }
        } else if responses_replay {
            // Inline closed pairs remain on the wire but do not participate in
            // ownership for the current turn, including its later tool results.
            bindings.resolve_replay_from(
                &projection,
                conversation.as_deref(),
                if compact_inline_tools {
                    // All tool data is inline. Only the conversation's answer
                    // owner is relevant to the new checkpoint.
                    projection["input"].as_array().map_or(0, Vec::len)
                } else {
                    turn_tool_replay
                        .as_ref()
                        .or(codex_inline_replay.as_ref())
                        .map_or(0, |history| history.current_turn_start)
                },
            )
        } else {
            bindings.resolve(&projection, conversation.as_deref())
        };
        let mut pinned = match resolution {
            Ok(pinned) => pinned,
            // Once a conversation can visit several providers, conflicting
            // known owners are not permission to route opaque state elsewhere.
            Err(())
                if (requires_owner && (!portable_reroutable || previous_response_required))
                    || codex_per_turn =>
            {
                return fail(StatusCode::CONFLICT, "routing_unknown_continuation");
            }
            Err(()) => None,
        };
        let original_owner = pinned;
        let previous_owner = original_owner.or(session_owner);
        let mut sealed_reasoning_owners = HashMap::new();
        if protocol == Protocol::Responses {
            if let Some(items) = original["input"].as_array() {
                for item in items {
                    if item["type"] == "reasoning" {
                        if let Some(enc) = item["encrypted_content"]
                            .as_str()
                            .filter(|text| !text.is_empty())
                        {
                            let key = continuation::hash("opaque", enc);
                            if let Some(&owner) = bindings
                                .opaque
                                .get(&key)
                                .filter(|&&owner| owner != usize::MAX)
                            {
                                sealed_reasoning_owners.insert(key, owner);
                            }
                        }
                    }
                }
            }
        } else if protocol == Protocol::Anthropic {
            if let Some(messages) = original["messages"].as_array() {
                for message in messages {
                    let Some(blocks) = message["content"].as_array() else {
                        continue;
                    };
                    for block in blocks {
                        if let Some(seal) = anthropic_block_seal(block) {
                            let key = continuation::hash("opaque", seal);
                            if let Some(&owner) = bindings
                                .opaque
                                .get(&key)
                                .filter(|&&owner| owner != usize::MAX)
                            {
                                sealed_reasoning_owners.insert(key, owner);
                            }
                        }
                    }
                }
            }
        }
        let known_owners = if protocol != Protocol::Responses {
            let mut owners = Vec::new();
            for &owner in bindings
                .sessions
                .values()
                .chain(bindings.calls.values())
                .chain(bindings.responses.values())
                .chain(bindings.opaque.values())
                .chain(bindings.items.values())
            {
                if owner != usize::MAX && !owners.contains(&owner) {
                    owners.push(owner);
                }
            }
            owners
        } else {
            Vec::new()
        };
        let mut affinity = None;
        let completed = conversation.as_ref().is_some_and(|key| {
            bindings
                .completed_sessions
                .contains(&continuation::hash("session", key))
        });
        // Self-heal uncompleted derived-session bindings (e.g., persisted from an earlier
        // build's speculative bind on an ambiguous failure) when the request carries no
        // continuation state that requires the prior upstream.
        let has_server_cursor = projection
            .get("previous_response_id")
            .is_some_and(|id| !id.is_null())
            || projection
                .get("conversation")
                .is_some_and(|id| !id.is_null());
        if !named_conversation
            && !completed
            && !requires_owner
            && !has_server_cursor
            && !has_tool_items
            && !opaque_state
            && !native_request
            && !is_compact
        {
            pinned = None;
        }
        let inline_new_turn = codex_inline_replay.as_ref().is_some_and(|history| {
            history.new_user_turn
                && (!per_turn_intent || !history.closed_tool_calls)
                && (completed || history.follows_interruption || per_turn_intent)
        });
        if (!is_compact || route_compaction)
            && (!opaque_state || compact_strip_opaque || per_turn_strip_opaque)
            && (inline_new_turn
                || compact_inline_tools
                || ((completed
                    || route_compaction
                    || (per_turn_intent && ends_with_user_message(planning_projection)))
                    && length::portable_ignoring(planning_projection, |item| {
                        // Codex sends inline browser context and non-opaque replay markers in both turns and summaries.
                        // Routed compaction and per-turn intent routing strip foreign encrypted reasoning items before switching targets.
                        (responses_replay
                            && (codex_replay::is_page_context(item)
                                || length::empty_reasoning(item)
                                || codex_replay::is_reasoning_preference(item)))
                            || ((route_compaction || per_turn_strip_opaque)
                                && item["type"] == "reasoning")
                    })))
        {
            match session.group.affinity.as_str() {
                "strict" if !route_compaction => {}
                "off" | "turn" => {
                    pinned = None;
                }
                _ => {
                    affinity = pinned.take();
                }
            }
        }
        // A stateless summary may use another member while its checkpoint resumes the answer session.
        let checkpoint_owner = if route_compaction && pinned.is_none() {
            original_owner
        } else {
            None
        };
        let prior_session_binding = conversation
            .as_deref()
            .and_then(|key| bindings.session_snapshot(key));
        let native_recovery_eligible = !has_server_cursor
            && !opaque_state
            && !is_compact
            && (inline_new_turn || ends_with_user_message(planning_projection));
        (
            pinned,
            affinity,
            checkpoint_owner,
            previous_owner,
            sealed_reasoning_owners,
            known_owners,
            bindings.last_input_tokens,
            closed_tool_turn,
            prior_session_binding,
            native_recovery_eligible,
        )
    };
    if let Some(forced) = parts.extensions.get::<native::ForcedTarget>() {
        if pinned.is_some_and(|index| index != forced.0) {
            return fail(StatusCode::CONFLICT, "routing_checkpoint_conflict");
        }
        pinned = Some(forced.0);
    }
    if checkpoint_owner.is_some_and(|index| !target_permitted(index)) {
        return policy_rejected();
    }
    if pinned.is_some_and(|index| !target_permitted(index)) {
        if portable_reroutable && parts.extensions.get::<native::ForcedTarget>().is_none() {
            pinned = None;
        } else {
            return policy_rejected();
        }
    }
    if affinity.is_some_and(|index| !target_permitted(index)) {
        affinity = None;
    }
    if pinned.is_some_and(|index| {
        session.targets.get(index).is_none_or(|target| {
            session.group.members.iter().any(|member| {
                target.matches_member(member) && session.group.off.contains(&member.id)
            })
        })
    }) {
        if portable_reroutable {
            pinned = None;
        } else {
            return fail(StatusCode::CONFLICT, "routing_continuation_target_disabled");
        }
    }
    let mut body = original.clone();
    let wire_app = match protocol {
        Protocol::Responses | Protocol::Chat => crate::app_config::AppType::Codex,
        Protocol::Anthropic => crate::app_config::AppType::Claude,
        Protocol::Gemini => crate::app_config::AppType::Gemini,
    };
    let inspection_app = consumer_app
        .and_then(|app| app.parse::<crate::app_config::AppType>().ok())
        .unwrap_or_else(|| wire_app.clone());
    let security_failure =
        |failed: Option<&FailedAttempt>,
         error: super::security::http_restoration::DlpForwardError| {
            if let Some(diag) = &diag {
                diag.record_error(
                    "dlp_inspect",
                    error.code(),
                    Some(error.failure_class()),
                    None,
                    Vec::new(),
                );
            }
            let response = error.into_routed_app_response(&wire_app);
            let code = if matches!(
                error,
                super::security::http_restoration::DlpForwardError::Blocked
            ) {
                error.client_message()
            } else {
                error.code()
            };
            emit_failure(failed, response.status(), code);
            trace.finish(response.status().as_u16(), trace::State::Failed);
            response
        };
    if let Some(diag) = &diag {
        diag.set_stage("dlp_inspect");
    }
    let tool_session_id =
        super::security::audit_session_id(&inspection_app, &parts.headers, &original);
    let dlp_request: Option<Arc<super::security::http_restoration::DlpHttpRequest>> = if external {
        None
    } else {
        match super::security::http_restoration::admit_routed_http_request(
            &state.restoration_gateway,
            &inspection_app,
            protocol,
            &endpoint,
            &mut body,
            &parts.headers,
        ) {
            Ok(super::security::http_restoration::RestorationAdmission::Admitted(request)) => {
                Some(Arc::from(request))
            }
            Ok(super::security::http_restoration::RestorationAdmission::Intercepted(response)) => {
                emit_failure(
                    None,
                    response.status(),
                    super::security::http_restoration::DlpForwardError::Blocked.client_message(),
                );
                trace.finish(response.status().as_u16(), trace::State::Failed);
                return response;
            }
            Ok(super::security::http_restoration::RestorationAdmission::Passthrough) => None,
            Err(super::ProxyError::DlpForward(error)) => {
                return security_failure(None, error);
            }
            Err(_) => return fail(StatusCode::BAD_REQUEST, "routing_inspection_failed"),
        }
    };
    let inspection = if external {
        super::security::inspect_external(&wire_app, &consumer, &mut body, &parts.headers)
    } else if dlp_request.is_none() {
        super::security::inspect_with_context(
            &inspection_app,
            &wire_app,
            "",
            None,
            &mut body,
            &parts.headers,
        )
    } else {
        Ok(None)
    };
    match inspection {
        Ok(Some(blocked)) => {
            emit_failure(
                None,
                blocked.status(),
                super::security::http_restoration::DlpForwardError::Blocked.client_message(),
            );
            trace.finish(blocked.status().as_u16(), trace::State::Failed);
            return blocked;
        }
        Err(_) => return fail(StatusCode::BAD_REQUEST, "routing_inspection_failed"),
        _ => {}
    }
    let canonical_projection =
        match super::group_forward::canonical_request(protocol, &body, &endpoint) {
            Ok(value) => {
                if protocol != Protocol::Responses
                    && opaque_state
                    && (per_turn_strip_opaque || compact_strip_opaque)
                    && value["_group_projection_incomplete"] == true
                {
                    strip_reasoning_projection(protocol, &body, &endpoint).unwrap_or(value)
                } else {
                    value
                }
            }
            Err(_) => return fail(StatusCode::BAD_REQUEST, "routing_invalid_input"),
        };
    let routing_body = match &dlp_request {
        Some(request) => match request.routing_projection(&canonical_projection) {
            Ok(body) => Some(body),
            Err(error) => {
                return security_failure(None, error);
            }
        },
        None => None,
    };
    let inspected_projection = routing_body
        .as_ref()
        .map(|(body, _owner)| body)
        .unwrap_or(&canonical_projection);
    let estimated_tokens = length::estimate(inspected_projection, &body);
    let has_images = request_has_images(protocol, &body, inspected_projection);
    let requested_effort =
        crate::services::intent_routing::rules::wire_effort(&body, protocol.format());
    let folder = crate::services::intent_routing::folders::declared(inspected_projection);
    let facts = crate::services::intent_routing::rules::Facts {
        tokens: estimated_tokens
            .map(|estimate| estimate.max(last_input_tokens))
            .or((last_input_tokens > 0).then_some(last_input_tokens)),
        images: has_images,
        effort: requested_effort.as_deref(),
        agent,
        compact: is_compact,
        at: chrono::Utc::now(),
        folder: &folder,
    };
    let paused = session
        .group
        .rules
        .iter()
        .filter(|rule| {
            rule.enabled
                && rule.pause
                && rule
                    .conditions
                    .as_ref()
                    .is_some_and(|conditions| conditions.matches(&facts))
        })
        .map(|rule| rule.target_member_id.as_str())
        .collect::<std::collections::HashSet<_>>();
    let is_paused =
        |index: usize| {
            session.targets.get(index).is_some_and(|target| {
                session.group.members.iter().any(|member| {
                    target.matches_member(member) && paused.contains(member.id.as_str())
                })
            })
        };
    if pinned.is_some_and(is_paused) {
        if length::portable(&projection) && !opaque_state && !native_request {
            pinned = None;
        } else {
            return fail(StatusCode::CONFLICT, "routing_continuation_target_paused");
        }
    }
    if affinity.is_some_and(is_paused) {
        affinity = None;
    }
    let classifier_candidates =
        crate::services::intent_routing::rules::classifier_candidates(&session.group, &facts);
    let classifier_permitted = group_policy.is_none_or(|policy| {
        session
            .group
            .classifier_target
            .as_ref()
            .is_some_and(|target| policy.allows(&target.provider_id, &target.model_id))
    });
    let skip_reason = if !session.group.uses_classifier() {
        Some("disabled")
    } else if inspected_projection["_group_projection_incomplete"] == true {
        Some("projection_incomplete")
    } else if desktop_purpose == Some(super::connections::desktop::Purpose::Probe) {
        Some("desktop_probe")
    } else if count_tokens {
        Some("count_tokens")
    } else if is_compact {
        Some("compaction")
    } else if pinned.is_some() {
        Some("pinned")
    } else if !classifier_permitted {
        Some("policy_denied")
    } else if classifier_candidates.is_empty() {
        Some("no_eligible_rules")
    } else {
        None
    };
    let (classified, matched_classification) = if let Some(reason) = skip_reason {
        if log_classification {
            super::request_diagnostics::emit_log(log::Level::Info, format!(
                "[Intent] classification trace_id={} agent={agent} classified=false outcome=skipped reason={reason}",
                trace.id
            ));
        }
        (None, None)
    } else {
        let text =
            classifier::extract_user_text(inspected_projection, responses_replay, closed_tool_turn);
        match (text, session.classifier.clone()) {
            (Ok(text), Some(provider)) => {
                let mut eligible = session.group.clone();
                eligible
                    .rules
                    .retain(|rule| classifier_candidates.contains(&rule.id));
                match classifier::trial_prepared(eligible, provider.clone(), text).await {
                    Ok(result) => {
                        let difficulty = (result.outcome == "matched")
                            .then(|| {
                                classifier::classification_difficulty(
                                    &session.group,
                                    result.intent_id.as_deref(),
                                )
                            })
                            .flatten();
                        let matched_classification =
                            (result.outcome == "matched").then_some((result.outcome, difficulty));
                        trace.classification(result.outcome, difficulty);
                        if let Some(telemetry) = result.telemetry {
                            let in_tok = telemetry
                                .usage
                                .as_ref()
                                .map(|u| u.input_tokens)
                                .unwrap_or(0);
                            let out_tok = telemetry
                                .usage
                                .as_ref()
                                .map(|u| u.output_tokens)
                                .unwrap_or(0);
                            if result.outcome == "matched" {
                                let difficulty_label = difficulty.unwrap_or("custom");
                                super::request_diagnostics::emit_log(log::Level::Info, format!(
                                    "[Intent] classification trace_id={} agent={agent} classified=true outcome=matched difficulty={difficulty_label} latency_ms={} status={} input_tokens={in_tok} output_tokens={out_tok}",
                                    trace.id,
                                    telemetry.latency_ms,
                                    telemetry.status
                                ));
                            } else if result.outcome == "no_match" {
                                super::request_diagnostics::emit_log(log::Level::Info, format!(
                                    "[Intent] classification trace_id={} agent={agent} classified=true outcome=no_match difficulty=none latency_ms={} status={} input_tokens={in_tok} output_tokens={out_tok}",
                                    trace.id,
                                    telemetry.latency_ms,
                                    telemetry.status
                                ));
                            } else {
                                super::request_diagnostics::emit_log(log::Level::Warn, format!(
                                    "[Intent] classification trace_id={} agent={agent} classified={} outcome={} reason={} latency_ms={} status={}",
                                    trace.id,
                                    telemetry.dispatched,
                                    result.outcome,
                                    telemetry.detail,
                                    telemetry.latency_ms,
                                    telemetry.status
                                ));
                            }
                            if !external && telemetry.dispatched {
                                let app_type = consumer_app.unwrap_or("codex");
                                let mut usage = telemetry.usage.unwrap_or_default();
                                normalize_usage_for_storage(app_type, &mut usage);
                                let status = if telemetry.status == 0 {
                                    502
                                } else {
                                    telemetry.status
                                };
                                let error_message = (status >= 300
                                    || result.outcome == "request_failed")
                                    .then(|| format!("classification_{}", result.outcome));
                                super::pi::usage::emit(super::pi::usage::Job {
                                    scope: Some(crate::services::usage_scope::UsageScope {
                                        kind: "auxiliary",
                                        subagent: None,
                                    }),
                                    classification: Some(super::usage::logger::Classification {
                                        outcome: result.outcome,
                                        difficulty,
                                    }),
                                    app_type,
                                    db: state.db.clone(),
                                    request_id: format!("{}:classifier", trace.id),
                                    provider_id:
                                        crate::services::routing_upstreams::execution_identity(
                                            &provider,
                                        )
                                        .to_owned(),
                                    request_model: telemetry.model,
                                    session_id: history_usage_session.clone(),
                                    usage,
                                    latency_ms: telemetry.latency_ms,
                                    status,
                                    streaming: false,
                                    error_message,
                                });
                            }
                        }
                        (
                            result.intent_id.or(result.timeout_rule_id),
                            matched_classification,
                        )
                    }
                    Err(_) => {
                        trace.classification("unavailable", None);
                        super::request_diagnostics::emit_log(log::Level::Warn, format!(
                            "[Intent] classification trace_id={} agent={agent} classified=false outcome=unavailable reason=classifier_unavailable",
                            trace.id
                        ));
                        (None, None)
                    }
                }
            }
            (Err(reason), _) => {
                let outcome = if reason == "input_limit" {
                    "input_limit"
                } else {
                    "no_user_text"
                };
                trace.classification(outcome, None);
                super::request_diagnostics::emit_log(log::Level::Info, format!(
                    "[Intent] classification trace_id={} agent={agent} classified=false outcome={outcome} reason={reason}",
                    trace.id
                ));
                (None, None)
            }
            (_, None) => {
                trace.classification("unavailable", None);
                super::request_diagnostics::emit_log(log::Level::Warn, format!(
                    "[Intent] classification trace_id={} agent={agent} classified=false outcome=unavailable reason=classifier_unavailable",
                    trace.id
                ));
                (None, None)
            }
        }
    };
    let (matched_rules, carried_classification) = match scoped.update(|bindings| {
        if pinned.is_some() {
            // A hard fallback can be held for routing without a classifier verdict.
            (bindings.held_rules.clone(), bindings.held_classification)
        } else {
            let rules = crate::services::intent_routing::rules::matching(
                &session.group,
                &facts,
                classified.as_deref(),
            );
            if checkpoint_owner.is_none() && !is_compact {
                bindings.held_rules = rules.clone();
                let classification_changed = bindings.held_classification != matched_classification;
                bindings.held_classification = matched_classification;
                if classification_changed {
                    bindings.persist();
                }
            }
            (rules, None)
        }
    }) {
        Ok(result) => result,
        Err(code) => return fail(StatusCode::SERVICE_UNAVAILABLE, code),
    };
    if skip_reason == Some("pinned") {
        if let Some((outcome, difficulty)) = carried_classification {
            trace.classification(outcome, difficulty);
        }
    }
    let approved = match session.group.plan_prepared(None) {
        Ok(p) => p
            .candidates
            .iter()
            .flat_map(|m| session.target_indices(m))
            .filter(|index| target_permitted(*index) && !is_paused(*index))
            .collect::<Vec<_>>(),
        Err(_) => return fail(StatusCode::BAD_REQUEST, "routing_invalid_plan"),
    };
    if approved.is_empty() && !paused.is_empty() {
        trace.step(trace::Kind::Paused, None, None);
        return fail(
            StatusCode::SERVICE_UNAVAILABLE,
            "routing_all_members_paused",
        );
    }
    let states = session
        .targets
        .iter()
        .map(|target| target.scheduling.snapshot())
        .collect::<Vec<_>>();
    let mut pool = session.bindings.lock().await;
    let mut candidates = if count_tokens {
        approved
    } else if pinned.is_none() {
        scheduling::arrange(
            session.group.routing,
            &approved,
            &states,
            &mut pool.pool,
            chrono::Utc::now().timestamp(),
        )
    } else {
        approved
    };
    drop(pool);
    if pinned.is_none() {
        // An account pool keeps its configured order, but spends another
        // account's known allowance before retrying an exhausted one.
        let now = chrono::Utc::now().timestamp();
        let mut pools = HashMap::<_, Vec<usize>>::new();
        for (at, index) in candidates.iter().enumerate() {
            if let Some(t) = session.targets.get(*index).filter(|t| t.official) {
                pools
                    .entry((&t.provider_id, &t.model, &t.fixed_effort))
                    .or_default()
                    .push(at);
            }
        }
        for positions in pools.into_values().filter(|p| p.len() > 1) {
            let mut pool = positions
                .iter()
                .map(|at| candidates[*at])
                .collect::<Vec<_>>();
            pool.sort_by_key(|index| {
                let target = &session.targets[*index];
                let exhausted = target.scheduling.exhausted(now);
                let first = target.effort.free != Some(true)
                    && target
                        .credentials
                        .as_ref()
                        .and_then(|c| c.quota_identity())
                        .is_some_and(|id| {
                            crate::services::quota_panel::credits(&id, exhausted)
                                == crate::services::quota_panel::CreditsMode::First
                        });
                if first {
                    -1
                } else {
                    i32::from(exhausted)
                }
            });
            for (at, index) in positions.into_iter().zip(pool) {
                candidates[at] = index;
            }
        }
    }
    let subscription_budget =
        if !count_tokens && pinned.is_none() && session.group.quota_order.is_some() {
            subscription_budget::filter_exhausted(
                &session,
                &mut candidates,
                &states,
                chrono::Utc::now().timestamp(),
            )
        } else {
            subscription_budget::FilteredBudget::default()
        };
    if subscription_budget.removed && candidates.is_empty() {
        return fail(
            StatusCode::TOO_MANY_REQUESTS,
            "routing_subscription_quota_exhausted",
        );
    }
    if pinned.is_none() && session.group.sink {
        scheduling::sink_last(&mut candidates, &states, chrono::Utc::now().timestamp());
    }
    let demoted = if !count_tokens {
        state
            .intent_runtime
            .protocol_variant_demoted
            .read()
            .ok()
            .map(|set| set.clone())
            .unwrap_or_default()
    } else {
        Default::default()
    };
    let now = chrono::Utc::now().timestamp();
    // When a temporary 502/failover pinned a conversation to a non-native
    // protocol fallback on the same provider/model/account, probe the native
    // protocol again on a new stateless user turn after its cooldown expires,
    // keeping the pinned fallback right behind it.
    let recover_native_variant = if native_recovery_eligible
        && !count_tokens
        && parts.extensions.get::<native::ForcedTarget>().is_none()
    {
        pinned.and_then(|index| {
            let current = session.targets.get(index)?;
            let current_proto = target_output_protocol(current);
            if current_proto == protocol {
                return None;
            }
            let current_quota = current
                .credentials
                .as_ref()
                .and_then(|c| c.quota_identity());
            candidates.iter().copied().find(|&candidate_index| {
                if candidate_index == index || states[candidate_index].cooling(now) {
                    return false;
                }
                let candidate = &session.targets[candidate_index];
                let candidate_proto = target_output_protocol(candidate);
                candidate_proto == protocol
                    && candidate.provider_id == current.provider_id
                    && candidate.model == current.model
                    && candidate.fixed_effort == current.fixed_effort
                    && candidate.official == current.official
                    && candidate.headers == current.headers
                    && candidate
                        .credentials
                        .as_ref()
                        .and_then(|c| c.quota_identity())
                        == current_quota
                    && !demoted.contains(&(
                        candidate.provider_id.clone(),
                        candidate.model.clone(),
                        candidate_proto.format(),
                    ))
            })
        })
    } else {
        None
    };
    let allow_protocol_recovery = recover_native_variant.is_some();
    let pinned_locked = pinned.is_some() && !allow_protocol_recovery;
    let pinned_trace_candidates = if let Some(index) = pinned {
        let mut planned = candidates;
        if let Some(position) = planned.iter().position(|candidate| *candidate == index) {
            planned.remove(position);
        }
        planned.insert(0, index);
        if let Some(native_index) = recover_native_variant {
            if let Some(position) = planned
                .iter()
                .position(|candidate| *candidate == native_index)
            {
                planned.remove(position);
            }
            planned.insert(0, native_index);
            candidates = vec![native_index, index];
        } else {
            candidates = vec![index];
        }
        Some(planned)
    } else {
        if let Some(index) = affinity {
            if let Some(at) = candidates.iter().position(|candidate| *candidate == index) {
                candidates.remove(at);
                candidates.insert(0, index);
            }
        }
        None
    };
    let mut overflowed = false;
    let mut overflow_tokens = None;
    let mut refused_models = std::collections::HashSet::new();
    if pinned.is_none() && !matched_rules.is_empty() {
        // A rule's ordered seats stay together ahead of the strategy's tail.
        let seats = matched_rules
            .iter()
            .filter_map(|id| session.group.rules.iter().find(|rule| &rule.id == id))
            .flat_map(|rule| {
                std::iter::once(&rule.target_member_id).chain(rule.fallback_member_ids.iter())
            });
        let mut first = Vec::new();
        for id in seats {
            if let Some(index) = session
                .group
                .members
                .iter()
                .find(|m| &m.id == id)
                .map(|m| session.target_indices(m))
            {
                for index in index {
                    if let Some(position) = candidates.iter().position(|i| *i == index) {
                        candidates.remove(position);
                        first.push(index);
                    }
                }
            }
        }
        first.append(&mut candidates);
        candidates = first;
    }
    if pinned.is_none() && candidates.len() > 1 {
        if let Some(tokens) = estimated_tokens {
            let roomy = candidates
                .iter()
                .copied()
                .filter(|index| {
                    session.targets[*index]
                        .effort
                        .context
                        .window()
                        .is_none_or(|window| tokens < window)
                })
                .collect::<Vec<_>>();
            if !roomy.is_empty() {
                // A too-small last resort can still tell the client to compact
                // when every roomy destination is rate-limited.
                let small = candidates
                    .iter()
                    .copied()
                    .filter(|index| !roomy.contains(index))
                    .collect::<Vec<_>>();
                candidates = roomy;
                candidates.extend(small);
            }
        }
    }
    if pinned.is_none() && !count_tokens {
        // Prefer a matching transport within each member's candidate run,
        // unless that (provider, model, protocol) was previously demoted.
        for variants in candidates.chunk_by_mut(|left, right| {
            let left = &session.targets[*left];
            let right = &session.targets[*right];
            left.provider_id == right.provider_id
                && left.model == right.model
                && left.fixed_effort == right.fixed_effort
        }) {
            variants.sort_by_key(|index| {
                let target = &session.targets[*index];
                let out = target_output_protocol(target);
                let is_demoted = demoted.contains(&(
                    target.provider_id.clone(),
                    target.model.clone(),
                    out.format(),
                ));
                (is_demoted, out != protocol)
            });
        }
        let now = chrono::Utc::now().timestamp();
        candidates.sort_by_key(|index| {
            let target = &session.targets[*index];
            let credits_last = target.effort.free != Some(true)
                && target
                    .credentials
                    .as_ref()
                    .and_then(|c| c.quota_identity())
                    .is_some_and(|id| {
                        crate::services::quota_panel::credits(&id, target.scheduling.exhausted(now))
                            == crate::services::quota_panel::CreditsMode::Last
                    });
            (states[*index].cooling(now), credits_last)
        });
    }
    if let Some(diag) = diag.as_ref().filter(|_| log_classification) {
        let rule = matched_rules
            .first()
            .and_then(|id| session.group.rules.iter().find(|rule| &rule.id == id));
        let rule_target = rule.and_then(|rule| {
            session
                .group
                .members
                .iter()
                .find(|member| member.id == rule.target_member_id)
                .map(|member| (member.provider_id.as_str(), member.model_id.as_str()))
        });
        let first_target = candidates
            .first()
            .and_then(|index| session.targets.get(*index))
            .map(|target| (target.provider_id.as_str(), target.model.as_str()));
        diag.record_route_plan(
            kind,
            rule.map(|rule| rule.id.as_str()),
            rule_target,
            first_target,
            candidates.len(),
            pinned.is_some(),
        );
    }
    trace.plan(
        pinned_trace_candidates
            .as_deref()
            .unwrap_or(&candidates)
            .iter()
            .filter_map(|index| session.targets.get(*index))
            .map(|target| state.intent_runtime.traces.candidate(target))
            .collect(),
        estimated_tokens,
    );
    if pinned.is_some() {
        trace.step(trace::Kind::Pinned, None, None);
    } else if affinity.is_some() {
        trace.step(trace::Kind::Affinity, None, None);
    }
    if !matched_rules.is_empty() {
        trace.step(trace::Kind::Rule, None, None);
    }
    if !paused.is_empty() {
        trace.step(trace::Kind::Paused, None, None);
    }
    if let Some(diag) = &diag {
        diag.set_stage("route_select");
    }
    let mut attempted = false;
    let mut credentials_unavailable = false;
    let mut connect_failed = false;
    let mut dlp_restore_unsupported = false;
    let mut conversion_rejected = false;
    let mut last_bad_request: Option<&'static str> = None;
    let retry_seconds = match session.group.patience {
        value if value < 0 => 0,
        0 => 60,
        value => u64::from(value as u16),
    };
    let mut attempts = candidates
        .into_iter()
        .enumerate()
        .collect::<std::collections::VecDeque<_>>();
    let mut transient: Vec<(usize, usize)> = Vec::new();
    let mut retry_deadline = None;
    let mut replay_recovery = replay_recovery::Recovery::default();
    let mut reset_deferred = std::collections::VecDeque::<(usize, usize, String)>::new();
    let mut reset_checked = std::collections::HashSet::<String>::new();
    let mut reset_confirmed = std::collections::HashSet::<String>::new();
    let mut budget_reset_unavailable = false;
    let mut speculative_bind: Option<usize> = None;
    let mut last_failed: Option<FailedAttempt> = None;
    let mut rejected_protocol_variants: Vec<(String, String, &'static str)> = Vec::new();
    let fail = |failed: Option<&FailedAttempt>, status: StatusCode, code: &'static str| {
        fail_with(failed, status, code, None)
    };
    'attempts: loop {
        if retry_deadline.is_some_and(|at| Instant::now() >= at) {
            if reset_deferred.is_empty() {
                break;
            }
            attempts.clear();
            transient.clear();
            retry_deadline = None;
        }
        if attempts.is_empty() && !transient.is_empty() && retry_seconds > 0 {
            let deadline = *retry_deadline
                .get_or_insert_with(|| Instant::now() + Duration::from_secs(retry_seconds));
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                continue;
            }
            let now = chrono::Utc::now().timestamp();
            let until_ready = transient
                .iter()
                .filter_map(|(_, index)| session.targets.get(*index))
                .map(|target| target.scheduling.rest_until().saturating_sub(now).max(0) as u64)
                .min()
                .unwrap_or(1);
            let pause = left.min(Duration::from_secs(until_ready.max(1)));
            tokio::time::sleep(pause).await;
            if Instant::now() >= deadline {
                continue;
            }
            trace.step(trace::Kind::Retry, None, None);
            let now = chrono::Utc::now().timestamp();
            transient.retain(|&(candidate, index)| {
                if session
                    .targets
                    .get(index)
                    .is_some_and(|target| target.scheduling.rest_until() <= now)
                {
                    attempts.push_back((candidate, index));
                    false
                } else {
                    true
                }
            });
            if attempts.is_empty() {
                continue;
            }
        }
        if attempts.is_empty() {
            if let Some((candidate, index, identity)) = reset_deferred.pop_front() {
                if reset_checked.insert(identity.clone())
                    && crate::services::quota_panel::auto_week(&identity).await
                {
                    reset_confirmed.insert(identity.clone());
                    if let Some(target) = session.targets.get(index) {
                        target.scheduling.reset_confirmed();
                    }
                }
                attempts.push_back((candidate, index));
            }
        }
        let Some((candidate, index)) = attempts.pop_front() else {
            break;
        };
        let Some(target) = session.targets.get(index) else {
            rollback_speculative_session(
                &scoped,
                conversation.as_deref(),
                &mut speculative_bind,
                prior_session_binding,
            );
            return fail(
                last_failed.as_ref(),
                StatusCode::BAD_REQUEST,
                "routing_invalid_target",
            );
        };
        let log_skip = |reason| {
            if let Some(diag) = &diag {
                diag.record_route_candidate_skipped(&target.provider_id, &target.model, reason);
            }
        };
        let retry_bad_request = session.group.enabled
            && pinned.is_none()
            && !count_tokens
            && compact.is_none()
            && (!attempts.is_empty() || !reset_deferred.is_empty());
        if refused_models.contains(&(target.provider_id.clone(), target.model.clone()))
            || overflow_tokens.is_some_and(|tokens| {
                target
                    .effort
                    .context
                    .window()
                    .is_some_and(|window| tokens >= window)
            })
        {
            trace.step(trace::Kind::Context, Some(candidate), None);
            log_skip("context_window");
            continue;
        }
        if has_images && target.effort.images == Some(false) {
            trace.step(trace::Kind::Images, Some(candidate), None);
            log_skip("images_unsupported");
            last_failed = Some(FailedAttempt {
                provider_id: target.provider_id.clone(),
                model: target.model.clone(),
                upstream_status: None,
            });
            if pinned.is_some() {
                return fail(
                    last_failed.as_ref(),
                    StatusCode::BAD_REQUEST,
                    "routing_target_does_not_support_images",
                );
            }
            continue;
        }
        let raw_output = target_output_protocol(target);
        let preferred_native = if protocol != raw_output
            && state
                .intent_runtime
                .native_protocol_preferred
                .read()
                .ok()
                .is_some_and(|set| {
                    set.contains(&(
                        target.provider_id.clone(),
                        target.model.clone(),
                        protocol.format(),
                    ))
                }) {
            sibling_native_target(target, protocol)
        } else {
            None
        };
        let output = if preferred_native.is_some() {
            protocol
        } else {
            raw_output
        };
        let has_alternate_protocol = !count_tokens
            && compact.is_none()
            && !pinned_locked
            && attempts.iter().any(|&(_, next_index)| {
                session.targets.get(next_index).is_some_and(|next| {
                    next.provider_id == target.provider_id
                        && next.model == target.model
                        && next.fixed_effort == target.fixed_effort
                        && target_output_protocol(next) != output
                })
            });
        let retry_protocol_variant =
            |status: u16| has_alternate_protocol && matches!(status, 400 | 404 | 405 | 410 | 422);
        let workbuddy_upstream = target
            .upstream
            .as_ref()
            .and_then(crate::services::subscription_provider::binding)
            .is_some_and(|binding| binding.provider.is_workbuddy());
        if count_tokens && (output != Protocol::Anthropic || workbuddy_upstream) {
            let Some(tokens) = estimated_tokens else {
                return fail(
                    None,
                    StatusCode::BAD_REQUEST,
                    "routing_token_estimate_unavailable",
                );
            };
            trace.finish(200, trace::State::Completed);
            return axum::Json(json!({"input_tokens":tokens})).into_response();
        }
        let official_conversion = target.official && protocol != Protocol::Responses;
        if target.official
            && !official_conversion
            && !compact.is_some_and(|c| c.native && c.operation == compaction::Operation::Legacy)
            && (body["stream"] != true || body["store"] != false)
        {
            last_failed = Some(FailedAttempt {
                provider_id: target.provider_id.clone(),
                model: target.model.clone(),
                upstream_status: None,
            });
            return fail(
                last_failed.as_ref(),
                StatusCode::BAD_REQUEST,
                "routing_official_requires_stream_and_store_false",
            );
        }
        if !count_tokens && target.effort.free != Some(true) {
            if let Some(identity) = target.credentials.as_ref().and_then(|c| c.quota_identity()) {
                let now = chrono::Utc::now().timestamp();
                let reset_only = subscription_budget.weekly_reset_only.contains(&index);
                if !reset_checked.contains(&identity)
                    && (reset_only || subscription_budget::weekly_reset_due(target, &identity, now))
                {
                    log_skip("weekly_quota_reset_pending");
                    reset_deferred.push_back((candidate, index, identity));
                    continue;
                }
                if reset_only && !reset_confirmed.contains(&identity) {
                    log_skip("weekly_quota_reset_unavailable");
                    budget_reset_unavailable = true;
                    continue;
                }
                if crate::services::quota_panel::credits(
                    &identity,
                    target.scheduling.exhausted(now),
                ) == crate::services::quota_panel::CreditsMode::Off
                {
                    log_skip("credits_disabled");
                    continue;
                }
            }
        }
        let reject_mask = |speculative_bind: &mut _, error| {
            rollback_speculative_session(
                &scoped,
                conversation.as_deref(),
                speculative_bind,
                prior_session_binding,
            );
            security_failure(
                Some(&FailedAttempt {
                    provider_id: target.provider_id.clone(),
                    model: target.model.clone(),
                    upstream_status: None,
                }),
                error,
            )
        };
        let one_way = dlp_request
            .as_deref()
            .filter(|_| {
                (target.official && (target.upstream.is_none() || official_conversion))
                    || target
                        .upstream
                        .as_ref()
                        .is_some_and(super::native_subscription::specialized)
            })
            .map(|request| super::security::http_restoration::TransportMask {
                request,
                provider: &target.provider_id,
            });
        let (mut selected_body, source_owner) = if let Some(mask) = one_way {
            match mask.project(protocol, &original) {
                Ok((body, owner)) => (body, Some(owner)),
                Err(error) => return reject_mask(&mut speculative_bind, error),
            }
        } else {
            (body.clone(), None)
        };
        let restore = dlp_request.as_ref().filter(|_| one_way.is_none());
        // Native Gemini selects its exact model in the URL, not in JSON.
        if protocol != Protocol::Gemini {
            selected_body["model"] = Value::String(target.model.clone());
        }
        if protocol == Protocol::Responses && output == Protocol::Chat {
            if let Some(tier) = selected_body["service_tier"].as_str().and_then(|asked| {
                crate::services::intent_routing::speed::fallback_tier(
                    target.effort.service_tiers.as_deref(),
                    &target.model,
                    asked,
                )
            }) {
                selected_body["service_tier"] = Value::String(tier.into());
            }
        }
        let payload = match super::pi::json::encode_redacted(&bytes, &original, &selected_body) {
            Ok(payload) => payload,
            Err(_) => {
                rollback_speculative_session(
                    &scoped,
                    conversation.as_deref(),
                    &mut speculative_bind,
                    prior_session_binding,
                );
                last_failed = Some(FailedAttempt {
                    provider_id: target.provider_id.clone(),
                    model: target.model.clone(),
                    upstream_status: None,
                });
                return fail(
                    last_failed.as_ref(),
                    StatusCode::BAD_REQUEST,
                    "routing_unsafe_payload_edit",
                );
            }
        };
        drop(selected_body);
        drop(source_owner);
        let payload = if count_tokens {
            payload
        } else {
            let rule_effort = matched_rules
                .iter()
                .filter_map(|id| session.group.rules.iter().find(|rule| &rule.id == id))
                .find(|rule| {
                    !rule.use_effort.is_empty()
                        && session.group.members.iter().any(|member| {
                            target.matches_member(member)
                                && (member.id == rule.target_member_id
                                    || rule.fallback_member_ids.contains(&member.id))
                        })
                })
                .map(|rule| rule.use_effort.as_str());
            match crate::services::intent_routing::effort::adapt_member_wire(
                &payload,
                protocol.format(),
                &target.effort,
                target.fixed_effort.as_deref().or(rule_effort),
            ) {
                Ok(payload) => payload,
                Err(code) => {
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: None,
                    });
                    if pinned.is_none() {
                        last_bad_request = Some(code);
                        log_skip(code);
                        continue;
                    }
                    rollback_speculative_session(
                        &scoped,
                        conversation.as_deref(),
                        &mut speculative_bind,
                        prior_session_binding,
                    );
                    return fail(last_failed.as_ref(), StatusCode::BAD_REQUEST, code);
                }
            }
        };
        let payload = if protocol == Protocol::Responses {
            if compact_strip_opaque || per_turn_strip_opaque || !sealed_reasoning_owners.is_empty()
            {
                replay_recovery::strip_encrypted_reasoning_wire_if(&payload, |item| {
                    if compact_strip_opaque && checkpoint_owner != Some(index) {
                        return true;
                    }
                    let owner = item["encrypted_content"].as_str().and_then(|enc| {
                        sealed_reasoning_owners
                            .get(&continuation::hash("opaque", enc))
                            .copied()
                    });
                    owner.is_some_and(|o| o != index)
                        || (per_turn_strip_opaque
                            && owner.is_none()
                            && previous_owner.is_some_and(|prev| prev != index))
                })
                .unwrap_or(payload)
            } else {
                payload
            }
        } else if protocol == Protocol::Anthropic {
            if compact_strip_opaque
                || per_turn_strip_opaque
                || !sealed_reasoning_owners.is_empty()
                || (pinned.is_none() && known_owners.iter().any(|&owner| owner != index))
            {
                strip_anthropic_thinking_if(&payload, |block| {
                    if compact_strip_opaque && checkpoint_owner != Some(index) {
                        return true;
                    }
                    let owner = anthropic_block_seal(block).and_then(|seal| {
                        sealed_reasoning_owners
                            .get(&continuation::hash("opaque", seal))
                            .copied()
                    });
                    owner.is_some_and(|o| o != index)
                        || (owner.is_none()
                            && pinned.is_none()
                            && (previous_owner.is_some_and(|prev| prev != index)
                                || known_owners.iter().any(|&o| o != index)))
                })
                .unwrap_or(payload)
            } else {
                payload
            }
        } else if (compact_strip_opaque && checkpoint_owner != Some(index))
            || (pinned.is_none()
                && (known_owners.iter().any(|&owner| owner != index)
                    || (per_turn_strip_opaque && previous_owner.is_some_and(|prev| prev != index))))
        {
            strip_foreign_opaque_reasoning(protocol, &payload).unwrap_or(payload)
        } else {
            payload
        };
        let payload = if official_conversion {
            match official_bridge::request_wire(
                &payload,
                protocol,
                &endpoint,
                &target.model,
                &scoped.official,
                index,
                matches!(agent, "workbuddy" | "workbuddy-ai"),
            ) {
                Ok(payload) => payload,
                Err(err) => {
                    log::warn!(
                        "[Intent] Conversion rejected: agent={agent} from={protocol:?} to={output:?} official=true specialized=false reason={}",
                        conversion_failure_reason(&err)
                    );
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: None,
                    });
                    if pinned.is_none() {
                        conversion_rejected = true;
                        log_skip("request_conversion_failed");
                        continue;
                    }
                    rollback_speculative_session(
                        &scoped,
                        conversation.as_deref(),
                        &mut speculative_bind,
                        prior_session_binding,
                    );
                    return fail(
                        last_failed.as_ref(),
                        StatusCode::BAD_REQUEST,
                        "routing_request_conversion_failed",
                    );
                }
            }
        } else {
            payload
        };
        if restore.is_some() && (target.upstream.is_none() || official_conversion) {
            last_failed = Some(FailedAttempt {
                provider_id: target.provider_id.clone(),
                model: target.model.clone(),
                upstream_status: None,
            });
            if pinned.is_none() {
                dlp_restore_unsupported = true;
                log_skip("dlp_restore_unsupported");
                continue;
            }
            rollback_speculative_session(
                &scoped,
                conversation.as_deref(),
                &mut speculative_bind,
                prior_session_binding,
            );
            return security_failure(
                last_failed.as_ref(),
                super::security::http_restoration::DlpForwardError::RestoreUnsupported,
            );
        }
        let resolved_subscription = if let Some(provider) = target
            .upstream
            .as_ref()
            .filter(|p| crate::services::subscription_provider::binding(p).is_some())
        {
            match tokio::time::timeout(
                Duration::from_secs(30),
                crate::services::subscription_provider::resolve(
                    provider,
                    state.app_handle.as_ref(),
                ),
            )
            .await
            {
                Ok(Ok(provider)) => Some(provider),
                _ => {
                    credentials_unavailable = true;
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: Some(401),
                    });
                    if pinned.is_none() {
                        trace.step(trace::Kind::Rejected, Some(candidate), Some(401));
                        log_skip("account_changed_or_expired");
                        continue;
                    }
                    return fail(
                        last_failed.as_ref(),
                        StatusCode::UNAUTHORIZED,
                        "routing_account_changed_or_expired",
                    );
                }
            }
        } else {
            None
        };
        let resolved_transport = match resolved_subscription
            .as_ref()
            .map(|provider| {
                crate::services::intent_routing::execution::static_transport(
                    provider,
                    &target.model,
                )
            })
            .transpose()
        {
            Ok(value) => value,
            Err(_) => {
                credentials_unavailable = true;
                last_failed = Some(FailedAttempt {
                    provider_id: target.provider_id.clone(),
                    model: target.model.clone(),
                    upstream_status: Some(401),
                });
                if pinned.is_none() {
                    log_skip("account_transport_unavailable");
                    continue;
                }
                return fail(
                    last_failed.as_ref(),
                    StatusCode::UNAUTHORIZED,
                    "routing_account_unavailable",
                );
            }
        };
        let mut headers = resolved_transport
            .as_ref()
            .map(|(_, headers)| headers.clone())
            .unwrap_or_else(|| target.headers.clone());
        if target.official && crate::codex_client::apply_identity(&mut headers).is_err() {
            rollback_speculative_session(
                &scoped,
                conversation.as_deref(),
                &mut speculative_bind,
                prior_session_binding,
            );
            last_failed = Some(FailedAttempt {
                provider_id: target.provider_id.clone(),
                model: target.model.clone(),
                upstream_status: None,
            });
            return fail(
                last_failed.as_ref(),
                StatusCode::BAD_GATEWAY,
                "routing_client_identity_unavailable",
            );
        }
        if refresh_credentials {
            if let Some(credentials) = &target.credentials {
                let refreshed =
                    tokio::time::timeout(Duration::from_secs(30), credentials.token()).await;
                let Ok(Some(token)) = refreshed else {
                    credentials_unavailable = true;
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: Some(401),
                    });
                    if pinned.is_none() {
                        log_skip("account_credentials_unavailable");
                        continue;
                    }
                    rollback_speculative_session(
                        &scoped,
                        conversation.as_deref(),
                        &mut speculative_bind,
                        prior_session_binding,
                    );
                    return fail(
                        last_failed.as_ref(),
                        StatusCode::UNAUTHORIZED,
                        "routing_account_changed_or_expired",
                    );
                };
                let Ok(value) = http::HeaderValue::from_str(&format!("Bearer {token}")) else {
                    credentials_unavailable = true;
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: Some(401),
                    });
                    if pinned.is_none() {
                        log_skip("account_credentials_unavailable");
                        continue;
                    }
                    rollback_speculative_session(
                        &scoped,
                        conversation.as_deref(),
                        &mut speculative_bind,
                        prior_session_binding,
                    );
                    return fail(
                        last_failed.as_ref(),
                        StatusCode::UNAUTHORIZED,
                        "routing_account_unavailable",
                    );
                };
                headers.insert(header::AUTHORIZATION, value);
            }
        }
        super::protocol_bridge::copy_caller_headers(output, &parts.headers, &mut headers);
        headers.insert(
            header::CONTENT_TYPE,
            http::HeaderValue::from_static("application/json"),
        );
        headers.insert(
            header::ACCEPT_ENCODING,
            http::HeaderValue::from_static("identity"),
        );
        if official_conversion {
            headers.insert(
                header::ACCEPT,
                http::HeaderValue::from_static("text/event-stream"),
            );
        }
        // Once dispatched, a named conversation cannot move after an ambiguous failure.
        if let Some(key) = conversation
            .as_ref()
            .filter(|_| named_conversation && !count_tokens && checkpoint_owner.is_none())
        {
            if let Err(code) = scoped.update(|bindings| bindings.bind_session(key, index)) {
                last_failed = Some(FailedAttempt {
                    provider_id: target.provider_id.clone(),
                    model: target.model.clone(),
                    upstream_status: None,
                });
                return fail(last_failed.as_ref(), StatusCode::SERVICE_UNAVAILABLE, code);
            }
            speculative_bind = Some(index);
        }
        if let Some(selected) = parts.extensions.get::<native::CheckpointTarget>() {
            let Ok(mut selected) = selected.0.write() else {
                rollback_speculative_session(
                    &scoped,
                    conversation.as_deref(),
                    &mut speculative_bind,
                    prior_session_binding,
                );
                last_failed = Some(FailedAttempt {
                    provider_id: target.provider_id.clone(),
                    model: target.model.clone(),
                    upstream_status: None,
                });
                return fail(
                    last_failed.as_ref(),
                    StatusCode::SERVICE_UNAVAILABLE,
                    "routing_state_unavailable",
                );
            };
            *selected = Some(checkpoint_owner.unwrap_or(index));
        }
        attempted = true;
        trace.observe_account(candidate, &target.scheduling);
        trace.step(trace::Kind::Attempt, Some(candidate), None);
        if let Some(diag) = &diag {
            diag.set_route_target(
                Some(&target.provider_id),
                Some(&target.model),
                Some(protocol_pair_label(protocol, output)),
            );
            diag.record_attempt();
            diag.set_stage("upstream_send");
        }
        if one_way.is_some() {
            let reason = if target.official {
                "managed_official_one_way"
            } else {
                "subscription_transport_one_way"
            };
            log::warn!("[DLP] routed_mask reason={reason} agent={agent}");
        }
        let attempt_started = Instant::now();
        let first_content_deadline = (streaming
            && session.group.first_token > 0
            && !attempts.is_empty()
            && pinned.is_none())
        .then(|| attempt_started + Duration::from_secs(u64::from(session.group.first_token)));
        let attempt_deadline = first_content_deadline
            .into_iter()
            .chain(retry_deadline)
            .min();
        let specialized = resolved_subscription
            .as_ref()
            .is_some_and(super::native_subscription::specialized);
        let transport_client = || {
            if one_way.is_some() {
                super::http_client::get_forwarding_without_redirects()
                    .map_err(|_| super::security::http_restoration::DlpForwardError::Unavailable)
            } else {
                Ok(session.resolve_client())
            }
        };
        let mut internal_chat_usage = None;
        let local_failure = restore.map(|_| LocalFailure::default());
        let response = if restore.is_some()
            || specialized
            || (protocol != output && !official_conversion)
        {
            let Some(upstream) = resolved_subscription
                .as_ref()
                .or(preferred_native.as_ref().map(|(_, u)| u))
                .or(target.upstream.as_ref())
            else {
                rollback_speculative_session(
                    &scoped,
                    conversation.as_deref(),
                    &mut speculative_bind,
                    prior_session_binding,
                );
                last_failed = Some(FailedAttempt {
                    provider_id: target.provider_id.clone(),
                    model: target.model.clone(),
                    upstream_status: None,
                });
                return fail(
                    last_failed.as_ref(),
                    StatusCode::BAD_GATEWAY,
                    "routing_conversion_misconfigured",
                );
            };
            let mut bridge_body = match super::pi::json::parse(&payload) {
                Ok(body) => body,
                Err(_) => {
                    rollback_speculative_session(
                        &scoped,
                        conversation.as_deref(),
                        &mut speculative_bind,
                        prior_session_binding,
                    );
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: None,
                    });
                    return fail(
                        last_failed.as_ref(),
                        StatusCode::BAD_REQUEST,
                        "routing_invalid_json",
                    );
                }
            };
            bridge_body["model"] = Value::String(target.model.clone());
            if matches!(agent, "workbuddy" | "workbuddy-ai")
                && protocol == Protocol::Chat
                && protocol != output
            {
                super::workbuddy::normalize_chat_for_conversion(&mut bridge_body);
            }
            // Protocol helpers see only allowed caller protocol metadata, never caller credentials.
            let mut caller_headers = http::HeaderMap::new();
            super::protocol_bridge::copy_caller_headers(
                protocol,
                &parts.headers,
                &mut caller_headers,
            );
            let mut observation_extensions = parts.extensions.clone();
            if let (Some(request), Some(signal)) = (restore, &local_failure) {
                observation_extensions.insert(super::group_forward::RoutedRestoration {
                    failure: signal.clone(),
                    request: request.clone(),
                    actor: agent,
                    gateway: state.restoration_gateway.clone(),
                });
            }
            observation_extensions.insert(super::tool_observation::mount::ClientToolSession(
                tool_session_id.clone(),
            ));
            if !external {
                observation_extensions.insert(
                    super::tool_observation::mount::ClientToolObservation(
                        consumer_app.unwrap_or("codex"),
                    ),
                );
            }
            let forward = async {
                if specialized {
                    return super::native_subscription::forward(
                        upstream,
                        protocol,
                        &bridge_body,
                        &endpoint,
                        &caller_headers,
                        conversation.as_deref(),
                        scoped.shadow.clone(),
                        scoped.history.clone(),
                        transport_client().map_err(super::ProxyError::DlpForward)?,
                        state.app_handle.as_ref(),
                        one_way,
                    )
                    .await;
                }
                Box::pin(super::group_forward::forward(
                    &state,
                    protocol,
                    upstream,
                    &parts.method,
                    &endpoint,
                    &bridge_body,
                    &caller_headers,
                    &observation_extensions,
                    conversation.as_deref(),
                    scoped.history.clone(),
                    scoped.shadow.clone(),
                ))
                .await
            };
            let forwarded = match wait_for_attempt(attempt_deadline, forward).await {
                Ok(result) => result,
                Err(AttemptWait::Deadline) => {
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: None,
                    });
                    if let Some(diag) = &diag {
                        diag.record_retry("first_token_timeout", None, &[]);
                    }
                    if retry_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                        if let Some(diag) = &diag {
                            diag.record_error(
                                "upstream_send",
                                "routing_first_token_timeout",
                                Some("first_token_timeout"),
                                None,
                                Vec::new(),
                            );
                        }
                        break;
                    }
                    trace.step(trace::Kind::FirstTokenTimeout, Some(candidate), None);
                    continue;
                }
            };
            let record_retryable_rejection = |transient: &mut Vec<(usize, usize)>, status: u16| {
                if let Some(diag) = &diag {
                    let reason = if retry_protocol_variant(status) {
                        "protocol_variant_fallback"
                    } else {
                        "upstream_failover"
                    };
                    diag.record_retry(reason, Some(status), &[]);
                }
                if status == 429 {
                    target
                        .scheduling
                        .rate_limited(chrono::Utc::now().timestamp());
                }
                if failover_status(status) {
                    target
                        .scheduling
                        .failed(&http::HeaderMap::new(), chrono::Utc::now().timestamp());
                }
                trace.observe_account(candidate, &target.scheduling);
                trace.step(trace::Kind::Rejected, Some(candidate), Some(status));
                if matches!(status, 429 | 500 | 502 | 503 | 504) {
                    transient.push((candidate, index));
                }
            };
            let retry_converted = |status, body: &[u8]| {
                (status == 400 && retry_bad_request)
                    || retry_protocol_variant(status)
                    || retry_converted_rejection(
                        upstream,
                        status,
                        body,
                        if allow_protocol_recovery {
                            None
                        } else {
                            pinned
                        },
                        !attempts.is_empty(),
                    )
            };
            match forwarded {
                Ok(response) => response,
                Err(super::ProxyError::DlpForward(error)) => {
                    rollback_speculative_session(
                        &scoped,
                        conversation.as_deref(),
                        &mut speculative_bind,
                        prior_session_binding,
                    );
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: None,
                    });
                    return security_failure(last_failed.as_ref(), error);
                }
                Err(super::ProxyError::UpstreamError {
                    status,
                    body: error_body,
                }) if length::overflow(status, error_body.as_deref().unwrap_or("").as_bytes()) => {
                    trace.step(trace::Kind::Context, Some(candidate), Some(status));
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: Some(status),
                    });
                    if pinned.is_some() {
                        rollback_speculative_session(
                            &scoped,
                            conversation.as_deref(),
                            &mut speculative_bind,
                            prior_session_binding,
                        );
                        return fail(
                            last_failed.as_ref(),
                            StatusCode::BAD_REQUEST,
                            "context_length_exceeded",
                        );
                    }
                    overflowed = true;
                    overflow_tokens = if status == 413 {
                        None
                    } else {
                        estimated_tokens
                    };
                    refused_models.insert((target.provider_id.clone(), target.model.clone()));
                    continue;
                }
                Err(super::ProxyError::UpstreamError { status, body })
                    if protocol != output
                        && !specialized
                        && matches!(status, 400 | 404 | 410 | 422 | 500 | 502 | 503 | 504)
                        && sibling_native_target(target, protocol).is_some() =>
                {
                    let sibling = sibling_native_target(target, protocol);
                    let fallback_result = if let Some((native_url, native_upstream)) = sibling {
                        if dlp_request.is_some() {
                            Box::pin(super::group_forward::forward(
                                &state,
                                protocol,
                                &native_upstream,
                                &parts.method,
                                &endpoint,
                                &bridge_body,
                                &caller_headers,
                                &observation_extensions,
                                conversation.as_deref(),
                                scoped.history.clone(),
                                scoped.shadow.clone(),
                            ))
                            .await
                            .ok()
                            .filter(|r| r.status().is_success())
                        } else {
                            let mut native_headers = headers.clone();
                            super::protocol_bridge::copy_caller_headers(
                                protocol,
                                &parts.headers,
                                &mut native_headers,
                            );
                            let req = session
                                .resolve_client()
                                .post(native_url)
                                .headers(native_headers)
                                .body(payload.clone());
                            super::http_client::send_routed(req, streaming)
                                .await
                                .ok()
                                .map(super::hyper_client::ProxyResponse::Reqwest)
                                .filter(|r| r.status().is_success())
                        }
                    } else {
                        None
                    };
                    if let Some(resp) = fallback_result {
                        if let Ok(mut set) = state.intent_runtime.native_protocol_preferred.write()
                        {
                            set.insert((
                                target.provider_id.clone(),
                                target.model.clone(),
                                protocol.format(),
                            ));
                        }
                        resp
                    } else {
                        let bytes = body.as_deref().unwrap_or_default().as_bytes();
                        last_failed = Some(FailedAttempt {
                            provider_id: target.provider_id.clone(),
                            model: target.model.clone(),
                            upstream_status: Some(status),
                        });
                        if retry_converted(status, bytes) {
                            if retry_protocol_variant(status) {
                                rejected_protocol_variants.push((
                                    target.provider_id.clone(),
                                    target.model.clone(),
                                    output.format(),
                                ));
                            }
                            record_retryable_rejection(&mut transient, status);
                            continue;
                        }
                        let code =
                            super::native_subscription::rejection_code(upstream, status, bytes)
                                .unwrap_or_else(|| {
                                    super::protocol_bridge::grok::rejection_code(bytes)
                                });
                        let hints = super::protocol_bridge::grok::rejection_hints(bytes);
                        if let Some(diag) = &diag {
                            diag.record_error(
                                "upstream_rejected",
                                code,
                                None,
                                Some(status),
                                hints.clone(),
                            );
                        }
                        log::warn!(
                            "[Intent] Upstream rejected converted call: status={status}, code={code}, hints={hints:?}"
                        );
                        rollback_speculative_session(
                            &scoped,
                            conversation.as_deref(),
                            &mut speculative_bind,
                            prior_session_binding,
                        );
                        return fail(
                            last_failed.as_ref(),
                            StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
                            code,
                        );
                    }
                }
                Err(super::ProxyError::UpstreamError { status, ref body })
                    if retry_converted(status, body.as_deref().unwrap_or_default().as_bytes()) =>
                {
                    if retry_protocol_variant(status) {
                        rejected_protocol_variants.push((
                            target.provider_id.clone(),
                            target.model.clone(),
                            output.format(),
                        ));
                    }
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: Some(status),
                    });
                    record_retryable_rejection(&mut transient, status);
                    continue;
                }
                Err(super::ProxyError::SafeUpstream(error))
                    if (error.status() == StatusCode::BAD_REQUEST && retry_bad_request)
                        || retry_protocol_variant(error.status().as_u16())
                        || (!pinned_locked && failover_status(error.status().as_u16())) =>
                {
                    let status = error.status().as_u16();
                    if retry_protocol_variant(status) {
                        rejected_protocol_variants.push((
                            target.provider_id.clone(),
                            target.model.clone(),
                            output.format(),
                        ));
                    }
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: Some(status),
                    });
                    if let Some(diag) = &diag {
                        diag.record_retry(
                            if retry_protocol_variant(status) {
                                "protocol_variant_fallback"
                            } else {
                                "safe_upstream_failover"
                            },
                            Some(status),
                            &[],
                        );
                    }
                    log::warn!(
                        "[Intent] SafeUpstream rejected converted call (will failover): agent={agent} {error}"
                    );
                    record_retryable_rejection(&mut transient, status);
                    continue;
                }
                Err(ref err @ super::ProxyError::InvalidRequest(_)) => {
                    let reason = conversion_failure_reason(err);
                    if has_alternate_protocol
                        && matches!(
                            reason,
                            "invalid_gemini_model" | "unsupported_protocol_content"
                        )
                    {
                        rejected_protocol_variants.push((
                            target.provider_id.clone(),
                            target.model.clone(),
                            output.format(),
                        ));
                        trace.step(trace::Kind::Rejected, Some(candidate), None);
                        if let Some(diag) = &diag {
                            diag.record_retry("protocol_variant_fallback", None, &[]);
                        }
                        last_failed = Some(FailedAttempt {
                            provider_id: target.provider_id.clone(),
                            model: target.model.clone(),
                            upstream_status: None,
                        });
                        continue;
                    }
                    if let Some(diag) = &diag {
                        diag.record_error(
                            "req_convert",
                            "routing_request_conversion_failed",
                            Some(reason),
                            None,
                            Vec::new(),
                        );
                    }
                    log::warn!(
                        "[Intent] Conversion rejected: agent={agent} from={protocol:?} to={output:?} official=false specialized={specialized} reason={reason}"
                    );
                    rollback_speculative_session(
                        &scoped,
                        conversation.as_deref(),
                        &mut speculative_bind,
                        prior_session_binding,
                    );
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: None,
                    });
                    return fail(
                        last_failed.as_ref(),
                        StatusCode::BAD_REQUEST,
                        "routing_request_conversion_failed",
                    );
                }
                Err(super::ProxyError::TransformError(_)) => {
                    if let Some(diag) = &diag {
                        diag.record_error(
                            "resp_convert",
                            "routing_response_conversion_failed",
                            Some("transform_error"),
                            None,
                            Vec::new(),
                        );
                    }
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: None,
                    });
                    return fail(
                        last_failed.as_ref(),
                        StatusCode::BAD_GATEWAY,
                        "routing_response_conversion_failed",
                    );
                }
                Err(super::ProxyError::ConfigError(_)) => {
                    if let Some(diag) = &diag {
                        diag.record_error(
                            "req_convert",
                            "routing_conversion_misconfigured",
                            Some("config_error"),
                            None,
                            Vec::new(),
                        );
                    }
                    rollback_speculative_session(
                        &scoped,
                        conversation.as_deref(),
                        &mut speculative_bind,
                        prior_session_binding,
                    );
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: None,
                    });
                    return fail(
                        last_failed.as_ref(),
                        StatusCode::BAD_GATEWAY,
                        "routing_conversion_misconfigured",
                    );
                }
                Err(super::ProxyError::UpstreamError { status, body }) => {
                    // Classify only into fixed codes. Never log or return the body.
                    let bytes = body.as_deref().unwrap_or_default().as_bytes();
                    let code = super::native_subscription::rejection_code(upstream, status, bytes)
                        .unwrap_or_else(|| super::protocol_bridge::grok::rejection_code(bytes));
                    let hints = super::protocol_bridge::grok::rejection_hints(bytes);
                    if let Some(diag) = &diag {
                        diag.record_error(
                            "upstream_rejected",
                            code,
                            None,
                            Some(status),
                            hints.clone(),
                        );
                    }
                    log::warn!(
                        "[Intent] Upstream rejected converted call: status={status}, code={code}, hints={hints:?}"
                    );
                    rollback_speculative_session(
                        &scoped,
                        conversation.as_deref(),
                        &mut speculative_bind,
                        prior_session_binding,
                    );
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: Some(status),
                    });
                    return fail(
                        last_failed.as_ref(),
                        StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
                        code,
                    );
                }
                Err(super::ProxyError::SafeUpstream(error)) => {
                    let status = error.status().as_u16();
                    if let Some(diag) = &diag {
                        diag.record_error(
                            "upstream_rejected",
                            "upstream_error",
                            Some(error.reason()),
                            Some(status),
                            Vec::new(),
                        );
                    }
                    log::warn!(
                        "[Intent] SafeUpstream rejected converted call: agent={agent} {error}"
                    );
                    rollback_speculative_session(
                        &scoped,
                        conversation.as_deref(),
                        &mut speculative_bind,
                        prior_session_binding,
                    );
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: Some(status),
                    });
                    emit_failure(last_failed.as_ref(), error.status(), "upstream_error");
                    trace.finish(status, trace::State::Failed);
                    return error.to_response();
                }
                Err(ref err) if is_connect_failed(err) && !pinned_locked => {
                    connect_failed = true;
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: None,
                    });
                    if let Some(diag) = &diag {
                        diag.record_retry("connect_failed", Some(502), &[]);
                    }
                    trace.step(trace::Kind::Rejected, Some(candidate), Some(502));
                    continue 'attempts;
                }
                Err(ref err) => {
                    if is_connect_failed(err) {
                        rollback_speculative_session(
                            &scoped,
                            conversation.as_deref(),
                            &mut speculative_bind,
                            prior_session_binding,
                        );
                    }
                    if let Some(diag) = &diag {
                        let (_, detail) =
                            super::request_diagnostics::classify_proxy_error_detail(err);
                        diag.record_error(
                            "upstream_send",
                            "routing_upstream_connection_failed",
                            Some(detail),
                            None,
                            Vec::new(),
                        );
                    }
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: None,
                    });
                    return fail_with(
                        last_failed.as_ref(),
                        StatusCode::BAD_GATEWAY,
                        "routing_upstream_connection_failed",
                        trace::FailureReason::from_dispatch(err),
                    );
                }
            }
        } else {
            let mut url = match resolved_transport.as_ref() {
                Some((url, _)) => match reqwest::Url::parse(url) {
                    Ok(url) => url,
                    Err(_) => {
                        rollback_speculative_session(
                            &scoped,
                            conversation.as_deref(),
                            &mut speculative_bind,
                            prior_session_binding,
                        );
                        last_failed = Some(FailedAttempt {
                            provider_id: target.provider_id.clone(),
                            model: target.model.clone(),
                            upstream_status: None,
                        });
                        return fail(
                            last_failed.as_ref(),
                            StatusCode::BAD_GATEWAY,
                            "routing_upstream_connection_failed",
                        );
                    }
                },
                None => preferred_native
                    .as_ref()
                    .map(|(url, _)| url.clone())
                    .unwrap_or_else(|| target.url.clone()),
            };
            if count_tokens {
                let Some(base) = url.path().strip_suffix("/messages") else {
                    rollback_speculative_session(
                        &scoped,
                        conversation.as_deref(),
                        &mut speculative_bind,
                        prior_session_binding,
                    );
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: None,
                    });
                    return fail(
                        last_failed.as_ref(),
                        StatusCode::BAD_REQUEST,
                        "routing_token_count_unsupported",
                    );
                };
                let path = format!("{base}/messages/count_tokens");
                url.set_path(&path);
            }
            if protocol == Protocol::Anthropic
                && !count_tokens
                && parts.uri.query() == Some("beta=true")
                && parts
                    .headers
                    .get(header::USER_AGENT)
                    .and_then(|value| value.to_str().ok())
                    .is_some_and(|value| value.starts_with("claude-cli/"))
            {
                url.query_pairs_mut().append_pair("beta", "true");
            }
            if compact.is_some_and(|c| c.native && c.operation == compaction::Operation::Legacy) {
                let Some(base) = url.path().strip_suffix("/responses") else {
                    rollback_speculative_session(
                        &scoped,
                        conversation.as_deref(),
                        &mut speculative_bind,
                        prior_session_binding,
                    );
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: None,
                    });
                    return fail(
                        last_failed.as_ref(),
                        StatusCode::BAD_REQUEST,
                        "routing_compaction_unsupported",
                    );
                };
                let path = format!("{base}/responses/compact");
                url.set_path(&path);
            }
            if protocol == Protocol::Gemini
                && endpoint
                    .split('?')
                    .next()
                    .is_some_and(|p| p.ends_with(":streamGenerateContent"))
            {
                let path = url
                    .path()
                    .strip_suffix(":generateContent")
                    .map(|p| format!("{p}:streamGenerateContent"));
                if let Some(path) = path {
                    url.set_path(&path);
                }
                url.query_pairs_mut().append_pair("alt", "sse");
            }
            let mut payload = payload;
            if target.official && output == Protocol::Responses {
                if let Some(normalized) = super::responses_replay::normalize_official_wire(&payload)
                {
                    payload = normalized;
                    headers.remove(header::CONTENT_LENGTH);
                }
            }
            let mut injected_prompt_cache_key = false;
            if !target.official
                && !count_tokens
                && matches!(output, Protocol::Responses | Protocol::Chat)
            {
                if let Some(seed) = conversation.as_deref().or(tool_session_id.as_deref()) {
                    let cache_key = derived_prompt_cache_key(seed);
                    if let Some(updated) = inject_prompt_cache_key_if_missing(&payload, &cache_key)
                    {
                        payload = updated;
                        injected_prompt_cache_key = true;
                        headers.remove(header::CONTENT_LENGTH);
                    }
                }
            }
            if !external
                && protocol == Protocol::Chat
                && output == Protocol::Chat
                && streaming
                && super::response_processor::usage_logging_enabled(&state)
            {
                if let Some((updated, option)) = chat_usage::RequestOption::insert(&payload) {
                    payload = updated;
                    internal_chat_usage = Some(option);
                    headers.remove(header::CONTENT_LENGTH);
                }
            }
            if log::log_enabled!(log::Level::Debug) {
                if let Ok(body_val) = serde_json::from_slice::<serde_json::Value>(&payload) {
                    super::forwarder::log_prompt_cache_trace_id(
                        agent,
                        &target.provider_id,
                        url.path(),
                        Some(output.format()),
                        &body_val,
                        tool_session_id.is_some() || conversation.is_some(),
                    );
                }
            }
            let mut probe_recovery = super::connections::desktop::probe_recovery::Recovery::new(
                desktop_purpose == Some(super::connections::desktop::Purpose::Probe),
                output,
            );
            let mut named_recovery = super::responses_replay::Recovery::default();
            let mut proxy_refreshed = false;
            loop {
                if let Some(mask) = one_way {
                    match mask.prepare_wire(output, &payload) {
                        Ok(masked) => {
                            payload = masked;
                            headers.remove(header::CONTENT_LENGTH);
                        }
                        Err(error) => return reject_mask(&mut speculative_bind, error),
                    }
                }
                let client = match transport_client() {
                    Ok(client) => client,
                    Err(error) => return reject_mask(&mut speculative_bind, error),
                };
                let request = client
                    .post(url.clone())
                    .headers(headers.clone())
                    .body(payload.clone());
                let dispatch = super::http_client::send_routed(request, streaming);
                let dispatched = match wait_for_attempt(attempt_deadline, dispatch).await {
                    Ok(result) => result,
                    Err(AttemptWait::Deadline) => {
                        last_failed = Some(FailedAttempt {
                            provider_id: target.provider_id.clone(),
                            model: target.model.clone(),
                            upstream_status: None,
                        });
                        if let Some(diag) = &diag {
                            diag.record_retry("first_token_timeout", None, &[]);
                        }
                        if retry_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                            if let Some(diag) = &diag {
                                diag.record_error(
                                    "upstream_send",
                                    "routing_first_token_timeout",
                                    Some("first_token_timeout"),
                                    None,
                                    Vec::new(),
                                );
                            }
                            speculative_bind = None;
                            break 'attempts;
                        }
                        trace.step(trace::Kind::FirstTokenTimeout, Some(candidate), None);
                        continue 'attempts;
                    }
                };
                let response = match dispatched {
                    Ok(response) => super::hyper_client::ProxyResponse::Reqwest(response),
                    Err(super::ProxyError::ForwardFailed(msg))
                        if msg == "connect_failed"
                            && !proxy_refreshed
                            && super::http_client::refresh_on_connect_failure().await =>
                    {
                        proxy_refreshed = true;
                        continue;
                    }
                    // Connection-establishment failures happen before any bytes are sent upstream,
                    // so trying another candidate carries no duplicate-execution risk.
                    Err(super::ProxyError::ForwardFailed(msg))
                        if msg == "connect_failed" && !pinned_locked =>
                    {
                        connect_failed = true;
                        last_failed = Some(FailedAttempt {
                            provider_id: target.provider_id.clone(),
                            model: target.model.clone(),
                            upstream_status: None,
                        });
                        if let Some(diag) = &diag {
                            diag.record_retry("connect_failed", Some(502), &[]);
                        }
                        trace.step(trace::Kind::Rejected, Some(candidate), Some(502));
                        continue 'attempts;
                    }
                    // Ambiguous network failures are never replayed at another account.
                    Err(ref err) => {
                        if is_connect_failed(err) {
                            rollback_speculative_session(
                                &scoped,
                                conversation.as_deref(),
                                &mut speculative_bind,
                                prior_session_binding,
                            );
                        }
                        if let Some(diag) = &diag {
                            let (_, detail) =
                                super::request_diagnostics::classify_proxy_error_detail(err);
                            diag.record_error(
                                "upstream_send",
                                "routing_upstream_connection_failed",
                                Some(detail),
                                None,
                                Vec::new(),
                            );
                        }
                        last_failed = Some(FailedAttempt {
                            provider_id: target.provider_id.clone(),
                            model: target.model.clone(),
                            upstream_status: None,
                        });
                        return fail_with(
                            last_failed.as_ref(),
                            StatusCode::BAD_GATEWAY,
                            "routing_upstream_connection_failed",
                            trace::FailureReason::from_dispatch(err),
                        );
                    }
                };
                let probe_status = response.status().as_u16();
                let (response, retry) = probe_recovery.inspect(response, &payload).await;
                if let Some(retry) = retry {
                    payload = retry;
                    trace.step(trace::Kind::Retry, Some(candidate), Some(probe_status));
                    continue;
                }
                let response = if output == Protocol::Responses
                    && url.path().ends_with("/responses")
                {
                    let (response, id) =
                        match wait_for_attempt(attempt_deadline, named_recovery.inspect(response))
                            .await
                        {
                            Ok(result) => result,
                            Err(_)
                                if (probe_status == 400 && retry_bad_request)
                                    || retry_protocol_variant(probe_status) =>
                            {
                                if retry_protocol_variant(probe_status) {
                                    rejected_protocol_variants.push((
                                        target.provider_id.clone(),
                                        target.model.clone(),
                                        output.format(),
                                    ));
                                }
                                last_failed = Some(FailedAttempt {
                                    provider_id: target.provider_id.clone(),
                                    model: target.model.clone(),
                                    upstream_status: Some(probe_status),
                                });
                                if let Some(diag) = &diag {
                                    diag.record_retry(
                                        if retry_protocol_variant(probe_status) {
                                            "protocol_variant_fallback"
                                        } else {
                                            "named_recovery_failover"
                                        },
                                        Some(probe_status),
                                        &[],
                                    );
                                }
                                trace.step(
                                    trace::Kind::Rejected,
                                    Some(candidate),
                                    Some(probe_status),
                                );
                                continue 'attempts;
                            }
                            Err(_) => {
                                if let Some(diag) = &diag {
                                    diag.record_error(
                                        "upstream_error_read",
                                        "routing_upstream_rejected",
                                        Some("named_recovery_timeout"),
                                        Some(probe_status),
                                        Vec::new(),
                                    );
                                }
                                rollback_speculative_session(
                                    &scoped,
                                    conversation.as_deref(),
                                    &mut speculative_bind,
                                    prior_session_binding,
                                );
                                last_failed = Some(FailedAttempt {
                                    provider_id: target.provider_id.clone(),
                                    model: target.model.clone(),
                                    upstream_status: Some(probe_status),
                                });
                                return fail(
                                    last_failed.as_ref(),
                                    StatusCode::BAD_GATEWAY,
                                    "routing_upstream_rejected",
                                );
                            }
                        };
                    if let Some(next) =
                        id.and_then(|id| super::responses_replay::remove_wire(&payload, &id))
                    {
                        payload = next;
                        headers.remove(header::CONTENT_LENGTH);
                        trace.step(trace::Kind::Retry, Some(candidate), Some(probe_status));
                        continue;
                    }
                    response
                } else {
                    response
                };
                let status = response.status();
                let inspect_usage_rejection = internal_chat_usage.is_some()
                    && matches!(
                        status,
                        StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY
                    );
                let inspect_replay_rejection = responses_replay
                    || (injected_prompt_cache_key && status == StatusCode::BAD_REQUEST);
                if status.is_success() || !(inspect_replay_rejection || inspect_usage_rejection) {
                    break response;
                }
                let response_headers = response.headers().clone();
                let read_error = tokio::time::timeout(
                    Duration::from_secs(5),
                    response.bytes_with_limit(64 * 1024),
                );
                let error_bytes = match wait_for_attempt(attempt_deadline, read_error).await {
                    Ok(Ok(Ok(bytes))) => bytes,
                    _ if (status == StatusCode::BAD_REQUEST && retry_bad_request)
                        || retry_protocol_variant(status.as_u16())
                        || (inspect_usage_rejection && !inspect_replay_rejection)
                        || (!pinned_locked && failover_status(status.as_u16())) =>
                    {
                        break super::hyper_client::ProxyResponse::buffered(
                            status,
                            response_headers,
                            Default::default(),
                        );
                    }
                    _ => {
                        if let Some(diag) = &diag {
                            diag.record_error(
                                "upstream_error_read",
                                "routing_upstream_rejected",
                                Some("error_body_read_failed"),
                                Some(status.as_u16()),
                                Vec::new(),
                            );
                        }
                        rollback_speculative_session(
                            &scoped,
                            conversation.as_deref(),
                            &mut speculative_bind,
                            prior_session_binding,
                        );
                        last_failed = Some(FailedAttempt {
                            provider_id: target.provider_id.clone(),
                            model: target.model.clone(),
                            upstream_status: Some(status.as_u16()),
                        });
                        return fail(
                            last_failed.as_ref(),
                            StatusCode::BAD_GATEWAY,
                            "routing_upstream_rejected",
                        );
                    }
                };
                if let Some(stripped) = internal_chat_usage
                    .as_ref()
                    .and_then(|option| option.retry(&payload, status.as_u16(), &error_bytes))
                {
                    payload = stripped;
                    internal_chat_usage = None;
                    headers.remove(header::CONTENT_LENGTH);
                    trace.step(trace::Kind::Retry, Some(candidate), Some(status.as_u16()));
                    continue;
                }
                if injected_prompt_cache_key {
                    if let Some(stripped) =
                        strip_prompt_cache_key_if_refused(&payload, status.as_u16(), &error_bytes)
                    {
                        payload = stripped;
                        injected_prompt_cache_key = false;
                        headers.remove(header::CONTENT_LENGTH);
                        trace.step(trace::Kind::Retry, Some(candidate), Some(status.as_u16()));
                        continue;
                    }
                }
                let allow_compaction = compact.is_none()
                    && !native_request
                    && parts.extensions.get::<native::ForcedTarget>().is_none();
                if let Some(recovered) = replay_recovery.recover_wire(
                    status.as_u16(),
                    &error_bytes,
                    &payload,
                    allow_compaction,
                ) {
                    payload = recovered;
                    trace.step(trace::Kind::Retry, Some(candidate), Some(status.as_u16()));
                    continue;
                }
                break super::hyper_client::ProxyResponse::buffered(
                    status,
                    response_headers,
                    error_bytes,
                );
            }
        };
        let status = response.status();
        target
            .scheduling
            .observe_headers(response.headers(), chrono::Utc::now().timestamp());
        if failover_status(status.as_u16()) {
            if status.as_u16() == 429 {
                target
                    .scheduling
                    .rate_limited(chrono::Utc::now().timestamp());
            }
            target
                .scheduling
                .failed(response.headers(), chrono::Utc::now().timestamp());
        }
        trace.observe_account(candidate, &target.scheduling);
        trace.step(
            if status.is_success() {
                trace::Kind::Connected
            } else {
                trace::Kind::Rejected
            },
            Some(candidate),
            Some(status.as_u16()),
        );
        if !status.is_success() {
            last_failed = Some(FailedAttempt {
                provider_id: target.provider_id.clone(),
                model: target.model.clone(),
                upstream_status: Some(status.as_u16()),
            });
        }
        if !pinned_locked && failover_status(status.as_u16()) {
            if let Some(diag) = &diag {
                diag.record_retry("upstream_failover", Some(status.as_u16()), &[]);
            }
            if matches!(status.as_u16(), 429 | 500 | 502 | 503 | 504) {
                transient.push((candidate, index));
            }
            continue;
        }
        if !status.is_success() {
            let mut error_bytes = None;
            if matches!(
                status.as_u16(),
                400 | 401 | 403 | 404 | 405 | 410 | 413 | 422 | 429 | 500 | 502 | 503 | 504
            ) {
                if let Some(diag) = &diag {
                    diag.set_stage("upstream_error_read");
                }
                let upstream_error = tokio::time::timeout(
                    Duration::from_secs(5),
                    response.bytes_with_limit(64 * 1024),
                )
                .await;
                if let Ok(Ok(bytes)) = upstream_error {
                    if matches!(status.as_u16(), 400 | 413 | 422)
                        && length::overflow(status.as_u16(), &bytes)
                    {
                        if pinned.is_some() {
                            rollback_speculative_session(
                                &scoped,
                                conversation.as_deref(),
                                &mut speculative_bind,
                                prior_session_binding,
                            );
                            return fail(
                                last_failed.as_ref(),
                                StatusCode::BAD_REQUEST,
                                "context_length_exceeded",
                            );
                        }
                        overflowed = true;
                        overflow_tokens = if status.as_u16() == 413 {
                            None
                        } else {
                            estimated_tokens
                        };
                        refused_models.insert((target.provider_id.clone(), target.model.clone()));
                        continue;
                    }
                    error_bytes = Some(bytes);
                }
            }
            let hints = error_bytes
                .as_deref()
                .map(super::protocol_bridge::grok::rejection_hints)
                .unwrap_or_default();
            if retry_protocol_variant(status.as_u16()) {
                rejected_protocol_variants.push((
                    target.provider_id.clone(),
                    target.model.clone(),
                    output.format(),
                ));
                if let Some(diag) = &diag {
                    diag.record_retry("protocol_variant_fallback", Some(status.as_u16()), &hints);
                }
                continue;
            }
            if status == StatusCode::BAD_REQUEST && retry_bad_request {
                if let Some(diag) = &diag {
                    diag.record_retry("upstream_400", Some(400), &hints);
                }
                continue;
            }
            if let Some(diag) = &diag {
                diag.record_error(
                    "upstream_rejected",
                    "routing_upstream_rejected",
                    None,
                    Some(status.as_u16()),
                    hints.clone(),
                );
            }
            log::warn!(
                "[Intent] Upstream rejected forwarded call: status={}, official={official_conversion}, hints={hints:?}",
                status.as_u16()
            );
            rollback_speculative_session(
                &scoped,
                conversation.as_deref(),
                &mut speculative_bind,
                prior_session_binding,
            );
            let client_status = if status == StatusCode::BAD_REQUEST {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::BAD_GATEWAY
            };
            return fail(
                last_failed.as_ref(),
                client_status,
                "routing_upstream_rejected",
            );
        }
        if response
            .headers()
            .get(header::CONTENT_ENCODING)
            .is_some_and(|v| v != "identity")
        {
            last_failed = Some(FailedAttempt {
                provider_id: target.provider_id.clone(),
                model: target.model.clone(),
                upstream_status: Some(status.as_u16()),
            });
            return fail(
                last_failed.as_ref(),
                StatusCode::BAD_GATEWAY,
                "routing_upstream_encoding_unsupported",
            );
        }
        if let Some(trace) = parts
            .extensions
            .get::<super::gateway::GatewayUpstreamModel>()
        {
            trace.record(Some(&target.model));
        }
        let response = if official_conversion {
            if let Some(diag) = &diag {
                diag.set_stage("resp_convert");
            }
            // The official request always asks for SSE. Some successful replies
            // omit its media type; the wire decoder still verifies every event
            // and requires a terminal response before reporting completion.
            let response = if !response.is_sse() && !response.is_json() {
                let status = response.status();
                let mut headers = response.headers().clone();
                headers.insert(
                    header::CONTENT_TYPE,
                    http::HeaderValue::from_static("text/event-stream"),
                );
                super::hyper_client::ProxyResponse::streamed(
                    status,
                    headers,
                    response.bytes_stream(),
                )
            } else {
                response
            };
            let upstream_sse = response.is_sse();
            let upstream_json = response.is_json();
            let timeout = Duration::from_secs(state.config.read().await.non_streaming_timeout);
            let context = super::protocol_bridge::BridgeContext {
                tool_context: Default::default(),
                history: scoped.history.clone(),
                shadow: scoped.shadow.clone(),
                provider_id: target.provider_id.clone(),
                session_id: conversation.clone(),
                observation: Some(
                    super::tool_observation::mount::metadata(
                        super::tool_observation::parsers::PROTOCOL_OPENAI_RESPONSES,
                        agent,
                        super::tool_observation::channel::Transport::Sse,
                        super::tool_observation::channel::OutputQuality::Native,
                        super::tool_observation::mount::collect_tool_schemas(&body, agent),
                    )
                    .with_session(tool_session_id.clone())
                    .with_dsh_hint(dsh_tool_hint.clone()),
                ),
                reply_observer: Some({
                    let history = scoped.official.clone();
                    Arc::new(move |reply| history.record(reply, index))
                }),
            };
            let convert = super::protocol_bridge::Bridge {
                input: protocol,
                output,
            }
            .response(response, streaming, timeout, context);
            match wait_for_attempt(attempt_deadline, convert).await {
                Ok(Ok(response)) => response,
                Err(AttemptWait::Deadline) => {
                    if let Some(diag) = &diag {
                        diag.record_error(
                            "resp_convert",
                            "routing_upstream_response_invalid",
                            Some("official_bridge_deadline"),
                            None,
                            Vec::new(),
                        );
                    }
                    log::warn!("[Intent] Official bridge response deadline elapsed");
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: None,
                    });
                    return fail(
                        last_failed.as_ref(),
                        StatusCode::BAD_GATEWAY,
                        "routing_upstream_response_invalid",
                    );
                }
                Ok(Err(error)) => {
                    let kind = match error {
                        super::ProxyError::TransformError(_) => "transform",
                        super::ProxyError::InvalidRequest(_) => "invalid",
                        super::ProxyError::Timeout(_) => "timeout",
                        _ => "other",
                    };
                    if let Some(diag) = &diag {
                        diag.record_error(
                            "resp_convert",
                            "routing_upstream_response_invalid",
                            Some(kind),
                            None,
                            Vec::new(),
                        );
                    }
                    log::warn!("[Intent] Official bridge response failed sse={upstream_sse} json={upstream_json} kind={kind}");
                    last_failed = Some(FailedAttempt {
                        provider_id: target.provider_id.clone(),
                        model: target.model.clone(),
                        upstream_status: None,
                    });
                    return fail(
                        last_failed.as_ref(),
                        StatusCode::BAD_GATEWAY,
                        "routing_upstream_response_invalid",
                    );
                }
            }
        } else {
            response
        };
        let mut client_stream = (internal_chat_usage.is_some() && response.is_sse())
            .then(chat_usage::ClientStream::default);
        let response_headers = public_response_headers(response.headers());
        let mut upstream = Box::pin(response.bytes_stream());
        if count_tokens {
            let stream = async_stream::stream! {
                while let Some(next) = upstream.next().await {
                    match next {
                        Ok(bytes) => yield Ok::<_, std::io::Error>(bytes),
                        Err(_) => {
                            trace.finish(502, trace::State::Failed);
                            yield Err(std::io::Error::other("Routing upstream stream failed"));
                            return;
                        }
                    }
                }
                trace.finish(status.as_u16(), trace::State::Completed);
            };
            let mut response = Response::new(Body::from_stream(stream));
            *response.status_mut() = status;
            *response.headers_mut() = response_headers;
            return response;
        }
        let mut buffered = Vec::new();
        let mut observed_first_content = None;
        if streaming && !attempts.is_empty() && !pinned_locked {
            let deadline = first_content_deadline
                .into_iter()
                .chain(retry_deadline)
                .min();
            let mut probe = Observer::default();
            probe.local_failure = local_failure.clone();
            probe.started = Some(attempt_started);
            let mut probe_bindings = Bindings::default();
            let mut buffered_bytes = 0usize;
            let mut timed_out = false;
            loop {
                let next = wait_for_attempt(deadline, upstream.next()).await;
                match next {
                    Err(AttemptWait::Deadline) => {
                        timed_out = true;
                        break;
                    }
                    Ok(None) => {
                        probe.finish(&mut probe_bindings, index);
                        break;
                    }
                    Ok(Some(Err(_))) => {
                        last_failed = Some(FailedAttempt {
                            provider_id: target.provider_id.clone(),
                            model: target.model.clone(),
                            upstream_status: None,
                        });
                        return fail(
                            last_failed.as_ref(),
                            StatusCode::BAD_GATEWAY,
                            "routing_upstream_connection_failed",
                        );
                    }
                    Ok(Some(Ok(bytes))) => {
                        buffered_bytes = buffered_bytes.saturating_add(bytes.len());
                        probe.push(&bytes, &mut probe_bindings, index);
                        buffered.push(bytes);
                        // Keep the pre-content buffer bounded; never discard a partial reply
                        // after it has been handed to the client.
                        if probe.first_content.is_some()
                            || probe.failed
                            || probe.completed
                            || probe.trace_terminal
                            || buffered_bytes >= 2 * 1024 * 1024
                        {
                            break;
                        }
                    }
                }
            }
            if timed_out {
                last_failed = Some(FailedAttempt {
                    provider_id: target.provider_id.clone(),
                    model: target.model.clone(),
                    upstream_status: None,
                });
                if retry_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                    speculative_bind = None;
                    break;
                }
                trace.step(trace::Kind::FirstTokenTimeout, Some(candidate), None);
                continue;
            }
            if probe.failed && probe.first_content.is_none() && !probe.pending_tools {
                let failure_status = probe.stream_failure().map_or(502, |cause| cause.status);
                last_failed = Some(FailedAttempt {
                    provider_id: target.provider_id.clone(),
                    model: target.model.clone(),
                    upstream_status: Some(502),
                });
                if status != 400 {
                    target
                        .scheduling
                        .failed(&http::HeaderMap::new(), chrono::Utc::now().timestamp());
                }
                trace.observe_account(candidate, &target.scheduling);
                trace.step(trace::Kind::Rejected, Some(candidate), Some(failure_status));
                continue;
            }
            observed_first_content = probe.first_content;
        }
        if !rejected_protocol_variants.is_empty() {
            if let Ok(mut demoted) = state.intent_runtime.protocol_variant_demoted.write() {
                for (provider_id, model, failed_format) in rejected_protocol_variants {
                    if provider_id == target.provider_id
                        && model == target.model
                        && failed_format != output.format()
                    {
                        if demoted.len() >= 1024 {
                            demoted.clear();
                        }
                        demoted.insert((provider_id, model, failed_format));
                    }
                }
            }
        }
        let mut upstream = futures::stream::iter(buffered.into_iter().map(Ok)).chain(upstream);
        trace.observe_account(candidate, &target.scheduling);
        if let Some(key) = conversation.as_ref().filter(|_| checkpoint_owner.is_none()) {
            if let Err(code) = scoped.update(|bindings| bindings.bind_session(key, index)) {
                last_failed = Some(FailedAttempt {
                    provider_id: target.provider_id.clone(),
                    model: target.model.clone(),
                    upstream_status: None,
                });
                return fail(last_failed.as_ref(), StatusCode::SERVICE_UNAVAILABLE, code);
            }
        }
        let mut observer = Observer::default();
        observer.local_failure = local_failure;
        observer.trae = matches!(agent, "trae" | "trae-intl") && protocol == Protocol::Chat;
        observer.scheduling = Some(target.scheduling.clone());
        observer.started = streaming.then_some(attempt_started);
        observer.first_content = observed_first_content;
        let collector = super::pi::usage::Collector::new(match protocol {
            Protocol::Responses => crate::services::pi_routing::catalog::Protocol::Responses,
            Protocol::Chat => crate::services::pi_routing::catalog::Protocol::Chat,
            Protocol::Anthropic => crate::services::pi_routing::catalog::Protocol::Anthropic,
            Protocol::Gemini => crate::services::pi_routing::catalog::Protocol::Gemini,
        });
        let job = super::pi::usage::Job {
            scope: crate::services::usage_scope::UsageScope::request(
                agent,
                &parts.headers,
                &original,
            ),
            classification: None,
            app_type: if external {
                "external"
            } else {
                consumer_app.unwrap_or("codex")
            },
            db: state.db.clone(),
            provider_id: target.provider_id.clone(),
            request_id: trace.id.clone(),
            request_model: target.model.clone(),
            session_id: history_usage_session.clone(),
            usage: Default::default(),
            latency_ms: 0,
            status: status.as_u16(),
            streaming,
            error_message: None,
        };
        let metadata = super::tool_observation::mount::metadata(
            match protocol {
                Protocol::Responses => super::tool_observation::parsers::PROTOCOL_OPENAI_RESPONSES,
                Protocol::Chat => super::tool_observation::parsers::PROTOCOL_OPENAI_CHAT,
                Protocol::Anthropic => super::tool_observation::parsers::PROTOCOL_ANTHROPIC,
                Protocol::Gemini => super::tool_observation::parsers::PROTOCOL_GEMINI,
            },
            if external {
                "external"
            } else {
                consumer_app.unwrap_or("codex")
            },
            if job.streaming {
                super::tool_observation::channel::Transport::Sse
            } else {
                super::tool_observation::channel::Transport::Json
            },
            if protocol == output {
                super::tool_observation::channel::OutputQuality::Native
            } else {
                super::tool_observation::channel::OutputQuality::ConvertedUnknown
            },
            super::tool_observation::mount::collect_tool_schemas(&body, agent),
        )
        .with_session(tool_session_id.clone())
        .with_dsh_hint(dsh_tool_hint.clone());
        let account_scheduling = target.scheduling.clone();
        let mut observation = StreamObservation {
            observer,
            trace,
            collector,
            job: (!external).then_some(job),
            started,
            upstream_status: status.as_u16(),
            finished: false,
        };
        let invitation_diag = diag.clone();
        let stream = async_stream::stream! {
            let mut content_timed = false;
            let mut response_id_recorded = false;
            let mut last_rate_sample = None;
            // Magpie holds its affinity mutex only for a lookup/update. The
            // conversation Arc, not a mutex guard, retains state through EOF/drop.
            loop {
                let next = upstream.next().await;
                let Some(next) = next else { break; };
                match next {
                    Ok(bytes) => {
                        let observer = &mut observation.observer;
                        let previous_output = observer.output_tokens;
                        if scoped.update(|bindings| observer.push(&bytes, bindings, index)).is_err() {
                            observation.finish(503, trace::State::Failed);
                            yield Err(std::io::Error::other("Routing state unavailable")); return;
                        }
                        if !response_id_recorded {
                            if let Some(id) = observer.response_id.as_deref() {
                                observation.trace.response_id(id);
                                response_id_recorded = true;
                            }
                        }
                        if !content_timed {
                            if let Some(at) = observer.first_content {
                                observation.trace.first_content(at);
                                content_timed = true;
                            }
                        }
                        if let Some((decode_ms, output_tokens)) =
                            observer.live_sample(previous_output, &mut last_rate_sample)
                        {
                            observation.trace.speed(decode_ms, output_tokens);
                        }
                        observation.collector.push(&bytes);
                        if let Some(filter) = &mut client_stream {
                            for frame in filter.push(bytes) {
                                yield Ok::<_, std::io::Error>(frame);
                            }
                        } else {
                            yield Ok::<_, std::io::Error>(bytes);
                        }
                    }
                    Err(_) => {
                        if let Some(tail) = client_stream.as_mut().and_then(chat_usage::ClientStream::finish) {
                            yield Ok::<_, std::io::Error>(tail);
                        }
                        observation.observer.failure.get_or_insert_with(StreamFailure::interrupted);
                        observation.finish(502, trace::State::Failed);
                        yield Err(std::io::Error::other("Routing upstream stream failed")); return;
                    }
                }
            }
            if let Some(tail) = client_stream.as_mut().and_then(chat_usage::ClientStream::finish) {
                yield Ok::<_, std::io::Error>(tail);
            }
            let observer = &mut observation.observer;
            let updated = scoped.update(|bindings| {
                observer.finish(bindings, index);
                if portable_tool_history && observer.completed && !observer.failed && !observer.oversized {
                    // Keep imported calls with the scope that accepted them, so a
                    // later round can resolve old and newly generated calls together.
                    let mut changed = false;
                    if let Some(items) = projection["input"].as_array() {
                        for id in items.iter().filter(|item| item["type"] == "function_call").filter_map(|item| item["call_id"].as_str()) {
                            if bindings.full() { break; }
                            changed |= bindings.remember_call(id, index);
                        }
                    }
                    if changed { bindings.persist(); }
                }
                if observer.completed && !observer.failed && !observer.pending_tools && !observer.oversized && checkpoint_owner.is_none() {
                    if let Some(key) = conversation.as_ref() { bindings.complete_session(key); }
                }
            });
            if updated.is_err() {
                observation.finish(503, trace::State::Failed);
                yield Err(std::io::Error::other("Routing state unavailable")); return;
            }
            if !response_id_recorded {
                if let Some(id) = observer.response_id.as_deref() {
                    observation.trace.response_id(id);
                }
            }
            let (_, _, decode_ms, output_tokens) = observer.sample();
            observation.trace.speed(decode_ms, output_tokens);
            observation.trace.observe_account(candidate, &account_scheduling);
            let trace_failed = observer.failed || (streaming && !observer.completed && !observer.trace_terminal && !observer.oversized);
            if trace_failed && !observer.failed {
                observer.failure = Some(StreamFailure::interrupted());
            }
            if trace_failed {
                if let Some(diag) = &invitation_diag {
                    diag.exclude_from_star_invitation();
                }
            }
            if trace_failed { account_scheduling.failed(&http::HeaderMap::new(), chrono::Utc::now().timestamp()); }
            else { account_scheduling.succeeded(); }
            observation.finish(
                if trace_failed { 502 } else { status.as_u16() },
                if trace_failed { trace::State::Failed } else { trace::State::Completed },
            );
        };
        let mut response = Response::new(Body::from_stream(
            super::tool_observation::mount::observe_stream(stream, metadata),
        ));
        *response.status_mut() = status;
        *response.headers_mut() = response_headers;
        return response;
    }
    rollback_speculative_session(
        &scoped,
        conversation.as_deref(),
        &mut speculative_bind,
        prior_session_binding,
    );
    if dlp_restore_unsupported && !attempted {
        return security_failure(
            last_failed.as_ref(),
            super::security::http_restoration::DlpForwardError::RestoreUnsupported,
        );
    }
    if conversion_rejected && !attempted {
        return fail(
            last_failed.as_ref(),
            StatusCode::BAD_REQUEST,
            "routing_request_conversion_failed",
        );
    }
    if let Some(code) = last_bad_request.filter(|_| !attempted) {
        return fail(last_failed.as_ref(), StatusCode::BAD_REQUEST, code);
    }
    if connect_failed && !attempted {
        return fail(
            last_failed.as_ref(),
            StatusCode::BAD_GATEWAY,
            "routing_upstream_connection_failed",
        );
    }
    if credentials_unavailable && !attempted {
        return fail(
            last_failed.as_ref(),
            StatusCode::UNAUTHORIZED,
            "routing_account_changed_or_expired",
        );
    }
    if has_images && !attempted {
        return fail(
            last_failed.as_ref(),
            StatusCode::BAD_REQUEST,
            "routing_no_image_candidate",
        );
    }
    if overflowed {
        return fail(
            last_failed.as_ref(),
            StatusCode::BAD_REQUEST,
            "context_length_exceeded",
        );
    }
    if budget_reset_unavailable && last_failed.is_none() {
        return fail(
            None,
            StatusCode::TOO_MANY_REQUESTS,
            "routing_subscription_quota_exhausted",
        );
    }
    fail(
        last_failed.as_ref(),
        StatusCode::BAD_GATEWAY,
        "routing_candidates_unavailable",
    )
}

fn rollback_speculative_session(
    scoped: &scopes::Conversation,
    conversation: Option<&str>,
    speculative_bind: &mut Option<usize>,
    previous: Option<(usize, bool)>,
) {
    if let (Some(key), Some(bound_index)) = (conversation, speculative_bind.take()) {
        let _ = scoped.update(|bindings| {
            bindings.rollback_session(key, bound_index, previous);
        });
    }
}

fn target_output_protocol(target: &Target) -> Protocol {
    target
        .upstream
        .as_ref()
        .and_then(|provider| provider.meta.as_ref())
        .and_then(|meta| meta.api_format.as_deref())
        .and_then(Protocol::from_format)
        .unwrap_or(Protocol::Responses)
}

fn sibling_native_target(
    target: &Target,
    protocol: Protocol,
) -> Option<(reqwest::Url, crate::provider::Provider)> {
    if target.official {
        return None;
    }
    let upstream = target.upstream.as_ref()?;
    if upstream.meta.as_ref().and_then(|m| m.is_full_url) == Some(true) {
        return None;
    }
    let current = target_output_protocol(target);
    let (from_suffix, to_suffix) = match (current, protocol) {
        (Protocol::Chat, Protocol::Responses) => ("/chat/completions", "/responses"),
        (Protocol::Responses, Protocol::Chat) => ("/responses", "/chat/completions"),
        _ => return None,
    };
    let prefix = target.url.path().strip_suffix(from_suffix)?;
    let mut url = target.url.clone();
    url.set_path(&format!("{prefix}{to_suffix}"));
    let mut next_upstream = upstream.clone();
    next_upstream
        .meta
        .get_or_insert_with(Default::default)
        .api_format = Some(protocol.format().into());
    next_upstream.settings_config["apiFormat"] = json!(protocol.format());
    Some((url, next_upstream))
}

fn is_connect_failed(err: &super::ProxyError) -> bool {
    matches!(
        err,
        super::ProxyError::ForwardFailed(msg)
            if msg == "connect_failed" || msg.starts_with("上游连接失败:")
    )
}

fn failover_status(status: u16) -> bool {
    matches!(status, 401 | 402 | 403 | 429 | 500 | 502 | 503 | 504 | 520)
}

fn retry_converted_rejection(
    upstream: &crate::provider::Provider,
    status: u16,
    body: &[u8],
    pinned: Option<usize>,
    has_fallback: bool,
) -> bool {
    pinned.is_none()
        && (failover_status(status)
            || (status == 400
                && has_fallback
                && matches!(
                    super::native_subscription::rejection_code(upstream, status, body),
                    Some(
                        "routing_upstream_entitlement_missing"
                            | "routing_upstream_account_restricted"
                            | "routing_upstream_quota_exhausted"
                    )
                )))
}

enum AttemptWait {
    Deadline,
}
async fn wait_for_attempt<T>(
    deadline: Option<Instant>,
    future: impl std::future::Future<Output = T>,
) -> Result<T, AttemptWait> {
    match deadline {
        Some(deadline) => tokio::time::timeout_at(deadline.into(), future)
            .await
            .map_err(|_| AttemptWait::Deadline),
        None => Ok(future.await),
    }
}

fn public_response_headers(source: &http::HeaderMap) -> http::HeaderMap {
    let mut output = http::HeaderMap::new();
    for name in [
        "content-type",
        "cache-control",
        "retry-after",
        "request-id",
        "x-request-id",
        "x-ratelimit-limit-requests",
        "x-ratelimit-limit-tokens",
        "x-ratelimit-remaining-requests",
        "x-ratelimit-remaining-tokens",
        "x-ratelimit-reset-requests",
        "x-ratelimit-reset-tokens",
        "anthropic-ratelimit-requests-limit",
        "anthropic-ratelimit-requests-remaining",
        "anthropic-ratelimit-requests-reset",
        "anthropic-ratelimit-tokens-limit",
        "anthropic-ratelimit-tokens-remaining",
        "anthropic-ratelimit-tokens-reset",
    ] {
        for value in source
            .get_all(name)
            .iter()
            .filter(|value| value.as_bytes().len() <= 1024)
            .take(4)
        {
            output.append(http::HeaderName::from_static(name), value.clone());
        }
    }
    output
}
fn completed_tool_history(projection: &Value) -> bool {
    if projection["_group_projection_incomplete"] == true
        || projection
            .get("previous_response_id")
            .is_some_and(|v| !v.is_null())
        || projection.get("conversation").is_some_and(|v| !v.is_null())
    {
        return false;
    }
    let Some(items) = projection["input"].as_array() else {
        return false;
    };
    let mut seen = std::collections::HashSet::new();
    let mut pending = std::collections::HashSet::new();
    for item in items {
        match item["type"].as_str() {
            Some("message") => {}
            Some("function_call_output")
                if super::providers::codex_chat_common::is_unsolicited_page_context(item) => {}
            Some("function_call") => {
                let Some(id) = item["call_id"]
                    .as_str()
                    .filter(|id| !id.is_empty() && id.len() <= 256)
                else {
                    return false;
                };
                if item["name"].as_str().is_none_or(|name| name.is_empty())
                    || !item["arguments"]
                        .as_str()
                        .and_then(|text| serde_json::from_str::<Value>(text).ok())
                        .is_some_and(|value| value.is_object())
                    || !seen.insert(id)
                    || seen.len() >= 4096
                {
                    return false;
                }
                pending.insert(id);
            }
            Some("function_call_output") => {
                let Some(id) = item["call_id"].as_str() else {
                    return false;
                };
                if item.get("output").is_none_or(Value::is_null) || !pending.remove(id) {
                    return false;
                }
            }
            _ => return false,
        }
    }
    !seen.is_empty() && pending.is_empty()
}

fn user_follow_up_after_tool_reply(projection: &Value) -> bool {
    projection["input"]
        .as_array()
        .and_then(|items| items.split_last())
        .is_some_and(|(last, history)| {
            last["type"] == "message"
                && last["role"] == "user"
                && history
                    .iter()
                    .rev()
                    .take_while(|item| item["type"] != "function_call_output")
                    .any(|item| item["type"] == "message" && item["role"] == "assistant")
        })
}

fn opaque_continuation(protocol: Protocol, body: &Value) -> bool {
    match protocol {
        Protocol::Anthropic => body["messages"].as_array().is_some_and(|messages| {
            messages.iter().any(|message| {
                message["content"].as_array().is_some_and(|blocks| {
                    blocks.iter().any(|block| {
                        // Unsigned thinking is visible text, including the empty
                        // signature replayed by Claude Desktop's embedded CLI.
                        block["type"] == "redacted_thinking"
                            || block.get("signature").is_some_and(|signature| {
                                !signature.is_null()
                                    && signature.as_str().is_none_or(|text| !text.is_empty())
                            })
                    })
                })
            })
        }),
        Protocol::Chat => body["messages"].as_array().is_some_and(|messages| {
            messages.iter().any(|message| {
                ["reasoning_content", "reasoning", "reasoning_details"]
                    .into_iter()
                    .filter_map(|key| message.get(key))
                    .any(sealed_chat_reasoning)
                    || message["content"].as_array().is_some_and(|parts| {
                        parts
                            .iter()
                            .any(|part| part.get("thoughtSignature").is_some())
                    })
                    || message["tool_calls"].as_array().is_some_and(|calls| {
                        calls.iter().any(|call| {
                            call.pointer("/extra_content/google/thought_signature")
                                .and_then(Value::as_str)
                                .is_some_and(|signature| !signature.is_empty())
                        })
                    })
            })
        }),
        Protocol::Gemini => {
            !body["cachedContent"].is_null()
                || body["contents"].as_array().is_some_and(|contents| {
                    contents.iter().any(|content| {
                        content["parts"].as_array().is_some_and(|parts| {
                            parts.iter().any(|part| {
                                part.get("thoughtSignature").is_some()
                                    || part["thought"] == true
                                    || part.get("functionResponse").is_some_and(|result| {
                                        result["id"].as_str().is_none_or(str::is_empty)
                                    })
                            })
                        })
                    })
                })
        }
        Protocol::Responses => false,
    }
}

/// Whether opaque continuation state consists only of vendor-sealed reasoning/thinking
/// that can be stripped when routing to another model on a new turn or compaction.
fn opaque_is_strippable_reasoning(protocol: Protocol, body: &Value) -> bool {
    match protocol {
        Protocol::Responses | Protocol::Anthropic | Protocol::Chat => true,
        Protocol::Gemini => {
            body["cachedContent"].is_null()
                && !body["contents"].as_array().is_some_and(|contents| {
                    contents.iter().any(|content| {
                        content["parts"].as_array().is_some_and(|parts| {
                            parts.iter().any(|part| {
                                part.get("functionResponse").is_some_and(|result| {
                                    result["id"].as_str().is_none_or(str::is_empty)
                                })
                            })
                        })
                    })
                })
        }
    }
}

/// Strip foreign vendor-sealed reasoning/thinking items when routing to a
/// different upstream target so replay/summarization does not fail on foreign seals.
fn strip_foreign_opaque_reasoning(protocol: Protocol, payload: &[u8]) -> Option<Vec<u8>> {
    match protocol {
        Protocol::Responses => replay_recovery::strip_encrypted_reasoning_wire(payload),
        Protocol::Anthropic | Protocol::Chat | Protocol::Gemini => {
            let mut body: Value = serde_json::from_slice(payload).ok()?;
            strip_foreign_opaque_reasoning_value(protocol, &mut body)
                .then(|| serde_json::to_vec(&body).ok())
                .flatten()
        }
    }
}

fn anthropic_block_seal(block: &Value) -> Option<&str> {
    if block["type"] == "redacted_thinking" {
        return block["data"].as_str().filter(|text| !text.is_empty());
    }
    block["signature"].as_str().filter(|text| !text.is_empty())
}

fn is_sealed_anthropic_block(block: &Value) -> bool {
    let is_redacted = block["type"] == "redacted_thinking";
    let is_signed = block.get("signature").is_some_and(|signature| {
        !signature.is_null() && signature.as_str().is_none_or(|text| !text.is_empty())
    });
    is_redacted || is_signed
}

fn strip_anthropic_thinking_value(
    body: &mut Value,
    mut should_strip: impl FnMut(&Value) -> bool,
) -> bool {
    let mut changed = false;
    if let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) {
        for message in messages {
            let Some(blocks) = message.get_mut("content").and_then(Value::as_array_mut) else {
                continue;
            };
            let before = blocks.len();
            blocks.retain(|block| !(is_sealed_anthropic_block(block) && should_strip(block)));
            if blocks.len() != before {
                changed = true;
                if blocks.is_empty() {
                    blocks.push(json!({"type": "text", "text": ""}));
                }
            }
        }
    }
    changed
}

fn strip_anthropic_thinking_if(
    payload: &[u8],
    should_strip: impl FnMut(&Value) -> bool,
) -> Option<Vec<u8>> {
    let mut body: Value = serde_json::from_slice(payload).ok()?;
    strip_anthropic_thinking_value(&mut body, should_strip)
        .then(|| serde_json::to_vec(&body).ok())
        .flatten()
}

/// In-place removal of sealed/signed reasoning blocks on a parsed request JSON value.
fn strip_foreign_opaque_reasoning_value(protocol: Protocol, body: &mut Value) -> bool {
    let mut changed = false;
    match protocol {
        Protocol::Responses => return false,
        Protocol::Anthropic => {
            return strip_anthropic_thinking_value(body, |_| true);
        }
        Protocol::Chat => {
            if let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) {
                for message in messages {
                    let Some(fields) = message.as_object_mut() else {
                        continue;
                    };
                    for key in ["reasoning_content", "reasoning", "reasoning_details"] {
                        if fields.get(key).is_some_and(sealed_chat_reasoning) {
                            fields.remove(key);
                            changed = true;
                        }
                    }
                    if let Some(parts) = fields.get_mut("content").and_then(Value::as_array_mut) {
                        for part in parts {
                            if let Some(obj) = part.as_object_mut() {
                                if obj.remove("thoughtSignature").is_some() {
                                    changed = true;
                                }
                            }
                        }
                    }
                    if let Some(calls) = fields.get_mut("tool_calls").and_then(Value::as_array_mut)
                    {
                        for call in calls {
                            if let Some(google) = call
                                .get_mut("extra_content")
                                .and_then(Value::as_object_mut)
                                .and_then(|extra| extra.get_mut("google"))
                                .and_then(Value::as_object_mut)
                            {
                                if google.remove("thought_signature").is_some() {
                                    changed = true;
                                }
                            }
                        }
                    }
                }
            }
        }
        Protocol::Gemini => {
            if let Some(contents) = body.get_mut("contents").and_then(Value::as_array_mut) {
                for content in contents {
                    let Some(parts) = content.get_mut("parts").and_then(Value::as_array_mut) else {
                        continue;
                    };
                    let before = parts.len();
                    parts.retain(|part| part["thought"] != true);
                    if parts.len() != before {
                        changed = true;
                    }
                    for part in parts.iter_mut() {
                        if let Some(obj) = part.as_object_mut() {
                            if obj.remove("thoughtSignature").is_some() {
                                changed = true;
                            }
                        }
                    }
                    if parts.is_empty() && before > 0 {
                        parts.push(json!({"text": ""}));
                    }
                }
            }
        }
    }
    changed
}

fn strip_reasoning_projection(protocol: Protocol, body: &Value, endpoint: &str) -> Option<Value> {
    if protocol == Protocol::Responses {
        return None;
    }
    let mut stripped = body.clone();
    strip_foreign_opaque_reasoning_value(protocol, &mut stripped)
        .then(|| super::group_forward::canonical_request(protocol, &stripped, endpoint).ok())
        .flatten()
}

fn ends_with_user_message(projection: &Value) -> bool {
    projection["input"].as_array().is_some_and(|items| {
        items
            .iter()
            .rev()
            .find(|item| !codex_replay::is_page_context(item) && !is_instruction_message(item))
            .is_some_and(|item| {
                (item["type"].is_null() || item["type"] == "message") && item["role"] == "user"
            })
    })
}

/// Visible Chat reasoning is replayable text. Only sealed vendor state requires
/// a previously established target binding, including when switching models.
fn sealed_chat_reasoning(value: &Value) -> bool {
    match value {
        Value::String(text) => {
            text.starts_with(super::providers::reasoning_bridge::OPENAI_REASONING_ITEM_PREFIX)
        }
        Value::Array(parts) => parts.iter().any(sealed_chat_reasoning),
        Value::Object(fields) => {
            fields
                .get("type")
                .and_then(Value::as_str)
                .is_some_and(|kind| kind.contains("encrypted"))
                || ["signature", "encrypted_content", "data"]
                    .into_iter()
                    .any(|key| {
                        fields.get(key).is_some_and(|value| {
                            !value.is_null() && value.as_str().is_none_or(|text| !text.is_empty())
                        })
                    })
                || fields.values().any(sealed_chat_reasoning)
        }
        _ => false,
    }
}
fn request_has_images(protocol: Protocol, body: &Value, projection: &Value) -> bool {
    contains_input_image(projection)
        || match protocol {
            Protocol::Anthropic | Protocol::Chat => {
                body["messages"].as_array().is_some_and(|messages| {
                    messages.iter().any(|message| {
                        message["content"].as_array().is_some_and(|content| {
                            content.iter().any(|part| {
                                matches!(part["type"].as_str(), Some("image" | "image_url"))
                            })
                        })
                    })
                })
            }
            Protocol::Gemini => body["contents"].as_array().is_some_and(|contents| {
                contents.iter().any(|content| {
                    content["parts"].as_array().is_some_and(|parts| {
                        parts.iter().any(|part| {
                            part.get("inlineData").is_some() || part.get("fileData").is_some()
                        })
                    })
                })
            }),
            Protocol::Responses => false,
        }
}
fn contains_input_image(body: &Value) -> bool {
    body.get("input")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            items.iter().any(|item| {
                item.get("type").and_then(Value::as_str) == Some("input_image")
                    || item
                        .get("content")
                        .and_then(Value::as_array)
                        .is_some_and(|content| {
                            content.iter().any(|part| {
                                part.get("type").and_then(Value::as_str) == Some("input_image")
                            })
                        })
            })
        })
}

fn derived_prompt_cache_key(seed: &str) -> String {
    use sha2::{Digest, Sha256};

    let mut hasher = Sha256::new();
    hasher.update(b"prompt-cache\0");
    hasher.update(seed.as_bytes());
    let hex = format!("{:x}", hasher.finalize());
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

fn inject_prompt_cache_key_if_missing(payload: &[u8], cache_key: &str) -> Option<Vec<u8>> {
    let mut body: Value = serde_json::from_slice(payload).ok()?;
    let obj = body.as_object_mut()?;
    if obj
        .get("prompt_cache_key")
        .and_then(Value::as_str)
        .is_some_and(|v| !v.trim().is_empty())
    {
        return None;
    }
    obj.insert(
        "prompt_cache_key".to_string(),
        Value::String(cache_key.to_string()),
    );
    serde_json::to_vec(&body).ok()
}

fn strip_prompt_cache_key_if_refused(
    payload: &[u8],
    status: u16,
    error_bytes: &[u8],
) -> Option<Vec<u8>> {
    if status != 400 || !String::from_utf8_lossy(error_bytes).contains("prompt_cache_key") {
        return None;
    }
    let mut body: Value = serde_json::from_slice(payload).ok()?;
    body.as_object_mut()?.remove("prompt_cache_key")?;
    serde_json::to_vec(&body).ok()
}

#[cfg(test)]
mod cache_key_tests {
    use super::*;

    #[test]
    fn prompt_cache_key_injection_preserves_explicit_and_strips_on_400() {
        let key = derived_prompt_cache_key("history v1:abc");
        assert_eq!(key.len(), 36);
        assert_eq!(key, derived_prompt_cache_key("history v1:abc"));

        let raw = br#"{"model":"gpt-6.2-sol","input":[]}"#;
        let injected = inject_prompt_cache_key_if_missing(raw, &key).expect("injected");
        let parsed: Value = serde_json::from_slice(&injected).expect("json");
        assert_eq!(parsed["prompt_cache_key"], key);

        assert!(inject_prompt_cache_key_if_missing(&injected, "other").is_none());

        let stripped = strip_prompt_cache_key_if_refused(
            &injected,
            400,
            br#"{"error":{"message":"Unknown parameter: prompt_cache_key"}}"#,
        )
        .expect("stripped");
        let parsed_stripped: Value = serde_json::from_slice(&stripped).expect("json");
        assert!(parsed_stripped.get("prompt_cache_key").is_none());
        assert!(strip_prompt_cache_key_if_refused(&injected, 400, b"bad model").is_none());
    }
}

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod global_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod routed_dlp_agent_matrix;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod routed_dlp_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod template_agent_matrix_tests;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod tests;
