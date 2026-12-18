//! Follow settled Codex routing changes through the desktop app's own app-server.
//! Automatic refreshes wait for idle. Confirmed manual restarts use the separate
//! desktop lifecycle. Windows recovery applies only when an ended server has no replacement.
use std::path::Path;

mod activity;
pub use varyai_backend::services::codex_app_server::{
    catalog_fingerprint, catalog_sample, config_doc, fingerprint, freshness, modified_us, read,
    selected_profile,
};
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(any(windows, test))]
mod windows;
#[cfg(windows)]
use windows as platform;
#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Instance {
    pid: i32,
    started_us: u64,
}

pub use varyai_backend::services::agent_connections::ReloadState;

struct Server {
    identity: Instance,
    route: [u8; 32],
    catalog: Option<[u8; 32]>,
    catalog_stale: bool,
    attempted: bool,
    attempts: u8,
}

#[derive(Default)]
struct Monitor {
    route: Option<[u8; 32]>,
    catalog: Option<[u8; 32]>,
    running: Vec<Server>,
    pending: Option<Pending>,
    changed_at: u64,
    failed: bool,
}

struct Pending {
    old: Vec<Instance>,
    last_attempt: Vec<Instance>,
    deadline: Option<u64>,
    replacement_deadline: Option<u64>,
}

#[derive(Debug, PartialEq, Eq)]
enum Action {
    None,
    Restart(Vec<Instance>),
    Recovered,
    TimedOut,
}

impl Monitor {
    fn defer(&mut self) {
        if let Some(pending) = &mut self.pending {
            for server in &mut self.running {
                if pending.last_attempt.contains(&server.identity) {
                    server.attempts = server.attempts.saturating_sub(1);
                    server.attempted = server.attempts > 0;
                }
            }
            pending.last_attempt.clear();
            if !self.running.iter().any(|server| server.attempted) {
                pending.deadline = None;
            }
        }
    }

    fn observe_catalog(&mut self, catalog: Option<[u8; 32]>, modified_us: Option<u64>) {
        if let Some(catalog) = catalog {
            self.catalog = Some(catalog);
            for server in &mut self.running {
                if server.catalog.is_none() {
                    server.catalog = Some(catalog);
                    // At startup the previous catalog digest isn't known. A file
                    // definitely newer than this server is a manual-refresh hint.
                    server.catalog_stale = modified_us.is_some_and(|modified| {
                        modified > server.identity.started_us.saturating_add(2_000_000)
                    });
                }
            }
        }
    }

    fn snapshot(&self) -> ReloadState {
        if let Some(pending) = &self.pending {
            if self
                .running
                .iter()
                .any(|server| pending.old.contains(&server.identity) && server.attempted)
                || pending.deadline.is_some()
                || pending.replacement_deadline.is_some()
            {
                return ReloadState::Restarting;
            }
            return ReloadState::WaitingForIdle;
        }
        if self.failed {
            return ReloadState::Failed;
        }
        if self.running.is_empty() {
            return ReloadState::Stopped;
        }
        if self.catalog.is_some()
            && self
                .running
                .iter()
                .any(|server| server.catalog_stale || server.catalog != self.catalog)
        {
            return ReloadState::StaleCatalog;
        }
        ReloadState::Current
    }

    fn observe(&mut self, route: [u8; 32], running: Vec<Instance>, busy: bool, now: u64) -> Action {
        let changed = self.route != Some(route);
        if changed {
            self.route = Some(route);
            self.changed_at = now;
        }
        self.running
            .retain(|server| running.contains(&server.identity));
        for identity in running {
            if !self
                .running
                .iter()
                .any(|server| server.identity == identity)
            {
                // A new identity reads the configuration afresh, including on PID reuse.
                self.failed = false;
                self.running.push(Server {
                    identity,
                    route,
                    catalog: None,
                    catalog_stale: false,
                    attempted: false,
                    attempts: 0,
                });
            }
        }
        let stale: Vec<_> = self
            .running
            .iter()
            .filter(|server| server.route != route && server.attempts < 3)
            .map(|server| server.identity.clone())
            .collect();
        if !stale.is_empty() {
            let pending = self.pending.get_or_insert_with(|| Pending {
                old: Vec::new(),
                last_attempt: Vec::new(),
                deadline: None,
                replacement_deadline: None,
            });
            for identity in stale {
                if !pending.old.contains(&identity) {
                    pending.old.push(identity);
                }
            }
            self.failed = false;
        }
        let Some(pending) = &mut self.pending else {
            return Action::None;
        };
        // A route reverted before any signal no longer needs a restart. Already
        // attempted identities keep their deadline across subsequent changes.
        pending.old.retain(|identity| {
            self.running
                .iter()
                .find(|server| &server.identity == identity)
                .is_none_or(|server| server.attempted || server.route != route)
        });
        if pending.old.is_empty() {
            self.pending = None;
            return Action::None;
        }
        let old: Vec<_> = self
            .running
            .iter()
            .filter(|server| pending.old.contains(&server.identity))
            .collect();
        if old.is_empty() && !self.running.is_empty() {
            self.pending = None;
            self.failed = false;
            return Action::Recovered;
        }
        // Exiting the old process and receiving a replacement are separate
        // phases. A slow exit must not consume the replacement's 30-second
        // allowance or trigger Windows desktop recovery as the old server exits.
        let deadline = if old.is_empty() {
            Some(
                *pending
                    .replacement_deadline
                    .get_or_insert(now.saturating_add(30)),
            )
        } else {
            pending.replacement_deadline = None;
            pending.deadline
        };
        if deadline.is_some_and(|deadline| now >= deadline) {
            self.pending = None;
            self.failed = true;
            return Action::TimedOut;
        }
        if !old.is_empty() && !busy && now.saturating_sub(self.changed_at) >= 3 {
            let targets: Vec<_> = old
                .into_iter()
                .filter(|server| server.attempts < 3)
                .map(|server| server.identity.clone())
                .collect();
            if !targets.is_empty() {
                for server in &mut self.running {
                    if targets.contains(&server.identity) {
                        server.attempted = true;
                        server.attempts += 1;
                    }
                }
                pending.last_attempt = targets.clone();
                pending.deadline.get_or_insert(now.saturating_add(20));
                return Action::Restart(targets);
            }
        }
        Action::None
    }
}

