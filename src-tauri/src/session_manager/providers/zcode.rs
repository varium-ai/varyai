use rusqlite::{Connection, OpenFlags};
use std::{path::Path, time::Duration};

pub(crate) fn transcript_store(index_root: &Path) -> Option<(&Path, &'static Path)> {
    let base = index_root.parent()?;
    index_root
        .ends_with("v2")
        .then(|| (base, Path::new("cli/db/db.sqlite")))
}

pub(crate) fn local_tasks(connection: &Connection) -> rusqlite::Result<String> {
    let mut stmt = connection.prepare("SELECT name FROM pragma_table_info('tasks')")?;
    let columns = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<std::collections::HashSet<_>>>()?;
    let col = |name: &'static str| if columns.contains(name) { name } else { "NULL" };
    let (model, cli_title, cwd) = (col("model"), col("cli_title"), col("workspace_path"));
    let (updated, cli_updated, created) =
        (col("updated_at"), col("cli_updated_at"), col("created_at"));
    let cli_created = col("cli_created_at");
    Ok(format!(
        "WITH local_tasks AS (
            SELECT CASE WHEN SUBSTR(task_id, 1, 5) = 'sess_'
                        THEN SUBSTR(task_id, 6) ELSE task_id END AS session_id,
                   task_id, COALESCE(NULLIF(TRIM(title),''),NULLIF(TRIM({cli_title}),'')) AS title,
                   {model} AS model, {cwd} AS cwd,
                   NULLIF(MAX(COALESCE({updated},0),COALESCE({cli_updated},0),COALESCE({created},0),COALESCE({cli_created},0)),0) AS updated
            FROM tasks JOIN hosts USING (host_id)
            WHERE hosts.kind = 'local' AND deleted = 0 AND COALESCE(cli_deleted, 0) = 0
        )
        SELECT session_id, SUBSTR(TRIM(title), 1, 256) AS title, model, cwd, updated, task_id FROM local_tasks
        GROUP BY session_id
        HAVING COUNT(*) = 1 AND session_id <> ''"
    ))
}

pub(crate) fn load_task_titles(path: &Path) -> Vec<(String, String)> {
    let Ok(connection) = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return Vec::new();
    };
    if connection.busy_timeout(Duration::from_millis(100)).is_err() {
        return Vec::new();
    }

    // The desktop task index keeps the sess_ prefix that ZCode drops from x-session-id.
    let Ok(sql) = local_tasks(&connection) else {
        return Vec::new();
    };
    let Ok(mut query) = connection.prepare(&format!(
        "SELECT session_id,title FROM ({sql}) WHERE title IS NOT NULL"
    )) else {
        return Vec::new();
    };
    let Ok(rows) = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?))) else {
        return Vec::new();
    };
    rows.filter_map(Result::ok).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zcode_task_index_exposes_only_unique_local_titles() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("tasks-index.sqlite");
        assert!(load_task_titles(&path).is_empty());
        assert!(!path.exists());
        let connection = Connection::open(&path)?;
        assert!(load_task_titles(&path).is_empty());
        connection.execute_batch(
            "CREATE TABLE hosts (host_id TEXT PRIMARY KEY, kind TEXT);
             INSERT INTO hosts VALUES ('desktop', 'local'), ('other-machine', 'remote');
             CREATE TABLE tasks (
                 task_id TEXT, title TEXT, host_id TEXT, deleted INTEGER, cli_deleted INTEGER
             );
             INSERT INTO tasks VALUES
                 ('sess_current', ' Synthetic title ', 'desktop', 0, NULL),
                 ('sess_current', 'Remote title', 'other-machine', 0, 0),
                 ('sess_deleted', 'Deleted task', 'desktop', 1, 0),
                 ('sess_cli-deleted', 'Deleted session', 'desktop', 0, 1),
                 ('sess_blank', '  ', 'desktop', 0, 0),
                 ('sess_duplicate', 'First title', 'desktop', 0, 0),
                 ('duplicate', 'Second title', 'desktop', 0, 0),
                 ('sess_remote-only', 'Remote title', 'other-machine', 0, 0);",
        )?;
        assert_eq!(
            load_task_titles(&path),
            vec![("current".to_owned(), "Synthetic title".to_owned())]
        );
        Ok(())
    }
}
