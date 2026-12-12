//! OpenCode owns its SQLite store. Hand its CLI a private export in the schema
//! of the installed major version, then verify the receipt and the indexed session ID.
use super::super::{shell, Agent, Result, Turn, FAILED, STALE, UNSUPPORTED};
use chrono::{DateTime, Utc};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::{json, Value};
use std::{
    ffi::OsStr,
    fs,
    io::{BufWriter, Read, Seek, Write},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(super) fn valid_id(id: &str) -> bool {
    id.strip_prefix("ses_")
        .is_some_and(|s| s.len() == 26 && s.bytes().all(|c| c.is_ascii_alphanumeric()))
}

fn database_artifact(root: &Path, configured: &Path) -> Result<PathBuf> {
    if configured == Path::new(":memory:")
        || configured.components().any(|c| c == Component::ParentDir)
    {
        return Err(UNSUPPORTED);
    }
    let path = root.join(configured);
    let filename = path.file_name().ok_or(UNSUPPORTED)?;
    if filename
        .to_str()
        .is_none_or(|s| s.chars().any(char::is_control) || (cfg!(windows) && s.contains(':')))
    {
        return Err(UNSUPPORTED);
    }
    let parent = super::local_dir(path.parent().ok_or(UNSUPPORTED)?)?;
    let path = parent.join(filename);
    let root = super::local_dir(root)?;
    let artifact = match path.strip_prefix(&root) {
        Ok(relative) => relative,
        Err(_) if configured.is_absolute() => path.as_path(),
        Err(_) => return Err(UNSUPPORTED),
    };
    for suffix in ["", "-wal", "-journal", "-shm"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        match fs::symlink_metadata(name) {
            Ok(meta) if meta.is_file() => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            _ => return Err(UNSUPPORTED),
        }
    }
    Ok(artifact.to_owned())
}

pub(in crate::session_manager::history) fn database(root: &Path) -> Result<PathBuf> {
    let configured = std::env::var_os("OPENCODE_DB").filter(|p| !p.is_empty());
    database_artifact(
        root,
        Path::new(configured.as_deref().unwrap_or(OsStr::new("opencode.db"))),
    )
}

fn private_dir() -> Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    builder.prefix("vary-opencode-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    builder.tempdir().map_err(|_| FAILED)
}

const DB_BUSY: &str = "sessionHistory.openCodeBusy";

pub(in crate::session_manager::history) fn db_error(err: rusqlite::Error) -> &'static str {
    use rusqlite::ErrorCode::{DatabaseBusy, DatabaseLocked};
    match err.sqlite_error_code() {
        Some(DatabaseBusy | DatabaseLocked) => DB_BUSY,
        _ => FAILED,
    }
}

pub(in crate::session_manager::history) fn open_readonly(path: &Path) -> Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let db = Connection::open_with_flags(path, flags).map_err(db_error)?;
    db.busy_timeout(Duration::from_millis(250))
        .map_err(db_error)?;
    Ok(db)
}

fn contains(path: &Path, id: &str) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Ok(m) if m.is_file() => (),
        _ => return Err(FAILED),
    }
    // Keep native locking and WAL visibility. Only schema metadata and the
    // target ID's index entry are needed, even for multi-gigabyte stores.
    let mut db = open_readonly(path)?;
    db.progress_handler(10_000, Some(|| true));
    let tx = db.transaction().map_err(db_error)?;
    let v2: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='session_v2')",
            [],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    let table = if v2 { "session_v2" } else { "session" };
    let sql = format!("SELECT 1 FROM {table} WHERE id = ?1 LIMIT 1");
    let plan: String = tx
        .query_row(&format!("EXPLAIN QUERY PLAN {sql}"), [id], |r| r.get(3))
        .map_err(db_error)?;
    if !plan.starts_with("SEARCH ") || !plan.contains("(id=?)") {
        return Err(UNSUPPORTED);
    }
    tx.query_row(&sql, [id], |_| Ok(()))
        .optional()
        .map(|row| row.is_some())
        .map_err(db_error)
}

pub(super) fn exists(root: &Path, id: &str, artifact: &Path) -> Result<bool> {
    if !valid_id(id) || database(root)? != artifact {
        return Err(STALE);
    }
    contains(&super::local_dir(root)?.join(artifact), id)
}

fn model_ref(raw: &str) -> Result<Value> {
    let (provider, model) = raw.split_once('/').ok_or(MODEL_REQUIRED)?;
    if [provider, model].iter().any(|part| {
        part.trim().is_empty() || part.contains(['{', '}']) || part.chars().any(char::is_control)
    }) {
        return Err(MODEL_REQUIRED);
    }
    Ok(json!({"providerID":provider, "modelID":model}))
}

fn settings(path: &Path) -> Result<Value> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Value::Null),
        Err(_) => return Err(FAILED),
    };
    if !meta.is_file() {
        return Err(UNSUPPORTED);
    }
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let f = opts.open(path).map_err(|_| FAILED)?;
    if !f.metadata().is_ok_and(|m| m.is_file()) {
        return Err(UNSUPPORTED);
    }
    let mut raw = String::new();
    f.take(4 * 1024 * 1024 + 1)
        .read_to_string(&mut raw)
        .map_err(|_| FAILED)?;
    if raw.len() > 4 * 1024 * 1024 {
        return Err(UNSUPPORTED);
    }
    json5::from_str(&raw).map_err(|_| UNSUPPORTED)
}

