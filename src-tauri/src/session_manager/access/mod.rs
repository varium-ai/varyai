//! Device-local consent for the native Conversation History workspace.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
static GENERATION: AtomicU64 = AtomicU64::new(0);

const FAILED: &str = "sessionHistory.error";
static PREFERENCES: Mutex<()> = Mutex::new(());

#[derive(Debug, Copy, Clone, Hash, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Codex,
    Claude,
    Opencode,
    Grok,
    Pi,
    Omp,
    #[serde(rename = "claude-desktop")]
    ClaudeDesktop,
    Gemini,
    Hermes,
    Openclaw,
    Qoder,
    Workbuddy,
    #[serde(rename = "workbuddy-ai")]
    WorkbuddyAi,
    Trae,
    #[serde(rename = "trae-intl")]
    TraeIntl,
    #[serde(rename = "deepseek-harness")]
    DeepseekHarness,
    DoubaoWork,
    Kimi,
    Qwen,
    Zcode,
    T3code,
    Bosagent,
}

impl Agent {
    pub const ALL: [Self; 22] = [
        Self::Codex,
        Self::Claude,
        Self::Opencode,
        Self::Grok,
        Self::Pi,
        Self::Omp,
        Self::ClaudeDesktop,
        Self::Gemini,
        Self::Hermes,
        Self::Openclaw,
        Self::Qoder,
        Self::Workbuddy,
        Self::WorkbuddyAi,
        Self::Trae,
        Self::TraeIntl,
        Self::DeepseekHarness,
        Self::DoubaoWork,
        Self::Kimi,
        Self::Qwen,
        Self::Zcode,
        Self::T3code,
        Self::Bosagent,
    ];
    pub fn gateway_id(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Opencode => "opencode",
            Self::Grok => "grokbuild",
            Self::Pi => "pi",
            Self::Omp => "omp",
            Self::ClaudeDesktop => "claude-desktop",
            Self::Gemini => "gemini",
            Self::Hermes => "hermes",
            Self::Openclaw => "openclaw",
            Self::Qoder => "qoder",
            Self::Workbuddy => "workbuddy",
            Self::WorkbuddyAi => "workbuddy-ai",
            Self::Trae => "trae",
            Self::TraeIntl => "trae-intl",
            Self::DeepseekHarness => "deepseek-harness",
            Self::DoubaoWork => "doubaowork",
            Self::Kimi => "kimi",
            Self::Qwen => "qwen",
            Self::Zcode => "zcode",
            Self::T3code => "t3code",
            Self::Bosagent => "bosagent",
        }
    }
    pub(super) fn home(self) -> Option<PathBuf> {
        let (override_dir, variable, default) = match self {
            Self::Codex => (
                crate::settings::get_codex_override_dir(),
                "CODEX_HOME",
                ".codex",
            ),
            Self::Claude => (
                crate::settings::get_claude_override_dir(),
                "CLAUDE_CONFIG_DIR",
                ".claude",
            ),
            _ => return super::history::source_home(self),
        };
        Some(
            override_dir
                .or_else(|| {
                    std::env::var_os(variable)
                        .filter(|p| !p.is_empty())
                        .map(PathBuf::from)
                })
                .unwrap_or_else(|| crate::config::get_home_dir().join(default)),
        )
    }
    fn read_home(self, enabled: bool) -> PathBuf {
        if enabled {
            self.home().unwrap_or_default()
        } else {
            PathBuf::new()
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    enabled: bool,
    grants: HashMap<Agent, String>,
    disabled: HashSet<Agent>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            grants: HashMap::new(),
            disabled: HashSet::new(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GlobalMode {
    On,
    Off,
    Restore,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Access {
    agent: Agent,
    home: Option<String>,
    #[serde(skip)]
    root: Option<PathBuf>,
    #[serde(skip)]
    additional_roots: Vec<PathBuf>,
    scope: Option<String>,
    global_enabled: bool,
    granted: bool,
    has_saved_grant: bool,
}

fn read_settings(path: &Path) -> Result<Settings, &'static str> {
    match fs::read(path) {
        Ok(bytes) => {
            let mut value: serde_json::Value =
                serde_json::from_slice(&bytes).map_err(|_| FAILED)?;
            if value.get("enabled").is_some() {
                return serde_json::from_value(value).map_err(|_| FAILED);
            }
            value.as_object_mut().ok_or(FAILED)?.remove("glm");
            let grants: HashMap<Agent, String> =
                serde_json::from_value(value).map_err(|_| FAILED)?;
            // Legacy files did not distinguish a revoked Agent from one never granted.
            let disabled = Agent::ALL
                .into_iter()
                .filter(|a| !grants.contains_key(a))
                .collect();
            Ok(Settings {
                enabled: true,
                grants,
                disabled,
            })
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(_) => Err(FAILED),
    }
}

fn save(path: &Path, settings: &Settings) -> Result<(), &'static str> {
    let bytes = serde_json::to_vec(settings).map_err(|_| FAILED)?;
    crate::config::atomic_write_private(path, &bytes).map_err(|_| FAILED)
}

pub(super) fn is_local_absolute(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return false;
        }
    }
    path.is_absolute()
}

fn probe(agent: Agent, home: &Path, settings: &Settings) -> Access {
    // Do not enumerate the directory, open history files, or probe UNC/WSL homes.
    let home = is_local_absolute(home)
        .then(|| home.canonicalize().ok())
        .flatten()
        .filter(|p| is_local_absolute(p) && p.is_dir())
        .and_then(|path| path.to_str().map(str::to_owned));
    let root = home.as_ref().map(PathBuf::from);
    let mut additional_roots = Vec::new();
    if agent == Agent::ClaudeDesktop && root.is_some() {
        for candidate in crate::claude_desktop_config::history_data_dirs() {
            if !is_local_absolute(&candidate)
                || !candidate.symlink_metadata().is_ok_and(|m| m.is_dir())
            {
                continue;
            }
            if let Ok(path) = candidate.canonicalize() {
                if is_local_absolute(&path) && Some(&path) != root.as_ref() {
                    additional_roots.push(path);
                }
            }
        }
        additional_roots.sort();
        additional_roots.dedup();
    }
    let mut bosagent_title_scope = None;
    let (home, scope) = home
        .and_then(|home| {
            let mut identity = Sha256::new();
            identity.update(home.as_bytes());
            let mut display = home.clone();
            for path in &additional_roots {
                identity.update([0]);
                identity.update(path.to_str()?.as_bytes());
                display.push_str(" + ");
                display.push_str(path.to_str()?);
            }
            if agent == Agent::Bosagent {
                let root = Path::new(&home);
                let metadata = root.parent()?.parent()?.join("host/sessions.json");
                let mut expanded = identity.clone();
                expanded.update([0]);
                expanded.update(metadata.to_str()?.as_bytes());
                bosagent_title_scope = Some(format!("{:x}", expanded.finalize()));
                display.push_str(" + ");
                display.push_str(metadata.to_str()?);
            }
            if agent == Agent::Opencode {
                let root = Path::new(&home);
                let db = super::history::open_code_database(root).ok()?;
                // Bind the database separately, including an explicit external database.
                identity.update([0]);
                identity.update(db.to_str()?.as_bytes());
                if db != root.join("opencode.db") {
                    display = format!("{} + {}", root.display(), db.display());
                }
            }
            if agent == Agent::Zcode {
                if let Some((base, relative)) =
                    super::providers::zcode::transcript_store(Path::new(&home))
                {
                    let database = base.join(relative);
                    let path = database.to_str()?;
                    identity.update([0]);
                    identity.update(path.as_bytes());
                    display.push_str(" + ");
                    display.push_str(path);
                }
            }
            Some((display, format!("{:x}", identity.finalize())))
        })
        .unzip();
    let previous = settings.grants.get(&agent);
    Access {
        agent,
        root,
        additional_roots,
        global_enabled: settings.enabled,
        granted: settings.enabled
            && !settings.disabled.contains(&agent)
            && scope.is_some()
            && (scope.as_ref() == previous
                || (agent == Agent::Bosagent
                    && bosagent_title_scope
                        .as_ref()
                        .is_some_and(|scope| Some(scope) == previous))),
        has_saved_grant: previous.is_some(),
        home,
        scope,
    }
}

fn set_grant(
    path: &Path,
    settings: &mut Settings,
    agent: Agent,
    home: &Path,
    scope: Option<&str>,
) -> Result<(), &'static str> {
    if let Some(expected) = scope {
        if !settings.enabled || probe(agent, home, settings).scope.as_deref() != Some(expected) {
            return Err(FAILED);
        }
        settings.grants.insert(agent, expected.to_owned());
        settings.disabled.remove(&agent);
    } else {
        settings.grants.remove(&agent);
        settings.disabled.insert(agent);
    }
    save(path, settings)
}

