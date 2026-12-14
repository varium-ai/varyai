use super::*;
use serde_json::Value;

fn page_ids(path: &Path) -> Option<(&str, &str)> {
    let stem = compression::logical(path).file_stem()?.to_str()?;
    let (prefix, page) = stem.rsplit_once('_')?;
    let thread = prefix.get(prefix.len().checked_sub(36)?..)?;
    (canonical_id(thread) && canonical_id(page)).then_some((thread, page))
}

pub(super) fn group(entries: &mut Vec<FileEntry>) -> bool {
    let mut pages = HashMap::<String, Vec<(PathBuf, u64)>>::new();
    entries.retain(|entry| {
        let Some((thread, _)) = page_ids(&entry.path) else {
            return true;
        };
        pages
            .entry(thread.to_owned())
            .or_default()
            .push((entry.path.clone(), entry.modified));
        false
    });
    for entry in entries {
        if let Some(parts) = pages.remove(&entry.id) {
            for (path, modified) in parts {
                entry.modified = entry.modified.max(modified);
                entry.codex_pages.push(path);
            }
        }
    }
    !pages.is_empty()
}

#[derive(Deserialize, PartialEq)]
struct Position {
    thread_id: String,
    end_ordinal_exclusive: usize,
    end_byte_offset: usize,
}

fn header(record: &Value, id: &str) -> Result<Option<Position>> {
    let meta = &record["payload"];
    if record["type"] != "session_meta"
        || meta["id"] != id
        || meta["history_mode"] != "paginated"
        || meta["source"].get("subagent").is_some()
    {
        return Err(UNSUPPORTED);
    }
    serde_json::from_value(meta["history_base"].clone()).map_err(|_| UNSUPPORTED)
}

fn open(home: &Dir, path: &Path) -> Result<journal::Journal> {
    journal::Journal::open(home.open(path).map_err(|_| STALE)?, path)
}

pub(super) fn load(
    home: &Dir,
    file: &FileEntry,
    export: Option<bool>,
    verifier: &publish::Verification,
) -> Result<(native::Parsed, String)> {
    let mut children = HashMap::new();
    let mut ids = HashSet::from([file.id.as_str()]);
    for path in &file.codex_pages {
        let (_, page) = page_ids(path).ok_or(UNSUPPORTED)?;
        let first = open(home, path)?.next().ok_or(STALE)??.ok_or(UNSUPPORTED)?;
        let position = header(&first, &file.id)?.ok_or(UNSUPPORTED)?;
        if !ids.insert(page)
            || children
                .insert(position.thread_id.clone(), (page, path, position))
                .is_some()
        {
            return Err(UNSUPPORTED);
        }
    }
    let mut current = file.id.as_str();
    let mut path = &file.path;
    let mut pages = Vec::new();
    while let Some((next, next_path, boundary)) = children.remove(current) {
        pages.push((current, path, Some(boundary)));
        current = next;
        path = next_path;
    }
    if !children.is_empty() {
        return Err(UNSUPPORTED);
    }
    pages.push((current, path, None));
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
                if let Some(record) = reader.next() {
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
    parsed.complete &= complete
        && verifier.page_verified(&file.id, current, last_records, last_size, last_current);
    Ok((parsed, format!("{:x}", digest.finalize())))
}
