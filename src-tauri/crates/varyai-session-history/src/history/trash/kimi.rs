use super::*;

pub(crate) fn legacy_title(
    home: &Dir,
    bin: &Dir,
    plan: &files::Manifest,
    id: &str,
) -> Option<String> {
    let [session] = plan.paths.as_slice() else {
        return None;
    };
    let state = session.join("state.json");
    if session.file_name().and_then(|name| name.to_str()) != Some(id)
        || !sources::readonly::recycle_eligible(Agent::Kimi, &state)
    {
        return None;
    }
    let (owner, path) = if files::exists(home, session).ok()? {
        (home, state)
    } else {
        (bin, Path::new("item-0").join("state.json"))
    };
    let path = compression::find(owner, &path).ok()??;
    let (_, metadata) = archive::document(owner, &path).ok()?;
    if !["id", "sessionId"]
        .iter()
        .filter_map(|key| metadata.get(*key))
        .all(|value| value.as_str() == Some(id))
        || (metadata.get("id").is_none() && metadata.get("sessionId").is_none())
    {
        return None;
    }
    if let Some(archive::Archive::Kimi { created_at, .. }) = &plan.archive {
        if metadata["createdAt"].as_u64() != *created_at {
            return None;
        }
    }
    let file = FileEntry {
        codex_pages: Vec::new(),
        id: id.to_owned(),
        key: String::new(),
        path,
        modified: 0,
        model: None,
        archived: false,
        summary: None,
    };
    ["title", "customTitle", "aiTitle"]
        .iter()
        .find_map(|key| {
            metadata[*key]
                .as_str()
                .and_then(|value| titles::label(value, id))
        })
        .or_else(|| {
            let mut budget = MAX_BYTES;
            sources::readonly::prompt_title(Agent::Kimi, owner, &file, &mut budget)
        })
        .and_then(|value| titles::label(&value, id))
}
