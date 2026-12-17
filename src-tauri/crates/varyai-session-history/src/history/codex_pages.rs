use super::*;
use serde_json::Value;

use varyai_backend::codex_rollout::page_ids;

pub(super) fn group(
    home: &Dir,
    verifier: &publish::Verification,
    entries: &mut Vec<FileEntry>,
) -> bool {
    let mut groups = HashMap::<String, Vec<FileEntry>>::new();
    for entry in std::mem::take(entries) {
        let id = page_ids(&entry.path)
            .map_or(entry.id.as_str(), |(id, _)| id)
            .to_owned();
        groups.entry(id).or_default().push(entry);
    }
    let mut partial = false;
    for (id, mut files) in groups {
        if files.iter().all(|file| page_ids(&file.path).is_none()) {
            entries.extend(files);
            continue;
        }
        let selected = match verifier.rollout_leaf(&id) {
            Ok(Some(leaf)) => files.iter().position(|file| {
                page_ids(&file.path).map_or(id.as_str(), |(_, page)| page) == leaf
            }),
            Ok(None) => {
                let classified = files
                    .iter()
                    .map(|file| {
                        let first = open_unhashed(home, &file.path)?
                            .next()
                            .ok_or(STALE)??
                            .ok_or(UNSUPPORTED)?;
                        header(&first, &id)
                    })
                    .collect::<Result<Vec<_>>>();
                let Ok(classified) = classified else {
                    partial = true;
                    continue;
                };
                let roots: Vec<_> = classified
                    .iter()
                    .enumerate()
                    .filter(|(_, base)| base.is_none())
                    .map(|(i, _)| i)
                    .collect();
                (roots.len() == 1).then(|| roots[0])
            }
            Err(_) => {
                partial = true;
                continue;
            }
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

fn open_unhashed(home: &Dir, path: &Path) -> Result<journal::Journal> {
    journal::Journal::open_unhashed(home.open(path).map_err(|_| STALE)?, path)
}

fn chain<'a>(
    home: &Dir,
    file: &'a FileEntry,
    verifier: &publish::Verification,
) -> Result<Vec<(String, &'a Path, Option<Position>)>> {
    let mut by_path = HashMap::<String, &'a Path>::new();
    for path in
        std::iter::once(file.path.as_path()).chain(file.codex_pages.iter().map(PathBuf::as_path))
    {
        let page = match page_ids(path) {
            Some((thread, page)) if thread == file.id => page,
            Some(_) => return Err(UNSUPPORTED),
            None => file.id.as_str(),
        };
        if by_path.insert(page.to_owned(), path).is_some() {
            return Err(UNSUPPORTED);
        }
    }

    // When state_5.sqlite names the active leaf rollout for this thread, walk
    // backward from that leaf to its history_base=null root so dead revert
    // branches and superseded pre-revert rollouts are ignored.
    if let Some(leaf_id) = verifier.rollout_leaf(&file.id)? {
        let mut chain = Vec::new();
        let mut visited = HashSet::new();
        let mut current = leaf_id;
        let mut boundary: Option<Position> = None;
        loop {
            if !visited.insert(current.clone()) {
                return Err(UNSUPPORTED);
            }
            let path = *by_path.get(&current).ok_or(STALE)?;
            let first = open_unhashed(home, path)?
                .next()
                .ok_or(STALE)??
                .ok_or(UNSUPPORTED)?;
            let base = header(&first, &file.id)?;
            chain.push((current, path, boundary));
            match base {
                None => break,
                Some(pos) => {
                    current = pos.thread_id.clone();
                    boundary = Some(pos);
                }
            }
        }
        chain.reverse();
        return Ok(chain);
    }

    // Without an authoritative rollout_path, require every discovered page to
    // form a single unambiguous linear chain.
    let mut roots = Vec::new();
    let mut children = HashMap::<String, (String, &'a Path, Position)>::new();
    for (page, path) in &by_path {
        let first = open_unhashed(home, path)?
            .next()
            .ok_or(STALE)??
            .ok_or(UNSUPPORTED)?;
        match header(&first, &file.id)? {
            None => roots.push((page.clone(), *path)),
            Some(pos) => {
                if children
                    .insert(pos.thread_id.clone(), (page.clone(), *path, pos))
                    .is_some()
                {
                    return Err(UNSUPPORTED);
                }
            }
        }
    }
    if roots.len() != 1 {
        return Err(UNSUPPORTED);
    }
    let (mut current, mut path) = roots.pop().ok_or(UNSUPPORTED)?;
    let mut chain = Vec::new();
    let mut visited = HashSet::new();
    loop {
        if !visited.insert(current.clone()) {
            return Err(UNSUPPORTED);
        }
        if let Some((next, next_path, boundary)) = children.remove(&current) {
            chain.push((current, path, Some(boundary)));
            current = next;
            path = next_path;
        } else {
            chain.push((current, path, None));
            break;
        }
    }
    if !children.is_empty() || chain.len() != by_path.len() {
        return Err(UNSUPPORTED);
    }
    Ok(chain)
}

pub(super) fn rollout_leaf_id(raw: &str, thread_id: &str) -> Result<Option<String>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let basename = trimmed.rsplit(['/', '\\']).next().ok_or(UNSUPPORTED)?;
    let logical = compression::logical(Path::new(basename));
    if let Some((thread, page)) = page_ids(logical) {
        if thread != thread_id {
            return Err(STALE);
        }
        return Ok(Some(page.to_owned()));
    }
    let stem = logical
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_suffix(".jsonl"))
        .filter(|stem| stem.starts_with("rollout-"))
        .ok_or(UNSUPPORTED)?;
    let trailing = stem
        .len()
        .checked_sub(36)
        .and_then(|start| stem.get(start..))
        .ok_or(UNSUPPORTED)?;
    if trailing == thread_id {
        Ok(Some(thread_id.to_owned()))
    } else {
        Err(STALE)
    }
}

pub(super) fn card_paths(
    verifier: &publish::Verification,
    home: &Dir,
    file: &FileEntry,
) -> (PathBuf, PathBuf, bool) {
    if let Ok(chain) = chain(home, file, verifier) {
        if let (Some((_, first, _)), Some((_, leaf, _))) = (chain.first(), chain.last()) {
            return (first.to_path_buf(), leaf.to_path_buf(), chain.len() > 1);
        }
    }
    (
        file.path.clone(),
        file.path.clone(),
        !file.codex_pages.is_empty(),
    )
}

pub(super) fn load(
    home: &Dir,
    file: &FileEntry,
    export: Option<bool>,
    verifier: &publish::Verification,
) -> Result<(native::Parsed, String)> {
    load_mode(home, file, export, verifier, None, None, true)
        .map(|(parsed, revision, _)| (parsed, revision))
}

pub(super) fn search(
    home: &Dir,
    file: &FileEntry,
    verifier: &publish::Verification,
    needle: &str,
) -> Result<bool> {
    load_mode(home, file, None, verifier, Some(needle), None, false).map(|(_, _, found)| found)
}

#[cfg(test)]
pub(super) fn usage(
    home: &Dir,
    root: &Path,
    file: &FileEntry,
    budget: &mut usize,
) -> Option<Vec<(String, varyai_backend::proxy::usage::TokenUsage)>> {
    usage_with_verifier(home, &publish::Verification::new(root), file, budget).map(|u| u.events)
}

pub(super) fn usage_with_verifier(
    home: &Dir,
    verifier: &publish::Verification,
    file: &FileEntry,
    budget: &mut usize,
) -> Option<varyai_ops::services::session_usage_codex::CodexHistoryUsage> {
    let mut bytes = Vec::new();
    load_mode(
        home,
        file,
        None,
        verifier,
        None,
        Some((&mut bytes, budget)),
        false,
    )
    .ok()?;
    varyai_ops::services::session_usage_codex::history_usage_with_total(
        &file.path, &file.id, &bytes,
    )
}

pub(super) fn activity_timestamp(
    home: &Dir,
    file: &FileEntry,
    verifier: &publish::Verification,
) -> Result<Option<u64>> {
    let chain = chain(home, file, verifier)?;
    let mut scanner = activity::CodexActivityScanner::new(&file.id);
    let mut previous: Option<Position> = None;
    for (_, path, boundary) in chain {
        let mut probe = open_unhashed(home, path)?;
        let first = probe.next().ok_or(STALE)??.ok_or(UNSUPPORTED)?;
        let base_ordinal = if first["ordinal"].as_u64() == Some(0) {
            0
        } else {
            previous.as_ref().map_or(0, |pos| pos.end_ordinal_exclusive)
        };
        if boundary
            .as_ref()
            .is_some_and(|limit| limit.end_ordinal_exclusive <= base_ordinal)
        {
            return Err(STALE);
        }
        let mut reader = open_unhashed(home, path)?;
        let mut count = 0_usize;
        loop {
            let expected_global = base_ordinal.checked_add(count).ok_or(UNSUPPORTED)?;
            if boundary
                .as_ref()
                .is_some_and(|limit| expected_global >= limit.end_ordinal_exclusive)
            {
                break;
            }
            let Some(raw) = reader.next_raw_line()? else {
                break;
            };
            let local = count;
            count += 1;
            if local == 0 {
                let line = raw.ok_or(UNSUPPORTED)?;
                let first_val: Value = serde_json::from_slice(line).map_err(|_| UNSUPPORTED)?;
                if header(&first_val, &file.id)? != previous {
                    return Err(STALE);
                }
                if previous.is_none() {
                    scanner.process_value(&first_val)?;
                }
                continue;
            }
            if let Some(line) = raw {
                scanner.process_raw_line(line)?;
            }
        }
        let next_ordinal = base_ordinal.checked_add(count).ok_or(UNSUPPORTED)?;
        if count == 0
            || boundary.as_ref().is_some_and(|limit| {
                limit.end_byte_offset != reader.offset()
                    || limit.end_ordinal_exclusive != next_ordinal
            })
        {
            return Err(STALE);
        }
        reader.finish()?;
        previous = boundary;
    }
    scanner.finish()
}

fn load_mode(
    home: &Dir,
    file: &FileEntry,
    export: Option<bool>,
    verifier: &publish::Verification,
    search: Option<&str>,
    mut usage: Option<(&mut Vec<u8>, &mut usize)>,
    verify: bool,
) -> Result<(native::Parsed, String, bool)> {
    let chain = chain(home, file, verifier)?;
    let leaf_id = chain.last().map(|(id, _, _)| id.clone()).ok_or(STALE)?;
    let mut digest = verify.then(Sha256::new);
    let mut complete = true;
    let mut emitted_ordinal = 0_u64;
    let mut previous: Option<Position> = None;
    let mut last_size = 0;
    let mut last_next_ordinal = 0;
    let mut last_current = 0;
    let mut pages = chain.into_iter();
    let mut active = None;
    let mut next_record = || -> Result<Option<Option<Value>>> {
        loop {
            if active.is_none() {
                let Some((page, path, boundary)) = pages.next() else {
                    return Ok(None);
                };
                let mut probe = open_unhashed(home, path)?;
                let first = probe.next().ok_or(STALE)??.ok_or(UNSUPPORTED)?;
                let base_ordinal = if first["ordinal"].as_u64() == Some(0) {
                    0
                } else {
                    previous.as_ref().map_or(0, |pos| pos.end_ordinal_exclusive)
                };
                if boundary
                    .as_ref()
                    .is_some_and(|limit| limit.end_ordinal_exclusive <= base_ordinal)
                {
                    return Err(STALE);
                }
                if let Some(digest) = digest.as_mut() {
                    digest.update(page.as_bytes());
                }
                let reader = if verify {
                    open(home, path)?
                } else {
                    open_unhashed(home, path)?
                };
                active = Some((reader, base_ordinal, boundary, 0_usize));
            }
            let (reader, base_ordinal, boundary, count) = active.as_mut().ok_or(STALE)?;
            let expected_global = base_ordinal.checked_add(*count).ok_or(UNSUPPORTED)?;
            if boundary
                .as_ref()
                .is_none_or(|limit| expected_global < limit.end_ordinal_exclusive)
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
                        complete &= value["ordinal"].as_u64() == Some(expected_global as u64);
                        if local == 0 && previous.is_some() {
                            continue;
                        }
                        if value.is_object() {
                            value["ordinal"] = emitted_ordinal.into();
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
                    } else {
                        complete = false;
                    }
                    emitted_ordinal += 1;
                    return Ok(Some(record));
                }
            }
            let (reader, base_ordinal, boundary, count) = active.take().ok_or(STALE)?;
            let next_ordinal = base_ordinal.checked_add(count).ok_or(UNSUPPORTED)?;
            if count == 0
                || boundary.as_ref().is_some_and(|limit| {
                    limit.end_byte_offset != reader.offset()
                        || limit.end_ordinal_exclusive != next_ordinal
                })
            {
                return Err(STALE);
            }
            let (hash, size, whole, current_size) = reader.finish()?;
            if let Some(digest) = digest.as_mut() {
                digest.update(hash.as_bytes());
            }
            if boundary.is_none() {
                complete &= whole;
                last_size = size;
                last_next_ordinal = next_ordinal;
                last_current = current_size;
            }
            previous = boundary;
        }
    };
    let records = std::iter::from_fn(|| next_record().transpose());
    let (mut parsed, found) = if let Some(needle) = search {
        (
            native::Parsed::empty(true, None),
            native::search_records(&file.id, records, needle)?,
        )
    } else {
        (
            native::decode_records(Agent::Codex, &file.id, records, true, export)?,
            false,
        )
    };
    if verify {
        parsed.complete &= if parsed.paginated {
            complete
                && verifier.page_verified(
                    &file.id,
                    &leaf_id,
                    last_next_ordinal,
                    last_size,
                    last_current,
                )
        } else {
            complete && verifier.verified(&file.id, &parsed, last_size, last_current)
        };
    }
    let revision = digest
        .map(|d| format!("{:x}", d.finalize()))
        .unwrap_or_default();
    Ok((parsed, revision, found))
}
