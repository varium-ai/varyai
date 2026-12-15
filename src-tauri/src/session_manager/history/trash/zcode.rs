//! ZCode archives the desktop task in place. Its bundled session server owns permanent deletion.
use super::*;
use rusqlite::{params, Connection, OpenFlags};
use serde_json::{json, Value};
use std::{io::ErrorKind, process::Stdio, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires installed ZCode with the v4 storage server"]
    fn packaged_storage_deletes_session_and_orphan() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join(".zcode");
        let root = base.join("v2");
        fs::create_dir_all(&root).unwrap();
        let db = Connection::open(root.join("tasks-index.sqlite")).unwrap();
        db.execute_batch("CREATE TABLE hosts(host_id TEXT PRIMARY KEY,kind TEXT);
            CREATE TABLE tasks(workspace_key TEXT,task_id TEXT,workspace_path TEXT,workspace_identity TEXT,host_id TEXT,archived INTEGER,task_status TEXT,created_at INTEGER,updated_at INTEGER,deleted INTEGER,cli_deleted INTEGER);
            INSERT INTO hosts VALUES('one','local'),('two','remote');").unwrap();
        for present in [false, true] {
            let id = Uuid::new_v4().to_string();
            let native = format!("sess_{id}");
            let workspace = dir.path().to_str().unwrap();
            db.execute("INSERT INTO tasks VALUES ('a',?1,?2,NULL,'one',0,'completed',1,1,0,0),('b',?1,?2,NULL,'two',0,'completed',1,1,0,0)",params![native,workspace]).unwrap();
            let path = base.join("cli/db/db.sqlite");
            if present {
                Connection::open(&path).unwrap().execute("INSERT INTO session(id,project_id,slug,directory,title,version,time_created,time_updated) VALUES (?1,'test','fixture',?2,'test','1',1,1)", params![native, workspace]).unwrap();
            }
            let identity = scope(&root, &id).unwrap();
            archive(&root, &id, &identity, true).unwrap();
            let mut started = false;
            purge(&root, &id, &identity, false, || {
                started = true;
                Ok(())
            })
            .unwrap();
            assert!(started);
            assert!(task(&db, &id).unwrap().is_none());
            assert_eq!(
                db.query_row(
                    "SELECT count(*) FROM tasks WHERE host_id='two' AND task_id=?1",
                    [&native],
                    |row| row.get::<_, i64>(0)
                )
                .unwrap(),
                1
            );
            assert_eq!(
                Connection::open(path)
                    .unwrap()
                    .query_row(
                        "SELECT count(*) FROM session WHERE id=?1",
                        [native],
                        |row| row.get::<_, i64>(0)
                    )
                    .unwrap(),
                0
            );
        }
    }

    #[test]
    fn missing_preview_requires_an_empty_companion_store() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap().join(".zcode");
        let root = base.join("v2");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(base.join("cli/db")).unwrap();
        let db = Connection::open(base.join("cli/db/db.sqlite")).unwrap();
        let mut preview = json!({"sessionId":"sess_demo","blockedReason":"not-found","sessionIds":[],"incomplete":false,"completed":false});
        let check = |value: &Value| validate_missing(&root, "sess_demo", value);
        assert!(check(&preview).is_err());
        db.execute_batch("CREATE TABLE session(id TEXT,parent_id TEXT); CREATE TABLE message(session_id TEXT); CREATE TABLE part(session_id TEXT); CREATE TABLE session_entry(session_id TEXT);").unwrap();
        assert_eq!(
            crate::session_manager::providers::zcode::transcript_store(&root),
            Some((base.as_path(), Path::new("cli/db/db.sqlite"))),
        );
        check(&preview).unwrap();
        for table in ["session", "message", "part", "session_entry"] {
            let key = if table == "session" {
                "id"
            } else {
                "session_id"
            };
            db.execute(
                &format!("INSERT INTO {table}({key}) VALUES ('sess_demo')"),
                [],
            )
            .unwrap();
            assert!(check(&preview).is_err());
            db.execute(&format!("DELETE FROM {table}"), []).unwrap();
            check(&preview).unwrap();
        }
        for id in ["sess_demo", "demo"] {
            db.execute(
                "INSERT INTO session(id,parent_id) VALUES ('sess_child',?1)",
                [id],
            )
            .unwrap();
            assert!(check(&preview).is_err());
            db.execute("DELETE FROM session", []).unwrap();
            check(&preview).unwrap();
        }
        for field in ["sessionId", "sessionIds", "incomplete", "blockedReason"] {
            let old = preview[field].take();
            assert!(check(&preview).is_err());
            preview[field] = old;
        }
        check(&preview).unwrap();
    }
}