const CONFIG_INVALID: &str = "sessionHistory.openCodeConfigInvalid";
const MODEL_REQUIRED: &str = "sessionHistory.openCodeModelRequired";

// UserMessage.model is required on 1.x and becomes the next prompt's default.
// Read only declarative selections. Never import plugins, interpolate settings,
// or copy provider credentials into the handoff.
fn preferred_model(cwd: &Path, mut cli: Command) -> Result<Value> {
    let env_path = super::env_path;
    let mut files = vec![];
    let mut add_dir = |d: &Path| files.extend([d.join("opencode.jsonc"), d.join("opencode.json")]);
    if let Some(d) = env_path("OPENCODE_CONFIG_DIR") {
        add_dir(&d);
    }
    if !matches!(
        std::env::var("OPENCODE_DISABLE_PROJECT_CONFIG").as_deref(),
        Ok("1" | "true")
    ) {
        let dirs: Vec<_> = cwd
            .ancestors()
            .scan(false, |ended, dir| {
                if *ended {
                    return None;
                }
                *ended = dir.join(".git").exists();
                Some(dir)
            })
            .collect();
        for dir in &dirs {
            add_dir(&dir.join(".opencode"));
        }
        for dir in dirs {
            add_dir(dir);
        }
    }
    files.extend(env_path("OPENCODE_CONFIG"));
    let config = env_path("XDG_CONFIG_HOME")
        .map(|p| p.join("opencode"))
        .unwrap_or_else(crate::opencode_config::get_opencode_dir);
    files.extend(["opencode.jsonc", "opencode.json", "config.json"].map(|name| config.join(name)));
    let inline = std::env::var("OPENCODE_CONFIG_CONTENT")
        .ok()
        .map(|raw| json5::from_str(&raw).map_err(|_| CONFIG_INVALID))
        .transpose()?;
    let mut catalog = json!({});
    for config in inline
        .into_iter()
        .map(Ok)
        .chain(files.iter().map(|p| settings(p)))
    {
        let config = config.map_err(|_| CONFIG_INVALID)?;
        if let Some(model) = config.get("model") {
            return model_ref(model.as_str().ok_or(MODEL_REQUIRED)?);
        }
        // Pass just availability filters and explicitly registered model names to
        // the offline catalog probe. The probe never loads the target's SDK or keys.
        for key in ["enabled_providers", "disabled_providers"] {
            if catalog.get(key).is_none() && config.get(key).is_some() {
                catalog[key] = config[key].clone();
            }
        }
        if let Some(providers) = config["provider"].as_object() {
            for (pid, provider) in providers {
                let out = &mut catalog["provider"][pid];
                if let Some(models) = provider["models"].as_object() {
                    for mid in models.keys() {
                        out["models"][mid] = json!({"name":mid});
                    }
                }
                for key in ["whitelist", "blacklist"] {
                    if out.get(key).is_none() && provider.get(key).is_some() {
                        out[key] = provider[key].clone();
                    }
                }
                out["name"] = json!(pid);
            }
        }
    }
    let state = env_path("XDG_STATE_HOME")
        .unwrap_or_else(|| crate::config::get_home_dir().join(".local/state"));
    let state = settings(&state.join("opencode/model.json")).map_err(|_| CONFIG_INVALID)?;
    // Models is the installed CLI's catalog-only command. An in-memory DB keeps
    // the probe from migrating or locking the destination DB ahead of its import.
    cli.arg("models")
        .env("OPENCODE_DB", ":memory:")
        .env("OPENCODE_CONFIG_CONTENT", catalog.to_string());
    let listed = run(cli, Duration::from_secs(10), false)?;
    let entries: Vec<_> = listed
        .lines()
        .filter_map(|s| s.trim().split_once('/'))
        .collect();
    for recent in state["recent"].as_array().into_iter().flatten() {
        if let (Some(pid), Some(mid)) = (recent["providerID"].as_str(), recent["modelID"].as_str())
        {
            if entries.contains(&(pid, mid)) {
                return model_ref(&format!("{pid}/{mid}"));
            }
        }
    }
    let configured = catalog["provider"].as_object();
    let mut eligible = entries
        .into_iter()
        .filter(|(p, _)| configured.is_none_or(|m| m.is_empty() || m.contains_key(*p)));
    let (provider, first) = eligible.next().ok_or(MODEL_REQUIRED)?;
    // Without an explicit selection, never guess between providers. For a
    // single provider OpenCode 1.x ranks model IDs in Provider.defaultModel.
    let mut choices = vec![first];
    for (p, model) in eligible {
        if p != provider {
            return Err(MODEL_REQUIRED);
        }
        choices.push(model);
    }
    let rank = |id: &str| {
        ["gpt-5", "claude-sonnet-4", "big-pickle", "gemini-3-pro"]
            .iter()
            .position(|s| id.contains(s))
    };
    choices.sort_by_key(|id| (rank(id), id.contains("latest"), *id));
    let chosen = choices.last().ok_or(MODEL_REQUIRED)?;
    model_ref(&format!("{provider}/{chosen}"))
}

