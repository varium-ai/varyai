//! Rows which keep a file-backed session listed or searchable in its native Agent.
use super::*;
use rusqlite::{
    params_from_iter,
    types::{Value, ValueRef},
    Connection, OpenFlags,
};
use std::time::Duration;

#[derive(Serialize, Deserialize)]
pub(super) struct Catalog {
    path: PathBuf,
    kind: Kind,
    #[serde(default)]
    deleted_at: u64,
    ids: Vec<String>,
    columns: Vec<String>,
    rows: Vec<Vec<Cell>>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
enum Kind {
    Codex,
    Grok,
    Workbuddy,
}

#[derive(PartialEq, Serialize, Deserialize)]
enum Cell {
    Null,
    Integer(i64),
    Float(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl Cell {
    fn sql(&self) -> Value {
        match self {
            Self::Null => Value::Null,
            Self::Integer(n) => Value::Integer(*n),
            Self::Float(n) => Value::Real(*n),
            Self::Text(s) => Value::Text(s.clone()),
            Self::Blob(s) => Value::Blob(s.clone()),
        }
    }
}

impl Kind {
    fn table(self) -> &'static str {
        match self {
            Self::Codex => "local_thread_catalog",
            Self::Grok => "session_docs",
            Self::Workbuddy => "sessions",
        }
    }
    fn condition(self) -> &'static str {
        match self {
            Self::Codex => "thread_id IN (SELECT value FROM json_each(?1)) AND host_id IN (SELECT host_id FROM local_thread_catalog_hosts WHERE host_kind='local')",
            Self::Grok => "session_id IN (SELECT value FROM json_each(?1))",
            Self::Workbuddy => "id IN (SELECT value FROM json_each(?1))",
        }
    }

    fn fields(self) -> (&'static str, &'static str) {
        match self {
            Self::Codex => ("*", "thread_id,host_id"),
            Self::Grok => ("*", "session_id"),
            Self::Workbuddy => ("id,CAST(deleted_at AS INTEGER) AS deleted_at", "id"),
        }
    }
}

fn connect(root: &Path, path: &Path) -> Result<Connection> {
    let home = store(root)?;
    let (dir, name) = files::parent(&home, path)?;
    for suffix in ["", "-wal", "-journal", "-shm"] {
        match dir.symlink_metadata(format!("{name}{suffix}")) {
            Ok(m) if m.is_file() => (),
            Err(e) if !suffix.is_empty() && e.kind() == ErrorKind::NotFound => (),
            _ => return Err(STALE),
        }
    }
    let db = Connection::open_with_flags(
        root.join(path),
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(|_| FAILED)?;
    db.busy_timeout(Duration::from_secs(2))
        .map_err(|_| FAILED)?;
    Ok(db)
}

fn read(db: &Connection, kind: Kind, ids: &[String]) -> Result<(Vec<String>, Vec<Vec<Cell>>)> {
    let (fields, order) = kind.fields();
    let mut stmt = db
        .prepare(&format!(
            "SELECT {fields} FROM {} WHERE {} ORDER BY {order}",
            kind.table(),
            kind.condition()
        ))
        .map_err(|_| FAILED)?;
    let columns = stmt
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let mut query = stmt
        .query([serde_json::to_string(ids).map_err(|_| FAILED)?])
        .map_err(|_| FAILED)?;
    let mut rows = Vec::new();
    while let Some(r) = query.next().map_err(|_| FAILED)? {
        let mut cells = Vec::new();
        for n in 0..columns.len() {
            cells.push(match r.get_ref(n).map_err(|_| FAILED)? {
                ValueRef::Null => Cell::Null,
                ValueRef::Integer(v) => Cell::Integer(v),
                ValueRef::Real(v) => Cell::Float(v),
                ValueRef::Text(v) => {
                    Cell::Text(std::str::from_utf8(v).map_err(|_| FAILED)?.to_owned())
                }
                ValueRef::Blob(v) => Cell::Blob(v.to_vec()),
            });
        }
        rows.push(cells);
    }
    Ok((columns, rows))
}

pub(super) fn capture(agent: Agent, root: &Path, ids: &[String]) -> Result<Vec<Catalog>> {
    let (kind, paths): (_, &[&str]) = match agent {
        Agent::Codex => (Kind::Codex, &["sqlite/codex.db", "sqlite/codex-dev.db"]),
        Agent::Grok => (Kind::Grok, &["session_search.sqlite"]),
        // New WorkBuddy receipts use the native lifecycle; retain Kind::Workbuddy only to read legacy manifests.
        _ => return Ok(vec![]),
    };
    let mut result = Vec::new();
    for p in paths {
        let path = Path::new(p);
        match root.join(path).symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Ok(m) if m.is_file() => (),
            _ => return Err(STALE),
        }
        let db = connect(root, path)?;
        let found: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
                [kind.table()],
                |r| r.get(0),
            )
            .map_err(|_| FAILED)?;
        if !found {
            continue;
        }
        let (columns, rows) = read(&db, kind, ids)?;
        result.push(Catalog {
            path: path.to_owned(),
            kind,
            deleted_at: now() * 1000,
            ids: ids.to_vec(),
            columns,
            rows,
        });
    }
    Ok(result)
}