fn terminate_targets(
    targets: &[Instance],
    mut terminate: impl FnMut(&Instance) -> Result<(), ()>,
) -> Vec<Instance> {
    targets
        .iter()
        .filter(|target| terminate(target).is_err())
        .cloned()
        .collect()
}

fn files_unchanged(config: &Path, route: [u8; 32], catalog: Option<[u8; 32]>) -> bool {
    catalog.is_some_and(|catalog| {
        fingerprint(config).ok() == Some(route) && catalog_fingerprint(config).ok() == Some(catalog)
    })
}

#[cfg(any(target_os = "macos", windows))]
pub struct Worker {
    stop: tokio::sync::watch::Sender<bool>,
    task: Option<tokio::task::JoinHandle<()>>,
    state: std::sync::Arc<std::sync::Mutex<ReloadState>>,
    first_sample: tokio::sync::watch::Receiver<bool>,
}

#[cfg(any(target_os = "macos", windows))]
impl Worker {
    pub fn snapshot(&self) -> ReloadState {
        self.state
            .lock()
            .map(|state| *state)
            .unwrap_or(ReloadState::Failed)
    }

    pub fn first_sample_receiver(&self) -> tokio::sync::watch::Receiver<bool> {
        self.first_sample.clone()
    }

    pub async fn stop(mut self) {
        let _ = self.stop.send(true);
        if let Some(mut task) = self.task.take() {
            if tokio::time::timeout(std::time::Duration::from_secs(2), &mut task)
                .await
                .is_err()
            {
                task.abort();
            }
        }
    }
}

#[cfg(any(target_os = "macos", windows))]
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

#[cfg(any(target_os = "macos", windows))]
impl varyai_backend::services::codex_app_server::CodexAppServerWorker for Worker {
    fn snapshot(&self) -> ReloadState {
        Worker::snapshot(self)
    }

    fn first_sample_receiver(&self) -> tokio::sync::watch::Receiver<bool> {
        Worker::first_sample_receiver(self)
    }

    fn stop(self: Box<Self>) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
        Box::pin((*self).stop())
    }
}

#[cfg(any(target_os = "macos", windows))]
pub fn start_boxed(
    manager: std::sync::Weak<varyai_backend::services::intent_routing::client::Manager>,
    locks: varyai_backend::proxy::switch_lock::SwitchLockManager,
    requests: std::sync::Arc<varyai_backend::proxy::client_activity::Activity>,
    desktop: std::sync::Arc<varyai_backend::services::agent_connections::Manager>,
) -> Box<dyn varyai_backend::services::codex_app_server::CodexAppServerWorker> {
    Box::new(start(manager, locks, requests, desktop))
}