fn timestamp(raw: &str, fallback: i64) -> i64 {
    DateTime::parse_from_rfc3339(raw)
        .map(|t| t.timestamp_millis())
        .unwrap_or(fallback)
        .max(0)
}

// OpenCode sorts equal-time messages and a message's parts by their native IDs.
fn next_id(prefix: &str, at: i64, sequence: &mut u64) -> String {
    *sequence = (*sequence + 1).max(((at as u64) << 12) & 0xffff_ffff_ffff);
    let random = Uuid::new_v4().simple().to_string();
    format!("{prefix}_{sequence:012x}{}", &random[..14])
}

fn supported_version(output: &str) -> Result<&str> {
    let version = output
        .trim()
        .strip_prefix("opencode ")
        .unwrap_or(output.trim());
    let version = version.strip_prefix('v').unwrap_or(version);
    let mut parts = version.split('.');
    if !matches!(parts.next(), Some("1" | "2"))
        || parts
            .next()
            .is_none_or(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
        || parts.next().is_none()
        || version.chars().any(char::is_whitespace)
    {
        return Err("sessionHistory.openCodeVersionUnsupported");
    }
    Ok(version)
}

fn export(
    version: &str,
    cwd: &str,
    title: &str,
    source: Agent,
    turns: &[Turn],
    id: &str,
    user_model: &Value,
) -> Result<Value> {
    let v1 = match version.split('.').next() {
        Some("1") => true,
        Some("2") => false,
        _ => return Err("sessionHistory.openCodeVersionUnsupported"),
    };
    let provider = source.gateway_id();
    let tokens = json!({"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}});
    let first = turns.first().ok_or(UNSUPPORTED)?;
    let created = timestamp(&first.at, Utc::now().timestamp_millis());
    let mut at = created;
    let mut updated = at;
    let mut sequence = 0;
    let mut parent = None;
    let mut messages = vec![];
    // A 1.x assistant needs a real preceding user message as its parent. A transcript
    // can begin with assistant history. An empty envelope adds no words to the carry.
    let empty = Turn::text("user", "", &first.at);
    let opening = (v1 && first.role != "user").then_some(shell::Item::Message(&empty));
    for item in opening.into_iter().chain(shell::ordered(turns)) {
        let raw_time = match &item {
            shell::Item::Message(t) => &t.at,
            shell::Item::Shell(s) => s.at,
        };
        at = at.max(timestamp(raw_time, at));
        let mid = next_id("msg", at, &mut sequence);
        let mut content = vec![];
        let mut files = vec![];
        let mut user = false;
        let mut text = "";
        let mut end = at;
        let mut finish = "stop";
        match item {
            shell::Item::Message(t) => {
                user = match t.role.as_str() {
                    "user" => true,
                    "assistant" if t.images.is_empty() => false,
                    _ => return Err(UNSUPPORTED),
                };
                text = &t.text;
                if !text.is_empty() {
                    content.push(json!({"type":"text","text":text}));
                }
                for (index, url) in t.images.iter().enumerate() {
                    let (mime, data) = url
                        .strip_prefix("data:")
                        .and_then(|s| s.split_once(";base64,"))
                        .ok_or(UNSUPPORTED)?;
                    let ext = mime.strip_prefix("image/").ok_or(UNSUPPORTED)?;
                    let name = format!("image-{}.{ext}", index + 1);
                    if v1 {
                        content.push(json!({"type":"file","mime":mime,"filename":name,"url":url}));
                    } else {
                        files.push(
                            json!({"mime":mime,"data":data,"name":name,"source":{"type":"inline"}}),
                        );
                    }
                }
            }
            shell::Item::Shell(s) => {
                end = at.max(timestamp(s.finished, at));
                finish = "tool-calls";
                let input = json!({"command":s.command,"workdir":if s.workdir.is_empty() {cwd} else {s.workdir}});
                let call = format!("call_{}", Uuid::new_v4().simple());
                let tool = if v1 {
                    let mut state = if s.failed {
                        json!({"status":"error","error":s.text})
                    } else {
                        json!({"status":"completed","title":"Bash","output":s.text,"metadata":{}})
                    };
                    state["time"] = json!({"start":at,"end":end});
                    state["input"] = input;
                    json!({"type":"tool","tool":"bash","callID":call,"state":state})
                } else {
                    let mut state = if s.failed {
                        json!({"status":"error","error":{"type":"tool.execution","message":s.text}})
                    } else {
                        json!({"status":"completed","content":[{"type":"text","text":s.text}]})
                    };
                    state["input"] = input;
                    json!({"type":"tool","name":"shell","id":call,"state":state,"time":{"created":at,"completed":end}})
                };
                content.push(tool);
            }
        }
        updated = updated.max(end);
        let msg = if v1 {
            let mut info = if user {
                parent = Some(mid.clone());
                json!({"role":"user","time":{"created":at},"model":user_model})
            } else {
                json!({"role":"assistant","time":{"created":at,"completed":end},"parentID":parent.as_ref().ok_or(UNSUPPORTED)?,
                    "mode":"build","modelID":"carried","providerID":provider,"path":{"cwd":cwd,"root":cwd},
                    "cost":0,"tokens":tokens,"finish":finish})
            };
            info["agent"] = json!("build");
            info["id"] = json!(mid);
            info["sessionID"] = json!(id);
            for part in &mut content {
                part["id"] = json!(next_id("prt", at, &mut sequence));
                part["messageID"] = json!(mid);
                part["sessionID"] = json!(id);
            }
            json!({"info":info,"parts":content})
        } else if user {
            let mut msg = json!({"type":"user","id":mid,"time":{"created":at},"text":text});
            if !files.is_empty() {
                msg["files"] = json!(files);
            }
            msg
        } else {
            json!({"type":"assistant","id":mid,"time":{"created":at,"completed":end},"agent":"build",
                "model":{"providerID":provider,"id":"carried"},"content":content,"finish":finish})
        };
        messages.push(msg);
    }
    let mut info = json!({"id":id,"title":if title.trim().is_empty() {"Carried over"} else {title},
        "projectID":"global","cost":0,"tokens":tokens,"time":{"created":created,"updated":updated}});
    if v1 {
        info["directory"] = json!(cwd);
        info["version"] = json!(version);
        info["slug"] = json!(id);
    } else {
        info["location"] = json!({"directory":cwd});
    }
    Ok(json!({"info":info,"messages":messages}))
}

#[cfg(any(windows, test))]
const CLI_UNSUPPORTED: &str = "sessionHistory.openCodeLauncherUnsupported";

#[cfg(any(windows, test))]
fn windows_executable(
    exe: &Path,
    node_runtime: impl FnOnce() -> Option<PathBuf>,
) -> Result<Command> {
    let ext = exe.extension().and_then(OsStr::to_str).unwrap_or("");
    let cmd = if ext.eq_ignore_ascii_case("exe") {
        Command::new(exe)
    } else if ext.eq_ignore_ascii_case("cmd")
        && exe
            .file_stem()
            .is_some_and(|s| s.eq_ignore_ascii_case("opencode"))
    {
        // Bypass npm's batch interpreter so arguments reach either official
        // package entry point literally, including paths with shell metacharacters.
        let dir = exe.parent().ok_or(CLI_UNSUPPORTED)?;
        let modules = if dir.ends_with(".bin") {
            dir.parent().ok_or(CLI_UNSUPPORTED)?.to_owned()
        } else {
            dir.join("node_modules")
        };
        let bin = modules.join("opencode-ai").join("bin");
        let native = bin.join("opencode.exe");
        if native.is_file() {
            return Ok(Command::new(native));
        }
        let js = bin.join("opencode");
        if !js.is_file() {
            return Err(CLI_UNSUPPORTED);
        }
        let sibling = dir.join("node.exe");
        let node = if sibling.is_file() {
            sibling
        } else {
            node_runtime().ok_or(CLI_UNSUPPORTED)?
        };
        let mut cmd = Command::new(node);
        cmd.arg(js);
        cmd
    } else {
        return Err(CLI_UNSUPPORTED);
    };
    Ok(cmd)
}

fn command(
    exe: &Path,
    root: &Path,
    artifact: &Path,
    cwd: &Path,
    private: &Path,
) -> Result<Command> {
    if !exe.is_absolute() || root.file_name() != Some(OsStr::new("opencode")) {
        return Err(UNSUPPORTED);
    }
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let mut cmd = windows_executable(exe, crate::commands::reward_node_runtime)?;
        cmd.creation_flags(0x08000000);
        cmd
    };
    #[cfg(not(windows))]
    let mut cmd = Command::new(exe);
    cmd.env_clear();
    for key in ["PATH", "SystemRoot", "WINDIR", "PATHEXT", "COMSPEC"] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    cmd.current_dir(cwd)
        .stdin(Stdio::null())
        .env("HOME", private)
        .env("USERPROFILE", private)
        .env("XDG_CONFIG_HOME", private.join("config"))
        .env("XDG_STATE_HOME", private.join("state"))
        .env("XDG_CACHE_HOME", private.join("cache"))
        .env("XDG_DATA_HOME", root.parent().ok_or(UNSUPPORTED)?)
        .env("APPDATA", private.join("config"))
        .env("LOCALAPPDATA", private.join("cache"))
        .env("TMPDIR", private)
        .env("TEMP", private)
        .env("TMP", private)
        .env("OPENCODE_DB", root.join(artifact))
        .env("OPENCODE_PURE", "1")
        .env("OPENCODE_DISABLE_PROJECT_CONFIG", "1")
        .env("OPENCODE_DISABLE_MODELS_FETCH", "1")
        .env("OPENCODE_DISABLE_AUTOUPDATE", "1")
        .env("NO_COLOR", "1");
    Ok(cmd)
}

fn run(mut cmd: Command, timeout: Duration, combined: bool) -> Result<String> {
    let mut capture = tempfile::tempfile().map_err(|_| FAILED)?;
    let output = || capture.try_clone().map(Stdio::from).map_err(|_| FAILED);
    cmd.stdout(output()?)
        .stderr(if combined { output()? } else { Stdio::null() });
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let start = Instant::now();
    let mut child = cmd.spawn().map_err(|_| FAILED)?;
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => break,
            Ok(Some(_)) => return Err(FAILED),
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                #[cfg(unix)]
                // SAFETY: this child was spawned in a dedicated process group with its PID as PGID.
                unsafe {
                    libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL);
                }
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    if let Some(system) = std::env::var_os("SystemRoot") {
                        let _ = Command::new(Path::new(&system).join("System32/taskkill.exe"))
                            .args(["/T", "/F", "/PID", &child.id().to_string()])
                            .creation_flags(0x08000000)
                            .stdout(Stdio::null())
                            .stderr(Stdio::null())
                            .status();
                    }
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err(FAILED);
            }
        }
    }
    capture.rewind().map_err(|_| FAILED)?;
    let mut result = String::new();
    capture
        .take(65537)
        .read_to_string(&mut result)
        .map_err(|_| FAILED)?;
    if result.len() > 65536 {
        return Err(FAILED);
    }
    Ok(result)
}

