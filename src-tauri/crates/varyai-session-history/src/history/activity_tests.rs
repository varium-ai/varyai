use super::*;
use serde_json::json;

#[test]
fn activity_uses_only_valid_conversation_timestamps_for_every_agent() {
    for agent in Agent::ALL {
        let mut parsed = native::Parsed::empty(true, None);
        parsed.turns = vec![
            Turn::text("user", "Synthetic question", "2026-12-15T12:00:00+08:00"),
            Turn::text("assistant", "Synthetic reply", "2026-12-15T04:01:00Z"),
            Turn::text("assistant", "", "2026-12-15T04:10:00Z"),
            Turn::text("system", "Metadata", "2026-12-15T05:00:00Z"),
            Turn::text("user", "Malformed date", "invalid"),
            Turn::text("assistant", "Negative epoch", "1960-01-01T00:00:00Z"),
        ];
        parsed.note(
            "call",
            "fixture-call",
            "fixture-tool",
            &json!({}),
            "2026-12-15T06:00:00Z",
            None,
        );
        assert_eq!(activity::latest(&parsed), Some(1_797_307_260), "{agent:?}");
    }
}

#[test]
fn activity_claude_list_ignores_file_touch_and_metadata_then_refreshes_message_time() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder = root.join("projects/fixture");
    std::fs::create_dir_all(&folder).unwrap();
    let id = Uuid::new_v4().to_string();
    let path = folder.join(format!("{id}.jsonl"));
    let question = json!({"type":"user","uuid":"question","sessionId":id,"timestamp":"2026-12-15T12:00:00+08:00","message":{"role":"user","content":"Synthetic question"}});
    let metadata = json!({"type":"custom-title","sessionId":id,"timestamp":"2026-12-15T15:00:00+08:00","customTitle":"Synthetic title"});
    std::fs::write(&path, format!("{question}\n{metadata}\n")).unwrap();
    let rows = || {
        list_page(
            Agent::Claude,
            0,
            &[(root, store(root).unwrap())],
            &trash::Index::new(),
            None,
        )
        .unwrap()
        .rows
    };
    assert_eq!(rows()[0].updated, 1_797_307_200);
    let answer = json!({"type":"assistant","uuid":"answer","parentUuid":"question","sessionId":id,"timestamp":"2026-12-15T04:02:00Z","message":{"role":"assistant","content":"Synthetic answer"}});
    std::fs::write(&path, format!("{question}\n{answer}\n{metadata}\n")).unwrap();
    assert_eq!(rows()[0].updated, 1_797_307_320);
}

#[test]
fn activity_message_order_is_applied_before_list_pagination() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder = root.join("projects/fixture");
    std::fs::create_dir_all(&folder).unwrap();
    let newest = Uuid::new_v4().to_string();
    for index in 0..=PAGE {
        let id = if index == 0 {
            newest.clone()
        } else {
            Uuid::new_v4().to_string()
        };
        let stamp = if index == 0 {
            "2026-12-15T04:02:00Z"
        } else {
            "2026-12-15T04:00:00Z"
        };
        let message = json!({"type":"user","uuid":"question","sessionId":id,"timestamp":stamp,"message":{"role":"user","content":"Synthetic question"}});
        let path = folder.join(format!("{id}.jsonl"));
        std::fs::write(&path, format!("{message}\n")).unwrap();
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(
            std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_000 + index as u64),
        )
        .unwrap();
    }
    let page = list_page(
        Agent::Claude,
        0,
        &[(root, store(root).unwrap())],
        &trash::Index::new(),
        None,
    )
    .unwrap();
    assert_eq!(page.rows.len(), PAGE);
    assert_eq!(page.next, Some(PAGE));
    assert_eq!(page.rows[0].native_id, newest);
}

#[test]
fn activity_codex_pages_use_only_the_selected_active_prefix() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder = root.join("sessions");
    std::fs::create_dir_all(&folder).unwrap();
    let id = Uuid::new_v4().to_string();
    let page = Uuid::new_v4().to_string();
    let metadata = json!({"type":"session_meta","payload":{"id":id,"session_id":id,"history_mode":"paginated","cwd":"/fixture"}});
    let message = |text: &str, timestamp: &str| json!({"type":"response_item","timestamp":timestamp,"payload":{"type":"message","role":"user","content":[{"type":"input_text","text":text}]}});
    let prefix = format!(
        "{metadata}\n{}\n",
        message("Synthetic retained question", "2026-12-15T04:00:00Z")
    );
    std::fs::write(
        folder.join(format!("rollout-2026-{id}.jsonl")),
        format!(
            "{prefix}{}\n",
            message("Abandoned question", "2026-12-15T08:00:00Z")
        ),
    )
    .unwrap();
    let mut leaf = metadata;
    leaf["payload"]["history_base"] =
        json!({"thread_id":id,"end_ordinal_exclusive":2,"end_byte_offset":prefix.len()});
    std::fs::write(
        folder.join(format!("rollout-2026-{id}_{page}.jsonl")),
        format!(
            "{leaf}\n{}\n",
            message("Synthetic active question", "2026-12-15T04:01:00Z")
        ),
    )
    .unwrap();
    let page = list_page(
        Agent::Codex,
        0,
        &[(root, store(root).unwrap())],
        &trash::Index::new(),
        None,
    )
    .unwrap();
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].updated, 1_797_307_260);
}

#[test]
fn activity_gemini_uses_message_time_instead_of_json_or_file_update() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder = root.join("tmp/project/chats");
    std::fs::create_dir_all(&folder).unwrap();
    let document = json!({"sessionId":"one","lastUpdated":"2026-12-15T10:00:00Z","messages":[
        {"type":"user","timestamp":"2026-12-15T12:00:00+08:00","content":[{"text":"Synthetic question"}]},
        {"type":"gemini","timestamp":"2026-12-15T04:01:00Z","content":[{"text":"Synthetic reply"}]}
    ]});
    std::fs::write(folder.join("session-a.json"), document.to_string()).unwrap();
    let page = list_page(
        Agent::Gemini,
        0,
        &[(root, store(root).unwrap())],
        &trash::Index::new(),
        None,
    )
    .unwrap();
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].updated, 1_797_307_260);
}

#[test]
fn activity_unknown_and_oversized_sources_preserve_fallback_and_source_revision() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder = root.join("projects/fixture");
    std::fs::create_dir_all(&folder).unwrap();
    let id = Uuid::new_v4().to_string();
    let path = folder.join(format!("{id}.jsonl"));
    let message = json!({"type":"user","uuid":"question","sessionId":id,"timestamp":"invalid","message":{"role":"user","content":"Synthetic question"}});
    let text = format!("{message}\n");
    std::fs::write(&path, &text).unwrap();
    let home = store(root).unwrap();
    let mut files = walk(&home, Agent::Claude, root)
        .unwrap()
        .0
        .into_iter()
        .map(|file| (0, file))
        .collect::<Vec<_>>();
    let modified = files[0].1.modified;
    let revision = load_snapshot(Agent::Claude, root, &home, &files[0].1, None)
        .unwrap()
        .1;
    assert!(activity::refresh(
        Agent::Claude,
        &[(root, home.try_clone().unwrap())],
        &mut files
    )
    .is_empty());
    assert_eq!(files[0].1.modified, modified);
    assert_eq!(
        load_snapshot(Agent::Claude, root, &home, &files[0].1, None)
            .unwrap()
            .1,
        revision
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(4 * 1024 * 1024 + 1)
        .unwrap();
    assert!(activity::refresh(Agent::Claude, &[(root, home)], &mut files).is_empty());
}
