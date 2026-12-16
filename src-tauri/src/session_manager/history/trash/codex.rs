//! Permanent native thread cleanup is separate from recoverable rollout recycling.
use super::*;
use rusqlite::{Connection, OpenFlags, OptionalExtension};

pub(super) fn legacy_title(
    root: &Path,
    home: &Dir,
    bin: &Dir,
    plan: &files::Manifest,
    id: &str,
) -> Option<String> {
    // The logical pathname retains archive decoding; validate the staged
    // session before reading its optional native title metadata.
    let (slot, path) = plan.paths.iter().enumerate().find(|(_, path)| {
        compression::logical(path)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .is_some_and(|stem| stem.starts_with("rollout-") && stem.ends_with(id))
    })?;
    let file = sources::pi::regular(bin, Path::new(&format!("item-{slot}"))).ok()?;
    let (bytes, whole) = compression::prefix(file, path, HEAD).ok()?;
    let parsed = native::decode(Agent::Codex, id, &bytes, whole).ok()?;
    titles::codex_title(home, root, id).or_else(|| {
        // A bounded root prefix cannot resolve the selected page chain.
        (!parsed.paginated && plan.paths.len() == 1)
            .then(|| parsed.title.and_then(|title| titles::label(&title, id)))
            .flatten()
    })
}

