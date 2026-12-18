//! History-read and session dual-delete (trash) plugin contracts with a
//! Strangler Fig global registry.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use cap_std::fs::Dir;
use varyai_agent_spec::AgentId;

pub use crate::access::Agent as HistoryAgent;
pub use crate::history::trash::Effect as TrashEffect;
pub use crate::history::Result as TrashResult;
pub use cap_std::fs::Dir as HistoryDir;

/// Standard maximum byte budget used by fallback journal title scanners.
pub const DEFAULT_TITLE_SCAN_BUDGET: usize = crate::history::MAX_BYTES;
/// Error code returned when a target path or identity is stale/unexpected.
pub const ERR_STALE: &str = crate::history::STALE;
/// Error code returned when an operation is unsupported for a session or layout.
pub const ERR_UNSUPPORTED: &str = crate::history::UNSUPPORTED;
/// Error code returned when a bounded scan budget is exceeded.
pub const ERR_LIMIT: &str = "sessionHistory.limit";
/// Error code returned when duplicate native session identities are discovered.
pub const ERR_DUPLICATE: &str = "sessionHistory.duplicate";
/// Error code returned when a native session is currently active.
pub const ERR_NATIVE_ACTIVE: &str = "sessionHistory.nativeActive";

/// Candidate discovery strategy used by offline redaction correlation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryScanStrategy {
    /// Walk authorized native transcript roots directly.
    WalkNativeRoots,
    /// Query recent indexed entries from the readonly source adapter.
    ReadonlyRecentEntries,
}

/// Agent-specific extra paths contributing to device-local history consent scopes.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct HistoryScopeExtensions {
    /// Extra paths appended to the human-readable consent scope display (` + <path>`).
    pub display_paths: Vec<PathBuf>,
    /// Extra paths bound into the active consent scope digest.
    pub hashed_paths: Vec<PathBuf>,
    /// Extra paths whose combined hash is also accepted when migrating an older saved grant.
    pub legacy_hashed_paths: Vec<PathBuf>,
}

/// Opaque native archive descriptor persisted in a recycle-bin manifest.
pub struct TrashArchive(pub(crate) crate::history::trash::archive::Archive);

/// Opaque native catalog snapshot persisted in a recycle-bin manifest.
pub struct TrashCatalog(pub(crate) crate::history::trash::catalog::Catalog);

/// Planned native artifacts owned by a single session entry.
pub struct TrashArtifactPlan {
    pub paths: Vec<PathBuf>,
    pub archive: Option<TrashArchive>,
    pub catalogs: Vec<TrashCatalog>,
}

/// Sandboxed context passed to [`SessionTrashAdapter::plan_artifacts`].
pub struct TrashPlanContext<'a> {
    pub(crate) agent: HistoryAgent,
    pub(crate) home: &'a Dir,
    pub(crate) root: &'a Path,
    pub(crate) file: &'a crate::history::FileEntry,
}

impl<'a> TrashPlanContext<'a> {
    pub fn agent(&self) -> HistoryAgent {
        self.agent
    }

    pub fn session_id(&self) -> &str {
        &self.file.id
    }

    pub fn rel_path(&self) -> &Path {
        &self.file.path
    }

    pub fn root(&self) -> &Path {
        self.root
    }

    pub fn logical_path(&self) -> PathBuf {
        crate::history::compression::logical(&self.file.path).to_path_buf()
    }

    pub fn parent_rel_path(&self) -> TrashResult<PathBuf> {
        self.logical_path()
            .parent()
            .map(Path::to_path_buf)
            .ok_or(crate::history::STALE)
    }

    pub fn validate_session_id(&self) -> TrashResult<()> {
        let id = self.session_id();
        if Path::new(id).file_name().and_then(|n| n.to_str()) != Some(id)
            || id.contains(['/', '\\', ':'])
        {
            return Err(crate::history::STALE);
        }
        Ok(())
    }

    pub fn is_canonical_id(&self, id: &str) -> bool {
        crate::history::canonical_id(id)
    }

    pub fn exists(&self, rel: &Path) -> TrashResult<bool> {
        crate::history::trash::files::exists(self.home, rel)
    }

