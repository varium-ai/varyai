//! Device-local observation metadata. Only history IPCs access SQLite; forwarding hashes in memory.
use super::session_history::HistoryObservation;
use crate::session_manager::access::Agent;
use rusqlite::{params, Connection, Transaction};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::Path, sync::Mutex};

const FAILED: &str = "sessionHistory.readFailed";
const STALE: &str = "sessionHistory.changed";
const WEEK: i64 = 7 * 86400;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct GatewayRef {
    pub(super) agent: Agent,
    pub(super) key: String,
    pub(super) updated: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    #[serde(flatten)]
    reference: GatewayRef,
    deleted_at: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GatewayBin {
    entries: Vec<Entry>,
    expired_count: usize,
}

pub(super) struct Index {
    pub(super) salt: String,
    db: Mutex<Connection>,
}

impl Index {
    pub(super) fn open(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir).map_err(|_| FAILED)?;
        // macOS exposes its temporary directory through /var -> /private/var.
        // Resolve the directory before asking SQLite to reject symlinks at open.
        let path = fs::canonicalize(dir)
            .map_err(|_| FAILED)?
            .join("gateway-sessions.sqlite");
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(_) => return Err(FAILED),
        }
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
            return Err(FAILED);
        }
        let db = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|_| FAILED)?;
        Self::init(db)
    }

    pub(super) fn init(db: Connection) -> Result<Self> {
        db.execute_batch(
            "PRAGMA secure_delete=ON;
            CREATE TABLE IF NOT EXISTS identity (id INTEGER PRIMARY KEY CHECK(id=1), salt TEXT NOT NULL);
            INSERT OR IGNORE INTO identity VALUES(1,hex(randomblob(32)));
            DROP TABLE IF EXISTS recent;
            CREATE TABLE IF NOT EXISTS trash (agent TEXT NOT NULL, key TEXT NOT NULL, cutoff INTEGER NOT NULL, deleted_at INTEGER, PRIMARY KEY(agent,key));",
        ).map_err(|_| FAILED)?;
        let salt: String = db
            .query_row("SELECT salt FROM identity WHERE id=1", [], |r| r.get(0))
            .map_err(|_| FAILED)?;
        if salt.len() != 64 || !salt.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(FAILED);
        }
        Ok(Self {
            salt,
            db: Mutex::new(db),
        })
    }

    fn transaction<T>(&self, action: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        let mut db = self.db.lock().map_err(|_| FAILED)?;
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| FAILED)?;
        let value = action(&tx)?;
        tx.commit().map_err(|_| FAILED)?;
        Ok(value)
    }

    // A positive timestamp identifies a recoverable receipt, zero a restored row,
    // and NULL a cleared receipt whose cutoff still suppresses older live data.
    fn merge(
        db: &Connection,
        live: Vec<HistoryObservation>,
    ) -> Result<HashMap<(Agent, String), HistoryObservation>> {
        let mut rows: HashMap<_, _> = live
            .into_iter()
            .map(|r| ((r.agent, r.key.clone()), r))
            .collect();
        let mut stmt = db
            .prepare("SELECT agent,key,cutoff,deleted_at FROM trash")
            .map_err(|_| FAILED)?;
        let mut receipts = stmt.query([]).map_err(|_| FAILED)?;
        while let Some(receipt) = receipts.next().map_err(|_| FAILED)? {
            let name: String = receipt.get(0).map_err(|_| FAILED)?;
            let Some(agent) = Agent::ALL.into_iter().find(|a| a.gateway_id() == name) else {
                continue;
            };
            let key: String = receipt.get(1).map_err(|_| FAILED)?;
            let cutoff: i64 = receipt.get(2).map_err(|_| FAILED)?;
            let deleted: Option<i64> = receipt.get(3).map_err(|_| FAILED)?;
            let identity = (agent, key.clone());
            if rows.get(&identity).is_some_and(|row| row.updated > cutoff) {
                continue;
            }
            if deleted == Some(0) {
                if rows.get(&identity).is_none_or(|row| row.updated != cutoff) {
                    rows.insert(
                        identity,
                        HistoryObservation {
                            agent,
                            key,
                            model: String::new(),
                            provider: None,
                            model_alias: None,
                            cost_usd: None,
                            metrics: Default::default(),
                            live: false,
                            updated: cutoff,
                        },
                    );
                }
            } else {
                rows.remove(&identity);
            }
        }
        Ok(rows)
    }

    pub(super) fn visible(&self, live: Vec<HistoryObservation>) -> Result<Vec<HistoryObservation>> {
        let db = self.db.lock().map_err(|_| FAILED)?;
        let mut rows: Vec<_> = Self::merge(&db, live)?.into_values().collect();
        rows.sort_unstable_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.key.cmp(&b.key)));
        Ok(rows)
    }

    pub(super) fn move_rows(
        &self,
        refs: &[GatewayRef],
        live: Vec<HistoryObservation>,
        now_ms: i64,
    ) -> Result<()> {
        if refs.is_empty() {
            return Err(STALE);
        }
        self.transaction(|tx| {
            let mut visible = Self::merge(tx, live)?;
            for r in refs {
                let observed = visible.remove(&(r.agent, r.key.clone())).ok_or(STALE)?;
                if observed.updated != r.updated {
                    return Err(STALE);
                }
                if now_ms.saturating_sub(r.updated) < 60_000 {
                    return Err("sessionHistory.gatewayActive");
                }
                tx.execute(
                    "INSERT INTO trash(agent,key,cutoff,deleted_at) VALUES(?1,?2,?3,?4)
                     ON CONFLICT(agent,key) DO UPDATE SET cutoff=excluded.cutoff,deleted_at=excluded.deleted_at",
                    params![r.agent.gateway_id(),r.key,r.updated,now_ms / 1000],
                ).map_err(|_| FAILED)?;
            }
            Ok(())
        })
    }

    pub(super) fn bin(&self, now: i64) -> Result<GatewayBin> {
        let db = self.db.lock().map_err(|_| FAILED)?;
        let mut stmt = db.prepare(
            "SELECT agent,key,cutoff,deleted_at FROM trash WHERE deleted_at>0 ORDER BY deleted_at DESC,key",
        ).map_err(|_| FAILED)?;
        let mut rows = stmt.query([]).map_err(|_| FAILED)?;
        let mut entries = Vec::new();
        let mut expired_count = 0;
        while let Some(r) = rows.next().map_err(|_| FAILED)? {
            let name: String = r.get(0).map_err(|_| FAILED)?;
            let Some(agent) = Agent::ALL.into_iter().find(|a| a.gateway_id() == name) else {
                continue;
            };
            let deleted_at: i64 = r.get(3).map_err(|_| FAILED)?;
            if deleted_at <= now - WEEK {
                expired_count += 1;
                continue;
            }
            entries.push(Entry {
                reference: GatewayRef {
                    agent,
                    key: r.get(1).map_err(|_| FAILED)?,
                    updated: r.get(2).map_err(|_| FAILED)?,
                },
                deleted_at,
            });
        }
        Ok(GatewayBin {
            entries,
            expired_count,
        })
    }

    pub(super) fn restore(&self, r: &GatewayRef, now: i64) -> Result<()> {
        let db = self.db.lock().map_err(|_| FAILED)?;
        let changed = db.execute(
            "UPDATE trash SET deleted_at=0 WHERE agent=?1 AND key=?2 AND cutoff=?3 AND deleted_at>?4",
            params![r.agent.gateway_id(), r.key, r.updated, now-WEEK],
        ).map_err(|_| FAILED)?;
        if changed == 1 {
            Ok(())
        } else {
            Err(STALE)
        }
    }

    pub(super) fn clear_expired(&self, now: i64) -> Result<()> {
        self.transaction(|tx| {
            tx.execute(
                "UPDATE trash SET deleted_at=NULL WHERE deleted_at>0 AND deleted_at<=?1",
                [now - WEEK],
            )
            .map_err(|_| FAILED)?;
            Ok(())
        })
    }
}
