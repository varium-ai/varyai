//! Device-local consent and plans contain model IDs only, never client credentials.
use super::*;

pub const CONSENT: &str = "agentConnections.modelControlConsent";
const UNAVAILABLE: &str = "agentConnections.modelControlUnavailable";
const ADAPTER_REVISION: u32 = 3;

pub fn supports(app: &str) -> bool {
    varyai_agent_spec::AgentId::parse(app).is_some_and(|id| {
        id.spec().capabilities.default_model == varyai_agent_spec::ModelControlMode::DesktopHelper
    })
}

/// Native loopback-debugging clients launch through the OS shell and attach the helper to their verified PID.
#[cfg(any(target_os = "macos", windows, test))]
pub fn uses_native_attach(app: &str) -> bool {
    supports(app) && !super::desktop::launch_arguments(app).is_empty()
}

#[cfg(any(target_os = "macos", windows))]
pub(super) fn launch(app: &str, executable: &Path) -> Result<bool, String> {
    Manager {
        root: crate::config::get_app_config_dir().join("agent-connections"),
    }
    .launch_model_control(app, executable)
}

#[cfg(any(target_os = "macos", windows))]
pub(super) fn attach(app: &str, executable: &Path, pid: u32) -> Result<bool, String> {
    Manager {
        root: crate::config::get_app_config_dir().join("agent-connections"),
    }
    .attach_model_control(app, executable, pid)
}

#[cfg(any(target_os = "macos", windows))]
pub(super) fn authorized(app: &str) -> bool {
    supports(app)
        && Manager {
            root: crate::config::get_app_config_dir().join("agent-connections"),
        }
        .model_control_status(app)
        .is_ok_and(|s| s.authorized)
}

#[cfg(any(target_os = "macos", windows))]
pub(super) fn pending(app: &str) -> bool {
    supports(app)
        && Manager {
            root: crate::config::get_app_config_dir().join("agent-connections"),
        }
        .model_control_status(app)
        .is_ok_and(|s| s.authorized && s.pending)
}

fn adapter_revision_for(app: &str) -> u32 {
    if let Some(helper) = crate::agent_plugin::global_registry()
        .and_then(|registry| registry.get_by_str(app))
        .and_then(|plugin| plugin.default_model())
        .and_then(|adapter| adapter.desktop_helper())
    {
        return helper.adapter_revision;
    }
    varyai_agent_spec::AgentId::parse(app)
        .and_then(|id| id.spec().connection.desktop_helper_revision)
        .unwrap_or(ADAPTER_REVISION)
}

#[cfg(any(target_os = "macos", windows, test))]
fn profile_root_for(app: &str) -> Option<PathBuf> {
    if let Some(helper) = crate::agent_plugin::global_registry()
        .and_then(|registry| registry.get_by_str(app))
        .and_then(|plugin| plugin.default_model())
        .and_then(|adapter| adapter.desktop_helper())
    {
        return helper.profile_root;
    }
    let root = varyai_agent_spec::AgentId::parse(app)
        .and_then(|id| id.spec().connection.desktop_profile_root)?;
    Some(match root {
        varyai_agent_spec::DesktopProfileRoot::WorkBuddyDir => {
            crate::workbuddy_config::get_workbuddy_dir()
        }
        varyai_agent_spec::DesktopProfileRoot::HomeSubpath(subpath) => {
            crate::config::get_home_dir().join(subpath)
        }
    })
}