fn acknowledged(output: &str, id: &str) -> bool {
    static COLOR: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\x1b\[[0-9;]*m").expect("constant ANSI color pattern")
    });
    let plain = COLOR.replace_all(output, "");
    let mut receipts = plain
        .lines()
        .filter_map(|line| line.trim().strip_prefix("Imported session:").map(str::trim));
    receipts.next() == Some(id) && receipts.next().is_none()
}

pub(super) fn write(
    root: &Path,
    cwd: &str,
    title: &str,
    source: Agent,
    turns: &[Turn],
    exe: &Path,
    id: &str,
) -> Result<PathBuf> {
    if !valid_id(id) {
        return Err(UNSUPPORTED);
    }
    let artifact = database(root)?;
    let db = super::local_dir(root)?.join(&artifact);
    if contains(&db, id)? {
        return Err("sessionHistory.duplicate");
    }
    let temp = private_dir()?;
    let cwd_path = super::super::safe_cwd(cwd)?;
    let cmd = || command(exe, root, &artifact, cwd_path, temp.path());
    let mut probe = cmd()?;
    probe.arg("--version");
    let version = run(probe, Duration::from_secs(10), false)?;
    let version = supported_version(&version)?;
    let model = if version.starts_with("1.") {
        preferred_model(cwd_path, cmd()?)?
    } else {
        Value::Null
    };
    let doc = export(version, cwd, title, source, turns, id, &model)?;
    let transfer = temp.path().join("transfer.json");
    {
        let mut writer = BufWriter::new(fs::File::create_new(&transfer).map_err(|_| FAILED)?);
        serde_json::to_writer(&mut writer, &doc).map_err(|_| FAILED)?;
        writer.flush().map_err(|_| FAILED)?;
    }
    let mut import = cmd()?;
    if version.starts_with("2.") {
        import.args(["session", "import", "--standalone", "--directory", cwd]);
    } else {
        import.arg("import");
    }
    import.arg(transfer);
    let receipt = run(import, Duration::from_secs(120), true)?;
    // A matching success receipt commits this ID. A temporarily busy reader
    // must not turn an acknowledged native import into a second import.
    if !acknowledged(&receipt, id) {
        return Err(FAILED);
    }
    Ok(artifact)
}

