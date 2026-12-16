use super::*;
use crate::access::is_local_absolute;
use std::{
    ffi::OsString,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

pub(super) mod grok;
pub(super) mod opencode;
pub(super) mod pi;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Target {
    Claude,
    Codex,
    Opencode,
    Grok,
    Pi,
    Omp,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct OptionInfo {
    pub(super) agent: Target,
    pub(super) home: String,
    pub(super) scope: String,
    cli_available: bool,
}

pub(super) struct Location {
    pub root: PathBuf,
    presence: PathBuf,
    flat: bool,
    // Pin the environment used by the target CLI, including when the
    // user's chosen terminal starts with a different login environment.
    pub env: Vec<(&'static str, PathBuf)>,
}

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

fn expand(path: &Path) -> PathBuf {
    path.strip_prefix("~")
        .map(|p| varyai_backend::config::get_home_dir().join(p))
        .unwrap_or_else(|_| path.to_owned())
}

// Resolve existing ancestors without making directories during discovery.
fn local_dir(path: &Path) -> Result<PathBuf> {
    if !is_local_absolute(path)
        || path
            .to_str()
            .is_none_or(|s| s.chars().any(char::is_control))
    {
        return Err(STALE);
    }
    let mut tail: Vec<OsString> = Vec::new();
    let mut dir = path;
    loop {
        match dir.symlink_metadata() {
            Ok(_) => {
                let mut resolved = dir.canonicalize().map_err(|_| STALE)?;
                if !is_local_absolute(&resolved) || !resolved.is_dir() {
                    return Err(STALE);
                }
                resolved.extend(tail.iter().rev());
                return Ok(resolved);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                tail.push(dir.file_name().ok_or(STALE)?.to_owned());
                dir = dir.parent().ok_or(STALE)?;
            }
            Err(_) => return Err(STALE),
        }
    }
}

impl Location {
    pub fn resolve(agent: Target, cwd: &str) -> Result<Self> {
        let home = varyai_backend::config::get_home_dir();
        let mut flat = false;
        let mut env = Vec::new();
        let (root, presence) = match agent {
            Target::Claude | Target::Codex => {
                let p = agent.native().and_then(Agent::home).ok_or(UNSUPPORTED)?;
                (p.clone(), p)
            }
            Target::Opencode => {
                let p =
                    varyai_backend::session_manager::providers::opencode::get_opencode_base_dir();
                env.push(("XDG_DATA_HOME", local_dir(p.parent().ok_or(STALE)?)?));
                env.push(("OPENCODE_DB", p.join(opencode::database(&p)?)));
                (p.clone(), p)
            }
            Target::Grok => {
                let p = varyai_backend::settings::get_grok_override_dir()
                    .or_else(|| env_path("GROK_HOME"))
                    .map(|p| expand(&p))
                    .unwrap_or_else(|| home.join(".grok"));
                env.push(("GROK_HOME", local_dir(&p)?));
                (p.join("sessions"), p)
            }
            Target::Pi => {
                let p = varyai_backend::pi_config::get_pi_agent_dir().map_err(|_| STALE)?;
                let configured = match env_path("PI_CODING_AGENT_SESSION_DIR") {
                    Some(p) => Some(p),
                    None => varyai_backend::pi_config::read_pi_native_defaults()
                        .map_err(|_| STALE)?
                        .session_dir
                        .filter(|s| !s.is_empty())
                        .map(PathBuf::from),
                };
                flat = configured.is_some();
                let root = configured
                    .map(|s| Path::new(cwd).join(expand(&s)))
                    .unwrap_or_else(|| p.join("sessions"));
                env.push(("PI_CODING_AGENT_DIR", local_dir(&p)?));
                if flat {
                    env.push(("PI_CODING_AGENT_SESSION_DIR", local_dir(&root)?));
                }
                (root, p)
            }
            Target::Omp => {
                let p = home.join(".omp/agent");
                let xdg = env_path("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"));
                if !cfg!(windows) && xdg.join("omp").is_dir() {
                    env.push(("XDG_DATA_HOME", local_dir(&xdg)?));
                    (xdg.join("omp/sessions"), xdg.join("omp"))
                } else {
                    (p.join("sessions"), p)
                }
            }
        };
        Ok(Self {
            root: local_dir(&root)?,
            presence,
            flat,
            env,
        })
    }

    pub fn scope(&self) -> Result<String> {
        let mut key = self.root.to_str().ok_or(STALE)?.to_owned();
        for (name, path) in &self.env {
            key.push('\0');
            key.push_str(name);
            key.push('\0');
            key.push_str(path.to_str().ok_or(STALE)?);
        }
        Ok(digest(key.as_bytes()))
    }
    pub fn checked(agent: Target, cwd: &str, scope: &str) -> Result<Self> {
        let loc = Self::resolve(agent, cwd)?;
        if loc.scope()? != scope {
            return Err(STALE);
        }
        Ok(loc)
    }
    pub fn available(&self, agent: Target, executable: bool) -> bool {
        executable || (agent != Target::Opencode && self.presence.is_dir())
    }
    fn offer(&self, agent: Target, executable: bool) -> Option<OptionInfo> {
        if !self.available(agent, executable) {
            return None;
        }
        let visible = self
            .env
            .iter()
            .find(|(key, _)| *key == "OPENCODE_DB")
            .map(|(_, p)| p)
            .unwrap_or(&self.root);
        Some(OptionInfo {
            agent,
            home: visible.to_str()?.to_owned(),
            scope: self.scope().ok()?,
            cli_available: executable,
        })
    }
    pub fn write(
        &self,
        agent: Target,
        cwd: &str,
        parsed: &native::Parsed,
        source: Agent,
        exe: &Path,
        id: &str,
    ) -> Result<PathBuf> {
        let turns = &parsed.turns;
        let title = parsed.title.as_deref().unwrap_or("");
        match agent {
            Target::Pi | Target::Omp => pi::write(
                &self.root,
                cwd,
                title,
                turns,
                id,
                agent == Target::Omp,
                self.flat,
            ),
            Target::Grok => grok::write(&self.root, cwd, title, turns, id),
            Target::Opencode => opencode::write(&self.root, cwd, title, source, turns, exe, id),
            _ => Err(UNSUPPORTED),
        }
    }
}

impl Target {
    pub fn native(self) -> Option<Agent> {
        match self {
            Self::Claude => Some(Agent::Claude),
            Self::Codex => Some(Agent::Codex),
            _ => None,
        }
    }
    pub fn tool(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Opencode => "opencode",
            Self::Grok => "grok",
            Self::Pi => "pi",
            Self::Omp => "omp",
        }
    }
    pub fn for_source(agent: Agent) -> Option<Self> {
        Some(match agent {
            Agent::Claude => Self::Claude,
            Agent::Codex => Self::Codex,
            Agent::Opencode => Self::Opencode,
            Agent::Grok => Self::Grok,
            Agent::Pi => Self::Pi,
            Agent::Omp => Self::Omp,
            _ => return None,
        })
    }
    pub(super) fn candidates(source: Agent) -> Vec<Self> {
        let Some(current) = Self::for_source(source) else {
            return Vec::new();
        };
        let mut all = vec![
            Self::Claude,
            Self::Codex,
            Self::Opencode,
            Self::Grok,
            Self::Pi,
            Self::Omp,
        ];
        all.retain(|target| *target != current);
        if current == Self::Pi {
            all.rotate_right(1);
        }
        all
    }
    pub fn id(self) -> String {
        if self == Self::Opencode {
            // OpenCode orders session IDs by an inverted 48-bit millisecond/counter prefix.
            let time_prefix =
                !((chrono::Utc::now().timestamp_millis() as u64) << 12) & 0xffff_ffff_ffff;
            let random = Uuid::new_v4().simple().to_string();
            format!("ses_{time_prefix:012x}{}", &random[..14])
        } else {
            Uuid::now_v7().to_string()
        }
    }
    pub fn exists(self, root: &Path, id: &str, artifact: &Path) -> Result<bool> {
        if self == Self::Opencode {
            return opencode::exists(root, id, artifact);
        }
        match store(root)?.symlink_metadata(artifact) {
            Ok(meta) if meta.is_file() => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            _ => Err(STALE),
        }
    }
}

// The menu probes host CLIs through the user's login shell. Opening another
// transcript can reuse the short-lived result. Execution always probes again.
pub(super) fn cli_present(tool: &'static str) -> bool {
    static CACHE: LazyLock<Mutex<HashMap<&'static str, (Instant, bool)>>> =
        LazyLock::new(Mutex::default);
    if let Ok(cache) = CACHE.lock() {
        if let Some((_, available)) = cache
            .get(tool)
            .filter(|(at, _)| at.elapsed() < Duration::from_secs(30))
        {
            return *available;
        }
    }
    let available = varyai_backend::commands::session_cli(tool).is_ok();
    if let Ok(mut cache) = CACHE.lock() {
        cache.insert(tool, (Instant::now(), available));
    }
    available
}

pub(super) fn options(source: Agent, cwd: &str) -> Vec<OptionInfo> {
    std::thread::scope(|threads| {
        Target::candidates(source)
            .into_iter()
            .map(|agent| {
                threads.spawn(move || {
                    let loc = Location::resolve(agent, cwd).ok()?;
                    loc.offer(agent, cli_present(agent.tool()))
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .filter_map(|job| job.join().ok().flatten())
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_continuation_source_offers_exactly_the_other_five_targets() {
        let six = [
            Agent::Claude,
            Agent::Codex,
            Agent::Opencode,
            Agent::Grok,
            Agent::Pi,
            Agent::Omp,
        ];
        for source in Agent::ALL {
            let targets = Target::candidates(source);
            let actual: HashSet<_> = targets.iter().map(|target| target.tool()).collect();
            let expected: HashSet<_> = six
                .iter()
                .copied()
                .filter(|agent| six.contains(&source) && *agent != source)
                .filter_map(Target::for_source)
                .map(Target::tool)
                .collect();
            assert_eq!(actual, expected, "{source:?}");
            assert_eq!(actual.len(), targets.len());
        }
        assert_eq!(Target::candidates(Agent::Pi).first(), Some(&Target::Omp));
    }

    #[test]
    fn candidates_are_directional_and_filter_on_installer_or_native_store() {
        let temp = tempfile::tempdir().unwrap();
        for (source, first) in [
            (Agent::Codex, Target::Claude),
            (Agent::Claude, Target::Codex),
        ] {
            let candidates = Target::candidates(source);
            assert_eq!(
                candidates,
                [
                    first,
                    Target::Opencode,
                    Target::Grok,
                    Target::Pi,
                    Target::Omp
                ]
            );
            for agent in candidates {
                let loc = Location {
                    root: temp.path().join(agent.tool()),
                    presence: temp.path().into(),
                    env: vec![],
                    flat: false,
                };
                assert!(loc.offer(agent, true).unwrap().cli_available);
                assert_eq!(loc.offer(agent, false).is_some(), agent != Target::Opencode);
                let missing = Location {
                    presence: temp.path().join("not-installed"),
                    ..loc
                };
                assert!(missing.offer(agent, false).is_none());
                assert!(!missing.root.exists());
            }
        }
        assert!(serde_json::from_str::<Target>("\"cursor\"").is_err());
    }

    #[test]
    fn an_uncreated_destination_can_be_confirmed_without_creating_it() {
        let temp = tempfile::tempdir().unwrap();
        let missing = temp.path().join("nested/sessions");
        assert_eq!(
            local_dir(&missing).unwrap(),
            temp.path().canonicalize().unwrap().join("nested/sessions")
        );
        assert!(!missing.exists());
        assert!(local_dir(Path::new("relative")).is_err());
        std::fs::write(temp.path().join("file"), "fixture").unwrap();
        assert!(local_dir(&temp.path().join("file/child")).is_err());
    }
}
