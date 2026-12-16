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