#[cfg(test)]
mod tests {
    use super::super::super::native;
    use super::*;

    const ID: &str = "ses_0123456789abcdefABCDEFGHIJ";
    const IMAGE: &str = "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==";

    #[test]
    fn installed_version_banner_selects_the_native_import_schema() {
        for (banner, expected) in [
            ("1.19.5\n", "1.19.5"),
            ("opencode v2.3.2\n", "2.3.2"),
            ("v2.0.18", "2.0.18"),
        ] {
            assert_eq!(supported_version(banner), Ok(expected));
        }
        for banner in ["3.0.0", "unknown", "opencode v2.3.2 extra", "2..3"] {
            assert!(supported_version(banner).is_err());
        }
    }

    fn fixture(source: Agent, cwd: &str) -> Vec<Turn> {
        let mut user = Turn::text("user", "Fixture prompt", "2026-01-01T00:00:00Z");
        user.images.push(IMAGE.into());
        let mut turns = vec![user];
        for (i, failed) in [false, true].into_iter().enumerate() {
            for part in [
                shell::Part::Call {
                    command: "echo fixture".into(),
                    workdir: cwd.into(),
                },
                shell::Part::Output {
                    text: "Fixture result".into(),
                    failed,
                },
            ] {
                let mut turn = Turn::text("assistant", "Fixture fallback", "");
                turn.tool = Some(shell::Record {
                    id: i.to_string(),
                    part: Some(part),
                });
                turns.push(turn);
            }
        }
        turns.push(Turn::text("assistant", "Fixture reply", ""));
        let source_id = uuid::Uuid::new_v4().to_string();
        let bytes = native::encode(source, &source_id, cwd, "fixture", &turns).unwrap();
        let parsed = native::decode(source, &source_id, &bytes, true).unwrap();
        assert!(parsed.complete);
        parsed.turns
    }

