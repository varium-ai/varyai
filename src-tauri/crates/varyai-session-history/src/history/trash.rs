//! Native session trash and legacy device-local visibility records.
mod archive;
mod catalog;
mod claude_desktop;
mod codex;
#[cfg(test)]
mod codex_pages_tests;
mod family;
pub(super) mod files;
mod kimi;
#[cfg(test)]
mod kimi_tests;
mod qoder;
#[cfg(test)]
mod tests;
pub(super) mod workbuddy;
use super::*;
use std::{collections::BTreeMap, fs, io::ErrorKind};

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
enum Phase {
    #[default]
    Ready,
    StagingPurge,
    Purging,
    Restored,
    Purged,
    GatewayCutoff,
    NativeDeleting,
    CodexStaging,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Deleted {
    pub(super) key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    native_key: Option<String>,
    deleted_at: u64,
    #[serde(default)]
    root_index: usize,
    #[serde(default)]
    gateway_cutoff: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    manifest: Option<String>,
    #[serde(default)]
    phase: Phase,
}

// A null value retains only the suppressed UUID. Never persist transcript-derived labels or paths.
pub(super) type Index = BTreeMap<String, Option<Deleted>>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashEntry {
    pub(super) reference: Reference,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) native_reference: Option<Reference>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) workbuddy_token: Option<String>,
    title: Option<String>,
    project: Option<String>,
    deleted_at: u64,
    pub(super) cleanup_effect: Effect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Effect {
    NativeRecycle,
    NativeArchive,
    WorkbuddyDeferred,
    VaryOnly,
    Unsupported,
}

pub(crate) fn classify_claude_desktop_path(root: &Path, rel_path: &Path) -> Effect {
    let probe = FileEntry {
        codex_pages: vec![],
        id: String::new(),
        path: rel_path.to_path_buf(),
        key: String::new(),
        modified: 0,
        model: None,
        archived: false,
        summary: None,
    };
    match store(root).and_then(|home| claude_desktop::artifacts(&home, &probe)) {
        Ok((_, Some(_))) => Effect::NativeArchive,
        Ok((_, None)) => Effect::NativeRecycle,
        Err(_) => Effect::VaryOnly,
    }
}

pub(super) fn effect(agent: Agent, root: &Path, file: &FileEntry) -> Effect {
    if let Some(plugin) = crate::plugin::global_history_registry()
        .and_then(|registry| registry.get_for_agent(agent))
    {
        return plugin.session_trash().classify_effect(root, &file.path);
    }
    if !native_eligible(agent, file) {
        return Effect::VaryOnly;
    }
    match agent {
        Agent::Opencode if file.path.starts_with("storage/session") => Effect::NativeRecycle,
        Agent::Hermes
            if file.path.starts_with("sessions")
                && matches!(root.join("state.db").symlink_metadata(), Err(e) if e.kind() == ErrorKind::NotFound) =>
        {
            Effect::NativeRecycle
        }
        agent if vary_only(agent) => Effect::VaryOnly,
        Agent::Workbuddy | Agent::WorkbuddyAi => Effect::WorkbuddyDeferred,
        Agent::ClaudeDesktop => {
            match store(root).and_then(|home| claude_desktop::artifacts(&home, file)) {
                Ok((_, Some(_))) => Effect::NativeArchive,
                Ok((_, None)) => Effect::NativeRecycle,
                Err(_) => Effect::VaryOnly,
            }
        }
        Agent::Kimi if !compression::packed(&file.path) => Effect::NativeArchive,
        _ => Effect::NativeRecycle,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashList {
    pub(super) entries: Vec<TrashEntry>,
    pub(super) hidden_match_keys: Vec<String>,
    hidden_through: BTreeMap<String, u64>,
}

fn vary_only(agent: Agent) -> bool {
    matches!(
        agent,
        Agent::Hermes
            | Agent::Openclaw
            | Agent::Trae
            | Agent::TraeIntl
            | Agent::Opencode
            | Agent::Zcode
    )
}

pub(super) fn eligible(_agent: Agent, _file: &FileEntry) -> bool {
    true
}

fn native_eligible(agent: Agent, file: &FileEntry) -> bool {
    if let Some(plugin) = crate::plugin::global_history_registry()
        .and_then(|registry| registry.get_for_agent(agent))
    {
        return plugin.session_trash().is_native_eligible(&file.path);
    }
    match agent {
        agent if vary_only(agent) => true,
        Agent::Claude
        | Agent::Codex
        | Agent::Grok
        | Agent::Pi
        | Agent::Omp
        | Agent::Gemini
        | Agent::Qwen
        | Agent::Zcode => true,
        _ => sources::readonly::recycle_eligible(agent, &file.path),
    }
}

fn now() -> u64 {
    chrono::Utc::now().timestamp().max(0) as u64
}

pub(super) fn index_path(agent: Agent, scope: &str) -> PathBuf {
    varyai_backend::config::get_device_config_dir()
        .join("session-history-trash")
        .join(format!("{agent:?}-{scope}.json"))
}

fn grant_index_path(grant: &Grant) -> PathBuf {
    let use_root_digest = crate::plugin::global_history_registry()
        .and_then(|registry| registry.get_for_agent(grant.agent))
        .map(|plugin| plugin.session_trash().uses_root_digest_index_scope())
        .unwrap_or(grant.agent == Agent::Zcode);
    // ZCode's trash belongs to its original task index across transcript permission upgrades.
    if use_root_digest {
        return index_path(
            grant.agent,
            &digest(grant.root.to_string_lossy().as_bytes()),
        );
    }
    index_path(grant.agent, &grant.scope)
}

pub(super) fn load(grant: &Grant) -> Result<Index> {
    match fs::read(grant_index_path(grant)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| FAILED),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Index::new()),
        Err(_) => Err(FAILED),
    }
}