    /// List entries inside a relative directory under `home` without following symlinks.
    /// Returns `(file_name, is_file)` pairs capped at `max_entries`.
    pub fn list_dir_entries(
        &self,
        rel: &Path,
        max_entries: usize,
    ) -> TrashResult<Vec<(String, bool)>> {
        let dir = crate::history::trash::files::open_subdir(self.home, rel)?;
        let mut entries = Vec::new();
        for item in dir
            .entries()
            .map_err(|_| crate::history::FAILED)?
            .take(max_entries)
        {
            let item = item.map_err(|_| crate::history::FAILED)?;
            let is_file = item
                .file_type()
                .map_err(|_| crate::history::FAILED)?
                .is_file();
            if let Some(name) = item.file_name().to_str() {
                entries.push((name.to_owned(), is_file));
            }
        }
        Ok(entries)
    }

    /// Append compressed/uncompressed sibling variants of `path` (excluding `path` itself).
    pub fn push_compression_twins(&self, path: &Path, out: &mut Vec<PathBuf>) {
        for suffix in ["", ".gz", ".zst", ".zstd"] {
            let mut name = crate::history::compression::logical(path)
                .as_os_str()
                .to_owned();
            name.push(suffix);
            let twin = PathBuf::from(name);
            if twin != *path {
                out.push(twin);
            }
        }
    }

    /// Append each optional relative path that currently exists under `home` (deduplicated).
    pub fn collect_existing(
        &self,
        mut paths: Vec<PathBuf>,
        optional: Vec<PathBuf>,
    ) -> TrashResult<Vec<PathBuf>> {
        for path in optional {
            if self.exists(&path)? && !paths.contains(&path) {
                paths.push(path);
            }
        }
        Ok(paths)
    }

    /// Resolve all Codex session/subagent files owned by the selected session.
    pub fn plan_codex_family(&self) -> TrashResult<Vec<(String, PathBuf)>> {
        crate::history::trash::codex::owned(self.home, self.root, self.file)
    }

    /// Walk all native session file paths for this Agent, failing closed if the walk is partial.
    pub fn list_walk_paths(&self) -> TrashResult<Vec<PathBuf>> {
        let (files, partial) = crate::history::walk_files(self.home, self.agent, self.root)?;
        if partial {
            return Err(crate::history::UNSUPPORTED);
        }
        Ok(files.into_iter().map(|f| f.path).collect())
    }

    /// List all Grok summary files under `home` without following symlinks.
    pub fn list_grok_summary_paths(&self) -> TrashResult<Vec<PathBuf>> {
        crate::history::sources::readonly::grok_summaries(self.home)
    }

    /// Read a whole JSON document (up to `max_bytes`, transparent decompression) under `home`.
    /// Returns `(parsed_value, raw_bytes_len)` for caller budget accounting.
    pub fn read_prefix_json(
        &self,
        rel: &Path,
        max_bytes: usize,
    ) -> TrashResult<(serde_json::Value, usize)> {
        let file = crate::history::trash::files::open_regular_at(self.home, rel)?;
        let (bytes, complete) = crate::history::compression::prefix(file, rel, max_bytes)?;
        if !complete {
            return Err(crate::history::UNSUPPORTED);
        }
        let len = bytes.len();
        let value = serde_json::from_slice(&bytes).map_err(|_| crate::history::UNSUPPORTED)?;
        Ok((value, len))
    }

    /// Read the first JSONL line (up to `max_bytes`, transparent decompression) under `home`.
    /// Returns `(parsed_value, raw_bytes_len)` for caller budget accounting.
    pub fn read_first_line_json(
        &self,
        rel: &Path,
        max_bytes: usize,
    ) -> TrashResult<(serde_json::Value, usize)> {
        use std::io::{BufRead, BufReader};
        let file = crate::history::trash::files::open_regular_at(self.home, rel)?;
        let len = file.metadata().map_err(|_| crate::history::STALE)?.len();
        let mut line = Vec::new();
        BufReader::new(crate::history::compression::reader(file, rel, len)?.take(max_bytes as u64))
            .read_until(b'\n', &mut line)
            .map_err(|_| crate::history::FAILED)?;
        let raw_len = line.len();
        let value = serde_json::from_slice(&line).map_err(|_| crate::history::UNSUPPORTED)?;
        Ok((value, raw_len))
    }

