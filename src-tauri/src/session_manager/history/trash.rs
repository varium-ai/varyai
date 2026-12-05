//! Vary's device-local visibility index. The canonical native UUID survives archive moves
//! and lets each gateway runtime compute its own salted match key, even after expiry.
use super::*;
use std::{collections::BTreeMap, fs, io::ErrorKind};

const RETENTION: u64 = 7 * 24 * 60 * 60;

#[derive(Serialize, Deserialize)]
pub(super) struct Deleted {
    key: String,
    deleted_at: u64,
}

impl Deleted {
    fn expired(&self, now: u64) -> bool {
        now.saturating_sub(self.deleted_at) >= RETENTION
    }
}

// A null value retains only the suppressed UUID. Never persist transcript-derived labels or paths.
pub(super) type Index = BTreeMap<String, Option<Deleted>>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TrashEntry {
    reference: Reference,
    title: Option<String>,
    project: Option<String>,
    deleted_at: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TrashList {
    pub(super) entries: Vec<TrashEntry>,
    pub(super) hidden_match_keys: Vec<String>,
    pub(super) expired_count: usize,
}

// Vary keeps a reversible visibility index. Limit its native actions to record
// kinds with a trash or forget operation in the upstream session manager.
pub(super) fn eligible_with(
    agent: Agent,
    file: &FileEntry,
    cli_present: impl FnOnce(&'static str) -> bool,
) -> bool {
    match agent {
        Agent::Claude | Agent::Codex | Agent::Grok | Agent::Pi | Agent::Omp => true,
        Agent::Opencode => !cli_present("opencode"),
        Agent::Kimi => !cli_present("kimi"),
        Agent::Hermes => !cli_present("hermes"),
        _ => sources::readonly::recycle_eligible(agent, &file.path),
    }
}

pub(super) fn eligible(agent: Agent, file: &FileEntry) -> bool {
    eligible_with(agent, file, handoff::cli_present)
}

fn now() -> u64 {
    chrono::Utc::now().timestamp().max(0) as u64
}

pub(super) fn index_path(agent: Agent, scope: &str) -> PathBuf {
    crate::config::get_device_config_dir()
        .join("session-history-trash")
        .join(format!("{agent:?}-{scope}.json"))
}

pub(super) fn load(grant: &Grant) -> Result<Index> {
    match fs::read(index_path(grant.agent, &grant.scope)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| FAILED),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Index::new()),
        Err(_) => Err(FAILED),
    }
}

// Grant::finish serializes the entire read/modify/replace with other writers and revocations.
fn update(grant: &Grant, change: impl FnOnce(&mut Index) -> Result<bool>) -> Result<()> {
    grant.finish(|| {
        let mut index = load(grant)?;
        if change(&mut index)? {
            crate::config::atomic_write_private(
                &index_path(grant.agent, &grant.scope),
                &serde_json::to_vec(&index).map_err(|_| FAILED)?,
            )
            .map_err(|_| FAILED)?;
        }
        Ok(())
    })
}

pub(super) fn ensure_visible(grant: &Grant, id: &str) -> Result<()> {
    if load(grant)?.contains_key(id) {
        return Err(STALE);
    }
    Ok(())
}

struct Selection {
    by_key: HashMap<String, FileEntry>,
    duplicates: HashSet<String>,
}

impl Selection {
    fn read(grant: &Grant, home: &Dir, refs: &[Reference]) -> Result<Self> {
        let mut keys = HashSet::new();
        for r in refs {
            r.validate(grant.agent)?;
            keys.insert(&r.key);
        }
        let (files, _) = if keys.is_empty() {
            (Vec::new(), false)
        } else {
            walk(home, grant.agent, &grant.root)?
        };
        let duplicates = duplicate_ids(&files);
        let by_key = files
            .into_iter()
            .filter(|f| keys.contains(&f.key))
            .map(|f| (f.key.clone(), f))
            .collect();
        Ok(Self { by_key, duplicates })
    }

    fn get(&self, r: &Reference) -> Result<&FileEntry> {
        let file = self.by_key.get(&r.key).ok_or(STALE)?;
        if self.duplicates.contains(&file.id) {
            return Err("sessionHistory.duplicate");
        }
        Ok(file)
    }
}