    #[test]
    fn magpie_v2_transfer_preserves_both_native_sources() {
        for source in [Agent::Codex, Agent::Claude] {
            let doc = export(
                "2.0.0",
                "/fixture",
                "",
                source,
                &fixture(source, "/fixture"),
                ID,
                &Value::Null,
            )
            .unwrap();
            assert_eq!(doc["info"]["id"], ID);
            assert_eq!(doc["info"]["location"]["directory"], "/fixture");
            assert!(doc["info"].get("model").is_none());
            let msgs = doc["messages"].as_array().unwrap();
            assert_eq!(msgs.len(), 4);
            assert!(msgs
                .windows(2)
                .all(|w| w[0]["id"].as_str().unwrap() < w[1]["id"].as_str().unwrap()));
            assert_eq!(msgs[0]["files"][0]["source"]["type"], "inline");
            assert_eq!(
                msgs[0]["files"][0]["data"],
                IMAGE.split_once(',').unwrap().1
            );
            assert_eq!(msgs[1]["content"][0]["name"], "shell");
            assert_eq!(
                msgs[1]["content"][0]["state"]["input"]["workdir"],
                "/fixture"
            );
            assert_eq!(
                msgs[1]["content"][0]["state"]["content"][0]["text"],
                "Fixture result"
            );
            assert_eq!(
                msgs[2]["content"][0]["state"]["error"]["message"],
                "Fixture result"
            );
            assert_eq!(msgs[3]["content"][0]["text"], "Fixture reply");
        }
    }

    #[test]
    fn historical_assistant_uses_the_source_gateway_id() {
        let turns = [
            Turn::text("user", "fixture", ""),
            Turn::text("assistant", "reply", ""),
        ];
        for source in Agent::ALL {
            let v1 = export(
                "1.19.5",
                "/fixture",
                "",
                source,
                &turns,
                ID,
                &json!({"providerID":"target","modelID":"model"}),
            )
            .unwrap();
            assert_eq!(v1["messages"][1]["info"]["providerID"], source.gateway_id());
            let v2 = export("2.0.18", "/fixture", "", source, &turns, ID, &Value::Null).unwrap();
            assert_eq!(
                v2["messages"][1]["model"]["providerID"],
                source.gateway_id()
            );
        }
    }

    #[test]
    fn reject_ambiguous_receipts_ids_and_database_overrides() {
        assert!(acknowledged(
            &format!("\x1b[0mImported session: \x1b[1m{ID}\x1b[0m\n"),
            ID
        ));
        assert!(!acknowledged(&format!("Imported session: {ID}oops"), ID));
        assert!(!acknowledged(
            &format!("Imported session: {ID}\nImported session: bad"),
            ID
        ));
        for id in [
            "",
            "ses_1",
            "msg_0123456789abcdefABCDEFGHIJ",
            "ses_0123456789abcdefABCDEFGHI!",
        ] {
            assert!(!valid_id(id));
        }
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("opencode");
        for bad in [Path::new(":memory:"), Path::new("../outside"), tmp.path()] {
            assert!(database_artifact(&root, bad).is_err());
        }
        let outside = tmp.path().canonicalize().unwrap().join("selected.db");
        assert_eq!(database_artifact(&root, &outside).unwrap(), outside);
        let rel = Path::new("custom/fixture.db");
        assert_eq!(database_artifact(&root, &root.join(rel)).unwrap(), rel);
        assert_eq!(database_artifact(&root, rel).unwrap(), rel);
    }