    /// List immediate entry names inside a sibling subdirectory (`<parent(file_rel)>/<subdir>`).
    /// Returns `Ok(None)` when the subdirectory does not exist, and `Err(STALE)` if it is not a directory.
    pub fn list_sibling_subdir_entries(
        &self,
        file_rel: &Path,
        subdir: &str,
    ) -> TrashResult<Option<Vec<String>>> {
        let (dir, _) = crate::history::trash::files::parent(self.home, file_rel)?;
        let Ok(meta) = dir.symlink_metadata(subdir) else {
            return Ok(None);
        };
        if !meta.is_dir() {
            return Err(crate::history::STALE);
        }
        let sub = crate::history::sources::pi::child(&dir, Path::new(subdir))?;
        let mut names = Vec::new();
        for entry in sub.entries().map_err(|_| crate::history::FAILED)? {
            let entry = entry.map_err(|_| crate::history::FAILED)?;
            if let Some(name) = entry.file_name().to_str() {
                names.push(name.to_owned());
            }
        }
        Ok(Some(names))
    }

    /// Capture Kimi's archive descriptor and session directory path.
    pub fn plan_kimi_archive(&self) -> TrashResult<(Vec<PathBuf>, Option<TrashArchive>)> {
        let (paths, archive) = crate::history::trash::archive::Archive::kimi(self.home, self.file)?;
        Ok((paths, archive.map(TrashArchive)))
    }

    /// Capture native catalog rows (e.g. Codex `sqlite/codex*.db`, Grok `session_search.sqlite`).
    pub fn capture_catalogs(&self, ids: &[String]) -> TrashResult<Vec<TrashCatalog>> {
        let rows = crate::history::trash::catalog::capture(self.agent, self.root, ids)?;
        Ok(rows.into_iter().map(TrashCatalog).collect())
    }
}

/// Context passed to [`SessionTrashAdapter::resolve_legacy_title`].
pub struct TrashListContext<'a> {
    pub(crate) agent: HistoryAgent,
    pub(crate) root: &'a Path,
    pub(crate) home: &'a Dir,
    pub(crate) bin: &'a Dir,
    pub(crate) plan: &'a crate::history::trash::files::Manifest,
    pub(crate) session_id: &'a str,
}

impl<'a> TrashListContext<'a> {
    pub fn session_id(&self) -> &str {
        self.session_id
    }

    pub fn plan_paths(&self) -> &[PathBuf] {
        &self.plan.paths
    }

    pub fn home_exists(&self, rel: &Path) -> TrashResult<bool> {
        crate::history::trash::files::exists(self.home, rel)
    }

    pub fn find_compressed(&self, in_home: bool, rel: &Path) -> TrashResult<Option<PathBuf>> {
        let owner = if in_home { self.home } else { self.bin };
        crate::history::compression::find(owner, rel)
    }

    pub fn read_archive_json(&self, in_home: bool, rel: &Path) -> TrashResult<serde_json::Value> {
        let owner = if in_home { self.home } else { self.bin };
        let (_, doc) = crate::history::trash::archive::document(owner, rel)?;
        Ok(doc)
    }

    pub fn kimi_archive_created_at(&self) -> Option<Option<u64>> {
        match &self.plan.archive {
            Some(crate::history::trash::archive::Archive::Kimi { created_at, .. }) => {
                Some(*created_at)
            }
            _ => None,
        }
    }

    pub fn readonly_prompt_title(
        &self,
        in_home: bool,
        rel: &Path,
        max_bytes: usize,
    ) -> Option<String> {
        let owner = if in_home { self.home } else { self.bin };
        let file = crate::history::FileEntry::for_id_and_path(
            self.session_id.to_owned(),
            rel.to_path_buf(),
        );
        let mut budget = max_bytes;
        crate::history::sources::readonly::prompt_title(self.agent, owner, &file, &mut budget)
    }

    pub fn sanitize_title(&self, raw: &str) -> Option<String> {
        crate::history::titles::label(raw, self.session_id)
    }

    pub fn codex_legacy_title(&self) -> Option<String> {
        crate::history::trash::codex::legacy_title(
            self.root,
            self.home,
            self.bin,
            self.plan,
            self.session_id,
        )
    }