fn preferences_path() -> PathBuf {
    crate::config::get_device_config_dir().join("session-history-access.json")
}

fn discover(
    path: &Path,
    settings: &mut Settings,
    homes: impl IntoIterator<Item = (Agent, PathBuf)>,
) -> Result<Vec<Access>, &'static str> {
    let mut changed = false;
    let mut stores = Vec::new();
    for (agent, home) in homes {
        let mut store = probe(agent, &home, settings);
        if agent == Agent::Bosagent
            && store.granted
            && store.scope.as_ref() != settings.grants.get(&agent)
        {
            if let Some(scope) = &store.scope {
                settings.grants.insert(agent, scope.clone());
                changed = true;
            }
        }
        if settings.enabled && !store.has_saved_grant && !settings.disabled.contains(&agent) {
            if let Some(scope) = &store.scope {
                settings.grants.insert(agent, scope.clone());
                store.granted = true;
                store.has_saved_grant = true;
                changed = true;
            }
        }
        stores.push(store);
    }
    if changed {
        save(path, settings)?;
    }
    Ok(stores)
}

pub fn list() -> Result<Vec<Access>, &'static str> {
    let _guard = PREFERENCES.lock().map_err(|_| FAILED)?;
    let path = preferences_path();
    let mut settings = read_settings(&path)?;
    let enabled = settings.enabled;
    discover(
        &path,
        &mut settings,
        Agent::ALL.into_iter().map(|a| (a, a.read_home(enabled))),
    )
}

