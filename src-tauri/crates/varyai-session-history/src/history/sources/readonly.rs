//! Read-only sources. Directory handles and native layouts constrain discovery. A row's
//! reference includes its Agent, grant root, source path and native ID.
use super::*;
use crate::access::is_local_absolute;
use crate::session_manager::providers::{deepseek_harness, trae};
use serde_json::Value;
use std::io::{ErrorKind, Read};
use std::path::Component;

mod deepseek_usage;
mod desktop_index;
pub(in crate::history) use desktop_index::is_index as desktop_card_path;
mod doubao;
pub(in crate::history) fn doubao_account_owner(home: &Dir, file: &FileEntry) -> Result<String> {
    doubao::account_owner(home, file)
}
pub(in crate::history) use doubao::media_journal_prefix;
mod files;
pub(in crate::history) use deepseek_usage::deepseek_card;
pub(crate) use files::prompt_title;
pub(crate) use files::staged_journal_title;
pub(crate) use indexes::hermes_audit_scopes;
pub(in crate::history) use indexes::{
    bump_hermes_recent_activity, hermes_metadata, t3_metadata, workbuddy_credits, zcode_usage,
};
mod indexes;
pub(in crate::history) use indexes::seconds as native_timestamp_seconds;
mod openclaw_usage;
mod standard_usage;
pub(in crate::history) mod steps;
pub(in crate::history) use openclaw_usage::card as openclaw_card_usage;
pub(in crate::history) use standard_usage::card_usage as standard_card_usage;
mod trae_native;
pub(in crate::history) use trae_native::fill_missing_models;
#[cfg(any(test, feature = "test-support"))]
#[allow(unused_imports)]
pub(in crate::history) use trae_native::fixtures as trae_fixtures;
mod workbuddy_usage;
pub(in crate::history) use workbuddy_usage::journal_cost as workbuddy_cost;
#[cfg(test)]
mod tests;

const MAX_VISITS: usize = 32_768;
const MAX_DISCOVERY_BYTES: usize = 64 * 1024 * 1024;
const MAX_RECORDS: usize = 60_000;

pub fn home(agent: Agent) -> Option<PathBuf> {
    use varyai_backend::services::{agent_clients, agent_connections::t3code};
    let config_dir = |id| {
        agent_clients::config_path(id)
            .ok()?
            .parent()
            .map(Path::to_owned)
    };
    let (path, other) = match agent {
        Agent::Workbuddy | Agent::WorkbuddyAi => {
            let cn = varyai_backend::workbuddy_config::get_workbuddy_dir();
            let intl = varyai_backend::workbuddy_config::get_workbuddy_ai_config_path()
                .parent()?
                .to_owned();
            if agent == Agent::Workbuddy {
                (cn, intl)
            } else {
                (intl, cn)
            }
        }
        Agent::Trae | Agent::TraeIntl => {
            use varyai_backend::services::trae_bridge::shared::Edition;
            let cn = trae::logs_dir(Edition::China)?;
            let intl = trae::logs_dir(Edition::International)?;
            if agent == Agent::Trae {
                (cn, intl)
            } else {
                (intl, cn)
            }
        }
        Agent::ClaudeDesktop => return cowork_home(),
        Agent::DoubaoWork => return doubao_home(),
        Agent::Openclaw => {
            return openclaw_home(
                varyai_backend::settings::get_openclaw_override_dir(),
                std::env::var_os("OPENCLAW_STATE_DIR")
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from),
                varyai_backend::config::get_home_dir().join(".openclaw"),
            )
        }
        Agent::Gemini => return Some(varyai_backend::gemini_config::get_gemini_dir()),
        Agent::DeepseekHarness => return Some(deepseek_harness::dsh_home()),
        Agent::Hermes => {
            return varyai_backend::services::agent_connections::hermes_history_home().ok()
        }
        Agent::Kimi => return config_dir("kimi"),
        Agent::Qwen => return config_dir("qwen"),
        Agent::Zcode => return config_dir("zcode"),
        Agent::Qoder => (
            varyai_backend::qoder_config::directory(),
            varyai_backend::config::get_home_dir().join(".qoder"),
        ),
        Agent::T3code => return t3code::settings_path().parent().map(Path::to_owned),
        Agent::Bosagent => {
            return varyai_backend::services::agent_connections::bosagent::root()
                .ok()
                .map(|root| root.join("runtime/sessions"))
        }
        _ => return None,
    };
    if !is_local_absolute(&path) || !is_local_absolute(&other) {
        return None;
    }
    if let (Ok(a), Ok(b)) = (path.canonicalize(), other.canonicalize()) {
        if a.starts_with(&b) || b.starts_with(&a) {
            return None;
        }
    }
    Some(path)
}