    pub fn staged_journal_title(&self) -> Option<String> {
        self.plan.paths.first().and_then(|path| {
            crate::history::sources::readonly::staged_journal_title(
                self.agent,
                self.bin,
                path,
                self.session_id,
            )
        })
    }
}

/// Context passed to [`SessionTrashAdapter::enrich_titles`].
pub struct TrashTitleContext<'a> {
    pub(crate) home: &'a Dir,
    pub(crate) root: &'a Path,
    pub(crate) rows: &'a mut [crate::history::Row],
}

impl<'a> TrashTitleContext<'a> {
    pub fn enrich_codex_titles(&mut self) {
        if !self.rows.is_empty() {
            crate::history::titles::codex(self.home, self.root, self.rows.iter_mut());
        }
    }
}

/// Context passed to [`SessionTrashAdapter::before_remove_staged`] and
/// [`SessionTrashAdapter::verify_purging_recovery`].
pub struct TrashPurgeContext<'a> {
    pub(crate) root: &'a Path,
    pub(crate) home: &'a Dir,
    pub(crate) bin: &'a Dir,
    pub(crate) plan: &'a crate::history::trash::files::Manifest,
    pub(crate) on_purging: Option<&'a mut dyn FnMut() -> TrashResult<()>>,
}

impl<'a> TrashPurgeContext<'a> {
    pub fn codex_purge(&mut self) -> TrashResult<()> {
        let mut on_purging = self.on_purging.as_deref_mut();
        crate::history::trash::codex::purge(self.root, self.bin, self.plan, || {
            if let Some(callback) = on_purging.as_deref_mut() {
                callback()?;
            }
            Ok(())
        })
    }

    pub fn codex_recoverable(&self) -> TrashResult<()> {
        crate::history::trash::codex::recoverable(self.root, self.bin, self.plan)
    }

    pub fn purge_recreated_identical_paths(
        &self,
        matches: impl Fn(&Path) -> bool,
    ) -> TrashResult<()> {
        crate::history::trash::files::purge_recreated_identical_paths(
            self.home, self.bin, self.plan, matches,
        )
    }
}

/// Sandboxed context passed to post-archive and post-purge hooks on [`SessionTrashAdapter`].
pub struct TrashHookContext<'a> {
    pub(crate) home: &'a Dir,
    pub(crate) root: &'a Path,
    pub(crate) session_id: &'a str,
}

impl<'a> TrashHookContext<'a> {
    pub fn session_id(&self) -> &str {
        self.session_id
    }

    pub fn root(&self) -> &Path {
        self.root
    }

    /// Best-effort creation of an empty marker file at `parent_rel/dir_name/file_name`
    /// under `home` without following symlinks.
    pub fn create_empty_marker(&self, parent_rel: &Path, dir_name: &str, file_name: &str) {
        if file_name.is_empty()
            || Path::new(file_name).file_name().and_then(|n| n.to_str()) != Some(file_name)
            || file_name.contains(['/', '\\', ':', '\0'])
        {
            return;
        }
        let Ok(parent) = crate::history::trash::files::open_subdir(self.home, parent_rel) else {
            return;
        };
        let dir_path = Path::new(dir_name);
        if parent
            .symlink_metadata(dir_path)
            .is_err_and(|e| e.kind() == ErrorKind::NotFound)
        {
            let _ = crate::history::handoff::pi::create_directory(&parent, dir_path);
        }
        let Ok(dir) = crate::history::sources::pi::child(&parent, dir_path) else {
            return;
        };
        let _ = crate::history::handoff::pi::new_file(&dir, file_name);
    }

    /// Best-effort append of a JSON line to an existing regular file under `home`
    /// without following symlinks. Ensures a leading newline if the existing file is
    /// non-empty and does not end with `\n`.
    pub fn append_jsonl_line_if_regular_file(&self, rel: &Path, value: &serde_json::Value) {
        if !self
            .home
            .symlink_metadata(rel)
            .is_ok_and(|meta| meta.is_file())
        {
            return;
        }
        let mut needs_leading_newline = false;
        if let Ok(mut reader) = self.home.open(rel) {
            if let Ok(len) = reader.seek(SeekFrom::End(0)) {
                if len > 0 && reader.seek(SeekFrom::End(-1)).is_ok() {
                    let mut tail = [0u8; 1];
                    if reader.read_exact(&mut tail).is_ok() && tail[0] != b'\n' {
                        needs_leading_newline = true;
                    }
                }
            }
        }
        if let Ok(mut file) = self.home.open_with(
            rel,
            cap_std::fs::OpenOptions::new().write(true).append(true),
        ) {
            let prefix = if needs_leading_newline { "\n" } else { "" };
            if file
                .write_all(format!("{prefix}{value}\n").as_bytes())
                .is_ok()
            {
                let _ = file.sync_all();
            }
        }
    }
}