pub(super) fn ensure_visible(grant: &Grant, id: &str) -> Result<()> {
    if hides_native(&load(grant)?, id) {
        return Err(STALE);
    }
    Ok(())
}

pub(super) fn hides_native(index: &Index, id: &str) -> bool {
    index.get(id).is_some_and(|entry| {
        entry
            .as_ref()
            .is_none_or(|d| d.phase != Phase::GatewayCutoff)
    })
}

struct Selection {
    by_key: HashMap<String, (usize, FileEntry)>,
    duplicates: HashSet<String>,
}

impl Selection {
    fn read(grant: &Grant, refs: &[Reference]) -> Result<Self> {
        let mut keys = HashSet::new();
        for r in refs {
            r.validate(grant.agent)?;
            keys.insert(&r.key);
        }
        let mut by_key = HashMap::new();
        let mut seen = HashSet::new();
        let mut duplicates = HashSet::new();
        if !keys.is_empty() {
            for (i, root) in std::iter::once(&grant.root)
                .chain(&grant.additional_roots)
                .enumerate()
            {
                for f in walk(&store(root)?, grant.agent, root)?.0 {
                    if !seen.insert(f.id.clone()) {
                        duplicates.insert(f.id.clone());
                    }
                    if keys.contains(&f.key) {
                        by_key.insert(f.key.clone(), (i, f));
                    }
                }
            }
        }
        Ok(Self { by_key, duplicates })
    }

    fn get(&self, r: &Reference) -> Result<&(usize, FileEntry)> {
        let file = self.by_key.get(&r.key).ok_or(STALE)?;
        if self.duplicates.contains(&file.1.id) {
            return Err("sessionHistory.duplicate");
        }
        Ok(file)
    }
}

fn owner_root(grant: &Grant, index: usize) -> Result<&Path> {
    std::iter::once(&grant.root)
        .chain(&grant.additional_roots)
        .nth(index)
        .map(PathBuf::as_path)
        .ok_or(STALE)
}

pub fn list(agent: Agent, match_key: impl Fn(&str) -> String) -> Result<TrashList> {
    list_entries(agent, match_key).inspect_err(|code| {
        log::warn!("[HistoryTrash] agent={agent:?} action=list code={code}");
    })
}