fn doubao_home() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        // Windows known-folder APIs do not follow a subprocess LOCALAPPDATA
        // override. Test builds must never discover the real desktop profile.
        #[cfg(any(test, feature = "test-support"))]
        if std::env::var("CC_SWITCH_TEST_HOME").is_ok_and(|home| !home.trim().is_empty()) {
            return Some(
                varyai_backend::config::get_home_dir().join("AppData/Local/DoubaoWork/User Data"),
            );
        }
        // Chromium's "User Data" directory (profiles, the IndexedDB conversation
        // catalog, and the agent-mode workspace) lives under LOCALAPPDATA on
        // Windows, not under Roaming APPDATA.
        dirs::data_local_dir()
            .map(|d| d.join("DoubaoWork").join("User Data"))
            .filter(|p| is_local_absolute(p))
    }
    #[cfg(not(target_os = "windows"))]
    {
        dirs::data_dir().map(|d| d.join("DoubaoWork"))
    }
}

fn openclaw_home(
    configured: Option<PathBuf>,
    state: Option<PathBuf>,
    fallback: PathBuf,
) -> Option<PathBuf> {
    let path = configured.or(state).unwrap_or(fallback);
    is_local_absolute(&path).then_some(path)
}

fn cowork_home() -> Option<PathBuf> {
    varyai_backend::claude_desktop_config::history_data_dirs()
        .into_iter()
        .find(|p| is_local_absolute(p) && p.symlink_metadata().is_ok_and(|m| m.is_dir()))
}

fn valid_id(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= 256 && !id.chars().any(char::is_control)
}

fn label(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(160).collect())
}

fn checked(home: &Dir, path: &Path) -> Result<cap_std::fs::Metadata> {
    let mut relative = PathBuf::new();
    for component in path.components() {
        let Component::Normal(part) = component else {
            return Err(STALE);
        };
        relative.push(part);
        let meta = home.symlink_metadata(&relative).map_err(|_| STALE)?;
        if meta.is_symlink() {
            return Err(STALE);
        }
    }
    let meta = home.symlink_metadata(&relative).map_err(|_| STALE)?;
    if !meta.is_file() {
        return Err(STALE);
    }
    Ok(meta)
}

fn modified(meta: &cap_std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|m| m.into_std().duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

fn bytes(home: &Dir, path: &Path, limit: usize) -> Result<(Vec<u8>, bool)> {
    checked(home, path)?;
    compression::prefix(home.open(path).map_err(|_| STALE)?, path, limit)
}

// Only descend directories at these exact depths, and only through regular directory entries.
// Literal components are looked up directly to avoid enumerating unrelated configuration.
fn layout(agent: Agent) -> &'static [&'static str] {
    match agent {
        Agent::ClaudeDesktop => &[
            "local-agent-mode-sessions",
            "*",
            "*",
            "local_*",
            ".claude",
            "projects",
            "*",
            "*.jsonl",
        ],
        Agent::Workbuddy | Agent::WorkbuddyAi => &["projects", "*", "*.jsonl"],
        Agent::Openclaw => &["agents", "*", "sessions", "*.jsonl"],
        Agent::Gemini => &["tmp", "*", "chats", "session-*"],
        Agent::Hermes => &["sessions", "*"],
        Agent::DeepseekHarness => &["sessions", "*", "session-*", "*"],
        Agent::Kimi => &["sessions", "*", "*", "state.json"],
        Agent::Qoder => &["projects", "*", "transcript", "*.jsonl"],
        Agent::Qwen => &["projects", "*", "chats", "*.jsonl"],
        Agent::Trae | Agent::TraeIntl => &["*", "*", "*"],
        _ => &[],
    }
}

