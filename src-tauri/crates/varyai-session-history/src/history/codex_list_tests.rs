use super::*;
use serde_json::json;
use std::fs;

#[test]
fn codex_list_skips_native_subagents_without_format_warning() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder = root.join("sessions");
    fs::create_dir(&folder).unwrap();
    let parent = Uuid::new_v4().to_string();
    let child = Uuid::new_v4().to_string();
    let write = |id: &str, source: serde_json::Value, tail: &str| {
        let meta =
            json!({"type":"session_meta","payload":{"id":id,"source":source,"cwd":"/fixture"}});
        let prompt = json!({"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Synthetic prompt"}]}});
        fs::write(
            folder.join(format!("rollout-2026-{id}.jsonl")),
            format!("{meta}\n{prompt}\n{tail}"),
        )
        .unwrap();
    };
    write(&parent, json!("cli"), "");
    write(
        &child,
        json!({"subagent":{"thread_spawn":{"parent_thread_id":parent,"depth":1,"agent_role":"explorer"}}}),
        "",
    );
    let page = || {
        list_page(
            Agent::Codex,
            0,
            &[(root, store(root).unwrap())],
            &trash::Index::new(),
            None,
        )
        .unwrap()
    };
    let normal = page();
    assert_eq!(normal.rows.len(), 1);
    assert_eq!(normal.rows[0].native_id, parent);
    assert!(
        !normal.partial,
        "a valid native subagent is not a format failure"
    );

    // A malformed child still needs an alert; exclusion must not hide corruption.
    write(&child, json!({"subagent":"review"}), "{broken}\n");
    assert!(page().partial);
    write(&child, json!({"subagent":"review"}), "");
    assert!(!page().partial);
    fs::write(
        folder.join(format!("rollout-2026-{}.jsonl", Uuid::new_v4())),
        "{broken}\n",
    )
    .unwrap();
    assert!(
        page().partial,
        "corrupt main history must retain its warning"
    );
}

#[test]
fn codex_worker_filter_preserves_identity_and_read_failures() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder = root.join("sessions");
    fs::create_dir(&folder).unwrap();
    let id = Uuid::new_v4().to_string();
    let path = folder.join(format!("rollout-2026-{id}.jsonl"));
    let meta = json!({"type":"session_meta","payload":{"id":id,"source":{"subagent":"review"}}});
    fs::write(&path, format!("\n{meta}\n")).unwrap();
    let home = store(root).unwrap();
    let file = &FileEntry {
        id: id.clone(),
        path: path.strip_prefix(root).unwrap().to_path_buf(),
        key: "fixture".into(),
        modified: 0,
        archived: false,
        codex_pages: Vec::new(),
        model: None,
        summary: None,
    };
    let before = fs::read(&path).unwrap();
    assert!(codex_list::is_valid_subagent(&home, file).unwrap());
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(
        native::decode(Agent::Codex, &id, &before, true).is_err(),
        "workers remain unavailable for direct continuation"
    );
    let mut foreign = meta.clone();
    foreign["payload"]["id"] = json!(Uuid::new_v4().to_string());
    fs::write(&path, format!("{foreign}\n")).unwrap();
    assert!(!codex_list::is_valid_subagent(&home, file).unwrap());
    fs::write(&path, format!("{meta}\n{meta}\n")).unwrap();
    assert!(codex_list::is_valid_subagent(&home, file).is_err());
    fs::write(&path, format!("{meta}\n{{\"type\":\"future_record\"}}\n")).unwrap();
    assert!(!codex_list::is_valid_subagent(&home, file).unwrap());
    fs::remove_file(&path).unwrap();
    assert!(codex_list::is_valid_subagent(&home, file).is_err());
}

#[test]
fn codex_worker_filter_handles_archived_compressed_files_and_broken_pages() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder = root.join("archived_sessions");
    fs::create_dir(&folder).unwrap();
    let id = Uuid::new_v4().to_string();
    let path = folder.join(format!("rollout-2026-{id}.jsonl"));
    let meta = json!({"type":"session_meta","payload":{"id":id,"source":{"subagent":"review"}}});
    fs::write(&path, format!("{meta}\n")).unwrap();
    compression::pack_fixture(&path);
    let home = store(root).unwrap();
    let (files, partial) = walk(&home, Agent::Codex, root).unwrap();
    assert!(files.is_empty());
    assert!(!partial);
    let page = Uuid::new_v4().to_string();
    let orphan = folder.join(format!("rollout-2026-{id}_{page}.jsonl"));
    let foreign = json!({"type":"session_meta","payload":{"id":id,"history_mode":"paginated","history_base":{"thread_id":id,"end_ordinal_exclusive":1,"end_byte_offset":1}}});
    fs::write(&orphan, format!("{foreign}\n")).unwrap();
    let (_, partial) = walk(&home, Agent::Codex, root).unwrap();
    assert!(
        partial,
        "an orphaned continuation must still report incomplete history"
    );
}