fn same_rollout(saved: &Path, expected: &Path) -> bool {
    if saved == expected {
        return true;
    }
    #[cfg(windows)]
    {
        // The original file is staged in the bin, so canonicalizing it is impossible.
        // Accept only the namespace spelling of an absolute local drive path.
        fn drive_path(path: &Path) -> Option<&Path> {
            use std::path::{Component, Prefix};
            let mut parts = path.components();
            let Component::Prefix(prefix) = parts.next()? else {
                return None;
            };
            if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
                || parts.next() != Some(Component::RootDir)
                || !parts.all(|part| matches!(part, Component::Normal(_)))
            {
                return None;
            }
            let text = path.to_str()?;
            Some(Path::new(text.strip_prefix(r"\\?\").unwrap_or(text)))
        }
        drive_path(saved).is_some_and(|path| Some(path) == drive_path(expected))
    }
    #[cfg(not(windows))]
    false
}

pub(super) fn recoverable(root: &Path, bin: &Dir, plan: &files::Manifest) -> Result<()> {
    files::require_staged(bin, plan)?;
    process_threads(root, bin, plan, None)
}

pub(super) fn purge(
    root: &Path,
    bin: &Dir,
    plan: &files::Manifest,
    mut begin: impl FnMut() -> Result<()>,
) -> Result<()> {
    process_threads(root, bin, plan, Some(&mut begin))
}

fn process_threads(
    root: &Path,
    bin: &Dir,
    plan: &files::Manifest,
    mut begin: Option<&mut dyn FnMut() -> Result<()>>,
) -> Result<()> {
    let home = store(root)?;
    let config = match home.open("config.toml") {
        Ok(file) => {
            let mut text = String::new();
            file.take((1 << 20) + 1)
                .read_to_string(&mut text)
                .map_err(|_| FAILED)?;
            if text.len() > 1 << 20 {
                return Err(UNSUPPORTED);
            }
            text
        }
        Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
        Err(_) => return Err(STALE),
    };
    let mut owned = Vec::new();
    for (i, path) in plan.paths.iter().enumerate() {
        let logical = compression::logical(path);
        if !logical.extension().is_some_and(|v| v == "jsonl") {
            continue;
        }
        let slot = format!("item-{i}");
        let missing =
            matches!(bin.symlink_metadata(&slot), Err(e) if e.kind() == ErrorKind::NotFound);
        if missing {
            // A retry may follow successful database cleanup and partial file
            // removal. Missing evidence permits absence checks, never deletion.
            let stem = logical.file_stem().and_then(|v| v.to_str()).ok_or(STALE)?;
            let id = stem.get(stem.len().saturating_sub(36)..).ok_or(STALE)?;
            if !canonical_id(id) || !stem.starts_with("rollout-") {
                return Err(STALE);
            }
            owned.push((id.to_owned(), root.join(path), true));
            continue;
        }
        let file = match sources::pi::regular(bin, Path::new(&slot)) {
            Ok(file) => file,
            Err(_) => return Err(STALE),
        };
        let len = file.metadata().map_err(|_| STALE)?.len();
        let mut line = Vec::new();
        use std::io::BufRead;
        std::io::BufReader::new(compression::reader(file, path, len)?.take(2 << 20))
            .read_until(b'\n', &mut line)
            .map_err(|_| FAILED)?;
        let header: serde_json::Value = serde_json::from_slice(&line).map_err(|_| STALE)?;
        let id = header
            .pointer("/payload/id")
            .and_then(|v| v.as_str())
            .ok_or(STALE)?;
        if header["type"] != "session_meta"
            || !canonical_id(id)
            || !logical
                .file_stem()
                .and_then(|v| v.to_str())
                .is_some_and(|v| v.ends_with(id))
        {
            return Err(STALE);
        }
        owned.push((id.to_owned(), root.join(path), false));
    }
    if owned.is_empty() {
        return Err(STALE);
    }
    let recovering = begin.is_none();
    let mut verified = false;
    for path in crate::codex_state_db::codex_state_db_paths(root, &config) {
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => (),
            _ => return Err(STALE),
        }
        for suffix in ["-wal", "-shm", "-journal"] {
            let side = PathBuf::from(format!("{}{suffix}", path.to_string_lossy()));
            match fs::symlink_metadata(side) {
                Err(e) if e.kind() == ErrorKind::NotFound => (),
                Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => (),
                _ => return Err(STALE),
            }
        }
        let mut db = Connection::open_with_flags(
            &path,
            (if recovering {
                OpenFlags::SQLITE_OPEN_READ_ONLY
            } else {
                OpenFlags::SQLITE_OPEN_READ_WRITE
            }) | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|_| FAILED)?;
        db.busy_timeout(std::time::Duration::from_secs(2))
            .map_err(|_| FAILED)?;
        db.execute_batch("PRAGMA foreign_keys=ON")
            .map_err(|_| FAILED)?;
        let tx = db
            .transaction_with_behavior(if recovering {
                rusqlite::TransactionBehavior::Deferred
            } else {
                rusqlite::TransactionBehavior::Immediate
            })
            .map_err(|_| FAILED)?;
        let mut matched = 0;
        for (id, rollout, missing) in &owned {
            let saved = tx
                .query_row("SELECT rollout_path FROM threads WHERE id=?1", [id], |r| {
                    r.get::<_, String>(0)
                })
                .optional()
                .map_err(|_| UNSUPPORTED)?;
            let Some(saved) = saved else {
                continue;
            };
            if *missing {
                log::warn!("[HistoryTrash] agent=codex stage=missing_staged_rollout");
                return Err(STALE);
            }
            // Codex retains the original JSONL name after compressing a rollout.
            // A newly created file at that name belongs to the live store.
            let logical = compression::logical(rollout);
            if !same_rollout(Path::new(&saved), rollout)
                && (logical == rollout
                    || !same_rollout(Path::new(&saved), logical)
                    || !matches!(fs::symlink_metadata(logical), Err(e) if e.kind() == ErrorKind::NotFound))
            {
                log::warn!(
                    "[HistoryTrash] agent=codex stage=rollout_identity compressed={}",
                    logical != rollout
                );
                return Err(STALE);
            }
            matched += 1;
            if recovering {
                continue;
            }
            // Native foreign keys cascade tools/attachments. Older auxiliary
            // tables have no foreign keys, so delete only exact owned IDs.
            for (table, condition) in [
                (
                    "thread_spawn_edges",
                    "parent_thread_id=?1 OR child_thread_id=?1",
                ),
                ("thread_read_receipts", "thread_id=?1"),
                ("session_model_ids", "session_id=?1"),
            ] {
                let exists: bool = tx
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
                        [table],
                        |r| r.get(0),
                    )
                    .map_err(|_| FAILED)?;
                if exists {
                    tx.execute(&format!("DELETE FROM {table} WHERE {condition}"), [id])
                        .map_err(|_| FAILED)?;
                }
            }
            tx.execute(
                "DELETE FROM threads WHERE id=?1 AND rollout_path=?2",
                rusqlite::params![id, saved],
            )
            .map_err(|_| FAILED)?;
        }
        if recovering {
            // Old builds marked a purge before validating ownership. Every staged
            // thread must still have its original row before allowing a restore.
            if matched != owned.len() {
                return Err(STALE);
            }
            verified = true;
        } else if matched > 0 {
            // Persist the transition just before the first irreversible commit.
            if let Some(mark_purging) = begin.take() {
                mark_purging()?;
            }
        }
        tx.commit().map_err(|_| FAILED)?;
    }
    if recovering && !verified {
        return Err(STALE);
    }
    if let Some(mark_purging) = begin {
        mark_purging()?;
    }
    Ok(())
}
