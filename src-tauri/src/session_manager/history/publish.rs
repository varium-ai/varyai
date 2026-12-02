use super::*;
use cap_std::fs::OpenOptions;
use chrono::Local;
use std::{
    io::Write,
    sync::{LazyLock, Mutex},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Action {
    pub(super) reference: Reference,
    pub(super) revision: String,
    pub(super) target: Agent,
    pub(super) target_scope: String,
    pub(super) open: bool,
    #[serde(default)]
    pub(super) desktop: bool,
    pub(super) terminal: Option<String>,
}
#[derive(Serialize)]
pub struct Receipt {
    pub id: String,
    pub command: String,
    pub opened: bool,
}

fn config(root: &Path) -> Result<String> {
    let d = store(root)?;
    match d.open("config.toml") {
        Ok(file) => {
            let mut s = String::new();
            file.take(1024 * 1024 + 1)
                .read_to_string(&mut s)
                .map_err(|_| FAILED)?;
            if s.len() > 1024 * 1024 {
                return Err(FAILED);
            }
            Ok(s)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(_) => Err(FAILED),
    }
}
fn provider(root: &Path) -> Result<String> {
    let cfg = config(root)?.parse::<toml::Table>().map_err(|_| FAILED)?;
    let profile = cfg.get("profile").and_then(|p| p.as_str());
    let scoped = profile.and_then(|p| cfg.get("profiles")?.get(p)?.get("model_provider"));
    let id = scoped
        .or_else(|| cfg.get("model_provider"))
        .and_then(|p| p.as_str())
        .unwrap_or("openai");
    Ok(id.into())
}

// A moved, unavailable, or newer state database is not evidence of legacy history.
fn state_database(root: &Path) -> Result<Option<metadata_db::Database>> {
    let paths = crate::codex_state_db::codex_state_db_paths(root, &config(root)?);
    if paths.len() != 1 {
        return Err(UNSUPPORTED);
    }
    let d = store(root)?;
    let mut state = None;
    for e in d.entries().map_err(|_| FAILED)? {
        let e = e.map_err(|_| FAILED)?;
        let n = e.file_name();
        let n = n.to_string_lossy();
        if n.starts_with("state_") && n.ends_with(".sqlite") {
            if n != crate::codex_state_db::CODEX_STATE_DB_FILENAME
                || !e.file_type().map_err(|_| FAILED)?.is_file()
            {
                return Err(UNSUPPORTED);
            }
            state = Some(root.join(n.as_ref()));
        }
    }
    state
        .as_deref()
        .map(metadata_db::Database::open)
        .transpose()
}

pub(super) struct Verification<'a> {
    root: &'a Path,
    state: std::cell::OnceCell<Result<Option<metadata_db::Database>>>,
    projection: std::cell::OnceCell<Result<metadata_db::Database>>,
}

impl<'a> Verification<'a> {
    pub fn new(root: &'a Path) -> Self {
        Self {
            root,
            state: Default::default(),
            projection: Default::default(),
        }
    }

    fn thread_state(&self, id: &str) -> Result<Option<(String, String)>> {
        use rusqlite::OptionalExtension;
        let state = self
            .state
            .get_or_init(|| state_database(self.root))
            .as_ref()
            .map_err(|e| *e)?;
        let Some(db) = state else { return Ok(None) };
        let conn = &db.conn;
        let schema =
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('threads') WHERE name='history_mode')";
        let has: bool = conn
            .query_row(schema, [], |r| r.get(0))
            .map_err(|_| UNSUPPORTED)?;
        let sql = if has {
            "SELECT coalesce(history_mode,'legacy'),model_provider FROM threads WHERE id=?1"
        } else {
            "SELECT 'legacy',model_provider FROM threads WHERE id=?1"
        };
        conn.query_row(sql, [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .map_err(|_| UNSUPPORTED)
    }
    pub fn verified(&self, id: &str, parsed: &native::Parsed, size: usize) -> bool {
        match self.thread_state(id) {
            Ok(Some((m, _))) if m == "paginated" && parsed.paginated && parsed.complete => {
                let projection = self.projection.get_or_init(|| {
                    metadata_db::Database::open(&self.root.join("thread_history_1.sqlite"))
                });
                let Ok(db) = projection else { return false };
                let sql = "SELECT next_rollout_ordinal, next_rollout_byte_offset
                           FROM thread_history_projection_state WHERE thread_id=?1";
                db.conn
                    .query_row(sql, [id], |r| {
                        Ok((r.get::<_, usize>(0)?, r.get::<_, usize>(1)?))
                    })
                    .is_ok_and(|end| end == (parsed.records, size))
            }
            Ok(Some((m, _))) => m == "legacy" && !parsed.paginated,
            Ok(None) => !parsed.paginated,
            Err(_) => false,
        }
    }
}
pub(super) fn thread_state(root: &Path, id: &str) -> Result<Option<(String, String)>> {
    Verification::new(root).thread_state(id)
}

pub(super) fn verified_history(
    root: &Path,
    id: &str,
    parsed: &native::Parsed,
    size: usize,
) -> bool {
    Verification::new(root).verified(id, parsed, size)
}

fn target_home(agent: Agent, scope: &str) -> Result<PathBuf> {
    let path = agent.home();
    if !super::super::access::is_local_absolute(&path) {
        return Err(STALE);
    }
    let root = path.canonicalize().map_err(|_| STALE)?;
    if !super::super::access::is_local_absolute(&root)
        || !root.is_dir()
        || digest(root.to_str().ok_or(STALE)?.as_bytes()) != scope
    {
        return Err(STALE);
    }
    Ok(root)
}
pub(super) fn command(
    agent: Agent,
    root: &Path,
    cwd: &str,
    exe: &Path,
    id: &str,
) -> Result<String> {
    let home = root.to_str().ok_or(FAILED)?;
    let exe = exe.to_str().ok_or(FAILED)?;
    if [home, exe, cwd]
        .iter()
        .any(|s| s.chars().any(char::is_control))
        || !canonical_id(id)
    {
        return Err(FAILED);
    }
    let (env, arg) = match agent {
        Agent::Codex => ("CODEX_HOME", "resume"),
        Agent::Claude => ("CLAUDE_CONFIG_DIR", "--resume"),
    };
    #[cfg(windows)]
    {
        let quote = |s: &str| format!("'{}'", s.replace('\'', "''"));
        if [home, exe, cwd]
            .iter()
            .any(|s| s.contains(['\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}']))
        {
            return Err(UNSUPPORTED);
        }
        Ok(format!("& {{ Set-Location -LiteralPath {} -ErrorAction Stop; $env:{env}={}; & {} {arg} {id} }}",quote(cwd),quote(home),quote(exe)))
    }
    #[cfg(not(windows))]
    {
        use crate::session_manager::terminal::shell_escape as q;
        Ok(format!(
            "cd {} && env {env}={} {} {arg} {id}",
            q(cwd),
            q(home),
            q(exe)
        ))
    }
}
#[cfg(target_os = "macos")]
const TERMINALS: &[&str] = &[
    "terminal",
    "iterm2",
    "alacritty",
    "kitty",
    "ghostty",
    "otty",
    "wezterm",
    "kaku",
    "warp",
];
#[cfg(windows)]
const TERMINALS: &[&str] = &["powershell", "wt", "warp"];
#[cfg(target_os = "linux")]
const TERMINALS: &[&str] = &["system", "gnome-terminal", "konsole", "warp"];

pub(super) fn installed_terminals() -> Vec<&'static str> {
    terminals(
        crate::settings::get_preferred_terminal().as_deref(),
        super::super::terminal::installed,
    )
}

pub(super) fn terminals(
    preferred: Option<&str>,
    installed: impl Fn(&str) -> bool,
) -> Vec<&'static str> {
    let mut options: Vec<_> = TERMINALS
        .iter()
        .copied()
        .filter(|id| installed(id))
        .collect();
    if let Some(i) = options.iter().position(|value| Some(*value) == preferred) {
        options[..=i].rotate_right(1);
    }
    options
}

