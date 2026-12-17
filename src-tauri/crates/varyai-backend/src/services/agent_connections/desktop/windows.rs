//! Windows lifecycle selection and orchestration are tested without native processes.
#[cfg(any(target_os = "windows", all(test, not(feature = "slim-macos-pr-tests"))))]
use super::RUNNING;
use super::{phase_error, State, CHANGED, OPEN_FAILED, QUIT_FAILED};
use crate::commands::T3CODE_WINDOWS_LAYOUTS;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Process {
    pid: u32,
    parent: u32,
    image: String,
    args: Vec<String>,
    created: u64,
    aumid: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Closed {
    Exited,
    Remains,
}

trait Runtime {
    fn app(&self) -> &str;
    fn processes(&self) -> Result<Vec<Process>, String>;
    fn open_installed(&self, valid: impl Fn() -> bool) -> Result<(), String>;
    fn close(&self, processes: &[Process]) -> Result<(), String>;
    fn wait_closed(&self, processes: &[Process]) -> Result<Closed, String>;
    fn end_tree(&self, main: &Process) -> Result<(), String>;
    fn wait_gone(&self) -> Result<(), String>;
    fn launch(&self, main: &Process) -> Result<(), String>;
    fn wait_back(&self) -> Result<(), String>;
}

fn process_names(app: &str) -> &'static [&'static str] {
    match app {
        "claude-desktop" => &["claude.exe"],
        "workbuddy" => &["WorkBuddy.exe", "WorkBuddy-app.exe"],
        "workbuddy-ai" => &["WorkBuddyAI.exe", "WorkBuddyAI-app.exe", "WorkBuddy.exe"],
        "codex" => &["ChatGPT.exe", "Codex.exe"],
        "hermes" => &["Hermes.exe", "Hermes Agent.exe"],
        "qoder" => &["Qoder CN.exe", "QoderCN.exe"],
        "trae" => &["Trae CN.exe"],
        "trae-intl" => &["Trae.exe"],
        "doubaowork" => &["DoubaoWork.exe"],
        "kimi" => &["Kimi Code.exe", "KimiCode.exe"],
        "zcode" => &["ZCode.exe", "Z-Code.exe"],
        "deepseek-harness" => &["DeepSeek Harness.exe"],
        "bosagent" => &["BosAgentCN.exe", "BosAgentGlobal.exe", "BosAgent.exe"],
        _ => &[],
    }
}

fn matches_process_name(app: &str, name: &str) -> bool {
    if app == "t3code" {
        return T3CODE_WINDOWS_LAYOUTS
            .iter()
            .any(|(_, executable)| name.eq_ignore_ascii_case(executable));
    }
    process_names(app)
        .iter()
        .any(|exe| name.eq_ignore_ascii_case(exe))
}

fn normalize(path: &str) -> String {
    let replaced = path.replace('/', "\\");
    let trimmed = replaced
        .strip_prefix(r"\\?\")
        .filter(|rest| {
            let bytes = rest.as_bytes();
            bytes.len() >= 3
                && bytes[0].is_ascii_alphabetic()
                && bytes[1] == b':'
                && bytes[2] == b'\\'
        })
        .unwrap_or(&replaced);
    trimmed.to_ascii_lowercase()
}

#[cfg(any(target_os = "windows", test))]
fn query_image_with(
    primary: impl FnOnce() -> Result<String, String>,
    fallback: impl FnOnce() -> Result<String, String>,
) -> Result<String, String> {
    let image = primary().or_else(|_| fallback())?;
    let bytes = image.as_bytes();
    let absolute = (bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/'))
        || image.starts_with(r"\\");
    if image.is_empty() || image.contains('\0') || !absolute {
        return Err(super::FAILED.into());
    }
    Ok(image)
}

#[cfg(any(target_os = "windows", test))]
fn image_string_range(
    base: usize,
    allocated: usize,
    returned: usize,
    header: usize,
    address: usize,
    length: usize,
    maximum: usize,
) -> Option<std::ops::Range<usize>> {
    let start = address.checked_sub(base)?;
    let end = start.checked_add(length)?;
    (returned <= allocated
        && returned >= header
        && start >= header
        && address % std::mem::align_of::<u16>() == 0
        && length > 0
        && length % 2 == 0
        && length <= maximum
        && end <= returned)
        .then_some(start..end)
}

fn app_layouts(app: &str) -> &'static [(&'static str, &'static str)] {
    match app {
        "claude-desktop" => &[("Claude", "Claude.exe")],
        "codex" => &[("Codex", "Codex.exe")],
        "hermes" => &[
            ("Hermes Agent", "Hermes Agent.exe"),
            ("Hermes", "Hermes.exe"),
            ("hermes-desktop", "Hermes.exe"),
        ],
        "workbuddy" => &[("WorkBuddy", "WorkBuddy.exe")],
        "workbuddy-ai" => &[
            ("WorkBuddyAI", "WorkBuddyAI.exe"),
            ("WorkBuddy AI", "WorkBuddyAI.exe"),
            ("WorkBuddy-AI", "WorkBuddyAI.exe"),
            ("WorkBuddy AI", "WorkBuddy.exe"),
            ("WorkBuddy-AI", "WorkBuddy.exe"),
            ("WorkBuddyAI", "WorkBuddy.exe"),
        ],
        "qoder" => &[
            ("Qoder CN", "Qoder CN.exe"),
            ("QoderCN", "QoderCN.exe"),
            ("Qoder-CN", "Qoder CN.exe"),
            ("Qoder-CN", "QoderCN.exe"),
            ("Qoder CN", "QoderCN.exe"),
            ("QoderCN", "Qoder CN.exe"),
        ],
        "trae" => &[("Trae CN", "Trae CN.exe")],
        "trae-intl" => &[("Trae", "Trae.exe")],
        "doubaowork" => &[
            ("DoubaoWork\\Application", "DoubaoWork.exe"),
            ("DoubaoWork", "DoubaoWork.exe"),
        ],
        "kimi" => &[
            ("Kimi Code", "Kimi Code.exe"),
            ("KimiCode", "KimiCode.exe"),
            ("Kimi-Code", "Kimi Code.exe"),
            ("Kimi-Code", "KimiCode.exe"),
            ("Kimi Code", "KimiCode.exe"),
            ("KimiCode", "Kimi Code.exe"),
        ],
        "zcode" => &[
            ("ZCode", "ZCode.exe"),
            ("Z-Code", "ZCode.exe"),
            ("Z-Code", "Z-Code.exe"),
            ("ZCode", "Z-Code.exe"),
        ],
        "deepseek-harness" => &[("DeepSeek Harness", "DeepSeek Harness.exe")],
        "bosagent" => super::super::bosagent::WINDOWS_LAYOUTS,
        "t3code" => T3CODE_WINDOWS_LAYOUTS,
        _ => &[],
    }
}

fn installed_images(app: &str, local: &str, programs: &str) -> Vec<String> {
    let mut images = Vec::new();
    let layouts = app_layouts(app);
    if layouts.is_empty() {
        return images;
    }
    if app == "t3code" {
        for root in [
            (!local.is_empty()).then(|| format!(r"{local}\Programs")),
            (!programs.is_empty()).then(|| programs.to_owned()),
        ]
        .into_iter()
        .flatten()
        {
            for (folder, executable) in layouts {
                images.push(format!(r"{root}\{folder}\{executable}"));
            }
        }
        return images;
    }
    if !programs.is_empty() {
        for (folder, executable) in layouts {
            images.push(format!(r"{programs}\{folder}\{executable}"));
        }
    }
    if !local.is_empty() {
        for (folder, executable) in layouts {
            images.push(format!(r"{local}\Programs\{folder}\{executable}"));
        }
        if matches!(
            app,
            "workbuddy" | "workbuddy-ai" | "zcode" | "kimi" | "qoder" | "doubaowork" | "bosagent"
        ) {
            for (folder, executable) in layouts {
                images.push(format!(r"{local}\{folder}\{executable}"));
            }
        } else if app == "claude-desktop" {
            images.push(format!(r"{local}\AnthropicClaude\claude.exe"));
        }
    }
    images
}

fn matches_image(app: &str, image: &str, local: &str, programs: &str) -> bool {
    let image = normalize(image);
    if app == "hermes" && hermes_package_image(&image, programs) {
        return true;
    }
    if installed_images(app, local, programs)
        .iter()
        .any(|path| normalize(path) == image)
    {
        return true;
    }
    if matches!(app, "workbuddy" | "workbuddy-ai")
        && matches_versioned_workbuddy_image(app, &image, local, programs)
    {
        return true;
    }
    let programs = normalize(programs);
    if app == "codex" {
        return codex_store_image(&image, &programs);
    }
    if app != "claude-desktop" {
        return false;
    }
    let local = normalize(local);
    if !local.is_empty() {
        let prefix = format!("{local}\\anthropicclaude\\");
        if let Some(relative) = image.strip_prefix(&prefix) {
            let pieces = relative.split('\\').collect::<Vec<_>>();
            if pieces == ["claude.exe"]
                || (pieces.len() == 2 && pieces[0].starts_with("app-") && pieces[1] == "claude.exe")
            {
                return true;
            }
        }
    }
    if programs.is_empty() {
        return false;
    }
    let prefix = format!("{programs}\\windowsapps\\");
    let Some(relative) = image.strip_prefix(&prefix) else {
        return false;
    };
    let pieces = relative.split('\\').collect::<Vec<_>>();
    (pieces.len() == 2 || (pieces.len() == 3 && pieces[1] == "app"))
        && (pieces[0].starts_with("claude_") || pieces[0].starts_with("anthropicpbc.claude_"))
        && pieces.last() == Some(&"claude.exe")
}

fn hermes_package_image(image: &str, programs: &str) -> bool {
    let programs = normalize(programs);
    if programs.is_empty() {
        return false;
    }
    let prefix = format!("{programs}\\windowsapps\\");
    let image = normalize(image);
    let Some(relative) = image.strip_prefix(&prefix) else {
        return false;
    };
    let Some((package, executable)) = relative.split_once('\\') else {
        return false;
    };
    let parts = package.split('_').collect::<Vec<_>>();
    if parts.len() != 5 || !parts[3].is_empty() || !matches!(parts[2], "x64" | "arm64" | "x86") {
        return false;
    }
    let version = parts[1].split('.').collect::<Vec<_>>();
    if version.len() != 4
        || version
            .iter()
            .any(|v| v.is_empty() || v.parse::<u16>().is_err())
    {
        return false;
    }
    let expected = match (parts[0], parts[4]) {
        ("nousresearch.hermesbundled", "e60prshbsznhj")
        | ("nousresearchinc.hermesagent", "sznbd6dv1j3v4") => "hermes agent.exe",
        ("nousresearch.hermes", "e60prshbsznhj") => "hermes.exe",
        _ => return false,
    };
    executable == expected || executable == format!("app\\{expected}")
}

fn versioned_workbuddy_executable(app: &str) -> &'static str {
    match app {
        "workbuddy" => "WorkBuddy-app.exe",
        "workbuddy-ai" => "WorkBuddyAI-app.exe",
        _ => "",
    }
}

