//! Presence-only Windows discovery; registry values are data, never commands.
use std::path::{Path, PathBuf};

#[cfg(test)]
#[path = "windows/tests.rs"]
mod tests;

#[derive(Default)]
pub struct Registration {
    pub name: String,
    pub location: String,
    pub icon: String,
    pub uninstall: String,
    pub version: String,
}

#[derive(Default)]
pub struct Snapshot {
    pub roots: Vec<PathBuf>,
    pub local: Option<PathBuf>,
    pub registrations: Vec<Registration>,
    pub workbuddy_ai_locations: Vec<PathBuf>,
    pub packages: Vec<String>,
}

const WORKBUDDY_AI_EXE: &str = "WorkBuddyAI.exe";

// Electron-builder's one-click installer can use the package name as its directory.
pub const T3CODE_WINDOWS_LAYOUTS: &[(&str, &str)] = &[
    ("T3 Code", "T3 Code.exe"),
    ("T3 Code (Alpha)", "T3 Code (Alpha).exe"),
    ("T3 Code (Beta)", "T3 Code (Beta).exe"),
    ("T3 Code (Nightly)", "T3 Code (Nightly).exe"),
    ("t3code", "T3 Code.exe"),
    ("t3code", "T3 Code (Alpha).exe"),
    ("t3code", "T3 Code (Beta).exe"),
    ("t3code", "T3 Code (Nightly).exe"),
];

impl Snapshot {
    fn collect_doubaowork_app_path(&mut self, read: impl FnOnce(&str, &str) -> Option<String>) {
        let Some(raw) = read(
            r"Software\Microsoft\Windows\CurrentVersion\App Paths\DoubaoWork.exe",
            "",
        ) else {
            return;
        };
        let path = Path::new(raw.trim().trim_matches('"'));
        if path.is_absolute()
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case("DoubaoWork.exe"))
        {
            self.registrations.push(Registration {
                name: "DoubaoWork".into(),
                icon: raw,
                ..Registration::default()
            });
        }
    }

    fn collect_workbuddy_ai_location(&mut self, read: impl FnOnce(&str, &str) -> Option<String>) {
        // The international NSIS installer stores its chosen directory outside Uninstall.
        if let Some(location) = read(
            r"Software\C02C88CB-5DAE-4330-AEC1-572CFD048A59",
            "InstallLocation",
        ) {
            let directory = PathBuf::from(location.trim().trim_matches('"'));
            if directory.is_absolute() {
                self.workbuddy_ai_locations.push(directory);
            }
        }
    }

    fn collect_nsis_registrations(&mut self, mut read: impl FnMut(&str, &str) -> Option<String>) {
        // Electron-builder / NSIS installers also record their chosen directory outside Uninstall.
        for (subkey, name) in [
            (
                r"Software\1bf39983-50d0-5fe0-9ef4-cece76f67c5e",
                "DeepSeek Harness",
            ),
            (r"Software\f160a86b-5726-553b-9fff-d78743c4373f", "Qoder CN"),
            (
                r"Software\821b18a9-7c63-5bb4-9e20-51ba63d5ecc3",
                "Qwen Code Desktop",
            ),
        ] {
            if let Some(location) = read(subkey, "InstallLocation") {
                let trimmed = location.trim().trim_matches('"');
                if !trimmed.is_empty() && Path::new(trimmed).is_absolute() {
                    self.registrations.push(Registration {
                        name: name.into(),
                        location: trimmed.to_owned(),
                        ..Registration::default()
                    });
                }
            }
        }
    }
}

pub struct Installation {
    pub version: Option<String>,
}

fn layouts(app: &str) -> &'static [(&'static str, &'static str)] {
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
            // The international NSIS installer uses WorkBuddyAI.exe; keep
            // the older shared executable name under edition-specific evidence.
            ("WorkBuddyAI", WORKBUDDY_AI_EXE),
            ("WorkBuddy AI", WORKBUDDY_AI_EXE),
            ("WorkBuddy-AI", WORKBUDDY_AI_EXE),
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
        "doubaowork" => &[("DoubaoWork", "DoubaoWork.exe")],
        "trae" => &[("Trae CN", "Trae CN.exe")],
        "trae-intl" => &[("Trae", "Trae.exe")],
        "kimi" => &[
            ("Kimi Code", "Kimi Code.exe"),
            ("KimiCode", "KimiCode.exe"),
            ("Kimi-Code", "Kimi Code.exe"),
            ("Kimi-Code", "KimiCode.exe"),
            ("Kimi Code", "KimiCode.exe"),
            ("KimiCode", "Kimi Code.exe"),
        ],
        "qwen" => &[
            ("Qwen Code Desktop", "qwen-code-desktop.exe"),
            ("Qwen Code Desktop", "Qwen Code Desktop.exe"),
            ("Qwen Code", "qwen-code-desktop.exe"),
            ("Qwen Code", "Qwen Code Desktop.exe"),
        ],
        "zcode" => &[
            ("ZCode", "ZCode.exe"),
            ("Z-Code", "ZCode.exe"),
            ("Z-Code", "Z-Code.exe"),
            ("ZCode", "Z-Code.exe"),
        ],
        "deepseek-harness" => &[("DeepSeek Harness", "DeepSeek Harness.exe")],
        "bosagent" => varyai_agent_spec::AgentId::BosAgent
            .spec()
            .desktop
            .map_or(&[], |desktop| desktop.windows_layouts),
        "t3code" => T3CODE_WINDOWS_LAYOUTS,
        _ => &[],
    }
}

