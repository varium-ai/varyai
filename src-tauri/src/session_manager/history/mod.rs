mod native;
mod publish;
#[cfg(test)]
mod tests;
use super::access::{Agent, Grant};
use cap_std::fs::Dir;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    io::Read,
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub type Result<T, E = &'static str> = std::result::Result<T, E>;
const FAILED: &str = "sessionHistory.readFailed";
const UNSUPPORTED: &str = "sessionHistory.incomplete";
const STALE: &str = "sessionHistory.changed";
const MAX_BYTES: usize = 24 * 1024 * 1024;
const HEAD: usize = 48 * 1024;
const PAGE: usize = 60;
#[derive(Clone, Debug)]
struct Turn {
    role: String,
    text: String,
    images: Vec<String>,
    at: String,
}
impl Turn {
    fn text(role: &str, text: &str, at: &str) -> Self {
        Self {
            role: role.into(),
            text: text.into(),
            at: at.into(),
            images: vec![],
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reference {
    pub agent: Agent,
    key: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    reference: Reference,
    title: String,
    project: Option<String>,
    updated: u64,
    archived: bool,
    pub native_id: String,
    pub match_key: Option<String>,
}
#[derive(Serialize)]
pub struct Page {
    pub rows: Vec<Row>,
    next: Option<usize>,
    partial: bool,
}
#[derive(Serialize)]
pub struct Message {
    role: String,
    text: String,
    images: usize,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    messages: Vec<Message>,
    next: Option<usize>,
    complete: bool,
    revision: String,
    project: Option<String>,
}

struct FileEntry {
    id: String,
    path: PathBuf,
    key: String,
    modified: u64,
}
fn store(root: &Path) -> Result<Dir> {
    Dir::open_ambient_dir(root, cap_std::ambient_authority()).map_err(|_| FAILED)
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn walk(home: &Dir, agent: Agent, root: &Path) -> Result<(Vec<FileEntry>, bool)> {
    let mut dirs = match agent {
        Agent::Codex => vec![
            PathBuf::from("sessions"),
            PathBuf::from("archived_sessions"),
        ],
        Agent::Claude => vec![PathBuf::from("projects")],
    };
    let mut rows = Vec::new();
    let mut partial = false;
    let mut visited = 0;
    while let Some(dir) = dirs.pop() {
        match home.symlink_metadata(&dir) {
            Ok(m) if !m.is_dir() => {
                partial = true;
                continue;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                partial = true;
                continue;
            }
            _ => (),
        }
        let depth = dir.components().count();
        let Ok(entries) = home.read_dir(&dir) else {
            partial = true;
            continue;
        };
        for entry in entries {
            visited += 1;
            if visited > 200_000 {
                return Err("sessionHistory.limit");
            }
            let Ok(entry) = entry else {
                partial = true;
                continue;
            };
            let path = dir.join(entry.file_name());
            let Ok(ty) = entry.file_type() else {
                partial = true;
                continue;
            };
            if ty.is_dir() {
                if (agent == Agent::Claude && depth == 1)
                    || (agent == Agent::Codex
                        && depth < 4
                        && entry.file_name().to_str().is_some_and(|s| {
                            !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
                        }))
                {
                    dirs.push(path);
                }
                continue;
            }
            if !ty.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let Some(stem) = name.strip_suffix(".jsonl") else {
                if name.ends_with(".jsonl.zst") {
                    partial = true;
                }
                continue;
            };
            let id = match agent {
                Agent::Claude if depth == 2 => stem,
                Agent::Codex if stem.starts_with("rollout-") => {
                    stem.get(stem.len().saturating_sub(36)..).unwrap_or("")
                }
                _ => continue,
            };
            if !canonical_id(id) {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                partial = true;
                continue;
            };
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.into_std().duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let key =
                digest(format!("{agent:?}\0{}\0{}", root.display(), path.display()).as_bytes());
            rows.push(FileEntry {
                id: id.into(),
                path,
                key,
                modified,
            });
        }
    }
    Ok((rows, partial))
}
fn canonical_id(s: &str) -> bool {
    Uuid::parse_str(s).is_ok_and(|u| u.to_string() == s)
}
fn read(home: &Dir, path: &Path, limit: usize) -> Result<(Vec<u8>, bool)> {
    let file = home.open(path).map_err(|_| STALE)?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err(STALE);
    }
    let mut b = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut b)
        .map_err(|_| FAILED)?;
    let whole = b.len() <= limit;
    if !whole {
        b.truncate(
            b[..limit]
                .iter()
                .rposition(|c| *c == b'\n')
                .map_or(0, |n| n + 1),
        );
    }
    Ok((b, whole))
}
fn locate(home: &Dir, root: &Path, r: &Reference) -> Result<FileEntry> {
    let (rows, _) = walk(home, r.agent, root)?;
    let pos = rows.iter().position(|v| v.key == r.key).ok_or(STALE)?;
    if rows.iter().filter(|v| v.id == rows[pos].id).count() != 1 {
        return Err("sessionHistory.duplicate");
    }
    rows.into_iter().nth(pos).ok_or(STALE)
}
pub fn list(agent: Agent, offset: usize) -> Result<Page> {
    let grant = Grant::acquire(agent)?;
    let home = store(&grant.root)?;
    let (mut files, mut partial) = walk(&home, agent, &grant.root)?;
    let mut seen = HashSet::new();
    let mut duplicates = HashSet::new();
    for f in &files {
        if !seen.insert(&f.id) {
            duplicates.insert(f.id.clone());
        }
    }
    drop(seen);
    partial |= !duplicates.is_empty();
    files.retain(|f| !duplicates.contains(&f.id));
    files.sort_unstable_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.key.cmp(&b.key)));
    let end = offset.saturating_add(PAGE);
    let next = (end < files.len()).then_some(end);
    let mut rows = Vec::new();
    for f in files.into_iter().skip(offset).take(PAGE) {
        let parsed =
            read(&home, &f.path, HEAD).and_then(|(b, w)| native::decode(agent, &f.id, &b, w));
        match parsed {
            Ok(parsed) => rows.push(Row {
                reference: Reference { agent, key: f.key },
                native_id: f.id.clone(),
                match_key: None,
                title: parsed.title.unwrap_or(f.id),
                project: parsed.cwd,
                updated: f.modified,
                archived: f.path.starts_with("archived_sessions"),
            }),
            Err(_) => partial = true,
        };
    }
    grant.finish(|| {
        Ok(Page {
            rows,
            next,
            partial,
        })
    })
}