/// Capability 3: Session history root resolution, consent scopes, handoff eligibility,
/// and offline redaction correlation hooks.
pub trait HistoryReadAdapter: Send + Sync {
    /// Resolve the local filesystem home/root for this Agent's native history.
    fn resolve_home(&self) -> Option<PathBuf>;

    /// Additional local history roots authorized alongside the primary root (e.g. Claude Desktop).
    fn additional_roots(&self, _primary_root: &Path) -> Vec<PathBuf> {
        Vec::new()
    }

    /// Extra metadata or database paths bound into this Agent's consent scope.
    /// Return `None` when a required companion path cannot be resolved.
    fn scope_extensions(&self, _primary_root: &Path) -> Option<HistoryScopeExtensions> {
        Some(HistoryScopeExtensions::default())
    }

    /// Whether this Agent supports native session continuation / handoff.
    fn supports_handoff(&self) -> bool {
        false
    }

    /// Optional message key when a transcript has zero readable turns (e.g. Doubao Work).
    fn empty_body_message_key(&self) -> Option<&'static str> {
        None
    }

    /// How offline redaction correlation discovers recent candidate transcripts.
    fn redaction_scan_strategy(&self) -> HistoryScanStrategy {
        HistoryScanStrategy::ReadonlyRecentEntries
    }

    /// Optional prefix identifying gateway-affinity session IDs that behave like headerless
    /// findings during offline redaction correlation (e.g. Hermes `hermes_gwk_`).
    fn affinity_id_prefix(&self) -> Option<&'static str> {
        None
    }

    /// Optional affinity scope map (`native_session_id -> affinity_id`) for offline redaction correlation.
    fn load_affinity_scopes(
        &self,
        _root: &Path,
        _dir: &Dir,
    ) -> std::collections::HashMap<String, String> {
        std::collections::HashMap::new()
    }

    /// Whether undated user turns must enforce the strict default headerless skew ceiling
    /// even when the Agent permits a larger headerless skew window (e.g. OpenClaw).
    fn enforce_default_skew_on_undated_turns(&self) -> bool {
        false
    }

    /// Optional companion Agent whose granted transcripts are cross-checked during redaction
    /// settlement because both Agents can share one local endpoint (e.g. Pi -> OMP).
    fn secondary_redaction_agent(&self) -> Option<HistoryAgent> {
        None
    }
}

/// Capability 4: Session dual-delete (recycle bin & native purge) policy and execution backend.
pub trait SessionTrashAdapter: Send + Sync {
    /// Whether this Agent only hides/clears VaryAI records without mutating native files.
    fn is_vary_only(&self) -> bool {
        true
    }

    /// Whether a specific relative session path is eligible for native deletion.
    fn is_native_eligible(&self, rel_path: &Path) -> bool;

    /// Classify the effective cleanup semantics for a concrete session entry.
    fn classify_effect(&self, root: &Path, rel_path: &Path) -> TrashEffect;

    /// Default native cleanup effect for a legacy manifest-less receipt with a `native_key`.
    fn default_native_effect(&self) -> TrashEffect {
        if self.is_vary_only() {
            TrashEffect::VaryOnly
        } else {
            TrashEffect::NativeRecycle
        }
    }

    /// Whether `list_entries` should refine a legacy manifest-less receipt's effect against
    /// the live file when available (used by Kimi and DeepSeek Harness).
    fn refines_legacy_effect_from_live_file(&self) -> bool {
        false
    }

    /// Whether the recycle-bin index file is keyed by a digest of `grant.root`
    /// rather than `grant.scope` (required by ZCode across transcript permission upgrades).
    fn uses_root_digest_index_scope(&self) -> bool {
        false
    }

    /// Legacy receipts for this adapter only tracked visibility and never staged files.
    fn allows_empty_legacy_bin(&self) -> bool {
        false
    }