pub fn supported(app: &str) -> bool {
    !layouts(app).is_empty()
}

fn matches_prefix_family(name: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|prefix| {
        name == *prefix
            || name
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with([' ', '-', '(', '_', '.']))
    })
}

fn registration_matches(app: &str, name: &str) -> bool {
    let mut normalized = name.trim().to_ascii_lowercase();
    loop {
        let stripped = [" (user)", " (system)", " (64-bit)", " (x64)", " (arm64)"]
            .iter()
            .fold(normalized.as_str(), |acc, suffix| {
                acc.strip_suffix(suffix).unwrap_or(acc).trim_end()
            });
        if stripped.len() == normalized.len() {
            break;
        }
        normalized = stripped.to_owned();
    }
    let name = normalized.as_str();
    match app {
        // The China installer has been observed with versioned and branded
        // DisplayName values while sharing `WorkBuddy.exe` with the
        // international edition. Accept the CN family only when the name does
        // not identify the AI/international edition.
        "workbuddy" => {
            let international = name.starts_with("workbuddy ai")
                || name.starts_with("workbuddy-ai")
                || name.starts_with("workbuddyai")
                || name.contains("international");
            let china = name == "workbuddy"
                || name.starts_with("workbuddy ")
                || name.starts_with("workbuddy(")
                || name.starts_with("workbuddy-");
            china && !international
        }
        "workbuddy-ai" => {
            name.starts_with("workbuddy ai")
                || name.starts_with("workbuddy-ai")
                || name.starts_with("workbuddyai")
                || name.contains("international")
        }
        "zcode" => matches_prefix_family(name, &["zcode", "z-code"]),
        "kimi" => matches_prefix_family(name, &["kimi code", "kimicode", "kimi-code"]),
        "qwen" => matches_prefix_family(
            name,
            &[
                "qwen code desktop",
                "qwen code",
                "qwen-code-desktop",
                "qwen-code",
            ],
        ),
        "qoder" => matches_prefix_family(name, &["qoder cn", "qodercn", "qoder-cn"]),
        "bosagent" => {
            let product = name
                .rsplit_once(' ')
                .filter(|(_, version)| is_versioned_product_suffix(version))
                .map_or(name, |(product, _)| product);
            layouts(app)
                .iter()
                .any(|(folder, _)| product.eq_ignore_ascii_case(folder))
        }
        "hermes" => {
            let product = name
                .rsplit_once(' ')
                .filter(|(_, v)| is_versioned_product_suffix(v))
                .map_or(name, |(p, _)| p);
            matches!(product, "hermes" | "hermes agent")
        }
        "t3code" => {
            // NSIS uses a display name of the form "<product name> <version>".
            let product = name
                .rsplit_once(' ')
                .filter(|(_, version)| is_versioned_product_suffix(version))
                .map_or(name, |(product, _)| product);
            layouts(app)
                .iter()
                .any(|(folder, _)| product.eq_ignore_ascii_case(folder))
        }
        "doubaowork" => matches_prefix_family(
            name.split([':', '：']).next().unwrap_or(name).trim_end(),
            &[
                "doubaowork",
                "doubao work",
                "doubao-work",
                "豆包工作",
                "豆包工作版",
            ],
        ),
        _ => layouts(app)
            .iter()
            .any(|(folder, _)| name.eq_ignore_ascii_case(folder)),
    }
}

fn is_versioned_product_suffix(version: &str) -> bool {
    let core = version.split(['-', '+']).next().unwrap_or_default();
    numeric_version(core).is_some()
        && version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'+'))
}

