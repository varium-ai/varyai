mod activity;
#[cfg(test)]
mod activity_tests;
mod codex_events;
mod codex_list;
#[cfg(test)]
mod codex_list_tests;
mod codex_pages;
#[cfg(test)]
mod codex_review_tests;
pub(crate) mod compression;
mod desktop;
pub mod doubao_account;
pub mod export;
#[cfg(test)]
mod export_tests;
pub(crate) mod handoff;
mod images;
mod index_cache;
mod journal;
mod metadata_db;
mod native;
mod publish;
pub mod redactions;
mod shell;
pub(crate) mod sources;
mod svg;
#[cfg(test)]
mod tests;
pub(crate) mod titles;
pub mod trash;
#[cfg(any(test, feature = "test-support"))]
pub mod trash_tests;
pub mod usage;
mod warp;
#[allow(unused_imports)]
use super::access::AgentAccessExt;
use super::access::{Agent, Grant};
#[allow(unused_imports)]
use crate::session_manager::{providers, terminal};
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
pub(crate) const FAILED: &str = "sessionHistory.readFailed";
pub(crate) const UNSUPPORTED: &str = "sessionHistory.incomplete";
pub(crate) const STALE: &str = "sessionHistory.changed";
pub(crate) const MAX_BYTES: usize = 24 * 1024 * 1024;
const HEAD: usize = 48 * 1024;
const PAGE: usize = 60;
#[derive(Clone, Debug, Serialize)]
struct Turn {
    #[serde(skip)]
    steps: Vec<HistoryStep>,
    tool: Option<shell::Record>,
    role: String,
    text: String,
    images: Vec<String>,
    #[serde(skip)]
    attachments: Vec<images::Attachment>,
    #[serde(skip)]
    image_links: Vec<(String, usize)>,
    #[serde(skip)]
    direct_codex_content: bool,
    #[serde(skip)]
    inline_body_end: Option<usize>,
    at: String,
}
impl Turn {
    fn text(role: &str, text: &str, at: &str) -> Self {
        Self {
            role: role.into(),
            text: text.into(),
            at: at.into(),
            images: vec![],
            attachments: vec![],
            image_links: vec![],
            direct_codex_content: false,
            inline_body_end: None,
            tool: None,
            steps: vec![],
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reference {
    pub agent: Agent,
    key: String,
}
impl Reference {
    fn validate(&self, agent: Agent) -> Result<()> {
        if self.agent != agent
            || self.key.len() != 64
            || !self
                .key
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            return Err(STALE);
        }
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    reference: Reference,
    title: Option<String>,
    project: Option<String>,
    updated: u64,
    archived: bool,
    trashable: bool,
    cleanup_effect: trash::Effect,
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
    pub provider: Option<String>,
    pub model_gateway: Option<&'static str>,
    #[serde(skip)]
    model_alias: Option<String>,
    #[serde(skip)]
    response_id: Option<String>,
    pub cost_usd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_status: Option<usage::CostStatus>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub model_costs: Vec<usage::ModelCost>,
    #[serde(skip_serializing_if = "usage::HistoryMetrics::is_empty")]
    metrics: usage::HistoryMetrics,
    cost_credits: Option<String>,
    #[serde(skip)]
    native_usage: usage::NativeUsage,
    #[serde(skip)]
    native_total_tokens: Option<u64>,
    #[serde(skip)]
    native_usage_events: Option<Vec<(String, varyai_backend::proxy::usage::TokenUsage)>>,
    #[serde(skip)]
    hermes_audit_scope: Option<String>,
    #[serde(skip)]
    pub gateway_session_ids: Vec<String>,
    pub native_id: String,
    pub match_key: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extra_match_keys: Vec<String>,
}
#[derive(Serialize)]
pub struct Page {
    pub rows: Vec<Row>,
    next: Option<usize>,
    partial: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum HistoryStep {
    Elapsed {
        seconds: u32,
    },
    FileRead {
        file: String,
        failed: bool,
    },
    Thinking,
    Progress {
        text: String,
    },
    ToolCall {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
        #[serde(default, rename = "callIndex", skip_serializing_if = "Option::is_none")]
        call_index: Option<usize>,
    },
    ToolResult {
        name: String,
        failed: bool,
        #[serde(default, rename = "callIndex", skip_serializing_if = "Option::is_none")]
        call_index: Option<usize>,
    },
}

fn valid_tool_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

#[derive(Serialize, Deserialize)]
pub struct Message {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    steps: Vec<HistoryStep>,
    role: String,
    text: String,
    images: usize,
    #[serde(default, rename = "imageUrls", skip_serializing_if = "Vec::is_empty")]
    image_urls: Vec<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    body_unavailable: Option<&'static str>,
    desktop_available: bool,
    targets: Vec<handoff::OptionInfo>,
    command_preview: Option<String>,
    original_scope: Option<String>,
    terminals: Vec<&'static str>,
    messages: Vec<Message>,
    #[serde(skip)]
    doubao_previews: Vec<(usize, url::Url)>,
    next: Option<usize>,
    complete: bool,
    handoff_unavailable: Option<&'static str>,
    turn_count: Option<usize>,
    revision: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    continuation_revision: Option<String>,
    project: Option<String>,
}

pub(crate) struct FileEntry {
    codex_pages: Vec<PathBuf>,
    pub(crate) id: String,
    pub(crate) path: PathBuf,
    key: String,
    modified: u64,
    model: Option<String>,
    archived: bool,
    // Native indexes can supply the title and project without decoding each transcript.
    summary: Option<(Option<String>, Option<String>)>,
}

impl FileEntry {
    pub(crate) fn for_id_and_path(id: String, path: PathBuf) -> Self {
        Self {
            codex_pages: Vec::new(),
            id,
            path,
            key: String::new(),
            modified: 0,
            model: None,
            archived: false,
            summary: None,
        }
    }
}
pub(super) fn source_home(agent: Agent) -> Option<PathBuf> {
    match handoff::Target::for_source(agent) {
        Some(target) => handoff::Location::resolve(target, "")
            .ok()
            .map(|loc| loc.root),
        None => sources::readonly::home(agent),
    }
}

pub(crate) fn sources_recycle_eligible(agent: Agent, path: &Path) -> bool {
    sources::readonly::recycle_eligible(agent, path)
}

pub(crate) fn is_packed_path(path: &Path) -> bool {
    compression::packed(path)
}

pub(super) fn open_code_database(root: &Path) -> Result<PathBuf> {
    Ok(root.join(handoff::opencode::database(root)?))
}

fn store(root: &Path) -> Result<Dir> {
    Dir::open_ambient_dir(root, cap_std::ambient_authority()).map_err(|_| FAILED)
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn walk(home: &Dir, agent: Agent, root: &Path) -> Result<(Vec<FileEntry>, bool)> {
    let verifier = publish::Verification::new(root);
    walk_with_verifier(home, agent, root, &verifier)
}

fn walk_with_verifier(
    home: &Dir,
    agent: Agent,
    root: &Path,
    verifier: &publish::Verification,
) -> Result<(Vec<FileEntry>, bool)> {
    let (mut rows, mut partial) = walk_files(home, agent, root)?;
    if agent == Agent::Codex {
        codex_list::filter(home, &mut rows, &mut partial);
        partial |= codex_pages::group(home, verifier, &mut rows);
    }
    Ok((rows, partial))
}

pub(crate) fn walk_files(home: &Dir, agent: Agent, root: &Path) -> Result<(Vec<FileEntry>, bool)> {
    let mut dirs = match agent {
        Agent::Codex => vec![
            PathBuf::from("sessions"),
            PathBuf::from("archived_sessions"),
        ],
        Agent::Claude => vec![PathBuf::from("projects")],
        _ => return sources::entries(agent, root, home),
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
            let Some(stem) = compression::logical(Path::new(name))
                .to_str()
                .and_then(|name| name.strip_suffix(".jsonl"))
            else {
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
                codex_pages: Vec::new(),
                id: id.into(),
                archived: path.starts_with("archived_sessions"),
                path,
                key,
                modified,
                model: None,
                summary: None,
            });
        }
    }
    compression::prefer_plain(&mut rows, |row| &row.path);
    Ok((rows, partial))
}
pub(crate) fn canonical_id(s: &str) -> bool {
    Uuid::parse_str(s).is_ok_and(|u| u.to_string() == s)
}
fn read(home: &Dir, path: &Path, limit: usize) -> Result<(Vec<u8>, bool)> {
    let (mut b, whole) = compression::prefix(home.open(path).map_err(|_| STALE)?, path, limit)?;
    if !whole {
        b.truncate(b.iter().rposition(|c| *c == b'\n').map_or(0, |n| n + 1));
    }
    Ok((b, whole))
}
fn locate(home: &Dir, root: &Path, r: &Reference) -> Result<FileEntry> {
    r.validate(r.agent)?;
    let (rows, _) = walk(home, r.agent, root)?;
    let pos = rows.iter().position(|v| v.key == r.key).ok_or(STALE)?;
    if rows.iter().filter(|v| v.id == rows[pos].id).count() != 1 {
        return Err("sessionHistory.duplicate");
    }
    rows.into_iter().nth(pos).ok_or(STALE)
}
#[derive(Deserialize)]
pub struct HistorySearch {
    text: String,
    project: Option<String>,
}

impl HistorySearch {
    #[cfg(test)]
    fn matches(&self, row: &Row, root: &Path, home: &Dir, file: &FileEntry) -> Result<bool> {
        self.matches_with_verifier(row, root, home, file, &publish::Verification::new(root))
    }

    fn matches_with_verifier(
        &self,
        row: &Row,
        root: &Path,
        home: &Dir,
        file: &FileEntry,
        verifier: &publish::Verification,
    ) -> Result<bool> {
        if self
            .project
            .as_deref()
            .is_some_and(|p| p != row.project.as_deref().unwrap_or(""))
        {
            return Ok(false);
        }
        let contains = |value: &str| value.to_lowercase().contains(&self.text);
        if row.title.as_deref().is_some_and(contains)
            || row.project.as_deref().is_some_and(contains)
        {
            return Ok(true);
        }
        let agent = row.reference.agent;
        if agent == Agent::Codex {
            if codex_pages::uses_pages(file) {
                return codex_pages::search(home, file, verifier, &self.text);
            }
            let mut reader = journal::Journal::open_unhashed(
                home.open(&file.path).map_err(|_| STALE)?,
                &file.path,
            )?;
            let found = native::search_records(&file.id, reader.by_ref(), &self.text)?;
            reader.finish()?;
            return Ok(found);
        }
        let parsed = if agent == Agent::Claude {
            let (bytes, whole) = read(home, &file.path, MAX_BYTES)?;
            native::decode(agent, &file.id, &bytes, whole)?
        } else {
            sources::load(agent, root, home, file, None)?.0
        };
        Ok(parsed.turns.iter().any(|turn| {
            matches!(turn.role.as_str(), "user" | "assistant")
                && (contains(&turn.text)
                    || turn.steps.iter().any(|step| match step {
                        HistoryStep::Progress { text } => contains(text),
                        HistoryStep::ToolCall { name, detail, .. } => {
                            contains(name) || detail.as_deref().is_some_and(contains)
                        }
                        HistoryStep::ToolResult { name, .. } => contains(name),
                        HistoryStep::FileRead { file, .. } => contains(file),
                        HistoryStep::Thinking | HistoryStep::Elapsed { .. } => false,
                    }))
        }))
    }
}

pub fn list(agent: Agent, offset: usize, search: Option<HistorySearch>) -> Result<Page> {
    let grant = Grant::acquire(agent)?;
    let roots = std::iter::once(&grant.root)
        .chain(&grant.additional_roots)
        .map(|root| Ok((root.as_path(), store(root)?)))
        .collect::<Result<Vec<_>>>()?;
    let hidden = trash::load(&grant)?;
    let search = search
        .map(|mut s| {
            s.text = s.text.trim().to_lowercase();
            s
        })
        .filter(|s| !s.text.is_empty());
    let mut page = list_page(agent, offset, &roots, &hidden, search.as_ref())?;
    grant.finish(|| {
        if search.is_some() {
            let hidden = trash::load(&grant)?;
            page.rows
                .retain(|row| !trash::hides_native(&hidden, &row.native_id));
        }
        Ok(page)
    })
}

fn duplicate_ids(files: &[FileEntry]) -> HashSet<String> {
    let mut seen = HashSet::new();
    files
        .iter()
        .filter(|f| !seen.insert(&f.id))
        .map(|f| f.id.clone())
        .collect()
}

fn list_page(
    agent: Agent,
    offset: usize,
    roots: &[(&Path, Dir)],
    hidden: &trash::Index,
    search: Option<&HistorySearch>,
) -> Result<Page> {
    let verifiers: Vec<_> = roots
        .iter()
        .map(|(root, _)| publish::Verification::new(root))
        .collect();
    let mut files = Vec::new();
    let mut partial = false;
    for (index, (root, home)) in roots.iter().enumerate() {
        let (entries, incomplete) = walk_with_verifier(home, agent, root, &verifiers[index])?;
        let duplicates = duplicate_ids(&entries);
        partial |= incomplete || !duplicates.is_empty();
        files.extend(
            entries
                .into_iter()
                .filter(|f| !duplicates.contains(&f.id) && !trash::hides_native(hidden, &f.id))
                .map(|f| (index, f)),
        );
    }
    let activity = activity::refresh_with_verifiers(agent, roots, &verifiers, &mut files);
    files.sort_unstable_by(|(_, a), (_, b)| {
        activity
            .get(&b.key)
            .unwrap_or(&b.modified)
            .cmp(activity.get(&a.key).unwrap_or(&a.modified))
            .then_with(|| a.key.cmp(&b.key))
    });
    let end = offset.saturating_add(PAGE);
    let next = (end < files.len()).then_some(end);
    let page_end = end.min(files.len());
    if matches!(agent, Agent::Trae | Agent::TraeIntl) {
        if let Some(page) = files.get_mut(offset..page_end) {
            sources::readonly::fill_missing_models(agent, page);
        }
    }
    let mut rows = Vec::new();
    let mut candidates = Vec::new();
    let mut metadata_budget = 64 * 1024 * 1024;
    for (index, mut f) in files.into_iter().skip(offset).take(PAGE) {
        let (root, home) = &roots[index];
        if agent == Agent::Gemini && f.model.is_none() {
            if let Some((title, model)) =
                sources::readonly::gemini_card(home, &f, &mut metadata_budget)
            {
                f.summary.get_or_insert_with(Default::default).0 = title;
                f.model = model;
            }
        }
        match build_card_with_verifier(
            agent,
            root,
            home,
            &f,
            &mut metadata_budget,
            true,
            &verifiers[index],
        ) {
            Ok(None) => continue,
            Ok(Some(mut row)) => {
                row.updated = activity.get(&f.key).copied().unwrap_or(row.updated);
                rows.push(row);
                candidates.push((index, f));
            }
            Err(_) => partial = true,
        };
    }
    if matches!(
        agent,
        Agent::Workbuddy | Agent::WorkbuddyAi | Agent::Hermes | Agent::T3code | Agent::Zcode
    ) && !rows.is_empty()
    {
        for (index, (root, home)) in roots.iter().enumerate() {
            let scoped = rows
                .iter_mut()
                .zip(&candidates)
                .filter_map(|(row, (i, _))| (*i == index).then_some(row));
            if agent == Agent::Zcode {
                sources::readonly::zcode_usage(root, home, scoped);
            } else if agent == Agent::T3code {
                sources::readonly::t3_metadata(root, home, scoped, &mut metadata_budget);
            } else if agent == Agent::Hermes {
                sources::readonly::hermes_metadata(root, home, scoped);
            } else {
                sources::readonly::workbuddy_credits(agent, root, home, scoped);
            }
        }
    }
    if agent == Agent::Codex && !rows.is_empty() {
        for (index, (root, home)) in roots.iter().enumerate() {
            let scoped = rows
                .iter_mut()
                .zip(&candidates)
                .filter_map(|(row, (i, _))| (*i == index).then_some(row));
            titles::codex(home, root, scoped);
        }
    }
    if let Some(search) = search {
        rows = rows
            .into_iter()
            .zip(candidates)
            .filter_map(|(row, (index, file))| {
                let (root, home) = &roots[index];
                match search.matches_with_verifier(&row, root, home, &file, &verifiers[index]) {
                    Ok(true) => Some(row),
                    Ok(false) => None,
                    Err(_) => {
                        partial = true;
                        None
                    }
                }
            })
            .collect();
    }
    Ok(Page {
        rows,
        next,
        partial,
    })
}

fn display_row(
    agent: Agent,
    root: &Path,
    home: &Dir,
    f: &FileEntry,
    metadata_budget: &mut usize,
) -> Result<Row> {
    let verifier = publish::Verification::new(root);
    let mut row =
        build_card_with_verifier(agent, root, home, f, metadata_budget, false, &verifier)?
            .ok_or(STALE)?;
    if agent == Agent::Gemini && f.model.is_none() {
        let mut budget = MAX_BYTES;
        if let Some((title, _)) = sources::readonly::gemini_card(home, f, &mut budget) {
            row.title = title.and_then(|value| titles::label(&value, &f.id));
        }
    }
    Ok(row)
}

fn confirmed_empty(parsed: &native::Parsed) -> bool {
    parsed.complete
        && !parsed.paginated
        && parsed.body_unavailable.is_none()
        && parsed.turn_count() == Some(0)
        && parsed.turns.is_empty()
}

#[cfg(test)]
fn build_card(
    agent: Agent,
    root: &Path,
    home: &Dir,
    f: &FileEntry,
    metadata_budget: &mut usize,
    hide_empty: bool,
) -> Result<Option<Row>> {
    build_card_with_verifier(
        agent,
        root,
        home,
        f,
        metadata_budget,
        hide_empty,
        &publish::Verification::new(root),
    )
}

fn build_card_with_verifier(
    agent: Agent,
    root: &Path,
    home: &Dir,
    f: &FileEntry,
    metadata_budget: &mut usize,
    hide_empty: bool,
    verifier: &publish::Verification,
) -> Result<Option<Row>> {
    let mut model = f.model.as_deref().and_then(usage::recorded_model);
    let (mut cost_usd, mut cost_credits) = (None, None);
    let mut native_usage = usage::NativeUsage::new();
    let mut native_total_tokens = None;
    let mut native_usage_events = None;
    if hide_empty && agent == Agent::Zcode {
        if let Ok((parsed, _)) = sources::load(agent, root, home, f, None) {
            if parsed.body_unavailable == Some("sessionHistory.bodySourceMissing")
                || (parsed.body_unavailable.is_none()
                    && parsed.native_prompt_count == Some(0)
                    && parsed.turns.is_empty())
            {
                return Ok(None);
            }
        }
    }
    let (mut title, project) = if matches!(agent, Agent::Claude | Agent::Codex) {
        let (head_path, tail_path, multi_page_chain) =
            if agent == Agent::Codex && codex_pages::uses_pages(f) {
                codex_pages::card_paths(verifier, home, f)
            } else {
                (f.path.clone(), f.path.clone(), false)
            };
        let (b, whole) = read(home, &head_path, HEAD)?;
        if hide_empty && whole && b.is_empty() && !multi_page_chain {
            return Ok(None);
        }
        let mut parsed = native::decode(agent, &f.id, &b, whole)?;
        if hide_empty && whole && !multi_page_chain && confirmed_empty(&parsed) {
            return Ok(None);
        }
        if agent == Agent::Codex && parsed.title.is_none() && multi_page_chain {
            if let Ok((leaf_head, leaf_whole)) = read(home, &tail_path, HEAD) {
                if let Ok(leaf_parsed) = native::decode(agent, &f.id, &leaf_head, leaf_whole) {
                    parsed.title = leaf_parsed.title;
                }
            }
        }
        let mut expanded_whole = false;
        let tail = if whole && !multi_page_chain {
            Vec::new()
        } else if compression::packed(&tail_path) {
            let limit = MAX_BYTES.min(*metadata_budget);
            let (bytes, complete) = if limit > 0 {
                read(home, &tail_path, limit).unwrap_or_default()
            } else {
                (Vec::new(), false)
            };
            *metadata_budget = metadata_budget.saturating_sub(bytes.len());
            expanded_whole = complete;
            bytes
        } else {
            titles::tail(home, &tail_path, HEAD).unwrap_or_default()
        };
        model = titles::model(agent, &f.id, &b, &tail);
        if agent == Agent::Claude {
            parsed.title = titles::claude(&f.id, &b, &tail).or(parsed.title);
        } else {
            let codex_usage = if codex_pages::uses_pages(f) {
                codex_pages::usage_with_verifier(home, verifier, f, metadata_budget)
            } else if expanded_whole {
                usage::codex_journal(home, f, &tail, true, metadata_budget)
            } else if whole || !compression::packed(&f.path) {
                usage::codex_journal(home, f, &b, whole, metadata_budget)
            } else {
                None
            };
            if let Some(codex_usage) = codex_usage {
                native_total_tokens = codex_usage.total_tokens;
                native_usage_events = Some(codex_usage.events);
            }
        }
        if let Some(events) = &native_usage_events {
            native_usage = usage::sum_events(events).unwrap_or_default();
        }
        (parsed.title, parsed.cwd)
    } else if let Some(summary) = f.summary.as_ref().filter(|_| agent != Agent::Bosagent) {
        summary.clone()
    } else {
        let (parsed, _) = sources::load(agent, root, home, f, None)?;
        if hide_empty && agent != Agent::DoubaoWork && confirmed_empty(&parsed) {
            return Ok(None);
        }
        (parsed.title, parsed.cwd)
    };
    if matches!(agent, Agent::Kimi | Agent::Qwen | Agent::Qoder)
        && title
            .as_deref()
            .and_then(|s| titles::label(s, &f.id))
            .is_none()
    {
        title = sources::readonly::prompt_title(agent, home, f, metadata_budget);
    }
    if matches!(agent, Agent::Pi | Agent::Omp | Agent::Bosagent) {
        model = sources::pi::card_usage(agent, home, f, metadata_budget)
            .unwrap_or_default()
            .0;
        if let Ok((cost, tokens)) = sources::pi::billing(agent, home, f, metadata_budget) {
            cost_usd = cost;
            native_usage = tokens;
        } else {
            cost_usd = None;
        }
    }
    if matches!(agent, Agent::Workbuddy | Agent::WorkbuddyAi) {
        (cost_usd, cost_credits) =
            sources::readonly::workbuddy_cost(home, f, metadata_budget, &mut native_usage)
                .unwrap_or_default();
    }
    let mut models = Vec::new();
    if agent == Agent::Opencode {
        let need_title = title
            .as_deref()
            .and_then(|s| titles::label(s, &f.id))
            .is_none();
        if let Ok((name, cost, fallback_title, recorded_models)) =
            sources::opencode::card_metadata_with_models(root, home, f, need_title)
        {
            model = name;
            models = recorded_models;
            cost_usd = cost;
            if need_title {
                title = fallback_title;
            }
        }
    }
    if let Some(estimated) = sources::readonly::standard_card_usage(agent, home, f, metadata_budget)
    {
        native_usage = estimated;
    }
    if agent == Agent::Openclaw {
        if let Some((cost, tokens)) =
            sources::readonly::openclaw_card_usage(root, home, f, metadata_budget)
        {
            cost_usd = cost;
            native_usage = tokens;
        }
    }
    let mut provider = None;
    let mut provider_alias = None;
    let mut response_id = None;
    let mut model_gateway = None;
    if agent == Agent::DeepseekHarness {
        if let Some(card) = sources::readonly::deepseek_card(home, f, metadata_budget) {
            title = card.title.or(title);
            native_usage = card.usage;
            model = card.model.or(model);
            provider = card.provider;
            provider_alias = card.provider_alias;
            response_id = card.response_id;
            model_gateway = card.gateway;
        }
    }
    let model_alias = model
        .as_deref()
        .and_then(varyai_backend::services::usage_model_labels::history_alias);
    Ok(Some(Row {
        model: model.filter(|_| model_alias.is_none()),
        models,
        model_alias: model_alias.or(provider_alias),
        response_id,
        provider,
        model_gateway,
        cost_status: usage::recorded_cost_status(cost_usd.as_deref()),
        cost_usd,
        model_costs: Vec::new(),
        metrics: Default::default(),
        cost_credits,
        native_usage,
        native_total_tokens,
        native_usage_events,
        hermes_audit_scope: None,
        gateway_session_ids: Vec::new(),
        reference: Reference {
            agent,
            key: f.key.clone(),
        },
        title: title.and_then(|s| titles::label(&s, &f.id)),
        native_id: f.id.clone(),
        match_key: None,
        extra_match_keys: Vec::new(),
        project,
        updated: f.modified,
        archived: f.archived,
        trashable: trash::eligible(agent, f),
        cleanup_effect: trash::effect(agent, root, f),
    }))
}

struct Snapshot {
    root: PathBuf,
    parsed: native::Parsed,
    revision: String,
    file: FileEntry,
}
impl Snapshot {
    // Length and digest describe only what the user agreed to carry. A later
    // append is allowed only if the current active branch still has this prefix.
    fn continuation_revision(&self, count: usize) -> Result<String> {
        let turns = self.parsed.turns.get(..count).ok_or(STALE)?;
        let mut hash = Sha256::new();
        serde_json::to_writer(
            std::io::BufWriter::new(&mut hash),
            &(
                &self.file.key,
                &self.parsed.cwd,
                &self.parsed.provider,
                &self.parsed.title,
                turns,
            ),
        )
        .map_err(|_| FAILED)?;
        Ok(format!("turns/{count}/{:x}", hash.finalize()))
    }

    fn verify_continuation(&self, revision: &str) -> Result<usize> {
        if revision == self.revision {
            return Ok(self.parsed.turns.len());
        }
        let count = revision
            .strip_prefix("turns/")
            .and_then(|token| token.split_once('/'))
            .and_then(|(n, _)| n.parse::<usize>().ok())
            .filter(|n| *n > 0)
            .ok_or(STALE)?;
        if !self.parsed.complete || self.continuation_revision(count)? != revision {
            return Err(STALE);
        }
        Ok(count)
    }
}
fn snapshot(home: &Dir, grant: &Grant, r: &Reference) -> Result<Snapshot> {
    match snapshot_at(home, &grant.root, grant, r) {
        Err(STALE) => {
            for root in &grant.additional_roots {
                match snapshot_at(&store(root)?, root, grant, r) {
                    Err(STALE) => continue,
                    result => return result,
                }
            }
            Err(STALE)
        }
        result => result,
    }
}
fn snapshot_at(home: &Dir, root: &Path, grant: &Grant, r: &Reference) -> Result<Snapshot> {
    let file = locate(home, root, r)?;
    trash::ensure_visible(grant, &file.id)?;
    let (parsed, revision) = load_snapshot(grant.agent, root, home, &file, None)?;
    Ok(Snapshot {
        root: root.to_owned(),
        parsed,
        file,
        revision,
    })
}

fn load_snapshot(
    agent: Agent,
    root: &Path,
    home: &Dir,
    file: &FileEntry,
    export: Option<bool>,
) -> Result<(native::Parsed, String)> {
    if !matches!(agent, Agent::Codex | Agent::Claude) {
        return sources::load(agent, root, home, file, export);
    }
    load_journal(agent, home, file, export, &publish::Verification::new(root))
}

fn load_journal(
    agent: Agent,
    home: &Dir,
    file: &FileEntry,
    export: Option<bool>,
    verifier: &publish::Verification,
) -> Result<(native::Parsed, String)> {
    if agent == Agent::Codex && codex_pages::uses_pages(file) {
        return codex_pages::load(home, file, export, verifier);
    }
    let handle = home.open(&file.path).map_err(|_| STALE)?;
    let (mut parsed, revision, size, current_size) =
        native::stream(handle, &file.path, agent, &file.id, export)?;
    if agent == Agent::Codex
        && parsed.complete
        && !verifier.verified(&file.id, &parsed, size, current_size)
    {
        parsed.complete = false;
    }
    Ok((parsed, revision))
}

const TRANSCRIPT_ROUNDS_PER_PAGE: usize = 100;

fn transcript_page_end(turns: &[Turn], offset: usize) -> usize {
    let mut rounds = 0;
    for (index, turn) in turns.iter().enumerate().skip(offset) {
        if turn.role == "user" {
            if rounds == TRANSCRIPT_ROUNDS_PER_PAGE {
                return index;
            }
            rounds += 1;
        }
    }
    turns.len()
}

pub fn detail(r: Reference, offset: usize) -> Result<Detail> {
    let grant = Grant::acquire(r.agent)?;
    let s = snapshot(&store(&grant.root)?, &grant, &r)?;
    let end = transcript_page_end(&s.parsed.turns, offset);
    let next = (end < s.parsed.turns.len()).then_some(end);
    let complete = s.parsed.complete && !s.parsed.turns.is_empty();
    let turn_count = s.parsed.turn_count();
    let has_user = s.parsed.turns.iter().any(|t| t.role == "user");
    let history_plugin = crate::plugin::global_history_registry()
        .and_then(|registry| registry.get_for_agent(r.agent));
    let body_unavailable = s.parsed.body_unavailable.or_else(|| {
        s.parsed.turns.is_empty().then_some(
            history_plugin
                .and_then(|plugin| plugin.history_read().empty_body_message_key())
                .or_else(|| {
                    (history_plugin.is_none() && r.agent == Agent::DoubaoWork)
                        .then_some("sessionHistory.doubaoNoLocalTranscript")
                })
                .unwrap_or_else(|| {
                    if confirmed_empty(&s.parsed) {
                        "sessionHistory.bodyNoConversation"
                    } else {
                        "sessionHistory.bodyNotRecorded"
                    }
                }),
        )
    });
    let supports_handoff = history_plugin
        .map(|plugin| plugin.history_read().supports_handoff())
        .unwrap_or_else(|| handoff::Target::for_source(r.agent).is_some());
    let continuation_revision = if offset == 0 && complete && has_user && supports_handoff {
        Some(s.continuation_revision(s.parsed.turns.len())?)
    } else {
        None
    };
    let cwd = s.parsed.cwd.as_deref().filter(|cwd| safe_cwd(cwd).is_ok());
    let image_roots = images::session_roots(&s.root, &grant.root, &grant.additional_roots);
    let assistant_roots = images::assistant_roots(&image_roots, cwd.map(Path::new));
    let doubao_previews = if r.agent == Agent::DoubaoWork {
        s.parsed
            .turns
            .iter()
            .skip(offset)
            .take(end.saturating_sub(offset))
            .enumerate()
            .flat_map(|(index, turn)| {
                turn.attachments
                    .iter()
                    .filter_map(move |attachment| match attachment {
                        images::Attachment::DoubaoGenerated(url) => Some((index, url.clone())),
                        _ => None,
                    })
            })
            .take(doubao_account::media::DOWNLOAD_LIMIT)
            .collect()
    } else {
        Vec::new()
    };
    let messages = images::messages_with_assistant_roots(
        s.parsed
            .turns
            .into_iter()
            .skip(offset)
            .take(end.saturating_sub(offset)),
        &image_roots,
        cwd.map(Path::new),
        &assistant_roots,
    );
    let source_target = handoff::Target::for_source(r.agent);
    let original = cwd.and_then(|cwd| {
        let target = source_target?;
        let loc = handoff::Location::resolve(target, cwd).ok()?;
        if loc.root != grant.root {
            return None;
        }
        let command = publish::target_command(
            target,
            &loc,
            cwd,
            Path::new(target.tool()),
            &s.file.id,
            &s.file.path,
        )
        .ok()?;
        Some((command, loc.scope().ok()?))
    });
    let (command_preview, original_scope) = original.unzip();
    let terminals = if source_target.is_some() && offset == 0 {
        publish::installed_terminals()
    } else {
        Vec::new()
    };
    let targets = cwd
        .filter(|_| offset == 0 && has_user)
        .map(|path| handoff::options(r.agent, path))
        .unwrap_or_default();
    let desktop_available = offset == 0 && desktop::available(r.agent, &grant.root, &s.file.id);
    let handoff_unavailable = if cwd.is_none() {
        Some("sessionHistory.projectMissing")
    } else if !has_user {
        Some("sessionHistory.noReadableMessages")
    } else {
        None
    };
    grant.finish(|| {
        trash::ensure_visible(&grant, &s.file.id)?;
        Ok(Detail {
            body_unavailable,
            desktop_available,
            targets,
            command_preview,
            original_scope,
            terminals,
            messages,
            doubao_previews,
            next,
            complete,
            handoff_unavailable,
            turn_count,
            revision: s.revision,
            continuation_revision,
            project: s.parsed.cwd,
        })
    })
}

pub async fn detail_with_doubao_previews(
    reference: Reference,
    offset: usize,
    db: std::sync::Arc<varyai_backend::database::Database>,
) -> Result<Detail> {
    let agent = reference.agent;
    let grant = Grant::acquire(agent)?;
    let source_ref = reference.clone();
    let mut page = tauri::async_runtime::spawn_blocking(move || detail(source_ref, offset))
        .await
        .map_err(|_| FAILED)??;
    let consent = || {
        db.get_bool_flag(varyai_backend::services::doubao_work::CONSENT_KEY)
            .unwrap_or(false)
    };
    if page.doubao_previews.is_empty() || !consent() {
        return Ok(page);
    }
    let previews = std::mem::take(&mut page.doubao_previews);
    let Some(client) = doubao_account::media::client() else {
        return Ok(page);
    };
    use futures::{stream, StreamExt};
    let downloads = stream::iter(previews.into_iter().map(|(index, url)| {
        let client = client.clone();
        async move {
            (
                index,
                doubao_account::media::download(client, url, 6 * 1024 * 1024).await,
            )
        }
    }))
    .buffered(4)
    .collect::<Vec<_>>()
    .await;
    if !consent() {
        return Ok(page);
    }
    tauri::async_runtime::spawn_blocking(move || {
        let consent = db
            .get_bool_flag(varyai_backend::services::doubao_work::CONSENT_KEY)
            .unwrap_or(false);
        let home = store(&grant.root)?;
        let current = snapshot(&home, &grant, &reference)?;
        grant.finish(|| {
            trash::ensure_visible(&grant, &current.file.id)?;
            if current.revision != page.revision {
                return Err(STALE);
            }
            if consent {
                apply_doubao_previews(&mut page.messages, downloads);
            }
            Ok(page)
        })
    })
    .await
    .map_err(|_| FAILED)?
}

#[cfg(test)]
#[test]
fn generated_doubao_previews_only_fill_existing_assistant_image_slots() {
    const PNG: &str = "data:image/png;base64,iVBORw0KGgo=";
    let message = |role: &str, images| Message {
        steps: Vec::new(),
        role: role.into(),
        text: "Synthetic message".into(),
        images,
        image_urls: Vec::new(),
    };
    let mut messages = [
        message("user", 1),
        message("assistant", 2),
        message("assistant", 0),
    ];
    apply_doubao_previews(
        &mut messages,
        vec![
            (0, Some(PNG.into())),
            (1, Some(PNG.into())),
            (1, Some(PNG.into())),
            (1, None),
            (2, Some(PNG.into())),
            (3, Some(PNG.into())),
        ],
    );
    assert!(messages[0].image_urls.is_empty());
    assert_eq!(messages[1].image_urls, [PNG]);
    assert_eq!(messages[1].images, 2);
    assert!(messages[2].image_urls.is_empty());
}

fn apply_doubao_previews(messages: &mut [Message], downloads: Vec<(usize, Option<String>)>) {
    let used: usize = messages
        .iter()
        .flat_map(|m| &m.image_urls)
        .map(String::len)
        .sum();
    let mut remaining = (24usize * 1024 * 1024).saturating_sub(used);
    for (index, downloaded) in downloads {
        let Some(message) = messages.get_mut(index).filter(|m| m.role == "assistant") else {
            continue;
        };
        if let Some(url) =
            downloaded.and_then(|url| images::preview_url(&url, false, &mut remaining))
        {
            if message.image_urls.len() < message.images && !message.image_urls.contains(&url) {
                message.image_urls.push(url);
            }
        }
    }
}

fn safe_cwd(cwd: &str) -> Result<&Path> {
    let p = Path::new(cwd);
    if cwd.chars().any(char::is_control) || !super::access::is_local_absolute(p) || !p.is_dir() {
        return Err("sessionHistory.projectMissing");
    }
    Ok(p)
}
pub use publish::{action, Action, Receipt};

#[cfg(test)]
mod codex_search_tests;
