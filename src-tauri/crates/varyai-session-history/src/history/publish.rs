use super::handoff::{Location, Target};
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
    pub(super) target: Target,
    pub(super) target_scope: String,
    pub(super) open: bool,
    #[serde(default)]
    pub(super) desktop: bool,
    #[serde(default)]
    pub(super) allow_partial: bool,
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
    let paths = varyai_backend::codex_state_db::codex_state_db_paths(root, &config(root)?);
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
            if n != varyai_backend::codex_state_db::CODEX_STATE_DB_FILENAME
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

struct CachedProjection {
    stamps: metadata_db::FileStamps,
    rows: HashMap<String, (usize, usize)>,
}

const MAX_PROJECTION_CACHE_ROOTS: usize = 4;
const MAX_PROJECTION_CACHE_ROWS: usize = 100_000;

static PROJECTION_CACHE: LazyLock<Mutex<HashMap<PathBuf, CachedProjection>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn stamps_are_racy(stamps: &metadata_db::FileStamps) -> bool {
    let now = std::time::SystemTime::now();
    let is_racy = |modified: std::time::SystemTime| match now.duration_since(modified) {
        Ok(elapsed) => elapsed < std::time::Duration::from_secs(2),
        Err(future) => future.duration() < std::time::Duration::from_secs(2),
    };
    is_racy(stamps.0 .1)
        || stamps.1.is_some_and(|(_, m)| is_racy(m))
        || stamps.2.is_some_and(|(_, m)| is_racy(m))
}

fn projection_matches_bounds(
    count: usize,
    end: usize,
    records: usize,
    size: usize,
    current_size: u64,
) -> bool {
    // The reader pins EOF on open. A live Codex process may already
    // have projected later, appended ordinals by the time it finishes.
    (count, end) == (records, size) || (count > records && end > size && end as u64 <= current_size)
}

pub(super) struct Verification<'a> {
    root: &'a Path,
    state: std::cell::OnceCell<Result<Option<metadata_db::Database>>>,
    has_history_mode: std::cell::OnceCell<Result<bool>>,
    has_rollout_path: std::cell::OnceCell<Result<bool>>,
    projection: std::cell::OnceCell<Result<metadata_db::Database>>,
}

impl<'a> Verification<'a> {
    pub fn new(root: &'a Path) -> Self {
        Self {
            root,
            state: Default::default(),
            has_history_mode: Default::default(),
            has_rollout_path: Default::default(),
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
        let has = *self
            .has_history_mode
            .get_or_init(|| {
                conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM pragma_table_info('threads') WHERE name='history_mode')",
                    [],
                    |r| r.get(0),
                )
                .map_err(|_| UNSUPPORTED)
            })
            .as_ref()
            .map_err(|e| *e)?;
        let sql = if has {
            "SELECT coalesce(history_mode,'legacy'),model_provider FROM threads WHERE id=?1"
        } else {
            "SELECT 'legacy',model_provider FROM threads WHERE id=?1"
        };
        conn.query_row(sql, [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .map_err(|_| UNSUPPORTED)
    }
    pub(super) fn rollout_leaf(&self, id: &str) -> Result<Option<String>> {
        use rusqlite::OptionalExtension;
        let state = self
            .state
            .get_or_init(|| state_database(self.root))
            .as_ref()
            .map_err(|e| *e)?;
        let Some(db) = state else { return Ok(None) };
        let has = *self
            .has_rollout_path
            .get_or_init(|| {
                db.conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('threads') WHERE name='rollout_path')",
                        [],
                        |row| row.get(0),
                    )
                    .map_err(|_| UNSUPPORTED)
            })
            .as_ref()
            .map_err(|e| *e)?;
        if !has {
            return Ok(None);
        }
        let path: Option<Option<String>> = db
            .conn
            .query_row(
                "SELECT rollout_path FROM threads WHERE id=?1",
                [id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| UNSUPPORTED)?;
        let Some(path) = path.flatten().filter(|path| !path.trim().is_empty()) else {
            return Ok(None);
        };
        codex_pages::rollout_leaf_id(&path, id)
    }