fn numeric_version(value: &str) -> Option<Vec<u32>> {
    let parts = value.split('.').collect::<Vec<_>>();
    if !(3..=4).contains(&parts.len())
        || parts
            .iter()
            .any(|part| part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    parts.into_iter().map(|part| part.parse().ok()).collect()
}

// Handles a quoted executable, an icon index (inside or outside quotes) and
// uninstaller arguments without passing any value through a shell.
fn registered_executable(value: &str) -> Option<PathBuf> {
    let value = value.trim();
    let inner = if let Some(quoted) = value.strip_prefix('"') {
        quoted.split_once('"')?.0
    } else {
        value
    };
    let end = inner.to_ascii_lowercase().rfind(".exe")? + 4;
    let rest = &inner[end..];
    if !(rest.is_empty() || rest.starts_with([',', ' ', '\t'])) {
        return None;
    }
    let executable = inner[..end].trim();
    (!executable.is_empty()).then(|| PathBuf::from(executable))
}

fn candidate_executable_paths(app: &str, directory: &Path, executable: &str) -> Vec<PathBuf> {
    let mut paths = vec![directory.join(executable)];
    if app == "doubaowork" {
        paths.push(directory.join("Application").join(executable));
    }
    paths
}

fn installed_file(path: &Path) -> bool {
    path.is_absolute() && path.is_file()
}

fn installed_regular_file(path: &Path) -> bool {
    path.is_absolute() && path.is_file() && !path.is_symlink()
}

fn registration_directories(record: &Registration) -> Vec<PathBuf> {
    let location = PathBuf::from(record.location.trim().trim_matches('"'));
    let icon = registered_executable(&record.icon);
    let uninstall = registered_executable(&record.uninstall);
    std::iter::once(location)
        .chain(
            icon.iter()
                .chain(uninstall.iter())
                .filter_map(|path| path.parent().map(Path::to_path_buf)),
        )
        .filter(|path| path.is_absolute())
        .collect()
}

fn registered_file(app: &str, record: &Registration) -> Option<PathBuf> {
    if !registration_matches(app, &record.name) {
        return None;
    }
    for directory in registration_directories(record) {
        for (_, executable) in layouts(app) {
            for path in candidate_executable_paths(app, &directory, executable) {
                if installed_file(&path) {
                    return Some(path);
                }
            }
        }
    }
    None
}

#[cfg(any(windows, test))]
pub fn bosagent_executable(snapshot: &Snapshot) -> Option<PathBuf> {
    let registered = registered_executables("bosagent", snapshot);
    let roots = snapshot.roots.iter().chain(snapshot.local.iter());
    for (folder, executable) in layouts("bosagent") {
        if let Some(path) = registered.iter().find(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case(executable))
        }) {
            return Some(path.clone());
        }
        if let Some(path) = roots
            .clone()
            .map(|root| root.join(folder).join(executable))
            .find(|path| installed_regular_file(path))
        {
            return Some(path);
        }
    }
    None
}

pub fn registered_executables(app: &str, snapshot: &Snapshot) -> Vec<PathBuf> {
    if !supported(app) {
        return Vec::new();
    }
    let mut executables = Vec::new();
    for (_, executable) in layouts(app) {
        if !executables
            .iter()
            .any(|seen: &&str| seen.eq_ignore_ascii_case(executable))
        {
            executables.push(*executable);
        }
    }
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut push_if_valid = |path: PathBuf| {
        if !installed_regular_file(&path) {
            return;
        }
        let key = path
            .to_string_lossy()
            .replace('/', "\\")
            .to_ascii_lowercase();
        if seen.insert(key) {
            found.push(path);
        }
    };
    for record in &snapshot.registrations {
        if !registration_matches(app, &record.name) {
            continue;
        }
        for directory in registration_directories(record) {
            for executable in &executables {
                for path in candidate_executable_paths(app, &directory, executable) {
                    push_if_valid(path);
                }
            }
        }
    }
    if app == "workbuddy-ai" {
        for directory in &snapshot.workbuddy_ai_locations {
            if directory.is_absolute() {
                push_if_valid(directory.join(WORKBUDDY_AI_EXE));
            }
        }
    }
    found
}

fn store_version(app: &str, package: &str) -> Option<Vec<u32>> {
    let parts = package.split('_').collect::<Vec<_>>();
    if parts.len() != 5
        || !parts[3].is_empty()
        || !matches!(parts[2], "x64" | "x86" | "arm64" | "neutral")
    {
        return None;
    }
    let identity = match app {
        "codex" => parts[0] == "OpenAI.Codex" && parts[4] == "2p2nqsd0c76g0",
        "hermes" => matches!(
            (parts[0], parts[4]),
            ("NousResearch.HermesBundled", "e60prshbsznhj")
                | ("NousResearch.Hermes", "e60prshbsznhj")
                | ("NousResearchInc.HermesAgent", "sznbd6dv1j3v4")
        ),
        "claude-desktop" => {
            matches!(parts[0], "Claude" | "AnthropicPBC.Claude") && !parts[4].is_empty()
        }
        _ => false,
    };
    identity
        .then(|| numeric_version(parts[1]))
        .flatten()
        .filter(|v| v.len() == 4)
}

