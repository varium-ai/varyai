//! Coalesce resource edits without putting client configuration I/O on the save path.
use super::ProxyService;
use std::{collections::HashMap, future::Future, sync::Arc, time::Duration};
use tokio::sync::{Mutex, Notify};

const RETRY_DELAYS: [u64; 3] = [500, 1500, 3000];

#[derive(Default)]
struct Pending {
    dirty: bool,
    running: bool,
}

#[derive(Default)]
struct Job {
    state: Mutex<Pending>,
    idle: Notify,
}

impl Job {
    async fn request<F, Fut>(self: &Arc<Self>, run: F)
    where
        F: Fn() -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send,
    {
        let mut state = self.state.lock().await;
        state.dirty = true;
        if state.running {
            return;
        }
        state.running = true;
        let job = self.clone();
        tokio::spawn(async move {
            loop {
                // A fixed window collapses bursts without starving continuous edits.
                tokio::time::sleep(Duration::from_millis(25)).await;
                {
                    let mut state = job.state.lock().await;
                    if !state.dirty {
                        state.running = false;
                        job.idle.notify_waiters();
                        return;
                    }
                    state.dirty = false;
                }
                run().await;
            }
        });
    }

    #[cfg(any(test, feature = "test-support"))]
    async fn drain(&self) {
        loop {
            let idle = self.idle.notified();
            if !self.state.lock().await.running {
                return;
            }
            idle.await;
        }
    }
}

pub(super) struct CatalogSync {
    global: Arc<Job>,
    retries: HashMap<&'static str, Arc<Job>>,
    clients: HashMap<&'static str, Arc<Job>>,
    clients_paused: std::sync::atomic::AtomicBool,
}

impl Default for CatalogSync {
    fn default() -> Self {
        Self {
            global: Arc::default(),
            clients_paused: std::sync::atomic::AtomicBool::new(false),
            retries: crate::services::agent_connections::APPS
                .iter()
                .copied()
                .filter(|app| *app != "codex")
                .map(|app| (app, Arc::default()))
                .collect(),
            clients: varyai_agent_spec::all_specs()
                .iter()
                .filter(|spec| {
                    spec.capabilities.shared_catalog
                        || spec.capabilities.integration
                            == varyai_agent_spec::IntegrationKind::ManagedBridge
                })
                .map(|spec| (spec.id.as_str(), Arc::default()))
                .collect(),
        }
    }
}

impl CatalogSync {
    pub(super) fn pause_clients(&self, paused: bool) {
        self.clients_paused
            .store(paused, std::sync::atomic::Ordering::Release);
    }

    pub(super) fn clients_paused(&self) -> bool {
        self.clients_paused
            .load(std::sync::atomic::Ordering::Acquire)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub async fn drain(&self) {
        self.global.drain().await;
        futures::future::join_all(self.clients.values().map(|job| job.drain())).await;
        futures::future::join_all(self.retries.values().map(|job| job.drain())).await;
    }
}

impl ProxyService {
    /// The first delivery participates in the caller's barrier; delayed attempts
    /// never hold the switch lock while sleeping or block other clients.
    pub async fn sync_shared_agent_catalog(&self, app: &str) {
        let Some((&app, retry)) = self.catalog_sync.retries.get_key_value(app) else {
            return;
        };
        if !self.deliver_catalog(app, false).await {
            return;
        }
        let service = self.clone();
        retry
            .request(move || {
                let service = service.clone();
                async move {
                    for delay in RETRY_DELAYS {
                        tokio::time::sleep(Duration::from_millis(delay)).await;
                        if !service.deliver_catalog(app, true).await {
                            return;
                        }
                    }
                    log::warn!("[AgentConnections] Catalog delivery still pending: agent={app}");
                }
            })
            .await;
    }

    /// Return true only for a retryable delivery. A retry re-reads the receipt,
    /// port and latest publication instead of replaying an old configuration.
    async fn deliver_catalog(&self, app: &'static str, retry: bool) -> bool {
        let _guard = self.lock_switch_for_app(app).await;
        let connections = &self.intent_runtime.connections;
        if self.catalog_sync.clients_paused()
            || !self.is_running().await
            || !connections.can_sync(app, retry)
        {
            return false;
        }
        let Some(menu) = self.intent_runtime.global_snapshot().ok().flatten() else {
            // Catalog withdrawal is not an authentication decision. Request admission
            // checks the current publication independently, including on every retry.
            return retry;
        };
        let Ok(status) = self.get_status().await else {
            return retry;
        };
        let origin = format!("http://127.0.0.1:{}", status.port);
        let manager = self.agent_connections.clone();
        let runtime = self.intent_runtime.clone();
        let sync = self.catalog_sync.clone();
        let result = tokio::task::spawn_blocking(move || {
            use crate::services::agent_connections::{EMPTY, FAILED, INVALID_CONFIG, PERMISSION_DENIED};
            let connections = &runtime.connections;
            if !manager.owns_admission(app, connections) {
                if connections.active(app) || connections.catalog_pending(app) {
                    connections.revoke(app, "agent_receipt_unavailable");
                }
                return false;
            }
            let result = manager.refresh(app, &menu, &origin);
            if sync.clients_paused() || !connections.can_sync(app, retry) {
                return false;
            }
            match result {
                Ok(Some(receipt)) if connections.publish(&receipt, true).is_ok() => {
                    if retry {
                        log::info!("[AgentConnections] Catalog delivery recovered: agent={app}");
                    }
                    false
                }
                Err(error) if matches!(error.as_str(), FAILED | EMPTY | INVALID_CONFIG | PERMISSION_DENIED)
                    && manager.owns_admission(app, connections) => {
                    // Never install a key on an error. Existing admission remains
                    // usable while the client is replacing its projection.
                    let reason = match error.as_str() {
                        INVALID_CONFIG => "client_config_unreadable",
                        EMPTY => "catalog_empty",
                        PERMISSION_DENIED => "client_file_permission",
                        _ => "projection_failed",
                    };
                    log::warn!("[AgentConnections] Catalog delivery pending: agent={app} reason={reason} retry={retry}");
                    connections.defer_sync(app)
                }
                _ => {
                    connections.revoke(app, "agent_catalog_ownership_lost");
                    false
                }
            }
        }).await;
        match result {
            Ok(pending) => pending,
            Err(_) => {
                log::warn!("[AgentConnections] Catalog worker unavailable: agent={app}");
                connections.defer_sync(app)
            }
        }
    }