struct Task {
    id: String,
    workspace_key: String,
    workspace: Value,
    archived: bool,
    scope: String,
}

fn connection(root: &Path) -> Result<Connection> {
    let db = root.join("tasks-index.sqlite");
    for suffix in ["", "-wal", "-shm", "-journal"] {
        match root
            .join(format!("tasks-index.sqlite{suffix}"))
            .symlink_metadata()
        {
            Ok(m) if m.is_file() => (),
            Err(e) if !suffix.is_empty() && e.kind() == ErrorKind::NotFound => (),
            _ => return Err(STALE),
        }
    }
    let conn = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(|_| FAILED)?;
    conn.busy_timeout(Duration::from_secs(2))
        .map_err(|_| FAILED)?;
    Ok(conn)
}

fn task(conn: &Connection, id: &str) -> Result<Option<Task>> {
    let mut query = conn.prepare(
        "SELECT tasks.task_id,workspace_key,workspace_path,workspace_identity,archived,task_status,CAST(tasks.host_id AS TEXT),created_at,updated_at
         FROM tasks JOIN hosts USING(host_id) WHERE hosts.kind='local' AND deleted=0 AND COALESCE(cli_deleted,0)=0
         AND task_id IN (?1,?2) LIMIT 2"
    ).map_err(|_| UNSUPPORTED)?;
    let native_id = format!("sess_{id}");
    let mut rows = query.query(params![id, native_id]).map_err(|_| FAILED)?;
    let Some(row) = rows.next().map_err(|_| FAILED)? else {
        return Ok(None);
    };
    let status: Option<String> = row.get(5).map_err(|_| STALE)?;
    if status
        .as_deref()
        .is_some_and(|v| matches!(v, "running" | "working" | "in_progress"))
    {
        return Err("sessionHistory.nativeActive");
    }
    let updated: Option<i64> = row.get(8).map_err(|_| STALE)?;
    if updated.is_some_and(|ms| {
        ms > 0 && chrono::Utc::now().timestamp_millis().saturating_sub(ms) < 60_000
    }) {
        return Err("sessionHistory.nativeActive");
    }
    let created: Option<i64> = row.get(7).map_err(|_| STALE)?;
    let path: String = row.get(2).map_err(|_| STALE)?;
    let mut workspace = json!({"workspacePath":path});
    if let Some(identity) = row
        .get::<_, Option<String>>(3)
        .map_err(|_| STALE)?
        .filter(|s| !s.is_empty())
    {
        workspace["workspaceIdentity"] = json!(identity);
    }
    let host: String = row.get(6).map_err(|_| STALE)?;
    let key: String = row.get(1).map_err(|_| STALE)?;
    let scope = digest(
        serde_json::to_string(&(&key, &host, &workspace, id, created))
            .map_err(|_| FAILED)?
            .as_bytes(),
    );
    let result = Task {
        scope,
        id: row.get(0).map_err(|_| STALE)?,
        workspace_key: key,
        workspace,
        archived: row.get(4).map_err(|_| STALE)?,
    };
    if rows.next().map_err(|_| FAILED)?.is_some() {
        return Err(STALE);
    }
    Ok(Some(result))
}

pub(super) fn scope(root: &Path, id: &str) -> Result<String> {
    let row = task(&connection(root)?, id)?.ok_or(STALE)?;
    if row.archived {
        return Err(STALE);
    }
    Ok(row.scope)
}

pub(super) fn archive(root: &Path, id: &str, scope: &str, archived: bool) -> Result<()> {
    let mut db = connection(root)?;
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| FAILED)?;
    let row = task(&tx, id)?.filter(|r| r.scope == scope).ok_or(STALE)?;
    if row.archived && archived {
        return Err(STALE);
    }
    let changed = tx
        .execute(
            "UPDATE tasks SET archived=?3 WHERE workspace_key=?1 AND task_id=?2",
            params![row.workspace_key, row.id, archived],
        )
        .map_err(|_| FAILED)?;
    if changed != 1 {
        return Err(STALE);
    }
    tx.commit().map_err(|_| FAILED)
}