fn matches_versioned_workbuddy_root(app: &str, image: &str, root: &str) -> bool {
    let executable = versioned_workbuddy_executable(app);
    if executable.is_empty() {
        return false;
    }
    let prefix = format!("{}\\versions\\", normalize(root));
    let suffix = format!("\\{}", executable.to_ascii_lowercase());
    image
        .strip_prefix(&prefix)
        .and_then(|rest| rest.strip_suffix(&suffix))
        .is_some_and(|version| !matches!(version, "" | "." | "..") && !version.contains('\\'))
}

fn matches_versioned_workbuddy_image(app: &str, image: &str, local: &str, programs: &str) -> bool {
    // Current WorkBuddy installers keep a version-agnostic launcher at the install
    // root and run the real app from `versions\<version>\<App>-app.exe`. The version
    // directory is dynamic, so these images are matched by prefix instead of being
    // enumerated as fixed candidates.
    let folders: &[&str] = match app {
        "workbuddy" => &["WorkBuddy"],
        "workbuddy-ai" => &["WorkBuddyAI", "WorkBuddy AI", "WorkBuddy-AI"],
        _ => return false,
    };
    let mut roots = Vec::new();
    if !programs.is_empty() {
        roots.push(programs.to_owned());
    }
    if !local.is_empty() {
        roots.push(format!("{local}\\Programs"));
        roots.push(local.to_owned());
    }
    for root in roots {
        for folder in folders {
            if matches_versioned_workbuddy_root(app, image, &format!("{root}\\{folder}")) {
                return true;
            }
        }
    }
    false
}

#[cfg(any(target_os = "windows", test))]
fn matches_registered_image(image: &str, registered: &[String]) -> bool {
    let image = normalize(image);
    registered.iter().any(|path| normalize(path) == image)
}

#[cfg(any(target_os = "windows", test))]
fn matches_versioned_workbuddy_registered(app: &str, image: &str, registered: &[String]) -> bool {
    if versioned_workbuddy_executable(app).is_empty() {
        return false;
    }
    let image = normalize(image);
    registered.iter().any(|executable| {
        executable
            .rsplit_once('\\')
            .is_some_and(|(parent, _)| matches_versioned_workbuddy_root(app, &image, parent))
    })
}

#[cfg(any(target_os = "windows", test))]
fn matches_image_with_registered(
    app: &str,
    image: &str,
    local: &str,
    programs: &str,
    programs_x86: &str,
    registered: &[String],
) -> bool {
    matches_image(app, image, local, programs)
        || (!programs_x86.is_empty() && matches_image(app, image, "", programs_x86))
        || matches_registered_image(image, registered)
        || matches_versioned_workbuddy_registered(app, image, registered)
}

#[cfg(any(target_os = "windows", test))]
fn select_installed_image(
    app: &str,
    local: &str,
    programs: &str,
    programs_x86: &str,
    registered: &[String],
    extra_candidates: &[String],
    is_valid_file: impl Fn(&str) -> bool,
) -> Option<String> {
    registered
        .iter()
        .cloned()
        .chain(installed_images(app, local, programs))
        .chain(
            (!programs_x86.is_empty())
                .then(|| installed_images(app, "", programs_x86))
                .into_iter()
                .flatten(),
        )
        .chain(extra_candidates.iter().cloned())
        .find(|candidate| {
            is_valid_file(candidate)
                && matches_image_with_registered(
                    app,
                    candidate,
                    local,
                    programs,
                    programs_x86,
                    registered,
                )
        })
}

const CODEX_PACKAGE_FAMILY: &str = "OpenAI.Codex_2p2nqsd0c76g0";
const CODEX_AUMID: &str = "OpenAI.Codex_2p2nqsd0c76g0!App";

#[cfg(any(target_os = "windows", test))]
fn cold_launch_aumid(
    app: &str,
    registered: impl Fn(&str) -> Result<bool, String>,
) -> Result<Option<&'static str>, String> {
    let entries: &[(&str, &str)] = match app {
        "codex" => &[(CODEX_PACKAGE_FAMILY, CODEX_AUMID)],
        "hermes" => &[
            (
                "NousResearch.HermesBundled_e60prshbsznhj",
                "NousResearch.HermesBundled_e60prshbsznhj!HermesBundled",
            ),
            (
                "NousResearch.Hermes_e60prshbsznhj",
                "NousResearch.Hermes_e60prshbsznhj!Hermes",
            ),
            (
                "NousResearchInc.HermesAgent_sznbd6dv1j3v4",
                "NousResearchInc.HermesAgent_sznbd6dv1j3v4!HermesBundled",
            ),
        ],
        "claude-desktop" => &[
            ("Claude_pzs8sxrjxfjjc", "Claude_pzs8sxrjxfjjc!Claude"),
            (
                "AnthropicPBC.Claude_pzs8sxrjxfjjc",
                "AnthropicPBC.Claude_pzs8sxrjxfjjc!Claude",
            ),
        ],
        _ => &[],
    };
    for &(family, aumid) in entries {
        if registered(family)? {
            return Ok(Some(aumid));
        }
    }
    Ok(None)
}

fn codex_store_image(image: &str, programs: &str) -> bool {
    let programs = normalize(programs);
    if programs.is_empty() {
        return false;
    }
    let image = normalize(image);
    let prefix = format!(r"{programs}\windowsapps\");
    let Some(relative) = image.strip_prefix(&prefix) else {
        return false;
    };
    let Some((package, image)) = relative.split_once('\\') else {
        return false;
    };
    if !matches!(image, r"app\chatgpt.exe" | r"app\codex.exe") {
        return false;
    }
    let parts = package.split('_').collect::<Vec<_>>();
    let ["openai.codex", version, "x64" | "x86" | "arm64" | "neutral", "", "2p2nqsd0c76g0"] =
        parts.as_slice()
    else {
        return false;
    };
    version.split('.').count() == 4 && version.split('.').all(|part| part.parse::<u16>().is_ok())
}

fn runs_script(args: &[String]) -> bool {
    if args.iter().skip(1).any(|arg| {
        let arg = arg.to_ascii_lowercase();
        [".js", ".cjs", ".mjs"]
            .iter()
            .any(|suffix| arg.ends_with(suffix))
    }) {
        return true;
    }
    args.iter()
        .skip(1)
        .find(|arg| !arg.starts_with('-'))
        .is_some_and(|arg| {
            let arg = normalize(arg);
            !arg.starts_with("\\prefetch:")
                && (arg.starts_with('\\')
                    || arg
                        .as_bytes()
                        .get(1..3)
                        .is_some_and(|bytes| bytes == b":\\"))
        })
}

fn main_process_failure_summary(processes: &[Process]) -> (&'static str, usize, usize) {
    if processes.is_empty() {
        return ("empty", 0, 0);
    }
    if processes.iter().any(|process| process.created == 0) {
        return ("zero_created", processes.len(), 0);
    }
    let roots = processes
        .iter()
        .filter(|process| !processes.iter().any(|parent| parent.pid == process.parent))
        .count();
    let reason = if roots != 1 {
        "roots_count"
    } else {
        "image_mismatch"
    };
    (reason, processes.len(), roots)
}

fn main_process(processes: &[Process]) -> Result<&Process, String> {
    if processes.is_empty() || processes.iter().any(|process| process.created == 0) {
        return Err(CHANGED.into());
    }
    let roots = processes
        .iter()
        .filter(|process| !processes.iter().any(|parent| parent.pid == process.parent))
        .collect::<Vec<_>>();
    if roots.len() != 1
        || processes
            .iter()
            .any(|process| normalize(&process.image) != normalize(&roots[0].image))
    {
        return Err(CHANGED.into());
    }
    Ok(roots[0])
}

#[cfg(any(target_os = "windows", test))]
fn attach_target(live: &[Process]) -> Option<(u32, &str)> {
    main_process(live)
        .ok()
        .map(|main| (main.pid, main.image.as_str()))
}

fn ready_attach_target<'a>(
    app: &str,
    live: &'a [Process],
    has_resources: impl FnOnce(&str) -> bool,
) -> Option<(u32, &'a str)> {
    let (pid, image) = attach_target(live)?;
    // The short-lived WorkBuddy launcher has no Electron renderer to attach to.
    if matches!(app, "workbuddy" | "workbuddy-ai") && !has_resources(image) {
        return None;
    }
    Some((pid, image))
}

fn freshness(processes: &[Process], applied_ms: Option<i64>) -> State {
    if processes.is_empty() {
        return State::Stopped;
    }
    let Some(applied_ms) = applied_ms else {
        return State::Unknown;
    };
    // FILETIME's epoch starts 11644473600 seconds before Unix time.
    let launched = |process: &Process| {
        process
            .created
            .checked_sub(116_444_736_000_000_000)
            .map(|ticks| (ticks / 10_000) as i64)
    };
    if processes.iter().any(|process| {
        launched(process).is_some_and(|launched| super::started_before_change(launched, applied_ms))
    }) {
        State::RestartRequired
    } else if processes.iter().any(|process| launched(process).is_none()) {
        State::Unknown
    } else {
        State::Current
    }
}

fn restart_with(
    runtime: &impl Runtime,
    applied_ms: Option<i64>,
    valid: impl Fn() -> bool,
) -> Result<(), String> {
    let app = runtime.app();
    if !valid() {
        log::warn!("[DesktopRestart] windows rejected app={app} phase=pre_probe_invalid");
        return Err(super::super::CONFLICT.into());
    }
    let processes = runtime.processes().inspect_err(|error| {
        log::warn!("[DesktopRestart] windows failed app={app} phase=initial_probe error={error}");
    })?;
    restart_processes(runtime, processes, applied_ms, valid)
}

fn launch_aumid<'a>(app: &str, process: &'a Process, programs: &str) -> Option<&'a str> {
    if app != "codex" {
        return process.aumid.as_deref();
    }
    codex_store_image(&process.image, programs).then(|| {
        process
            .aumid
            .as_deref()
            .filter(|id| {
                id.split_once('!').is_some_and(|(family, entry)| {
                    family.eq_ignore_ascii_case(CODEX_PACKAGE_FAMILY)
                        && !entry.is_empty()
                        && entry.bytes().all(|byte| {
                            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-')
                        })
                })
            })
            .unwrap_or(CODEX_AUMID)
    })
}

fn recover_with(runtime: &impl Runtime, valid: impl Fn() -> bool) -> Result<(), String> {
    let app = runtime.app();
    if !valid() {
        log::warn!("[DesktopRestart] windows rejected app={app} phase=recover_invalid");
        return Err(super::super::CONFLICT.into());
    }
    let processes = runtime.processes().inspect_err(|error| {
        log::warn!("[DesktopRestart] windows failed app={app} phase=recover_probe error={error}");
    })?;
    if processes.is_empty() {
        return Ok(());
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| CHANGED)?
        .as_millis();
    let applied_ms = i64::try_from(now).map_err(|_| CHANGED)?;
    restart_processes(runtime, processes, Some(applied_ms), valid)
}

fn restart_processes(
    runtime: &impl Runtime,
    processes: Vec<Process>,
    applied_ms: Option<i64>,
    valid: impl Fn() -> bool,
) -> Result<(), String> {
    restart_verified_processes(runtime, processes, applied_ms, valid, false)
}

