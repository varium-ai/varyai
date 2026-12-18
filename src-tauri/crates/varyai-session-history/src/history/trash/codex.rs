//! Permanent native thread cleanup is separate from recoverable rollout recycling.
use super::*;
use rusqlite::{Connection, OpenFlags, OptionalExtension};

pub(crate) fn legacy_title(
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

fn filename_id(path: &Path) -> Result<&str> {
    if let Some((thread, _)) = varyai_backend::codex_rollout::page_ids(path) {
        return Ok(thread);
    }
    let stem = compression::logical(path)
        .file_stem()
        .and_then(|v| v.to_str())
        .ok_or(STALE)?;
    let id = stem.get(stem.len().saturating_sub(36)..).ok_or(STALE)?;
    if !stem.starts_with("rollout-") || !canonical_id(id) {
        return Err(STALE);
    }
    Ok(id)
}

/// Decode only the bounded identity record, using the original compression format.
fn identity(dir: &Dir, slot: &Path, path: &Path) -> Result<serde_json::Value> {
    let file = sources::pi::regular(dir, slot)?;
    let len = file.metadata().map_err(|_| STALE)?.len();
    let mut line = Vec::new();
    use std::io::BufRead;
    std::io::BufReader::new(compression::reader(file, path, len)?.take(2 << 20))
        .read_until(10, &mut line)
        .map_err(|_| FAILED)?;
    let header: serde_json::Value = serde_json::from_slice(&line).map_err(|_| STALE)?;
    if header["type"] != "session_meta"
        || header["payload"]["id"].as_str() != Some(filename_id(path)?)
    {
        return Err(STALE);
    }
    Ok(header)
}

pub(crate) fn owned(
    home: &Dir,
    root: &Path,
    selected: &FileEntry,
) -> Result<Vec<(String, PathBuf)>> {
    let (entries, partial) = walk_files(home, Agent::Codex, root)?;
    if partial {
        return Err(UNSUPPORTED);
    }
    let mut paths = HashSet::new();
    for entry in entries {
        for variant in compression::variants(compression::logical(&entry.path)) {
            if files::exists(home, &variant)? {
                paths.insert(variant);
            }
        }
    }
    let mut groups = HashMap::<String, Vec<PathBuf>>::new();
    let mut parents = HashMap::<String, Option<String>>::new();
    let mut pages = HashMap::<(String, String), PathBuf>::new();
    let mut page_metadata = HashMap::new();
    let mut ancestry = HashMap::new();
    let mut bases = Vec::new();
    let mut invalid = HashSet::new();
    let mut budget = 64_usize << 20;
    for path in paths {
        let (dir, name) = files::parent(home, &path)?;
        let header = match identity(&dir, Path::new(&name), &path) {
            Ok(header) => header,
            Err(error) => {
                // Copied editor journals cannot establish native ownership.
                if let Ok(id) = filename_id(&path) {
                    invalid.insert(id.to_owned());
                }
                let file = sources::pi::regular(&dir, Path::new(&name))?;
                let (bytes, _) = compression::prefix(file, &path, 2 << 20)?;
                budget = budget
                    .checked_sub(bytes.len())
                    .ok_or("sessionHistory.limit")?;
                if let Some(id) = bytes
                    .split(|b| *b == 10)
                    .next()
                    .and_then(|line| serde_json::from_slice::<serde_json::Value>(line).ok())
                    .and_then(|v| v["payload"]["id"].as_str().map(str::to_owned))
                {
                    invalid.insert(id);
                    continue;
                }
                return Err(error);
            }
        };
        budget = budget
            .checked_sub(header.to_string().len())
            .ok_or("sessionHistory.limit")?;
        let meta = &header["payload"];
        let id = meta["id"].as_str().ok_or(STALE)?.to_owned();
        if varyai_backend::codex_rollout::page_ids(&path).is_some()
            && meta["history_mode"] != "paginated"
        {
            invalid.insert(id.clone());
        }
        let parent = meta
            .pointer("/source/subagent/thread_spawn/parent_thread_id")
            .and_then(|v| v.as_str())
            .map(str::to_owned);
        if parent.as_ref().is_some_and(|p| !canonical_id(p)) {
            return Err(STALE);
        }
        if let Some(previous) = parents.insert(id.clone(), parent.clone()) {
            if previous != parent {
                invalid.insert(id.clone());
            }
        }
        let page = varyai_backend::codex_rollout::page_ids(&path)
            .map_or(id.as_str(), |(_, page)| page)
            .to_owned();
        let logical = compression::logical(&path).to_path_buf();
        let page_key = (id.clone(), page.clone());
        let evidence = (
            parent.clone(),
            meta["history_mode"].clone(),
            meta["history_base"].clone(),
        );
        if let Some(previous) = page_metadata.insert(page_key.clone(), evidence.clone()) {
            if previous != evidence {
                invalid.insert(id.clone());
            }
        }
        ancestry.insert(
            page_key,
            meta["history_base"]["thread_id"]
                .as_str()
                .map(str::to_owned),
        );
        if let Some(previous) = pages.insert((id.clone(), page), logical.clone()) {
            if previous != logical {
                invalid.insert(id.clone());
            }
        }
        if !matches!(
            meta["history_mode"].as_str(),
            None | Some("legacy" | "paginated")
        ) {
            invalid.insert(id.clone());
        }
        if !meta["history_base"].is_null() {
            if meta["history_mode"] != "paginated"
                || meta["history_base"]["end_ordinal_exclusive"]
                    .as_u64()
                    .is_none()
                || meta["history_base"]["end_byte_offset"].as_u64().is_none()
            {
                invalid.insert(id.clone());
            }
            bases.push((
                id.clone(),
                meta["history_base"]["thread_id"]
                    .as_str()
                    .unwrap_or("")
                    .to_owned(),
            ));
        }
        groups.entry(id).or_default().push(path);
    }
    for (id, base) in bases {
        if !pages.contains_key(&(id.clone(), base)) {
            invalid.insert(id);
        }
    }
    for (id, page) in pages.keys() {
        let mut visited = HashSet::new();
        let mut current = Some(page.clone());
        while let Some(page) = current {
            budget = budget.checked_sub(1).ok_or("sessionHistory.limit")?;
            if !visited.insert(page.clone()) {
                invalid.insert(id.clone());
                break;
            }
            current = ancestry.get(&(id.clone(), page)).cloned().flatten();
        }
    }
    if !groups
        .get(&selected.id)
        .is_some_and(|paths| paths.contains(&selected.path))
    {
        return Err(STALE);
    }
    let mut result = Vec::new();
    let mut pending = vec![selected.id.clone()];
    let mut seen = HashSet::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id.clone()) || invalid.contains(&id) {
            return Err(STALE);
        }
        let mut paths = groups.remove(&id).ok_or(STALE)?;
        paths.sort();
        result.extend(paths.into_iter().map(|path| (id.clone(), path)));
        pending.extend(
            parents
                .iter()
                .filter(|(_, parent)| parent.as_deref() == Some(&id))
                .map(|(child, _)| child.clone()),
        );
    }
    Ok(result)
}

