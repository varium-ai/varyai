//! Exclude valid native Codex workers without converting them into list errors.
use super::*;

pub(super) fn filter(home: &Dir, files: &mut Vec<FileEntry>, partial: &mut bool) {
    files.retain(|file| match is_valid_subagent(home, file) {
        Ok(hidden) => !hidden,
        Err(_) => {
            *partial = true;
            true
        }
    });
}

pub(super) fn is_valid_subagent(home: &Dir, file: &FileEntry) -> Result<bool> {
    let mut reader = journal::Journal::open(home.open(&file.path).map_err(|_| STALE)?, &file.path)?;
    let Some(first) = reader.next() else {
        return Ok(false);
    };
    let Some(mut first) = first? else {
        return Ok(false);
    };
    if first["type"] != "session_meta"
        || first["payload"]["id"] != file.id
        || first["payload"]["source"].get("subagent").is_none()
    {
        return Ok(false);
    }
    // The normal decoder deliberately rejects worker sessions for continuation.
    // Validate their remaining identity and body with the same reader before hiding
    // them, so a worker marker cannot suppress a real corrupt-file warning.
    if let Some(source) = first["payload"]["source"].as_object_mut() {
        source.remove("subagent");
    }
    let records = std::iter::once(Ok(Some(first))).chain(reader.by_ref());
    let parsed = native::decode_records(Agent::Codex, &file.id, records, true, None)?;
    let (_, _, whole, _) = reader.finish()?;
    Ok(parsed.complete && whole)
}