fn verified_replacement(app: &str, live: &[Process], previous: &[Process]) -> Result<bool, String> {
    if live.is_empty() {
        return Ok(false);
    }
    let main = main_process(live)?;
    let required_args = super::launch_arguments(app);
    let args_ok = required_args.is_empty()
        || required_args
            .iter()
            .all(|required| main.args.iter().any(|arg| arg == required));
    Ok(args_ok
        && normalize(&main.image) == normalize(&main_process(previous)?.image)
        && !live.iter().any(|process| {
            previous
                .iter()
                .any(|old| old.pid == process.pid && old.created == process.created)
        }))
}

fn is_descendant_of(candidate: &Process, root: &Process, processes: &[Process]) -> bool {
    let expected_image = normalize(&root.image);
    if normalize(&candidate.image) != expected_image || candidate.created < root.created {
        return false;
    }
    let mut current = candidate;
    for _ in 0..=processes.len() {
        if current.pid == root.pid && current.created == root.created {
            return true;
        }
        let Some(parent) = processes
            .iter()
            .find(|process| process.pid == current.parent)
        else {
            return false;
        };
        if parent.pid == current.pid
            || normalize(&parent.image) != expected_image
            || parent.created < root.created
            || parent.created > current.created
        {
            return false;
        }
        current = parent;
    }
    false
}

fn is_expected_shutdown_process(
    candidate: &Process,
    processes: &[Process],
    main: &Process,
    live: &[Process],
) -> bool {
    processes.contains(candidate)
        || (live.contains(main)
            && normalize(&candidate.image) == normalize(&main.image)
            && candidate.created >= main.created
            && is_descendant_of(candidate, main, live))
}

fn has_unexpected_live_process(live: &[Process], processes: &[Process], main: &Process) -> bool {
    live.iter()
        .any(|process| !is_expected_shutdown_process(process, processes, main, live))
}

fn same_instance_remaining(remaining: &[Process], processes: &[Process], main: &Process) -> bool {
    remaining.contains(main) && !has_unexpected_live_process(remaining, processes, main)
}

fn restart_verified_processes(
    runtime: &impl Runtime,
    mut processes: Vec<Process>,
    applied_ms: Option<i64>,
    valid: impl Fn() -> bool,
    manual: bool,
) -> Result<(), String> {
    let app = runtime.app();
    log::info!(
        "[DesktopRestart] windows action_start app={} manual={} initial_processes={}",
        app,
        manual,
        processes.len()
    );
    for attempt in 0..3 {
        if manual && processes.is_empty() {
            log::info!("[DesktopRestart] windows cold_launch app={app}");
            return runtime.open_installed(valid).inspect_err(|error| {
                log::warn!(
                    "[DesktopRestart] windows failed app={app} phase=open_installed error={error}"
                );
            });
        }
        let state = freshness(&processes, applied_ms);
        if !manual && state != State::RestartRequired {
            log::warn!(
                "[DesktopRestart] windows rejected app={} phase=freshness state={:?} processes={}",
                app,
                state,
                processes.len()
            );
            return Err(CHANGED.into());
        }
        if let Err(error) = main_process(&processes) {
            let (reason, count, roots) = main_process_failure_summary(&processes);
            log::warn!(
                "[DesktopRestart] windows rejected app={app} phase=main_process reason={reason} processes={count} roots={roots}"
            );
            return Err(error);
        }
        if !valid() {
            log::warn!("[DesktopRestart] windows rejected app={app} phase=pre_close_invalid");
            return Err(CHANGED.into());
        }
        let latest = runtime.processes().inspect_err(|error| {
            log::warn!(
                "[DesktopRestart] windows failed app={app} phase=resample_probe error={error}"
            );
        })?;
        if latest == processes {
            break;
        }
        if !manual || attempt == 2 {
            log::warn!(
                "[DesktopRestart] windows rejected app={} phase=resample_race attempt={} prev_count={} latest_count={}",
                app,
                attempt,
                processes.len(),
                latest.len()
            );
            return Err(CHANGED.into());
        }
        processes = latest;
    }
    let main = main_process(&processes)?;
    runtime.close(&processes).map_err(|error| {
        let mapped = phase_error(error, QUIT_FAILED);
        log::warn!("[DesktopRestart] windows failed app={app} phase=close error={mapped}");
        mapped
    })?;
    let closed = match runtime.wait_closed(&processes) {
        Ok(closed) => closed,
        Err(error) if manual && error == CHANGED => {
            if !valid() {
                log::warn!("[DesktopRestart] windows rejected app={app} phase=wait_closed_invalid");
                return Err(super::super::CONFLICT.into());
            }
            let live = runtime.processes().inspect_err(|probe_err| {
                log::warn!(
                    "[DesktopRestart] windows failed app={app} phase=wait_closed_recheck error={probe_err}"
                );
            })?;
            if live.is_empty() {
                Closed::Exited
            } else if verified_replacement(app, &live, &processes)? {
                log::info!(
                    "[DesktopRestart] windows relaunched_during_close app={} live={}",
                    app,
                    live.len()
                );
                return Ok(());
            } else {
                log::warn!(
                    "[DesktopRestart] windows failed app={} phase=wait_closed error={} live={}",
                    app,
                    error,
                    live.len()
                );
                return Err(error);
            }
        }
        Err(error) => {
            log::warn!("[DesktopRestart] windows failed app={app} phase=wait_closed error={error}");
            return Err(error);
        }
    };
    if closed == Closed::Remains {
        if !valid() {
            log::warn!("[DesktopRestart] windows rejected app={app} phase=post_close_invalid");
            return Err(super::super::CONFLICT.into());
        }
        let remaining = runtime.processes().inspect_err(|error| {
            log::warn!(
                "[DesktopRestart] windows failed app={app} phase=remains_probe error={error}"
            );
        })?;
        if remaining.is_empty() {
            // The app finished exiting right after wait_closed reported remains.
        } else if manual && verified_replacement(app, &remaining, &processes)? {
            log::info!(
                "[DesktopRestart] windows relaunched_after_close app={} live={}",
                app,
                remaining.len()
            );
            return Ok(());
        } else if same_instance_remaining(&remaining, &processes, main) {
            runtime.end_tree(main).inspect_err(|error| {
                log::warn!(
                    "[DesktopRestart] windows failed app={app} phase=end_tree error={error}"
                );
            })?;
            runtime.wait_gone().inspect_err(|error| {
                log::warn!(
                    "[DesktopRestart] windows failed app={app} phase=wait_gone error={error}"
                );
            })?;
        } else if remaining.iter().all(|process| processes.contains(process)) {
            runtime.wait_gone().inspect_err(|error| {
                log::warn!(
                    "[DesktopRestart] windows failed app={app} phase=wait_gone error={error}"
                );
            })?;
        } else {
            log::warn!(
                "[DesktopRestart] windows rejected app={} phase=remains_unexpected remaining={} initial={}",
                app,
                remaining.len(),
                processes.len()
            );
            return Err(CHANGED.into());
        }
    }
    if !valid() {
        log::warn!("[DesktopRestart] windows rejected app={app} phase=pre_launch_invalid");
        return Err(super::super::CONFLICT.into());
    }
    let live = runtime.processes().inspect_err(|error| {
        log::warn!(
            "[DesktopRestart] windows failed app={app} phase=pre_launch_probe error={error}"
        );
    })?;
    if !live.is_empty() {
        if manual && verified_replacement(app, &live, &processes)? {
            log::info!(
                "[DesktopRestart] windows relaunched_before_launch app={} live={}",
                app,
                live.len()
            );
            return Ok(());
        }
        log::warn!(
            "[DesktopRestart] windows rejected app={} phase=still_live live={} initial={}",
            app,
            live.len(),
            processes.len()
        );
        return Err(CHANGED.into());
    }
    runtime.launch(main).map_err(|error| {
        let mapped = phase_error(error, OPEN_FAILED);
        log::warn!("[DesktopRestart] windows failed app={app} phase=launch error={mapped}");
        mapped
    })?;
    runtime.wait_back().map_err(|error| {
        let mapped = phase_error(error, OPEN_FAILED);
        log::warn!("[DesktopRestart] windows failed app={app} phase=wait_back error={mapped}");
        mapped
    })
}

fn complete_tree<T>(
    entries: &[T],
    mut end: impl FnMut(&T) -> Result<(), String>,
) -> Result<(), String> {
    let mut failure = None;
    for entry in entries {
        if let Err(error) = end(entry) {
            failure.get_or_insert(error);
        }
    }
    failure.map_or(Ok(()), Err)
}

#[cfg(target_os = "windows")]
#[path = "windows/native.rs"]
mod native;
#[cfg(target_os = "windows")]
pub(super) fn recover_codex(valid: impl Fn() -> bool) -> Result<(), String> {
    recover_with(&native::Native::codex_recovery(), valid)
}

#[cfg(any(target_os = "windows", test))]
pub(super) fn supported(app: &str) -> bool {
    // Only apps with verified Windows process identity can restart here.
    app == "t3code" || !process_names(app).is_empty()
}
#[cfg(target_os = "windows")]
pub(super) fn running_pid(app: &str) -> Result<Option<u32>, String> {
    let processes = native::Native::new(app).processes()?;
    if processes.is_empty() {
        return Ok(None);
    }
    Ok(Some(main_process(&processes)?.pid))
}
#[cfg(target_os = "windows")]
pub(super) fn running_executable(app: &str) -> Result<Option<std::path::PathBuf>, String> {
    let processes = native::Native::new(app).processes()?;
    if processes.is_empty() {
        return Ok(None);
    }
    Ok(Some(std::path::PathBuf::from(
        main_process(&processes)?.image.clone(),
    )))
}
#[cfg(target_os = "windows")]
pub(super) fn state(app: &str, applied_ms: Option<i64>) -> State {
    if !supported(app) {
        return State::Unsupported;
    }
    native::Native::new(app)
        .processes()
        .map_or(State::Unknown, |processes| {
            freshness(&processes, applied_ms)
        })
}

#[cfg(target_os = "windows")]
pub(super) fn launched_since(app: &str, since_ms: i64) -> Option<bool> {
    if !supported(app) {
        return None;
    }
    let processes = native::Native::new(app).processes().ok()?;
    super::launched_since_times(
        processes.iter().map(|process| {
            process
                .created
                .checked_sub(116_444_736_000_000_000)
                .map(|ticks| (ticks / 10_000) as i64)
        }),
        since_ms,
    )
}
#[cfg(target_os = "windows")]
pub(super) fn restart_manual(app: &str) -> Result<(), String> {
    if !supported(app) {
        return Err("agentConnections.restartUnsupported".into());
    }
    restart_manual_with(&native::Native::for_restart(app))
}

fn restart_manual_with(runtime: &impl Runtime) -> Result<(), String> {
    let app = runtime.app();
    let processes = runtime.processes().inspect_err(|error| {
        log::warn!("[DesktopRestart] windows failed app={app} phase=initial_probe error={error}");
    })?;
    restart_verified_processes(runtime, processes, None, || true, true)
}

