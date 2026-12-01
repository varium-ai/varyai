//! Device-local consent for the native Conversation History workspace.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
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
}

impl Agent {
    pub(super) fn home(self) -> PathBuf {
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
        };
        override_dir
            .or_else(|| {
                std::env::var_os(variable)
                    .filter(|p| !p.is_empty())
                    .map(PathBuf::from)
            })
            .unwrap_or_else(|| crate::config::get_home_dir().join(default))
    }
}

type Grants = HashMap<Agent, String>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Access {
    agent: Agent,
    home: Option<String>,
    scope: Option<String>,
    granted: bool,
    has_saved_grant: bool,
}

fn read_grants(path: &Path) -> Result<Grants, &'static str> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| FAILED),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Grants::new()),
        Err(_) => Err(FAILED),
    }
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

fn probe(agent: Agent, home: &Path, grants: &Grants) -> Access {
    // Do not enumerate the directory, open history files, or probe UNC/WSL homes.
    let home = is_local_absolute(home)
        .then(|| home.canonicalize().ok())
        .flatten()
        .filter(|p| is_local_absolute(p) && p.is_dir())
        .and_then(|path| path.to_str().map(str::to_owned));
    let scope = home
        .as_ref()
        .map(|p| format!("{:x}", Sha256::digest(p.as_bytes())));
    let previous = grants.get(&agent);
    Access {
        agent,
        granted: scope.is_some() && scope.as_ref() == previous,
        has_saved_grant: previous.is_some(),
        home,
        scope,
    }
}

fn set_grant(
    path: &Path,
    grants: &mut Grants,
    agent: Agent,
    home: &Path,
    scope: Option<&str>,
) -> Result<(), &'static str> {
    if let Some(expected) = scope {
        if probe(agent, home, grants).scope.as_deref() != Some(expected) {
            return Err(FAILED);
        }
        grants.insert(agent, expected.to_owned());
    } else {
        grants.remove(&agent);
    }
    let bytes = serde_json::to_vec(grants).map_err(|_| FAILED)?;
    crate::config::atomic_write_private(path, &bytes).map_err(|_| FAILED)
}

fn preferences_path() -> PathBuf {
    crate::config::get_device_config_dir().join("session-history-access.json")
}

pub fn list() -> Result<Vec<Access>, &'static str> {
    let _guard = PREFERENCES.lock().map_err(|_| FAILED)?;
    let grants = read_grants(&preferences_path())?;
    Ok([Agent::Codex, Agent::Claude]
        .into_iter()
        .map(|a| probe(a, &a.home(), &grants))
        .collect())
}

pub fn update(agent: Agent, scope: Option<&str>) -> Result<(), &'static str> {
    let _guard = PREFERENCES.lock().map_err(|_| FAILED)?;
    let path = preferences_path();
    set_grant(&path, &mut read_grants(&path)?, agent, &agent.home(), scope)?;
    GENERATION.fetch_add(1, Ordering::SeqCst);
    Ok(())
}

pub(super) struct Grant {
    pub agent: Agent,
    pub root: PathBuf,
    generation: u64,
}

impl Grant {
    pub fn acquire(agent: Agent) -> Result<Self, &'static str> {
        let _guard = PREFERENCES.lock().map_err(|_| FAILED)?;
        let state = probe(agent, &agent.home(), &read_grants(&preferences_path())?);
        if !state.granted {
            return Err("sessionHistory.denied");
        }
        Ok(Self {
            agent,
            root: PathBuf::from(state.home.ok_or(FAILED)?),
            generation: GENERATION.load(Ordering::SeqCst),
        })
    }
    pub fn finish<T>(
        &self,
        f: impl FnOnce() -> Result<T, &'static str>,
    ) -> Result<T, &'static str> {
        let _guard = PREFERENCES.lock().map_err(|_| FAILED)?;
        let state = probe(
            self.agent,
            &self.agent.home(),
            &read_grants(&preferences_path())?,
        );
        if GENERATION.load(Ordering::SeqCst) != self.generation
            || !state.granted
            || state.home.as_deref().map(Path::new) != Some(&self.root)
        {
            return Err("sessionHistory.denied");
        }
        f()
    }
}

#[cfg(test)]
mod tests;