fn launch(cmd: &str, terminal: &str) -> bool {
    if terminal == "warp" {
        return super::warp::launch(cmd);
    }
    #[cfg(target_os = "macos")]
    {
        let target = if terminal == "iterm2" {
            "iterm"
        } else {
            terminal
        };
        crate::session_manager::terminal::launch_terminal(target, cmd, None, None).is_ok()
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        let encoded = super::warp::powershell_encoded(cmd);
        let mut process = if terminal == "wt" {
            let mut wt = Command::new("wt.exe");
            wt.args(["new-tab", "powershell.exe"]);
            wt
        } else {
            let mut ps = Command::new("powershell.exe");
            ps.creation_flags(0x10);
            ps
        };
        process
            .args(["-NoProfile", "-NoExit", "-EncodedCommand", &encoded])
            .spawn()
            .is_ok()
    }
    #[cfg(target_os = "linux")]
    {
        let open = |term: &str| {
            std::process::Command::new(term)
                .args([
                    if term == "gnome-terminal" { "--" } else { "-e" },
                    "sh",
                    "-c",
                    cmd,
                ])
                .spawn()
                .is_ok()
        };
        if terminal == "system" {
            ["x-terminal-emulator", "gnome-terminal", "konsole"]
                .into_iter()
                .any(open)
        } else {
            open(terminal)
        }
    }
}

pub(super) fn destination(agent: Agent, cwd: &str, id: &str) -> Result<PathBuf> {
    match agent {
        Agent::Claude => {
            let slug: String = cwd
                .encode_utf16()
                .map(|c| {
                    if c <= 127 && (c as u8).is_ascii_alphanumeric() {
                        c as u8 as char
                    } else {
                        '-'
                    }
                })
                .collect();
            if slug.len() > 200 {
                return Err(UNSUPPORTED);
            }
            Ok(PathBuf::from("projects")
                .join(slug)
                .join(format!("{id}.jsonl")))
        }
        Agent::Codex => {
            let now = Local::now();
            Ok(PathBuf::from("sessions")
                .join(now.format("%Y/%m/%d").to_string())
                .join(format!(
                    "rollout-{}-{id}.jsonl",
                    now.format("%Y-%m-%dT%H-%M-%S")
                )))
        }
    }
}

