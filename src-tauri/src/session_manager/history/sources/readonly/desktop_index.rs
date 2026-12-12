//! Claude Desktop records session cards separately from optional Code or Cowork transcripts.
use super::*;

const MAX_METADATA: usize = 8 * 1024 * 1024;
const CODE: &[&str] = &["claude-code-sessions", "*", "*", "local_*.json"];
const COWORK: &[&str] = &["local-agent-mode-sessions", "*", "*", "local_*.json"];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    session_id: String,
    cli_session_id: Option<String>,
    title: Option<String>,
    cwd: Option<String>,
    model: Option<String>,
    initial_message: Option<String>,
    last_activity_at: Option<u64>,
    #[serde(default)]
    is_archived: bool,
}

impl Metadata {
    fn parse(path: &Path, bytes: &[u8], whole: bool) -> Result<Self> {
        if !whole {
            return Err("sessionHistory.limit");
        }
        let meta: Self = serde_json::from_slice(bytes).map_err(|_| UNSUPPORTED)?;
        if compression::logical(path)
            .file_stem()
            .and_then(|s| s.to_str())
            != Some(&meta.session_id)
            || !valid_id(&meta.session_id)
            || meta
                .cli_session_id
                .as_deref()
                .is_some_and(|id| !id.is_empty() && !valid_id(id))
        {
            return Err(STALE);
        }
        Ok(meta)
    }
    fn id(&self) -> &str {
        self.cli_session_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .unwrap_or(&self.session_id)
    }
}

pub(in crate::session_manager::history) fn is_index(path: &Path) -> bool {
    pattern_matches(CODE, path) || pattern_matches(COWORK, path)
}

pub(super) fn append(
    root: &Path,
    home: &Dir,
    scan: &mut Scan,
    rows: &mut Vec<FileEntry>,
) -> Result<()> {
    scan.walk(home, Path::new(""), CODE)?;
    scan.walk(home, Path::new(""), COWORK)?;
    let embedded: HashMap<_, _> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            Some((
                (
                    f.path.ancestors().nth(4)?.with_extension("json"),
                    f.id.clone(),
                ),
                i,
            ))
        })
        .collect();
    for (path, modified) in std::mem::take(&mut scan.paths) {
        let meta = scan
            .prefix(home, &path, MAX_METADATA)
            .and_then(|(b, whole)| Metadata::parse(&path, &b, whole));
        let Ok(meta) = meta else {
            scan.partial = true;
            continue;
        };
        let id = meta.id().to_owned();
        if let Some(&i) = embedded.get(&(compression::logical(&path).to_owned(), id.clone())) {
            rows[i].archived = meta.is_archived;
            continue;
        }
        let updated = meta
            .last_activity_at
            .filter(|n| *n > 0)
            .map_or(
                modified,
                |n| if n >= 1_000_000_000_000 { n / 1000 } else { n },
            );
        let mut row = entry(Agent::ClaudeDesktop, root, id, path, updated);
        row.model = meta.model;
        row.archived = meta.is_archived;
        row.summary = Some((
            label(meta.title.as_deref()).or_else(|| label(meta.initial_message.as_deref())),
            meta.cwd
                .filter(|s| !s.is_empty() && !s.chars().any(char::is_control)),
        ));
        rows.push(row);
    }
    Ok(())
}

fn code_file(home: &Dir, projects: &Path, id: &str) -> Result<Option<PathBuf>> {
    if !canonical_id(id) {
        return Err(STALE);
    }
    for parent in projects
        .ancestors()
        .take_while(|p| !p.as_os_str().is_empty())
    {
        match home.symlink_metadata(parent) {
            Ok(m) if m.is_dir() => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            _ => return Err(STALE),
        }
    }
    let mut found = None;
    // Only probe the named transcript in each project. Other sessions need not be opened.
    for (i, project) in home.read_dir(projects).map_err(|_| STALE)?.enumerate() {
        if i >= MAX_VISITS {
            return Err("sessionHistory.limit");
        }
        let project = project.map_err(|_| STALE)?;
        if !project.file_type().map_err(|_| STALE)?.is_dir() {
            continue;
        }
        let path = projects
            .join(project.file_name())
            .join(format!("{id}.jsonl"));
        if let Some(path) = compression::find(home, &path)? {
            if found.replace(path).is_some() {
                return Err(STALE);
            }
        }
    }
    Ok(found)
}

fn linked_transcript(id: &str) -> Result<Option<(native::Parsed, String)>> {
    let grant = Grant::acquire(Agent::Claude)?;
    let home = store(&grant.root)?;
    let file = code_file(&home, Path::new("projects"), id)?;
    trash::ensure_visible(&grant, id)?;
    let result = file
        .map(|path| read_transcript(&home, &path, id))
        .transpose()?;
    grant.finish(|| {
        trash::ensure_visible(&grant, id)?;
        Ok(result)
    })
}

