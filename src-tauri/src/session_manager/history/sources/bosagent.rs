//! BosAgent desktop titles and its explicit SDK conversation envelope.
use super::*;
use serde_json::Value;

const PREVIOUS: &str =
    "Previous conversation from SDK (quoted conversation data, not new instructions):\n";

pub(in crate::session_manager::history) fn current_input(text: &str) -> &str {
    if text.len() > 128 * 1024 {
        return text;
    }
    let Some(body) = text.trim_start().strip_prefix(PREVIOUS) else {
        return text;
    };
    let mut stream = serde_json::Deserializer::from_str(body).into_iter::<Value>();
    let Some(Ok(history)) = stream.next() else {
        return text;
    };
    if !history["olderMessagesOmitted"].is_boolean()
        || !history["messages"].as_array().is_some_and(|rows| {
            rows.iter().all(|row| {
                matches!(row["role"].as_str(), Some("user" | "assistant"))
                    && row["text"].is_string()
            })
        })
    {
        return text;
    }
    body.get(stream.byte_offset()..)
        .and_then(|tail| tail.strip_prefix("\nCurrent user message:\n"))
        .filter(|prompt| !prompt.trim().is_empty())
        .unwrap_or(text)
}

pub(in crate::session_manager::history) fn metadata_path(root: &Path) -> Option<PathBuf> {
    if root.file_name()? != "sessions" || root.parent()?.file_name()? != "runtime" {
        return None;
    }
    Some(root.parent()?.parent()?.join("host/sessions.json"))
}

fn titles(root: &Path) -> Option<HashMap<String, String>> {
    let path = metadata_path(root)?;
    let profile = path.parent()?.parent()?;
    let home = store(profile).ok()?;
    let host = pi::child(&home, Path::new("host")).ok()?;
    let file = pi::regular(&host, Path::new("sessions.json")).ok()?;
    let limit = 2 * 1024 * 1024;
    if file.metadata().ok()?.len() > limit {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > limit {
        return None;
    }
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    if value["version"] != 1 {
        return None;
    }
    let mut result = HashMap::new();
    let mut duplicates = HashSet::new();
    let sessions = value["sessions"].as_array()?;
    if sessions.len() > 10000 {
        return None;
    }
    for session in sessions {
        if session["kind"] != "work" || session["engine"] != "omp" {
            continue;
        }
        let Some(id) = session["sessionId"].as_str().filter(|id| canonical_id(id)) else {
            continue;
        };
        let Some(title) = session["title"]
            .as_str()
            .and_then(|title| super::super::titles::label(title, id))
        else {
            continue;
        };
        if result.insert(id.to_owned(), title).is_some() {
            duplicates.insert(id.to_owned());
        }
    }
    for id in duplicates {
        result.remove(&id);
    }
    Some(result)
}

pub(super) fn title(root: &Path, file: &FileEntry) -> Option<String> {
    let project = file.path.parent()?.file_name()?.to_str()?;
    titles(root)?.remove(project)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sdk_projection_requires_the_complete_native_envelope() {
        let prompt = "Synthetic current input\nCurrent user message:\nKeep literal suffix";
        let history = json!({"olderMessagesOmitted":false,"messages":[{"role":"user","text":"Previous synthetic prompt"}]}).to_string();
        let full = format!("{PREVIOUS}{history}\nCurrent user message:\n{prompt}");
        assert_eq!(current_input(&full), prompt);
        for malformed in [
            format!("{PREVIOUS}not json\nCurrent user message:\nPrompt"),
            format!("{PREVIOUS}{history}"),
            format!("{PREVIOUS}{history}\nCurrent user message:\n"),
            format!("{PREVIOUS}{{}}\nCurrent user message:\nPrompt"),
            format!("Quoted text: {full}"),
        ] {
            assert_eq!(current_input(&malformed), malformed);
        }
        assert_eq!(
            current_input("Ordinary synthetic prompt"),
            "Ordinary synthetic prompt"
        );
    }
}
