//! SQLite can create native WAL/SHM sidecars even for SQLITE_OPEN_READ_ONLY.
//! Read checkpointed metadata immutably. For pending WAL frames, let SQLite replay
//! a stable private copy, retaining the live database only as a read source.
use super::*;
use rusqlite::{Connection, OpenFlags};
use std::{fs, io::ErrorKind, time::SystemTime};

pub(super) type FileStamps = (
    (u64, SystemTime),
    Option<(u64, SystemTime)>,
    Option<(u64, SystemTime)>,
);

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

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

pub(super) fn file_stamps(path: &Path) -> Result<FileStamps> {
    let wal = sidecar(path, "-wal");
    let journal = sidecar(path, "-journal");
    Ok((stamp(path)?.ok_or(STALE)?, stamp(&wal)?, stamp(&journal)?))
}

#[cfg(target_os = "macos")]
fn try_clonefile(src: &Path, dst: &Path) -> bool {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    const CLONE_NOFOLLOW: u32 = 0x0001;
    extern "C" {
        fn clonefile(src: *const libc::c_char, dst: *const libc::c_char, flags: u32)
            -> libc::c_int;
    }
    let (Ok(src_c), Ok(dst_c)) = (
        CString::new(src.as_os_str().as_bytes()),
        CString::new(dst.as_os_str().as_bytes()),
    ) else {
        return false;
    };
    // SAFETY: both pointers are valid NUL-terminated C strings for the duration of the syscall.
    if unsafe { clonefile(src_c.as_ptr(), dst_c.as_ptr(), CLONE_NOFOLLOW) } != 0 {
        return false;
    }
    // Reject if a symlink was swapped in right before cloning.
    if fs::symlink_metadata(dst).is_ok_and(|m| m.is_file()) {
        true
    } else {
        let _ = fs::remove_file(dst);
        false
    }
}

fn copy_snapshot_file(
    home: &Dir,
    src_path: &Path,
    target: &Dir,
    dst_path: &Path,
    dst_name: &str,
) -> Result<()> {
    #[cfg(target_os = "macos")]
    if try_clonefile(src_path, dst_path) {
        return Ok(());
    }
    let _ = dst_path;
    home.copy(src_path.file_name().ok_or(FAILED)?, target, dst_name)
        .map_err(|_| FAILED)?;
    Ok(())
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        let wal = sidecar(path, "-wal");
        let before = file_stamps(path)?;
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
            let dst_db = tmp.path().join("metadata.sqlite");
            let dst_wal = tmp.path().join("metadata.sqlite-wal");
            copy_snapshot_file(&home, path, &target, &dst_db, "metadata.sqlite")?;
            copy_snapshot_file(&home, &wal, &target, &dst_wal, "metadata.sqlite-wal")?;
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
        if file_stamps(path)? != before {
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