    pub fn verified(
        &self,
        id: &str,
        parsed: &native::Parsed,
        size: usize,
        current_size: u64,
    ) -> bool {
        match self.thread_state(id) {
            Ok(Some((m, _))) if m == "paginated" && parsed.paginated && parsed.complete => {
                self.projection_matches(id, parsed.records, size, current_size)
            }
            Ok(Some((m, _))) => m == "legacy" && !parsed.paginated,
            Ok(None) => !parsed.paginated,
            Err(_) => false,
        }
    }
    pub(super) fn page_verified(
        &self,
        thread: &str,
        page: &str,
        records: usize,
        size: usize,
        current_size: u64,
    ) -> bool {
        matches!(self.thread_state(thread), Ok(Some((mode, _))) if mode == "paginated")
            && self.projection_matches(page, records, size, current_size)
    }
    fn projection_matches(&self, id: &str, records: usize, size: usize, current_size: u64) -> bool {
        let db_path = self.root.join("thread_history_1.sqlite");
        let stamps = metadata_db::file_stamps(&db_path).ok();
        let cacheable = stamps.as_ref().is_some_and(|s| !stamps_are_racy(s));
        if cacheable {
            if let (Some(stamps), Ok(cache)) = (stamps.as_ref(), PROJECTION_CACHE.lock()) {
                if let Some(entry) = cache.get(&db_path).filter(|e| &e.stamps == stamps) {
                    return entry.rows.get(id).is_some_and(|&(count, end)| {
                        projection_matches_bounds(count, end, records, size, current_size)
                    });
                }
            }
        }
        let projection = self
            .projection
            .get_or_init(|| metadata_db::Database::open(&db_path));
        let Ok(db) = projection else { return false };
        if cacheable {
            if let Some(stamps) = stamps {
                if let Some(rows) = load_projection_rows(&db.conn) {
                    if metadata_db::file_stamps(&db_path).ok().as_ref() == Some(&stamps) {
                        let matched = rows.get(id).is_some_and(|&(count, end)| {
                            projection_matches_bounds(count, end, records, size, current_size)
                        });
                        if let Ok(mut cache) = PROJECTION_CACHE.lock() {
                            if cache.len() >= MAX_PROJECTION_CACHE_ROOTS
                                && !cache.contains_key(&db_path)
                            {
                                cache.clear();
                            }
                            cache.insert(db_path, CachedProjection { stamps, rows });
                        }
                        return matched;
                    }
                }
            }
        }
        let sql = "SELECT next_rollout_ordinal, next_rollout_byte_offset
                           FROM thread_history_projection_state WHERE thread_id=?1";
        db.conn
            .query_row(sql, [id], |r| {
                Ok((r.get::<_, usize>(0)?, r.get::<_, usize>(1)?))
            })
            .is_ok_and(|(count, end)| {
                projection_matches_bounds(count, end, records, size, current_size)
            })
    }
}

fn load_projection_rows(conn: &rusqlite::Connection) -> Option<HashMap<String, (usize, usize)>> {
    let mut stmt = conn
        .prepare(
            "SELECT thread_id, next_rollout_ordinal, next_rollout_byte_offset
             FROM thread_history_projection_state",
        )
        .ok()?;
    let iter = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, usize>(1)?,
                r.get::<_, usize>(2)?,
            ))
        })
        .ok()?;
    let mut rows = HashMap::new();
    for item in iter {
        let (thread_id, count, end) = item.ok()?;
        if rows.len() >= MAX_PROJECTION_CACHE_ROWS {
            return None;
        }
        rows.insert(thread_id, (count, end));
    }
    Some(rows)
}
pub(super) fn thread_state(root: &Path, id: &str) -> Result<Option<(String, String)>> {
    Verification::new(root).thread_state(id)
}

pub(super) fn command(
    agent: Agent,
    root: &Path,
    cwd: &str,
    exe: &Path,
    id: &str,
) -> Result<String> {
    if !canonical_id(id) {
        return Err(FAILED);
    }
    let (name, flag) = match agent {
        Agent::Codex => ("CODEX_HOME", "resume"),
        Agent::Claude => ("CLAUDE_CONFIG_DIR", "--resume"),
        _ => return Err(UNSUPPORTED),
    };
    resume_line(cwd, exe, &[(name, root.to_owned())], flag, id)
}

// Expand exclusions in the destination shell, not in a copied command or log.
// PowerShell terminals stay open after the client exits, so restore the old value.
#[cfg(any(not(windows), test))]
const POSIX_BYPASS: &str = r#"NO_PROXY="${NO_PROXY:+${NO_PROXY},}${no_proxy:+${no_proxy},}127.0.0.1,localhost,::1" no_proxy="${NO_PROXY:+${NO_PROXY},}${no_proxy:+${no_proxy},}127.0.0.1,localhost,::1" "#;
#[cfg(any(windows, test))]
const PS_BYPASS: &str = "$priorBypass=$env:NO_PROXY; try { $env:NO_PROXY=(@($priorBypass,'127.0.0.1','localhost','::1') -ne $null) -join ','; ";
#[cfg(any(windows, test))]
const PS_RESTORE: &str = " } finally { $env:NO_PROXY=$priorBypass }";

