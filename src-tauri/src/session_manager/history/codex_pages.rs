use super::*;
use serde_json::Value;

use crate::codex_rollout::page_ids;

pub(super) fn group(home: &Dir, root: &Path, entries: &mut Vec<FileEntry>) -> bool {
    let mut groups = HashMap::<String, Vec<FileEntry>>::new();
    for entry in std::mem::take(entries) {
        let id = page_ids(&entry.path)
            .map_or(entry.id.as_str(), |(id, _)| id)
            .to_owned();
        groups.entry(id).or_default().push(entry);
    }
    let verifier = publish::Verification::new(root);
    let mut partial = false;
    for (id, mut files) in groups {
        if files.iter().all(|file| page_ids(&file.path).is_none()) {
            entries.extend(files);
            continue;
        }
        let classified = files
            .iter()
            .map(|file| {
                let first = open(home, &file.path)?
                    .next()
                    .ok_or(STALE)??
                    .ok_or(UNSUPPORTED)?;
                Ok((
                    page_ids(&file.path)
                        .map_or(id.as_str(), |(_, page)| page)
                        .to_owned(),
                    header(&first, &id)?,
                ))
            })
            .collect::<Result<Vec<_>>>();
        let Ok(classified) = classified else {
            partial = true;
            continue;
        };
        let leaf = match verifier.rollout_leaf(&id) {
            Ok(leaf) => leaf,
            Err(_) => {
                partial = true;
                continue;
            }
        };
        let selected = if let Some(leaf) = leaf {
            classified.iter().position(|(page, _)| *page == leaf)
        } else {
            let roots: Vec<_> = classified
                .iter()
                .enumerate()
                .filter(|(_, (_, base))| base.is_none())
                .map(|(index, _)| index)
                .collect();
            (roots.len() == 1).then(|| roots[0])
        };
        let Some(selected) = selected else {
            partial = true;
            continue;
        };
        // Keep all candidates for validated chain resolution; independent superseded
        // roots may be ignored only with an authoritative native rollout selector.
        let mut primary = files.remove(selected);
        primary.id = id;
        for file in files {
            primary.modified = primary.modified.max(file.modified);
            primary.codex_pages.push(file.path);
        }
        // A standalone replacement still uses logical-thread decoding.
        entries.push(primary);
    }
    partial
}

pub(super) fn uses_pages(file: &FileEntry) -> bool {
    !file.codex_pages.is_empty() || page_ids(&file.path).is_some()
}

#[derive(Clone, Deserialize, PartialEq)]
struct Position {
    thread_id: String,
    end_ordinal_exclusive: usize,
    end_byte_offset: usize,
}

fn header(record: &Value, id: &str) -> Result<Option<Position>> {
    let meta = &record["payload"];
    if record["type"] != "session_meta"
        || meta["id"] != id
        || meta["source"].get("subagent").is_some()
    {
        return Err(UNSUPPORTED);
    }
    if !matches!(
        meta["history_mode"].as_str(),
        None | Some("legacy" | "paginated")
    ) {
        return Err(UNSUPPORTED);
    }
    let position: Option<Position> =
        serde_json::from_value(meta["history_base"].clone()).map_err(|_| UNSUPPORTED)?;
    if position
        .as_ref()
        .is_some_and(|base| !canonical_id(&base.thread_id) || meta["history_mode"] != "paginated")
    {
        return Err(UNSUPPORTED);
    }
    Ok(position)
}

fn open(home: &Dir, path: &Path) -> Result<journal::Journal> {
    journal::Journal::open(home.open(path).map_err(|_| STALE)?, path)
}

fn chain<'a>(
    home: &Dir,
    file: &'a FileEntry,
    verifier: &publish::Verification,
) -> Result<Vec<(String, &'a Path, Option<Position>)>> {
    let mut files = HashMap::new();
    for path in
        std::iter::once(file.path.as_path()).chain(file.codex_pages.iter().map(PathBuf::as_path))
    {
        let page = page_ids(path).map_or(file.id.as_str(), |(_, page)| page);
        let first = open(home, path)?.next().ok_or(STALE)??.ok_or(UNSUPPORTED)?;
        if files
            .insert(page.to_owned(), (path, header(&first, &file.id)?))
            .is_some()
        {
            return Err(UNSUPPORTED);
        }
    }
    let mut leaf = verifier.rollout_leaf(&file.id)?;
    if leaf.is_none() {
        let parents: HashSet<_> = files
            .values()
            .filter_map(|(_, base)| base.as_ref().map(|b| b.thread_id.as_str()))
            .collect();
        let leaves: Vec<_> = files
            .keys()
            .filter(|id| !parents.contains(id.as_str()))
            .cloned()
            .collect();
        if leaves.len() != 1 {
            return Err(UNSUPPORTED);
        }
        leaf = leaves.into_iter().next();
    }
    let mut current = leaf.ok_or(UNSUPPORTED)?;
    let mut boundary = None;
    let mut result = Vec::new();
    let mut visited = HashSet::new();
    loop {
        if !visited.insert(current.clone()) {
            return Err(UNSUPPORTED);
        }
        let (path, base) = files.get(&current).ok_or(STALE)?;
        result.push((current, *path, boundary));
        match base {
            Some(base) => {
                current = base.thread_id.clone();
                boundary = Some(base.clone());
            }
            None => break,
        }
    }
    if verifier.rollout_leaf(&file.id)?.is_none() && visited.len() != files.len() {
        return Err(UNSUPPORTED);
    }
    result.reverse();
    Ok(result)
}

