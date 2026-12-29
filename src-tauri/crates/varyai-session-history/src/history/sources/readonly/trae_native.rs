use super::*;
use varyai_backend::services::trae_bridge::shared::{Client, Edition};

const NATIVE_SOURCE: &str = "trae-native-history";

#[derive(Deserialize)]
struct Session {
    id: String,
    title: String,
    model: String,
    time: u64,
    #[serde(default, rename = "creationTimeOnly")]
    creation_time_only: bool,
}

#[derive(Deserialize)]
struct Inventory {
    sessions: Vec<Session>,
    partial: bool,
}

#[derive(Deserialize)]
struct Message {
    role: String,
    text: String,
    #[serde(default, rename = "imageUrls")]
    images: Vec<String>,
    #[serde(default, rename = "pasteFiles")]
    paste_files: Vec<String>,
    #[serde(default)]
    commands: Vec<Command>,
    time: i64,
}

#[derive(Deserialize)]
struct Command {
    command: String,
    output: Option<String>,
    status: Option<String>,
}

#[derive(Deserialize)]
struct Transcript {
    messages: Vec<Message>,
    complete: bool,
}

fn read(agent: Agent, session: Option<&str>) -> Option<Value> {
    if cfg!(any(test, feature = "test-support")) {
        #[cfg(any(test, feature = "test-support"))]
        return fixtures::read(agent, session);
    }
    // Runtime callers already hold a history grant.
    Client(Edition::parse(agent.gateway_id())?)
        .history(session)
        .ok()
}

#[cfg(any(test, feature = "test-support"))]
pub(in crate::history) mod fixtures {
    use super::*;
    use std::cell::RefCell;

    type Payloads = HashMap<(Agent, Option<String>), Value>;
    thread_local! {
        static PAYLOADS: RefCell<Payloads> = RefCell::default();
    }

    pub(super) fn read(agent: Agent, session: Option<&str>) -> Option<Value> {
        PAYLOADS.with_borrow(|values| values.get(&(agent, session.map(str::to_owned))).cloned())
    }

    pub(in crate::history) fn with(
        agent: Agent,
        inventory: Value,
        transcripts: Vec<(String, Value)>,
        run: impl FnOnce(),
    ) {
        struct Reset(Payloads);
        impl Drop for Reset {
            fn drop(&mut self) {
                PAYLOADS.with_borrow_mut(|values| *values = std::mem::take(&mut self.0));
            }
        }
        let mut values = Payloads::from([((agent, None), inventory)]);
        values.extend(
            transcripts
                .into_iter()
                .map(|(id, value)| ((agent, Some(id)), value)),
        );
        let _reset = Reset(PAYLOADS.replace(values));
        run();
    }
}