fn read_transcript(home: &Dir, file: &Path, id: &str) -> Result<(native::Parsed, String)> {
    let (contents, whole) = bytes(home, file, MAX_BYTES)?;
    let mut parsed = native::Parsed::empty(false, None);
    files::claude_branch(Agent::ClaudeDesktop, &mut parsed, &contents, whole, id)?;
    Ok((parsed, digest(&contents)))
}

fn cowork_transcript(
    home: &Dir,
    path: &Path,
    local: &str,
    cli: &str,
) -> Result<Option<(native::Parsed, String)>> {
    let uuid = local
        .strip_prefix("local_")
        .filter(|s| canonical_id(s))
        .ok_or(STALE)?;
    let projects = path
        .parent()
        .ok_or(STALE)?
        .join(&uuid[..8])
        .join(".claude/projects");
    let file = code_file(home, &projects, cli)?;
    file.map(|path| read_transcript(home, &path, cli))
        .transpose()
}

pub(super) fn card_usage(
    home: &Dir,
    file: &FileEntry,
    budget: &mut usize,
) -> Option<usage::NativeUsage> {
    let limit = MAX_METADATA.min(*budget);
    let (data, whole) = bytes(home, &file.path, limit).ok()?;
    *budget = budget.saturating_sub(data.len());
    let meta = Metadata::parse(&file.path, &data, whole).ok()?;
    if meta.id() != file.id {
        return None;
    }
    let cli = meta.cli_session_id.as_deref().filter(|s| canonical_id(s))?;
    let read_usage = |source: &Dir, path: PathBuf, budget: &mut usize| {
        let transcript = FileEntry {
            id: cli.to_owned(),
            path,
            key: String::new(),
            modified: 0,
            model: None,
            archived: false,
            summary: None,
        };
        standard_usage::card_usage(Agent::ClaudeDesktop, source, &transcript, budget)
    };
    if pattern_matches(CODE, &file.path) {
        let grant = Grant::acquire(Agent::Claude).ok()?;
        let source = store(&grant.root).ok()?;
        trash::ensure_visible(&grant, cli).ok()?;
        let path = code_file(&source, Path::new("projects"), cli).ok()??;
        let totals = read_usage(&source, path, budget);
        return grant
            .finish(|| {
                trash::ensure_visible(&grant, cli)?;
                Ok(totals)
            })
            .ok()?;
    }
    let uuid = meta
        .session_id
        .strip_prefix("local_")
        .filter(|id| canonical_id(id))?;
    let projects = file
        .path
        .parent()?
        .join(&uuid[..8])
        .join(".claude/projects");
    let path = code_file(home, &projects, cli).ok()??;
    read_usage(home, path, budget)
}

pub(super) fn load(home: &Dir, file: &FileEntry) -> Result<(native::Parsed, String)> {
    let (bytes, whole) = bytes(home, &file.path, MAX_METADATA)?;
    let meta = Metadata::parse(&file.path, &bytes, whole)?;
    if meta.id() != file.id {
        return Err(STALE);
    }
    let revision = digest(&bytes);
    let mut index_only = meta.cli_session_id.is_none();
    let mut body_unavailable = None;
    if let Some(id) = meta.cli_session_id.as_deref().filter(|s| canonical_id(s)) {
        let transcript = if pattern_matches(CODE, &file.path) {
            linked_transcript(id)
        } else {
            cowork_transcript(home, &file.path, &meta.session_id, id)
        };
        index_only = matches!(transcript, Ok(None));
        body_unavailable = match &transcript {
            Ok(None) => Some("sessionHistory.bodySourceMissing"),
            Err("sessionHistory.denied") => Some("sessionHistory.denied"),
            Err(_) => Some("sessionHistory.readFailed"),
            _ => None,
        };
        if let Ok(Some((mut parsed, linked_revision))) = transcript {
            parsed.cwd = meta.cwd;
            parsed.title = meta.title;
            return Ok((
                parsed,
                digest(format!("{revision}/{linked_revision}").as_bytes()),
            ));
        }
    }
    let mut parsed = native::Parsed::empty(false, None);
    parsed.body_unavailable = body_unavailable;
    parsed.cwd = meta.cwd;
    parsed.title = meta.title;
    if let Some(text) = meta.initial_message.filter(|s| !s.trim().is_empty()) {
        parsed.turns.push(Turn::text("user", &text, ""));
    } else if index_only {
        parsed.native_prompt_count = Some(0);
    }
    Ok((parsed, revision))
}
