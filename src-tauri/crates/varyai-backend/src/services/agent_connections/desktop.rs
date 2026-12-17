//! Desktop configuration freshness is independent of field ownership.
use serde::Serialize;
#[cfg(any(target_os = "windows", test))]
mod windows;
#[cfg(any(target_os = "macos", test))]
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    Stopped,
    Current,
    RestartRequired,
    #[cfg(any(target_os = "macos", target_os = "windows", test))]
    Unknown,
    #[cfg(not(target_os = "macos"))]
    Unsupported,
}

#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Debug, PartialEq, Eq)]
struct Instance {
    pid: i32,
    bundle: PathBuf,
    launched_ms: Option<i64>,
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn started_before_change(launched_ms: i64, applied_ms: i64) -> bool {
    launched_ms < applied_ms.saturating_sub(1000)
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn launched_since_times(times: impl Iterator<Item = Option<i64>>, since_ms: i64) -> Option<bool> {
    let mut unknown = false;
    for time in times {
        match time {
            Some(time) if !started_before_change(time, since_ms) => return Some(true),
            None => unknown = true,
            _ => {}
        }
    }
    if unknown {
        None
    } else {
        Some(false)
    }
}

pub(super) fn launched_since(app: &str, since_ms: i64) -> Option<bool> {
    if !supports_restart(app) {
        return Some(false);
    }
    #[cfg(target_os = "macos")]
    {
        let instances = macos::Native::new(app).instances().ok()?;
        launched_since_times(
            instances.iter().map(|instance| instance.launched_ms),
            since_ms,
        )
    }
    #[cfg(target_os = "windows")]
    {
        windows::launched_since(app, since_ms)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = since_ms;
        None
    }
}

#[cfg(any(target_os = "macos", test))]
fn assess(instances: &[Instance], applied_ms: Option<i64>) -> State {
    if instances.is_empty() {
        return State::Stopped;
    }
    let Some(applied_ms) = applied_ms else {
        return State::Unknown;
    };
    if instances.iter().any(|instance| {
        instance
            .launched_ms
            .is_some_and(|time| started_before_change(time, applied_ms))
    }) {
        return State::RestartRequired;
    }
    if instances
        .iter()
        .any(|instance| instance.launched_ms.is_none())
    {
        State::Unknown
    } else {
        State::Current
    }
}

pub fn supports_restart(app: &str) -> bool {
    // Desktop apps with a stable install identity can offer a verified quit/reopen.
    // CLI-only agents still require a new session instead of process restart.
    matches!(
        app,
        "claude-desktop"
            | "workbuddy"
            | "workbuddy-ai"
            | "codex"
            | "qoder"
            | "trae"
            | "trae-intl"
            | "doubaowork"
            | "kimi"
            | "zcode"
            | "deepseek-harness"
            | "t3code"
            | "bosagent"
            | "hermes"
    )
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
pub fn launch_arguments(app: &str) -> &'static [&'static str] {
    if matches!(app, "doubaowork" | "workbuddy" | "workbuddy-ai" | "qoder") {
        &[
            "--remote-debugging-port=0",
            "--remote-debugging-address=127.0.0.1",
        ]
    } else {
        &[]
    }
}

#[cfg(any(target_os = "macos", test))]
fn bundle_ids(app: &str) -> &'static [&'static str] {
    match app {
        "claude-desktop" => &["com.anthropic.claudefordesktop"],
        "workbuddy" => &["com.tencent.workbuddy.mac"],
        "workbuddy-ai" => &["com.workbuddy.workbuddy-ai"],
        "codex" => &["com.openai.codex"],
        "hermes" => &["com.nousresearch.hermes-bundled", "com.nousresearch.hermes"],
        "qoder" => &["com.qodercn.app"],
        "trae" => &["cn.trae.app"],
        "trae-intl" => &["com.trae.app"],
        "doubaowork" => &["com.work.pc.doubao"],
        "kimi" => &["com.kimi.code.desktop"],
        "zcode" => &["dev.zcode.app"],
        "deepseek-harness" => &["com.deepseek.dsh"],
        "bosagent" => super::bosagent::MACOS_BUNDLE_IDS,
        "t3code" => &["com.t3tools.t3code"],
        _ => &[],
    }
}

#[cfg(target_os = "macos")]
fn selected_bundle_ids(app: &str) -> Result<&'static [&'static str], String> {
    if app == "hermes" && std::env::var_os("CC_SWITCH_TEST_HOME").is_none() {
        let Some(identity) = crate::commands::installed_hermes_desktop_identity() else {
            return Ok(bundle_ids(app));
        };
        let ids = bundle_ids(app);
        let index = ids.iter().position(|id| *id == identity).ok_or(FAILED)?;
        return Ok(&ids[index..index + 1]);
    }
    if app == "bosagent" && std::env::var_os("CC_SWITCH_TEST_HOME").is_none() {
        let identity = crate::commands::installed_bosagent_identity().ok_or(FAILED)?;
        let ids = bundle_ids(app);
        let index = ids.iter().position(|id| *id == identity).ok_or(FAILED)?;
        return Ok(&ids[index..index + 1]);
    }
    Ok(bundle_ids(app))
}

/// Verify the native debugger belongs to the selected desktop edition.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub fn running_pid(app: &str) -> Result<Option<u32>, String> {
    #[cfg(target_os = "macos")]
    {
        let instances = macos::Native::new(app).instances()?;
        if instances.len() > 1 {
            return Err(CHANGED.into());
        }
        Ok(instances.first().and_then(|i| u32::try_from(i.pid).ok()))
    }
    #[cfg(target_os = "windows")]
    {
        windows::running_pid(app)
    }
}

/// Resolve the verified running copy, rather than another installation with the same name.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub fn running_executable(app: &str) -> Result<Option<std::path::PathBuf>, String> {
    #[cfg(target_os = "macos")]
    {
        let instances = macos::Native::new(app).instances()?;
        let Some(first) = instances.first() else {
            return Ok(None);
        };
        if instances
            .iter()
            .any(|instance| instance.bundle != first.bundle)
        {
            return Err(CHANGED.into());
        }
        let executable = first.bundle.join("Contents/MacOS/Electron");
        if !executable.is_file() || executable.is_symlink() {
            return Err(CHANGED.into());
        }
        Ok(Some(executable))
    }
    #[cfg(target_os = "windows")]
    {
        windows::running_executable(app)
    }
}

pub fn state(app: &str, applied_ms: Option<i64>) -> Option<State> {
    if !supports_restart(app) {
        return None;
    }
    #[cfg(target_os = "macos")]
    {
        Some(
            macos::Native::new(app)
                .instances()
                .map_or(State::Unknown, |instances| assess(&instances, applied_ms)),
        )
    }
    #[cfg(target_os = "windows")]
    {
        Some(windows::state(app, applied_ms))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = applied_ms;
        Some(State::Unsupported)
    }
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
const FAILED: &str = "agentConnections.restartFailed";
#[cfg(any(target_os = "macos", target_os = "windows", test))]
const CHANGED: &str = "agentConnections.restartChanged";
#[cfg(any(target_os = "macos", target_os = "windows", test))]
const RUNNING: &str = "agentConnections.restartBlocked";

#[cfg(any(target_os = "macos", target_os = "windows", test))]
const QUIT_FAILED: &str = "agentConnections.restartQuitFailed";
#[cfg(any(target_os = "macos", target_os = "windows", test))]
const OPEN_FAILED: &str = "agentConnections.restartOpenFailed";

#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn phase_error(error: String, phase: &str) -> String {
    if matches!(error.as_str(), FAILED | RUNNING) {
        phase.into()
    } else {
        error
    }
}