pub(super) fn valid_session(id: &str) -> bool {
    id.len() == 24 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(super) fn recorded_model(wire: &str) -> Option<String> {
    let wire = wire.trim().strip_suffix(" · VaryAI").unwrap_or(wire.trim());
    let model = match wire.split_once("//") {
        Some((
            "custom_openai_compatible"
            | "custom_responses_compatible"
            | "custom_anthropic_compatible",
            name,
        )) => name,
        _ => wire,
    };
    usage::recorded_model(model)
}

pub(in crate::history) fn fill_missing_models(agent: Agent, files: &mut [(usize, FileEntry)]) {
    let Some(edition) = Edition::parse(agent.gateway_id()) else {
        return;
    };
    if cfg!(test) {
        return;
    }
    let ids: Vec<_> = files
        .iter()
        .filter(|(_, file)| file.model.is_none() && valid_session(&file.id))
        .map(|(_, file)| file.id.as_str())
        .collect();
    if ids.is_empty() {
        return;
    }
    let Ok(models) = Client(edition).history_models(&ids) else {
        return;
    };
    for (_, file) in files.iter_mut().filter(|(_, file)| file.model.is_none()) {
        file.model = models
            .get(&file.id)
            .and_then(Value::as_str)
            .and_then(recorded_model);
    }
}

pub(super) fn append(agent: Agent, root: &Path, rows: &mut Vec<FileEntry>) -> bool {
    let Some(snapshot) = read(agent, None) else {
        return false;
    };
    merge(agent, root, rows, snapshot)
}

fn merge(agent: Agent, root: &Path, rows: &mut Vec<FileEntry>, snapshot: Value) -> bool {
    let Ok(snapshot) = serde_json::from_value::<Inventory>(snapshot) else {
        return true;
    };
    let now = chrono::Utc::now().timestamp().max(0) as u64;
    for session in snapshot
        .sessions
        .into_iter()
        .take(600)
        .filter(|s| valid_session(&s.id))
    {
        let time = session.time / 1000;
        let title = label(Some(&session.title));
        let model = recorded_model(&session.model);
        if let Some(row) = rows.iter_mut().find(|r| r.id == session.id) {
            if time > 0 && time <= now + 60 && (!session.creation_time_only || time > row.modified)
            {
                row.modified = time;
            }
            if title.is_some() {
                row.summary = Some((title, None));
            }
            if model.is_some() {
                row.model = model;
            }
        } else {
            let time = if time <= now + 60 { time } else { 0 };
            let mut row = entry(agent, root, session.id, NATIVE_SOURCE.into(), time);
            row.summary = Some((title, None));
            row.model = model;
            rows.push(row);
        }
    }
    snapshot.partial
}

pub(super) fn load(agent: Agent, home: &Dir, file: &FileEntry) -> Result<(native::Parsed, String)> {
    if valid_session(&file.id) {
        if let Some(snapshot) = read(agent, Some(&file.id)) {
            if let Ok(result) = project(file, snapshot) {
                if result.0.complete
                    || !result.0.turns.is_empty()
                    || file.path == Path::new(NATIVE_SOURCE)
                {
                    return Ok(result);
                }
            }
        }
    }
    if file.path == Path::new(NATIVE_SOURCE) {
        return Err("sessionHistory.bodyNativeDisconnected");
    }
    let (mut parsed, revision) = indexes::load_log(home, file)?;
    parsed.body_unavailable = Some("sessionHistory.bodyNativeDisconnected");
    Ok((parsed, revision))
}

fn project(file: &FileEntry, snapshot: Value) -> Result<(native::Parsed, String)> {
    let snapshot: Transcript = serde_json::from_value(snapshot).map_err(|_| UNSUPPORTED)?;
    let mut parsed = native::Parsed::empty(snapshot.complete, None);
    parsed.title = file.summary.as_ref().and_then(|(title, _)| title.clone());
    let mut hash = Sha256::new();
    hash.update(file.id.as_bytes());
    let mut activity = super::steps::Steps::default();
    for message in snapshot.messages.into_iter().take(120) {
        if !matches!(message.role.as_str(), "user" | "assistant")
            || (message.text.trim().is_empty()
                && message.images.is_empty()
                && (message.role != "user" || message.paste_files.is_empty())
                && (message.role != "assistant" || message.commands.is_empty()))
        {
            continue;
        }
        let at = chrono::DateTime::from_timestamp_millis(message.time)
            .filter(|_| message.time > 0)
            .map(|time| time.to_rfc3339())
            .unwrap_or_default();
        for part in [&message.role, &message.text, &at] {
            hash.update((part.len() as u64).to_le_bytes());
            hash.update(part.as_bytes());
        }
        let mut turn = Turn::text(&message.role, &message.text, &at);
        if message.role == "user" {
            for file in message.paste_files.into_iter().take(32) {
                hash.update((file.len() as u64).to_le_bytes());
                hash.update(file.as_bytes());
                turn.attachments.push(images::Attachment::TraePaste(file));
            }
        }
        for url in message.images {
            hash.update((url.len() as u64).to_le_bytes());
            hash.update(url.as_bytes());
            turn.images.push(url);
        }
        if turn.role == "assistant" {
            use crate::history::command_preview;
            for command in message.commands.into_iter().take(100) {
                activity.tool_status_with_preview(
                    "command_execution",
                    command.status.as_deref().unwrap_or_default(),
                    &Value::Null,
                    command_preview::command(&command.command),
                    command.output.as_deref().and_then(command_preview::output),
                );
            }
            activity.attach(Some(&mut turn));
            hash.update(serde_json::to_vec(&turn.steps).map_err(|_| FAILED)?);
        }
        parsed.turns.push(turn);
    }
    Ok((parsed, format!("{:x}", hash.finalize())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    #[serial_test::serial]
    fn both_bridge_editions_redact_commands_and_keep_outcomes() {
        varyai_backend::proxy::security::runtime::set_security_runtime_for_test(Default::default());
        let dir = tempfile::tempdir().unwrap();
        for agent in [Agent::Trae, Agent::TraeIntl] {
            let file = entry(
                agent,
                dir.path(),
                "683cf837cfaa001122334455".into(),
                NATIVE_SOURCE.into(),
                0,
            );
            let (detail, _) = project(&file, json!({"complete":true,"messages":[
                {"role":"user","text":"Question","time":0,"commands":[{"command":"omit-user"}]},
                {"role":"assistant","text":"Answer","time":0,"commands":[
                    {"command":"printf fixture","output":"fixture output","status":"completed"},
                    {"command":"TOKEN={{SECRET_zsuupgan}}","output":"fixture error","status":"failed"}
                ]}
            ]})).unwrap();
            let view =
                serde_json::to_value(images::messages(detail.turns.into_iter(), &[])).unwrap();
            assert!(view[0].get("steps").is_none());
            let steps = &view[1]["steps"];
            assert_eq!(steps[0]["command"], "printf fixture");
            assert_eq!(steps[1]["output"], "fixture output");
            assert_eq!(steps[2]["command"], "TOKEN=<redacted>");
            assert_eq!(steps[3]["failed"], true);
            assert!(!view.to_string().contains("omit-user"));
        }
    }

    #[test]
    fn native_model_labels_and_unmapped_ids_survive_without_treating_urls_as_models() {
        assert_eq!(
            recorded_model("Fixture · Supplier · VaryAI").as_deref(),
            Some("Fixture · Supplier")
        );
        assert_eq!(
            recorded_model("custom_responses_compatible//old-model-id").as_deref(),
            Some("old-model-id")
        );
        assert_eq!(recorded_model("https://example.invalid/private"), None);
        assert_eq!(recorded_model("custom_openai_compatible//"), None);
    }

    #[test]
    fn local_ide_sessions_merge_by_identity_and_keep_real_activity_in_both_editions() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let known = "683cf837cfaa001122334455";
        let unseen = "683cf837cfaa001122334456";
        for agent in [Agent::Trae, Agent::TraeIntl] {
            let old = entry(
                agent,
                root,
                known.to_owned(),
                "renderer.log".into(),
                1_760_000_400,
            );
            let old_key = old.key.clone();
            let mut rows = vec![old];
            assert!(!merge(
                agent,
                root,
                &mut rows,
                json!({
                    "partial":false,
                    "sessions":[{"id":known,"title":"Saved","model":"demo","time":1760000000000_u64},
                                {"id":unseen,"title":"IDE only","model":"","time":1760000100000_u64}]
                })
            ));
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].key, old_key);
            assert!(rows[1].modified > rows[0].modified);
            assert_eq!(rows[1].path, Path::new(NATIVE_SOURCE));
            assert!(!merge(
                agent,
                root,
                &mut rows,
                json!({"partial":false,"sessions":[
                {"id":known,"title":"Saved","model":"demo","time":1750000000000_u64,"creationTimeOnly":true}]})
            ));
            assert_eq!(rows[0].modified, 1_760_000_000);

            let (detail, _) = project(
                &rows[1],
                json!({
                    "complete":true,
                    "messages":[{"role":"user","text":"Question","time":0},
                                {"role":"assistant","text":"Answer","time":0},
                                {"role":"tool","text":"Ignored","time":0}]
                }),
            )
            .unwrap();
            assert!(detail.complete);
            let (media,_) = project(&rows[1],json!({"complete":true,"messages":[{"role":"assistant","text":"","time":0,"imageUrls":["data:image/png;base64,iVBORw0KGgo="]}]})).unwrap();
            assert_eq!(
                media.turns[0].images,
                ["data:image/png;base64,iVBORw0KGgo="]
            );
            assert_eq!(
                detail
                    .turns
                    .iter()
                    .map(|turn| turn.text.as_str())
                    .collect::<Vec<_>>(),
                ["Question", "Answer"]
            );
        }
    }

    #[test]
    fn unavailable_history_reports_the_native_connection_reason_in_both_editions() {
        let tmp = tempfile::tempdir().unwrap();
        let home = store(tmp.path()).unwrap();
        for agent in [Agent::Trae, Agent::TraeIntl] {
            let file = entry(
                agent,
                tmp.path(),
                "0123456789abcdef01234567".into(),
                NATIVE_SOURCE.into(),
                0,
            );
            assert!(matches!(
                load(agent, &home, &file),
                Err("sessionHistory.bodyNativeDisconnected")
            ));
        }
    }
}