#[test]
fn codex_modern_reasoning_web_search_and_inter_agent_records_stay_complete() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder = root.join("sessions");
    fs::create_dir(&folder).unwrap();
    let parent = Uuid::new_v4().to_string();
    let child = Uuid::new_v4().to_string();

    let inter_agent_meta = json!({
        "timestamp": "2026-12-16T04:00:01Z",
        "type": "inter_agent_communication_metadata",
        "payload": {"trigger_turn": true}
    });
    let agent_message = json!({
        "timestamp": "2026-12-16T04:00:02Z",
        "type": "response_item",
        "payload": {
            "type": "agent_message",
            "id": "am_1",
            "author": "/root",
            "recipient": "/root/explorer",
            "content": [
                {"type": "input_text", "text": "SYNTHETIC_INTERNAL_AGENT_COORDINATION"},
                {"type": "encrypted_content", "text": "SYNTHETIC_ENCRYPTED_PAYLOAD"}
            ]
        }
    });
    let magpie_reasoning = json!({
        "timestamp": "2026-12-16T04:00:03Z",
        "type": "response_item",
        "payload": {
            "type": "magpie_reasoning",
            "summary": [{"type": "summary_text", "text": "SYNTHETIC_REASONING_SUMMARY"}],
            "content": null
        }
    });
    let web_search = json!({
        "timestamp": "2026-12-16T04:00:04Z",
        "type": "response_item",
        "payload": {
            "type": "web_search_call",
            "id": "ws_1",
            "status": "completed"
        }
    });

    let parent_records = [
        json!({"timestamp":"2026-12-16T04:00:00Z","type":"session_meta","payload":{"id":parent,"source":"cli","cwd":"/fixture"}}),
        json!({"timestamp":"2026-12-16T04:00:00Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Synthetic user prompt"}]}}),
        inter_agent_meta.clone(),
        agent_message.clone(),
        magpie_reasoning.clone(),
        web_search.clone(),
        json!({"timestamp":"2026-12-16T04:00:05Z","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Synthetic final answer"}]}}),
    ];
    let parent_path = folder.join(format!("rollout-2026-{parent}.jsonl"));
    fs::write(
        &parent_path,
        parent_records
            .iter()
            .map(|r| format!("{r}\n"))
            .collect::<String>(),
    )
    .unwrap();

    let child_records = [
        json!({"timestamp":"2026-12-16T04:00:01Z","type":"session_meta","payload":{"id":child,"source":{"subagent":{"thread_spawn":{"parent_thread_id":parent,"depth":1,"agent_role":"explorer"}}},"cwd":"/fixture"}}),
        inter_agent_meta,
        agent_message,
        magpie_reasoning,
        web_search,
    ];
    let child_path = folder.join(format!("rollout-2026-{child}.jsonl"));
    fs::write(
        &child_path,
        child_records
            .iter()
            .map(|r| format!("{r}\n"))
            .collect::<String>(),
    )
    .unwrap();

    let home = store(root).unwrap();
    let page = list_page(
        Agent::Codex,
        0,
        &[(root, home.try_clone().unwrap())],
        &trash::Index::new(),
        None,
    )
    .unwrap();
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].native_id, parent);
    assert!(
        !page.partial,
        "subagent with modern Codex records must be filtered without warning"
    );
    assert_eq!(page.rows[0].updated, 1_797_393_605);

    let file = locate(&home, root, &page.rows[0].reference).unwrap();
    let (parsed, _) = load_snapshot(Agent::Codex, root, &home, &file, None).unwrap();
    assert!(
        parsed.complete,
        "main Codex session with modern records must remain complete"
    );
    let combined: String = parsed.turns.iter().map(|t| t.text.as_str()).collect();
    assert!(combined.contains("Synthetic user prompt"));
    assert!(combined.contains("Synthetic final answer"));
    assert!(!combined.contains("SYNTHETIC_INTERNAL_AGENT_COORDINATION"));
    assert!(!combined.contains("SYNTHETIC_ENCRYPTED_PAYLOAD"));
    assert!(!combined.contains("SYNTHETIC_REASONING_SUMMARY"));

    let (full_export, _) = load_snapshot(Agent::Codex, root, &home, &file, Some(true)).unwrap();
    assert!(full_export.complete);
    assert!(full_export.turns.iter().any(|t| t.role == "thinking"));
    assert!(full_export
        .turns
        .iter()
        .any(|t| t.role == "tool" && t.text.contains("web_search")));

    // Malformed shapes of each newly recognized type must still mark incomplete.
    for (label, malformed) in [
        (
            "agent_message_missing_recipient",
            json!({"type":"response_item","payload":{"type":"agent_message","author":"/root","content":[]}}),
        ),
        (
            "web_search_call_empty",
            json!({"type":"response_item","payload":{"type":"web_search_call"}}),
        ),
        (
            "inter_agent_meta_non_object",
            json!({"type":"inter_agent_communication_metadata","payload":"bad"}),
        ),
    ] {
        let bad_id = Uuid::new_v4().to_string();
        let raw = format!(
            "{}\n{}\n",
            json!({"type":"session_meta","payload":{"id":bad_id,"cwd":"/fixture"}}),
            malformed
        );
        let decoded = native::decode(Agent::Codex, &bad_id, raw.as_bytes(), true).unwrap();
        assert!(
            !decoded.complete,
            "malformed case {label} must not be treated as complete"
        );
    }
}