fn runtime() -> Result<(PathBuf, PathBuf)> {
    #[cfg(target_os = "macos")]
    {
        let mut bundles = vec![
            PathBuf::from("/Applications/ZCode.app"),
            crate::config::get_home_dir().join("Applications/ZCode.app"),
        ];
        if let Ok(Some(exe)) =
            crate::services::agent_connections::desktop::running_executable("zcode")
        {
            if let Some(contents) = exe.parent().and_then(Path::parent).and_then(Path::parent) {
                bundles.insert(0, contents.to_owned());
            }
        }
        for app in bundles {
            let contents = app.join("Contents");
            let exe = contents.join("Frameworks/ZCode Helper.app/Contents/MacOS/ZCode Helper");
            let resources = contents.join("Resources");
            if exe.is_file() && resources.join("glm/zcode.cjs").is_file() {
                return Ok((exe, resources));
            }
        }
    }
    #[cfg(windows)]
    {
        let mut candidates = Vec::new();
        if let Ok(Some(exe)) =
            crate::services::agent_connections::desktop::running_executable("zcode")
        {
            candidates.push(exe);
        }
        candidates.extend(
            crate::commands::registered_windows_desktop_executables("zcode")
                .into_iter()
                .map(PathBuf::from),
        );
        for var in ["LOCALAPPDATA", "ProgramFiles"] {
            if let Some(base) = std::env::var_os(var) {
                for path in ["Programs/ZCode/ZCode.exe", "ZCode/ZCode.exe"] {
                    candidates.push(PathBuf::from(&base).join(path));
                }
            }
        }
        for exe in candidates {
            if let Some(parent) = exe.parent() {
                let resources = parent.join("resources");
                if exe.is_file() && resources.join("glm/zcode.cjs").is_file() {
                    return Ok((exe, resources));
                }
            }
        }
    }
    Err("sessionHistory.cliMissing")
}

async fn request(
    writer: &mut tokio::process::ChildStdin,
    reader: &mut BufReader<tokio::process::ChildStdout>,
    id: u64,
    method: &str,
    params: Value,
) -> Result<Value> {
    let mut bytes = serde_json::to_vec(&json!({"id":id,"method":method,"params":params}))
        .map_err(|_| FAILED)?;
    bytes.push(b'\n');
    writer.write_all(&bytes).await.map_err(|_| FAILED)?;
    writer.flush().await.map_err(|_| FAILED)?;
    let mut line = Vec::new();
    loop {
        line.clear();
        if tokio::io::AsyncReadExt::take(&mut *reader, 4 * 1024 * 1024)
            .read_until(b'\n', &mut line)
            .await
            .map_err(|_| FAILED)?
            == 0
            || !line.ends_with(b"\n")
        {
            return Err(FAILED);
        }
        let value: Value = serde_json::from_slice(&line).map_err(|_| FAILED)?;
        if value["id"].as_u64() == Some(id) {
            return value.get("result").cloned().ok_or(FAILED);
        }
    }
}

fn validate_missing(root: &Path, id: &str, preview: &Value) -> Result<()> {
    if preview["sessionId"] != id
        || preview["blockedReason"] != "not-found"
        || preview["sessionIds"] != json!([])
        || preview["incomplete"] != false
        || !preview["completed"].is_boolean()
    {
        return Err(STALE);
    }
    let (base, path) =
        crate::session_manager::providers::zcode::transcript_store(root).ok_or(STALE)?;
    files::parent(&store(base)?, path)?;
    let db = metadata_db::Database::open(&base.join(path))?;
    let remaining: bool = db
        .conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM session WHERE id IN (?1,?2) OR parent_id IN (?1,?2))
            OR EXISTS(SELECT 1 FROM message WHERE session_id IN (?1,?2))
            OR EXISTS(SELECT 1 FROM part WHERE session_id IN (?1,?2))
            OR EXISTS(SELECT 1 FROM session_entry WHERE session_id IN (?1,?2))",
            params![id, id.strip_prefix("sess_").unwrap_or(id)],
            |row| row.get(0),
        )
        .map_err(|_| UNSUPPORTED)?;
    if remaining {
        return Err(STALE);
    }
    Ok(())
}