pub(crate) fn list(agent: Agent, match_key: impl Fn(&str) -> String) -> Result<TrashList> {
    let grant = Grant::acquire(agent)?;
    let index = load(&grant)?;
    let now = now();
    let mut entries = Vec::new();
    let mut expired_count = 0;
    let mut hidden_match_keys = Vec::with_capacity(index.len());
    let mut active = HashMap::new();
    for (id, record) in index {
        hidden_match_keys.push(match_key(&id));
        if let Some(deleted) = record {
            if deleted.expired(now) {
                expired_count += 1;
            } else {
                active.insert(id, entries.len());
                entries.push(TrashEntry {
                    reference: Reference {
                        agent,
                        key: deleted.key,
                    },
                    title: None,
                    project: None,
                    deleted_at: deleted.deleted_at,
                });
            }
        }
    }
    // Labels are optional if the original file is gone or ambiguous. The index remains restorable.
    if !active.is_empty() {
        let home = store(&grant.root)?;
        let (files, _) = walk(&home, agent, &grant.root)?;
        let duplicates = duplicate_ids(&files);
        let mut rows: Vec<_> = files
            .iter()
            .filter(|f| active.contains_key(&f.id) && !duplicates.contains(&f.id))
            .filter_map(|f| display_row(agent, &grant.root, &home, f, &mut 0).ok())
            .collect();
        if agent == Agent::Codex && !rows.is_empty() {
            titles::codex(&home, &grant.root, &mut rows);
        }
        for row in rows {
            let entry = &mut entries[active[&row.native_id]];
            entry.title = row.title;
            entry.project = row.project;
        }
    }
    entries.sort_by_key(|e| std::cmp::Reverse(e.deleted_at));
    grant.finish(|| {
        Ok(TrashList {
            entries,
            hidden_match_keys,
            expired_count,
        })
    })
}

pub(crate) fn move_sessions(agent: Agent, references: Vec<Reference>) -> Result<()> {
    move_at(agent, references, now())
}

pub(super) fn move_at(agent: Agent, references: Vec<Reference>, deleted_at: u64) -> Result<()> {
    let grant = Grant::acquire(agent)?;
    let home = store(&grant.root)?;
    let files = Selection::read(&grant, &home, &references)?;
    let mut additions = BTreeMap::new();
    let mut installed = None;
    for r in references {
        let file = files.get(&r)?;
        if !additions.contains_key(&file.id) {
            // Match the list's identity check, including rejection of unsupported native origins.
            if !eligible_with(agent, file, |tool| {
                *installed.get_or_insert_with(|| crate::commands::session_cli(tool).is_ok())
            }) {
                return Err(UNSUPPORTED);
            }
            display_row(agent, &grant.root, &home, file, &mut 0)?;
            additions.insert(
                file.id.clone(),
                Some(Deleted {
                    key: r.key,
                    deleted_at,
                }),
            );
        }
    }
    update(&grant, |index| {
        additions.retain(|id, _| !index.contains_key(id));
        let changed = !additions.is_empty();
        index.append(&mut additions);
        Ok(changed)
    })
}

pub(crate) fn restore(reference: Reference) -> Result<()> {
    let grant = Grant::acquire(reference.agent)?;
    reference.validate(grant.agent)?;
    update(&grant, |index| {
        let now = now();
        let count = index.len();
        index.retain(|_, item| {
            !item
                .as_ref()
                .is_some_and(|d| d.key == reference.key && !d.expired(now))
        });
        if index.len() == count {
            return Err(STALE);
        }
        Ok(true)
    })
}

pub(crate) fn clear_expired(agent: Agent) -> Result<()> {
    let grant = Grant::acquire(agent)?;
    update(&grant, |index| {
        let now = now();
        let mut changed = false;
        for item in index.values_mut() {
            if item.as_ref().is_some_and(|d| d.expired(now)) {
                *item = None;
                changed = true;
            }
        }
        Ok(changed)
    })
}

pub(crate) fn short_sessions(agent: Agent, references: Vec<Reference>) -> Result<Vec<Reference>> {
    let grant = Grant::acquire(agent)?;
    let home = store(&grant.root)?;
    let files = Selection::read(&grant, &home, &references)?;
    let hidden = load(&grant)?;
    let verifier = publish::Verification::new(&grant.root);
    let mut selected = Vec::new();
    let mut seen = HashSet::new();
    for r in references {
        let Ok(file) = files.get(&r) else { continue };
        if !seen.insert(&file.id) || hidden.contains_key(&file.id) {
            continue;
        }
        if !eligible(agent, file) {
            continue;
        }
        if !matches!(agent, Agent::Codex | Agent::Claude) {
            if sources::load(agent, &grant.root, &home, file, None).is_ok_and(|(p, _)| p.is_short())
            {
                selected.push(r);
            }
            continue;
        }
        let Ok((bytes, true)) = read(&home, &file.path, MAX_BYTES) else {
            continue;
        };
        if decode_full(agent, &verifier, file, &bytes, true).is_ok_and(|p| p.is_short()) {
            selected.push(r);
        }
    }
    grant.finish(|| Ok(selected))
}