pub(super) fn load(
    home: &Dir,
    file: &FileEntry,
    export: Option<bool>,
    verifier: &publish::Verification,
) -> Result<(native::Parsed, String)> {
    load_mode(home, file, export, verifier, None)
}

pub(super) fn usage(
    home: &Dir,
    root: &Path,
    file: &FileEntry,
    budget: &mut usize,
) -> Option<Vec<(String, crate::proxy::usage::TokenUsage)>> {
    let mut bytes = Vec::new();
    load_mode(
        home,
        file,
        None,
        &publish::Verification::new(root),
        Some((&mut bytes, budget)),
    )
    .ok()?;
    crate::services::session_usage_codex::history_usage_events(&file.path, &file.id, &bytes)
}

fn load_mode(
    home: &Dir,
    file: &FileEntry,
    export: Option<bool>,
    verifier: &publish::Verification,
    mut usage: Option<(&mut Vec<u8>, &mut usize)>,
) -> Result<(native::Parsed, String)> {
    let pages = chain(home, file, verifier)?;
    let current = pages.last().map(|(id, _, _)| id.clone()).ok_or(STALE)?;
    let mut digest = Sha256::new();
    let mut complete = true;
    let mut ordinal = 0_u64;
    let mut previous: Option<Position> = None;
    let mut last_size = 0;
    let mut last_records = 0;
    let mut last_current = 0;
    let mut pages = pages.into_iter();
    let mut active = None;
    let mut next_record = || -> Result<Option<Option<Value>>> {
        loop {
            if active.is_none() {
                let Some((page, path, boundary)) = pages.next() else {
                    return Ok(None);
                };
                digest.update(page.as_bytes());
                active = Some((open(home, path)?, boundary, 0_usize));
            }
            let (reader, boundary, count) = active.as_mut().ok_or(STALE)?;
            if !boundary
                .as_ref()
                .is_some_and(|limit| *count == limit.end_ordinal_exclusive)
            {
                let before = reader.offset();
                if let Some(record) = reader.next() {
                    if let Some((_, budget)) = usage.as_mut() {
                        **budget = budget
                            .checked_sub(reader.offset().saturating_sub(before))
                            .ok_or(UNSUPPORTED)?;
                    }
                    let mut record = record?;
                    let local = *count;
                    *count += 1;
                    if local == 0
                        && header(record.as_ref().ok_or(UNSUPPORTED)?, &file.id)? != previous
                    {
                        return Err(STALE);
                    }
                    if let Some(value) = record.as_mut() {
                        complete &= value["ordinal"].as_u64() == Some(local as u64);
                        if local == 0 && previous.is_some() {
                            continue;
                        }
                        if value.is_object() {
                            value["ordinal"] = ordinal.into();
                        }
                        if let Some((bytes, budget)) = usage.as_mut() {
                            if matches!(
                                value["type"].as_str(),
                                Some("session_meta" | "turn_context")
                            ) || (value["type"] == "event_msg"
                                && value["payload"]["type"] == "token_count")
                            {
                                let mut record = value.clone();
                                if record["type"] == "session_meta" {
                                    record["payload"]["history_base"] = Value::Null;
                                }
                                let encoded =
                                    serde_json::to_vec(&record).map_err(|_| UNSUPPORTED)?;
                                let len = encoded.len().checked_add(1).ok_or(UNSUPPORTED)?;
                                **budget = budget.checked_sub(len).ok_or(UNSUPPORTED)?;
                                bytes.extend_from_slice(&encoded);
                                bytes.push(b'\n');
                            }
                        }
                    }
                    ordinal += 1;
                    return Ok(Some(record));
                }
            }
            let (reader, boundary, count) = active.take().ok_or(STALE)?;
            if count == 0
                || boundary.as_ref().is_some_and(|limit| {
                    limit.end_byte_offset != reader.offset() || limit.end_ordinal_exclusive != count
                })
            {
                return Err(STALE);
            }
            let (hash, size, whole, current_size) = reader.finish()?;
            digest.update(hash.as_bytes());
            if boundary.is_none() {
                complete &= whole;
                last_size = size;
                last_records = count;
                last_current = current_size;
            }
            previous = boundary;
        }
    };
    let records = std::iter::from_fn(|| next_record().transpose());
    let mut parsed = native::decode_records(Agent::Codex, &file.id, records, true, export)?;
    parsed.complete &= if parsed.paginated {
        complete
            && verifier.page_verified(&file.id, &current, last_records, last_size, last_current)
    } else {
        verifier.verified(&file.id, &parsed, last_size, last_current)
    };
    Ok((parsed, format!("{:x}", digest.finalize())))
}