#[cfg(target_os = "windows")]
pub(super) fn restart(
    app: &str,
    applied_ms: Option<i64>,
    valid: impl Fn() -> bool,
) -> Result<(), String> {
    if !supported(app) {
        return Err("agentConnections.restartUnsupported".into());
    }
    let runtime = native::Native::for_restart(app);
    if (matches!(app, "trae" | "trae-intl" | "doubaowork")
        || super::super::model_control::authorized(app))
        && state(app, applied_ms) == State::Stopped
    {
        return runtime.open_installed(valid);
    }
    if app == "codex" {
        let processes = runtime.processes().inspect_err(|error| {
            log::warn!(
                "[DesktopRestart] windows failed app={app} phase=initial_probe error={error}"
            );
        })?;
        restart_verified_processes(&runtime, processes, applied_ms, valid, true)
    } else {
        restart_with(&runtime, applied_ms, valid)
    }
}

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod tests {
    use super::*;

    #[test]
    fn hermes_desktop_process_selection_rejects_cli_downloads_and_foreign_packages() {
        let local = r"C:\Users\synthetic\AppData\Local";
        let programs = r"C:\Program Files";
        assert!(supported("hermes"));
        for image in installed_images("hermes", local, programs) {
            assert!(matches_image("hermes", &image, local, programs));
        }
        for image in [
            r"C:\Program Files\WindowsApps\NousResearch.HermesBundled_0.27.1.2_x64__e60prshbsznhj\app\Hermes Agent.exe",
            r"C:\Program Files\WindowsApps\NousResearchInc.HermesAgent_0.27.1.2_arm64__sznbd6dv1j3v4\Hermes Agent.exe",
        ] {
            assert!(matches_image("hermes", image, local, programs));
        }
        for image in [
            r"C:\Downloads\Hermes.exe",
            r"C:\Users\synthetic\AppData\Local\hermes\bin\hermes.exe",
            r"C:\Program Files\WindowsApps\NousResearch.HermesBundled_0.27.1.2_x64__wrong\app\Hermes Agent.exe",
        ] {
            assert!(!matches_image("hermes", image, local, programs));
        }
        assert_eq!(
            cold_launch_aumid("hermes", |family| Ok(
                family == "NousResearch.HermesBundled_e60prshbsznhj"
            )),
            Ok(Some(
                "NousResearch.HermesBundled_e60prshbsznhj!HermesBundled"
            ))
        );
        let runtime = Fake::for_app("hermes", vec![vec![]], Closed::Exited);
        assert_eq!(restart_manual_with(&runtime), Ok(()));
        assert_eq!(*runtime.events.borrow(), ["open_installed"]);
        let running = Process {
            image: r"C:\Program Files\Hermes Agent\Hermes Agent.exe".into(),
            args: vec!["Hermes Agent.exe".into()],
            ..process()
        };
        let runtime = Fake::for_app(
            "hermes",
            vec![vec![running.clone()], vec![running], vec![]],
            Closed::Exited,
        );
        assert_eq!(restart_manual_with(&runtime), Ok(()));
        assert_eq!(
            *runtime.events.borrow(),
            ["close", "wait_closed", "launch", "wait_back"]
        );
    }

    #[test]
    fn image_query_recovers_primary_error_31_without_accepting_unverified_names() {
        for app in crate::app_config::AppType::all().filter(|app| supported(app.as_str())) {
            let app = app.as_str();
            let image = r"C:\Program Files\Synthetic\Agent.exe";
            assert_eq!(
                query_image_with(|| Ok(image.into()), || panic!("unneeded fallback")).unwrap(),
                image,
                "{app}"
            );
            assert_eq!(
                query_image_with(|| Err("synthetic_win32_31".into()), || Ok(image.into())).unwrap(),
                image,
                "{app}"
            );
            assert!(query_image_with(
                || Err("synthetic_win32_31".into()),
                || Err("synthetic_query_failed".into())
            )
            .is_err());
            for invalid in ["Agent.exe", "", "C:\\Synthetic\0Agent.exe"] {
                assert!(query_image_with(
                    || Err("synthetic_win32_31".into()),
                    || Ok(invalid.into())
                )
                .is_err());
            }
        }
    }

    #[test]
    fn native_image_unicode_range_is_bounded_before_dereferencing() {
        assert_eq!(
            image_string_range(0x1000, 128, 64, 16, 0x1010, 20, 22),
            Some(16..36)
        );
        for (returned, address, length, maximum) in [
            (129, 0x1010, 20, 22),
            (64, 0x1000, 20, 22),
            (64, 0x1011, 20, 22),
            (64, 0x1010, 21, 22),
            (64, 0x1010, 24, 22),
            (64, 0x1030, 20, 22),
            (64, 0x1010, 0, 0),
            (64, usize::MAX - 1, 20, 22),
        ] {
            assert!(
                image_string_range(0x1000, 128, returned, 16, address, length, maximum).is_none()
            );
        }
    }

    #[test]
    fn cold_launch_selects_the_registered_desktop_entry() {
        for (app, family, expected) in [
            (
                "claude-desktop",
                "Claude_pzs8sxrjxfjjc",
                "Claude_pzs8sxrjxfjjc!Claude",
            ),
            (
                "claude-desktop",
                "AnthropicPBC.Claude_pzs8sxrjxfjjc",
                "AnthropicPBC.Claude_pzs8sxrjxfjjc!Claude",
            ),
            ("codex", CODEX_PACKAGE_FAMILY, CODEX_AUMID),
        ] {
            assert_eq!(
                cold_launch_aumid(app, |candidate| Ok(candidate == family)),
                Ok(Some(expected))
            );
            assert_eq!(cold_launch_aumid(app, |_| Ok(false)), Ok(None));
            assert_eq!(
                cold_launch_aumid(app, |_| Err("lookup".into())),
                Err("lookup".into())
            );
        }
        assert_eq!(
            cold_launch_aumid("claude", |_| panic!("unexpected package query")),
            Ok(None)
        );
    }

    #[test]
    fn windows_launch_clock_precision_matches_macos() {
        for started in [4000, 4001, 4999, 5000, 5001] {
            let mut copy = process();
            copy.created = 116_444_736_000_000_000 + started * 10_000;
            assert_eq!(freshness(&[copy], Some(5000)), State::Current);
        }
        let mut copy = process();
        copy.created = 116_444_736_000_000_000 + 3999 * 10_000;
        assert_eq!(freshness(&[copy], Some(5000)), State::RestartRequired);
    }

    #[test]
    fn confirmed_chatgpt_restart_reopens_a_current_windows_app() {
        let processes = vec![process()];
        let runtime = Fake::new(vec![processes.clone(), vec![]], Closed::Exited);
        assert_eq!(
            restart_verified_processes(&runtime, processes, Some(0), || true, true),
            Ok(())
        );
        assert!(runtime.events.borrow().contains(&"launch"));
    }

    #[test]
    fn confirmed_restart_accepts_a_current_verified_windows_desktop() {
        let processes = vec![process()];
        let runtime = Fake::new(vec![processes.clone(), processes, vec![]], Closed::Exited);
        assert_eq!(restart_manual_with(&runtime), Ok(()));
        assert!(runtime.events.borrow().contains(&"launch"));
        assert!(runtime.events.borrow().contains(&"wait_back"));
    }

    #[test]
    fn manual_restart_opens_a_stopped_windows_desktop() {
        let runtime = Fake::new(vec![vec![]], Closed::Exited);
        assert_eq!(restart_manual_with(&runtime), Ok(()));
        assert_eq!(*runtime.events.borrow(), ["open_installed"]);
    }

    #[test]
    fn manual_restart_resamples_windows_processes_before_close() {
        let old = vec![process()];
        let replacement = vec![Process {
            pid: 456,
            ..process()
        }];
        let runtime = Fake::new(
            vec![old, replacement.clone(), replacement, vec![]],
            Closed::Exited,
        );
        assert_eq!(restart_manual_with(&runtime), Ok(()));
        assert_eq!(
            *runtime.events.borrow(),
            ["close", "wait_closed", "launch", "wait_back"]
        );
    }

    #[test]
    fn manual_restart_accepts_a_verified_windows_relaunch_during_close() {
        let old = vec![process()];
        let replacement = vec![Process {
            pid: 456,
            created: process().created + 10000,
            args: super::super::launch_arguments("workbuddy")
                .iter()
                .map(|arg| (*arg).into())
                .collect(),
            ..process()
        }];
        let runtime = Fake::new(vec![old.clone(), old, replacement], Closed::Exited);
        assert_eq!(restart_manual_with(&runtime), Ok(()));
        assert_eq!(*runtime.events.borrow(), ["close", "wait_closed"]);
    }

    #[test]
    fn manual_restart_handles_native_windows_replacement_discovery() {
        let old = vec![process()];
        let replacement = vec![Process {
            pid: 456,
            created: process().created + 10000,
            args: super::super::launch_arguments("workbuddy")
                .iter()
                .map(|arg| (*arg).into())
                .collect(),
            ..process()
        }];
        let mut runtime = Fake::new(vec![old.clone(), old, replacement], Closed::Exited);
        runtime.wait_changed = true;
        assert_eq!(restart_manual_with(&runtime), Ok(()));
        assert_eq!(*runtime.events.borrow(), ["close", "wait_closed"]);
    }

    #[test]
    fn manual_restart_never_accepts_a_live_original_windows_process_as_replacement() {
        let old = vec![process()];
        let altered = vec![Process {
            args: vec!["changed".into()],
            ..process()
        }];
        let mut runtime = Fake::new(vec![old.clone(), old, altered], Closed::Exited);
        runtime.wait_changed = true;
        assert_eq!(restart_manual_with(&runtime), Err(CHANGED.into()));
        assert_eq!(*runtime.events.borrow(), ["close", "wait_closed"]);
    }

    #[test]
    fn manual_restart_bounds_windows_discovery_races_without_closing() {
        let snapshots = (1..=4)
            .map(|pid| vec![Process { pid, ..process() }])
            .collect();
        let runtime = Fake::new(snapshots, Closed::Exited);
        assert_eq!(restart_manual_with(&runtime), Err(CHANGED.into()));
        assert!(runtime.events.borrow().is_empty());
    }

    #[test]
    fn manual_restart_rejects_unidentified_or_other_windows_replacements() {
        for replacement in [
            Process {
                created: 0,
                ..process()
            },
            Process {
                image: r"C:\Program Files\Other\Other.exe".into(),
                ..process()
            },
        ] {
            let old = vec![process()];
            let runtime = Fake::new(vec![old.clone(), old, vec![replacement]], Closed::Exited);
            assert_eq!(restart_manual_with(&runtime), Err(CHANGED.into()));
            assert_eq!(*runtime.events.borrow(), ["close", "wait_closed"]);
        }
    }

    #[test]
    fn stopped_windows_restart_reports_an_unsuccessful_launch() {
        let mut runtime = Fake::new(vec![vec![]], Closed::Exited);
        runtime.fail = Some("open_installed");
        assert_eq!(restart_manual_with(&runtime), Err(RUNNING.into()));
        assert_eq!(*runtime.events.borrow(), ["open_installed"]);
    }

    #[test]
    fn stopped_windows_install_candidates_retain_agent_identity() {
        let local = r"C:\Users\synthetic\AppData\Local";
        let programs = r"C:\Program Files";
        for app in [
            "workbuddy",
            "workbuddy-ai",
            "codex",
            "qoder",
            "trae",
            "trae-intl",
            "doubaowork",
            "claude-desktop",
            "kimi",
            "t3code",
            "zcode",
            "deepseek-harness",
        ] {
            let images = installed_images(app, local, programs);
            assert!(!images.is_empty(), "{app}");
            assert!(
                images
                    .iter()
                    .all(|image| matches_image(app, image, local, programs)),
                "{app}"
            );
            assert!(installed_images(app, "", "").is_empty());
        }
        assert!(installed_images("unknown", local, programs).is_empty());
    }

    #[test]
    fn zcode_windows_identity_uses_known_install_paths() {
        let local = r"C:\Users\synthetic\AppData\Local";
        let programs = r"C:\Program Files";
        for image in [
            r"C:\Program Files\ZCode\ZCode.exe",
            r"C:\Program Files\Z-Code\Z-Code.exe",
            r"C:\Users\synthetic\AppData\Local\Programs\ZCode\ZCode.exe",
            r"C:\Users\synthetic\AppData\Local\ZCode\ZCode.exe",
        ] {
            assert!(matches_image("zcode", image, local, programs));
        }
        for image in [
            r"C:\Downloads\ZCode.exe",
            r"C:\Program Files\ZCode\other.exe",
            r"C:\Program Files\Other\ZCode.exe",
        ] {
            assert!(!matches_image("zcode", image, local, programs));
        }
    }

    #[test]
    fn windows_process_names_match_only_registered_desktop_adapters() {
        for (app, names) in [
            ("claude-desktop", &["claude.exe"][..]),
            ("codex", &["ChatGPT.exe", "Codex.exe"]),
            ("workbuddy", &["WorkBuddy.exe", "WorkBuddy-app.exe"]),
            (
                "workbuddy-ai",
                &["WorkBuddyAI.exe", "WorkBuddyAI-app.exe", "WorkBuddy.exe"],
            ),
            ("qoder", &["Qoder CN.exe", "QoderCN.exe"]),
            ("trae", &["Trae CN.exe"]),
            ("trae-intl", &["Trae.exe"]),
            ("doubaowork", &["DoubaoWork.exe"]),
            ("kimi", &["Kimi Code.exe", "KimiCode.exe"]),
            ("zcode", &["ZCode.exe", "Z-Code.exe"]),
            ("deepseek-harness", &["DeepSeek Harness.exe"]),
            (
                "t3code",
                &["T3 Code.exe", "T3 Code (Alpha).exe", "T3 Code (Beta).exe"],
            ),
        ] {
            assert!(supported(app), "{app}");
            for name in names {
                assert!(
                    matches_process_name(app, &name.to_ascii_uppercase()),
                    "{app}"
                );
            }
            assert!(!matches_process_name(app, ""), "{app}");
            assert!(!matches_process_name(app, "dsh.exe"), "{app}");
            assert_eq!(
                matches_process_name(app, "claude.exe"),
                app == "claude-desktop"
            );
        }
        for app in [
            "claude",
            "gemini",
            "grokbuild",
            "opencode",
            "openclaw",
            "pi",
            "qwen",
            "glm",
            "unknown",
        ] {
            assert!(!supported(app), "{app}");
            assert!(!matches_process_name(app, "claude.exe"), "{app}");
            assert!(!matches_process_name(app, "DeepSeek Harness.exe"), "{app}");
        }
    }

    #[test]
    fn confirmed_harness_restart_selects_and_reopens_the_running_windows_desktop() {
        let local = r"C:\Users\synthetic\AppData\Local";
        let programs = r"C:\Program Files";
        let app = "deepseek-harness";
        for image in installed_images(app, local, programs) {
            let select = || {
                [
                    ("DEEPSEEK HARNESS.EXE", image.as_str()),
                    ("DeepSeek Harness.exe", r"C:\Downloads\DeepSeek Harness.exe"),
                    ("dsh.exe", r"C:\Program Files\DeepSeek Harness\dsh.exe"),
                    ("claude.exe", r"C:\Program Files\Claude\claude.exe"),
                ]
                .into_iter()
                .enumerate()
                .filter(|(_, (name, image))| {
                    matches_process_name(app, name) && matches_image(app, image, local, programs)
                })
                .map(|(index, (name, image))| Process {
                    pid: 10 + index as u32,
                    image: image.into(),
                    args: vec![name.into()],
                    ..process()
                })
                .collect::<Vec<_>>()
            };
            let running = select();
            assert_eq!(running.len(), 1);
            assert_eq!(running[0].image, image);
            let runtime = Fake::new(vec![running, select(), vec![]], Closed::Exited);
            assert_eq!(restart_manual_with(&runtime), Ok(()));
            assert_eq!(
                *runtime.events.borrow(),
                ["close", "wait_closed", "launch", "wait_back"]
            );
        }
    }

    #[test]
    fn deepseek_harness_restart_requires_a_verified_stale_desktop() {
        let local = r"C:\Users\synthetic\AppData\Local";
        let programs = r"C:\Program Files";
        assert!(supported("deepseek-harness"));
        let images = installed_images("deepseek-harness", local, programs);
        assert_eq!(images.len(), 2);
        for image in images {
            assert!(matches_image("deepseek-harness", &image, local, programs));
            let mut running = process();
            running.image = image;
            assert_eq!(freshness(&[running], Some(2000)), State::RestartRequired);
        }
        assert!(!matches_image(
            "deepseek-harness",
            r"C:\Downloads\DeepSeek Harness.exe",
            local,
            programs,
        ));
        assert!(!matches_image(
            "deepseek-harness",
            r"C:\Program Files\DeepSeek Harness\dsh.exe",
            local,
            programs,
        ));
        assert_eq!(freshness(&[], Some(2000)), State::Stopped);
    }

    #[test]
    fn t3_windows_identity_rejects_foreign_paths_and_codex_processes() {
        let local = r"C:\Users\synthetic\AppData\Local";
        let programs = r"C:\Program Files";
        for image in [
            r"C:\Downloads\T3 Code.exe",
            r"C:\Program Files\Other\T3 Code.exe",
            r"C:\Program Files\T3 Code\codex.exe",
            r"C:\Program Files\T3 Code (Beta)\T3 Code.exe",
        ] {
            assert!(!matches_image("t3code", image, local, programs));
        }
    }

    #[test]
    fn t3_windows_nightly_resolves_a_verified_stale_process_and_cold_launch_target() {
        let local = r"C:\Users\synthetic\AppData\Local";
        let programs = r"C:\Program Files";
        let name = "T3 Code (Nightly).exe";
        assert!(matches_process_name("t3code", name));
        assert!(!matches_process_name("t3code", "t3.exe"));
        for image in [
            r"C:\Users\synthetic\AppData\Local\Programs\t3code\T3 Code (Nightly).exe",
            r"C:\Program Files\T3 Code (Nightly)\T3 Code (Nightly).exe",
        ] {
            assert!(matches_image("t3code", image, local, programs));
            assert_eq!(
                select_installed_image("t3code", local, programs, "", &[], &[], |candidate| {
                    candidate == image
                })
                .as_deref(),
                Some(image)
            );
            let stale = Process {
                image: image.into(),
                args: vec![image.into()],
                ..process()
            };
            let processes = vec![stale];
            assert_eq!(freshness(&processes, Some(2000)), State::RestartRequired);
            let runtime = Fake::for_app(
                "t3code",
                vec![processes.clone(), processes, vec![]],
                Closed::Exited,
            );
            assert_eq!(restart_manual_with(&runtime), Ok(()));
            assert_eq!(
                *runtime.events.borrow(),
                ["close", "wait_closed", "launch", "wait_back"]
            );
        }
        assert!(!matches_image(
            "t3code",
            r"C:\Downloads\T3 Code (Nightly).exe",
            local,
            programs
        ));
    }

    #[test]
    fn windows_restart_reports_the_failed_phase() {
        for (phase, expected) in [
            ("close", "agentConnections.restartQuitFailed"),
            ("launch", "agentConnections.restartOpenFailed"),
            ("wait_back", "agentConnections.restartOpenFailed"),
        ] {
            let processes = vec![process()];
            let mut runtime = Fake::new(vec![processes.clone(), vec![]], Closed::Exited);
            runtime.fail = Some(phase);
            assert_eq!(
                restart_verified_processes(&runtime, processes, Some(0), || true, true),
                Err(expected.into())
            );
        }
    }

    #[test]
    fn windows_restart_requires_a_replacement_after_a_successful_launch() {
        let processes = vec![process()];
        let mut runtime = Fake::new(vec![processes.clone(), vec![]], Closed::Exited);
        runtime.fail = Some("wait_back");
        assert_eq!(
            restart_verified_processes(&runtime, processes, Some(0), || true, true),
            Err(OPEN_FAILED.into())
        );
        assert_eq!(
            *runtime.events.borrow(),
            ["close", "wait_closed", "launch", "wait_back"]
        );
    }
    use std::{cell::RefCell, collections::VecDeque};
    #[test]
    fn qoder_windows_identity_rejects_other_install_roots_and_other_products() {
        assert!(matches_image(
            "qoder",
            r"C:\Program Files\Qoder CN\Qoder CN.exe",
            r"C:\Users\synthetic\AppData\Local",
            r"C:\Program Files"
        ));
        assert!(matches_image(
            "qoder",
            r"C:\Users\synthetic\AppData\Local\Programs\Qoder CN\Qoder CN.exe",
            r"C:\Users\synthetic\AppData\Local",
            r"C:\Program Files"
        ));
        assert!(!matches_image(
            "qoder",
            r"C:\Downloads\Qoder CN.exe",
            r"C:\Users\synthetic\AppData\Local",
            r"C:\Program Files"
        ));
        assert!(!matches_image(
            "qoder",
            r"C:\Program Files\Qoder\Qoder.exe",
            r"C:\Users\synthetic\AppData\Local",
            r"C:\Program Files"
        ));
    }
    fn process() -> Process {
        Process {
            pid: 10,
            parent: 4,
            image: r"C:\Program Files\WorkBuddy\WorkBuddy.exe".into(),
            args: vec!["WorkBuddy.exe".into()],
            created: 116_444_736_005_000_000,
            aumid: None,
        }
    }
    struct Fake {
        app: &'static str,
        snapshots: RefCell<VecDeque<Vec<Process>>>,
        events: RefCell<Vec<&'static str>>,
        closed: Closed,
        fail: Option<&'static str>,
        wait_changed: bool,
    }
    impl Fake {
        fn new(snapshots: Vec<Vec<Process>>, closed: Closed) -> Self {
            Self::for_app("workbuddy", snapshots, closed)
        }
        fn for_app(app: &'static str, snapshots: Vec<Vec<Process>>, closed: Closed) -> Self {
            Self {
                app,
                snapshots: RefCell::new(snapshots.into()),
                events: RefCell::new(vec![]),
                closed,
                fail: None,
                wait_changed: false,
            }
        }
        fn event(&self, name: &'static str) -> Result<(), String> {
            self.events.borrow_mut().push(name);
            if self.fail == Some(name) {
                Err(RUNNING.into())
            } else {
                Ok(())
            }
        }
    }
    impl Runtime for Fake {
        fn app(&self) -> &str {
            self.app
        }
        fn processes(&self) -> Result<Vec<Process>, String> {
            Ok(self
                .snapshots
                .borrow_mut()
                .pop_front()
                .expect("unexpected discovery"))
        }
        fn open_installed(&self, valid: impl Fn() -> bool) -> Result<(), String> {
            assert!(valid());
            self.event("open_installed")
        }
        fn close(&self, _: &[Process]) -> Result<(), String> {
            self.event("close")
        }
        fn wait_closed(&self, _: &[Process]) -> Result<Closed, String> {
            self.event("wait_closed")?;
            if self.wait_changed {
                return Err(CHANGED.into());
            }
            Ok(self.closed)
        }
        fn end_tree(&self, _: &Process) -> Result<(), String> {
            self.event("end")
        }
        fn wait_gone(&self) -> Result<(), String> {
            self.event("wait_gone")
        }
        fn launch(&self, _: &Process) -> Result<(), String> {
            self.event("launch")
        }
        fn wait_back(&self) -> Result<(), String> {
            self.event("wait_back")
        }
    }
    #[test]
    fn windows_selection_accepts_only_verified_install_paths_and_excludes_scripts() {
        let local = r"C:\Users\synthetic\AppData\Local";
        let programs = r"C:\Program Files";
        for image in [
            r"C:\Program Files\WorkBuddy\WorkBuddy.exe",
            r"c:/program files/workbuddy/WORKBUDDY.EXE",
        ] {
            assert!(matches_image("workbuddy", image, local, programs));
        }
        for image in [
            r"C:\Program Files\WorkBuddy AI\WorkBuddy.exe",
            r"C:\Program Files\WorkBuddy-AI\WorkBuddy.exe",
            r"C:\Temp\WorkBuddy.exe",
        ] {
            assert!(!matches_image("workbuddy", image, local, programs));
        }
        for image in [
            format!(r"{local}\AnthropicClaude\claude.exe"),
            format!(r"{local}\AnthropicClaude\app-2.0\claude.exe"),
            format!(r"{programs}\WindowsApps\Claude_2.0_x64\claude.exe"),
            format!(r"{programs}\WindowsApps\Claude_2.0_x64\app\claude.exe"),
            format!(r"{programs}\WindowsApps\AnthropicPBC.Claude_2.0_x64\claude.exe"),
        ] {
            assert!(matches_image("claude-desktop", &image, local, programs));
        }
        assert!(!matches_image(
            "claude-desktop",
            r"C:\Users\synthetic\.local\bin\claude.exe",
            local,
            programs
        ));
        for args in [
            vec![
                "WorkBuddy.exe",
                "--disable-warning=ExperimentalWarning",
                r"C:\resources\app.asar\main\daemon-app-server-entry.js",
                "--stdio",
            ],
            vec![
                "WorkBuddy.exe",
                r"C:\resources\cli\bin\codebuddy",
                "--prewarm",
            ],
        ] {
            assert!(runs_script(
                &args.into_iter().map(str::to_owned).collect::<Vec<_>>()
            ));
        }
        for args in [
            vec!["WorkBuddy.exe", "--type=renderer", "/prefetch:1"],
            vec!["WorkBuddy.exe", "workbuddy://open"],
        ] {
            assert!(!runs_script(
                &args.into_iter().map(str::to_owned).collect::<Vec<_>>()
            ));
        }
    }

    #[test]
    fn workbuddy_versioned_install_images_match_only_the_running_app() {
        for invalid in ["", ".", "..", r"5.1\nested"] {
            assert!(!matches_image(
                "workbuddy-ai",
                &format!(r"C:\Program Files\WorkBuddyAI\versions\{invalid}\WorkBuddyAI-app.exe"),
                "",
                r"C:\Program Files",
            ));
        }
        let local = r"C:\Users\synthetic\AppData\Local";
        let programs = r"C:\Program Files";
        for (app, image) in [
            (
                "workbuddy",
                format!(r"{local}\Programs\WorkBuddy\versions\5.13.1\WorkBuddy-app.exe"),
            ),
            (
                "workbuddy",
                format!(r"{local}\WorkBuddy\versions\5.13.1\WorkBuddy-app.exe"),
            ),
            (
                "workbuddy",
                format!(r"{programs}\WorkBuddy\versions\5.13.1\WorkBuddy-app.exe"),
            ),
            (
                "workbuddy-ai",
                format!(r"{programs}\WorkBuddyAI\versions\5.12.3\WorkBuddyAI-app.exe"),
            ),
            (
                "workbuddy-ai",
                format!(r"{programs}\WorkBuddy AI\versions\5.12.3\WorkBuddyAI-app.exe"),
            ),
        ] {
            assert!(
                matches_image(app, &image, local, programs),
                "{app} must accept {image}"
            );
        }
        for (app, image) in [
            (
                "workbuddy",
                format!(r"{local}\Programs\WorkBuddy\versions\5.13.1\WorkBuddy.exe"),
            ),
            (
                "workbuddy",
                format!(r"{local}\Programs\WorkBuddy\WorkBuddy-app.exe"),
            ),
            (
                "workbuddy",
                format!(r"{programs}\WorkBuddyAI\versions\5.12.3\WorkBuddyAI-app.exe"),
            ),
            (
                "workbuddy",
                format!(r"{programs}\WorkBuddy\versions\\WorkBuddy-app.exe"),
            ),
            (
                "workbuddy",
                format!(r"{local}\Programs\WorkBuddy\versions\5.13.1\WorkBuddyUpdateService.exe"),
            ),
        ] {
            assert!(
                !matches_image(app, &image, local, programs),
                "{app} must reject {image}"
            );
        }

        // Custom install roots are discovered from the registry. The versioned app
        // runs under the registered executable's directory, so it must match too.
        let registered = vec![r"D:\Program Files\WorkBuddyAI\WorkBuddyAI.exe".to_owned()];
        assert!(matches_image_with_registered(
            "workbuddy-ai",
            r"D:\Program Files\WorkBuddyAI\versions\5.12.3\WorkBuddyAI-app.exe",
            local,
            programs,
            "",
            &registered,
        ));
        assert!(!matches_image_with_registered(
            "workbuddy",
            r"D:\Program Files\WorkBuddyAI\versions\5.12.3\WorkBuddyAI-app.exe",
            local,
            programs,
            "",
            &registered,
        ));
        assert!(!matches_image_with_registered(
            "workbuddy-ai",
            r"D:\Program Files\WorkBuddyAI\versions\5.12.3\WorkBuddy.exe",
            local,
            programs,
            "",
            &registered,
        ));
    }

    #[test]
    fn workbuddy_attach_waits_for_the_app_with_resources() {
        for (app, folder) in [("workbuddy", "WorkBuddy"), ("workbuddy-ai", "WorkBuddyAI")] {
            let launcher = process();
            let live = [Process {
                image: format!(r"D:\{folder}\versions\5.1\{folder}-app.exe"),
                ..process()
            }];
            assert!(ready_attach_target(app, &[launcher], |_| false).is_none());
            assert_eq!(
                ready_attach_target(app, &live, |_| true),
                Some((10, live[0].image.as_str()))
            );
            assert_eq!(freshness(&live, Some(5000)), State::RestartRequired);
            assert_eq!(freshness(&live, Some(0)), State::Current);
        }
        assert!(ready_attach_target("qoder", &[process()], |_| false).is_some());
    }

    const CODEX_STORE_IMAGE: &str = r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1002.7124.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe";
    const CODEX_CLASSIC_IMAGE: &str = r"C:\Program Files\Codex\Codex.exe";

    #[test]
    fn windows_codex_desktop_selects_store_and_classic_without_matching_cli() {
        let local = r"C:\Users\synthetic\AppData\Local";
        let programs = r"C:\Program Files";
        for (name, image) in [
            ("ChatGPT.exe", CODEX_STORE_IMAGE),
            (
                "Codex.exe",
                r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1002.7124.0_x64__2p2nqsd0c76g0\app\Codex.exe",
            ),
            ("CODEX.EXE", CODEX_CLASSIC_IMAGE),
            (
                "Codex.exe",
                r"C:\Users\synthetic\AppData\Local\Programs\Codex\Codex.exe",
            ),
        ] {
            assert!(matches_process_name("codex", name));
            assert!(matches_image("codex", image, local, programs));
            let running = vec![Process {
                image: image.into(),
                args: vec![name.into()],
                ..process()
            }];
            let runtime = Fake::new(vec![running.clone(), running, vec![]], Closed::Exited);
            assert_eq!(restart_manual_with(&runtime), Ok(()));
            assert_eq!(
                *runtime.events.borrow(),
                ["close", "wait_closed", "launch", "wait_back"]
            );
        }
        for image in [
            r"C:\Users\synthetic\AppData\Local\Programs\OpenAI\Codex\bin\codex.exe",
            r"C:\Program Files\Codex\resources\codex.exe",
            r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1002.7124.0_x64__2p2nqsd0c76g0\app\resources\codex.exe",
            r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1002.7124.0_x64__wrong-publisher\app\Codex.exe",
            r"C:\Program Files\WindowsApps\OpenAI.ChatGPT_1.0.0.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe",
            r"C:\Downloads\Codex.exe",
        ] {
            assert!(!matches_image("codex", image, local, programs));
        }
        assert!(
            installed_images("codex", local, programs).contains(&CODEX_CLASSIC_IMAGE.to_owned())
        );
    }

    #[test]
    fn stopped_codex_can_open_a_verified_classic_install() {
        let images = installed_images("codex", "", r"C:\Program Files (x86)");
        assert_eq!(images, [r"C:\Program Files (x86)\Codex\Codex.exe"]);
        assert!(matches_image(
            "codex",
            &images[0],
            "",
            r"C:\Program Files (x86)"
        ));
        let runtime = Fake::new(vec![vec![]], Closed::Exited);
        assert_eq!(restart_manual_with(&runtime), Ok(()));
        assert_eq!(*runtime.events.borrow(), ["open_installed"]);
    }

    #[test]
    fn windows_codex_relaunch_uses_package_activation_only_for_the_store_desktop() {
        let programs = r"C:\Program Files";
        let mut store = Process {
            image: CODEX_STORE_IMAGE.into(),
            ..process()
        };
        assert_eq!(launch_aumid("codex", &store, programs), Some(CODEX_AUMID));
        let observed = "OpenAI.Codex_2p2nqsd0c76g0!Secondary";
        store.aumid = Some(observed.into());
        assert_eq!(launch_aumid("codex", &store, programs), Some(observed));
        store.aumid = Some("Other.Package!App".into());
        assert_eq!(launch_aumid("codex", &store, programs), Some(CODEX_AUMID));
        store.image = CODEX_CLASSIC_IMAGE.into();
        assert_eq!(launch_aumid("codex", &store, programs), None);
        assert_eq!(
            launch_aumid("workbuddy", &store, programs),
            Some("Other.Package!App")
        );
    }

    #[test]
    fn codex_recovery_is_internal_and_never_launches_a_closed_app() {
        let runtime = Fake::new(vec![vec![]], Closed::Remains);
        assert_eq!(recover_with(&runtime, || true), Ok(()));
        assert!(runtime.events.borrow().is_empty());
        let runtime = Fake::new(vec![], Closed::Remains);
        assert_eq!(
            recover_with(&runtime, || false),
            Err(super::super::super::CONFLICT.into())
        );
        let codex = Process {
            image: CODEX_STORE_IMAGE.into(),
            ..process()
        };
        let old = vec![codex];
        let runtime = Fake::new(vec![old.clone(), old.clone(), old, vec![]], Closed::Remains);
        assert_eq!(recover_with(&runtime, || true), Ok(()));
        assert_eq!(
            *runtime.events.borrow(),
            [
                "close",
                "wait_closed",
                "end",
                "wait_gone",
                "launch",
                "wait_back"
            ]
        );
        assert!(matches_image(
            "codex",
            CODEX_STORE_IMAGE,
            "",
            r"C:\Program Files"
        ));
        for image in [
            r"C:\Program Files\ChatGPT\ChatGPT.exe",
            r"C:\Program Files\WindowsApps\OpenAI.ChatGPT_1.0_x64\app\ChatGPT.exe",
        ] {
            assert!(!matches_image("codex", image, "", r"C:\Program Files"));
        }
    }

    #[test]
    fn windows_tree_cleanup_attempts_every_retained_child_after_an_error() {
        let mut attempted = Vec::new();
        assert_eq!(
            complete_tree(&[10, 11, 12], |pid| {
                attempted.push(*pid);
                if *pid == 11 {
                    Err(RUNNING.into())
                } else {
                    Ok(())
                }
            }),
            Err(RUNNING.into())
        );
        assert_eq!(attempted, [10, 11, 12]);
    }

    #[test]
    fn windows_normal_close_and_confirmed_tray_tree_exit_reopen_once() {
        let old = vec![process()];
        let runtime = Fake::new(vec![old.clone(), old.clone(), vec![]], Closed::Exited);
        assert_eq!(restart_with(&runtime, Some(2000), || true), Ok(()));
        assert_eq!(
            *runtime.events.borrow(),
            ["close", "wait_closed", "launch", "wait_back"]
        );
        let runtime = Fake::new(vec![old.clone(), old.clone(), old, vec![]], Closed::Remains);
        assert_eq!(restart_with(&runtime, Some(2000), || true), Ok(()));
        assert_eq!(
            *runtime.events.borrow(),
            [
                "close",
                "wait_closed",
                "end",
                "wait_gone",
                "launch",
                "wait_back"
            ]
        );
    }
    #[test]
    fn windows_refuses_replacement_and_configuration_conflicts_before_force_end() {
        let old = vec![process()];
        let replacement = vec![Process {
            created: process().created + 1,
            ..process()
        }];
        let runtime = Fake::new(vec![old.clone(), replacement.clone()], Closed::Remains);
        assert_eq!(
            restart_with(&runtime, Some(2000), || true),
            Err(CHANGED.into())
        );
        assert!(runtime.events.borrow().is_empty());
        let runtime = Fake::new(vec![old.clone(), old.clone(), replacement], Closed::Remains);
        assert_eq!(
            restart_with(&runtime, Some(2000), || true),
            Err(CHANGED.into())
        );
        assert_eq!(*runtime.events.borrow(), ["close", "wait_closed"]);
        let runtime = Fake::new(vec![old.clone(), old], Closed::Remains);
        let checks = RefCell::new(VecDeque::from([true, true, false]));
        assert_eq!(
            restart_with(&runtime, Some(2000), || checks
                .borrow_mut()
                .pop_front()
                .unwrap()),
            Err(super::super::super::CONFLICT.into())
        );
        assert_eq!(*runtime.events.borrow(), ["close", "wait_closed"]);
    }
    #[test]
    fn windows_refusal_timeout_and_new_instance_never_reopen() {
        let old = vec![process()];
        for fail in ["close", "wait_closed", "end", "wait_gone"] {
            let mut runtime =
                Fake::new(vec![old.clone(), old.clone(), old.clone()], Closed::Remains);
            runtime.fail = Some(fail);
            assert_eq!(
                restart_with(&runtime, Some(2000), || true),
                Err(if fail == "close" {
                    QUIT_FAILED
                } else {
                    RUNNING
                }
                .into())
            );
            assert!(!runtime.events.borrow().contains(&"launch"));
        }
        let runtime = Fake::new(vec![old.clone(), old.clone(), old], Closed::Exited);
        assert_eq!(
            restart_with(&runtime, Some(2000), || true),
            Err(CHANGED.into())
        );
        assert!(!runtime.events.borrow().contains(&"launch"));
        let ambiguous = vec![
            process(),
            Process {
                pid: 20,
                ..process()
            },
        ];
        let runtime = Fake::new(vec![ambiguous], Closed::Remains);
        assert_eq!(
            restart_with(&runtime, Some(2000), || true),
            Err(CHANGED.into())
        );
        assert!(runtime.events.borrow().is_empty());
    }

    #[test]
    fn windows_codex_remains_that_exits_before_force_end_still_relaunches() {
        let old = vec![Process {
            image: CODEX_STORE_IMAGE.into(),
            args: vec!["ChatGPT.exe".into()],
            ..process()
        }];
        let runtime = Fake::new(vec![old.clone(), old, vec![], vec![]], Closed::Remains);
        assert_eq!(restart_manual_with(&runtime), Ok(()));
        assert_eq!(
            *runtime.events.borrow(),
            ["close", "wait_closed", "launch", "wait_back"]
        );
    }

    #[test]
    fn windows_codex_remains_with_only_original_child_waits_and_relaunches() {
        let main = Process {
            pid: 10,
            image: CODEX_STORE_IMAGE.into(),
            args: vec!["ChatGPT.exe".into()],
            ..process()
        };
        let child = Process {
            pid: 11,
            parent: 10,
            image: CODEX_STORE_IMAGE.into(),
            args: vec!["ChatGPT.exe".into(), "--type=renderer".into()],
            created: main.created + 1,
            aumid: None,
        };
        let processes = vec![main, child.clone()];
        let runtime = Fake::new(
            vec![processes.clone(), processes, vec![child], vec![]],
            Closed::Remains,
        );
        assert_eq!(restart_manual_with(&runtime), Ok(()));
        assert_eq!(
            *runtime.events.borrow(),
            ["close", "wait_closed", "wait_gone", "launch", "wait_back"]
        );
    }

    #[test]
    fn windows_codex_remains_with_new_shutdown_child_under_main_ends_tree_and_relaunches() {
        let main = Process {
            pid: 10,
            image: CODEX_STORE_IMAGE.into(),
            args: vec!["ChatGPT.exe".into()],
            ..process()
        };
        let shutdown_child = Process {
            pid: 12,
            parent: 10,
            image: CODEX_STORE_IMAGE.into(),
            args: vec!["ChatGPT.exe".into(), "--type=utility".into()],
            created: main.created + 5,
            aumid: None,
        };
        let initial = vec![main.clone()];
        let remaining = vec![main, shutdown_child];
        let runtime = Fake::new(
            vec![initial.clone(), initial, remaining, vec![]],
            Closed::Remains,
        );
        assert_eq!(restart_manual_with(&runtime), Ok(()));
        assert_eq!(
            *runtime.events.borrow(),
            [
                "close",
                "wait_closed",
                "end",
                "wait_gone",
                "launch",
                "wait_back"
            ]
        );
    }

    #[test]
    fn windows_wait_closed_allows_same_image_descendant_and_rejects_foreign_or_root_process() {
        let main = Process {
            pid: 10,
            parent: 4,
            image: CODEX_STORE_IMAGE.into(),
            args: vec!["ChatGPT.exe".into()],
            created: 116_444_736_005_000_000,
            aumid: None,
        };
        let original_child = Process {
            pid: 11,
            parent: 10,
            created: main.created + 1,
            ..main.clone()
        };
        let new_descendant = Process {
            pid: 12,
            parent: 11,
            created: main.created + 10,
            ..main.clone()
        };
        let older_process = Process {
            pid: 13,
            parent: 10,
            created: main.created - 1,
            ..main.clone()
        };
        let independent_root = Process {
            pid: 14,
            parent: 4,
            created: main.created + 10,
            ..main.clone()
        };
        let foreign_image = Process {
            pid: 15,
            parent: 10,
            image: CODEX_CLASSIC_IMAGE.into(),
            created: main.created + 10,
            ..main.clone()
        };
        let processes = vec![main.clone(), original_child.clone()];

        assert!(!has_unexpected_live_process(
            &[main.clone(), original_child.clone()],
            &processes,
            &main,
        ));
        assert!(!has_unexpected_live_process(
            &[main.clone(), original_child.clone(), new_descendant.clone()],
            &processes,
            &main,
        ));
        assert!(has_unexpected_live_process(
            &[main.clone(), older_process],
            &processes,
            &main,
        ));
        assert!(has_unexpected_live_process(
            &[main.clone(), independent_root],
            &processes,
            &main,
        ));
        assert!(has_unexpected_live_process(
            &[main.clone(), foreign_image],
            &processes,
            &main,
        ));
        assert!(has_unexpected_live_process(
            &[original_child, new_descendant],
            &processes,
            &main,
        ));
    }

    #[test]
    fn windows_manual_restart_launches_when_wait_closed_changed_and_app_already_exited() {
        let old = vec![Process {
            image: CODEX_STORE_IMAGE.into(),
            args: vec!["ChatGPT.exe".into()],
            ..process()
        }];
        let mut runtime = Fake::new(vec![old.clone(), old, vec![], vec![]], Closed::Exited);
        runtime.wait_changed = true;
        assert_eq!(restart_manual_with(&runtime), Ok(()));
        assert_eq!(
            *runtime.events.borrow(),
            ["close", "wait_closed", "launch", "wait_back"]
        );
    }

    #[test]
    fn windows_codex_launch_aumid_accepts_hyphen_and_underscore_app_ids() {
        let programs = r"C:\Program Files";
        let mut store = Process {
            image: CODEX_STORE_IMAGE.into(),
            ..process()
        };
        let valid_id = "OpenAI.Codex_2p2nqsd0c76g0!Codex_App-1";
        store.aumid = Some(valid_id.into());
        assert_eq!(launch_aumid("codex", &store, programs), Some(valid_id));

        store.aumid = Some("OpenAI.Codex_2p2nqsd0c76g0!Bad/Entry".into());
        assert_eq!(launch_aumid("codex", &store, programs), Some(CODEX_AUMID));
    }

    #[test]
    fn workbuddy_ai_and_custom_registered_installs_preserve_identity_when_stopped() {
        let local = r"C:\Users\synthetic\AppData\Local";
        let programs = r"C:\Program Files";
        let programs_x86 = r"C:\Program Files (x86)";

        for image in [
            format!(r"{local}\WorkBuddyAI\WorkBuddyAI.exe"),
            format!(r"{local}\Programs\WorkBuddyAI\WorkBuddyAI.exe"),
            format!(r"{programs}\WorkBuddyAI\WorkBuddyAI.exe"),
            format!(r"{programs_x86}\WorkBuddyAI\WorkBuddyAI.exe"),
            format!(r"{programs}\WorkBuddy AI\WorkBuddyAI.exe"),
            format!(r"{programs}\WorkBuddy-AI\WorkBuddy.exe"),
        ] {
            assert!(
                matches_image_with_registered(
                    "workbuddy-ai",
                    &image,
                    local,
                    programs,
                    programs_x86,
                    &[],
                ),
                "workbuddy-ai must accept {image}"
            );
            assert!(
                !matches_image_with_registered(
                    "workbuddy",
                    &image,
                    local,
                    programs,
                    programs_x86,
                    &[],
                ),
                "workbuddy CN must reject {image}"
            );
        }

        assert!(
            !matches_image_with_registered(
                "workbuddy-ai",
                r"C:\Program Files\WorkBuddy\WorkBuddy.exe",
                local,
                programs,
                programs_x86,
                &[],
            ),
            "workbuddy-ai must reject CN install"
        );

        let custom_wb_ai = r"D:\Apps\WorkBuddyAI\WorkBuddyAI.exe".to_owned();
        let registered = vec![custom_wb_ai.clone()];
        assert!(matches_image_with_registered(
            "workbuddy-ai",
            &custom_wb_ai,
            local,
            programs,
            programs_x86,
            &registered,
        ));
        assert!(!matches_image_with_registered(
            "workbuddy",
            &custom_wb_ai,
            local,
            programs,
            programs_x86,
            &[],
        ));

        for (app, custom_path) in [
            ("workbuddy", r"D:\Custom\WorkBuddy\WorkBuddy.exe"),
            ("workbuddy-ai", r"D:\Apps\WorkBuddyAI\WorkBuddyAI.exe"),
            ("qoder", r"D:\Custom\QoderCN\QoderCN.exe"),
            ("kimi", r"D:\Custom\KimiCode\KimiCode.exe"),
            ("zcode", r"D:\Custom\Z-Code\Z-Code.exe"),
            ("trae", r"D:\Custom\Trae CN\Trae CN.exe"),
            ("trae-intl", r"D:\Custom\Trae\Trae.exe"),
            (
                "doubaowork",
                r"D:\Custom\DoubaoWork\Application\DoubaoWork.exe",
            ),
            (
                "deepseek-harness",
                r"D:\Custom\DeepSeek Harness\DeepSeek Harness.exe",
            ),
            ("t3code", r"D:\Custom\T3 Code\T3 Code.exe"),
            ("claude-desktop", r"D:\Custom\Claude\Claude.exe"),
            ("codex", r"D:\Custom\Codex\Codex.exe"),
        ] {
            let fallback = installed_images(app, local, programs)
                .into_iter()
                .next()
                .unwrap();
            let reg = vec![custom_path.to_owned()];
            let selected =
                select_installed_image(app, local, programs, programs_x86, &reg, &[], |path| {
                    path == custom_path || path == fallback
                });
            assert_eq!(
                selected.as_deref(),
                Some(custom_path),
                "{app} prefers verified registered install"
            );

            let selected_fallback =
                select_installed_image(app, local, programs, programs_x86, &reg, &[], |path| {
                    path == fallback
                });
            assert_eq!(
                selected_fallback.as_deref(),
                Some(fallback.as_str()),
                "{app} falls back to standard location when registered path absent"
            );

            assert_eq!(
                select_installed_image(app, local, programs, programs_x86, &reg, &[], |_| false),
                None,
                "{app} returns None when no candidate exists"
            );
        }

        // Unregistered arbitrary path in extra_candidates must be rejected.
        assert_eq!(
            select_installed_image(
                "workbuddy-ai",
                local,
                programs,
                programs_x86,
                &[],
                &[r"C:\Downloads\WorkBuddyAI.exe".into()],
                |_| true,
            ),
            Some(installed_images("workbuddy-ai", local, programs)[0].clone())
        );
        assert_eq!(
            select_installed_image(
                "workbuddy-ai",
                "",
                "",
                "",
                &[],
                &[r"C:\Downloads\WorkBuddyAI.exe".into()],
                |_| true,
            ),
            None
        );
    }

    #[test]
    fn windows_main_process_failure_summary_classifies_reasons_without_paths() {
        assert_eq!(main_process_failure_summary(&[]), ("empty", 0, 0));

        let zero_created = vec![Process {
            created: 0,
            ..process()
        }];
        assert_eq!(
            main_process_failure_summary(&zero_created),
            ("zero_created", 1, 0)
        );

        let two_roots = vec![
            process(),
            Process {
                pid: 20,
                ..process()
            },
        ];
        assert_eq!(
            main_process_failure_summary(&two_roots),
            ("roots_count", 2, 2)
        );

        let child_other_image = vec![
            process(),
            Process {
                pid: 20,
                parent: 10,
                image: r"C:\Program Files\Other\Other.exe".into(),
                ..process()
            },
        ];
        assert_eq!(
            main_process_failure_summary(&child_other_image),
            ("image_mismatch", 2, 1)
        );
    }

    #[test]
    fn doubaowork_windows_identity_covers_application_flat_and_registered_installs_and_rejects_consumer_app(
    ) {
        let local = r"C:\Users\synthetic\AppData\Local";
        let programs = r"C:\Program Files";
        let programs_x86 = r"C:\Program Files (x86)";
        assert!(supported("doubaowork"));
        assert_eq!(
            super::super::launch_arguments("doubaowork"),
            &[
                "--remote-debugging-port=0",
                "--remote-debugging-address=127.0.0.1",
            ]
        );
        for image in [
            format!(r"{local}\DoubaoWork\Application\DoubaoWork.exe"),
            format!(r"{local}\DoubaoWork\DoubaoWork.exe"),
            format!(r"{local}\Programs\DoubaoWork\Application\DoubaoWork.exe"),
            format!(r"{local}\Programs\DoubaoWork\DoubaoWork.exe"),
            format!(r"{programs}\DoubaoWork\Application\DoubaoWork.exe"),
            format!(r"{programs}\DoubaoWork\DoubaoWork.exe"),
            format!(r"{programs_x86}\DoubaoWork\Application\DoubaoWork.exe"),
            format!(r"{programs_x86}\DoubaoWork\DoubaoWork.exe"),
        ] {
            assert!(
                matches_image_with_registered(
                    "doubaowork",
                    &image,
                    local,
                    programs,
                    programs_x86,
                    &[],
                ),
                "doubaowork must accept {image}"
            );
        }
        for rejected in [
            format!(r"{local}\Doubao\Application\Doubao.exe"),
            format!(r"{local}\DoubaoWork\Application\DoubaoWork Browser.exe"),
            r"C:\Downloads\DoubaoWork.exe".to_owned(),
            r"C:\Program Files\Other\DoubaoWork.exe".to_owned(),
        ] {
            assert!(
                !matches_image_with_registered(
                    "doubaowork",
                    &rejected,
                    local,
                    programs,
                    programs_x86,
                    &[],
                ),
                "doubaowork must reject {rejected}"
            );
        }
        let custom = r"D:\Install\DoubaoWork\Application\DoubaoWork.exe".to_owned();
        assert!(matches_image_with_registered(
            "doubaowork",
            &custom,
            local,
            programs,
            programs_x86,
            std::slice::from_ref(&custom),
        ));
    }

    #[test]
    fn confirmed_doubaowork_windows_restart_cold_launches_and_restarts_running_or_tray_instance() {
        let local = r"C:\Users\synthetic\AppData\Local";
        let programs = r"C:\Program Files";
        let image = format!(r"{local}\DoubaoWork\Application\DoubaoWork.exe");
        assert!(matches_process_name("doubaowork", "DOUBAOWORK.EXE"));
        assert!(matches_image("doubaowork", &image, local, programs));

        // 1. Cold launch when stopped
        let cold = Fake::for_app("doubaowork", vec![vec![]], Closed::Exited);
        assert_eq!(restart_manual_with(&cold), Ok(()));
        assert_eq!(*cold.events.borrow(), ["open_installed"]);

        let main = Process {
            pid: 20,
            parent: 4,
            image: image.clone(),
            args: vec![image.clone()],
            created: 116_444_736_005_000_000,
            aumid: None,
        };
        let renderer = Process {
            pid: 21,
            parent: 20,
            image: image.clone(),
            args: vec![image.clone(), "--type=renderer".into()],
            created: main.created + 10,
            aumid: None,
        };
        let running = vec![main.clone(), renderer];

        // 2. Running instance exits cleanly on WM_CLOSE and relaunches
        let graceful = Fake::for_app(
            "doubaowork",
            vec![running.clone(), running.clone(), vec![]],
            Closed::Exited,
        );
        assert_eq!(restart_manual_with(&graceful), Ok(()));
        assert_eq!(
            *graceful.events.borrow(),
            ["close", "wait_closed", "launch", "wait_back"]
        );

        // 3. Tray-resident instance stays running after WM_CLOSE -> end_tree + wait_gone + relaunch
        let tray = Fake::for_app(
            "doubaowork",
            vec![running.clone(), running.clone(), running.clone(), vec![]],
            Closed::Remains,
        );
        assert_eq!(restart_manual_with(&tray), Ok(()));
        assert_eq!(
            *tray.events.borrow(),
            [
                "close",
                "wait_closed",
                "end",
                "wait_gone",
                "launch",
                "wait_back",
            ]
        );

        // 4. Concurrent relaunch during close without audit arguments must not be treated as success
        let non_audit_relaunch = vec![Process {
            pid: 99,
            parent: 4,
            image: image.clone(),
            args: vec![image.clone()],
            created: main.created + 1000,
            aumid: None,
        }];
        let rejected = Fake::for_app(
            "doubaowork",
            vec![running.clone(), running.clone(), non_audit_relaunch],
            Closed::Exited,
        );
        assert_eq!(restart_manual_with(&rejected), Err(CHANGED.into()));
        assert_eq!(*rejected.events.borrow(), ["close", "wait_closed"]);

        // 5. Concurrent relaunch carrying the required audit flags is accepted
        let audit_relaunch = vec![Process {
            pid: 100,
            parent: 4,
            image: image.clone(),
            args: vec![
                image,
                "--remote-debugging-port=0".into(),
                "--remote-debugging-address=127.0.0.1".into(),
            ],
            created: main.created + 1000,
            aumid: None,
        }];
        let accepted = Fake::for_app(
            "doubaowork",
            vec![running.clone(), running, audit_relaunch],
            Closed::Exited,
        );
        assert_eq!(restart_manual_with(&accepted), Ok(()));
        assert_eq!(*accepted.events.borrow(), ["close", "wait_closed"]);
    }

    #[test]
    fn windows_verbatim_drive_paths_normalize_and_attach_target_resolves_single_root() {
        let registered = vec![r"D:\install\WorkBuddy\WorkBuddy.exe".to_owned()];
        assert!(matches_registered_image(
            r"\\?\D:\install\WorkBuddy\WorkBuddy.exe",
            &registered
        ));
        assert_eq!(
            normalize(r"\\?\C:\Program Files\WorkBuddy AI\WorkBuddyAI.exe"),
            r"c:\program files\workbuddy ai\workbuddyai.exe"
        );
        // Non-drive device paths must remain untouched and never match regular drives.
        assert_eq!(
            normalize(r"\\?\Volume{0000}\WorkBuddy.exe"),
            r"\\?\volume{0000}\workbuddy.exe"
        );

        let image = r"D:\install\WorkBuddy\WorkBuddy.exe".to_owned();
        let main = Process {
            pid: 4100,
            parent: 4,
            image: image.clone(),
            args: vec![
                image.clone(),
                "--remote-debugging-port=0".into(),
                "--remote-debugging-address=127.0.0.1".into(),
            ],
            created: 116_444_736_005_000_000,
            aumid: None,
        };
        let renderer = Process {
            pid: 4101,
            parent: 4100,
            image: image.clone(),
            args: vec![image.clone(), "--type=renderer".into()],
            created: main.created + 10,
            aumid: None,
        };
        assert_eq!(
            attach_target(&[main.clone(), renderer.clone()]),
            Some((4100, image.as_str()))
        );
        let second_root = Process {
            pid: 4200,
            parent: 4,
            ..main.clone()
        };
        assert_eq!(attach_target(&[main, second_root]), None);
        assert_eq!(attach_target(&[]), None);
    }
}