fn matches_part(pattern: &str, part: &str) -> bool {
    match pattern.split_once('*') {
        Some((prefix, suffix)) => {
            part.starts_with(prefix)
                && part.ends_with(suffix)
                && part.len() > prefix.len() + suffix.len()
        }
        None => part == pattern,
    }
}

fn matches_path(agent: Agent, path: &Path) -> bool {
    match agent {
        Agent::Qoder | Agent::Qwen if pattern_matches(&["projects", "*", "*.jsonl"], path) => true,
        Agent::DeepseekHarness => {
            pattern_matches(layout(agent), path)
                && path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .and_then(files::deepseek_version)
                    .is_some()
        }
        Agent::Gemini | Agent::Hermes => {
            pattern_matches(layout(agent), path)
                && compression::logical(path)
                    .extension()
                    .is_some_and(|e| e == "json" || e == "jsonl")
        }
        _ => pattern_matches(layout(agent), path),
    }
}

fn matches_file(pattern: &str, name: &str) -> bool {
    compression::logical(Path::new(name))
        .to_str()
        .is_some_and(|name| matches_part(pattern, name))
}

fn pattern_matches(layout: &[&str], path: &Path) -> bool {
    let mut components = path.components();
    !layout.is_empty() && layout.iter().enumerate().all(|(index, pattern)| matches!(components.next(), Some(Component::Normal(n)) if n.to_str().is_some_and(|s| {
        if index + 1 == layout.len() { matches_file(pattern, s) } else { matches_part(pattern, s) }
    })))
        && components.next().is_none()
}

