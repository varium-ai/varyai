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
    for (index, file) in files {
        let (root, home) = &roots[*index];
        // The native reader owns archive decoding and active-branch validation.
        // A size-based skip changes both the displayed date and page membership
        // to filesystem time, even when the conversation is fully readable.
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
