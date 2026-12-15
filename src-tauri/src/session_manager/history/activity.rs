use super::*;

pub(super) fn latest(parsed: &native::Parsed) -> Option<u64> {
    parsed
        .turns
        .iter()
        .filter(|turn| {
            matches!(turn.role.as_str(), "user" | "assistant")
                && (!turn.text.trim().is_empty() || !turn.images.is_empty())
                && turn.tool.is_none()
                && !turn.text.starts_with("[Historical tool ")
        })
        .filter_map(|turn| chrono::DateTime::parse_from_rfc3339(&turn.at).ok())
        .filter_map(|stamp| u64::try_from(stamp.timestamp()).ok())
        .filter(|stamp| *stamp > 0)
        .max()
}

pub(super) fn refresh(
    agent: Agent,
    roots: &[(&Path, Dir)],
    files: &mut [(usize, FileEntry)],
) -> HashMap<String, u64> {
    let mut timestamps = HashMap::new();
    if matches!(agent, Agent::Trae | Agent::TraeIntl) {
        return timestamps;
    }
    files.sort_unstable_by(|(_, first), (_, second)| {
        second
            .modified
            .cmp(&first.modified)
            .then_with(|| first.key.cmp(&second.key))
    });
    let mut remaining = 64 * 1024 * 1024;
    for (index, file) in files {
        if remaining == 0 {
            break;
        }
        let (root, home) = &roots[*index];
        let mut paths = std::iter::once(&file.path).chain(file.codex_pages.iter());
        let size = paths.try_fold(0usize, |total, path| {
            let metadata = home.symlink_metadata(path).ok()?;
            if !metadata.is_file() || compression::packed(path) {
                return None;
            }
            total.checked_add(usize::try_from(metadata.len()).ok()?)
        });
        let Some(size) = size.filter(|size| *size <= remaining.min(4 * 1024 * 1024)) else {
            continue;
        };
        remaining -= size.max(1);
        if let Ok((parsed, _)) = load_snapshot(agent, root, home, file, None) {
            if parsed.body_unavailable.is_none() {
                if let Some(updated) = latest(&parsed) {
                    timestamps.insert(file.key.clone(), updated);
                }
            }
        }
    }
    timestamps
}