async fn purge_native(
    root: &Path,
    task: &Task,
    begin: impl FnOnce() -> Result<()>,
) -> Result<Vec<String>> {
    let (exe, resources) = runtime()?;
    // Match the desktop data root exactly, including isolated native test homes.
    let home = root
        .parent()
        .filter(|p| p.file_name() == Some(std::ffi::OsStr::new(".zcode")))
        .and_then(Path::parent)
        .ok_or(STALE)?;
    // Storage operations do not need a personal model configuration or a writable app bundle.
    let scratch = tempfile::tempdir().map_err(|_| FAILED)?;
    let builtin = scratch.path().join("zcode-builtin.json");
    std::fs::copy(
        resources.join("config/provider/zcode-builtin.json"),
        &builtin,
    )
    .map_err(|_| FAILED)?;
    let mut command = tokio::process::Command::new(exe);
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("ZCODE_") {
            command.env_remove(name);
        }
    }
    command
        .env("ZCODE_HOME", home.join(".zcode"))
        .env("ZCODE_BUILTIN_PROVIDER_CONFIG_FILE", &builtin)
        .env(
            "ZCODE_PERSONAL_PROVIDER_CONFIG_FILE",
            scratch.path().join("provider_config.json"),
        )
        .env("ELECTRON_RUN_AS_NODE", "1")
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env_remove("NODE_OPTIONS")
        .env_remove("NODE_PATH")
        .env(
            "ZCODE_BUILTIN_PROVIDER_BUNDLED_CONFIG_FILE",
            resources.join("config/provider/zcode-builtin.json"),
        )
        .arg(resources.join("glm/zcode.cjs"))
        .args(["app-server", "--stdio"])
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = command.spawn().map_err(|_| FAILED)?;
    let mut writer = child.stdin.take().ok_or(FAILED)?;
    let mut reader = BufReader::new(child.stdout.take().ok_or(FAILED)?);
    let mut params = json!({"sessionId":task.id,"workspace":task.workspace});
    let preview = request(
        &mut writer,
        &mut reader,
        1,
        "v4/storage/sessionData/deletionPreview",
        params.clone(),
    )
    .await?;
    if preview["blockedReason"] == "not-found" {
        validate_missing(root, &task.id, &preview)?;
        log::info!("[HistoryTrash] agent=zcode stage=preview result=index_only");
        begin()?;
        return Ok(vec![]);
    }
    if matches!(
        preview["blockedReason"].as_str(),
        Some("running" | "in-use")
    ) {
        return Err("sessionHistory.nativeActive");
    }
    if preview["sessionId"] != task.id || !preview["blockedReason"].is_null() {
        log::warn!("[HistoryTrash] agent=zcode stage=preview result=blocked");
        return Err("sessionHistory.nativeUnavailable");
    }
    params["revision"] = preview.get("revision").cloned().ok_or(STALE)?;
    params["operationId"] = json!(Uuid::new_v4().to_string());
    begin()?;
    let result = request(
        &mut writer,
        &mut reader,
        2,
        "v4/storage/sessionData/deletionExecute",
        params,
    )
    .await?;
    if result["sessionId"] != task.id || result["status"] != "deleted" {
        log::warn!("[HistoryTrash] agent=zcode stage=execute result=unconfirmed");
        return Err("sessionHistory.nativeUnavailable");
    }
    let _ = child.kill().await;
    serde_json::from_value(result["sessionIds"].clone()).map_err(|_| FAILED)
}

pub(super) fn purge(
    root: &Path,
    id: &str,
    scope: &str,
    retry: bool,
    begin: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let mut conn = connection(root)?;
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| FAILED)?;
    let Some(row) = task(&tx, id)? else {
        return if retry { Ok(()) } else { Err(STALE) };
    };
    if !row.archived || row.scope != scope {
        return Err(STALE);
    }
    let ids = tauri::async_runtime::block_on(async {
        tokio::time::timeout(Duration::from_secs(30), purge_native(root, &row, begin))
            .await
            .map_err(|_| FAILED)?
    })?;
    for task_id in std::iter::once(&row.id).chain(ids.iter()) {
        tx.execute("DELETE FROM tasks WHERE workspace_key=?1 AND task_id=?2 AND host_id IN (SELECT host_id FROM hosts WHERE kind='local')",params![row.workspace_key,task_id]).map_err(|_| FAILED)?;
    }
    tx.commit().map_err(|_| FAILED)
}