    #[test]
    fn v1_pairs_parts_with_the_latest_user_and_keeps_unmatched_tools_as_text() {
        let mut turns = fixture(Agent::Codex, "/fixture");
        turns.push(Turn::text("user", "Second prompt", ""));
        let mut unmatched = Turn::text("assistant", "Historical tool note", "");
        unmatched.tool = Some(shell::Record {
            id: "unmatched".into(),
            part: None,
        });
        turns.push(unmatched);
        let doc = export(
            "1.19.5",
            "/fixture",
            "Title",
            Agent::Codex,
            &turns,
            ID,
            &json!({"providerID":"fixture","modelID":"offline"}),
        )
        .unwrap();
        let msgs = doc["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 6);
        assert_eq!(msgs[2]["parts"][0]["state"]["status"], "error");
        assert_eq!(msgs[5]["info"]["parentID"], msgs[4]["info"]["id"]);
        assert_eq!(msgs[5]["parts"][0]["text"], "Historical tool note");
        assert_eq!(msgs[5]["parts"][0]["type"], "text");
        assert_eq!(msgs[5]["parts"][0]["sessionID"], ID);
        assert_eq!(msgs[5]["parts"][0]["messageID"], msgs[5]["info"]["id"]);
        assert_eq!(msgs[5]["info"]["tokens"]["input"], 0);
        let leading = export(
            "1.19.5",
            "/fixture",
            "",
            Agent::Codex,
            &turns[1..],
            ID,
            &json!({"providerID":"fixture","modelID":"offline"}),
        )
        .unwrap();
        assert_eq!(leading["messages"][0]["parts"], json!([]));
        assert_eq!(
            leading["messages"][1]["info"]["parentID"],
            leading["messages"][0]["info"]["id"]
        );
        assert!(export(
            "3.0.0",
            "/fixture",
            "",
            Agent::Claude,
            &turns,
            ID,
            &json!({"providerID":"fixture","modelID":"offline"})
        )
        .is_err());
    }

    #[cfg(unix)]
    #[test]
    fn timeout_terminates_the_import_process_group_and_errors_hide_output() {
        let dir = tempfile::tempdir().unwrap();
        let mut slow = Command::new("/bin/sh");
        slow.current_dir(dir.path())
            .args(["-c", "(sleep 0.4 && touch survived) & wait"]);
        assert_eq!(run(slow, Duration::from_millis(100), true), Err(FAILED));
        std::thread::sleep(Duration::from_millis(450));
        assert!(!dir.path().join("survived").exists());
        let mut failure = Command::new("/bin/sh");
        failure.args(["-c", "echo fixture-private >&2; exit 9"]);
        assert_eq!(run(failure, Duration::from_secs(2), true), Err(FAILED));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_linked_databases_and_sidecars() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("opencode");
        fs::create_dir(&root).unwrap();
        let outside = dir.path().join("elsewhere");
        fs::create_dir(&outside).unwrap();
        symlink(&outside, root.join("alias")).unwrap();
        assert!(database_artifact(&root, Path::new("alias/custom.db")).is_err());
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let path = root.join(format!("store.db{suffix}"));
            symlink(outside.join("missing"), &path).unwrap();
            assert!(database_artifact(&root, Path::new("store.db")).is_err());
            fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn cache_probes_only_indexed_ids_and_propagates_locks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap().join("store.db");
        assert_eq!(contains(&path, ID), Ok(false));
        let fixture = Connection::open(&path).unwrap();
        fixture
            .execute_batch("CREATE TABLE session (id TEXT PRIMARY KEY)")
            .unwrap();
        fixture
            .execute("INSERT INTO session(id) VALUES (?1)", [ID])
            .unwrap();
        assert_eq!(contains(&path, ID), Ok(true));
        fixture.execute_batch("BEGIN EXCLUSIVE").unwrap();
        assert_eq!(contains(&path, ID), Err(DB_BUSY));
        fixture
            .execute_batch("ROLLBACK; CREATE TABLE session_v2 (id TEXT)")
            .unwrap();
        assert_eq!(contains(&path, ID), Err(UNSUPPORTED));
        fixture
            .execute_batch("CREATE UNIQUE INDEX v2_id ON session_v2(id)")
            .unwrap();
        assert_eq!(contains(&path, ID), Ok(false));
        fixture
            .execute("INSERT INTO session_v2(id) VALUES (?1)", [ID])
            .unwrap();
        assert_eq!(contains(&path, ID), Ok(true));
    }

    #[cfg(unix)]
    #[test]
    fn project_settings_reject_fifos_before_reading() {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("opencode.json");
        let name = CString::new(path.as_os_str().as_bytes()).unwrap();
        // SAFETY: name is a NUL-terminated path within this private fixture.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        assert_eq!(settings(&path), Err(UNSUPPORTED));
        assert_eq!(settings(dir.path()), Err(UNSUPPORTED));
    }

    #[test]
    fn npm_shim_arguments_bypass_the_batch_interpreter() {
        let tmp = tempfile::tempdir().unwrap();
        let prefix = tmp.path().join("npm & (tools)");
        let js = prefix.join("node_modules/opencode-ai/bin/opencode");
        fs::create_dir_all(js.parent().unwrap()).unwrap();
        fs::write(&js, []).unwrap();
        let node = prefix.join("node.exe");
        fs::write(&node, []).unwrap();
        let mut cmd = windows_executable(&prefix.join("opencode.cmd"), || None).unwrap();
        let cwd = r"C:\projects\space & %PATH% (literal)";
        cmd.args(["session", "import", "--standalone", "--directory", cwd]);
        assert_eq!(cmd.get_program(), node.as_os_str());
        assert_eq!(cmd.get_args().next().map(Path::new), Some(js.as_path()));
        assert_eq!(cmd.get_args().last(), Some(OsStr::new(cwd)));
        assert_eq!(
            windows_executable(&prefix.join("unexpected.bat"), || None).unwrap_err(),
            CLI_UNSUPPORTED
        );
    }

    #[test]
    fn npm_native_entry_point_works_without_node_in_global_and_local_layouts() {
        let tmp = tempfile::tempdir().unwrap();
        for local in [false, true] {
            let prefix = tmp.path().join(if local {
                "local & (tools)"
            } else {
                "global & (tools)"
            });
            let modules = prefix.join("node_modules");
            let dir = if local { modules.join(".bin") } else { prefix };
            let native = modules.join("opencode-ai").join("bin").join("opencode.exe");
            fs::create_dir_all(native.parent().unwrap()).unwrap();
            fs::write(&native, []).unwrap();
            // Prefer the current native entry even if an old JS entry remains.
            fs::write(native.with_file_name("opencode"), []).unwrap();
            let mut cmd = windows_executable(&dir.join("opencode.cmd"), || None).unwrap();
            let args = ["import", r"C:\fixture & %PATH% (literal)\transfer.json"];
            cmd.args(args);
            assert_eq!(cmd.get_program(), native.as_os_str());
            assert_eq!(cmd.get_args().collect::<Vec<_>>(), args.map(OsStr::new));
        }
    }

    #[test]
    fn missing_npm_entries_and_node_report_launcher_errors_without_exposing_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let shim = tmp.path().join("opencode.cmd");
        assert_eq!(
            windows_executable(&shim, || None).unwrap_err(),
            CLI_UNSUPPORTED
        );
        let js = tmp
            .path()
            .join("node_modules")
            .join("opencode-ai")
            .join("bin")
            .join("opencode");
        fs::create_dir_all(js.parent().unwrap()).unwrap();
        fs::write(&js, []).unwrap();
        assert_eq!(
            windows_executable(&shim, || None).unwrap_err(),
            CLI_UNSUPPORTED
        );
        let node = tmp.path().join("runtime/node.exe");
        let cmd = windows_executable(&shim, || Some(node.clone())).unwrap();
        assert_eq!(cmd.get_program(), node.as_os_str());
        assert_eq!(cmd.get_args().collect::<Vec<_>>(), [js.as_os_str()]);
        let exe = tmp.path().join("native/opencode.exe");
        let cmd = windows_executable(&exe, || None).unwrap();
        assert_eq!(cmd.get_program(), exe.as_os_str());
        assert_eq!(cmd.get_args().count(), 0);
    }

