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
fn thread_state(root: &Path, id: &str) -> Result<Option<(String, String)>> {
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
    let Some(path) = state else {
        return Ok(None);
    };
    use rusqlite::{Connection, OpenFlags, OptionalExtension};
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| UNSUPPORTED)?;
    let has: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('threads') WHERE name='history_mode')",
            [],
            |r| r.get(0),
        )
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
pub(super) fn verified_history(
    root: &Path,
    id: &str,
    parsed: &native::Parsed,
    size: usize,
) -> bool {
    match thread_state(root, id) {
        Ok(Some((m, _))) if m == "paginated" && parsed.paginated && parsed.complete => {
            let path = root.join("thread_history_1.sqlite");
            if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
                return false;
            }
            rusqlite::Connection::open_with_flags(path,rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).and_then(|c|c.query_row("SELECT next_rollout_ordinal,next_rollout_byte_offset FROM thread_history_projection_state WHERE thread_id=?1",[id],|r|Ok((r.get::<_,usize>(0)?,r.get::<_,usize>(1)?)))).is_ok_and(|end|end==(parsed.records,size))
        }
        Ok(Some((m, _))) => m == "legacy" && !parsed.paginated,
        Ok(None) => !parsed.paginated,
        Err(_) => false,
    }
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
fn command(agent: Agent, root: &Path, cwd: &str, exe: &Path, id: &str) -> Result<String> {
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
fn launch(cmd: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        crate::session_manager::terminal::launch_terminal("terminal", cmd, None, None).is_ok()
    }
    #[cfg(windows)]
    {
        use base64::{engine::general_purpose::STANDARD, Engine};
        use std::os::windows::process::CommandExt;
        let encoded = STANDARD.encode(
            cmd.encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>(),
        );
        std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NoExit", "-EncodedCommand", &encoded])
            .creation_flags(0x10)
            .spawn()
            .is_ok()
    }
    #[cfg(target_os = "linux")]
    {
        ["x-terminal-emulator", "gnome-terminal", "konsole"]
            .iter()
            .any(|term| {
                std::process::Command::new(term)
                    .args([
                        if *term == "gnome-terminal" {
                            "--"
                        } else {
                            "-e"
                        },
                        "sh",
                        "-c",
                        cmd,
                    ])
                    .spawn()
                    .is_ok()
            })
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
    let agent = a.reference.agent;
    let grant = Grant::acquire(agent)?;
    let home = store(&grant.root)?;
    let s = snapshot(&home, &grant.root, &a.reference)?;
    if s.revision != a.revision {
        return Err(STALE);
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
        s.file.id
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
                let latest = snapshot(&home, &grant.root, &a.reference)?;
                if latest.revision != s.revision
                    || !latest.parsed.complete
                    || target_home(a.target, &a.target_scope)? != root
                    || (a.target == Agent::Codex && provider(&root)? != prof)
                {
                    return Err(STALE);
                }
                safe_cwd(cwd)?;
                grant.finish(|| {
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
    grant.finish(|| Ok(()))?;
    let opened = a.open && launch(&cmd);
    Ok(Receipt {
        id,
        command: cmd,
        opened,
    })
}
