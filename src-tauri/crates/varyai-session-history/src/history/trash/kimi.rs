use super::*;
use std::io::{Read, Seek, SeekFrom, Write};

fn valid_session_id(id: &str) -> bool {
    !id.is_empty()
        && Path::new(id).file_name().and_then(|n| n.to_str()) == Some(id)
        && !id.contains(['/', '\\', ':', '\0'])
}

/// Signal Kimi Code Desktop's session-index projector to reconcile this session
/// from disk (matches Kimi Code's `sessions/.index-dirty/<sessionId>.<ms>` marker).
pub(super) fn mark_dirty(home: &Dir, session_id: &str) {
    if !valid_session_id(session_id) {
        return;
    }
    let Ok(sessions) = sources::pi::child(home, Path::new("sessions")) else {
        return;
    };
    let dirty_name = Path::new(".index-dirty");
    if sessions
        .symlink_metadata(dirty_name)
        .is_err_and(|e| e.kind() == ErrorKind::NotFound)
    {
        let _ = handoff::pi::create_directory(&sessions, dirty_name);
    }
    let Ok(dirty) = sources::pi::child(&sessions, dirty_name) else {
        return;
    };
    let stamp = chrono::Utc::now().timestamp_millis().max(0);
    let marker = format!("{session_id}.{stamp}");
    let _ = handoff::pi::new_file(&dirty, &marker);
}

/// Record a native deletion tombstone in Kimi Code's `session_index.jsonl` (when
/// present as a regular file) and invalidate its query-store session index.
pub(super) fn mark_purged(home: &Dir, session_id: &str) {
    if !valid_session_id(session_id) {
        return;
    }
    mark_dirty(home, session_id);
    let index = Path::new("session_index.jsonl");
    if !home
        .symlink_metadata(index)
        .is_ok_and(|meta| meta.is_file())
    {
        return;
    }
    let mut needs_leading_newline = false;
    if let Ok(mut reader) = home.open(index) {
        if let Ok(len) = reader.seek(SeekFrom::End(0)) {
            if len > 0 && reader.seek(SeekFrom::End(-1)).is_ok() {
                let mut tail = [0u8; 1];
                if reader.read_exact(&mut tail).is_ok() && tail[0] != b'\n' {
                    needs_leading_newline = true;
                }
            }
        }
    }
    let line = serde_json::json!({
        "sessionId": session_id,
        "deleted": true,
    });
    if let Ok(mut file) = home.open_with(
        index,
        cap_std::fs::OpenOptions::new().write(true).append(true),
    ) {
        let prefix = if needs_leading_newline { "\n" } else { "" };
        if file
            .write_all(format!("{prefix}{line}\n").as_bytes())
            .is_ok()
        {
            let _ = file.sync_all();
        }
    }
}

pub(super) fn legacy_title(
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