#[cfg(any(target_os = "macos", windows))]
pub fn start(
    manager: std::sync::Weak<varyai_backend::services::intent_routing::client::Manager>,
    locks: varyai_backend::proxy::switch_lock::SwitchLockManager,
    requests: std::sync::Arc<varyai_backend::proxy::client_activity::Activity>,
    desktop: std::sync::Arc<varyai_backend::services::agent_connections::Manager>,
) -> Worker {
    let state = std::sync::Arc::new(std::sync::Mutex::new(ReloadState::Stopped));
    let worker_state = state.clone();
    let (stop_tx, mut stop_rx) = tokio::sync::watch::channel(false);
    let (ready_tx, ready_rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(async move {
        let mut monitor = Monitor::default();
        let clock = std::time::Instant::now();
        loop {
            if *stop_rx.borrow() {
                break;
            }
            let Some(manager) = manager.upgrade() else {
                break;
            };
            let guard = locks.lock_for_app("codex").await;
            if *stop_rx.borrow() {
                drop(guard);
                break;
            }
            let config = manager.config_path().to_owned();
            let needs_activity = monitor.pending.is_some();
            let previous_route = monitor.route;
            let sample_config = config.clone();
            let sample_requests = requests.clone();
            let sample_desktop = desktop.clone();
            let sample_stop = stop_rx.clone();
            let sample = tokio::task::spawn_blocking(move || {
                if *sample_stop.borrow() {
                    return Err(());
                }
                let home = sample_config.parent().ok_or(())?;
                let route = fingerprint(&sample_config)?;
                let freshness = sample_desktop
                    .codex_startup_freshness(&sample_config)
                    .map_err(|_| ())?;
                let catalog = catalog_sample(&sample_config).ok().map(|(digest, _)| {
                    (
                        digest,
                        freshness.catalog_changed_us.max(freshness.route_changed_us),
                    )
                });
                let processes = platform::instances(home)?;
                let since = processes.iter().map(|p| p.started_us).min().unwrap_or(0);
                let busy = (needs_activity
                    || previous_route.is_some_and(|previous| previous != route))
                    && (catalog.is_none()
                        || sample_requests.busy()
                        || activity::busy(home, since).unwrap_or(true));
                Ok::<_, ()>((route, catalog, processes, busy))
            })
            .await;
            if let Ok(Ok((route, catalog, processes, busy))) = sample {
                let now = clock.elapsed().as_secs();
                let action = monitor.observe(route, processes, busy, now);
                monitor.observe_catalog(
                    catalog.map(|sample| sample.0),
                    catalog.map(|sample| sample.1),
                );
                if let Ok(mut state) = worker_state.lock() {
                    *state = monitor.snapshot();
                }
                match action {
                    Action::Restart(targets) => {
                        let client = manager.clone();
                        let final_requests = requests.clone();
                        let restart_stop = stop_rx.clone();
                        let result = tokio::task::spawn_blocking(move || {
                            if *restart_stop.borrow() {
                                return Ok(None);
                            }
                            let home = config.parent().ok_or(())?;
                            let since = targets.iter().map(|p| p.started_us).min().ok_or(())?;
                            // An external writer or a newly started turn always wins.
                            if !files_unchanged(&config, route, catalog.map(|sample| sample.0))
                                || final_requests.busy()
                                || activity::busy(home, since).unwrap_or(true)
                            {
                                return Ok(None);
                            }
                            if client.sync_threads().is_err() {
                                log::warn!("Codex conversation provider recovery remains pending");
                            }
                            if *restart_stop.borrow()
                                || !files_unchanged(&config, route, catalog.map(|sample| sample.0))
                                || final_requests.busy()
                                || activity::busy(home, since).unwrap_or(true)
                            {
                                return Ok(None);
                            }
                            let failed = terminate_targets(&targets, |target| {
                                platform::terminate(target, home)
                            });
                            Ok::<_, ()>(Some(failed))
                        })
                        .await;
                        match result {
                            Ok(Ok(Some(failed))) => {
                                if failed.is_empty() {
                                    log::info!("Codex routing changed; waiting for the desktop app-server to restart");
                                } else {
                                    log::warn!("Codex app-server restart remains pending");
                                }
                            }
                            Ok(Ok(None)) => monitor.defer(),
                            _ => {
                                log::warn!("Codex app-server restart unavailable");
                            }
                        }
                    }
                    Action::Recovered => {
                        let _ = tokio::task::spawn_blocking(move || manager.sync_threads()).await;
                        log::info!(
                            "Codex desktop app-server replacement observed after routing change"
                        );
                    }
                    Action::TimedOut => {
                        log::warn!("Codex desktop app-server restart did not recover within the wait period");
                        #[cfg(windows)]
                        if monitor.running.is_empty() {
                            let recovery_requests = requests.clone();
                            let recovery = tokio::task::spawn_blocking(move || {
                                let home = config
                                    .parent()
                                    .ok_or_else(|| "agentConnections.restartFailed".to_owned())?;
                                varyai_backend::services::agent_connections::desktop::recover_codex(
                                    || {
                                        files_unchanged(
                                            &config,
                                            route,
                                            catalog.map(|sample| sample.0),
                                        ) && !recovery_requests.busy()
                                            && !activity::busy(home, 0).unwrap_or(true)
                                            && platform::instances(home)
                                                .is_ok_and(|servers| servers.is_empty())
                                    },
                                )
                            })
                            .await;
                            if matches!(recovery, Ok(Ok(()))) {
                                monitor.failed = false;
                            } else {
                                log::warn!("Codex desktop recovery remains unavailable");
                            }
                        }
                    }
                    Action::None => {}
                }
            } else {
                // A failed read is not evidence of a stable final configuration.
                monitor.changed_at = clock.elapsed().as_secs();
            }
            if let Ok(mut state) = worker_state.lock() {
                *state = monitor.snapshot();
            }
            let _ = ready_tx.send(true);
            drop(guard);
            if *stop_rx.borrow() {
                break;
            }
            tokio::select! {
                _ = tokio::time::sleep(std::time::Duration::from_secs(2)) => {}
                _ = stop_rx.changed() => break,
            }
        }
    });
    Worker {
        stop: stop_tx,
        task: Some(task),
        state,
        first_sample: ready_rx,
    }
}