fn list_entries(agent: Agent, match_key: impl Fn(&str) -> String) -> Result<TrashList> {
    let grant = Grant::acquire(agent)?;
    let index = load(&grant)?;
    let mut entries = Vec::new();
    let mut hidden_match_keys = Vec::with_capacity(index.len());
    let mut active = HashMap::new();
    let mut hidden_through = BTreeMap::new();
    for (id, record) in index {
        let key = match_key(&id);
        hidden_match_keys.push(key.clone());
        if let Some(deleted) = record {
            if let Some(cutoff) = deleted.gateway_cutoff {
                hidden_through.insert(key, cutoff);
            }
            if deleted.phase == Phase::GatewayCutoff {
                continue;
            }
            let (title, project, cleanup_effect) = if agent == Agent::Zcode {
                // Legacy labels are optional: missing manifests must not prevent
                // clearing a local receipt after an interrupted native deletion.
                let plan = deleted.manifest.as_deref().and_then(|hash| {
                    let owner = store(owner_root(&grant, deleted.root_index).ok()?).ok()?;
                    let bin = files::bin(&owner, &deleted.key, false).ok()?;
                    files::read(&bin, hash).ok()
                });
                if let Some(plan) = plan {
                    (plan.title, plan.project, Effect::VaryOnly)
                } else {
                    active.insert(id.clone(), entries.len());
                    (None, None, Effect::VaryOnly)
                }
            } else if matches!(deleted.phase, Phase::Restored | Phase::Purged) {
                (
                    None,
                    None,
                    if deleted.manifest.is_some() {
                        Effect::NativeRecycle
                    } else {
                        Effect::VaryOnly
                    },
                )
            } else if let Some(hash) = &deleted.manifest {
                let owner = store(owner_root(&grant, deleted.root_index)?)?;
                let bin = files::bin(&owner, &deleted.key, false)?;
                let mut plan = files::read(&bin, hash)?;
                if agent == Agent::Codex && plan.title.is_none() {
                    plan.title = codex::legacy_title(
                        owner_root(&grant, deleted.root_index)?,
                        &owner,
                        &bin,
                        &plan,
                        &id,
                    );
                }
                if agent == Agent::Kimi && plan.title.is_none() {
                    plan.title = kimi::legacy_title(&owner, &bin, &plan, &id);
                }
                if matches!(agent, Agent::Qoder | Agent::Qwen) && plan.title.is_none() {
                    plan.title = plan.paths.first().and_then(|path| {
                        sources::readonly::staged_journal_title(agent, &bin, path, &id)
                    });
                }
                let effect = if (agent == Agent::Qoder && plan.qoder.is_none())
                    || (matches!(agent, Agent::Workbuddy | Agent::WorkbuddyAi)
                        && plan.workbuddy.is_none())
                {
                    Effect::Unsupported
                } else if plan
                    .workbuddy
                    .as_ref()
                    .is_some_and(|native| native.deferred)
                {
                    Effect::WorkbuddyDeferred
                } else if plan.archive.is_some() || plan.workbuddy.is_some() {
                    Effect::NativeArchive
                } else {
                    Effect::NativeRecycle
                };
                (plan.title, plan.project, effect)
            } else {
                // A missing or changed source must surface a native deletion error,
                // never turn an old Codex receipt into a successful local-only purge.
                let cleanup = if agent == Agent::Codex && deleted.native_key.is_some() {
                    Effect::NativeRecycle
                } else {
                    Effect::VaryOnly
                };
                active.insert(id, entries.len());
                (None, None, cleanup)
            };
            entries.push(TrashEntry {
                workbuddy_token: None,
                native_reference: deleted.native_key.map(|key| Reference { agent, key }),
                reference: Reference {
                    agent,
                    key: deleted.key,
                },
                title,
                project,
                deleted_at: deleted.deleted_at,
                cleanup_effect,
            });
        }
    }
    // Labels are optional if the original file is gone or ambiguous. The index remains restorable.
    if !active.is_empty() {
        let home = store(&grant.root)?;
        let (files, _) = match walk(&home, agent, &grant.root) {
            Ok(entries) => entries,
            Err(_) if agent == Agent::Zcode => (Vec::new(), false),
            Err(error) => return Err(error),
        };
        let duplicates = duplicate_ids(&files);
        if matches!(agent, Agent::Workbuddy | Agent::WorkbuddyAi) {
            for file in &files {
                let Some(&pos) = active.get(&file.id) else {
                    continue;
                };
                let entry = &mut entries[pos];
                if duplicates.contains(&file.id)
                    || !native_eligible(agent, file)
                    || entry.native_reference.as_ref().map(|r| &r.key) != Some(&file.key)
                {
                    continue;
                }
                if let Ok(token) = workbuddy::capture(&grant.root, &file.id)
                    .and_then(|native| native.legacy_token(&entry.reference.key, entry.deleted_at))
                {
                    entry.workbuddy_token = Some(token);
                    entry.cleanup_effect = Effect::WorkbuddyDeferred;
                }
            }
        }
        let mut rows: Vec<_> = files
            .iter()
            .filter(|f| active.contains_key(&f.id) && !duplicates.contains(&f.id))
            .filter_map(|f| {
                display_row(agent, &grant.root, &home, f, &mut title_budget(agent)).ok()
            })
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
            hidden_through,
        })
    })
}