type Published = HashMap<(String, String, PathBuf, String), (String, PathBuf)>;
static PUBLISHED: LazyLock<Mutex<Published>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn action(a: Action) -> Result<Receipt> {
    if a.terminal
        .as_deref()
        .is_some_and(|id| !TERMINALS.contains(&id))
    {
        return Err("sessionHistory.terminalUnavailable");
    }
    let agent = a.reference.agent;
    let grant = Grant::acquire(agent)?;
    let home = store(&grant.root)?;
    let s = snapshot(&home, &grant, &a.reference)?;
    if s.revision != a.revision {
        return Err(STALE);
    }
    if a.desktop {
        if !a.open
            || a.target != agent
            || a.terminal.is_some()
            || target_home(agent, &a.target_scope)? != grant.root
            || !desktop::available(agent, &grant.root, &s.file.id)
        {
            return Err("sessionHistory.originalUnavailable");
        }
        grant.finish(|| {
            trash::ensure_visible(&grant, &s.file.id)?;
            desktop::open(&s.file.id)
        })?;
        return Ok(Receipt {
            id: s.file.id,
            command: String::new(),
            opened: true,
        });
    }
    let cwd = s
        .parsed
        .cwd
        .as_deref()
        .ok_or("sessionHistory.projectMissing")?;
    safe_cwd(cwd)?;
    let root = target_home(a.target, &a.target_scope)?;
    let exe = crate::commands::session_cli(a.target)?;
    let prof = if a.target == Agent::Codex {
        provider(&root)?
    } else {
        String::new()
    };
    let id = if a.target == agent {
        if root != grant.root {
            return Err(STALE);
        }
        if agent == Agent::Codex {
            let saved = thread_state(&root, &s.file.id)?
                .map(|(_, p)| p)
                .or(s.parsed.provider.clone());
            if saved.is_some_and(|p| p != prof) {
                return Err("sessionHistory.providerChanged");
            }
        }
        s.file.id.clone()
    } else {
        if !s.parsed.complete || s.parsed.turns.is_empty() {
            return Err(UNSUPPORTED);
        }
        let mut published = PUBLISHED.lock().map_err(|_| FAILED)?;
        let key = (
            a.reference.key.clone(),
            s.revision.clone(),
            root.clone(),
            prof.clone(),
        );
        let target = store(&root)?;
        if let Some((id, path)) = published.get(&key) {
            if !target.symlink_metadata(path).is_ok_and(|m| m.is_file()) {
                return Err(STALE);
            }
            id.clone()
        } else {
            let id = Uuid::now_v7().to_string();
            let path = destination(a.target, cwd, &id)?;
            command(a.target, &root, cwd, &exe, &id)?;
            let bytes = native::encode(a.target, &id, cwd, &prof, &s.parsed.turns)?;
            let decoded = native::decode(a.target, &id, &bytes, true)?;
            if !decoded.complete || decoded.turns.len() != s.parsed.turns.len() {
                return Err(UNSUPPORTED);
            }
            let parent = path.parent().ok_or(FAILED)?;
            target.create_dir_all(parent).map_err(|_| FAILED)?;
            let dir = target.open_dir(parent).map_err(|_| FAILED)?;
            let tmp = format!(".vary-{}.tmp", Uuid::new_v4());
            let mut opt = OpenOptions::new();
            opt.create_new(true).write(true);
            #[cfg(unix)]
            {
                use cap_std::fs::OpenOptionsExt;
                opt.mode(0o600);
            }
            let mut f = dir.open_with(&tmp, &opt).map_err(|_| FAILED)?;
            let res = (|| {
                f.write_all(&bytes)
                    .and_then(|_| f.sync_all())
                    .map_err(|_| FAILED)?;
                drop(f);
                let latest = snapshot(&home, &grant, &a.reference)?;
                if latest.revision != s.revision
                    || !latest.parsed.complete
                    || target_home(a.target, &a.target_scope)? != root
                    || (a.target == Agent::Codex && provider(&root)? != prof)
                {
                    return Err(STALE);
                }
                safe_cwd(cwd)?;
                grant.finish(|| {
                    trash::ensure_visible(&grant, &s.file.id)?;
                    dir.hard_link(&tmp, &dir, path.file_name().ok_or(FAILED)?)
                        .map_err(|_| FAILED)
                })
            })();
            let _ = dir.remove_file(&tmp);
            res?;
            published.insert(key, (id.clone(), path));
            id
        }
    };
    let cmd = command(a.target, &root, cwd, &exe, &id)?;
    let opened = grant.finish(|| {
        trash::ensure_visible(&grant, &s.file.id)?;
        Ok(a.open
            && match a.terminal.as_deref() {
                Some(id) => super::super::terminal::installed(id) && launch(&cmd, id),
                None => installed_terminals()
                    .first()
                    .is_some_and(|id| launch(&cmd, id)),
            })
    })?;
    Ok(Receipt {
        id,
        command: cmd,
        opened,
    })
}