    /// Byte budget for fallback title scanning during list/move operations.
    fn title_budget(&self) -> usize {
        0
    }

    /// Optional batch title enrichment (used by Codex thread catalog titles).
    fn enrich_titles(&self, _ctx: &mut TrashTitleContext<'_>) {}

    /// Optional fallback title resolution for legacy manifests lacking `plan.title`.
    fn resolve_legacy_title(&self, _ctx: &TrashListContext<'_>) -> Option<String> {
        None
    }

    /// Plan all native files, archive metadata, and catalog snapshots owned by a session.
    fn plan_artifacts(&self, _ctx: &TrashPlanContext<'_>) -> TrashResult<TrashArtifactPlan> {
        Err(crate::history::UNSUPPORTED)
    }

    /// Whether a fully rolled-back I/O failure during `move_sessions` should downgrade
    /// the receipt to a VaryAI-only visibility record (used by Grok).
    fn downgrade_on_move_io_error(&self) -> bool {
        false
    }

    /// Hook executed after toggling a reversible native archive flag (e.g. Kimi `.index-dirty`).
    fn after_archive_toggle(&self, _ctx: &TrashHookContext<'_>) {}

    /// Whether the engine should defer writing `Phase::Purging` until `before_remove_staged`
    /// triggers the transition (used by Codex).
    fn defer_purging_phase_to_hook(&self) -> bool {
        false
    }

    /// Hook executed during `purge` after staging files and before deleting staged slots.
    fn before_remove_staged(&self, _ctx: &mut TrashPurgeContext<'_>) -> TrashResult<()> {
        Ok(())
    }

    /// Hook executed during `purge` after staged files are removed and before `Phase::Purged`.
    fn after_purge(&self, _ctx: &TrashHookContext<'_>) {}

    /// Whether a receipt interrupted in `Phase::Purging` can still be restored (Codex).
    fn supports_purging_recovery(&self) -> bool {
        false
    }

    /// Verify a `Phase::Purging` receipt is still recoverable before restoring (Codex).
    fn verify_purging_recovery(&self, _ctx: &TrashPurgeContext<'_>) -> TrashResult<()> {
        Err(crate::history::STALE)
    }

    /// Whether restoring a `.jsonl` transcript must reject conflicting sibling compression
    /// variants already present on disk (Claude Code and Codex).
    fn check_jsonl_variant_conflicts_on_restore(&self) -> bool {
        false
    }

    /// Whether a file at `rel_path` that was recreated by the native client while recycled
    /// may be kept in place during restore when its bytes match the staged copy exactly.
    fn allow_recreated_identical_file_on_restore(&self, _rel_path: &Path) -> bool {
        false
    }
}

/// Combined history & dual-delete plugin for a single history-capable Agent.
pub trait HistoryAgentPlugin: Send + Sync {
    fn id(&self) -> AgentId;
    fn history_read(&self) -> &dyn HistoryReadAdapter;
    fn session_trash(&self) -> &dyn SessionTrashAdapter;
}

/// Process-local registry of [`HistoryAgentPlugin`] implementations.
#[derive(Default)]
pub struct HistoryPluginRegistry {
    plugins: BTreeMap<AgentId, Arc<dyn HistoryAgentPlugin>>,
}

impl HistoryPluginRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, plugin: Arc<dyn HistoryAgentPlugin>) -> Result<(), String> {
        let id = plugin.id();
        if !id.spec().capabilities.history_read {
            return Err(format!(
                "agent '{id}' does not declare history_read capability"
            ));
        }
        if self.plugins.contains_key(&id) {
            return Err(format!("duplicate history plugin registration for '{id}'"));
        }
        self.plugins.insert(id, plugin);
        Ok(())
    }

    pub fn get(&self, id: AgentId) -> Option<&dyn HistoryAgentPlugin> {
        self.plugins.get(&id).map(Arc::as_ref)
    }

    pub fn get_for_agent(&self, agent: HistoryAgent) -> Option<&dyn HistoryAgentPlugin> {
        self.get(agent.agent_id())
    }

    pub fn all(&self) -> impl Iterator<Item = &dyn HistoryAgentPlugin> {
        self.plugins.values().map(Arc::as_ref)
    }

    pub fn len(&self) -> usize {
        self.plugins.len()
    }

    pub fn is_empty(&self) -> bool {
        self.plugins.is_empty()
    }
}

static GLOBAL_HISTORY_REGISTRY: OnceLock<HistoryPluginRegistry> = OnceLock::new();

/// Install the process-wide [`HistoryPluginRegistry`] once at startup (or in tests).
pub fn install_global_history_registry(
    registry: HistoryPluginRegistry,
) -> &'static HistoryPluginRegistry {
    GLOBAL_HISTORY_REGISTRY.get_or_init(|| registry)
}

