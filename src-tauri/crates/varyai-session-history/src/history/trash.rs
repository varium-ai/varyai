//! Native session trash and legacy device-local visibility records.
pub(crate) mod archive;
pub(crate) mod catalog;
mod claude_desktop;
pub(crate) mod codex;
#[cfg(any(test, feature = "test-support"))]
pub mod codex_pages_tests;
#[cfg(test)]
mod engine_tests;
pub(crate) mod files;
#[cfg(any(test, feature = "test-support"))]
pub mod kimi_tests;
mod qoder;
#[cfg(any(test, feature = "test-support"))]
pub mod tests;
pub(super) mod workbuddy;
use super::*;
use crate::plugin::{
    SessionTrashAdapter, TrashHookContext, TrashListContext, TrashPurgeContext, TrashTitleContext,
};
use std::{collections::BTreeMap, fs, io::ErrorKind};

struct UnregisteredVaryOnlyAdapter;

impl SessionTrashAdapter for UnregisteredVaryOnlyAdapter {
    fn is_vary_only(&self) -> bool {
        true
    }

    fn is_native_eligible(&self, _rel_path: &Path) -> bool {
        false
    }

    fn classify_effect(&self, _root: &Path, _rel_path: &Path) -> Effect {
        Effect::VaryOnly
    }
}

static UNREGISTERED_FALLBACK: UnregisteredVaryOnlyAdapter = UnregisteredVaryOnlyAdapter;

pub(super) fn adapter(agent: Agent) -> &'static dyn SessionTrashAdapter {
    crate::plugin::global_history_registry()
        .and_then(|registry| registry.get_for_agent(agent))
        .map(|plugin| plugin.session_trash())
        .unwrap_or(&UNREGISTERED_FALLBACK)
}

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