impl Catalog {
    pub(super) fn original(&self, root: &Path) -> bool {
        connect(root, &self.path)
            .and_then(|db| read(&db, self.kind, &self.ids))
            .is_ok_and(|(cols, rows)| cols == self.columns && rows == self.rows)
    }

    fn apply(&self, root: &Path, restore: bool) -> Result<()> {
        let mut db = connect(root, &self.path)?;
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| FAILED)?;
        let (cols, current) = read(&tx, self.kind, &self.ids)?;
        if cols != self.columns {
            return Err(STALE);
        }
        if matches!(self.kind, Kind::Workbuddy) {
            // Native deletion uses a tombstone. Keep the Agent's other session metadata intact.
            if current.len() != self.rows.len() {
                return Err(STALE);
            }
            for (live, original) in current.iter().zip(&self.rows) {
                if original.get(1) != Some(&Cell::Null) || live.first() != original.first() {
                    return Err(STALE);
                }
                let id = original[0].sql();
                let marker = self.deleted_at as i64;
                let target = if restore {
                    Cell::Null
                } else {
                    Cell::Integer(marker)
                };
                if live[1] == target {
                    continue;
                }
                if live[1]
                    != if restore {
                        Cell::Integer(marker)
                    } else {
                        Cell::Null
                    }
                {
                    return Err(STALE);
                }
                tx.execute(
                    "UPDATE sessions SET deleted_at=?1 WHERE id=?2",
                    rusqlite::params![target.sql(), id],
                )
                .map_err(|_| FAILED)?;
            }
        } else if restore {
            if current == self.rows {
                return Ok(());
            }
            if !current.is_empty() {
                return Err(STALE);
            }
            let quoted = cols
                .iter()
                .map(|s| format!("\"{}\"", s.replace('"', "\"\"")))
                .collect::<Vec<_>>()
                .join(",");
            let marks = vec!["?"; cols.len()].join(",");
            let sql = format!(
                "INSERT INTO {} ({quoted}) VALUES ({marks})",
                self.kind.table()
            );
            for r in &self.rows {
                tx.execute(&sql, params_from_iter(r.iter().map(Cell::sql)))
                    .map_err(|_| FAILED)?;
            }
        } else {
            if current.is_empty() {
                return Ok(());
            }
            if current != self.rows {
                return Err(STALE);
            }
            tx.execute(
                &format!(
                    "DELETE FROM {} WHERE {}",
                    self.kind.table(),
                    self.kind.condition()
                ),
                [serde_json::to_string(&self.ids).map_err(|_| FAILED)?],
            )
            .map_err(|_| FAILED)?;
        }
        if matches!(self.kind, Kind::Codex) {
            let has_revision:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('local_thread_catalog_metadata') WHERE name='catalog_revision')",[],|r|r.get(0)).map_err(|_|FAILED)?;
            if has_revision {
                tx.execute("UPDATE local_thread_catalog_metadata SET catalog_revision=catalog_revision+1 WHERE id=1",[]).map_err(|_|FAILED)?;
            }
        }
        tx.commit().map_err(|_| FAILED)
    }
}

pub(super) fn apply(catalogs: &[Catalog], root: &Path, restore: bool) -> Result<()> {
    for (i, c) in catalogs.iter().enumerate() {
        if let Err(e) = c.apply(root, restore) {
            for prev in catalogs[..i].iter().rev() {
                prev.apply(root, !restore)?;
            }
            return Err(e);
        }
    }
    Ok(())
}