pub fn move_sessions(agent: Agent, references: Vec<Reference>) -> Result<()> {
    move_at(agent, references, now()).inspect_err(|code| {
        log::warn!("[HistoryTrash] agent={agent:?} action=move code={code}");
    })
}

fn title_budget(agent: Agent) -> usize {
    if matches!(agent, Agent::Kimi | Agent::Qoder | Agent::Qwen) {
        MAX_BYTES
    } else {
        0
    }
}

pub(super) fn move_at(agent: Agent, references: Vec<Reference>, deleted_at: u64) -> Result<()> {
    let grant = Grant::acquire(agent)?;
    let files = Selection::read(&grant, &references)?;
    let mut selected = BTreeMap::new();
    for reference in references {
        let (root_index, file) = files.get(&reference)?;
        if !eligible(agent, file) {
            return Err(UNSUPPORTED);
        }
        selected.insert(file.id.clone(), (*root_index, file));
    }
    grant.finish(|| {
        let mut index = load(&grant)?;
        for (id, (root_index, file)) in selected {
            let root = owner_root(&grant, root_index)?;
            let home = store(root)?;
            if hides_native(&index, &id) {
                return Err(STALE);
            }
            let mut row = display_row(agent, root, &home, file, &mut title_budget(agent))?;
            if agent == Agent::Codex {
                titles::codex(&home, root, std::iter::once(&mut row));
            }
            let key = digest(Uuid::new_v4().as_bytes());
            let plan = match effect(agent, root, file) {
                Effect::Unsupported => None,
                Effect::VaryOnly => None,
                Effect::NativeRecycle | Effect::NativeArchive | Effect::WorkbuddyDeferred => {
                    // Planning only validates/captures; it has not mutated native data.
                    // An unavailable adapter must not prevent a local recycle receipt.
                    if agent == Agent::Codex {
                        Some(files::plan(&home, root, agent, file, row)?)
                    } else {
                        files::plan(&home, root, agent, file, row).ok()
                    }
                }
            };
            let mut manifest = None;
            if let Some(plan) = &plan {
                let bin = files::bin(&home, &key, true)?;
                match files::save(&bin, plan) {
                    Ok(hash) => manifest = Some(hash),
                    Err(e) => {
                        drop(bin);
                        files::remove_bin(&home, &key)?;
                        return Err(e);
                    }
                }
            }
            index.insert(
                id.clone(),
                Some(Deleted {
                    root_index,
                    key: key.clone(),
                    native_key: Some(file.key.clone()),
                    deleted_at,
                    gateway_cutoff: plan
                        .as_ref()
                        .map(|_| chrono::Utc::now().timestamp_millis().max(0) as u64),
                    manifest,
                    phase: Phase::Ready,
                }),
            );
            // Persist the receipt before detaching anything. Restore can replay interrupted moves.
            if let Err(e) = save_index(&grant, &index) {
                if plan.is_some() {
                    files::remove_bin(&home, &key)?;
                }
                return Err(e);
            }
            if let Some(plan) = plan {
                let bin = files::bin(&home, &key, false)?;
                if plan.workbuddy.is_some() {
                    continue;
                }
                let result = if let Some(card) = &plan.archive {
                    card.set_archived(&home, &plan.paths[0], true)
                } else {
                    catalog::apply(&plan.catalogs, &grant.root, false).and_then(|()| {
                        files::transfer(&home, &bin, &plan, false).or_else(|e| {
                            catalog::apply(&plan.catalogs, &grant.root, true)?;
                            Err(e)
                        })
                    })
                };
                if let Err(error) = result {
                    // A failed file rollback stays recoverable through its durable receipt.
                    if bin.entries().map_err(|_| FAILED)?.count() == 1
                        && plan.catalogs.iter().all(|c| c.original(&grant.root))
                        && files::all_at_source(&home, &plan)
                    {
                        // Grok can keep a readable journal open without allowing a directory move.
                        // Downgrade only a fully rolled-back I/O failure to a visibility receipt.
                        if agent == Agent::Grok && error == FAILED {
                            let receipt =
                                index.get_mut(&id).and_then(Option::as_mut).ok_or(STALE)?;
                            receipt.manifest = None;
                            receipt.gateway_cutoff = None;
                            save_index(&grant, &index)?;
                            drop(bin);
                            files::remove_bin(&home, &key)?;
                            continue;
                        }
                        index.remove(&id);
                        save_index(&grant, &index)?;
                        files::remove_bin(&home, &key)?;
                    }
                    return Err(error);
                }
            }
        }
        Ok(())
    })
}