fn set_global(path: &Path, settings: &mut Settings, mode: GlobalMode) -> Result<(), &'static str> {
    settings.enabled = !matches!(mode, GlobalMode::Off);
    if matches!(mode, GlobalMode::Restore) {
        settings.disabled.clear();
        settings.grants.clear();
    }
    save(path, settings)
}

pub fn update_global(mode: GlobalMode) -> Result<(), &'static str> {
    let _guard = PREFERENCES.lock().map_err(|_| FAILED)?;
    let path = preferences_path();
    set_global(&path, &mut read_settings(&path)?, mode)?;
    GENERATION.fetch_add(1, Ordering::SeqCst);
    Ok(())
}

pub fn update(agent: Agent, scope: Option<&str>) -> Result<(), &'static str> {
    let _guard = PREFERENCES.lock().map_err(|_| FAILED)?;
    let path = preferences_path();
    let mut settings = read_settings(&path)?;
    let home = agent.read_home(settings.enabled);
    set_grant(&path, &mut settings, agent, &home, scope)?;
    GENERATION.fetch_add(1, Ordering::SeqCst);
    Ok(())
}

pub(super) struct Grant {
    pub agent: Agent,
    pub root: PathBuf,
    pub additional_roots: Vec<PathBuf>,
    generation: u64,
    pub(super) scope: String,
}

fn current_access(agent: Agent) -> Result<Access, &'static str> {
    let settings = read_settings(&preferences_path())?;
    if !settings.enabled || settings.disabled.contains(&agent) {
        return Err("sessionHistory.denied");
    }
    Ok(probe(agent, &agent.home().unwrap_or_default(), &settings))
}

impl Grant {
    pub fn acquire(agent: Agent) -> Result<Self, &'static str> {
        let _guard = PREFERENCES.lock().map_err(|_| FAILED)?;
        let state = current_access(agent)?;
        if !state.granted {
            return Err("sessionHistory.denied");
        }
        Ok(Self {
            agent,
            root: state.root.ok_or(FAILED)?,
            additional_roots: state.additional_roots,
            scope: state.scope.ok_or(FAILED)?,
            generation: GENERATION.load(Ordering::SeqCst),
        })
    }
    pub fn finish<T>(
        &self,
        f: impl FnOnce() -> Result<T, &'static str>,
    ) -> Result<T, &'static str> {
        let _guard = PREFERENCES.lock().map_err(|_| FAILED)?;
        let state = current_access(self.agent)?;
        if GENERATION.load(Ordering::SeqCst) != self.generation
            || !state.granted
            || state.root.as_deref() != Some(self.root.as_path())
            || state.scope.as_ref() != Some(&self.scope)
        {
            return Err("sessionHistory.denied");
        }
        f()
    }
}

#[cfg(test)]
mod tests;