#[cfg(any(target_os = "macos", test))]
trait Runtime {
    fn app(&self) -> &str;
    fn instances(&self) -> Result<Vec<Instance>, String>;
    fn open_installed(&self, valid: impl Fn() -> bool) -> Result<(), String>;
    fn quit(&self, instance: &Instance) -> Result<(), String>;
    fn wait_for_exit(&self, instances: &[Instance]) -> Result<(), String>;
    fn open(&self, bundle: &std::path::Path) -> Result<(), String>;
    fn wait_back(&self, bundle: &std::path::Path, previous: &[Instance]) -> Result<(), String>;
}

#[cfg(any(target_os = "macos", test))]
fn wait_for_exit_with(
    instances: &[Instance],
    mut discover: impl FnMut() -> Result<Vec<Instance>, String>,
    timeout: std::time::Duration,
) -> Result<(), String> {
    let start = std::time::Instant::now();
    loop {
        let live = discover()?;
        if live.iter().any(|app| {
            instances.iter().any(|old| {
                old.pid == app.pid
                    && (old.bundle != app.bundle
                        || app.launched_ms.is_some() && app.launched_ms != old.launched_ms)
            })
        }) {
            return Err(CHANGED.into());
        }
        if !live
            .iter()
            .any(|app| instances.iter().any(|old| old.pid == app.pid))
        {
            return Ok(());
        }
        if start.elapsed() >= timeout {
            return Err(RUNNING.into());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

#[cfg(any(target_os = "macos", test))]
fn relaunched(
    live: &[Instance],
    bundle: &std::path::Path,
    previous: &[Instance],
) -> Result<bool, String> {
    if live
        .iter()
        .any(|app| app.bundle != bundle || app.launched_ms.is_none() || previous.contains(app))
    {
        return Err(CHANGED.into());
    }
    Ok(!live.is_empty())
}

#[cfg(any(target_os = "macos", test))]
fn restart_with(
    runtime: &impl Runtime,
    applied_ms: Option<i64>,
    valid: impl Fn() -> bool,
) -> Result<(), String> {
    restart_verified_with(runtime, applied_ms, valid, false)
}

#[cfg(any(target_os = "macos", test))]
fn restart_verified_with(
    runtime: &impl Runtime,
    applied_ms: Option<i64>,
    valid: impl Fn() -> bool,
    manual: bool,
) -> Result<(), String> {
    let app = runtime.app();
    if !valid() {
        log::warn!("[DesktopRestart] macos rejected app={app} phase=pre_probe_invalid");
        return Err(super::CONFLICT.into());
    }
    let mut instances = runtime.instances().inspect_err(|error| {
        log::warn!("[DesktopRestart] macos failed app={app} phase=initial_probe error={error}");
    })?;
    log::info!(
        "[DesktopRestart] macos action_start app={} manual={} initial_instances={}",
        app,
        manual,
        instances.len()
    );
    // Explicit requests tolerate discovery races before any process is asked to quit.
    for attempt in 0..3 {
        if manual && instances.is_empty() {
            log::info!("[DesktopRestart] macos cold_launch app={app}");
            return runtime.open_installed(valid).inspect_err(|error| {
                log::warn!(
                    "[DesktopRestart] macos failed app={app} phase=open_installed error={error}"
                );
            });
        }
        let state = assess(&instances, applied_ms);
        if !manual && state != State::RestartRequired {
            log::warn!(
                "[DesktopRestart] macos rejected app={} phase=freshness state={:?} instances={}",
                app,
                state,
                instances.len()
            );
            return Err(CHANGED.into());
        }
        if instances.is_empty() {
            log::warn!("[DesktopRestart] macos rejected app={app} phase=empty_instances");
            return Err(CHANGED.into());
        }
        if instances
            .iter()
            .any(|instance| instance.launched_ms.is_none())
        {
            log::warn!(
                "[DesktopRestart] macos rejected app={} phase=missing_launch_time instances={}",
                app,
                instances.len()
            );
            return Err(CHANGED.into());
        }
        let target = &instances.first().ok_or(CHANGED)?.bundle;
        if instances.iter().any(|instance| &instance.bundle != target) {
            log::warn!(
                "[DesktopRestart] macos rejected app={} phase=bundle_mismatch instances={}",
                app,
                instances.len()
            );
            return Err(CHANGED.into());
        }
        if !valid() {
            log::warn!("[DesktopRestart] macos rejected app={app} phase=pre_close_invalid");
            return Err(CHANGED.into());
        }
        let latest = runtime.instances().inspect_err(|error| {
            log::warn!(
                "[DesktopRestart] macos failed app={app} phase=resample_probe error={error}"
            );
        })?;
        if latest == instances {
            break;
        }
        if !manual || attempt == 2 {
            log::warn!(
                "[DesktopRestart] macos rejected app={} phase=resample_race attempt={} prev_count={} latest_count={}",
                app,
                attempt,
                instances.len(),
                latest.len()
            );
            return Err(CHANGED.into());
        }
        instances = latest;
    }
    let target = instances.first().ok_or(CHANGED)?.bundle.clone();
    for instance in &instances {
        runtime.quit(instance).map_err(|error| {
            let mapped = phase_error(error, QUIT_FAILED);
            log::warn!("[DesktopRestart] macos failed app={app} phase=quit error={mapped}");
            mapped
        })?;
    }
    runtime.wait_for_exit(&instances).inspect_err(|error| {
        log::warn!("[DesktopRestart] macos failed app={app} phase=wait_for_exit error={error}");
    })?;
    if !valid() {
        log::warn!("[DesktopRestart] macos rejected app={app} phase=post_exit_invalid");
        return Err(super::CONFLICT.into());
    }
    let live = runtime.instances().inspect_err(|error| {
        log::warn!("[DesktopRestart] macos failed app={app} phase=post_exit_probe error={error}");
    })?;
    if !live.is_empty() {
        if manual && relaunched(&live, &target, &instances)? {
            log::info!(
                "[DesktopRestart] macos relaunched_during_quit app={} live={}",
                app,
                live.len()
            );
            return Ok(());
        }
        log::warn!(
            "[DesktopRestart] macos rejected app={} phase=still_live live={} initial={}",
            app,
            live.len(),
            instances.len()
        );
        return Err(CHANGED.into());
    }
    runtime.open(&target).map_err(|error| {
        let mapped = phase_error(error, OPEN_FAILED);
        log::warn!("[DesktopRestart] macos failed app={app} phase=open error={mapped}");
        mapped
    })?;
    runtime.wait_back(&target, &instances).map_err(|error| {
        let mapped = phase_error(error, OPEN_FAILED);
        log::warn!("[DesktopRestart] macos failed app={app} phase=wait_back error={mapped}");
        mapped
    })
}

/// Explicit user action: configuration freshness is not restart authority.
pub fn restart_manual(app: &str) -> Result<(), String> {
    if !supports_restart(app) {
        return Err("agentConnections.restartUnsupported".into());
    }
    #[cfg(target_os = "macos")]
    {
        restart_manual_with(&macos::Native::for_restart(app))
    }
    #[cfg(target_os = "windows")]
    {
        windows::restart_manual(app)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Err("agentConnections.restartUnsupported".into())
    }
}

#[cfg(any(target_os = "macos", test))]
fn restart_manual_with(runtime: &impl Runtime) -> Result<(), String> {
    restart_verified_with(runtime, None, || true, true)
}

pub fn restart(app: &str, applied_ms: Option<i64>, valid: impl Fn() -> bool) -> Result<(), String> {
    if !supports_restart(app) {
        return Err("agentConnections.restartUnsupported".into());
    }
    #[cfg(target_os = "macos")]
    {
        // First-time TRAE/Doubao setup may only need the desktop app opened.
        if (matches!(app, "trae" | "trae-intl" | "doubaowork")
            || super::model_control::authorized(app))
            && state(app, applied_ms) == Some(State::Stopped)
        {
            return open_installed(app, valid);
        }
        if app == "codex" {
            // An explicit desktop restart is also valid for a current ChatGPT
            // instance; process and configuration identity are still rechecked.
            restart_verified_with(&macos::Native::for_restart(app), applied_ms, valid, true)
        } else {
            restart_with(&macos::Native::for_restart(app), applied_ms, valid)
        }
    }
    #[cfg(target_os = "windows")]
    {
        windows::restart(app, applied_ms, valid)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (applied_ms, valid);
        Err("agentConnections.restartUnsupported".into())
    }
}

#[cfg(target_os = "macos")]
fn open_installed(app: &str, valid: impl Fn() -> bool) -> Result<(), String> {
    macos::Native::for_restart(app).open_installed(valid)
}

#[cfg(target_os = "macos")]
fn installed_bundle_in(ids: &[&str], roots: &[PathBuf]) -> Result<PathBuf, String> {
    let mut candidates = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if crate::commands::excluded_desktop_bundle_path(&path) {
                continue;
            }
            if macos::bundle_matches(&path, ids, roots) {
                candidates.push(path);
            } else if path.is_dir()
                && !path.is_symlink()
                && path.extension().is_none_or(|ext| ext != "app")
            {
                if let Ok(nested_entries) = std::fs::read_dir(&path) {
                    for nested in nested_entries.flatten() {
                        let nested_path = nested.path();
                        if macos::bundle_matches(&nested_path, ids, roots) {
                            candidates.push(nested_path);
                        }
                    }
                }
            }
        }
    }
    candidates.sort();
    candidates.into_iter().next().ok_or_else(|| FAILED.into())
}

#[cfg(target_os = "macos")]
fn installed_bundle(app: &str) -> Result<PathBuf, String> {
    let ids = selected_bundle_ids(app)?;
    let roots = [
        PathBuf::from("/Applications"),
        crate::config::get_home_dir().join("Applications"),
    ];
    if app == "bosagent" {
        let path = crate::commands::find_agent_desktop_bundle(app).ok_or(FAILED)?;
        return macos::bundle_matches(&path, ids, &roots)
            .then_some(path)
            .ok_or_else(|| FAILED.into());
    }
    installed_bundle_in(ids, &roots).inspect_err(|_| {
        log::warn!("[DesktopRestart] no verified macOS bundle found for app={app}");
    })
}

// Internal app-server fallback; public desktop selection remains unchanged.
#[cfg(target_os = "windows")]
pub fn recover_codex(valid: impl Fn() -> bool) -> Result<(), String> {
    windows::recover_codex(valid)
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use objc2_app_kit::NSRunningApplication;
    use objc2_foundation::NSString;

    pub(super) struct Native<'a> {
        pub app: &'a str,
        verbose: bool,
    }
    impl<'a> Native<'a> {
        pub(super) fn new(app: &'a str) -> Self {
            Self {
                app,
                verbose: false,
            }
        }
        pub(super) fn for_restart(app: &'a str) -> Self {
            Self { app, verbose: true }
        }
    }
    fn bundle_executable(app: &str, bundle: &std::path::Path) -> Result<PathBuf, String> {
        let output = std::process::Command::new("/usr/libexec/PlistBuddy")
            .args(["-c", "Print :CFBundleExecutable"])
            .arg(bundle.join("Contents/Info.plist"))
            .output()
            .map_err(|error| {
                log::warn!(
                    "[DesktopRestart] macos model_control_plist_failed app={app} kind={:?}",
                    error.kind()
                );
                FAILED
            })?;
        let name = std::str::from_utf8(&output.stdout)
            .map_err(|_| {
                log::warn!("[DesktopRestart] macos model_control_plist_invalid_utf8 app={app}");
                FAILED
            })?
            .trim();
        if !output.status.success()
            || name.is_empty()
            || name.contains(['/', '\\'])
            || name == "."
            || name == ".."
        {
            log::warn!(
                "[DesktopRestart] macos model_control_plist_rejected app={app} status={:?}",
                output.status.code()
            );
            return Err(CHANGED.into());
        }
        let executable = bundle.join("Contents/MacOS").join(name);
        if !executable.is_file() || executable.is_symlink() {
            log::warn!(
                "[DesktopRestart] macos model_control_executable_rejected app={app} is_file={} is_symlink={}",
                executable.is_file(),
                executable.is_symlink()
            );
            return Err(CHANGED.into());
        }
        Ok(executable)
    }
    pub(super) fn launch_model_control(
        app: &str,
        bundle: &std::path::Path,
    ) -> Result<bool, String> {
        if !super::super::model_control::authorized(app) {
            return Ok(false);
        }
        let executable = bundle_executable(app, bundle)?;
        super::super::model_control::launch(app, &executable)
    }
    pub(super) fn attach_model_control(
        app: &str,
        bundle: &std::path::Path,
        pid: u32,
    ) -> Result<bool, String> {
        if !super::super::model_control::pending(app) {
            return Ok(false);
        }
        let executable = bundle_executable(app, bundle)?;
        super::super::model_control::attach(app, &executable, pid)
    }
    fn applications(
        id: &str,
    ) -> objc2::rc::Retained<objc2_foundation::NSArray<NSRunningApplication>> {
        NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(id))
    }
    pub(super) fn bundle_matches(path: &std::path::Path, ids: &[&str], roots: &[PathBuf]) -> bool {
        use objc2_foundation::{
            NSData, NSDictionary, NSPropertyListMutabilityOptions, NSPropertyListSerialization,
        };
        if !roots.iter().any(|root| path.starts_with(root))
            || crate::commands::excluded_desktop_bundle_path(path)
            || path.extension().is_none_or(|ext| ext != "app")
            || path.canonicalize().ok().as_deref() != Some(path)
            || !path.is_dir()
        {
            return false;
        }
        let Ok(bytes) = std::fs::read(path.join("Contents/Info.plist")) else {
            return false;
        };
        if bytes.len() > 1024 * 1024 {
            return false;
        }
        let data = NSData::from_vec(bytes);
        // Foundation parses immutable XML or binary plist bytes without NSBundle's metadata cache.
        let Ok(value) = (unsafe {
            NSPropertyListSerialization::propertyListWithData_options_format_error(
                &data,
                NSPropertyListMutabilityOptions::empty(),
                std::ptr::null_mut(),
            )
        }) else {
            return false;
        };
        let Some(dict) = value.downcast_ref::<NSDictionary>() else {
            return false;
        };
        let field = |key| {
            dict.objectForKey(&NSString::from_str(key))
                .and_then(|value| {
                    value
                        .downcast_ref::<NSString>()
                        .map(|text| text.to_string())
                })
        };
        if !field("CFBundleIdentifier").is_some_and(|id| ids.contains(&id.as_str())) {
            return false;
        }
        let Some(name) = field("CFBundleExecutable") else {
            return false;
        };
        if std::path::Path::new(&name).file_name() != Some(std::ffi::OsStr::new(&name)) {
            return false;
        }
        path.join("Contents/MacOS")
            .join(name)
            .canonicalize()
            .is_ok_and(|executable| {
                executable.starts_with(path) && crate::commands::is_executable_file(&executable)
            })
    }
    pub(super) fn process_launched_ms(pid: i32) -> Option<i64> {
        if pid <= 0 {
            return None;
        }
        let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
        // Read creation identity from the kernel: pipe-launched Electron apps can
        // have no AppKit launchDate, even though their bundle identity is valid.
        let read = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDTBSDINFO,
                0,
                info.as_mut_ptr().cast(),
                size,
            )
        };
        if read != size {
            return None;
        }
        // proc_pidinfo initialized the complete structure on a full-sized read.
        let info = unsafe { info.assume_init() };
        if info.pbi_pid != pid as u32
            || info.pbi_start_tvsec == 0
            || info.pbi_start_tvusec >= 1_000_000
        {
            return None;
        }
        let time = info
            .pbi_start_tvsec
            .checked_mul(1000)?
            .checked_add(info.pbi_start_tvusec / 1000)?;
        i64::try_from(time).ok()
    }

    pub(super) fn process_gone(pid: i32) -> bool {
        // Signal zero checks existence without sending a signal. Permission or
        // metadata failures must retain an unknown live identity, not imply exit.
        pid > 0
            && unsafe { libc::kill(pid, 0) } == -1
            && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
    }

    fn identity(app: &NSRunningApplication, ids: &[&str]) -> Result<Instance, String> {
        let id = app.bundleIdentifier().ok_or(FAILED)?.to_string();
        if !ids.contains(&id.as_str()) {
            return Err(FAILED.into());
        }
        let path = PathBuf::from(
            app.bundleURL()
                .and_then(|url| url.path())
                .ok_or(FAILED)?
                .to_string(),
        );
        let roots = [
            PathBuf::from("/Applications"),
            crate::config::get_home_dir().join("Applications"),
        ];
        // Accept renamed/nested bundles only when both the running identity and
        // the bundle on disk identify the selected app. Reject symlink escapes.
        if !bundle_matches(&path, &[&id], &roots) {
            return Err(FAILED.into());
        }
        Ok(Instance {
            pid: app.processIdentifier(),
            bundle: path,
            launched_ms: process_launched_ms(app.processIdentifier()),
        })
    }
    impl Runtime for Native<'_> {
        fn app(&self) -> &str {
            self.app
        }
        fn instances(&self) -> Result<Vec<Instance>, String> {
            if cfg!(test) || std::env::var_os("CC_SWITCH_TEST_HOME").is_some() {
                return Err(FAILED.into());
            }
            let ids = selected_bundle_ids(self.app)?;
            let mut found = Vec::new();
            for id in ids {
                for app in applications(id).iter().filter(|app| !app.isTerminated()) {
                    // Ignore stale LaunchServices entries before reading bundle metadata.
                    if process_gone(app.processIdentifier()) {
                        continue;
                    }
                    match identity(&app, ids) {
                        Ok(instance) => found.push(instance),
                        Err(error) => {
                            if self.verbose {
                                log::warn!(
                                    "[DesktopRestart] macos instance_identity_failed app={} error={error}",
                                    self.app
                                );
                            }
                            return Err(error);
                        }
                    }
                }
            }
            found.sort_by_key(|instance| instance.pid);
            Ok(found)
        }
        fn open_installed(&self, valid: impl Fn() -> bool) -> Result<(), String> {
            let target = installed_bundle(self.app)?;
            log::info!("[DesktopRestart] macos open_installed app={}", self.app);
            if !valid() {
                log::warn!(
                    "[DesktopRestart] macos open_installed_rejected app={} reason=invalid",
                    self.app
                );
                return Err(super::super::CONFLICT.into());
            }
            let live = self.instances()?;
            if !live.is_empty() {
                log::warn!(
                    "[DesktopRestart] macos open_installed_rejected app={} reason=already_running count={}",
                    self.app,
                    live.len()
                );
                return Err(CHANGED.into());
            }
            self.open(&target)?;
            self.wait_back(&target, &[])
        }
        fn quit(&self, instance: &Instance) -> Result<(), String> {
            let ids = selected_bundle_ids(self.app)?;
            let apps = ids
                .iter()
                .flat_map(|id| applications(id).to_vec())
                .collect::<Vec<_>>();
            let Some(app) = apps
                .iter()
                .find(|app| app.processIdentifier() == instance.pid)
            else {
                log::warn!(
                    "[DesktopRestart] macos quit_rejected app={} reason=instance_missing",
                    self.app
                );
                return Err(CHANGED.into());
            };
            if identity(app, ids)? != *instance {
                log::warn!(
                    "[DesktopRestart] macos quit_rejected app={} reason=identity_mismatch",
                    self.app
                );
                return Err(CHANGED.into());
            }
            if app.terminate() {
                Ok(())
            } else {
                log::warn!(
                    "[DesktopRestart] macos quit_rejected app={} reason=terminate_rejected",
                    self.app
                );
                Err(RUNNING.into())
            }
        }
        fn wait_for_exit(&self, instances: &[Instance]) -> Result<(), String> {
            // AppKit's terminated state can precede kernel exit or retain stale metadata.
            // Wait for the original PIDs; metadata loss alone never proves termination.
            wait_for_exit_with(
                instances,
                || {
                    let mut live = Vec::new();
                    for instance in instances {
                        if !process_gone(instance.pid) {
                            let mut current = instance.clone();
                            current.launched_ms = process_launched_ms(instance.pid);
                            live.push(current);
                        }
                    }
                    Ok(live)
                },
                std::time::Duration::from_secs(30),
            )
        }
        fn open(&self, bundle: &std::path::Path) -> Result<(), String> {
            let roots = [
                PathBuf::from("/Applications"),
                crate::config::get_home_dir().join("Applications"),
            ];
            if !bundle_matches(bundle, selected_bundle_ids(self.app)?, &roots) {
                log::warn!(
                    "[DesktopRestart] macos open_rejected app={} reason=bundle_mismatch",
                    self.app
                );
                return Err(CHANGED.into());
            }
            if !super::super::model_control::uses_native_attach(self.app)
                && launch_model_control(self.app, bundle).inspect_err(|error| {
                    log::warn!(
                        "[DesktopRestart] macos open_failed app={} phase=model_control error={error}",
                        self.app
                    );
                })?
            {
                log::info!(
                    "[DesktopRestart] macos open_ok app={} mode=model_control",
                    self.app
                );
                return Ok(());
            }
            // Request a fresh launch after the verified old process exits.
            let mut command = std::process::Command::new("/usr/bin/open");
            command
                .arg("-n")
                .arg(bundle)
                .env_remove("ELECTRON_RUN_AS_NODE")
                .env_remove("NODE_OPTIONS");
            let arguments = launch_arguments(self.app);
            if !arguments.is_empty() {
                command.arg("--args").args(arguments);
            }
            let status = command.status().map_err(|error| {
                log::warn!(
                    "[DesktopRestart] macos open_failed app={} phase=spawn kind={:?}",
                    self.app,
                    error.kind()
                );
                FAILED
            })?;
            if status.success() {
                log::info!(
                    "[DesktopRestart] macos open_ok app={} mode=open_bundle",
                    self.app
                );
                Ok(())
            } else {
                log::warn!(
                    "[DesktopRestart] macos open_failed app={} phase=exit status={:?}",
                    self.app,
                    status.code()
                );
                Err(FAILED.into())
            }
        }
        fn wait_back(&self, bundle: &std::path::Path, previous: &[Instance]) -> Result<(), String> {
            let start = std::time::Instant::now();
            loop {
                let live = self.instances().inspect_err(|error| {
                    log::warn!(
                        "[DesktopRestart] macos wait_back_probe_failed app={} elapsed_ms={} error={error}",
                        self.app,
                        start.elapsed().as_millis()
                    );
                })?;
                if relaunched(&live, bundle, previous).inspect_err(|error| {
                    log::warn!(
                        "[DesktopRestart] macos wait_back_rejected app={} elapsed_ms={} error={error} live={}",
                        self.app,
                        start.elapsed().as_millis(),
                        live.len()
                    );
                })? {
                    log::info!(
                        "[DesktopRestart] macos wait_back_ok app={} elapsed_ms={} matched={}",
                        self.app,
                        start.elapsed().as_millis(),
                        live.len()
                    );
                    if super::super::model_control::uses_native_attach(self.app)
                        && super::super::model_control::pending(self.app)
                    {
                        if let [instance] = live.as_slice() {
                            if let Ok(pid) = u32::try_from(instance.pid) {
                                if let Err(error) = attach_model_control(self.app, bundle, pid) {
                                    log::warn!(
                                        "[DesktopRestart] macos model_control_attach_failed app={} error={error}",
                                        self.app
                                    );
                                }
                            }
                        } else {
                            log::warn!(
                                "[DesktopRestart] macos model_control_attach_skipped app={} reason=ambiguous_instances live={}",
                                self.app,
                                live.len()
                            );
                        }
                    }
                    return Ok(());
                }
                if start.elapsed() >= std::time::Duration::from_secs(30) {
                    log::warn!(
                        "[DesktopRestart] macOS wait_back timed out for app={}",
                        self.app
                    );
                    return Err(FAILED.into());
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_history_clients_restart_with_loopback_debugging() {
        for app in crate::app_config::AppType::all() {
            let arguments = launch_arguments(app.as_str());
            if matches!(
                app.as_str(),
                "doubaowork" | "workbuddy" | "workbuddy-ai" | "qoder"
            ) {
                assert_eq!(
                    arguments,
                    [
                        "--remote-debugging-port=0",
                        "--remote-debugging-address=127.0.0.1"
                    ]
                );
            } else {
                assert!(arguments.is_empty(), "{app:?}");
            }
        }
    }

    #[test]
    fn confirmed_chatgpt_restart_reopens_a_current_app_without_reloading_a_cli() {
        let running = vec![instance(Some(3000))];
        let runtime = FakeRuntime::new(vec![running.clone(), running, vec![]]);
        assert_eq!(
            restart_verified_with(&runtime, Some(2000), || true, true),
            Ok(())
        );
        assert!(runtime.events.borrow().contains(&"quit"));
        assert!(runtime.events.borrow().contains(&"open"));
    }

    #[test]
    fn confirmed_restart_accepts_a_current_verified_desktop() {
        let running = vec![instance(Some(3000))];
        let runtime = FakeRuntime::new(vec![running.clone(), running, vec![]]);
        assert_eq!(restart_manual_with(&runtime), Ok(()));
        assert!(runtime.events.borrow().contains(&"quit"));
        assert!(runtime.events.borrow().contains(&"wait_back"));
    }

    #[test]
    fn manual_restart_opens_a_stopped_desktop() {
        let runtime = FakeRuntime::new(vec![vec![]]);
        assert_eq!(restart_manual_with(&runtime), Ok(()));
        assert!(!runtime.events.borrow().contains(&"quit"));
        assert!(runtime.events.borrow().contains(&"open"));
        assert!(runtime.events.borrow().contains(&"wait_back"));
    }

    #[test]
    fn manual_restart_resamples_a_process_that_changed_before_quit() {
        let old = vec![instance(Some(1000))];
        let replacement = vec![Instance {
            pid: 456,
            ..instance(Some(3000))
        }];
        let runtime = FakeRuntime::new(vec![old, replacement.clone(), replacement, vec![]]);
        assert_eq!(restart_manual_with(&runtime), Ok(()));
        assert_eq!(
            runtime
                .events
                .borrow()
                .iter()
                .filter(|event| **event == "quit")
                .count(),
            1
        );
    }

    #[test]
    fn manual_restart_accepts_a_verified_relaunch_during_quit() {
        let old = vec![instance(Some(1000))];
        let replacement = vec![Instance {
            pid: 456,
            ..instance(Some(3000))
        }];
        let runtime = FakeRuntime::new(vec![old.clone(), old, replacement]);
        assert_eq!(restart_manual_with(&runtime), Ok(()));
        assert!(!runtime.events.borrow().contains(&"open"));
    }

    #[test]
    fn manual_restart_bounds_discovery_races_without_quitting() {
        let snapshots = (1..=4)
            .map(|pid| {
                vec![Instance {
                    pid,
                    ..instance(Some(3000))
                }]
            })
            .collect();
        let runtime = FakeRuntime::new(snapshots);
        assert_eq!(restart_manual_with(&runtime), Err(CHANGED.into()));
        assert!(!runtime.events.borrow().contains(&"quit"));
        assert!(!runtime.events.borrow().contains(&"open"));
    }

    #[test]
    fn manual_restart_does_not_accept_an_unidentified_or_other_bundle() {
        for replacement in [
            instance(None),
            Instance {
                bundle: "/synthetic/Other.app".into(),
                ..instance(Some(3000))
            },
        ] {
            let old = vec![instance(Some(1000))];
            let runtime = FakeRuntime::new(vec![old.clone(), old, vec![replacement]]);
            assert_eq!(restart_manual_with(&runtime), Err(CHANGED.into()));
            assert!(!runtime.events.borrow().contains(&"open"));
        }
    }

    #[test]
    fn opening_a_stopped_desktop_requires_a_successful_relaunch() {
        let mut runtime = FakeRuntime::new(vec![vec![]]);
        runtime.wait_back_error = Some(FAILED);
        assert_eq!(restart_manual_with(&runtime), Err(FAILED.into()));
    }

    #[test]
    fn confirmed_restart_opens_an_already_stopped_desktop() {
        let runtime = FakeRuntime::new(vec![vec![]]);
        assert_eq!(restart_manual_with(&runtime), Ok(()));
        assert_eq!(*runtime.events.borrow(), ["instances", "open", "wait_back"]);
    }

    #[test]
    fn stopped_restart_reports_an_unsuccessful_launch() {
        let mut runtime = FakeRuntime::new(vec![vec![]]);
        runtime.launch_error = Some(FAILED);
        assert_eq!(restart_manual_with(&runtime), Err(FAILED.into()));
        assert_eq!(*runtime.events.borrow(), ["instances", "open"]);
    }

    fn instance(launched_ms: Option<i64>) -> Instance {
        Instance {
            pid: 123,
            bundle: "/synthetic/Claude.app".into(),
            launched_ms,
        }
    }

    use std::{cell::RefCell, collections::VecDeque};

    struct FakeRuntime {
        snapshots: RefCell<VecDeque<Vec<Instance>>>,
        events: RefCell<Vec<&'static str>>,
        quit_error: Option<&'static str>,
        wait_error: Option<&'static str>,
        launch_error: Option<&'static str>,
        wait_back_error: Option<&'static str>,
    }

    impl FakeRuntime {
        fn new(snapshots: Vec<Vec<Instance>>) -> Self {
            Self {
                snapshots: RefCell::new(snapshots.into()),
                events: RefCell::new(vec![]),
                quit_error: None,
                wait_error: None,
                launch_error: None,
                wait_back_error: None,
            }
        }
    }

    impl Runtime for FakeRuntime {
        fn app(&self) -> &str {
            "claude-desktop"
        }
        fn instances(&self) -> Result<Vec<Instance>, String> {
            self.events.borrow_mut().push("instances");
            Ok(self
                .snapshots
                .borrow_mut()
                .pop_front()
                .expect("unexpected discovery"))
        }
        fn open_installed(&self, valid: impl Fn() -> bool) -> Result<(), String> {
            assert!(valid());
            let target = std::path::Path::new("/synthetic/Claude.app");
            self.open(target)?;
            self.wait_back(target, &[])
        }
        fn quit(&self, _: &Instance) -> Result<(), String> {
            self.events.borrow_mut().push("quit");
            self.quit_error.map_or(Ok(()), |error| Err(error.into()))
        }
        fn wait_for_exit(&self, _: &[Instance]) -> Result<(), String> {
            self.events.borrow_mut().push("wait");
            self.wait_error.map_or(Ok(()), |error| Err(error.into()))
        }
        fn open(&self, bundle: &std::path::Path) -> Result<(), String> {
            assert_eq!(bundle, std::path::Path::new("/synthetic/Claude.app"));
            self.events.borrow_mut().push("open");
            self.launch_error.map_or(Ok(()), |error| Err(error.into()))
        }
        fn wait_back(&self, _: &std::path::Path, _: &[Instance]) -> Result<(), String> {
            self.events.borrow_mut().push("wait_back");
            self.wait_back_error
                .map_or(Ok(()), |error| Err(error.into()))
        }
    }

    #[test]
    fn shutdown_metadata_loss_is_not_process_exit() {
        let old = vec![instance(Some(1000))];
        let runtime = FakeRuntime::new(vec![vec![instance(None)], vec![]]);
        assert_eq!(
            wait_for_exit_with(
                &old,
                || runtime.instances(),
                std::time::Duration::from_secs(1)
            ),
            Ok(())
        );
        assert!(
            runtime.snapshots.borrow().is_empty(),
            "shutdown completed before the original PID disappeared"
        );
    }

    #[test]
    fn successful_open_without_a_replacement_is_a_restart_failure() {
        let old = vec![instance(Some(500))];
        let mut runtime = FakeRuntime::new(vec![old.clone(), old, vec![]]);
        runtime.wait_back_error = Some(FAILED);
        assert_eq!(
            restart_with(&runtime, Some(2000), || true),
            Err(OPEN_FAILED.into())
        );
        assert!(runtime.events.borrow().contains(&"wait_back"));
    }

    #[test]
    fn failed_launch_does_not_wait_for_an_unrelated_application() {
        let old = vec![instance(Some(500))];
        let mut runtime = FakeRuntime::new(vec![old.clone(), old, vec![]]);
        runtime.launch_error = Some(FAILED);
        assert_eq!(
            restart_with(&runtime, Some(2000), || true),
            Err(OPEN_FAILED.into())
        );
        assert!(!runtime.events.borrow().contains(&"wait_back"));
    }

    #[test]
    fn relaunch_confirmation_requires_a_new_verified_instance_of_the_same_bundle() {
        let old = instance(Some(500));
        let previous = [old.clone()];
        assert_eq!(relaunched(&[], &old.bundle, &previous), Ok(false));
        assert_eq!(
            relaunched(&previous, &old.bundle, &previous),
            Err(CHANGED.into())
        );
        let replacement = Instance {
            pid: 456,
            launched_ms: Some(3000),
            ..old.clone()
        };
        assert_eq!(
            relaunched(&[replacement.clone()], &old.bundle, &previous),
            Ok(true)
        );
        let reused = Instance {
            launched_ms: Some(3000),
            ..old.clone()
        };
        assert_eq!(relaunched(&[reused], &old.bundle, &previous), Ok(true));
        for unexpected in [
            Instance {
                bundle: "/synthetic/Other.app".into(),
                ..replacement.clone()
            },
            Instance {
                launched_ms: None,
                ..replacement
            },
        ] {
            assert_eq!(
                relaunched(&[unexpected], &old.bundle, &previous),
                Err(CHANGED.into())
            );
        }
    }

    #[test]
    fn supported_desktop_selection_includes_verified_desktop_agents() {
        assert!(supports_restart("claude-desktop"));
        assert!(supports_restart("workbuddy"));
        assert!(supports_restart("workbuddy-ai"));
        assert!(supports_restart("codex"));
        assert!(supports_restart("qoder"));
        assert!(supports_restart("trae"));
        assert!(supports_restart("doubaowork"));
        assert!(supports_restart("kimi"));
        assert!(supports_restart("zcode"));
        assert!(supports_restart("deepseek-harness"));
        assert!(supports_restart("t3code"));
        assert!(supports_restart("bosagent"));
        assert!(supports_restart("hermes"));
        assert_eq!(
            bundle_ids("hermes"),
            &["com.nousresearch.hermes-bundled", "com.nousresearch.hermes"]
        );
        assert_eq!(bundle_ids("workbuddy"), &["com.tencent.workbuddy.mac"]);
        assert_eq!(bundle_ids("workbuddy-ai"), &["com.workbuddy.workbuddy-ai"]);
        assert_eq!(
            bundle_ids("claude-desktop"),
            &["com.anthropic.claudefordesktop"]
        );
        assert_eq!(bundle_ids("codex"), &["com.openai.codex"]);
        assert_eq!(bundle_ids("qoder"), &["com.qodercn.app"]);
        assert_eq!(bundle_ids("trae"), &["cn.trae.app"]);
        assert_eq!(bundle_ids("doubaowork"), &["com.work.pc.doubao"]);
        assert_eq!(bundle_ids("kimi"), &["com.kimi.code.desktop"]);
        assert_eq!(bundle_ids("zcode"), &["dev.zcode.app"]);
        assert_eq!(bundle_ids("deepseek-harness"), &["com.deepseek.dsh"]);
        assert_eq!(bundle_ids("t3code"), &["com.t3tools.t3code"]);
        assert_eq!(
            bundle_ids("bosagent"),
            &[
                "dev.bosagent.app.cn",
                "dev.bosagent.app.global",
                "dev.bosagent.app"
            ]
        );
        for app in ["claude", "gemini", "opencode", "pi", "unknown"] {
            assert!(!supports_restart(app), "{app}");
            assert!(bundle_ids(app).is_empty(), "{app}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn manual_bundle_selection_does_not_depend_on_the_managed_configuration() {
        for dir in [".workbuddy", ".workbuddy-ai"] {
            crate::workbuddy_config::with_test_dir(std::path::Path::new(dir), || {
                assert_eq!(
                    selected_bundle_ids("workbuddy").unwrap(),
                    &["com.tencent.workbuddy.mac"]
                );
                assert_eq!(
                    selected_bundle_ids("workbuddy-ai").unwrap(),
                    &["com.workbuddy.workbuddy-ai"]
                );
            });
        }
    }

    #[cfg(target_os = "macos")]
    fn write_bundle(parent: &std::path::Path, name: &str, id: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let bundle = parent.join(name);
        let executable = bundle.join("Contents/MacOS/Agent");
        std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
        std::fs::write(&executable, b"synthetic fixture").unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(
            bundle.join("Contents/Info.plist"),
            format!(r#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{id}</string><key>CFBundleExecutable</key><string>Agent</string></dict></plist>"#),
        )
        .unwrap();
        bundle
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn launch_skips_update_backups_and_incomplete_bundles() {
        use std::os::unix::fs::PermissionsExt;
        for app in [
            "claude-desktop",
            "codex",
            "workbuddy",
            "workbuddy-ai",
            "qoder",
            "doubaowork",
            "trae",
            "trae-intl",
            "kimi",
            "zcode",
            "deepseek-harness",
            "t3code",
            "bosagent",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let roots = [dir.path().canonicalize().unwrap()];
            let ids = bundle_ids(app);
            let stage = roots[0].join(".varyai-agent-update-fixture");
            write_bundle(&stage, "previous.app", ids[0]);
            write_bundle(&stage, "updated.app", ids[0]);
            write_bundle(
                &roots[0].join(".varyai-agent-install-fixture"),
                "staged.app",
                ids[0],
            );
            let installed = write_bundle(&roots[0], "Installed.app", ids[0]);
            assert_eq!(
                installed_bundle_in(ids, &roots),
                Ok(installed.clone()),
                "{app}"
            );
            let executable = installed.join("Contents/MacOS/Agent");
            std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(installed_bundle_in(ids, &roots).is_err(), "{app}");
            std::fs::remove_file(executable).unwrap();
            assert!(installed_bundle_in(ids, &roots).is_err(), "{app}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn bundle_identity_is_read_from_disk_again_before_reopen() {
        let root = tempfile::tempdir().unwrap();
        let roots = [root.path().canonicalize().unwrap()];
        let bundle = write_bundle(&roots[0], "Renamed.app", "com.workbuddy.workbuddy-ai");
        assert!(macos::bundle_matches(
            &bundle,
            &["com.workbuddy.workbuddy-ai"],
            &roots
        ));
        assert!(!macos::bundle_matches(
            &bundle,
            &["com.tencent.workbuddy.mac"],
            &roots
        ));
        write_bundle(&roots[0], "Renamed.app", "test.replacement");
        assert!(!macos::bundle_matches(
            &bundle,
            &["com.workbuddy.workbuddy-ai"],
            &roots
        ));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn installed_bundle_discovers_top_level_and_nested_bundles_while_rejecting_trash_and_symlinks()
    {
        let root = tempfile::tempdir().unwrap();
        let apps = root.path().join("Applications");
        std::fs::create_dir_all(&apps).unwrap();
        let canonical_apps = apps.canonicalize().unwrap();
        let roots = [canonical_apps.clone()];

        // Trashed and mismatched bundles must be ignored.
        let trash = canonical_apps.join(".Trash");
        std::fs::create_dir_all(&trash).unwrap();
        write_bundle(&trash, "WorkBuddy AI.app", "com.workbuddy.workbuddy-ai");
        write_bundle(
            &canonical_apps,
            "WorkBuddy.app",
            "com.tencent.workbuddy.mac",
        );

        // Symlinked bundle outside roots must be ignored.
        let outside = root.path().join("Outside");
        let outside_bundle =
            write_bundle(&outside, "WorkBuddy AI.app", "com.workbuddy.workbuddy-ai");
        std::os::unix::fs::symlink(&outside_bundle, canonical_apps.join("Alias.app")).unwrap();

        assert!(installed_bundle_in(&["com.workbuddy.workbuddy-ai"], &roots).is_err());

        // 1-level nested subfolder discovery.
        let nested_dir = canonical_apps.join("AI Tools");
        std::fs::create_dir_all(&nested_dir).unwrap();
        let nested_bundle = write_bundle(
            &nested_dir,
            "WorkBuddy AI.app",
            "com.workbuddy.workbuddy-ai",
        );
        assert_eq!(
            installed_bundle_in(&["com.workbuddy.workbuddy-ai"], &roots),
            Ok(nested_bundle)
        );

        // Top-level bundle is also found and sorted deterministically.
        let top_bundle = write_bundle(
            &canonical_apps,
            "AAA WorkBuddy AI.app",
            "com.workbuddy.workbuddy-ai",
        );
        assert_eq!(
            installed_bundle_in(&["com.workbuddy.workbuddy-ai"], &roots),
            Ok(top_bundle)
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn pipe_launched_clients_have_stable_kernel_start_times_without_appkit_metadata() {
        let pid = std::process::id() as i32;
        let first = macos::process_launched_ms(pid);
        assert!(first.is_some_and(|time| time > 0));
        assert_eq!(macos::process_launched_ms(pid), first);
        assert_eq!(macos::process_launched_ms(-1), None);
        assert!(!macos::process_gone(pid));
        assert!(!macos::process_gone(-1));
        assert!(macos::process_gone(i32::MAX));
        let running = vec![instance(first)];
        let runtime = FakeRuntime::new(vec![running.clone(), running, vec![]]);
        assert_eq!(
            restart_with(&runtime, first.map(|time| time + 2000), || true),
            Ok(())
        );
        assert!(runtime.events.borrow().contains(&"open"));
    }

    #[test]
    fn restart_normally_quits_waits_and_reopens_the_verified_bundle() {
        let old = vec![instance(Some(500))];
        let runtime = FakeRuntime::new(vec![old.clone(), old, vec![]]);
        assert_eq!(restart_with(&runtime, Some(2000), || true), Ok(()));
        assert_eq!(
            *runtime.events.borrow(),
            [
                "instances",
                "instances",
                "quit",
                "wait",
                "instances",
                "open",
                "wait_back"
            ]
        );
    }

    #[test]
    fn restart_refuses_stopped_current_unknown_and_mixed_bundles() {
        let mut other = instance(Some(500));
        other.bundle = "/synthetic/Other.app".into();
        for instances in [
            vec![],
            vec![instance(Some(3000))],
            vec![instance(None)],
            vec![instance(Some(500)), instance(None)],
            vec![instance(Some(500)), other],
        ] {
            let runtime = FakeRuntime::new(vec![instances]);
            assert_eq!(
                restart_with(&runtime, Some(2000), || true),
                Err(CHANGED.into())
            );
            assert_eq!(*runtime.events.borrow(), ["instances"]);
        }
    }

    #[test]
    fn restart_rechecks_configuration_before_quit_and_before_reopen() {
        for (checks, expected, events) in [
            (vec![false], super::super::CONFLICT, vec![]),
            (vec![true, false], CHANGED, vec!["instances"]),
            (
                vec![true, true, false],
                super::super::CONFLICT,
                vec!["instances", "instances", "quit", "wait"],
            ),
        ] {
            let old = vec![instance(Some(500))];
            let runtime = FakeRuntime::new(vec![old.clone(), old]);
            let checks = RefCell::new(VecDeque::from(checks));
            assert_eq!(
                restart_with(&runtime, Some(2000), || checks
                    .borrow_mut()
                    .pop_front()
                    .expect("unexpected validation")),
                Err(expected.into())
            );
            assert_eq!(*runtime.events.borrow(), events);
        }
    }

    #[test]
    fn restart_never_quits_a_replacement_or_reopens_over_a_new_instance() {
        let old = vec![instance(Some(500))];
        for replacement in [
            Instance {
                pid: 456,
                ..old[0].clone()
            },
            Instance {
                launched_ms: Some(1500),
                ..old[0].clone()
            },
            Instance {
                bundle: "/synthetic/Other.app".into(),
                ..old[0].clone()
            },
        ] {
            let runtime = FakeRuntime::new(vec![old.clone(), vec![replacement.clone()]]);
            assert_eq!(
                restart_with(&runtime, Some(2000), || true),
                Err(CHANGED.into())
            );
            assert_eq!(*runtime.events.borrow(), ["instances", "instances"]);
            let runtime = FakeRuntime::new(vec![old.clone(), old.clone(), vec![replacement]]);
            assert_eq!(
                restart_with(&runtime, Some(2000), || true),
                Err(CHANGED.into())
            );
            assert_eq!(
                *runtime.events.borrow(),
                ["instances", "instances", "quit", "wait", "instances"]
            );
        }
    }

    #[test]
    fn restart_outcomes_identify_quit_and_reopen_phases() {
        let old = vec![instance(Some(500))];
        let mut refused = FakeRuntime::new(vec![old.clone(), old.clone()]);
        refused.quit_error = Some(FAILED);
        assert_eq!(
            restart_with(&refused, Some(2000), || true),
            Err("agentConnections.restartQuitFailed".into())
        );
        for wait_back in [false, true] {
            let mut runtime = FakeRuntime::new(vec![old.clone(), old.clone(), vec![]]);
            if wait_back {
                runtime.wait_back_error = Some(FAILED);
            } else {
                runtime.launch_error = Some(FAILED);
            }
            assert_eq!(
                restart_with(&runtime, Some(2000), || true),
                Err("agentConnections.restartOpenFailed".into())
            );
        }
    }

    #[test]
    fn refused_normal_quit_and_exit_timeout_never_reopen() {
        let old = vec![instance(Some(500))];
        for refuse_quit in [true, false] {
            let mut runtime = FakeRuntime::new(vec![old.clone(), old.clone()]);
            if refuse_quit {
                runtime.quit_error = Some(RUNNING);
            } else {
                runtime.wait_error = Some(RUNNING);
            }
            assert_eq!(
                restart_with(&runtime, Some(2000), || true),
                Err(if refuse_quit { QUIT_FAILED } else { RUNNING }.into())
            );
            assert!(!runtime.events.borrow().contains(&"open"));
            assert_eq!(runtime.events.borrow().contains(&"wait"), !refuse_quit);
        }
    }

    #[test]
    fn launch_clock_precision_does_not_mark_a_new_desktop_stale() {
        for started in [4000, 4001, 4999, 5000, 5001] {
            assert_eq!(
                assess(&[instance(Some(started))], Some(5000)),
                State::Current
            );
        }
        assert_eq!(
            assess(&[instance(Some(3999))], Some(5000)),
            State::RestartRequired
        );
    }

    #[test]
    fn desktop_freshness_tracks_launches_instead_of_configuration_ownership() {
        assert_eq!(assess(&[], Some(2000)), State::Stopped);
        assert_eq!(
            assess(&[instance(Some(500))], Some(2000)),
            State::RestartRequired
        );
        assert_eq!(assess(&[instance(Some(3000))], Some(2000)), State::Current);
        assert_eq!(assess(&[instance(Some(2000))], Some(2000)), State::Current);
        assert_eq!(assess(&[instance(None)], Some(2000)), State::Unknown);
        assert_eq!(assess(&[instance(Some(3000))], None), State::Unknown);
        assert_eq!(
            assess(&[instance(Some(500)), instance(Some(3000))], Some(2000)),
            State::RestartRequired
        );
    }

    #[test]
    fn resume_checks_every_instance_for_launches_during_the_restored_configuration() {
        assert_eq!(launched_since_times([].into_iter(), 5000), Some(false));
        assert_eq!(
            launched_since_times([Some(1000), Some(2000)].into_iter(), 5000),
            Some(false)
        );
        assert_eq!(
            launched_since_times([Some(1000), Some(6000)].into_iter(), 5000),
            Some(true)
        );
        assert_eq!(
            launched_since_times([Some(1000), None].into_iter(), 5000),
            None
        );
        assert_eq!(
            launched_since_times([None, Some(6000)].into_iter(), 5000),
            Some(true)
        );
    }

    #[test]
    fn non_desktop_apps_have_no_desktop_state_and_cannot_restart() {
        assert_eq!(state("claude", Some(2000)), None);
        assert_eq!(
            restart("claude", Some(2000), || panic!(
                "must not validate an unsupported app"
            )),
            Err("agentConnections.restartUnsupported".into())
        );
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    #[test]
    fn desktop_restart_is_unsupported_without_validating_configuration() {
        let state = state("claude-desktop", Some(2000));
        assert_eq!(state, Some(State::Unsupported));
        assert_eq!(
            serde_json::to_value(state).unwrap(),
            serde_json::json!("unsupported")
        );
        assert_eq!(
            restart("claude-desktop", Some(2000), || {
                panic!("must not validate an unsupported platform")
            }),
            Err("agentConnections.restartUnsupported".into())
        );
    }

    #[test]
    fn desktop_restart_manual_rejects_cli_agents_and_validates_all_desktop_agents() {
        for app in [
            "claude",
            "gemini",
            "grokbuild",
            "opencode",
            "openclaw",
            "pi",
            "qwen",
            "glm",
        ] {
            assert!(!supports_restart(app), "{app}");
            assert_eq!(
                restart_manual(app),
                Err("agentConnections.restartUnsupported".into())
            );
        }
        for app in [
            "claude-desktop",
            "workbuddy",
            "workbuddy-ai",
            "codex",
            "qoder",
            "trae",
            "trae-intl",
            "doubaowork",
            "kimi",
            "zcode",
            "deepseek-harness",
            "t3code",
        ] {
            assert!(supports_restart(app), "{app}");
        }
    }
}