fn save_index(grant: &Grant, index: &Index) -> Result<()> {
    varyai_backend::config::atomic_write_private(
        &grant_index_path(grant),
        &serde_json::to_vec(index).map_err(|_| FAILED)?,
    )
    .map_err(|_| FAILED)
}

pub fn restore(reference: Reference) -> Result<()> {
    finish(reference, false, None)
}
pub fn purge(reference: Reference) -> Result<()> {
    finish(reference, true, None)
}

pub fn purge_workbuddy(reference: Reference, token: &str) -> Result<()> {
    finish(reference, true, Some(token))
}

fn finish(reference: Reference, purge: bool, workbuddy_token: Option<&str>) -> Result<()> {
    let agent = reference.agent;
    let action = if purge { "purge" } else { "restore" };
    let stage = std::cell::Cell::new("grant");
    log::info!("[HistoryTrash] agent={agent:?} action={action} stage=start");
    let result = finish_at(reference, purge, workbuddy_token, &stage);
    match result {
        Ok(()) => log::info!("[HistoryTrash] agent={agent:?} action={action} stage=complete"),
        Err(code) => log::warn!(
            "[HistoryTrash] agent={agent:?} action={action} stage={} code={code}",
            stage.get()
        ),
    }
    result
}

fn finish_at(
    reference: Reference,
    purge: bool,
    workbuddy_token: Option<&str>,
    stage: &std::cell::Cell<&'static str>,
) -> Result<()> {
    let grant = Grant::acquire(reference.agent)?;
    stage.set("reference");
    reference.validate(grant.agent)?;
    stage.set("grant_recheck");
    grant.finish(|| {
        stage.set("index");
        let mut index = load(&grant)?;
        let id = index
            .iter()
            .find_map(|(id, entry)| {
                entry
                    .as_ref()
                    .filter(|d| d.key == reference.key)
                    .map(|_| id.clone())
            })
            .ok_or(STALE)?;
        let record = |index: &mut Index, phase| {
            index
                .get_mut(&id)
                .and_then(Option::as_mut)
                .ok_or(STALE)?
                .phase = phase;
            save_index(&grant, index)
        };
        let deleted = index[&id].as_ref().ok_or(STALE)?;
        let mut phase = deleted.phase;
        stage.set("owner_root");
        let root = owner_root(&grant, deleted.root_index)?;
        stage.set("phase");
        let mut hash = deleted.manifest.clone();
        let recover_codex =
            !purge && grant.agent == Agent::Codex && phase == Phase::Purging && hash.is_some();
        if grant.agent != Agent::Zcode
            && ((purge && phase == Phase::Restored)
                || (!purge
                    && !recover_codex
                    && matches!(phase, Phase::StagingPurge | Phase::Purging | Phase::Purged)))
        {
            return Err(STALE);
        }
        stage.set("store");
        let home = store(root)?;
        // Old ZCode receipts contain only a manifest; preserve their native archive
        // state and discard local bookkeeping without invoking a native adapter.
        if grant.agent == Agent::Zcode && hash.is_some() {
            stage.set("remove_bin");
            files::remove_bin(&home, &reference.key)?;
            hash = None;
        }
        if purge
            && grant.agent == Agent::Codex
            && hash.is_none()
            && phase == Phase::Ready
            && deleted.native_key.is_some()
        {
            stage.set("codex_legacy_upgrade");
            let original = Reference {
                agent: grant.agent,
                key: deleted.native_key.clone().ok_or(STALE)?,
            };
            let file = locate(&home, root, &original)?;
            if file.id != id {
                return Err(STALE);
            }
            let mut row = display_row(
                grant.agent,
                root,
                &home,
                &file,
                &mut title_budget(grant.agent),
            )?;
            titles::codex(&home, root, std::iter::once(&mut row));
            let plan = files::plan(&home, root, grant.agent, &file, row)?;
            // Upgrade the durable receipt before detaching any native artifact.
            // An interrupted upgrade can resume through the normal staged path.
            files::remove_bin(&home, &reference.key)?;
            let bin = files::bin(&home, &reference.key, true)?;
            let saved = files::save(&bin, &plan)?;
            let receipt = index.get_mut(&id).and_then(Option::as_mut).ok_or(STALE)?;
            receipt.manifest = Some(saved.clone());
            receipt.phase = Phase::CodexStaging;
            receipt.gateway_cutoff = Some(chrono::Utc::now().timestamp_millis().max(0) as u64);
            save_index(&grant, &index)?;
            hash = Some(saved);
            phase = Phase::CodexStaging;
        }
        let deleted = index[&id].as_ref().ok_or(STALE)?;
        if let Some(token) = workbuddy_token {
            if !matches!(grant.agent, Agent::Workbuddy | Agent::WorkbuddyAi)
                || hash.is_some()
                || phase != Phase::Ready
            {
                return Err(STALE);
            }
            let original = Reference {
                agent: grant.agent,
                key: deleted.native_key.clone().ok_or(STALE)?,
            };
            let file = locate(&home, root, &original)?;
            if file.id != id || !native_eligible(grant.agent, &file) {
                return Err(STALE);
            }
            let native = workbuddy::capture(root, &id)?;
            if native.legacy_token(&reference.key, deleted.deleted_at)? != token {
                return Err(STALE);
            }
            stage.set("native");
            native.run(grant.agent, root, "delete", false)?;
            index
                .get_mut(&id)
                .and_then(Option::as_mut)
                .ok_or(STALE)?
                .gateway_cutoff = Some(chrono::Utc::now().timestamp_millis().max(0) as u64);
        }
        if let Some(hash) = hash {
            if !matches!(phase, Phase::Restored | Phase::Purged) {
                stage.set("bin");
                let bin = files::bin(&home, &reference.key, false)?;
                stage.set("manifest");
                let plan = files::read(&bin, &hash)?;
                if phase == Phase::Ready && grant.agent == Agent::ClaudeDesktop {
                    if let Some(archive::Archive::Claude(card)) = &plan.archive {
                        stage.set("claude_card");
                        archive::recover_card(&home, plan.paths.first().ok_or(STALE)?, |value| {
                            card.matches(value) && value["isArchived"] == true
                        })?;
                    }
                }
                stage.set("native");
                if purge && grant.agent == Agent::Qoder && plan.qoder.is_none() {
                    return Err("sessionHistory.qoderLegacyTrash");
                }
                if purge
                    && matches!(grant.agent, Agent::Workbuddy | Agent::WorkbuddyAi)
                    && plan.workbuddy.is_none()
                {
                    return Err("sessionHistory.workbuddyLegacyTrash");
                }
                if purge {
                    if grant.agent == Agent::Codex && phase == Phase::CodexStaging {
                        stage.set("codex_stage");
                        catalog::apply(&plan.catalogs, root, false)?;
                        files::transfer(&home, &bin, &plan, false).or_else(|error| {
                            catalog::apply(&plan.catalogs, root, true)?;
                            Err(error)
                        })?;
                        record(&mut index, Phase::Ready)?;
                        phase = Phase::Ready;
                    }
                    if let Some(native) = &plan.workbuddy {
                        if phase == Phase::Ready {
                            record(&mut index, Phase::NativeDeleting)?;
                        }
                        native.run(grant.agent, root, "delete", phase == Phase::Purging)?;
                        record(&mut index, Phase::Purging)?;
                    } else if let Some(card) = &plan.archive {
                        stage.set("archive_verify");
                        if phase == Phase::Ready {
                            card.verify_purge(&home, &bin, &plan.paths)?;
                            record(&mut index, Phase::StagingPurge)?;
                        }
                        if matches!(phase, Phase::Ready | Phase::StagingPurge) {
                            if phase == Phase::StagingPurge {
                                card.verify_purge(&home, &bin, &plan.paths)?;
                            }
                            stage.set("archive_transfer");
                            if let Err(e) = files::transfer(&home, &bin, &plan, false) {
                                if files::all_at_source(&home, &plan) {
                                    record(&mut index, Phase::Ready)?;
                                }
                                return Err(e);
                            }
                            files::require_staged(&bin, &plan)?;
                            record(&mut index, Phase::Purging)?;
                        }
                    } else if phase == Phase::Ready {
                        stage.set("staged_files");
                        files::require_staged(&bin, &plan)?;
                        if grant.agent != Agent::Codex {
                            record(&mut index, Phase::Purging)?;
                        }
                    }
                    // Keep the manifest through interrupted purges so the same action can resume.
                    if grant.agent == Agent::Qoder {
                        let native = plan
                            .qoder
                            .as_ref()
                            .ok_or("sessionHistory.qoderLegacyTrash")?;
                        native.run("delete", phase == Phase::Purging)?;
                    }
                    if grant.agent == Agent::Codex {
                        stage.set("codex_threads");
                        codex::purge(root, &bin, &plan, || {
                            if phase == Phase::Ready {
                                record(&mut index, Phase::Purging)?;
                            }
                            Ok(())
                        })?;
                    }
                    if grant.agent == Agent::DeepseekHarness {
                        files::purge_recreated_projection_cache(&home, &bin, &plan)?;
                    }
                    stage.set("remove_files");
                    for i in 0..plan.paths.len() {
                        let slot = format!("item-{i}");
                        match bin.symlink_metadata(&slot) {
                            Ok(m) if m.is_dir() => bin.remove_dir_all(&slot).map_err(|_| FAILED)?,
                            Ok(_) => bin.remove_file(&slot).map_err(|_| FAILED)?,
                            Err(e) if e.kind() == ErrorKind::NotFound => (),
                            Err(_) => return Err(FAILED),
                        }
                    }
                    record(&mut index, Phase::Purged)?;
                } else {
                    if recover_codex {
                        stage.set("codex_recovery");
                        codex::recoverable(root, &bin, &plan)?;
                        record(&mut index, Phase::Ready)?;
                    }
                    if let Some(native) = &plan.workbuddy {
                        native.restore(grant.agent, root)?;
                    } else if let Some(card) = &plan.archive {
                        stage.set("archive_restore");
                        card.set_archived(&home, plan.paths.first().ok_or(STALE)?, false)?;
                    } else {
                        stage.set("restore_files");
                        if matches!(grant.agent, Agent::Claude | Agent::Codex) {
                            for path in &plan.paths {
                                let logical = compression::logical(path);
                                if logical.extension().is_some_and(|ext| ext == "jsonl") {
                                    for variant in compression::variants(logical) {
                                        if !plan.paths.contains(&variant)
                                            && files::exists(&home, &variant)?
                                        {
                                            return Err(STALE);
                                        }
                                    }
                                }
                            }
                        }
                        files::transfer(&home, &bin, &plan, true)?;
                        stage.set("restore_catalog");
                        catalog::apply(&plan.catalogs, &grant.root, true)?;
                    }
                    record(&mut index, Phase::Restored)?;
                }
            }
            stage.set("remove_bin");
            files::remove_bin(&home, &reference.key)?;
        }
        if purge {
            let deleted = index.get_mut(&id).and_then(Option::as_mut).ok_or(STALE)?;
            if deleted.gateway_cutoff.is_some() && grant.agent != Agent::Zcode {
                deleted.phase = Phase::GatewayCutoff;
                deleted.manifest = None;
                deleted.key.clear();
                deleted.native_key = None;
            } else {
                index.insert(id, None);
            }
        } else {
            index.remove(&id);
        }
        stage.set("save_index");
        save_index(&grant, &index)?;
        Ok(())
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortSelection {
    matches: Vec<Reference>,
    skipped_unverified: usize,
}

pub async fn short_selection_with_desktop(
    agent: Agent,
    references: Vec<Reference>,
    db: std::sync::Arc<varyai_backend::database::Database>,
) -> Result<ShortSelection> {
    if agent != Agent::DoubaoWork {
        return tauri::async_runtime::spawn_blocking(move || short_selection(agent, references))
            .await
            .map_err(|_| FAILED)?;
    }
    let mut matches = Vec::new();
    let mut skipped_unverified = 0;
    let mut seen = HashSet::new();
    for reference in references {
        if !seen.insert(reference.key.clone()) {
            continue;
        }
        reference.validate(agent)?;
        match tokio::time::timeout(
            std::time::Duration::from_secs(60),
            super::doubao_account::is_short(reference.clone(), db.clone()),
        )
        .await
        {
            Ok(Ok(true)) => matches.push(reference),
            Ok(Ok(false)) => (),
            _ => skipped_unverified += 1,
        }
    }
    Ok(ShortSelection {
        matches,
        skipped_unverified,
    })
}

#[cfg(test)]
pub fn short_sessions(agent: Agent, references: Vec<Reference>) -> Result<Vec<Reference>> {
    short_selection(agent, references).map(|selection| selection.matches)
}

pub fn short_selection(agent: Agent, references: Vec<Reference>) -> Result<ShortSelection> {
    let grant = Grant::acquire(agent)?;
    let files = Selection::read(&grant, &references)?;
    let hidden = load(&grant)?;
    let verifier = publish::Verification::new(&grant.root);
    let mut selected = Vec::new();
    let mut skipped_unverified = 0;
    let mut seen = HashSet::new();
    let mut homes = HashMap::new();
    for r in references {
        let Ok((root_index, file)) = files.get(&r) else {
            skipped_unverified += 1;
            continue;
        };
        let root = owner_root(&grant, *root_index)?;
        if !seen.insert(&file.id) || hides_native(&hidden, &file.id) {
            continue;
        }
        if !eligible(agent, file) {
            continue;
        }
        let home = match homes.entry(*root_index) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => e.insert(store(root)?),
        };
        let result = if matches!(agent, Agent::Codex | Agent::Claude) {
            load_journal(agent, home, file, None, &verifier)
        } else {
            sources::load(agent, root, home, file, None)
        };
        match result {
            Ok((parsed, _)) => match parsed.turn_count() {
                Some(_) if parsed.is_short() => selected.push(r),
                Some(_) => (),
                None => skipped_unverified += 1,
            },
            Err(_) => skipped_unverified += 1,
        }
    }
    grant.finish(|| {
        Ok(ShortSelection {
            matches: selected,
            skipped_unverified,
        })
    })
}