pub(super) fn effect(agent: Agent, root: &Path, file: &FileEntry) -> Effect {
    adapter(agent).classify_effect(root, &file.path)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashList {
    pub(super) entries: Vec<TrashEntry>,
    pub(super) hidden_match_keys: Vec<String>,
    hidden_through: BTreeMap<String, u64>,
}

pub(super) fn eligible(_agent: Agent, _file: &FileEntry) -> bool {
    true
}

fn native_eligible(agent: Agent, file: &FileEntry) -> bool {
    adapter(agent).is_native_eligible(&file.path)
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
    if adapter(grant.agent).uses_root_digest_index_scope() {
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
            let trash_adapter = adapter(agent);
            let (title, project, cleanup_effect) = if trash_adapter.is_vary_only() {
                // Keep recovery available in the list even when a legacy manifest is damaged.
                let plan = deleted.manifest.as_deref().and_then(|hash| {
                    let root = owner_root(&grant, deleted.root_index).ok()?;
                    let owner = store(root).ok()?;
                    let bin = files::bin(&owner, &deleted.key, false).ok()?;
                    let mut plan = files::read(&bin, hash).ok()?;
                    if plan.title.is_none() {
                        let ctx = TrashListContext {
                            agent,
                            root,
                            home: &owner,
                            bin: &bin,
                            plan: &plan,
                            session_id: &id,
                        };
                        plan.title = trash_adapter.resolve_legacy_title(&ctx);
                    }
                    Some(plan)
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
                let root = owner_root(&grant, deleted.root_index)?;
                let owner = store(root)?;
                let bin = files::bin(&owner, &deleted.key, false)?;
                let mut plan = files::read(&bin, hash)?;
                if plan.title.is_none() {
                    let ctx = TrashListContext {
                        agent,
                        root,
                        home: &owner,
                        bin: &bin,
                        plan: &plan,
                        session_id: &id,
                    };
                    plan.title = trash_adapter.resolve_legacy_title(&ctx);
                }
                let effect = if plan.archive.is_some() {
                    Effect::NativeArchive
                } else {
                    Effect::NativeRecycle
                };
                (plan.title, plan.project, effect)
            } else {
                // A missing or changed source must surface a native deletion error,
                // never turn a native-capable receipt into a successful local-only purge.
                let cleanup = if !trash_adapter.is_vary_only() && deleted.native_key.is_some() {
                    trash_adapter.default_native_effect()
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
        let trash_adapter = adapter(agent);
        let home = store(&grant.root)?;
        let (files, _) = match walk(&home, agent, &grant.root) {
            Ok(entries) => entries,
            Err(_) if trash_adapter.is_vary_only() => (Vec::new(), false),
            Err(error) => return Err(error),
        };
        let duplicates = duplicate_ids(&files);
        if trash_adapter.refines_legacy_effect_from_live_file() {
            for file in &files {
                if let Some(&pos) = active.get(&file.id) {
                    if !duplicates.contains(&file.id) {
                        entries[pos].cleanup_effect = effect(agent, &grant.root, file);
                    }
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
        if !rows.is_empty() {
            let mut ctx = TrashTitleContext {
                home: &home,
                root: &grant.root,
                rows: &mut rows,
            };
            trash_adapter.enrich_titles(&mut ctx);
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
    adapter(agent).title_budget()
}

pub(super) fn move_at(agent: Agent, references: Vec<Reference>, deleted_at: u64) -> Result<()> {
    let grant = Grant::acquire(agent)?;
    let files = Selection::read(&grant, &references)?;
    let trash_adapter = adapter(agent);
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
            {
                let rows = std::slice::from_mut(&mut row);
                let mut ctx = TrashTitleContext {
                    home: &home,
                    root,
                    rows,
                };
                trash_adapter.enrich_titles(&mut ctx);
            }
            let key = digest(Uuid::new_v4().as_bytes());
            let plan = match effect(agent, root, file) {
                Effect::Unsupported => None,
                Effect::VaryOnly => None,
                Effect::NativeRecycle | Effect::NativeArchive | Effect::WorkbuddyDeferred => {
                    Some(files::plan(&home, root, agent, file, row)?)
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
                    card.set_archived(&home, &plan.paths[0], true).map(|()| {
                        let hook_ctx = TrashHookContext {
                            home: &home,
                            root,
                            session_id: &id,
                        };
                        trash_adapter.after_archive_toggle(&hook_ctx);
                    })
                } else {
                    catalog::apply(&plan.catalogs, &grant.root, false).and_then(|()| {
                        files::transfer(&home, &bin, &plan, false, |_| false).or_else(|e| {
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
                        if trash_adapter.downgrade_on_move_io_error() && error == FAILED {
                            let receipt =
                                index.get_mut(&id).and_then(Option::as_mut).ok_or(STALE)?;
                            receipt.manifest = None;
                            receipt.gateway_cutoff = None;
                            receipt.native_key = None;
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
    finish(reference, false)
}
pub fn purge(reference: Reference) -> Result<()> {
    finish(reference, true)
}

pub fn purge_workbuddy(reference: Reference, _token: &str) -> Result<()> {
    finish(reference, true)
}

fn finish(reference: Reference, purge: bool) -> Result<()> {
    let agent = reference.agent;
    let action = if purge { "purge" } else { "restore" };
    let stage = std::cell::Cell::new("grant");
    log::info!("[HistoryTrash] agent={agent:?} action={action} stage=start");
    let result = finish_at(reference, purge, &stage);
    match result {
        Ok(()) => log::info!("[HistoryTrash] agent={agent:?} action={action} stage=complete"),
        Err(code) => log::warn!(
            "[HistoryTrash] agent={agent:?} action={action} stage={} code={code}",
            stage.get()
        ),
    }
    result
}

// An interrupted move can leave some files at their original paths. Replaying
// the transfer checks every slot and preserves any replacement files.
fn recover_legacy(
    home: &Dir,
    root: &Path,
    bin: &Dir,
    hash: &str,
    purge: bool,
    stage: &std::cell::Cell<&'static str>,
) -> Result<()> {
    stage.set("manifest");
    let plan = files::read(bin, hash)?;
    let card = match (&plan.archive, purge) {
        (Some(archive::Archive::Claude(card)), false) => {
            let path = plan.paths.first().ok_or(STALE)?;
            // A staged card must move back before its archive flag can be restored.
            if !files::exists(bin, Path::new("item-0"))? {
                stage.set("archive_restore");
                archive::recover_card(home, path, |value| {
                    card.matches(value) && value["isArchived"] == true
                })?;
            }
            Some((card, path))
        }
        _ => None,
    };
    if plan.workbuddy.is_none() {
        stage.set("restore_files");
        files::transfer(home, bin, &plan, true, |_| false)?;
        stage.set("restore_catalog");
        catalog::apply(&plan.catalogs, root, true)?;
    }
    if let Some((card, path)) = card {
        stage.set("archive_restore");
        card.set_archived(home, path, false)?;
    }
    stage.set("staged_files");
    for entry in bin.entries().map_err(|_| FAILED)? {
        if entry.map_err(|_| FAILED)?.file_name() != "manifest.json" {
            return Err(STALE);
        }
    }
    Ok(())
}

fn finish_at(
    reference: Reference,
    purge: bool,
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
        let trash_adapter = adapter(grant.agent);
        let recover_purging = !purge
            && trash_adapter.supports_purging_recovery()
            && phase == Phase::Purging
            && hash.is_some();
        if !trash_adapter.is_vary_only()
            && ((purge && phase == Phase::Restored)
                || (!purge
                    && !recover_purging
                    && matches!(phase, Phase::StagingPurge | Phase::Purging | Phase::Purged)))
        {
            return Err(STALE);
        }
        stage.set("store");
        let home = store(root)?;
        if trash_adapter.is_vary_only() {
            if let Some(manifest_hash) = hash.take() {
                stage.set("bin");
                let allow_empty = matches!(phase, Phase::Restored | Phase::Purged)
                    || trash_adapter.allows_empty_legacy_bin();
                if let Some(bin) = files::legacy_bin(&home, &reference.key)? {
                    if files::exists(&bin, Path::new("manifest.json"))? {
                        recover_legacy(&home, root, &bin, &manifest_hash, purge, stage)?;
                        stage.set("save_recovery");
                        record(&mut index, Phase::Restored)?;
                        stage.set("remove_manifest");
                        bin.remove_file("manifest.json").map_err(|_| FAILED)?;
                    } else if !allow_empty {
                        return Err(STALE);
                    }
                    stage.set("remove_bin");
                    bin.remove_open_dir().map_err(|_| FAILED)?;
                } else if !allow_empty {
                    return Err(STALE);
                }
            }
        } else if purge && hash.is_none() && phase == Phase::Ready && deleted.native_key.is_some() {
            stage.set("native_legacy_upgrade");
            let original = Reference {
                agent: grant.agent,
                key: deleted.native_key.clone().ok_or(STALE)?,
            };
            let file = locate(&home, root, &original)?;
            if file.id != id {
                return Err(STALE);
            }
            if !native_eligible(grant.agent, &file) {
                return Err(UNSUPPORTED);
            }
            let mut row = display_row(
                grant.agent,
                root,
                &home,
                &file,
                &mut title_budget(grant.agent),
            )?;
            {
                let rows = std::slice::from_mut(&mut row);
                let mut ctx = TrashTitleContext {
                    home: &home,
                    root,
                    rows,
                };
                trash_adapter.enrich_titles(&mut ctx);
            }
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
        if let Some(hash) = hash {
            if !matches!(phase, Phase::Restored | Phase::Purged) {
                stage.set("bin");
                let bin = files::bin(&home, &reference.key, false)?;
                stage.set("manifest");
                let plan = files::read(&bin, &hash)?;
                stage.set("native");
                if purge {
                    if phase == Phase::CodexStaging {
                        stage.set("native_stage");
                        if let Some(card) = &plan.archive {
                            card.set_archived(&home, &plan.paths[0], true)?;
                            let hook_ctx = TrashHookContext {
                                home: &home,
                                root,
                                session_id: &id,
                            };
                            trash_adapter.after_archive_toggle(&hook_ctx);
                        } else {
                            catalog::apply(&plan.catalogs, root, false)?;
                            files::transfer(&home, &bin, &plan, false, |_| false).or_else(
                                |error| {
                                    catalog::apply(&plan.catalogs, root, true)?;
                                    Err(error)
                                },
                            )?;
                        }
                        record(&mut index, Phase::Ready)?;
                        phase = Phase::Ready;
                    }
                    if let Some(card) = &plan.archive {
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
                            if let Err(e) = files::transfer(&home, &bin, &plan, false, |_| false) {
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
                        if !trash_adapter.defer_purging_phase_to_hook() {
                            record(&mut index, Phase::Purging)?;
                        }
                    }
                    // Keep the manifest through interrupted purges so the same action can resume.
                    {
                        stage.set("native_before_remove");
                        let mut mark_purging = || {
                            if phase == Phase::Ready {
                                record(&mut index, Phase::Purging)?;
                            }
                            Ok(())
                        };
                        let mut purge_ctx = TrashPurgeContext {
                            root,
                            home: &home,
                            bin: &bin,
                            plan: &plan,
                            on_purging: Some(&mut mark_purging),
                        };
                        trash_adapter.before_remove_staged(&mut purge_ctx)?;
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
                    {
                        let hook_ctx = TrashHookContext {
                            home: &home,
                            root,
                            session_id: &id,
                        };
                        trash_adapter.after_purge(&hook_ctx);
                    }
                    record(&mut index, Phase::Purged)?;
                } else {
                    if recover_purging {
                        stage.set("native_recovery");
                        let purge_ctx = TrashPurgeContext {
                            root,
                            home: &home,
                            bin: &bin,
                            plan: &plan,
                            on_purging: None,
                        };
                        trash_adapter.verify_purging_recovery(&purge_ctx)?;
                        record(&mut index, Phase::Ready)?;
                    }
                    if let Some(card) = &plan.archive {
                        stage.set("archive_restore");
                        card.set_archived(&home, plan.paths.first().ok_or(STALE)?, false)?;
                        let hook_ctx = TrashHookContext {
                            home: &home,
                            root,
                            session_id: &id,
                        };
                        trash_adapter.after_archive_toggle(&hook_ctx);
                    } else {
                        stage.set("restore_files");
                        if trash_adapter.check_jsonl_variant_conflicts_on_restore() {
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
                        files::transfer(&home, &bin, &plan, true, |p| {
                            trash_adapter.allow_recreated_identical_file_on_restore(p)
                        })?;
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
            if deleted.gateway_cutoff.is_some() && !trash_adapter.is_vary_only() {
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

#[cfg(any(test, feature = "test-support"))]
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