#[cfg(all(test, windows))]
#[test]
fn staged_rollout_accepts_only_equivalent_drive_namespace_paths() {
    assert!(same_rollout(
        Path::new(r"\\?\C:\fixture\rollout.jsonl"),
        Path::new(r"C:\fixture\rollout.jsonl")
    ));
    assert!(!same_rollout(
        Path::new(r"\\?\C:\fixture\other.jsonl"),
        Path::new(r"C:\fixture\rollout.jsonl")
    ));
    assert!(!same_rollout(
        Path::new(r"\\?\C:\fixture\..\rollout.jsonl"),
        Path::new(r"C:\rollout.jsonl")
    ));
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

pub(crate) fn recoverable(root: &Path, bin: &Dir, plan: &files::Manifest) -> Result<()> {
    files::require_staged(bin, plan)?;
    process_threads(root, bin, plan, None)
}

pub(crate) fn purge(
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
    let mut owned = BTreeMap::<String, Vec<(PathBuf, bool)>>::new();
    for (i, path) in plan.paths.iter().enumerate() {
        if !compression::logical(path)
            .extension()
            .is_some_and(|v| v == "jsonl")
        {
            continue;
        }
        let slot = format!("item-{i}");
        let missing =
            matches!(bin.symlink_metadata(&slot), Err(e) if e.kind() == ErrorKind::NotFound);
        let id = filename_id(path)?;
        if !missing {
            identity(bin, Path::new(&slot), path)?;
        }
        owned
            .entry(id.to_owned())
            .or_default()
            .push((root.join(path), missing));
    }
    if owned.is_empty() {
        return Err(STALE);
    }
    // Even if a thread row has already gone, a newly created source must not
    // be confused with captured history or reported as permanently removed.
    for rollouts in owned.values() {
        for (rollout, _) in rollouts {
            for variant in compression::variants(compression::logical(rollout)) {
                if !matches!(fs::symlink_metadata(variant), Err(e) if e.kind() == ErrorKind::NotFound)
                {
                    return Err(STALE);
                }
            }
        }
    }
    let recovering = begin.is_none();
    let mut verified = false;
    for path in varyai_backend::codex_state_db::codex_state_db_paths(root, &config) {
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
        for (id, rollouts) in &owned {
            let saved = tx
                .query_row("SELECT rollout_path FROM threads WHERE id=?1", [id], |r| {
                    r.get::<_, String>(0)
                })
                .optional()
                .map_err(|_| UNSUPPORTED)?;
            let Some(saved) = saved else {
                continue;
            };
            if rollouts.iter().any(|(_, missing)| *missing) {
                log::warn!("[HistoryTrash] agent=codex stage=missing_staged_rollout");
                return Err(STALE);
            }
            // Codex retains the original JSONL name after compressing a rollout.
            // A newly created file at that name belongs to the live store.
            if !rollouts.iter().any(|(rollout, _)| {
                let logical = compression::logical(rollout);
                same_rollout(Path::new(&saved), rollout)
                    || (logical != rollout && same_rollout(Path::new(&saved), logical)
                        && matches!(fs::symlink_metadata(logical), Err(e) if e.kind() == ErrorKind::NotFound))
            }) {
                log::warn!("[HistoryTrash] agent=codex stage=rollout_identity");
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
