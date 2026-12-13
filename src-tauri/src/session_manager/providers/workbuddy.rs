use rusqlite::{Connection, OpenFlags};
use std::{path::Path, time::Duration};

pub(crate) fn session_titles(has_model: bool) -> String {
    let model = if has_model { "model" } else { "NULL" };
    format!("SELECT id, COALESCE(NULLIF(TRIM(custom_title), ''), NULLIF(TRIM(title), '')) AS title, {model} AS model
         FROM sessions WHERE (deleted_at IS NULL OR deleted_at < 0) ORDER BY id")
}

pub(crate) fn load_titles(path: &Path) -> Vec<(String, String)> {
    let Ok(db) = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return Vec::new();
    };
    if db.busy_timeout(Duration::ZERO).is_err() {
        return Vec::new();
    }
    let Ok(mut query) = db.prepare(&session_titles(false)) else {
        return Vec::new();
    };
    query
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_negative_deletion_sentinel_stays_visible() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE sessions(id TEXT, title TEXT, custom_title TEXT, deleted_at INTEGER); INSERT INTO sessions VALUES('active','Synthetic',NULL,NULL),('sentinel','Synthetic',NULL,-1),('deleted','Synthetic',NULL,1000);").unwrap();
        let mut q = db.prepare(&session_titles(false)).unwrap();
        let ids = q
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert_eq!(ids, vec!["active", "sentinel"]);
    }
}