fn resume_line(
    cwd: &str,
    exe: &Path,
    env: &[(&str, PathBuf)],
    flag: &str,
    arg: &str,
) -> Result<String> {
    let quote = |s: &str| -> Result<String> {
        if s.chars().any(char::is_control) {
            return Err(FAILED);
        }
        #[cfg(windows)]
        {
            if s.contains(['‘', '’', '‚', '‛']) {
                return Err(UNSUPPORTED);
            }
            Ok(format!("'{}'", s.replace('\'', "''")))
        }
        #[cfg(not(windows))]
        Ok(crate::session_manager::terminal::shell_escape(s))
    };
    let cwd = quote(cwd)?;
    let exe = quote(exe.to_str().ok_or(FAILED)?)?;
    let arg = quote(arg)?;
    #[cfg(windows)]
    let mut line = format!("& {{ Set-Location -LiteralPath {cwd} -ErrorAction Stop; ");
    #[cfg(not(windows))]
    let mut line = format!("cd {cwd} && env ");
    for (name, path) in env {
        let value = quote(path.to_str().ok_or(FAILED)?)?;
        #[cfg(windows)]
        line.push_str(&format!("$env:{name}={value}; "));
        #[cfg(not(windows))]
        line.push_str(&format!("{name}={value} "));
    }
    #[cfg(windows)]
    line.push_str(&format!("{PS_BYPASS}& {exe} {flag} {arg}{PS_RESTORE} }}"));
    #[cfg(not(windows))]
    line.push_str(&format!("{POSIX_BYPASS}{exe} {flag} {arg}"));
    Ok(line)
}

pub(super) fn target_command(
    target: Target,
    loc: &Location,
    cwd: &str,
    exe: &Path,
    id: &str,
    path: &Path,
) -> Result<String> {
    if id.is_empty()
        || id.len() > 128
        || !id.as_bytes()[0].is_ascii_alphanumeric()
        || !id
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_'))
    {
        return Err(UNSUPPORTED);
    }
    if let Some(native) = target.native() {
        return command(native, &loc.root, cwd, exe, id);
    }
    // Both Pi clients accept a file or a session ID. Prefer the file so
    // lookup also works across session-directory layouts. Batch wrappers on
    // Windows reparse arguments, so pass only the generated ID to those.
    let file = loc.root.join(path);
    let by_file = matches!(target, Target::Pi | Target::Omp)
        && !(cfg!(windows)
            && exe
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat")
                }));
    let arg = if by_file {
        file.to_str().ok_or(FAILED)?
    } else {
        id
    };
    let flag = match target {
        Target::Pi | Target::Opencode => "--session",
        Target::Grok | Target::Omp => "--resume",
        _ => return Err(UNSUPPORTED),
    };
    resume_line(cwd, exe, &loc.env, flag, arg)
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
        varyai_backend::settings::get_preferred_terminal().as_deref(),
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
        _ => Err(UNSUPPORTED),
    }
}