#[cfg(any(target_os = "macos", windows, test))]
fn sanitize_helper_reason(raw: &str) -> Option<&str> {
    raw.lines().find_map(|line| {
        let value = line.trim().strip_prefix("reason=")?;
        ((1..=48).contains(&value.len())
            && value
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'))
        .then_some(value)
    })
}

#[cfg(any(target_os = "macos", windows, test))]
const APPLYING_GRACE_WINDOW: std::time::Duration = std::time::Duration::from_secs(30);

#[cfg(any(target_os = "macos", windows, test))]
struct ActiveLaunch {
    id: u64,
    revision: String,
    started_at: std::time::Instant,
}

#[cfg(any(target_os = "macos", windows, test))]
static ACTIVE_LAUNCHES: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<PathBuf, ActiveLaunch>>,
> = std::sync::OnceLock::new();

#[cfg(any(target_os = "macos", windows, test))]
static NEXT_LAUNCH_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

#[cfg(any(target_os = "macos", windows, test))]
fn active_launches() -> &'static std::sync::Mutex<std::collections::HashMap<PathBuf, ActiveLaunch>>
{
    ACTIVE_LAUNCHES.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

#[cfg(any(target_os = "macos", windows, test))]
fn register_active_launch(dir: &Path, revision: String) -> u64 {
    let id = NEXT_LAUNCH_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut map = active_launches().lock().unwrap_or_else(|e| e.into_inner());
    map.insert(
        dir.to_path_buf(),
        ActiveLaunch {
            id,
            revision,
            started_at: std::time::Instant::now(),
        },
    );
    id
}

#[cfg(any(target_os = "macos", windows, test))]
fn clear_active_launch(dir: &Path, id: u64) {
    let mut map = active_launches().lock().unwrap_or_else(|e| e.into_inner());
    if map.get(dir).is_some_and(|entry| entry.id == id) {
        map.remove(dir);
    }
}

#[cfg(any(target_os = "macos", windows, test))]
fn clear_active_launch_any(dir: &Path) {
    active_launches()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(dir);
}

#[cfg(not(any(target_os = "macos", windows, test)))]
fn clear_active_launch_any(_dir: &Path) {}

#[cfg(any(target_os = "macos", windows, test))]
fn is_active_launch_applying_at(dir: &Path, revision: &str, now: std::time::Instant) -> bool {
    let mut map = active_launches().lock().unwrap_or_else(|e| e.into_inner());
    let Some(entry) = map.get(dir) else {
        return false;
    };
    if entry.revision != revision
        || now.saturating_duration_since(entry.started_at) >= APPLYING_GRACE_WINDOW
    {
        map.remove(dir);
        return false;
    }
    true
}

#[cfg(any(target_os = "macos", windows, test))]
fn is_active_launch_applying(dir: &Path, revision: &str) -> bool {
    is_active_launch_applying_at(dir, revision, std::time::Instant::now())
}

#[cfg(not(any(target_os = "macos", windows, test)))]
fn is_active_launch_applying(_dir: &Path, _revision: &str) -> bool {
    false
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub authorized: bool,
    pub ready: bool,
    pub pending: bool,
    pub applying: bool,
}

impl Manager {
    pub(super) fn control_dir(&self, app: &str) -> Result<PathBuf, String> {
        if !supports(app) {
            return Err(FAILED.into());
        }
        Ok(self.root.join("model-control").join(app))
    }

    pub fn model_control_status(&self, app: &str) -> Result<Status, String> {
        let dir = self.control_dir(app)?;
        let authorized = read(&dir.join("consent.json"))?.is_some_and(|text| {
            serde_json::from_str::<Value>(&text).is_ok_and(|v| v["version"] == 1)
        });
        let plan = read(&dir.join("plan.json"))?
            .map(|s| serde_json::from_str::<Value>(&s).map_err(|_| FAILED))
            .transpose()?;
        let health =
            read(&dir.join("status.json"))?.and_then(|s| serde_json::from_str::<Value>(&s).ok());
        let ready = plan
            .as_ref()
            .zip(health.as_ref())
            .is_some_and(|(plan, health)| {
                // This is proof of a persisted default, not a live-bridge heartbeat.
                // A normal client reopen must not make an already saved choice pending again.
                health["revision"] == plan["revision"] && health["ready"] == true
            });
        if ready {
            clear_active_launch_any(&dir);
        }
        let pending = authorized && plan.is_some() && !ready;
        let applying = pending
            && plan
                .as_ref()
                .and_then(|p| p["revision"].as_str())
                .is_some_and(|revision| is_active_launch_applying(&dir, revision));
        Ok(Status {
            authorized,
            ready,
            pending,
            applying,
        })
    }

    pub fn authorize_model_control(&self, app: &str, confirmed: bool) -> Result<(), String> {
        let dir = self.control_dir(app)?;
        if !confirmed {
            return Err(CONSENT.into());
        }
        if !cfg!(any(target_os = "macos", target_os = "windows"))
            || crate::commands::reward_node_runtime().is_none()
        {
            return Err(UNAVAILABLE.into());
        }
        atomic_write_private(&dir.join("consent.json"), br#"{"version":1}"#)
            .map_err(|_| FAILED.into())
    }

    pub fn sync_model_control(&self, receipt: &Receipt, restore: bool) -> Result<(), String> {
        if !supports(&receipt.app) || !self.model_control_status(&receipt.app)?.authorized {
            return Ok(());
        }
        use sha2::{Digest, Sha256};
        let adapter_revision = adapter_revision_for(&receipt.app);
        let model = super::model_wire(
            &receipt.model_map,
            receipt.visible_models.as_deref(),
            &receipt.model,
        );
        let revision = format!(
            "{:x}",
            Sha256::digest(
                serde_json::to_vec(&json!([
                    adapter_revision,
                    receipt.model,
                    model,
                    receipt.applied_at_ms,
                    restore
                ]))
                .map_err(|_| FAILED)?
            )
        );
        let plan = json!({"app":receipt.app,"revision":revision,"model":model,"restore":restore,"adapterRevision":adapter_revision});
        atomic_write_private(
            &self.control_dir(&receipt.app)?.join("plan.json"),
            &serde_json::to_vec(&plan).map_err(|_| FAILED)?,
        )
        .map_err(|_| FAILED.into())
    }

    #[cfg(any(target_os = "macos", windows))]
    fn spawn_helper(
        &self,
        app: &str,
        executable: &Path,
        mode: &'static str,
        extra_args: &[String],
    ) -> Result<bool, String> {
        if !supports(app) {
            return Ok(false);
        }
        let status = self.model_control_status(app)?;
        if !status.authorized || !status.pending {
            return Ok(false);
        }
        if !executable.is_absolute() {
            return Err(FAILED.into());
        }
        let dir = self.control_dir(app)?;
        let Some(plan_text) = read(&dir.join("plan.json"))? else {
            return Ok(false);
        };
        let plan: Value = serde_json::from_str(&plan_text).map_err(|_| FAILED)?;
        let revision = plan["revision"]
            .as_str()
            .map(ToOwned::to_owned)
            .ok_or(FAILED)?;
        let node = crate::commands::reward_node_runtime().ok_or(UNAVAILABLE)?;
        for (name, source) in [
            (
                "agent.cjs",
                include_str!("../../../../../resources/model-default/agent.cjs"),
            ),
            (
                "renderer.cjs",
                include_str!("../../../../../resources/model-default/renderer.cjs"),
            ),
            (
                "conversations.cjs",
                include_str!("../../../../../resources/model-default/conversations.cjs"),
            ),
        ] {
            atomic_write_private(&dir.join(name), source.as_bytes()).map_err(|_| FAILED)?;
        }
        let _ = fs::remove_file(dir.join("status.json"));
        let mut command = std::process::Command::new(node);
        super::loopback::for_child(&mut command, app);
        command
            .arg(dir.join("agent.cjs"))
            .arg(executable)
            .arg(&dir)
            .args(extra_args)
            .env_remove("NODE_OPTIONS")
            .env_remove("ELECTRON_RUN_AS_NODE")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped());
        if let Some(profile_root) = profile_root_for(app) {
            command.env("VARYAI_MODEL_CONTROL_PROFILE_ROOT", profile_root);
        } else {
            command.env_remove("VARYAI_MODEL_CONTROL_PROFILE_ROOT");
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000 | 0x00000200);
        }
        let mut child = command.spawn().map_err(|_| {
            log::warn!("[ModelControl] helper_spawn_failed app={app} mode={mode}");
            UNAVAILABLE
        })?;
        let stderr = child.stderr.take();
        let launch_id = register_active_launch(&dir, revision);
        let active_dir = dir.clone();
        let app_name = app.to_owned();
        log::info!("[ModelControl] helper_started app={app} mode={mode}");
        std::thread::spawn(move || {
            let mut reason_buf = Vec::new();
            if let Some(stderr) = stderr {
                use std::io::Read;
                let _ = stderr.take(128).read_to_end(&mut reason_buf);
            }
            let wait_result = child.wait();
            clear_active_launch(&active_dir, launch_id);
            let raw = String::from_utf8_lossy(&reason_buf);
            let reason = sanitize_helper_reason(&raw).unwrap_or("none");
            match wait_result {
                Ok(exit) if exit.success() => {
                    log::info!(
                        "[ModelControl] helper_exited app={app_name} mode={mode} status=ok reason={reason}"
                    );
                }
                Ok(exit) => {
                    log::warn!(
                        "[ModelControl] helper_exited app={app_name} mode={mode} code={:?} reason={reason}",
                        exit.code()
                    );
                }
                Err(_) => {
                    log::warn!(
                        "[ModelControl] helper_wait_failed app={app_name} mode={mode} reason={reason}"
                    );
                }
            }
        });
        // Launch acceptance is distinct from model readback; the UI keeps the pending state.
        Ok(true)
    }

    /// Called only by an explicitly requested, identity-checked native launch.
    #[cfg(any(target_os = "macos", windows))]
    pub(super) fn launch_model_control(
        &self,
        app: &str,
        executable: &Path,
    ) -> Result<bool, String> {
        let extra_args = super::desktop::launch_arguments(app)
            .iter()
            .map(|arg| (*arg).to_owned())
            .collect::<Vec<_>>();
        self.spawn_helper(app, executable, "launch", &extra_args)
    }

    /// Attach the model-control helper to a freshly launched, identity-verified desktop PID.
    #[cfg(any(target_os = "macos", windows))]
    pub(super) fn attach_model_control(
        &self,
        app: &str,
        executable: &Path,
        pid: u32,
    ) -> Result<bool, String> {
        if !supports(app) {
            return Ok(false);
        }
        if pid == 0 || pid > i32::MAX as u32 {
            return Err(FAILED.into());
        }
        self.spawn_helper(app, executable, "attach", &[format!("--attach-pid={pid}")])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unchanged_gateway_resume_keeps_workbuddy_default_readback() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let manager = Manager {
            root: dir.path().into(),
        };
        for app in ["workbuddy", "workbuddy-ai"] {
            let control = manager.control_dir(app)?;
            atomic_write_private(&control.join("consent.json"), br#"{"version":1}"#)
                .map_err(|_| FAILED)?;
            let before = Receipt {
                app: app.into(),
                token: "synthetic-credential".into(),
                model: "synthetic-model".into(),
                model_map: BTreeMap::new(),
                visible_models: None,
                files: vec![],
                suspended: true,
                applied_at_ms: Some(1000),
            };
            manager.sync_model_control(&before, false)?;
            let plan: Value =
                serde_json::from_str(&read(&control.join("plan.json"))?.ok_or(FAILED)?)
                    .map_err(|_| FAILED)?;
            atomic_write_private(
                &control.join("status.json"),
                &serde_json::to_vec(&json!({"revision":plan["revision"],"ready":true}))
                    .map_err(|_| FAILED)?,
            )
            .map_err(|_| FAILED)?;
            let mut resumed = before.clone();
            resumed.suspended = false;
            resumed.applied_at_ms = Some(9000);
            resumed.applied_at_ms = startup::resumed_applied_at(&before, &resumed, Some(false));
            manager.sync_model_control(&resumed, false)?;
            let status = manager.model_control_status(app)?;
            assert!(status.ready && !status.pending, "{app}");
            resumed.model = "synthetic-other-model".into();
            manager.sync_model_control(&resumed, false)?;
            assert!(manager.model_control_status(app)?.pending, "{app}");
        }
        Ok(())
    }
    #[test]
    fn desktop_adapters_version_their_persisted_defaults_independently() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let manager = Manager {
            root: dir.path().into(),
        };
        for (app, expected) in [("workbuddy", 3), ("workbuddy-ai", 3), ("qoder", 2)] {
            let control = manager.control_dir(app)?;
            atomic_write_private(&control.join("consent.json"), br#"{"version":1}"#)
                .map_err(|_| FAILED)?;
            manager.sync_model_control(
                &Receipt {
                    app: app.into(),
                    token: "synthetic-credential".into(),
                    model: "synthetic-model".into(),
                    model_map: BTreeMap::new(),
                    visible_models: None,
                    files: vec![],
                    suspended: false,
                    applied_at_ms: Some(123),
                },
                false,
            )?;
            let plan: Value =
                serde_json::from_str(&read(&control.join("plan.json"))?.ok_or(FAILED)?)
                    .map_err(|_| FAILED)?;
            assert_eq!(plan["adapterRevision"], expected);
            assert_eq!(plan["model"], "synthetic-model");
            assert!(!plan.to_string().contains("synthetic-credential"));
        }
        Ok(())
    }

    #[test]
    fn control_requires_explicit_device_local_consent_and_exact_persisted_readback(
    ) -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let manager = Manager {
            root: dir.path().into(),
        };
        assert!(!manager.model_control_status("qoder")?.authorized);
        #[cfg(any(target_os = "macos", windows))]
        assert!(!manager.launch_model_control("qoder", Path::new("/synthetic/missing-client"))?);
        assert_eq!(
            manager.authorize_model_control("qoder", false),
            Err(CONSENT.into())
        );
        assert!(manager.control_dir("browser").is_err());
        let control = manager.control_dir("qoder")?;
        atomic_write_private(&control.join("consent.json"), br#"{"version":1}"#)
            .map_err(|_| FAILED)?;
        atomic_write_private(&control.join("plan.json"), br#"{"revision":"new"}"#)
            .map_err(|_| FAILED)?;
        for (revision, time, expected) in [
            ("old", chrono::Utc::now().timestamp_millis(), false),
            ("new", 1, true),
            ("new", chrono::Utc::now().timestamp_millis(), true),
        ] {
            atomic_write_private(
                &control.join("status.json"),
                &serde_json::to_vec(&json!({"revision":revision,"ready":true,"updatedAt":time}))
                    .map_err(|_| FAILED)?,
            )
            .map_err(|_| FAILED)?;
            assert_eq!(manager.model_control_status("qoder")?.ready, expected);
        }
        Ok(())
    }

    #[test]
    fn model_control_plans_exclude_connection_credentials_and_profile_exports() -> Result<(), String>
    {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let manager = Manager {
            root: dir.path().into(),
        };
        let control = manager.control_dir("qoder")?;
        atomic_write_private(&control.join("consent.json"), br#"{"version":1}"#)
            .map_err(|_| FAILED)?;
        let receipt = Receipt {
            app: "qoder".into(),
            token: "synthetic-connection-secret".into(),
            model: "synthetic-model".into(),
            model_map: BTreeMap::from([
                ("a-previous-name".into(), "synthetic-model".into()),
                ("Zeta Model".into(), "synthetic-model".into()),
            ]),
            visible_models: Some(vec!["Zeta Model".into()]),
            files: vec![],
            suspended: false,
            applied_at_ms: Some(123),
        };
        manager.sync_model_control(&receipt, false)?;
        let plan = read(&control.join("plan.json"))?.ok_or(FAILED)?;
        assert!(!plan.contains(&receipt.token));
        assert_eq!(
            serde_json::from_str::<Value>(&plan).map_err(|_| FAILED)?["model"],
            "Zeta Model"
        );
        assert_eq!(
            manager.profile_paths("qoder")?,
            vec![manager.path("qoder")?]
        );
        Ok(())
    }

    #[test]
    fn active_launch_reports_applying_until_ready_or_expired_or_superseded() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let manager = Manager {
            root: dir.path().into(),
        };
        for app in ["workbuddy", "workbuddy-ai", "qoder"] {
            let control = manager.control_dir(app)?;
            atomic_write_private(&control.join("consent.json"), br#"{"version":1}"#)
                .map_err(|_| FAILED)?;
            let receipt = Receipt {
                app: app.into(),
                token: "synthetic-credential".into(),
                model: "synthetic-model".into(),
                model_map: BTreeMap::new(),
                visible_models: None,
                files: vec![],
                suspended: false,
                applied_at_ms: Some(1000),
            };
            manager.sync_model_control(&receipt, false)?;
            let plan: Value =
                serde_json::from_str(&read(&control.join("plan.json"))?.ok_or(FAILED)?)
                    .map_err(|_| FAILED)?;
            let revision = plan["revision"].as_str().ok_or(FAILED)?.to_owned();

            let before = manager.model_control_status(app)?;
            assert!(before.pending && !before.applying && !before.ready, "{app}");

            let first_launch = register_active_launch(&control, revision.clone());
            let active = manager.model_control_status(app)?;
            assert!(active.pending && active.applying && !active.ready, "{app}");

            // Superseded by a newer launch: clearing the stale launch ID must not clear the new one.
            let second_launch = register_active_launch(&control, revision.clone());
            clear_active_launch(&control, first_launch);
            assert!(manager.model_control_status(app)?.applying, "{app}");

            // Grace window expiration drops applying back to false.
            assert!(!is_active_launch_applying_at(
                &control,
                &revision,
                std::time::Instant::now() + APPLYING_GRACE_WINDOW,
            ));
            assert!(!manager.model_control_status(app)?.applying, "{app}");

            // Re-register and verify matching helper exit clears applying immediately.
            let third_launch = register_active_launch(&control, revision.clone());
            assert!(manager.model_control_status(app)?.applying, "{app}");
            clear_active_launch(&control, third_launch);
            clear_active_launch(&control, second_launch);
            let exited = manager.model_control_status(app)?;
            assert!(exited.pending && !exited.applying && !exited.ready, "{app}");

            // Model change invalidates previous launch revision immediately.
            let fourth_launch = register_active_launch(&control, revision.clone());
            let mut next_receipt = receipt.clone();
            next_receipt.model = "synthetic-next-model".into();
            next_receipt.applied_at_ms = Some(2000);
            manager.sync_model_control(&next_receipt, false)?;
            let changed = manager.model_control_status(app)?;
            assert!(
                changed.pending && !changed.applying && !changed.ready,
                "{app}"
            );
            clear_active_launch(&control, fourth_launch);

            // Matching status.json ready=true clears both pending and applying.
            let next_plan: Value =
                serde_json::from_str(&read(&control.join("plan.json"))?.ok_or(FAILED)?)
                    .map_err(|_| FAILED)?;
            let next_revision = next_plan["revision"].as_str().ok_or(FAILED)?.to_owned();
            let fifth_launch = register_active_launch(&control, next_revision.clone());
            assert!(manager.model_control_status(app)?.applying, "{app}");
            atomic_write_private(
                &control.join("status.json"),
                &serde_json::to_vec(&json!({"revision": next_revision, "ready": true}))
                    .map_err(|_| FAILED)?,
            )
            .map_err(|_| FAILED)?;
            let ready = manager.model_control_status(app)?;
            assert!(ready.ready && !ready.pending && !ready.applying, "{app}");
            clear_active_launch(&control, fifth_launch);

            // Launching when model control is already synced must not re-run the helper or clear status.json.
            #[cfg(any(target_os = "macos", windows))]
            {
                assert!(
                    !manager.launch_model_control(app, Path::new("/synthetic/client"))?,
                    "{app} must skip helper launch when pending == false"
                );
                assert!(control.join("status.json").is_file(), "{app}");
            }
        }
        Ok(())
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn launch_model_control_returns_false_for_all_non_model_control_agents() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let manager = Manager {
            root: dir.path().into(),
        };
        let mut checked = 0;
        for app in crate::app_config::AppType::all() {
            let id = app.as_str();
            if supports(id) {
                continue;
            }
            assert_eq!(
                manager.launch_model_control(id, Path::new("/synthetic/client")),
                Ok(false),
                "{id} must skip model-control launch without failing"
            );
            checked += 1;
        }
        assert!(checked >= 17, "expected all non-model-control agents");
        assert_eq!(
            manager.launch_model_control("unknown", Path::new("/synthetic/client")),
            Ok(false)
        );
        Ok(())
    }

    #[test]
    fn loopback_model_control_clients_use_native_attach_and_other_agents_do_not() {
        for app in crate::app_config::AppType::all() {
            let id = app.as_str();
            let expected = matches!(id, "workbuddy" | "workbuddy-ai" | "qoder");
            assert_eq!(uses_native_attach(id), expected, "{id}");
        }
        assert!(!uses_native_attach("unknown"));
    }

    #[test]
    fn helper_reason_sanitizer_accepts_only_static_lowercase_codes() {
        assert_eq!(
            sanitize_helper_reason("reason=missing_resources\n"),
            Some("missing_resources")
        );
        assert_eq!(
            sanitize_helper_reason("noise\nreason=port_timeout\r\n"),
            Some("port_timeout")
        );
        for rejected in [
            "",
            "reason=",
            "reason=C:\\Users\\private\\WorkBuddy.exe",
            "reason=UPPERCASE",
            "reason=has space",
            "reason=path/separator",
            &format!("reason={}", "a".repeat(49)),
        ] {
            assert_eq!(sanitize_helper_reason(rejected), None, "{rejected}");
        }
    }

    #[test]
    fn profile_root_resolution_isolates_workbuddy_editions_and_omits_other_agents() {
        let custom = tempfile::tempdir().unwrap();
        crate::workbuddy_config::with_test_dir(custom.path(), || {
            assert_eq!(
                profile_root_for("workbuddy"),
                Some(custom.path().to_path_buf())
            );
            assert_eq!(
                profile_root_for("workbuddy-ai"),
                Some(crate::config::get_home_dir().join(".workbuddy-ai"))
            );
            assert_eq!(profile_root_for("qoder"), None);
            assert_eq!(profile_root_for("doubaowork"), None);
        });
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn attach_model_control_validates_pid_authorization_and_all_non_model_control_agents(
    ) -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let manager = Manager {
            root: dir.path().into(),
        };
        for app in crate::app_config::AppType::all() {
            let id = app.as_str();
            if supports(id) {
                continue;
            }
            assert_eq!(
                manager.attach_model_control(id, Path::new("/synthetic/client"), 1234),
                Ok(false),
                "{id}"
            );
        }
        for app in ["workbuddy", "workbuddy-ai", "qoder"] {
            assert_eq!(
                manager.attach_model_control(app, Path::new("/synthetic/client"), 0),
                Err(FAILED.into()),
                "{app}"
            );
            assert_eq!(
                manager.attach_model_control(app, Path::new("/synthetic/client"), 1234),
                Ok(false),
                "{app} unauthorized must return Ok(false)"
            );
        }
        Ok(())
    }
}