    async fn refresh_codex_connection(&self) {
        self.sync_codex_configuration().await;
        if !self.intent_runtime.menu_active() && !self.intent_runtime.menu_refresh_pending() {
            return;
        }
        // Coalesce retries with edits. A later catalog edit can retry even after this
        // bounded window. The switch lock rechecks shutdown and revocation each time.
        for delay in std::iter::once(0).chain(RETRY_DELAYS) {
            if delay != 0 {
                tokio::time::sleep(Duration::from_millis(delay)).await;
                if !self.intent_runtime.menu_refresh_pending() {
                    return;
                }
            }
            if self.catalog_sync.clients_paused() {
                return;
            }
            match self.connect_codex_menu(false, false).await {
                Ok(_) => return,
                Err(error) => {
                    let reason = match error.as_str() {
                        "intentRouting.clientConflict" => "ownership_conflict",
                        "intentRouting.clientFailed" => "projection_failed",
                        "intentRouting.providerUnavailable" | "agentConnections.noModels" => {
                            "no_targets"
                        }
                        "intentRouting.proxyRequired" => "proxy_unavailable",
                        _ => "catalog_failed",
                    };
                    log::warn!("Codex menu refresh failed: reason={reason} delay_ms={delay}");
                }
            }
        }
    }

    pub async fn schedule_routing_refresh(&self) {
        let service = self.clone();
        self.catalog_sync
            .global
            .request(move || {
                let service = service.clone();
                async move {
                    if service.refresh_global_routing().await.is_err() {
                        log::warn!(
                            "Global routing catalog refresh failed; stale targets were revoked"
                        );
                        // A concurrent request may already republish the catalog. Never
                        // restore an old menu or block the next scheduled resource edit.
                        for delay in RETRY_DELAYS {
                            if service.catalog_sync.clients_paused() {
                                return;
                            }
                            tokio::time::sleep(Duration::from_millis(delay)).await;
                            if service.catalog_sync.clients_paused()
                                || service.catalog_sync.global.state.lock().await.dirty
                            {
                                return;
                            }
                            if service.ensure_global_routing().await.is_ok() {
                                break;
                            }
                        }
                    }
                    for (&app, job) in &service.catalog_sync.clients {
                        let service = service.clone();
                        job.request(move || {
                            let service = service.clone();
                            async move {
                                let started = std::time::Instant::now();
                                match app {
                                    "codex" => service.refresh_codex_connection().await,
                                    "trae" => service.sync_shared_trae(false).await,
                                    "trae-intl" => service.sync_shared_trae_intl(false).await,
                                    _ => service.sync_shared_agent_catalog(app).await,
                                }
                                log::info!(
                                    "Routing background sync completed: client={app} elapsed_ms={}",
                                    started.elapsed().as_millis()
                                );
                            }
                        })
                        .await;
                    }
                }
            })
            .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn coalesces_bursts_and_keeps_the_last_edit_during_a_blocked_sync() {
        let job = Arc::new(Job::default());
        let entered = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let revision = Arc::new(AtomicUsize::new(0));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let run = {
            let entered = entered.clone();
            let release = release.clone();
            let revision = revision.clone();
            let seen = seen.clone();
            move || {
                let entered = entered.clone();
                let release = release.clone();
                let revision = revision.clone();
                let seen = seen.clone();
                async move {
                    let current = revision.load(Ordering::SeqCst);
                    seen.lock().await.push(current);
                    if current == 0 {
                        entered.notify_one();
                        release.notified().await;
                    }
                }
            }
        };
        job.request(run.clone()).await;
        entered.notified().await;
        for next in 1..=100 {
            revision.store(next, Ordering::SeqCst);
            job.request(run.clone()).await;
        }
        release.notify_one();
        tokio::time::timeout(Duration::from_secs(2), job.drain())
            .await
            .expect("worker drains");
        assert_eq!(*seen.lock().await, vec![0, 100]);
        revision.store(101, Ordering::SeqCst);
        job.request(run).await;
        tokio::time::timeout(Duration::from_secs(2), job.drain())
            .await
            .expect("worker restarts");
        assert_eq!(*seen.lock().await, vec![0, 100, 101]);
    }
}
