//! Only explicit native subagent relationships establish ownership. A fork stays independent.
use super::*;
use serde_json::Value;
use std::io::{BufRead, BufReader};

pub(crate) fn owned(
    home: &Dir,
    root: &Path,
    agent: Agent,
    selected: &FileEntry,
) -> Result<Vec<(String, PathBuf)>> {
    if agent == Agent::Codex {
        return codex::owned(home, root, selected);
    }
    let mut children: HashMap<String, Vec<(String, PathBuf)>> = HashMap::new();
    let mut markers: HashMap<String, Vec<String>> = HashMap::new();
    let grok = agent == Agent::Grok;
    let paths = if grok {
        sources::readonly::grok_summaries(home)?
    } else {
        let (files, partial) = walk_files(home, agent, root)?;
        if partial {
            return Err(UNSUPPORTED);
        }
        files.into_iter().map(|f| f.path).collect()
    };
    let mut budget = 64 << 20;
    let mut selected_seen = false;
    let mut ids = HashMap::<String, usize>::new();
    let mut invalid_codex_ids = HashSet::new();
    let mut unassigned = Vec::new();
    for path in paths {
        let folder = path.parent().ok_or(STALE)?;
        let (dir, name) = files::parent(home, &path)?;
        let file = sources::pi::regular(&dir, Path::new(&name))?;
        let bytes = if grok {
            let (bytes, complete) = compression::prefix(file, &path, 1 << 20)?;
            if !complete {
                return Err(UNSUPPORTED);
            }
            bytes
        } else {
            // Rollout instructions can make the first line much larger than the history preview.
            let len = file.metadata().map_err(|_| STALE)?.len();
            let mut line = Vec::new();
            BufReader::new(compression::reader(file, &path, len)?.take(2 << 20))
                .read_until(b'\n', &mut line)
                .map_err(|_| FAILED)?;
            line
        };
        budget = usize::checked_sub(budget, bytes.len()).ok_or("sessionHistory.limit")?;
        let header: Value = serde_json::from_slice(&bytes).map_err(|_| UNSUPPORTED)?;
        let (id, parent) = match agent {
            Agent::Grok => {
                let id = header["info"]["id"]
                    .as_str()
                    .filter(|s| canonical_id(s))
                    .ok_or(STALE)?;
                if folder.file_name().and_then(|s| s.to_str()) != Some(id) {
                    return Err(STALE);
                }
                if let Ok(m) = dir.symlink_metadata("subagents") {
                    if !m.is_dir() {
                        return Err(STALE);
                    }
                    let sub = sources::pi::child(&dir, Path::new("subagents"))?;
                    for entry in sub.entries().map_err(|_| FAILED)? {
                        budget = budget.checked_sub(1).ok_or("sessionHistory.limit")?;
                        let name = entry.map_err(|_| FAILED)?.file_name();
                        if let Some(child) = name
                            .to_str()
                            .map(|n| n.strip_suffix(".json").unwrap_or(n))
                            .filter(|s| canonical_id(s))
                        {
                            markers.entry(child.into()).or_default().push(id.into());
                        }
                    }
                }
                let subagent = header["session_kind"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("subagent"));
                let parent = subagent
                    .then(|| header["parent_session_id"].as_str())
                    .flatten();
                if subagent && parent.is_none() {
                    unassigned.push((id.to_owned(), folder.to_owned()));
                }
                (id, parent)
            }
            Agent::DeepseekHarness => {
                let id = header["id"].as_str().ok_or(STALE)?;
                if header["type"] != "session"
                    || folder.file_name().and_then(|n| n.to_str()) != Some(id)
                {
                    return Err(STALE);
                }
                let parent = (header["delegationDepth"].as_u64().unwrap_or(0) > 0)
                    .then(|| header["parentSession"].as_str())
                    .flatten();
                (id, parent)
            }
            Agent::Codex => {
                let meta = &header["payload"];
                let id = meta["id"].as_str().ok_or(STALE)?;
                if header["type"] != "session_meta" || !canonical_id(id) {
                    return Err(STALE);
                }
                let parent = meta
                    .pointer("/source/subagent/thread_spawn/parent_thread_id")
                    .and_then(Value::as_str);
                if !compression::logical(&path)
                    .file_stem()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.ends_with(id))
                {
                    // Old editor journals can keep a copied header under a new
                    // filename. They are never mutation targets. An ambiguous
                    // selected/owned identity must still fail closed.
                    if path == selected.path || id == selected.id || parent.is_some() {
                        return Err(STALE);
                    }
                    invalid_codex_ids.insert(id.to_owned());
                    continue;
                }
                (id, parent)
            }
            _ => return Err(UNSUPPORTED),
        };
        selected_seen |= id == selected.id
            && if grok {
                selected.path.parent() == Some(folder)
            } else {
                path == selected.path
            };
        *ids.entry(id.to_owned()).or_default() += 1;
        if let Some(parent) = parent {
            let artifact = if agent == Agent::Codex {
                path
            } else {
                folder.to_owned()
            };
            children
                .entry(parent.into())
                .or_default()
                .push((id.into(), artifact));
        }
    }
    if !selected_seen {
        return Err(STALE);
    }
    for (id, path) in unassigned {
        if let Some(owners) = markers.get(&id) {
            if owners.len() != 1 {
                return Err(STALE);
            }
            children
                .entry(owners[0].clone())
                .or_default()
                .push((id, path));
        }
    }
    let mut result = vec![(
        selected.id.clone(),
        if agent == Agent::Codex {
            selected.path.clone()
        } else {
            selected.path.parent().ok_or(STALE)?.into()
        },
    )];
    let mut seen = HashSet::from([selected.id.clone()]);
    let mut i = 0;
    while i < result.len() {
        if invalid_codex_ids.contains(&result[i].0) {
            return Err(STALE);
        }
        if ids.get(&result[i].0) != Some(&1) {
            return Err("sessionHistory.duplicate");
        }
        for item in children.remove(&result[i].0).unwrap_or_default() {
            if !seen.insert(item.0.clone()) {
                return Err(STALE);
            }
            result.push(item);
        }
        i += 1;
    }
    Ok(result)
}