pub fn detect(app: &str, snapshot: &Snapshot) -> Option<Installation> {
    if !supported(app) {
        return None;
    }
    if let Some(version) = snapshot
        .packages
        .iter()
        .filter_map(|p| store_version(app, p))
        .max()
    {
        return Some(Installation {
            version: Some(
                version
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join("."),
            ),
        });
    }
    for record in &snapshot.registrations {
        if registered_file(app, record).is_some() {
            return Some(Installation {
                version: numeric_version(&record.version).map(|_| record.version.clone()),
            });
        }
    }
    if app == "workbuddy-ai"
        && snapshot
            .workbuddy_ai_locations
            .iter()
            .any(|dir| installed_file(&dir.join(WORKBUDDY_AI_EXE)))
    {
        return Some(Installation { version: None });
    }
    for root in &snapshot.roots {
        for (folder, executable) in layouts(app) {
            if candidate_executable_paths(app, &root.join(folder), executable)
                .iter()
                .any(|path| installed_file(path))
            {
                return Some(Installation { version: None });
            }
        }
    }
    if matches!(
        app,
        "workbuddy"
            | "workbuddy-ai"
            | "zcode"
            | "kimi"
            | "qoder"
            | "qwen"
            | "doubaowork"
            | "bosagent"
    ) {
        if let Some(local) = &snapshot.local {
            for (folder, executable) in layouts(app) {
                if candidate_executable_paths(app, &local.join(folder), executable)
                    .iter()
                    .any(|path| installed_file(path))
                {
                    return Some(Installation { version: None });
                }
            }
        }
    }
    if app == "claude-desktop" {
        if let Some(local) = &snapshot.local {
            let root = local.join("AnthropicClaude");
            if installed_file(&root.join("claude.exe")) {
                return Some(Installation { version: None });
            }
            if let Ok(entries) = std::fs::read_dir(root) {
                for entry in entries.flatten() {
                    if entry.file_name().to_string_lossy().starts_with("app-")
                        && installed_file(&entry.path().join("claude.exe"))
                    {
                        return Some(Installation { version: None });
                    }
                }
            }
        }
    }
    None
}

#[cfg(windows)]
pub fn snapshot() -> Snapshot {
    use winreg::{enums::*, RegKey};
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let mut snapshot = Snapshot {
        roots: local
            .iter()
            .map(|root| root.join("Programs"))
            .chain(
                ["ProgramFiles", "ProgramFiles(x86)"]
                    .iter()
                    .filter_map(std::env::var_os)
                    .map(PathBuf::from),
            )
            .filter(|path| path.is_absolute())
            .collect(),
        local,
        ..Snapshot::default()
    };
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
            let root = RegKey::predef(hive);
            if let Ok(uninstall) = root.open_subkey_with_flags(
                r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
                KEY_READ | view,
            ) {
                for name in uninstall.enum_keys().flatten() {
                    let Ok(key) = uninstall.open_subkey_with_flags(&name, KEY_READ | view) else {
                        continue;
                    };
                    let read = |field: &str| {
                        key.get_value::<String, _>(field)
                            .map(|raw| super::super::expand_env_chars(&raw))
                            .unwrap_or_default()
                    };
                    snapshot.registrations.push(Registration {
                        name: read("DisplayName"),
                        location: read("InstallLocation"),
                        icon: read("DisplayIcon"),
                        uninstall: read("UninstallString"),
                        version: read("DisplayVersion"),
                    });
                }
            }
        }
    }
    // Collect fallback NSIS / Electron-builder GUID locations after all Uninstall
    // entries so real DisplayVersion registrations keep priority.
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
            let root = RegKey::predef(hive);
            let read_location = |path: &str, field: &str| {
                root.open_subkey_with_flags(path, KEY_READ | view)
                    .ok()?
                    .get_value::<String, _>(field)
                    .ok()
                    .map(|raw| super::super::expand_env_chars(&raw))
            };
            snapshot.collect_doubaowork_app_path(read_location);
            snapshot.collect_workbuddy_ai_location(read_location);
            snapshot.collect_nsis_registrations(read_location);
        }
    }
    if let Ok(packages) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages",
    ) {
        snapshot.packages = packages.enum_keys().flatten().collect();
    }
    snapshot
}
