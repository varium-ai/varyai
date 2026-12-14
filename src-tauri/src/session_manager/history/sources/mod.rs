use super::*;

pub(in crate::session_manager::history) mod bosagent;
mod grok;
pub(super) mod opencode;
pub(super) mod pi;
pub(super) mod readonly;

fn entry(agent: Agent, root: &Path, id: String, path: PathBuf, modified: u64) -> FileEntry {
    let key = digest(format!("{agent:?}\0{}\0{}\0{id}", root.display(), path.display()).as_bytes());
    FileEntry {
        codex_pages: Vec::new(),
        id,
        path,
        key,
        modified,
        model: None,
        archived: false,
        summary: None,
    }
}

pub(super) fn entries(agent: Agent, root: &Path, home: &Dir) -> Result<(Vec<FileEntry>, bool)> {
    match agent {
        Agent::Pi | Agent::Omp | Agent::Bosagent => pi::entries(agent, root, home),
        Agent::Grok => grok::entries(agent, root, home),
        Agent::Opencode => opencode::entries(agent, root, home),
        _ => readonly::entries(agent, root, home),
    }
}

pub(super) fn load(
    agent: Agent,
    root: &Path,
    home: &Dir,
    file: &FileEntry,
    export: Option<bool>,
) -> Result<(native::Parsed, String)> {
    match agent {
        Agent::Pi | Agent::Omp | Agent::Bosagent => pi::load(agent, root, home, file, export),
        Agent::Grok => grok::load(agent, root, home, file, export),
        Agent::Opencode => opencode::load(agent, root, home, file, export),
        _ => readonly::load(agent, root, home, file, export),
    }
}