// Call only on an entry returned by discovery. A database title can share a UUID with
// a file-backed session, so an Agent-level switch alone cannot decide this.
pub fn recycle_eligible(agent: Agent, path: &Path) -> bool {
    match agent {
        Agent::ClaudeDesktop => desktop_card_path(path) || matches_path(agent, path),
        Agent::Workbuddy | Agent::WorkbuddyAi => {
            path == Path::new("workbuddy.db") || matches_path(agent, path)
        }
        Agent::Kimi | Agent::Qoder | Agent::DeepseekHarness => matches_path(agent, path),
        _ => false,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenclawSession {
    session_id: String,
    display_name: Option<String>,
    model: Option<String>,
}

struct Scan {
    visited: usize,
    remaining: usize,
    partial: bool,
    paths: Vec<(PathBuf, u64)>,
    names: HashMap<PathBuf, HashMap<String, OpenclawSession>>,
}

impl Scan {
    fn new() -> Self {
        Self {
            visited: 0,
            remaining: MAX_DISCOVERY_BYTES,
            partial: false,
            paths: Vec::new(),
            names: HashMap::new(),
        }
    }
    fn prefix(&mut self, home: &Dir, path: &Path, limit: usize) -> Result<(Vec<u8>, bool)> {
        if self.remaining == 0 {
            return Err("sessionHistory.limit");
        }
        let result = bytes(home, path, limit.min(self.remaining))?;
        self.remaining = self.remaining.saturating_sub(result.0.len().max(1));
        Ok(result)
    }

    fn walk(&mut self, home: &Dir, dir: &Path, layout: &[&str]) -> Result<()> {
        let Some((&part, rest)) = layout.split_first() else {
            return Ok(());
        };
        if !part.contains('*') {
            let child = dir.join(part);
            if rest.is_empty() {
                match compression::find(home, &child) {
                    Ok(Some(path)) => match checked(home, &path) {
                        Ok(meta) => self.paths.push((path, modified(&meta))),
                        Err(_) => self.partial = true,
                    },
                    Ok(None) => (),
                    Err(_) => self.partial = true,
                }
                return Ok(());
            }
            match home.symlink_metadata(&child) {
                Ok(meta) if meta.is_dir() => self.walk(home, &child, rest)?,
                Err(e) if e.kind() == ErrorKind::NotFound => (),
                _ => self.partial = true,
            }
            return Ok(());
        }
        let entries = if dir.as_os_str().is_empty() {
            home.entries()
        } else {
            home.read_dir(dir)
        };
        let Ok(entries) = entries else {
            self.partial = true;
            return Ok(());
        };
        for entry in entries {
            self.visited += 1;
            if self.visited > MAX_VISITS {
                return Err("sessionHistory.limit");
            }
            let Ok(entry) = entry else {
                self.partial = true;
                continue;
            };
            let name = entry.file_name();
            if !name.to_str().is_some_and(|s| {
                if rest.is_empty() {
                    matches_file(part, s)
                } else {
                    matches_part(part, s)
                }
            }) {
                continue;
            }
            let child = dir.join(name);
            match entry.file_type() {
                Ok(ty) if rest.is_empty() && ty.is_file() => {
                    if let Ok(meta) = entry.metadata() {
                        self.paths.push((child, modified(&meta)));
                    }
                }
                Ok(ty) if !rest.is_empty() && ty.is_dir() => self.walk(home, &child, rest)?,
                Ok(ty) if !ty.is_symlink() => (),
                _ => self.partial = true,
            }
        }
        Ok(())
    }
}

pub(crate) fn grok_summaries(home: &Dir) -> Result<Vec<PathBuf>> {
    let mut scan = Scan::new();
    scan.walk(home, Path::new(""), &["*", "*", "summary.json"])?;
    if scan.partial {
        return Err(UNSUPPORTED);
    }
    compression::prefer_plain(&mut scan.paths, |(path, _)| path);
    Ok(scan.paths.into_iter().map(|(path, _)| path).collect())
}

pub(super) fn entries(agent: Agent, root: &Path, home: &Dir) -> Result<(Vec<FileEntry>, bool)> {
    recent_entries(agent, root, home, 0)
}

pub(in crate::history) fn recent_entries(
    agent: Agent,
    root: &Path,
    home: &Dir,
    since: u64,
) -> Result<(Vec<FileEntry>, bool)> {
    let mut scan = Scan::new();
    if agent == Agent::DoubaoWork {
        let rows = doubao::entries(root, home, &mut scan)?;
        return Ok((rows, scan.partial));
    }
    let mut rows = Vec::new();
    scan.walk(home, Path::new(""), layout(agent))?;
    if agent == Agent::Openclaw {
        let mut legacy = std::mem::take(&mut scan.paths);
        scan.walk(home, Path::new(""), indexes::OPENCLAW_STORE)?;
        for (path, modified) in std::mem::take(&mut scan.paths) {
            if !indexes::is_index(agent, &path) {
                continue;
            }
            let owner = path.ancestors().nth(2).ok_or(STALE)?;
            legacy.retain(|(p, _)| !p.starts_with(owner));
            match indexes::rows(agent, root, home, &path, modified, &mut Vec::new()) {
                Ok((sessions, partial)) => {
                    rows.extend(sessions);
                    scan.partial |= partial;
                }
                Err(_) => scan.partial = true,
            }
        }
        scan.paths = legacy;
    }
    if matches!(agent, Agent::Qoder | Agent::Qwen) {
        scan.walk(home, Path::new(""), &["projects", "*", "*.jsonl"])?;
    }
    for path in indexes::paths(agent) {
        let path = Path::new(path);
        match home.symlink_metadata(path) {
            Ok(m) if m.is_file() => {
                match indexes::rows(agent, root, home, path, modified(&m), &mut scan.paths) {
                    Ok((indexed, truncated)) => {
                        let existing: HashSet<_> =
                            rows.iter().map(|r: &FileEntry| r.id.clone()).collect();
                        rows.extend(indexed.into_iter().filter(|r| !existing.contains(&r.id)));
                        scan.partial |= truncated;
                    }
                    Err(_) => scan.partial = true,
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            _ => scan.partial = true,
        }
    }
    let mut paths = std::mem::take(&mut scan.paths);
    paths.retain(|(_, modified)| *modified >= since);
    compression::prefer_plain(&mut paths, |(path, _)| path);
    if agent == Agent::DeepseekHarness {
        files::latest_versions(&mut paths);
    }
    let indexed: HashMap<_, _> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| (r.id.clone(), i))
        .collect();
    let mut file_ids = HashSet::new();
    if matches!(agent, Agent::Trae | Agent::TraeIntl) {
        rows = indexes::logs(agent, root, home, &mut scan, paths)?;
        scan.partial |= trae_native::append(agent, root, &mut rows);
    } else {
        for (path, timestamp) in paths {
            match files::summary(agent, home, &path, &mut scan) {
                Ok(Some(((id, mut title, cwd), mut model))) if valid_id(&id) => {
                    let mut archived = false;
                    let mut updated = timestamp;
                    if since == 0 && matches!(agent, Agent::Workbuddy | Agent::WorkbuddyAi) {
                        updated = indexed.get(&id).map_or(0, |&i| rows[i].modified);
                    }
                    if let Some(&i) = indexed.get(&id) {
                        let index = &mut rows[i];
                        archived = index.archived;
                        if agent == Agent::Hermes {
                            index.model = model.or(index.model.take());
                            continue;
                        }
                        title = index.summary.as_ref().and_then(|s| s.0.clone()).or(title);
                        model = model.or_else(|| index.model.clone());
                    }
                    file_ids.insert(id.clone());
                    let mut row = entry(agent, root, id, path, updated);
                    row.archived = archived;
                    row.model = model;
                    row.summary = Some((title, cwd));
                    rows.push(row);
                }
                Ok(_) => (),
                Err(_) => scan.partial = true,
            }
        }
    }
    if agent == Agent::ClaudeDesktop {
        desktop_index::append(root, home, &mut scan, &mut rows)?;
    }
    if agent == Agent::Hermes && since > 0 {
        bump_hermes_recent_activity(root, home, &mut rows, since);
    }
    rows.retain(|r| !indexes::is_index(agent, &r.path) || !file_ids.contains(&r.id));
    Ok((rows, scan.partial))
}

pub(in crate::history) fn gemini_card(
    home: &Dir,
    file: &FileEntry,
    budget: &mut usize,
) -> Option<(Option<String>, Option<String>)> {
    let size = if compression::packed(&file.path) {
        MAX_BYTES.min(*budget)
    } else {
        usize::try_from(checked(home, &file.path).ok()?.len()).ok()?
    };
    if !(HEAD + 1..=MAX_BYTES.min(*budget)).contains(&size) {
        return None;
    }
    let (buf, complete) = bytes(home, &file.path, size).ok()?;
    *budget -= buf.len();
    if !complete {
        return None;
    }
    let mut parsed = native::Parsed::empty(false, None);
    let model = files::gemini_metadata(
        &buf,
        &file.id,
        compression::logical(&file.path)
            .extension()
            .is_some_and(|e| e == "jsonl"),
        &mut parsed,
        false,
    )
    .ok()?;
    Some((parsed.title, model))
}

pub(in crate::history) fn is_single_file(agent: Agent, path: &Path) -> bool {
    !indexes::is_index(agent, path)
        && agent != Agent::DoubaoWork
        && !(agent == Agent::ClaudeDesktop && desktop_index::is_index(path))
        && !matches!(agent, Agent::Trae | Agent::TraeIntl)
        && matches_path(agent, path)
}

pub(super) fn load(
    agent: Agent,
    root: &Path,
    home: &Dir,
    file: &FileEntry,
    export: Option<bool>,
) -> Result<(native::Parsed, String)> {
    if !valid_id(&file.id)
        || entry(
            agent,
            root,
            file.id.clone(),
            file.path.clone(),
            file.modified,
        )
        .key != file.key
    {
        return Err(STALE);
    }
    if export.is_some() {
        return Err(UNSUPPORTED);
    }
    if indexes::is_index(agent, &file.path) {
        return indexes::load(agent, root, home, file);
    }
    if agent == Agent::DoubaoWork {
        return doubao::load(root, home, file);
    }
    if agent == Agent::ClaudeDesktop && desktop_index::is_index(&file.path) {
        return desktop_index::load(home, file);
    }
    if matches!(agent, Agent::Trae | Agent::TraeIntl) {
        return trae_native::load(agent, home, file);
    }
    if !matches_path(agent, &file.path) {
        return Err(STALE);
    }
    files::load(agent, home, file)
}