struct Snapshot {
    parsed: native::Parsed,
    revision: String,
    file: FileEntry,
}
fn snapshot(home: &Dir, root: &Path, r: &Reference) -> Result<Snapshot> {
    let file = locate(home, root, r)?;
    let (b, whole) = read(home, &file.path, MAX_BYTES)?;
    let mut parsed = native::decode(r.agent, &file.id, &b, whole)?;
    if r.agent == Agent::Codex && !publish::verified_history(root, &file.id, &parsed, b.len()) {
        parsed.complete = false;
    }
    Ok(Snapshot {
        parsed,
        file,
        revision: digest(&b),
    })
}
pub fn detail(r: Reference, offset: usize) -> Result<Detail> {
    let grant = Grant::acquire(r.agent)?;
    let s = snapshot(&store(&grant.root)?, &grant.root, &r)?;
    let end = offset.saturating_add(40);
    let next = (end < s.parsed.turns.len()).then_some(end);
    let mut complete = s.parsed.complete && !s.parsed.turns.is_empty();
    let messages = s
        .parsed
        .turns
        .into_iter()
        .skip(offset)
        .take(40)
        .map(|t| Message {
            role: t.role,
            text: t.text.chars().take(65536).collect(),
            images: t.images.len(),
        })
        .collect();
    complete &= s.parsed.cwd.as_deref().is_some_and(|s| safe_cwd(s).is_ok());
    grant.finish(|| {
        Ok(Detail {
            messages,
            next,
            complete,
            revision: s.revision,
            project: s.parsed.cwd,
        })
    })
}

fn safe_cwd(cwd: &str) -> Result<&Path> {
    let p = Path::new(cwd);
    if cwd.chars().any(char::is_control) || !super::access::is_local_absolute(p) || !p.is_dir() {
        return Err("sessionHistory.projectMissing");
    }
    Ok(p)
}
pub use publish::{action, Action, Receipt};
