//! SQLite can create native WAL/SHM sidecars even for SQLITE_OPEN_READ_ONLY.
//! Read checkpointed metadata immutably. For pending WAL frames, let SQLite replay
//! a stable private copy, retaining the live database only as a read source.
use super::*;
use rusqlite::{Connection, OpenFlags};
use std::{fs, io::ErrorKind, time::SystemTime};

pub(super) struct Database {
    pub conn: Connection,
    _snapshot: Option<tempfile::TempDir>,
}

fn stamp(path: &Path) -> Result<Option<(u64, SystemTime)>> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => Ok(Some((m.len(), m.modified().map_err(|_| FAILED)?))),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        _ => Err(UNSUPPORTED),
    }
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        let sidecar = |suffix: &str| {
            let mut name = path.as_os_str().to_owned();
            name.push(suffix);
            PathBuf::from(name)
        };
        let wal = sidecar("-wal");
        let journal = sidecar("-journal");
        let stamps =
            || -> Result<_> { Ok((stamp(path)?.ok_or(STALE)?, stamp(&wal)?, stamp(&journal)?)) };
        let before = stamps()?;
        if before.2.is_some_and(|(len, _)| len > 0) {
            return Err(UNSUPPORTED);
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        let (conn, snapshot) = if before.1.is_some_and(|(len, _)| len > 0) {
            let mut builder = tempfile::Builder::new();
            builder.prefix("vary-history-");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                builder.permissions(fs::Permissions::from_mode(0o700));
            }
            let tmp = builder.tempdir().map_err(|_| FAILED)?;
            let home = store(path.parent().ok_or(FAILED)?)?;
            let target = store(tmp.path())?;
            home.copy(path.file_name().ok_or(FAILED)?, &target, "metadata.sqlite")
                .map_err(|_| FAILED)?;
            home.copy(
                wal.file_name().ok_or(FAILED)?,
                &target,
                "metadata.sqlite-wal",
            )
            .map_err(|_| FAILED)?;
            let copy = tmp
                .path()
                .canonicalize()
                .map_err(|_| FAILED)?
                .join("metadata.sqlite");
            let conn = Connection::open_with_flags(copy, flags).map_err(|_| UNSUPPORTED)?;
            (conn, Some(tmp))
        } else {
            let mut uri = url::Url::from_file_path(path).map_err(|_| UNSUPPORTED)?;
            uri.set_query(Some("immutable=1"));
            let conn =
                Connection::open_with_flags(uri.as_str(), flags | OpenFlags::SQLITE_OPEN_URI)
                    .map_err(|_| UNSUPPORTED)?;
            (conn, None)
        };
        if stamps()? != before {
            return Err(STALE);
        }
        Ok(Self {
            conn,
            _snapshot: snapshot,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_db_extension_keeps_the_latest_wal_rows_visible() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().canonicalize().unwrap().join("state.db");
        let writer = Connection::open(&path).unwrap();
        writer.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0; CREATE TABLE sessions(id TEXT); INSERT INTO sessions VALUES('fixture');").unwrap();
        let reader = Database::open(&path).unwrap();
        assert_eq!(
            reader
                .conn
                .query_row("SELECT id FROM sessions", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "fixture"
        );
    }
}