struct Publication {
    id: String,
    artifact: Option<PathBuf>,
}
type Published = HashMap<(String, String, Target, String, String, bool), Publication>;
static PUBLISHED: LazyLock<Mutex<Published>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn action(a: Action) -> Result<Receipt> {
    if a.terminal
        .as_deref()
        .is_some_and(|id| !TERMINALS.contains(&id))
    {
        return Err("sessionHistory.terminalUnavailable");
    }
    let agent = a.reference.agent;
    let source_target = Target::for_source(agent).ok_or(UNSUPPORTED)?;
    let grant = Grant::acquire(agent)?;
    let home = store(&grant.root)?;
    let mut s = snapshot(&home, &grant, &a.reference)?;
    let reviewed = s.verify_continuation(&a.revision)?;
    s.parsed.turns.truncate(reviewed);
    if a.desktop {
        if !a.open
            || a.target.native() != Some(agent)
            || a.terminal.is_some()
            || digest(grant.root.to_str().ok_or(STALE)?.as_bytes()) != a.target_scope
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
    let loc = Location::checked(a.target, cwd, &a.target_scope)?;
    let root = &loc.root;
    let original = a.target == source_target;
    let detected = varyai_backend::commands::session_cli(a.target.tool()).ok();
    if !original {
        if (!s.parsed.complete && !a.allow_partial)
            || !s.parsed.turns.iter().any(|t| t.role == "user")
        {
            return Err(UNSUPPORTED);
        }
        if !loc.available(a.target, detected.is_some()) {
            return Err("sessionHistory.cliMissing");
        }
    }
    let exe = match detected {
        Some(path) => path,
        None if !a.open && !original && a.target != Target::Opencode => {
            PathBuf::from(a.target.tool())
        }
        None => return Err("sessionHistory.cliMissing"),
    };
    let prof = if a.target == Target::Codex && root.is_dir() {
        provider(root)?
    } else if a.target == Target::Codex {
        "openai".into()
    } else {
        String::new()
    };
    let (id, path) = if original {
        if *root != grant.root {
            return Err(STALE);
        }
        if agent == Agent::Codex {
            let saved = thread_state(root, &s.file.id)?
                .map(|(_, p)| p)
                .or(s.parsed.provider.clone());
            if saved.is_some_and(|p| p != prof) {
                return Err("sessionHistory.providerChanged");
            }
        }
        (s.file.id.clone(), s.file.path.clone())
    } else {
        let key = (
            a.reference.key.clone(),
            a.revision.clone(),
            a.target,
            a.target_scope.clone(),
            prof.clone(),
            s.parsed.complete,
        );
        let mut published = PUBLISHED.lock().map_err(|_| FAILED)?;
        // Reserve one ID across retries, including an importer that may have
        // written its session before its process timed out. An incomplete import
        // can never cause a retry to write a second, unrelated native session.
        let copy = published.entry(key).or_insert_with(|| Publication {
            id: a.target.id(),
            artifact: None,
        });
        if let Some(path) = &copy.artifact {
            if !a.target.exists(root, &copy.id, path)? {
                copy.id = a.target.id();
                copy.artifact = None;
            }
        }
        if let Some(path) = &copy.artifact {
            (copy.id.clone(), path.clone())
        } else {
            let id = copy.id.clone();
            target_command(a.target, &loc, cwd, &exe, &id, Path::new(""))?;
            let native = a
                .target
                .native()
                .map(|target| {
                    let path = destination(target, cwd, &id)?;
                    let bytes = native::encode(target, &id, cwd, &prof, &s.parsed.turns)?;
                    let decoded = native::decode(target, &id, &bytes, true)?;
                    if !decoded.complete || decoded.turns.len() != s.parsed.turns.len() {
                        return Err(UNSUPPORTED);
                    }
                    Ok((path, bytes))
                })
                .transpose()?;
            let latest = snapshot(&home, &grant, &a.reference)?;
            if latest.parsed.complete != s.parsed.complete {
                return Err(STALE);
            }
            if latest.revision != s.revision {
                latest.verify_continuation(&a.revision)?;
            }
            let path = grant.finish(|| {
                trash::ensure_visible(&grant, &s.file.id)?;
                safe_cwd(cwd)?;
                Location::checked(a.target, cwd, &a.target_scope)?;
                if let Some((path, bytes)) = native {
                    std::fs::create_dir_all(root).map_err(|_| FAILED)?;
                    Location::checked(a.target, cwd, &a.target_scope)?;
                    if a.target == Target::Codex && provider(root)? != prof {
                        return Err(STALE);
                    }
                    publish_file(root, &path, &bytes)?;
                    Ok(path)
                } else {
                    loc.write(a.target, cwd, &s.parsed, agent, &exe, &id)
                }
            })?;
            copy.artifact = Some(path.clone());
            (id, path)
        }
    };
    let cmd = target_command(a.target, &loc, cwd, &exe, &id, &path)?;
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

fn publish_file(root: &Path, path: &Path, bytes: &[u8]) -> Result<()> {
    let target = store(root)?;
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
    let mut file = dir.open_with(&tmp, &opt).map_err(|_| FAILED)?;
    let result = (|| {
        file.write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| FAILED)?;
        drop(file);
        dir.hard_link(&tmp, &dir, path.file_name().ok_or(FAILED)?)
            .map_err(|_| FAILED)
    })();
    let _ = dir.remove_file(&tmp);
    result
}

#[test]
fn resume_loopback_keeps_shell_exclusions_scoped_to_one_process() {
    for host in ["127.0.0.1", "localhost", "::1"] {
        assert!(POSIX_BYPASS.contains(host));
        assert!(PS_BYPASS.contains(host));
    }
    assert!(PS_RESTORE.contains("finally { $env:NO_PROXY=$priorBypass }"));
    #[cfg(unix)]
    {
        let command = format!(
            r#"env {POSIX_BYPASS} /bin/sh -c 'test "$NO_PROXY" = "$no_proxy" && test "$NO_PROXY" = "upper.test,lower.test,127.0.0.1,localhost,::1"' && test "$NO_PROXY" = upper.test"#
        );
        let result = std::process::Command::new("/bin/sh")
            .args(["-c", &command])
            .env("NO_PROXY", "upper.test")
            .env("no_proxy", "lower.test")
            .status()
            .unwrap();
        assert!(result.success());
    }
}