    #[test]
    #[ignore = "requires an installed OpenCode 1.x executable in VARY_TEST_OPENCODE"]
    fn installed_v1_import_and_export_both_sources() {
        let exe = PathBuf::from(std::env::var_os("VARY_TEST_OPENCODE").unwrap());
        let tmp = tempfile::tempdir().unwrap();
        let sandbox = std::env::var_os("VARY_TEST_OPENCODE_DIR").map(PathBuf::from);
        let work = sandbox.as_deref().unwrap_or(tmp.path());
        let root = work.join("data/opencode");
        // The script supplies a new private directory for a subsequent offline TUI resume.
        // Require fresh paths before invoking the CLI, including on manual test runs.
        if let Some(db) = std::env::var_os("OPENCODE_DB")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
        {
            assert_eq!(db, work.join("external.db"));
            assert!(!db.exists());
        }
        std::fs::create_dir(work.join("data")).unwrap();
        std::fs::create_dir(&root).unwrap();
        let project = work.join("fixture space & (project)");
        std::fs::create_dir(&project).unwrap();
        let cwd = project.to_str().unwrap();
        let mut reader = None;
        for (id, source) in [
            (ID, Agent::Codex),
            ("ses_1123456789abcdefABCDEFGHIJ", Agent::Claude),
        ] {
            let turns = fixture(source, cwd);
            let artifact = write(&root, cwd, "Fixture title", source, &turns, &exe, id).unwrap();
            assert_eq!(exists(&root, id, &artifact), Ok(true));
            assert_eq!(
                exists(&root, "ses_2123456789abcdefABCDEFGHIJ", &artifact),
                Ok(false)
            );
            assert_eq!(exists(&root, id, Path::new("../outside")), Err(STALE));
            assert!(write(&root, cwd, "Second import", source, &turns, &exe, id).is_err());
            let mut cmd = command(&exe, &root, &artifact, &project, tmp.path()).unwrap();
            cmd.args(["export", id]);
            let raw = run(cmd, Duration::from_secs(30), false).unwrap();
            let doc: Value = serde_json::from_str(&raw).unwrap();
            assert_eq!(doc["info"]["id"], id);
            assert_eq!(doc["info"]["title"], "Fixture title");
            let msgs = doc["messages"].as_array().unwrap();
            assert_eq!(msgs.len(), 4);
            assert_eq!(msgs[0]["parts"][0]["text"], "Fixture prompt");
            assert_eq!(msgs[0]["parts"][1]["url"], IMAGE);
            assert_eq!(msgs[1]["info"]["parentID"], msgs[0]["info"]["id"]);
            assert_eq!(msgs[1]["parts"][0]["tool"], "bash");
            assert_eq!(msgs[1]["parts"][0]["state"]["output"], "Fixture result");
            assert_eq!(msgs[2]["parts"][0]["state"]["error"], "Fixture result");
            assert_eq!(msgs[3]["parts"][0]["text"], "Fixture reply");
            if reader.is_none() {
                // Hold a native read snapshot open across the second CLI import so its
                // new session is visible only via WAL frames until after verification.
                let db = rusqlite::Connection::open_with_flags(
                    root.join(&artifact),
                    rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
                )
                .unwrap();
                db.execute_batch("BEGIN").unwrap();
                assert_eq!(
                    db.query_row("SELECT 1 FROM session WHERE id = ?1", [id], |r| r
                        .get::<_, usize>(0))
                        .unwrap(),
                    1
                );
                reader = Some(db);
            }
        }
    }
}