/// Read the process-wide [`HistoryPluginRegistry`] if installed (lock-free).
pub fn global_history_registry() -> Option<&'static HistoryPluginRegistry> {
    GLOBAL_HISTORY_REGISTRY.get()
}

/// Shared engine primitives exposed to `varyai-agents` history/trash plugins.
pub mod helpers {
    use std::path::{Path, PathBuf};

    use super::{HistoryAgent, TrashArtifactPlan, TrashPlanContext, TrashResult};

    /// Resolve a history home using the engine's existing handoff/readonly path resolver.
    pub fn resolve_default_home(agent: HistoryAgent) -> Option<PathBuf> {
        match agent {
            HistoryAgent::Codex => Some(resolve_override_or_env(
                varyai_backend::settings::get_codex_override_dir(),
                "CODEX_HOME",
                ".codex",
            )),
            HistoryAgent::Claude => Some(resolve_override_or_env(
                varyai_backend::settings::get_claude_override_dir(),
                "CLAUDE_CONFIG_DIR",
                ".claude",
            )),
            other => crate::history::source_home(other),
        }
    }

    fn resolve_override_or_env(
        override_dir: Option<PathBuf>,
        env_var: &str,
        default_sub: &str,
    ) -> PathBuf {
        override_dir
            .or_else(|| {
                std::env::var_os(env_var)
                    .filter(|p| !p.is_empty())
                    .map(PathBuf::from)
            })
            .unwrap_or_else(|| varyai_backend::config::get_home_dir().join(default_sub))
    }

    /// Resolve the external OpenCode database path for consent-scope binding.
    pub fn open_code_database_path(root: &Path) -> Option<PathBuf> {
        crate::history::open_code_database(root).ok()
    }

    /// Resolve the ZCode transcript database path for consent-scope binding.
    pub fn zcode_transcript_store_path(root: &Path) -> Option<PathBuf> {
        crate::providers::zcode::transcript_store(root).map(|(base, rel)| base.join(rel))
    }

    /// Load Hermes gateway-affinity scopes (`native_session_id -> affinity_id`) for redaction correlation.
    pub fn load_hermes_audit_scopes(
        root: &Path,
        dir: &cap_std::fs::Dir,
    ) -> std::collections::HashMap<String, String> {
        crate::history::sources::readonly::hermes_audit_scopes(root, dir)
    }

    /// Check whether a readonly-source relative path is eligible for native recycling.
    pub fn readonly_recycle_eligible(agent: HistoryAgent, rel_path: &Path) -> bool {
        crate::history::sources_recycle_eligible(agent, rel_path)
    }

    /// Check whether a relative path refers to a compressed/packed transcript file.
    pub fn is_packed_path(rel_path: &Path) -> bool {
        crate::history::is_packed_path(rel_path)
    }

    /// Plan a standard single-transcript native recycle with optional compression twins
    /// and extra Agent-supplied sidecar paths.
    pub fn plan_single_transcript(
        ctx: &TrashPlanContext<'_>,
        include_compression_twins: bool,
        include_sibling_dir: bool,
        extra_optional: Vec<PathBuf>,
    ) -> TrashResult<TrashArtifactPlan> {
        ctx.validate_session_id()?;
        let base_paths = vec![ctx.rel_path().to_path_buf()];
        let mut optional = Vec::new();
        if include_compression_twins {
            ctx.push_compression_twins(ctx.rel_path(), &mut optional);
        }
        if include_sibling_dir {
            optional.push(ctx.logical_path().with_extension(""));
        }
        optional.extend(extra_optional);
        let paths = ctx.collect_existing(base_paths, optional)?;
        Ok(TrashArtifactPlan {
            paths,
            archive: None,
            catalogs: Vec::new(),
        })
    }
}
