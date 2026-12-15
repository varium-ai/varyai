use super::*;
use serde_json::json;

#[test]
fn codex_rollout_pages_follow_bounded_prefixes_and_search_the_reply() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder = root.join("sessions");
    std::fs::create_dir(&folder).unwrap();
    let id = Uuid::new_v4().to_string();
    let page = Uuid::new_v4().to_string();
    let mut head = json!({"type":"session_meta","payload":{"id":id,"session_id":id,"history_mode":"paginated","cwd":"/fixture"}});
    let question = json!({"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Question"}]}});
    let answer = json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Recovered reply"}]}});
    let prefix = format!("{head}\n{question}\n");
    std::fs::write(
        folder.join(format!("rollout-2026-{id}.jsonl")),
        format!("{prefix}{question}\n"),
    )
    .unwrap();
    head["payload"]["history_base"] =
        json!({"thread_id":id,"end_ordinal_exclusive":2,"end_byte_offset":prefix.len()});
    let last = folder.join(format!("rollout-2026-{id}_{page}.jsonl"));
    std::fs::write(&last, format!("{head}\n{answer}\n")).unwrap();
    let home = store(root).unwrap();
    let (entries, partial) = walk(&home, Agent::Codex, root).unwrap();
    assert_eq!(entries.len(), 1);
    assert!(!partial);
    let file = &entries[0];
    assert_eq!(file.id, id);
    let read_chain = || load_snapshot(Agent::Codex, root, &home, file, None).unwrap();
    let (parsed, revision) = read_chain();
    assert_eq!(parsed.turns.len(), 2);
    assert_eq!(parsed.turns[1].text, "Recovered reply");
    assert!(!parsed.complete);
    let search = HistorySearch {
        text: "recovered reply".into(),
        project: None,
    };
    let results = list_page(
        Agent::Codex,
        0,
        &[(root, home.try_clone().unwrap())],
        &trash::Index::new(),
        Some(&search),
    )
    .unwrap();
    assert_eq!(results.rows.len(), 1);
    std::fs::write(&last, format!("{head}\n{answer}\n{question}\n")).unwrap();
    assert_ne!(read_chain().1, revision);
    head["payload"]["history_base"]["end_byte_offset"] = json!(prefix.len() - 1);
    std::fs::write(&last, format!("{head}\n{answer}\n")).unwrap();
    assert!(load_snapshot(Agent::Codex, root, &home, file, None).is_err());
}

#[test]
fn codex_paginated_global_ordinals_branches_and_turn_zero_replacements_load_completely() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let root = root.as_path();
    let folder = root.join("sessions/2026/12/14");
    std::fs::create_dir_all(&folder).unwrap();

    // 1. 3-page chain with global continuous ordinals + abandoned/corrupt sibling branch,
    //    disambiguated by state_5.sqlite threads.rollout_path (Windows backslash separator).
    let id = Uuid::new_v4().to_string();
    let p1 = Uuid::new_v4().to_string();
    let p2 = Uuid::new_v4().to_string();
    let dead_branch = Uuid::new_v4().to_string();

    let meta = |ord: usize, base: serde_json::Value| {
        json!({
            "ordinal": ord,
            "type": "session_meta",
            "payload": {
                "id": id,
                "session_id": id,
                "history_mode": "paginated",
                "history_base": base,
                "cwd": "/fixture"
            }
        })
    };
    let msg = |ord: usize, role: &str, text: &str| {
        let content_type = if role == "user" {
            "input_text"
        } else {
            "output_text"
        };
        json!({
            "ordinal": ord,
            "type": "response_item",
            "payload": {
                "type": "message",
                "role": role,
                "content": [{"type": content_type, "text": text}]
            }
        })
    };

    // Page 0: ordinals 0, 1, 2 (page 1 inherits 0..2, abandoning ordinal 2)
    let p0_prefix = format!(
        "{}\n{}\n",
        meta(0, json!(null)),
        msg(1, "user", "First turn")
    );
    let p0_abandoned = format!("{}\n", msg(2, "assistant", "Reverted reply"));
    std::fs::write(
        folder.join(format!("rollout-2026-12-14T10-00-00-{id}.jsonl")),
        format!("{p0_prefix}{p0_abandoned}"),
    )
    .unwrap();

    // Page 1: starts at global ordinal 2 -> ordinals 2, 3, 4 (page 2 inherits 2..4, abandoning ordinal 4)
    let p1_base =
        json!({"thread_id": id, "end_ordinal_exclusive": 2, "end_byte_offset": p0_prefix.len()});
    let p1_prefix = format!(
        "{}\n{}\n",
        meta(2, p1_base),
        msg(3, "assistant", "Kept middle reply")
    );
    let p1_abandoned = format!("{}\n", msg(4, "user", "Reverted follow-up"));
    let p1_path = folder.join(format!("rollout-2026-12-14T10-01-00-{id}_{p1}.jsonl"));
    std::fs::write(&p1_path, format!("{p1_prefix}{p1_abandoned}")).unwrap();
    compression::pack_fixture(&p1_path);

    // Page 2 (active leaf, dot-separated filename): starts at global ordinal 4 -> ordinals 4, 5, 6
    let p2_base =
        json!({"thread_id": p1, "end_ordinal_exclusive": 4, "end_byte_offset": p1_prefix.len()});
    let p2_bytes = format!(
        "{}\n{}\n{}\n",
        meta(4, p2_base),
        json!({"ordinal": 5, "type": "turn_context", "payload": {"model": "gpt-5.4"}}),
        msg(6, "user", "Final active turn"),
    );
    let p2_path = folder.join(format!("rollout-2026-12-14T10-02-00-{id}.{p2}.jsonl"));
    std::fs::write(&p2_path, &p2_bytes).unwrap();

    // Dead sibling branch sharing parent p1, containing corrupted bytes (must be ignored when rollout_path selects p2)
    std::fs::write(
        folder.join(format!(
            "rollout-2026-12-14T10-01-30-{id}_{dead_branch}.jsonl"
        )),
        b"{not valid json\n",
    )
    .unwrap();

    let state =
        rusqlite::Connection::open(root.join(crate::codex_state_db::CODEX_STATE_DB_FILENAME))
            .unwrap();
    state
        .execute_batch(
            "CREATE TABLE threads(id TEXT PRIMARY KEY, name TEXT, title TEXT, model TEXT, history_mode TEXT, model_provider TEXT, rollout_path TEXT)",
        )
        .unwrap();
    state
        .execute(
            "INSERT INTO threads VALUES(?1, NULL, NULL, NULL, 'paginated', 'openai', ?2)",
            rusqlite::params![
                id,
                format!("C:\\Users\\fixture\\.codex\\sessions\\2026\\12\\14\\rollout-2026-12-14T10-02-00-{id}.{p2}.jsonl")
            ],
        )
        .unwrap();
    let projection = rusqlite::Connection::open(root.join("thread_history_1.sqlite")).unwrap();
    projection
        .execute_batch(
            "CREATE TABLE thread_history_projection_state(thread_id TEXT PRIMARY KEY, next_rollout_ordinal INTEGER, next_rollout_byte_offset INTEGER)",
        )
        .unwrap();
    projection
        .execute(
            "INSERT INTO thread_history_projection_state VALUES(?1, 7, ?2)",
            rusqlite::params![p2, p2_bytes.len()],
        )
        .unwrap();

    // 2. Turn-0 revert replacement: child page has history_base = null and replaces root completely
    let id2 = Uuid::new_v4().to_string();
    let rep = Uuid::new_v4().to_string();
    let old_root = format!(
        "{}\n{}\n",
        json!({"ordinal":0,"type":"session_meta","payload":{"id":id2,"history_mode":"paginated","history_base":null,"cwd":"/old"}}),
        json!({"ordinal":1,"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Abandoned prompt"}]}})
    );
    std::fs::write(
        folder.join(format!("rollout-2026-12-14T11-00-00-{id2}.jsonl")),
        old_root,
    )
    .unwrap();
    let rep_bytes = format!(
        "{}\n{}\n{}\n",
        json!({"ordinal":0,"type":"session_meta","payload":{"id":id2,"history_mode":"paginated","history_base":null,"cwd":"/active"}}),
        json!({"ordinal":1,"type":"turn_context","payload":{"model":"gpt-5.3-codex"}}),
        json!({"ordinal":2,"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Replacement prompt"}]}})
    );
    let rep_path = folder.join(format!("rollout-2026-12-14T11-01-00-{id2}_{rep}.jsonl"));
    std::fs::write(&rep_path, &rep_bytes).unwrap();
    compression::pack_fixture(&rep_path);
    state
        .execute(
            "INSERT INTO threads VALUES(?1, NULL, NULL, NULL, 'paginated', 'openai', ?2)",
            rusqlite::params![
                id2,
                format!("/home/fixture/.codex/sessions/2026/12/14/rollout-2026-12-14T11-01-00-{id2}_{rep}.jsonl")
            ],
        )
        .unwrap();
    projection
        .execute(
            "INSERT INTO thread_history_projection_state VALUES(?1, 3, ?2)",
            rusqlite::params![rep, rep_bytes.len()],
        )
        .unwrap();

    // 3. Rootless standalone replacement (history_base = null, root file removed)
    //    vs broken rootless orphan (history_base != null, root file missing -> excluded with partial=true)
    let id3 = Uuid::new_v4().to_string();
    let p3 = Uuid::new_v4().to_string();
    let id3_bytes = format!(
        "{}\n{}\n",
        json!({"ordinal":0,"type":"session_meta","payload":{"id":id3,"history_mode":"paginated","history_base":null,"cwd":"/standalone"}}),
        json!({"ordinal":1,"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Standalone rootless prompt"}]}})
    );
    std::fs::write(
        folder.join(format!("rollout-2026-12-14T12-00-00-{id3}_{p3}.jsonl")),
        &id3_bytes,
    )
    .unwrap();

    let id_orphan = Uuid::new_v4().to_string();
    let p_orphan = Uuid::new_v4().to_string();
    std::fs::write(
        folder.join(format!("rollout-2026-12-14T12-01-00-{id_orphan}_{p_orphan}.jsonl")),
        format!(
            "{}\n",
            json!({"ordinal":2,"type":"session_meta","payload":{"id":id_orphan,"history_mode":"paginated","history_base":{"thread_id":id_orphan,"end_ordinal_exclusive":2,"end_byte_offset":100},"cwd":"/orphan"}})
        ),
    )
    .unwrap();

    let home = store(root).unwrap();
    let (entries, partial) = walk(&home, Agent::Codex, root).unwrap();
    assert!(partial, "broken rootless orphan must report partial");
    assert_eq!(entries.len(), 3);
    assert!(!entries.iter().any(|e| e.id == id_orphan));

    // Verify 3-page branched chain loads cleanly and is verified complete
    let f1 = entries.iter().find(|e| e.id == id).unwrap();
    let (parsed1, _) = load_snapshot(Agent::Codex, root, &home, f1, None).unwrap();
    assert!(parsed1.complete);
    assert_eq!(
        parsed1
            .turns
            .iter()
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>(),
        ["First turn", "Kept middle reply", "Final active turn"]
    );

    // Verify turn-0 replacement loads ONLY the replacement page and is verified complete
    let f2 = entries.iter().find(|e| e.id == id2).unwrap();
    let (parsed2, _) = load_snapshot(Agent::Codex, root, &home, f2, None).unwrap();
    assert!(parsed2.complete);
    assert_eq!(parsed2.cwd.as_deref(), Some("/active"));
    assert_eq!(
        parsed2
            .turns
            .iter()
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>(),
        ["Replacement prompt"]
    );

    // Verify rootless standalone replacement loads cleanly
    let f3 = entries.iter().find(|e| e.id == id3).unwrap();
    let (parsed3, _) = load_snapshot(Agent::Codex, root, &home, f3, None).unwrap();
    assert_eq!(
        parsed3
            .turns
            .iter()
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>(),
        ["Standalone rootless prompt"]
    );

    // Verify list cards show active leaf model and replacement title/project
    let page = list_page(
        Agent::Codex,
        0,
        &[(root, home.try_clone().unwrap())],
        &trash::Index::new(),
        None,
    )
    .unwrap();
    let row1 = page.rows.iter().find(|r| r.native_id == id).unwrap();
    assert_eq!(row1.title.as_deref(), Some("First turn"));
    assert_eq!(row1.model.as_deref(), Some("gpt-5.4"));
    let row2 = page.rows.iter().find(|r| r.native_id == id2).unwrap();
    assert_eq!(row2.title.as_deref(), Some("Replacement prompt"));
    assert_eq!(row2.project.as_deref(), Some("/active"));
    assert_eq!(row2.model.as_deref(), Some("gpt-5.3-codex"));
}

#[test]
fn claude_metadata_only_session_appears_after_first_message() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let folder = root.join("projects/fixture");
    std::fs::create_dir_all(&folder).unwrap();
    let id = Uuid::new_v4().to_string();
    let path = folder.join(format!("{id}.jsonl"));
    let roots = [(root.as_path(), store(&root).unwrap())];
    let list_rows = || {
        list_page(Agent::Claude, 0, &roots, &trash::Index::new(), None)
            .unwrap()
            .rows
    };
    let metadata = json!({"type":"queue-operation","sessionId":id});
    std::fs::write(&path, format!("{metadata}\n")).unwrap();
    assert!(list_rows().is_empty());
    std::fs::write(&path, format!("{metadata}\n{{")).unwrap();
    assert_eq!(list_rows().len(), 1);
    for role in ["user", "assistant"] {
        let message = json!({"type":role,"sessionId":id,"uuid":"first","message":{"role":role,"content":"Fixture"}});
        std::fs::write(&path, format!("{metadata}\n{message}\n")).unwrap();
        assert_eq!(list_rows().len(), 1);
    }
}

#[test]
fn transcript_pages_keep_one_hundred_complete_rounds_including_tool_records() {
    let mut turns = vec![Turn::text("assistant", "Synthetic greeting", "")];
    for _ in 0..101 {
        turns.push(Turn::text("user", "Synthetic question", ""));
        for _ in 0..45 {
            turns.push(Turn::text("assistant", "Synthetic tool or reply", ""));
        }
    }
    let end = transcript_page_end(&turns, 0);
    assert_eq!(end, 1 + 100 * 46);
    assert_eq!(
        turns[..end]
            .iter()
            .filter(|turn| turn.role == "user")
            .count(),
        100
    );
    assert_eq!(transcript_page_end(&turns, end), turns.len());
    assert_eq!(transcript_page_end(&turns, turns.len()), turns.len());
    assert_eq!(transcript_page_end(&[], 0), 0);
}

#[test]
fn codex_completed_assistant_events_recover_text_without_protocol_mirrors() {
    let id = Uuid::new_v4().to_string();
    for modern in [false, true] {
        for export in [None, Some(false), Some(true)] {
            let answer = if modern {
                json!({"type":"item_completed","item":{"type":"AgentMessage","id":"answer","content":[{"type":"Text","text":"Synthetic answer"}]}})
            } else {
                json!({"type":"agent_message","message":"Synthetic answer"})
            };
            let rows = [
                json!({"type":"session_meta","payload":{"id":id}}),
                json!({"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Synthetic question"}]}}),
                json!({"timestamp":"2026-12-11T01:00:00Z","type":"event_msg","payload":answer}),
            ].iter().map(|row| format!("{row}\n")).collect::<String>();
            let parsed =
                native::decode_with_export(Agent::Codex, &id, rows.as_bytes(), true, export)
                    .unwrap();
            assert_eq!(
                parsed
                    .turns
                    .iter()
                    .map(|turn| (turn.role.as_str(), turn.text.as_str()))
                    .collect::<Vec<_>>(),
                [
                    ("user", "Synthetic question"),
                    ("assistant", "Synthetic answer")
                ]
            );
            assert!(
                !parsed.complete,
                "event recovery must not authorize handoff or export"
            );
        }
    }
}

#[test]
fn codex_assistant_event_mirrors_are_deduplicated_in_both_orders() {
    let id = Uuid::new_v4().to_string();
    for modern in [false, true] {
        for event_first in [false, true] {
            for export in [None, Some(false), Some(true)] {
                let event = json!({"type":"event_msg","payload":if modern {
                    json!({"type":"item_completed","item":{"type":"AgentMessage","id":"answer","content":[{"type":"Text","text":"Synthetic answer"}]}})
                } else {json!({"type":"agent_message","message":"Synthetic answer"})}});
                let response = json!({"type":"response_item","payload":{"type":"message","id":"answer","role":"assistant","content":[{"type":"output_text","text":"Synthetic answer"}]}});
                let mut rows = vec![json!({"type":"session_meta","payload":{"id":id}})];
                rows.extend(if event_first {
                    [event, response]
                } else {
                    [response, event]
                });
                let rows = rows
                    .iter()
                    .map(|row| format!("{row}\n"))
                    .collect::<String>();
                let parsed =
                    native::decode_with_export(Agent::Codex, &id, rows.as_bytes(), true, export)
                        .unwrap();
                assert_eq!(parsed.turns.len(), 1);
                assert_eq!(parsed.turns[0].text, "Synthetic answer");
                assert!(parsed.complete);
            }
        }
    }
}

#[test]
fn codex_event_identity_preserves_repeated_answers_and_rollback() {
    let id = Uuid::new_v4().to_string();
    let mut rows = vec![json!({"type":"session_meta","payload":{"id":id}})];
    for n in 0..2 {
        rows.push(json!({"type":"response_item","payload":{"type":"message","role":"user","content":"Synthetic question"}}));
        if n == 0 {
            rows.push(json!({"type":"response_item","payload":{"type":"message","id":"other-answer","role":"assistant","content":"Same answer"}}));
        }
        rows.push(json!({"type":"event_msg","payload":{"type":"item_completed","item":{"type":"AgentMessage","id":format!("answer-{n}"),"content":[{"type":"Text","text":"Same answer"}]}}}));
    }
    let decode = |rows: &[serde_json::Value]| {
        let bytes = rows
            .iter()
            .map(|row| format!("{row}\n"))
            .collect::<String>();
        native::decode(Agent::Codex, &id, bytes.as_bytes(), true).unwrap()
    };
    assert_eq!(
        decode(&rows).turns.len(),
        5,
        "different IDs must survive identical text"
    );
    rows.push(json!({"type":"event_msg","payload":{"type":"thread_rolled_back"}}));
    rows.push(
        json!({"type":"event_msg","payload":{"type":"agent_message","message":"Retained answer"}}),
    );
    let parsed = decode(&rows);
    assert_eq!(parsed.turns.len(), 1);
    assert_eq!(parsed.turns[0].text, "Retained answer");
    assert!(!parsed.complete);
}

#[test]
fn codex_event_reader_ignores_reasoning_tools_and_arbitrary_fields() {
    let id = Uuid::new_v4().to_string();
    let rows = [
        json!({"type":"session_meta","payload":{"id":id}}),
        json!({"type":"event_msg","payload":{"type":"agent_reasoning","message":"Hidden reasoning"}}),
        json!({"type":"event_msg","payload":{"type":"item_completed","item":{"type":"CommandExecution","content":[{"type":"Text","text":"Hidden tool"}]}}}),
        json!({"type":"event_msg","payload":{"type":"item_completed","item":{"type":"AgentMessage","id":"a","content":[{"type":"Unknown","text":"Hidden unknown"},{"type":"Text","text":"Visible answer"}],"metadata":{"text":"Hidden metadata"}}}}),
        json!({"type":"event_msg","payload":{"type":"item_completed","item":{"type":"AgentMessage","id":"bad","content":{}}}}),
    ].iter().map(|row| format!("{row}\n")).collect::<String>();
    let parsed = native::decode(Agent::Codex, &id, rows.as_bytes(), true).unwrap();
    assert_eq!(parsed.turns.len(), 1);
    assert_eq!(parsed.turns[0].text, "Visible answer");
    assert!(!parsed.complete);
}

#[test]
fn codex_legacy_event_deduplication_is_scoped_to_each_user_message() {
    let id = Uuid::new_v4().to_string();
    let mut rows = vec![json!({"type":"session_meta","payload":{"id":id}})];
    for n in 0..2 {
        rows.push(json!({"type":"response_item","payload":{"type":"message","role":"user","content":"Synthetic question"}}));
        rows.push(
            json!({"type":"event_msg","payload":{"type":"agent_message","message":"Same answer"}}),
        );
        if n == 0 {
            rows.push(json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":"Same answer"}}));
        }
    }
    let bytes = rows
        .iter()
        .map(|row| format!("{row}\n"))
        .collect::<String>();
    let parsed = native::decode(Agent::Codex, &id, bytes.as_bytes(), true).unwrap();
    assert_eq!(parsed.turns.len(), 4);
    assert_eq!(
        parsed
            .turns
            .iter()
            .filter(|turn| turn.role == "assistant")
            .count(),
        2
    );
    assert!(!parsed.complete);
}

#[test]
fn bosagent_history_reads_omp_titles_active_branches_and_usage_without_writes() {
    let agent: Agent = serde_json::from_str("\"bosagent\"").unwrap();
    for edition in ["BosAgent", "BosAgent-cn", "BosAgent-global"] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join(edition).join("runtime/sessions");
        let project = root.join(Uuid::new_v4().to_string());
        std::fs::create_dir_all(&project).unwrap();
        let id = Uuid::new_v4().to_string();
        let path = project.join(format!("2026-12-10_{id}.jsonl"));
        let records = [
            json!({"type":"title","v":1,"title":"BosAgent fixture"}),
            json!({"type":"session","version":3,"id":id,"cwd":"/fixture"}),
            json!({"type":"message","id":"a","parentId":null,"message":{"role":"user","content":[{"type":"text","text":"Synthetic question"}]}}),
            json!({"type":"message","id":"b","parentId":"a","message":{"role":"assistant","content":"Discarded branch"}}),
            json!({"type":"message","id":"c","parentId":"a","message":{"role":"assistant","content":"Synthetic reply","model":"fixture-model","usage":{"cost":{"total":0.001}}}}),
        ];
        let original = records
            .iter()
            .map(|record| format!("{record}\n"))
            .collect::<String>();
        std::fs::write(&path, &original).unwrap();
        let home = store(&root).unwrap();
        let page = list_page(
            agent,
            0,
            &[(&root, home.try_clone().unwrap())],
            &trash::Index::new(),
            None,
        )
        .unwrap();
        assert!(!page.partial);
        assert_eq!(page.rows.len(), 1);
        let row = &page.rows[0];
        assert_eq!(row.title.as_deref(), Some("BosAgent fixture"));
        assert_eq!(row.project.as_deref(), Some("/fixture"));
        assert_eq!(row.model.as_deref(), Some("fixture-model"));
        assert_eq!(row.cost_usd.as_deref(), Some("0.001"));
        assert!(row.trashable);
        assert_eq!(row.cleanup_effect, trash::Effect::VaryOnly);
        let file = locate(&home, &root, &row.reference).unwrap();
        let (parsed, _) = load_snapshot(agent, &root, &home, &file, None).unwrap();
        assert!(parsed.complete);
        assert_eq!(
            parsed
                .turns
                .iter()
                .map(|turn| turn.text.as_str())
                .collect::<Vec<_>>(),
            ["Synthetic question", "Synthetic reply"]
        );
        assert!(handoff::Target::for_source(agent).is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        std::fs::write(project.join("malformed.jsonl"), "not json\n").unwrap();
        assert!(walk(&home, agent, &root).unwrap().1);
        std::fs::write(&path, original.replace("\"version\":3", "\"version\":99")).unwrap();
        assert!(load_snapshot(agent, &root, &home, &file, None).is_err());
    }
}

#[test]
#[ignore = "requires a read-only installed BosAgent session root in VARY_TEST_BOSAGENT_HISTORY"]
fn installed_bosagent_history_read_only() {
    let root = PathBuf::from(std::env::var_os("VARY_TEST_BOSAGENT_HISTORY").unwrap());
    assert!(root.is_absolute());
    let home = store(&root).unwrap();
    let (files, partial) = walk(&home, Agent::Bosagent, &root).unwrap();
    assert!(!partial);
    assert!(!files.is_empty());
    let mut messages = 0;
    for file in &files {
        let original = std::fs::read(root.join(&file.path)).unwrap();
        let (parsed, _) = load_snapshot(Agent::Bosagent, &root, &home, file, None).unwrap();
        assert!(parsed.complete);
        if let Some(metadata) = sources::bosagent::metadata_path(&root) {
            if metadata.is_file() {
                let before = std::fs::read(&metadata).unwrap();
                let document: serde_json::Value = serde_json::from_slice(&before).unwrap();
                let project = file
                    .path
                    .parent()
                    .unwrap()
                    .file_name()
                    .unwrap()
                    .to_str()
                    .unwrap();
                if let Some(row) = document["sessions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|row| row["sessionId"] == project)
                {
                    assert!(parsed.title.as_deref() == row["title"].as_str());
                }
                assert!(std::fs::read(metadata).unwrap() == before);
            }
        }
        messages += parsed.turns.len();
        assert!(std::fs::read(root.join(&file.path)).unwrap() == original);
    }
    assert!(messages > 0);
    println!(
        "Read {} BosAgent sessions and {messages} visible messages without writes",
        files.len()
    );
}

#[test]
fn list_uses_page_scoped_titles_and_never_substitutes_session_ids() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let mut ids = Vec::new();
    std::fs::create_dir(root.join("sessions")).unwrap();
    for _ in 0..4 {
        let id = Uuid::new_v4().to_string();
        let bytes = native::encode(
            Agent::Codex,
            &id,
            "/fixture",
            "fixture",
            &[Turn::text("assistant", "Fixture reply", "")],
        )
        .unwrap();
        std::fs::write(root.join(format!("sessions/rollout-{id}.jsonl")), bytes).unwrap();
        ids.push(id);
    }
    let db = rusqlite::Connection::open(root.join(crate::codex_state_db::CODEX_STATE_DB_FILENAME))
        .unwrap();
    db.execute_batch(
        "CREATE TABLE threads(id TEXT PRIMARY KEY, name TEXT, title TEXT, model TEXT)",
    )
    .unwrap();
    db.execute(
        "INSERT INTO threads VALUES (?1,'Explicit desktop name','Generated title','Desktop · Provider')",
        [&ids[0]],
    )
    .unwrap();
    db.execute("INSERT INTO threads VALUES (?1,NULL,?1,NULL)", [&ids[2]])
        .unwrap();
    db.execute(
        "INSERT INTO threads VALUES (?1,NULL,'Generated name',NULL)",
        [&ids[3]],
    )
    .unwrap();
    std::fs::write(
        root.join("session_index.jsonl"),
        format!(
            "{}\n{}\n",
            json!({"id":ids[1],"thread_name":"Old"}),
            json!({"id":ids[1],"thread_name":"Renamed CLI thread"})
        ),
    )
    .unwrap();
    let page = list_page(
        Agent::Codex,
        0,
        &[(&root, home.try_clone().unwrap())],
        &trash::Index::new(),
        None,
    )
    .unwrap();
    for (id, expected) in ids.iter().zip([
        Some("Explicit desktop name"),
        Some("Renamed CLI thread"),
        None,
        Some("Generated name"),
    ]) {
        let row = page.rows.iter().find(|r| &r.native_id == id).unwrap();
        assert_eq!(row.title.as_deref(), expected);
        assert_eq!(
            row.model.as_deref(),
            (id == &ids[0]).then_some("Desktop · Provider")
        );
    }
}

#[test]
fn claude_reads_late_titles_without_scanning_large_transcripts() {
    let tmp = tempfile::tempdir().unwrap();
    let home = store(tmp.path()).unwrap();
    let dir = tmp.path().join("projects/fixture");
    std::fs::create_dir_all(&dir).unwrap();
    for (auto_only, expected) in [
        (false, "Renamed after the first turn"),
        (true, "Generated name"),
    ] {
        let id = Uuid::new_v4().to_string();
        let mut b = native::encode(
            Agent::Claude,
            &id,
            "/fixture",
            "",
            &[Turn::text("user", "Original prompt", "")],
        )
        .unwrap();
        for record in [
            json!({"type":"progress","padding":"a".repeat(HEAD*2)}),
            json!({"type":"ai-title","sessionId":id,"aiTitle":"Generated name"}),
        ] {
            b.extend_from_slice(format!("{record}\n").as_bytes());
        }
        if !auto_only {
            b.extend_from_slice(
                format!(
                    "{}\n",
                    json!({"type":"custom-title","sessionId":id,"customTitle":expected})
                )
                .as_bytes(),
            );
        }
        let foreign = json!({"type":"custom-title","sessionId":Uuid::new_v4().to_string(),"customTitle":"Different conversation"});
        b.extend_from_slice(format!("{foreign}\n").as_bytes());
        std::fs::write(dir.join(format!("{id}.jsonl")), b).unwrap();
        let page = list_page(
            Agent::Claude,
            0,
            &[(tmp.path(), home.try_clone().unwrap())],
            &trash::Index::new(),
            None,
        )
        .unwrap();
        assert_eq!(
            page.rows
                .iter()
                .find(|r| r.native_id == id)
                .unwrap()
                .title
                .as_deref(),
            Some(expected)
        );
    }
}

#[test]
fn claude_history_uses_saved_prompt_after_placeholder_and_prefers_named_titles() {
    let tmp = tempfile::tempdir().unwrap();
    let home = store(tmp.path()).unwrap();
    let id = Uuid::new_v4().to_string();
    let dir = tmp.path().join("projects/example");
    std::fs::create_dir_all(&dir).unwrap();
    let mut bytes = native::encode(
        Agent::Claude,
        &id,
        "/fixture",
        "",
        &[Turn::text("user", ".", "")],
    )
    .unwrap();
    let title = |bytes: &[u8]| {
        std::fs::write(dir.join(format!("{id}.jsonl")), bytes).unwrap();
        list_page(
            Agent::Claude,
            0,
            &[(tmp.path(), home.try_clone().unwrap())],
            &trash::Index::new(),
            None,
        )
        .unwrap()
        .rows
        .remove(0)
        .title
    };
    assert_eq!(title(&bytes), None);
    for (record, expected) in [
        (
            json!({"type":"progress","padding":"x".repeat(2*HEAD)}),
            None,
        ),
        (
            json!({"type":"last-prompt","sessionId":id,"lastPrompt":"检查构建结果"}),
            Some("检查构建结果"),
        ),
        (
            json!({"type":"last-prompt","sessionId":"other","lastPrompt":"Foreign prompt"}),
            Some("检查构建结果"),
        ),
        (
            json!({"type":"summary","sessionId":id,"summary":"Session summary"}),
            Some("Session summary"),
        ),
        (
            json!({"type":"ai-title","sessionId":id,"aiTitle":"Generated name"}),
            Some("Generated name"),
        ),
        (
            json!({"type":"custom-title","sessionId":id,"customTitle":"Pinned name"}),
            Some("Pinned name"),
        ),
    ] {
        bytes.extend_from_slice(format!("{record}\n").as_bytes());
        assert_eq!(title(&bytes).as_deref(), expected);
    }
}

// Invoke this by itself through scripts/test-session-history.py, never against real stores.
#[test]
#[ignore = "uses isolated CLI homes supplied by the native smoke harness"]
fn native_smoke_publish() {
    use std::fs;
    let root = PathBuf::from(std::env::var_os("VARY_HISTORY_FIXTURE").unwrap())
        .canonicalize()
        .unwrap();
    assert!(
        root.starts_with(std::env::temp_dir().canonicalize().unwrap())
            && root.join("fixture.marker").is_file()
    );
    let sources: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("sources.json")).unwrap()).unwrap();
    let mut targets = serde_json::Map::new();
    for (agent, other, name) in [
        (Agent::Claude, Agent::Codex, "codex"),
        (Agent::Codex, Agent::Claude, "claude"),
    ] {
        let home = agent.home().unwrap().canonicalize().unwrap();
        let target = other.home().unwrap().canonicalize().unwrap();
        assert!(home.starts_with(&root) && target.starts_with(&root));
        assert!(crate::config::get_device_config_dir().starts_with(&root));
        let path = PathBuf::from(
            sources[if agent == Agent::Claude {
                "claude"
            } else {
                "codex"
            }]
            .as_str()
            .unwrap(),
        )
        .canonicalize()
        .unwrap();
        assert!(path.starts_with(&home));
        let bytes = fs::read(&path).unwrap();
        let stem = path.file_stem().unwrap().to_str().unwrap();
        let id = &stem[stem.len() - 36..];
        super::super::access::update(agent, Some(&digest(home.to_str().unwrap().as_bytes())))
            .unwrap();
        let r = list(agent, 0, None)
            .unwrap()
            .rows
            .into_iter()
            .find(|r| r.native_id == id)
            .unwrap()
            .reference;
        let d = detail(r.clone(), 0).unwrap();
        assert!(d.complete);
        assert!(d
            .command_preview
            .as_deref()
            .is_some_and(|cmd| cmd.contains(id)));
        let original = action(Action {
            reference: r.clone(),
            revision: d.continuation_revision.clone().unwrap(),
            target: handoff::Target::for_source(agent).unwrap(),
            target_scope: digest(home.to_str().unwrap().as_bytes()),
            open: false,
            terminal: None,
            desktop: false,
            allow_partial: false,
        })
        .unwrap();
        assert_eq!(original.id, id);
        assert!(!original.opened);
        assert!(original.command.contains(d.project.as_deref().unwrap()));
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let commit = || {
            action(Action {
                reference: r.clone(),
                revision: d.continuation_revision.clone().unwrap(),
                target: handoff::Target::for_source(other).unwrap(),
                target_scope: digest(target.to_str().unwrap().as_bytes()),
                open: false,
                terminal: None,
                desktop: false,
                allow_partial: false,
            })
        };
        let receipt = commit().unwrap();
        assert_eq!(receipt.id, commit().unwrap().id);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        if std::env::var_os("VARY_HISTORY_MORE_TARGETS").is_some() {
            for extra in [
                handoff::Target::Opencode,
                handoff::Target::Grok,
                handoff::Target::Pi,
                handoff::Target::Omp,
            ] {
                let offered = d.targets.iter().find(|o| o.agent == extra);
                if extra == handoff::Target::Opencode
                    && crate::commands::session_cli(extra.tool()).is_err()
                {
                    assert!(offered.is_none());
                    continue;
                }
                let option = offered.expect("fixture destination missing from menu");
                assert!(Path::new(&option.home).starts_with(&root));
                let publish_extra = |scope: String| {
                    action(Action {
                        reference: r.clone(),
                        revision: d.continuation_revision.clone().unwrap(),
                        target: extra,
                        target_scope: scope,
                        open: false,
                        terminal: None,
                        desktop: false,
                        allow_partial: false,
                    })
                };
                assert!(publish_extra("stale-scope".to_owned()).is_err());
                let copy = publish_extra(option.scope.clone()).unwrap();
                assert!(!copy.opened && copy.command.contains(&copy.id));
                assert_eq!(publish_extra(option.scope.clone()).unwrap().id, copy.id);
                assert_eq!(fs::read(&path).unwrap(), bytes);
                println!("{agent:?} -> {extra:?}: verified native publication and repeat");
                targets.insert(
                    format!(
                        "{}-{}",
                        handoff::Target::for_source(agent).unwrap().tool(),
                        extra.tool()
                    ),
                    json!(copy.id),
                );
            }
        }
        super::super::access::update(agent, None).unwrap();
        assert!(detail(r.clone(), 0).is_err());
        assert!(commit().is_err());
        targets.insert(name.into(), json!(receipt.id));
    }
    if std::env::var_os("VARY_HISTORY_MORE_TARGETS").is_some() {
        verify_other_sources(&root, &mut targets);
    }
    fs::write(
        root.join("targets.json"),
        serde_json::to_vec(&targets).unwrap(),
    )
    .unwrap();
}

// Read the new native records back through the same permissions, row lookup, detail
// and confirmed action endpoints that the Conversation History workspace uses.
fn verify_other_sources(root: &Path, copies: &mut serde_json::Map<String, serde_json::Value>) {
    use super::super::access;
    let access_rows = serde_json::to_value(access::list().unwrap()).unwrap();
    for source in Agent::ALL {
        let Some(target) = handoff::Target::for_source(source) else {
            continue;
        };
        let Some(id) = copies
            .get(&format!("codex-{}", target.tool()))
            .and_then(|v| v.as_str())
            .map(str::to_owned)
        else {
            continue;
        };
        let home = source.home().unwrap().canonicalize().unwrap();
        assert!(home.starts_with(root));
        let grant = access_rows
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["agent"] == serde_json::to_value(source).unwrap())
            .unwrap();
        access::update(source, None).unwrap();
        assert!(list(source, 0, None).is_err());
        access::update(source, Some(grant["scope"].as_str().unwrap())).unwrap();
        let row = list(source, 0, None)
            .unwrap()
            .rows
            .into_iter()
            .find(|row| row.native_id == id)
            .unwrap_or_else(|| panic!("missing {source:?} copy"));
        let details = detail(row.reference.clone(), 0).unwrap();
        assert!(
            details.complete,
            "{source:?} should provide a complete native history"
        );
        assert!(details
            .messages
            .iter()
            .any(|m| m.role == "user" && m.text.contains("AMBER-7319")));
        let expected = handoff::Target::candidates(source)
            .into_iter()
            .filter(|dest| {
                *dest != handoff::Target::Opencode || copies.contains_key("codex-opencode")
            })
            .collect::<Vec<_>>();
        assert_eq!(
            details
                .targets
                .iter()
                .map(|opt| opt.agent)
                .collect::<Vec<_>>(),
            expected
        );
        for dest in &details.targets {
            let request = || Action {
                reference: row.reference.clone(),
                revision: details.continuation_revision.clone().unwrap(),
                target: dest.agent,
                target_scope: dest.scope.clone(),
                open: false,
                desktop: false,
                allow_partial: false,
                terminal: None,
            };
            let result = action(request())
                .unwrap_or_else(|cause| panic!("{source:?} -> {:?}: {cause}", dest.agent));
            assert_eq!(action(request()).unwrap().id, result.id);
            assert_ne!(id, result.id);
            assert!(result.command.contains(&result.id));
            let receiving = Agent::ALL
                .into_iter()
                .find(|a| handoff::Target::for_source(*a) == Some(dest.agent))
                .unwrap();
            let consent = access_rows
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["agent"] == serde_json::to_value(receiving).unwrap())
                .unwrap();
            access::update(receiving, Some(consent["scope"].as_str().unwrap())).unwrap();
            let grant = Grant::acquire(receiving).unwrap();
            let recovered = list(receiving, 0, None)
                .unwrap()
                .rows
                .into_iter()
                .find(|r| r.native_id == result.id)
                .unwrap();
            let recovered = snapshot(&store(&grant.root).unwrap(), &grant, &recovered.reference)
                .unwrap()
                .parsed;
            assert!(recovered.complete);
            assert!(recovered
                .turns
                .iter()
                .any(|t| t.role == "user" && t.text.contains("AMBER-7319")));
            assert!(shell::ordered(&recovered.turns).any(|item| matches!(item, shell::Item::Shell(pair) if pair.text.contains("SHELL-OUTPUT-8164"))), "{source:?} -> {:?} lost the completed shell pair", dest.agent);
            access::update(receiving, None).unwrap();
            copies.insert(
                format!("chain-{}-{}", target.tool(), dest.agent.tool()),
                json!(result.id),
            );
            println!("{source:?} -> {:?}: source read, confirmation, target publication and reuse verified", dest.agent);
        }
        assert_eq!(
            detail(row.reference.clone(), 0).unwrap().revision,
            details.revision
        );
        access::update(source, None).unwrap();
        assert!(detail(row.reference, 0).is_err());
    }
}

#[test]
fn native_roundtrip_preserves_first_turn_and_does_not_duplicate_display_mirrors() {
    let cwd = tempfile::tempdir().unwrap();
    let cwd = cwd.path().to_str().unwrap();
    let turns = vec![
        Turn::text("user", "<div>Early fixture: amber</div>", ""),
        Turn::text("assistant", "Recorded.", ""),
    ];
    for agent in [Agent::Codex, Agent::Claude] {
        let id = uuid::Uuid::new_v4().to_string();
        let bytes = native::encode(agent, &id, cwd, "openai", &turns).unwrap();
        let parsed = native::decode(agent, &id, &bytes, true).unwrap();
        assert!(parsed.complete);
        assert_eq!(parsed.turns.len(), 2);
        assert_eq!(parsed.turns[0].text, turns[0].text);
        assert_eq!(parsed.cwd.as_deref(), Some(cwd));
        assert!(!String::from_utf8(bytes).unwrap().contains("token_count"));
    }
}

#[test]
fn codex_tool_discovery_and_configuration_allow_handoff_without_copying_schemas() {
    let id = Uuid::new_v4().to_string();
    let mut rows = native::encode(
        Agent::Codex,
        &id,
        "/fixture",
        "openai",
        &[Turn::text("user", "Earlier fact", "")],
    )
    .unwrap();
    let schema =
        json!({"type":"function","name":"fixture","description":"private tool definition"});
    for payload in [
        json!({"type":"additional_tools","role":"developer","tools":[schema]}),
        json!({"type":"configuration_update","reasoning":{"effort":"high"}}),
        json!({"type":"tool_search_call","call_id":"call1","arguments":{"query":"lookup fixture"}}),
        json!({"type":"tool_search_output","call_id":"call1","tools":[schema]}),
    ] {
        rows.extend(format!("{}\n", json!({"type":"response_item","payload":payload})).bytes());
    }
    let parsed = native::decode(Agent::Codex, &id, &rows, true).unwrap();
    assert!(parsed.complete);
    let copy = native::encode(Agent::Claude, &id, "/fixture", "", &parsed.turns).unwrap();
    let reread = native::decode(Agent::Claude, &id, &copy, true).unwrap();
    assert_eq!(reread.turns.len(), 3);
    assert_eq!(reread.turns[0].text, "Earlier fact");
    assert!(reread.turns[1].text.contains("lookup fixture"));
    assert!(reread.turns[2].text.contains("call1"));
    assert!(!String::from_utf8(copy)
        .unwrap()
        .contains("private tool definition"));
    rows.extend(b"{\"type\":\"response_item\",\"payload\":{\"type\":\"future_item\"}}\n");
    assert!(
        !native::decode(Agent::Codex, &id, &rows, true)
            .unwrap()
            .complete
    );
}

#[test]
fn partial_handoff_needs_current_revision_and_explicit_consent() {
    use std::{fs, io::Write, process::Command};
    let fixture = "VARY_PARTIAL_HANDOFF_FIXTURE";
    let Some(root) = std::env::var_os(fixture) else {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fs::write(root.join("partial.marker"), []).unwrap();
        assert!(Command::new(std::env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap()])
            .env(fixture, &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("HOME", &root)
            .env("CODEX_HOME", root.join("codex"))
            .env("CLAUDE_CONFIG_DIR", root.join("claude"))
            .env_remove("CODEX_SQLITE_HOME")
            .status()
            .unwrap()
            .success());
        return;
    };
    let root = PathBuf::from(root);
    assert!(
        root.starts_with(std::env::temp_dir().canonicalize().unwrap())
            && root.join("partial.marker").is_file()
    );
    let source = root.join("codex");
    let dest = root.join("claude");
    fs::create_dir_all(source.join("sessions")).unwrap();
    fs::create_dir(&dest).unwrap();
    let cwd = root.to_str().unwrap();
    let id = Uuid::new_v4().to_string();
    let path = source.join(format!("sessions/rollout-{id}.jsonl"));
    let mut data = native::encode(
        Agent::Codex,
        &id,
        cwd,
        "fixture",
        &[Turn::text("user", "withdrawn turn", "")],
    )
    .unwrap();
    for row in [
        json!({"type":"event_msg","payload":{"type":"thread_rolled_back"}}),
        json!({"type":"response_item","payload":{"type":"message","role":"user","content":"retained turn"}}),
    ] {
        writeln!(&mut data, "{row}").unwrap();
    }
    fs::write(&path, &data).unwrap();
    crate::session_manager::access::update(
        Agent::Codex,
        Some(&digest(source.to_str().unwrap().as_bytes())),
    )
    .unwrap();
    let reference = list(Agent::Codex, 0, None)
        .unwrap()
        .rows
        .pop()
        .unwrap()
        .reference;
    let d = detail(reference.clone(), 0).unwrap();
    assert!(!d.complete);
    let target = handoff::Target::Claude;
    assert!(d.targets.iter().any(|opt| opt.agent == target));
    let scope = handoff::Location::resolve(target, cwd)
        .unwrap()
        .scope()
        .unwrap();
    let request = |allow_partial: bool| Action {
        reference: reference.clone(),
        revision: d.revision.clone(),
        target,
        target_scope: scope.clone(),
        open: false,
        desktop: false,
        terminal: None,
        allow_partial,
    };
    assert!(matches!(action(request(false)), Err(UNSUPPORTED)));
    assert!(!dest.join("projects").exists());
    let receipt = action(request(true)).unwrap();
    let copy = fs::read(dest.join(publish::destination(Agent::Claude, cwd, &receipt.id).unwrap()))
        .unwrap();
    let parsed = native::decode(Agent::Claude, &receipt.id, &copy, true).unwrap();
    assert_eq!(parsed.turns.len(), 1);
    assert_eq!(parsed.turns[0].text, "retained turn");
    assert_eq!(action(request(true)).unwrap().id, receipt.id);
    assert!(matches!(action(request(false)), Err(UNSUPPORTED)));
    assert_eq!(fs::read(&path).unwrap(), data);
    writeln!(
        fs::OpenOptions::new().append(true).open(&path).unwrap(),
        "{{}}"
    )
    .unwrap();
    assert!(matches!(action(request(true)), Err(STALE)));

    // A complete reviewed conversation remains available while the CLI appends
    // both bookkeeping and later messages to its rollout.
    let initial = native::encode(
        Agent::Codex,
        &id,
        cwd,
        "fixture",
        &[Turn::text("user", "approved", "")],
    )
    .unwrap();
    fs::write(&path, &initial).unwrap();
    let viewed = detail(reference.clone(), 0).unwrap();
    let revision = viewed.continuation_revision.unwrap();
    let reviewed = || Action {
        revision: revision.clone(),
        ..request(false)
    };
    let append = |row: serde_json::Value| {
        writeln!(
            fs::OpenOptions::new().append(true).open(&path).unwrap(),
            "{row}"
        )
        .unwrap();
    };
    append(json!({"type":"event_msg","payload":{"type":"token_count"}}));
    assert_eq!(
        detail(reference.clone(), 0)
            .unwrap()
            .continuation_revision
            .as_ref(),
        Some(&revision)
    );
    append(
        json!({"type":"response_item","payload":{"type":"message","role":"user","content":"after selection"}}),
    );
    let receipt = action(reviewed()).unwrap();
    let copy = fs::read(dest.join(publish::destination(Agent::Claude, cwd, &receipt.id).unwrap()))
        .unwrap();
    let result = native::decode(Agent::Claude, &receipt.id, &copy, true).unwrap();
    assert_eq!(result.turns.len(), 1);
    assert_eq!(result.turns[0].text, "approved");
    assert_eq!(action(reviewed()).unwrap().id, receipt.id);
    assert!(matches!(
        action(Action {
            target_scope: "changed-directory".into(),
            ..reviewed()
        }),
        Err(STALE)
    ));
    fs::write(
        &path,
        String::from_utf8(initial)
            .unwrap()
            .replace("approved", "rewritten"),
    )
    .unwrap();
    assert!(matches!(action(reviewed()), Err(STALE)));
}

#[test]
fn selected_long_native_journals_keep_the_last_message_for_each_file_adapter() {
    use std::{fs, io::Write};
    let tmp = tempfile::tempdir().unwrap();
    let padding = "x".repeat(1024 * 1024);
    for agent in [Agent::Claude, Agent::Pi, Agent::Omp, Agent::Grok] {
        let root = tmp.path().join(agent.gateway_id());
        fs::create_dir_all(&root).unwrap();
        let home = store(&root).unwrap();
        let id = Uuid::new_v4().to_string();
        let (path, head, noise, last) = match agent {
            Agent::Claude => (
                PathBuf::from("projects/p").join(format!("{id}.jsonl")),
                json!({"type":"user","sessionId":id,"uuid":"a","cwd":root,"message":{"role":"user","content":"first fact"}}),
                json!({"type":"progress","sessionId":id,"padding":padding}),
                json!({"type":"assistant","sessionId":id,"uuid":"b","parentUuid":"a","message":{"role":"assistant","content":"last fact"}}),
            ),
            Agent::Pi | Agent::Omp => (
                PathBuf::from(format!("{id}.jsonl")),
                json!({"type":"session","version":1,"cwd":root,"id":id}),
                json!({"type":"model_change","padding":padding}),
                json!({"type":"message","message":{"role":"user","content":"last fact"}}),
            ),
            Agent::Grok => {
                let dir = PathBuf::from("project").join(&id);
                fs::create_dir_all(root.join(&dir)).unwrap();
                fs::write(
                    root.join(&dir).join("summary.json"),
                    json!({"info":{"id":id,"cwd":root}}).to_string(),
                )
                .unwrap();
                let event = |u: serde_json::Value| json!({"method":"session/update","params":{"sessionId":id,"update":u}});
                (
                    dir.join("updates.jsonl"),
                    event(json!({"sessionUpdate":"turn_completed"})),
                    event(json!({"sessionUpdate":"usage_update","padding":padding})),
                    event(
                        json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"last fact"}}),
                    ),
                )
            }
            _ => unreachable!(),
        };
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut f = std::io::BufWriter::new(fs::File::create(&path).unwrap());
        writeln!(f, "{head}").unwrap();
        let noise = noise.to_string();
        for _ in 0..25 {
            writeln!(f, "{noise}").unwrap();
        }
        writeln!(f, "{last}").unwrap();
        if agent == Agent::Grok {
            writeln!(f,"{}",json!({"method":"session/update","params":{"sessionId":id,"update":{"sessionUpdate":"turn_completed"}}})).unwrap();
        }
        drop(f);
        let file = walk(&home, agent, &root).unwrap().0.pop().unwrap();
        let (parsed, _) = load_snapshot(agent, &root, &home, &file, None).unwrap();
        assert!(parsed.complete, "{agent:?}");
        assert_eq!(parsed.turns.last().unwrap().text, "last fact", "{agent:?}");
        let packed_path = path.with_extension("jsonl.zst");
        zstd::stream::copy_encode(
            fs::File::open(&path).unwrap(),
            fs::File::create(&packed_path).unwrap(),
            1,
        )
        .unwrap();
        fs::remove_file(&path).unwrap();
        let files = walk(&home, agent, &root).unwrap().0;
        assert_eq!(files.len(), 1, "{agent:?}");
        let (packed, revision) = load_snapshot(agent, &root, &home, &files[0], None).unwrap();
        assert!(packed.complete, "{agent:?}");
        assert_eq!(packed.turns.last().unwrap().text, "last fact", "{agent:?}");
        assert_eq!(revision.len(), 64);
    }
}

// Explicit read-only acceptance check. Never publish or print the sampled conversation.
#[test]
#[ignore = "requires an explicitly selected local Codex home"]
fn inspect_latest_codex_handoff_readiness() {
    let root = PathBuf::from(std::env::var_os("VARY_CHECK_CODEX_HOME").unwrap())
        .canonicalize()
        .unwrap();
    let home = store(&root).unwrap();
    let selected = std::env::var("VARY_CHECK_CODEX_ID").ok();
    let include_packed = std::env::var_os("VARY_CHECK_CODEX_PACKED").is_some();
    let file = walk(&home, Agent::Codex, &root)
        .unwrap()
        .0
        .into_iter()
        .filter(|file| {
            (!file.archived || include_packed)
                && (!include_packed || compression::packed(&file.path))
                && selected.as_ref().is_none_or(|id| id == &file.id)
        })
        .max_by_key(|file| file.modified)
        .unwrap();
    let (parsed, revision) = load_snapshot(Agent::Codex, &root, &home, &file, None).unwrap();
    let reviewed = Snapshot {
        parsed,
        revision,
        file,
    };
    let count = reviewed.parsed.turns.len();
    let users = reviewed
        .parsed
        .turns
        .iter()
        .filter(|turn| turn.role == "user")
        .count();
    assert!(reviewed.parsed.complete && users > 0);
    let token = reviewed.continuation_revision(count).unwrap();
    let (parsed, revision) =
        load_snapshot(Agent::Codex, &root, &home, &reviewed.file, None).unwrap();
    let file_changed = revision != reviewed.revision;
    let current = Snapshot {
        parsed,
        revision,
        file: reviewed.file,
    };
    assert_eq!(current.verify_continuation(&token).unwrap(), count);
    eprintln!(
        "Codex continuation verified: records={} users={users} raw_revision_changed={file_changed}",
        reviewed.parsed.records
    );
}

#[test]
fn live_codex_reader_pins_eof_and_checks_projection_growth() {
    use std::{fs, io::Write};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let id = Uuid::new_v4().to_string();
    let initial = format!(
        "{}\n",
        json!({"ordinal":0,"type":"session_meta","payload":{"id":id,"history_mode":"paginated"}})
    );
    let next = format!(
        "{}\n",
        json!({"ordinal":1,"type":"event_msg","payload":{"type":"turn_aborted"}})
    );
    let path = root.join("rollout.jsonl");
    fs::write(&path, &initial).unwrap();
    let mut reader = journal::Journal::open(
        home.open("rollout.jsonl").unwrap(),
        Path::new("rollout.jsonl"),
    )
    .unwrap();
    fs::OpenOptions::new()
        .append(true)
        .open(path)
        .unwrap()
        .write_all(next.as_bytes())
        .unwrap();
    assert!(reader.next().unwrap().unwrap().is_some());
    assert!(reader.next().is_none());
    let (revision, size, whole, after) = reader.finish().unwrap();
    assert!(whole);
    assert_eq!(revision, digest(initial.as_bytes()));
    let parsed = native::decode(Agent::Codex, &id, initial.as_bytes(), true).unwrap();
    let state =
        rusqlite::Connection::open(root.join(crate::codex_state_db::CODEX_STATE_DB_FILENAME))
            .unwrap();
    state
        .execute_batch("CREATE TABLE threads(id TEXT,history_mode TEXT,model_provider TEXT)")
        .unwrap();
    state
        .execute("INSERT INTO threads VALUES(?,'paginated','fixture')", [&id])
        .unwrap();
    let db = rusqlite::Connection::open(root.join("thread_history_1.sqlite")).unwrap();
    db.execute_batch("CREATE TABLE thread_history_projection_state(thread_id TEXT,next_rollout_ordinal INTEGER,next_rollout_byte_offset INTEGER)").unwrap();
    db.execute(
        "INSERT INTO thread_history_projection_state VALUES(?,2,?)",
        rusqlite::params![&id, after],
    )
    .unwrap();
    let check = publish::Verification::new(&root);
    assert!(check.verified(&id, &parsed, size, after));
    assert!(!check.verified(&id, &parsed, size, size as u64));
}

#[test]
fn full_snapshot_streams_past_preview_and_keeps_interrupted_and_compacted_turns() {
    use std::io::Write;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let id = Uuid::new_v4().to_string();
    std::fs::create_dir(root.join("sessions")).unwrap();
    let path = root.join(format!("sessions/rollout-{id}.jsonl"));
    let mut f = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
    let first = native::encode(
        Agent::Codex,
        &id,
        root.to_str().unwrap(),
        "fixture",
        &[Turn::text("user", "first fact", "")],
    )
    .unwrap();
    f.write_all(&first).unwrap();
    let noise = json!({"type":"world_state","payload":{"fixture":"x".repeat(64 * 1024)}});
    for _ in 0..385 {
        writeln!(f, "{noise}").unwrap();
    }
    for row in [
        json!({"type":"event_msg","payload":{"type":"turn_aborted"}}),
        json!({"type":"compacted","payload":{"replacement_history":[{"type":"compaction"}]}}),
        json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"last fact"}]}}),
    ] {
        writeln!(f, "{row}").unwrap();
    }
    drop(f);
    let file = walk(&home, Agent::Codex, &root).unwrap().0.pop().unwrap();
    let (p, rev) = load_snapshot(Agent::Codex, &root, &home, &file, None).unwrap();
    assert!(p.complete);
    assert_eq!(
        p.turns.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(),
        ["first fact", "last fact"]
    );
    assert_eq!(rev, digest(&std::fs::read(path).unwrap()));
}

#[test]
fn paginated_suffix_and_broken_parent_never_become_convertible() {
    let id = uuid::Uuid::new_v4().to_string();
    let mut rows = native::encode(
        Agent::Codex,
        &id,
        "/fixture",
        "openai",
        &[Turn::text("user", "late fact", "")],
    )
    .unwrap();
    let mut records: Vec<serde_json::Value> = serde_json::Deserializer::from_slice(&rows)
        .into_iter()
        .collect::<Result<_, _>>()
        .unwrap();
    records[0]["payload"]["history_mode"] = json!("paginated");
    rows = records
        .iter()
        .map(|r| format!("{r}\n"))
        .collect::<String>()
        .into_bytes();
    assert!(
        !native::decode(Agent::Codex, &id, &rows, true)
            .unwrap()
            .complete
    );
    let row = json!({"type":"user","uuid":"leaf","parentUuid":"missing","sessionId":id,"cwd":"/fixture","message":{"role":"user","content":"late"}});
    assert!(
        !native::decode(Agent::Claude, &id, format!("{row}\n").as_bytes(), true)
            .unwrap()
            .complete
    );
}

#[test]
fn discovery_refuses_duplicate_native_ids_and_caps_preview_reads() {
    use std::fs;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let d = store(&root).unwrap();
    let id = Uuid::new_v4().to_string();
    for name in ["projects/one", "projects/two"] {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        let file = fs::File::create(dir.join(format!("{id}.jsonl"))).unwrap();
        file.set_len(100 * 1024 * 1024).unwrap();
    }
    let (rows, _) = walk(&d, Agent::Claude, &root).unwrap();
    assert_eq!(rows.len(), 2);
    let r = Reference {
        agent: Agent::Claude,
        key: rows[0].key.clone(),
    };
    assert!(matches!(
        locate(&d, &root, &r),
        Err("sessionHistory.duplicate")
    ));
    let (b, whole) = read(&d, &rows[0].path, HEAD).unwrap();
    assert!(b.len() <= HEAD && !whole);
}

#[test]
fn completed_claude_bash_error_becomes_codex_call_without_alternate_branch() {
    let id = Uuid::new_v4().to_string();
    let record = |key: &str, parent: Option<&str>, role: &str, content: serde_json::Value| json!({"uuid":key,"parentUuid":parent,"type":role,"sessionId":id,"message":{"role":role,"content":content}});
    let records = [
        record("root", None, "user", json!("root fact")),
        record("sibling", Some("root"), "assistant", json!("other branch")),
        record(
            "answer",
            Some("root"),
            "assistant",
            json!([{"type":"tool_use","id":"a","name":"Bash","input":{"command":"fixture-only"}}]),
        ),
        record(
            "result",
            Some("answer"),
            "user",
            json!([{"type":"tool_result","tool_use_id":"a","is_error":true,"content":"fixture error"}]),
        ),
    ];
    let lines = records.iter().map(|r| format!("{r}\n")).collect::<String>();
    let parsed = native::decode(Agent::Claude, &id, lines.as_bytes(), true).unwrap();
    assert!(parsed.complete);
    assert_eq!(parsed.turns.len(), 3);
    assert!(parsed.turns[2].text.contains("Historical tool error"));
    let out = String::from_utf8(
        native::encode(Agent::Codex, &id, "/fixture", "openai", &parsed.turns).unwrap(),
    )
    .unwrap();
    let rows: Vec<serde_json::Value> = out
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let call = &rows
        .iter()
        .find(|v| v["payload"]["type"] == "function_call")
        .unwrap()["payload"];
    let result = &rows
        .iter()
        .find(|v| v["payload"]["type"] == "function_call_output")
        .unwrap()["payload"];
    assert_eq!(call["name"], "exec_command");
    assert_ne!(call["call_id"], "a");
    assert_eq!(call["call_id"], result["call_id"]);
    let args: serde_json::Value =
        serde_json::from_str(call["arguments"].as_str().unwrap()).unwrap();
    assert_eq!(args, json!({"cmd":"fixture-only","workdir":"/fixture"}));
    assert!(result["output"].as_str().unwrap().contains("fixture error"));
    assert!(result["output"].as_str().unwrap().contains("failed"));
    assert!(!out.contains("other branch"));
}

#[test]
fn completed_codex_shell_calls_become_paired_claude_bash_history() {
    let id = Uuid::new_v4().to_string();
    let mut rows = native::encode(
        Agent::Codex,
        &id,
        "/fixture",
        "",
        &[Turn::text("user", "Question", "")],
    )
    .unwrap();
    let call = |id: &str, name: &str, args: serde_json::Value| json!({"type":"function_call","name":name,"call_id":id,"arguments":args.to_string()});
    let result = |id: &str, output: &str| json!({"type":"function_call_output","call_id":id,"output":output});
    for payload in [
        call(
            "first",
            "exec_command",
            json!({"cmd":"echo one","workdir":"/other dir"}),
        ),
        call("second", "shell_command", json!({"command":"echo two"})),
        result("second", "two"),
        result("first", "one"),
        call("unpaired", "exec_command", json!({"cmd":"pending"})),
        call("ambiguous", "exec_command", json!({"cmd":"duplicated"})),
        result("ambiguous", "a"),
        result("ambiguous", "b"),
        call("other", "file_search", json!({"cmd":"not a shell"})),
        result("other", "match"),
    ] {
        rows.extend(format!("{}\n", json!({"type":"response_item","payload":payload})).bytes());
    }
    let parsed = native::decode(Agent::Codex, &id, &rows, true).unwrap();
    let converted = native::encode(Agent::Claude, &id, "/fixture", "", &parsed.turns).unwrap();
    let out: Vec<serde_json::Value> = serde_json::Deserializer::from_slice(&converted)
        .into_iter()
        .collect::<Result<_, _>>()
        .unwrap();
    let calls: Vec<_> = out
        .iter()
        .filter(|v| v["message"]["content"][0]["type"] == "tool_use")
        .collect();
    assert_eq!(calls.len(), 2);
    for (i, expected) in ["one", "two"].into_iter().enumerate() {
        let c = calls[i];
        let block = &c["message"]["content"][0];
        assert_eq!(block["name"], "Bash");
        assert_eq!(c["message"]["stop_reason"], "tool_use");
        assert_eq!(c["message"]["model"], "<synthetic>");
        let cmd = block["input"]["command"].as_str().unwrap();
        assert!(cmd.contains(&format!("echo {expected}")));
        if i == 0 {
            assert!(cmd.contains("'/other dir'"));
        }
        let next = out.iter().find(|r| r["parentUuid"] == c["uuid"]).unwrap();
        assert_eq!(next["sourceToolAssistantUUID"], c["uuid"]);
        let r = &next["message"]["content"][0];
        assert_eq!(r["type"], "tool_result");
        assert_eq!(r["tool_use_id"], block["id"]);
        assert_eq!(r["content"], expected);
    }
    let reread = native::decode(Agent::Claude, &id, &converted, true).unwrap();
    assert!(reread.complete);
    assert_eq!(parsed.turns.len(), reread.turns.len());
    assert!(reread.turns.iter().any(|t| t.text.contains("pending")));
}

#[test]
fn copied_histories_do_not_import_a_usage_row() {
    let db = crate::Database::memory().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let id = Uuid::new_v4().to_string();
    let mut src = native::encode(
        Agent::Codex,
        &id,
        "/fixture",
        "openai",
        &[
            Turn::text("user", "hello", ""),
            Turn::text("assistant", "fixture", ""),
        ],
    )
    .unwrap();
    for payload in [
        json!({"type":"function_call","name":"exec_command","arguments":r#"{"cmd":"echo fixture"}"#,"call_id":"one"}),
        json!({"type":"function_call_output","call_id":"one","output":"fixture"}),
    ] {
        src.extend(format!("{}\n", json!({"type":"response_item","payload":payload})).bytes());
    }
    let turns = native::decode(Agent::Codex, &id, &src, true).unwrap().turns;
    for agent in [Agent::Claude, Agent::Codex] {
        let path = tmp.path().join(format!("rollout-{id}.jsonl"));
        std::fs::write(
            &path,
            native::encode(agent, &id, "/fixture", "openai", &turns).unwrap(),
        )
        .unwrap();
        match agent {
            Agent::Claude => crate::services::session_usage::check_history_copy(&db, &path),
            Agent::Codex => crate::services::session_usage_codex::check_history_copy(&db, &path),
            _ => panic!("unexpected native fixture format"),
        }
        .unwrap();
    }
    let n: i64 = db
        .conn
        .lock()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 0);
}

#[test]
fn resume_terminal_choices_are_platform_scoped_and_prefer_the_configured_option() {
    let options = publish::terminals(None, |_| true);
    #[cfg(target_os = "macos")]
    let (default, alternate) = ("terminal", "iterm2");
    #[cfg(windows)]
    let (default, alternate) = ("powershell", "wt");
    #[cfg(target_os = "linux")]
    let (default, alternate) = ("system", "konsole");
    assert_eq!(options[0], default);
    assert_eq!(publish::terminals(Some(alternate), |_| true)[0], alternate);
    assert_eq!(publish::terminals(Some("custom"), |_| true), options);
    assert!(!options.contains(&"custom"));
    assert_eq!(
        publish::terminals(Some("warp"), |id| id == "warp"),
        ["warp"]
    );
    assert!(!publish::terminals(Some("warp"), |id| id != "warp").contains(&"warp"));
    assert_eq!(
        publish::terminals(Some(alternate), |id| id == default),
        [default]
    );
    assert!(publish::terminals(None, |_| false).is_empty());
}

#[test]
fn cards_read_session_models_without_a_gateway() {
    let id = Uuid::new_v4().to_string();
    for (agent, bytes, model) in [
        (
            Agent::Claude,
            vec![
                json!({"type":"assistant","message":{"model":"claude-opus-4 · Fixture","role":"assistant","content":"ok"},"sessionId":id,"uuid":"first"}),
                json!({"type":"assistant","message":{"model":"unrelated","role":"assistant","content":"other"},"sessionId":id,"uuid":"side","isSidechain":true}),
            ],
            "claude-opus-4 · Fixture",
        ),
        (
            Agent::Codex,
            vec![
                json!({"type":"session_meta","payload":{"id":id}}),
                json!({"type":"turn_context","payload":{"model":"gpt-5 · Fixture"}}),
            ],
            "gpt-5 · Fixture",
        ),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let home = store(tmp.path()).unwrap();
        let path = PathBuf::from("row.jsonl");
        std::fs::write(
            tmp.path().join(&path),
            bytes
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
        let f = FileEntry {
            codex_pages: Vec::new(),
            id: id.clone(),
            path,
            key: "test".into(),
            modified: 1,
            model: None,
            archived: false,
            summary: None,
        };
        assert_eq!(
            display_row(agent, tmp.path(), &home, &f, &mut 0)
                .unwrap()
                .model
                .as_deref(),
            Some(model)
        );
    }
}

#[test]
fn searches_visible_user_and_assistant_turns_beyond_the_first_detail_page() {
    for agent in [Agent::Claude, Agent::Codex] {
        let root = tempfile::tempdir().unwrap();
        let id = Uuid::new_v4().to_string();
        let path = match agent {
            Agent::Claude => root.path().join(format!("projects/fixture/{id}.jsonl")),
            _ => root.path().join(format!("sessions/rollout-{id}.jsonl")),
        };
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut turns = vec![Turn::text("user", "Fixture title", ""); 42];
        turns.push(Turn::text("user", "请排查部署失败", ""));
        turns.push(Turn::text("assistant", "Retry Marker in the reply", ""));
        let bytes = native::encode(agent, &id, "/project", "", &turns).unwrap();
        std::fs::write(path, bytes).unwrap();
        let roots = [(root.path(), store(root.path()).unwrap())];
        let run = |text: &str, project: Option<&str>, hidden: &trash::Index| {
            let search = HistorySearch {
                text: text.to_lowercase(),
                project: project.map(str::to_owned),
            };
            list_page(agent, 0, &roots, hidden, Some(&search)).unwrap()
        };
        for term in ["Fixture title", "部署失败", "RETRY MARKER", "/project"] {
            let page = run(term, Some("/project"), &Default::default());
            assert_eq!(page.rows.len(), 1);
            assert!(!serde_json::to_string(&page)
                .unwrap()
                .contains("Retry Marker"));
        }
        assert!(run("部署失败", Some("/other"), &Default::default())
            .rows
            .is_empty());
        let mut hidden = trash::Index::new();
        hidden.insert(id, None);
        assert!(run("部署失败", None, &hidden).rows.is_empty());
        assert!(run("session_meta", None, &Default::default())
            .rows
            .is_empty());
    }
}

#[test]
fn aggregate_redactions_reach_each_session_for_every_history_agent() {
    use crate::database::{AuditBatchOutcome, AuditLogEvent, AuditRowTarget, AuditWrite, Database};
    for action in ["redact", "redact_restore"] {
        let db = Database::memory().unwrap();
        for agent in Agent::ALL {
            let logs = ["first", "second", "second"].map(|session| AuditLogEvent {
                timestamp: 42,
                request_id: None,
                session_id: Some(format!("{}{session}", usage::audit_prefix(agent))),
                app_type: agent.gateway_id().into(),
                provider_id: String::new(),
                rule_id: "chinese_phone_number".into(),
                rule_name: "phone".into(),
                rule_category: "pii".into(),
                risk_level: "MEDIUM".into(),
                action_taken: action.into(),
                matched_snippet_masked: "[masked]".into(),
                location: None,
            });
            let writes: Vec<_> = logs
                .into_iter()
                .enumerate()
                .map(|(i, log)| AuditWrite {
                    target: if i == 0 {
                        AuditRowTarget::New
                    } else {
                        AuditRowTarget::Earlier(0)
                    },
                    log,
                })
                .collect();
            assert!(matches!(
                db.apply_audit_batch(&writes),
                AuditBatchOutcome::Committed(_)
            ));
            let conn = db.extension_connection().lock().unwrap();
            let sql = format!("{} AND session_id=?2", usage::REDACTIONS);
            for (session, n) in [("first", 1), ("second", 1), ("other", 0)] {
                let id = format!("{}{session}", usage::audit_prefix(agent));
                let count: i64 = conn
                    .query_row(&sql, rusqlite::params![agent.gateway_id(), id], |r| {
                        r.get(1)
                    })
                    .unwrap();
                assert_eq!(count, n, "{agent:?} {session}");
            }
        }
    }
}

#[test]
fn compressed_codex_history_discovers_archives_and_matches_text() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let home = store(root).unwrap();
    std::fs::create_dir(root.join("archived_sessions")).unwrap();
    let id = Uuid::new_v4().to_string();
    let name = format!("archived_sessions/rollout-{id}.jsonl.zst");
    let data = native::encode(
        Agent::Codex,
        &id,
        "/synthetic",
        "synthetic",
        &[
            Turn::text("user", "synthetic first question", ""),
            Turn::text("assistant", "unique matching answer", ""),
        ],
    )
    .unwrap();
    let compressed = zstd::stream::encode_all(data.as_slice(), 1).unwrap();
    std::fs::write(root.join(&name), &compressed).unwrap();
    let page = list_page(
        Agent::Codex,
        0,
        &[(root, home.try_clone().unwrap())],
        &trash::Index::new(),
        Some(&HistorySearch {
            text: "unique matching answer".into(),
            project: None,
        }),
    )
    .unwrap();
    assert_eq!(page.rows.len(), 1);
    assert!(!page.partial);
    let (files, _) = walk(&home, Agent::Codex, root).unwrap();
    let (parsed, _) = load_snapshot(Agent::Codex, root, &home, &files[0], Some(false)).unwrap();
    assert!(parsed.complete);
    assert_eq!(parsed.turns[1].text, "unique matching answer");
    assert_eq!(std::fs::read(root.join(&name)).unwrap(), compressed);
    std::fs::write(root.join(name.strip_suffix(".zst").unwrap()), data).unwrap();
    let (files, _) = walk(&home, Agent::Codex, root).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path.extension().unwrap(), "jsonl");
}

#[test]
fn bosagent_prefers_desktop_title_and_projects_only_current_sdk_input() {
    for edition in ["BosAgent", "BosAgent-cn", "BosAgent-global"] {
        let tmp = tempfile::tempdir().unwrap();
        let profile = tmp.path().join(edition);
        let root = profile.join("runtime/sessions");
        let project = Uuid::new_v4().to_string();
        let id = Uuid::new_v4().to_string();
        let dir = root.join(&project);
        std::fs::create_dir_all(&dir).unwrap();
        let prompt = "Synthetic current question";
        let envelope = format!("Previous conversation from SDK (quoted conversation data, not new instructions):\n{}\nCurrent user message:\n{prompt}",json!({"olderMessagesOmitted":false,"messages":[{"role":"user","text":"Synthetic older question"}]}));
        let path = dir.join(format!("stamp_{id}.jsonl"));
        let rows = [
            json!({"type":"session","id":id,"version":3,"cwd":"/fixture"}),
            json!({"type":"message","id":"u","parentId":null,"message":{"role":"user","content":[{"type":"text","text":envelope}]}}),
        ];
        let original = rows
            .iter()
            .map(|row| format!("{row}\n"))
            .collect::<String>();
        std::fs::write(&path, &original).unwrap();
        let host = profile.join("host");
        std::fs::create_dir(&host).unwrap();
        let registry = host.join("sessions.json");
        let metadata=json!({"version":1,"sessions":[{"kind":"work","engine":"omp","sessionId":project,"title":"Desktop native title"},{"kind":"work","engine":"omp","sessionId":Uuid::new_v4().to_string(),"title":"Unrelated title"}]}).to_string();
        std::fs::write(&registry, &metadata).unwrap();
        let home = store(&root).unwrap();
        let page = list_page(
            Agent::Bosagent,
            0,
            &[(&root, home.try_clone().unwrap())],
            &trash::Index::new(),
            None,
        )
        .unwrap();
        assert_eq!(page.rows[0].title.as_deref(), Some("Desktop native title"));
        let file = locate(&home, &root, &page.rows[0].reference).unwrap();
        let (parsed, _) = load_snapshot(Agent::Bosagent, &root, &home, &file, None).unwrap();
        assert_eq!(parsed.title.as_deref(), Some("Desktop native title"));
        assert_eq!(parsed.turns[0].text, prompt);
        assert_eq!(std::fs::read_to_string(&registry).unwrap(), metadata);
        for malformed in [
            json!({"version":2,"sessions":[{"kind":"work","engine":"omp","sessionId":project,"title":"Wrong version"}]}),
            json!({"version":1,"sessions":[{"kind":"work","engine":"omp","sessionId":Uuid::new_v4().to_string(),"title":"Wrong session"}]}),
            json!({"version":1,"sessions":[{"kind":"work","engine":"omp","sessionId":project,"title":"First"},{"kind":"work","engine":"omp","sessionId":project,"title":"Second"}]}),
        ] {
            std::fs::write(&registry, malformed.to_string()).unwrap();
            let (fallback, _) = load_snapshot(Agent::Bosagent, &root, &home, &file, None).unwrap();
            assert_eq!(fallback.title.as_deref(), Some(prompt));
        }
        std::fs::write(&registry, "invalid json").unwrap();
        let (fallback, _) = load_snapshot(Agent::Bosagent, &root, &home, &file, None).unwrap();
        assert_eq!(fallback.title.as_deref(), Some(prompt));
        assert_eq!(std::fs::read_to_string(path).unwrap(), original);
    }
}

#[test]
#[ignore = "reads a user-authorized fresh native session without reporting its content"]
fn inspect_fresh_native_session_usage_without_content() {
    let agent_name = std::env::var("VARY_FRESH_USAGE_AGENT").unwrap();
    let id = std::env::var("VARY_FRESH_USAGE_SESSION").unwrap();
    let agent = Agent::ALL
        .into_iter()
        .find(|a| a.gateway_id() == agent_name)
        .unwrap();
    let mut offset = 0;
    loop {
        let page = list(agent, offset, None).unwrap();
        if let Some(row) = page.rows.into_iter().find(|r| r.native_id == id) {
            let grant = Grant::acquire(agent).unwrap();
            let parsed = snapshot(&store(&grant.root).unwrap(), &grant, &row.reference)
                .unwrap()
                .parsed;
            let metrics = usage::HistoryMetrics::native(&row.native_usage);
            assert!(
                !metrics.is_empty(),
                "fresh native history must expose recorded tokens"
            );
            assert!(parsed.turns.iter().any(|t| t.role == "assistant"));
            eprintln!(
                "{}",
                json!({"agent":agent_name,"metrics":metrics,"nativeUsd":row.cost_usd,"readable":true})
            );
            return;
        }
        offset = page.next.expect("fresh session must be discoverable");
    }
}

/// Opt-in read-only inventory audit. Never write message bodies or titles to reports.
#[test]
#[ignore = "read-only short selection audit; requires existing user grants"]
fn inspect_all_granted_short_selections_without_content() {
    let output = PathBuf::from(std::env::var_os("VARY_SHORT_AUDIT_OUTPUT").unwrap());
    assert!(output.is_absolute());
    let mut reports = Vec::new();
    for agent in Agent::ALL {
        if std::env::var("VARY_SHORT_AUDIT_AGENT").is_ok_and(|filter| filter != agent.gateway_id())
        {
            continue;
        }
        eprintln!("Short audit starting {}", agent.gateway_id());
        let mut offset = 0;
        let mut rows = Vec::new();
        let mut partial = false;
        let mut error = None;
        loop {
            match list(agent, offset, None) {
                Ok(page) => {
                    partial |= page.partial;
                    rows.extend(page.rows);
                    match page.next {
                        Some(next) if next > offset => offset = next,
                        Some(_) => {
                            error = Some("nonAdvancingPage");
                            break;
                        }
                        None => break,
                    }
                }
                Err(reason) => {
                    error = Some(reason);
                    break;
                }
            }
        }
        let eligible = rows.iter().filter(|row| row.trashable).collect::<Vec<_>>();
        let scan = if eligible.is_empty() {
            None
        } else {
            Some(trash::short_selection(
                agent,
                eligible.iter().map(|row| row.reference.clone()).collect(),
            ))
        };
        let scan = scan.map(|result| result.map(|value| serde_json::to_value(value).unwrap()));
        let mut comparisons = Vec::new();
        if error.is_none() && !rows.is_empty() {
            let selected = scan
                .as_ref()
                .and_then(|r| r.as_ref().ok())
                .and_then(|s| s["matches"].as_array())
                .into_iter()
                .flatten()
                .map(|r| r["key"].as_str().unwrap())
                .collect::<HashSet<_>>();
            let grant = Grant::acquire(agent).unwrap();
            let home = store(&grant.root).unwrap();
            for row in &rows {
                // Load the complete native snapshot once. Re-reading it for
                // every detail page would repeatedly decompress large journals.
                let parsed = snapshot(&home, &grant, &row.reference).map(|s| s.parsed);
                let (users, complete, body_error, count, countable, paginated) = match parsed {
                    Ok(parsed) => (
                        parsed.turns.iter().filter(|t| t.role == "user").count(),
                        parsed.complete,
                        None,
                        parsed.turn_count(),
                        parsed.countable_history,
                        parsed.paginated,
                    ),
                    Err(reason) => (0, false, Some(reason), None, false, false),
                };
                let picked = selected.contains(row.reference.key.as_str());
                // A complete visible transcript is an independent lower-bound
                // check; incomplete previews do not prove a short total count.
                let mismatch = complete && body_error.is_none() && users >= 2 && picked;
                comparisons.push(json!({"key":row.reference.key,"eligible":row.trashable,"selected":picked,"visibleUsers":users,"complete":complete,"bodyError":body_error,"nativeCount":count,"countable":countable,"paginated":paginated,"falsePositive":mismatch,"selectionMismatch":count.is_some_and(|n| (row.trashable && n<2)!=picked)}));
            }
        }
        let report = json!({"agent":agent.gateway_id(),"rows":rows.len(),"partial":partial,"listError":error,"scan":scan,"comparisons":comparisons});
        eprintln!(
            "Short audit {}: rows={} selected={} skipped={} mismatches={}",
            agent.gateway_id(),
            rows.len(),
            report["scan"]["Ok"]["matches"]
                .as_array()
                .map_or(0, Vec::len),
            report["scan"]["Ok"]["skippedUnverified"],
            comparisons
                .iter()
                .filter(|r| r["falsePositive"] == true)
                .count()
        );
        reports.push(report);
        crate::config::atomic_write_private(&output, &serde_json::to_vec_pretty(&reports).unwrap())
            .unwrap();
    }
    assert!(reports.iter().all(|r| r["comparisons"]
        .as_array()
        .unwrap()
        .iter()
        .all(|row| row["falsePositive"] != true && row["selectionMismatch"] != true)));
}

/// Opt-in read-only inventory audit. Never write message bodies or titles to reports.
#[test]
#[ignore = "read-only TRAE native bridge audit; requires existing grants and connected clients"]
fn inspect_trae_native_short_selections_without_content() {
    use crate::services::trae_bridge::shared::{Client, Edition};
    let output = PathBuf::from(std::env::var_os("VARY_SHORT_TRAE_AUDIT_OUTPUT").unwrap());
    let mut reports = Vec::new();
    for agent in [Agent::Trae, Agent::TraeIntl] {
        let client = Client(Edition::parse(agent.gateway_id()).unwrap());
        let inventory = match client.history(None) {
            Ok(value) => value,
            Err(_) => {
                reports.push(json!({"agent":agent.gateway_id(),"nativeConnected":false}));
                continue;
            }
        };
        let mut transcripts = Vec::new();
        let mut expected = HashMap::new();
        for session in inventory["sessions"].as_array().unwrap() {
            let id = session["id"].as_str().unwrap();
            if let Ok(value) = client.history(Some(id)) {
                let count = (value["complete"] == true).then(|| {
                    value["messages"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter(|m| m["role"] == "user")
                        .count()
                });
                expected.insert(id.to_owned(), count);
                transcripts.push((id.to_owned(), value));
            }
        }
        sources::readonly::trae_fixtures::with(agent, inventory, transcripts, || {
            let page = list(agent, 0, None).unwrap();
            let scan = trash::short_selection(
                agent,
                page.rows
                    .iter()
                    .filter(|r| r.trashable)
                    .map(|r| r.reference.clone())
                    .collect(),
            )
            .unwrap();
            let picked = serde_json::to_value(scan).unwrap();
            let keys = picked["matches"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["key"].as_str().unwrap())
                .collect::<HashSet<_>>();
            let mut checked = 0;
            for row in &page.rows {
                if let Some(Some(count)) = expected.get(&row.native_id) {
                    assert_eq!(keys.contains(row.reference.key.as_str()), *count < 2);
                    checked += 1;
                }
            }
            reports.push(json!({"agent":agent.gateway_id(),"nativeConnected":true,"rows":page.rows.len(),"verifiedNative":checked,"selected":keys.len(),"skipped":picked["skippedUnverified"],"partial":page.partial}));
        });
    }
    crate::config::atomic_write_private(&output, &serde_json::to_vec_pretty(&reports).unwrap())
        .unwrap();
    for report in reports {
        eprintln!("{report}");
    }
}

/// Opt-in read-only inventory audit. Never write message bodies or titles to reports.
#[test]
#[ignore = "requires user-authorized local native history and an output path"]
fn inspect_all_granted_history_bodies_and_usage() {
    let output = PathBuf::from(std::env::var_os("VARY_HISTORY_AUDIT_OUTPUT").unwrap());
    assert!(output.is_absolute());
    let mut reports = Vec::new();
    for agent in Agent::ALL {
        let mut entries = Vec::new();
        let mut offset = 0;
        let mut partial = false;
        let mut list_error = None;
        loop {
            let page = match list(agent, offset, None) {
                Ok(page) => page,
                Err(error) => {
                    list_error = Some(error);
                    break;
                }
            };
            partial |= page.partial;
            for row in page.rows {
                let mut cursor = 0;
                let mut messages = 0;
                let mut visible = 0;
                let mut user = 0;
                let mut assistant = 0;
                let mut complete = false;
                let mut error = None;
                loop {
                    match detail(
                        Reference {
                            agent,
                            key: row.reference.key.clone(),
                        },
                        cursor,
                    ) {
                        Ok(page) => {
                            complete = page.complete;
                            for message in page.messages {
                                messages += 1;
                                if !message.text.trim().is_empty() || message.images > 0 {
                                    visible += 1;
                                    user += usize::from(message.role == "user");
                                    assistant += usize::from(message.role == "assistant");
                                }
                            }
                            match page.next {
                                Some(next) if next > cursor => cursor = next,
                                Some(_) => {
                                    error = Some("nonAdvancingPage");
                                    break;
                                }
                                None => break,
                            }
                        }
                        Err(reason) => {
                            error = Some(reason);
                            break;
                        }
                    }
                }
                entries.push(json!({"key":row.reference.key,"messages":messages,"visible":visible,"users":user,"assistants":assistant,"complete":complete,"error":error,"nativeUsd":row.cost_usd.is_some(),"nativeCredits":row.cost_credits.is_some(),"nativeTokens":!usage::HistoryMetrics::native(&row.native_usage).is_empty()}));
            }
            reports.push(json!({"agent":agent.gateway_id(),"rows":entries,"partial":partial,"listError":list_error}));
            crate::config::atomic_write_private(
                &output,
                &serde_json::to_vec_pretty(&reports).unwrap(),
            )
            .unwrap();
            let saved = reports.pop().unwrap();
            entries = serde_json::from_value(saved["rows"].clone()).unwrap();
            match page.next {
                Some(next) if next > offset => offset = next,
                Some(_) => {
                    list_error = Some("nonAdvancingPage");
                    break;
                }
                None => break,
            }
        }
        eprintln!(
            "History audit {}: rows={} body_failures={} partial={} list_error={:?}",
            agent.gateway_id(),
            entries.len(),
            entries
                .iter()
                .filter(|r| r["visible"] == 0 || !r["error"].is_null())
                .count(),
            partial,
            list_error
        );
        reports.push(json!({"agent":agent.gateway_id(),"rows":entries,"partial":partial,"listError":list_error}));
        crate::config::atomic_write_private(&output, &serde_json::to_vec_pretty(&reports).unwrap())
            .unwrap();
    }
}

#[test]
#[ignore = "requires a private prior inventory report and explicit local history consent"]
fn inspect_history_body_failures_without_content() {
    let input = PathBuf::from(std::env::var_os("VARY_HISTORY_AUDIT_OUTPUT").unwrap());
    let audit: serde_json::Value = serde_json::from_slice(&std::fs::read(&input).unwrap()).unwrap();
    let mut failures = vec![];
    for source in audit.as_array().unwrap() {
        let agent = Agent::ALL
            .into_iter()
            .find(|a| a.gateway_id() == source["agent"].as_str().unwrap())
            .unwrap();
        let Ok(grant) = Grant::acquire(agent) else {
            continue;
        };
        for row in source["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["visible"] == 0 || !r["error"].is_null())
        {
            let reference = Reference {
                agent,
                key: row["key"].as_str().unwrap().into(),
            };
            let mut found = None;
            for root in std::iter::once(&grant.root).chain(&grant.additional_roots) {
                let home = store(root).unwrap();
                let Ok(file) = locate(&home, root, &reference) else {
                    continue;
                };
                let loaded = load_snapshot(agent, root, &home, &file, None);
                let mut types = std::collections::BTreeMap::<String, usize>::new();
                if let Ok((bytes, _)) = read(&home, &file.path, MAX_BYTES) {
                    for line in bytes.split(|b| *b == b'\n') {
                        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(line) {
                            let kind = v["type"].as_str().unwrap_or("untyped");
                            if kind.len() < 64
                                && kind
                                    .chars()
                                    .all(|c| c.is_ascii_alphanumeric() || "_/-".contains(c))
                            {
                                *types.entry(kind.into()).or_default() += 1;
                            }
                        }
                    }
                }
                found = Some(
                    json!({"agent":agent.gateway_id(),"key":reference.key,"bytes":home.symlink_metadata(&file.path).ok().map(|m|m.len()),"packed":compression::packed(&file.path),"recordTypes":types,"parsed":loaded.as_ref().ok().map(|(p,_)|json!({"turns":p.turns.len(),"records":p.records,"complete":p.complete})),"error":loaded.err()}),
                );
                break;
            }
            failures.push(found.unwrap_or_else(
                || json!({"agent":agent.gateway_id(),"key":reference.key,"error":"notLocated"}),
            ));
        }
    }
    let output = input.with_file_name("vary-native-history-body-failures.json");
    crate::config::atomic_write_private(&output, &serde_json::to_vec_pretty(&failures).unwrap())
        .unwrap();
    eprintln!(
        "Classified {} body failures without message content",
        failures.len()
    );
}

#[test]
#[ignore = "reads existing signed-in native history with existing grants and consent only"]
fn inspect_desktop_history_fallbacks_without_content() {
    use rusqlite::{Connection, OpenFlags};
    use std::sync::{atomic::AtomicU64, Arc, Mutex};
    let input = PathBuf::from(std::env::var_os("VARY_HISTORY_AUDIT_OUTPUT").unwrap());
    let audit: serde_json::Value = serde_json::from_slice(&std::fs::read(&input).unwrap()).unwrap();
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let db = Arc::new(crate::database::Database {
        conn: Mutex::new(
            Connection::open_with_flags(
                crate::config::get_app_config_dir().join("varyai.db"),
                flags,
            )
            .unwrap(),
        ),
        extension_conn: None,
        routing_generation: AtomicU64::new(0),
    });
    let mut results = vec![];
    for source in audit.as_array().unwrap() {
        let Some(agent) = Agent::ALL
            .into_iter()
            .find(|a| a.gateway_id() == source["agent"].as_str().unwrap())
        else {
            continue;
        };
        if !matches!(agent, Agent::DoubaoWork | Agent::Trae | Agent::TraeIntl) {
            continue;
        }
        let Ok(grant) = Grant::acquire(agent) else {
            continue;
        };
        if matches!(agent, Agent::Trae | Agent::TraeIntl) {
            use crate::services::trae_bridge::shared::{Client, Edition};
            let client = Client(Edition::parse(agent.gateway_id()).unwrap());
            let inventory = client.history(None).unwrap();
            for session in inventory["sessions"].as_array().unwrap() {
                let id = session["id"].as_str().unwrap();
                let page = client.history(Some(id));
                let count = page
                    .as_ref()
                    .ok()
                    .and_then(|p| p["messages"].as_array())
                    .map_or(0, |messages| {
                        messages
                            .iter()
                            .filter(|m| m["text"].as_str().is_some_and(|s| !s.trim().is_empty()))
                            .count()
                    });
                results.push(json!({"agent":agent.gateway_id(),"key":digest(id.as_bytes()),"visible":count,"complete":page.as_ref().is_ok_and(|p|p["complete"]==true),"error":page.err().map(|_|"nativeBridgeUnavailable")}));
            }
            crate::config::atomic_write_private(
                &input.with_file_name("vary-native-history-desktop-fallbacks.json"),
                &serde_json::to_vec_pretty(&results).unwrap(),
            )
            .unwrap();
            continue;
        }
        let home = store(&grant.root).unwrap();
        // Restarting a native client can change its source-path reference. Use
        // the current list rather than treating a stale audit key as data loss.
        let mut current = vec![];
        let mut offset = 0;
        loop {
            let page = list(agent, offset, None).unwrap();
            current.extend(page.rows);
            match page.next {
                Some(next) if next > offset => offset = next,
                _ => break,
            }
        }
        for row in current {
            let reference = row.reference;
            let file = locate(&home, &grant.root, &reference).unwrap();
            let mut count = 0;
            let mut complete = false;
            let mut error = None;
            if agent == Agent::DoubaoWork {
                let mut cursor = None;
                for _ in 0..1000 {
                    let page = tauri::async_runtime::block_on(doubao_account::read(
                        reference.clone(),
                        cursor.clone(),
                        db.clone(),
                    ));
                    match page {
                        Ok(page) => {
                            let page = serde_json::to_value(page).unwrap();
                            count += page["messages"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .filter(|m| {
                                    m["text"].as_str().is_some_and(|s| !s.trim().is_empty())
                                        || m["images"].as_u64().unwrap_or(0) > 0
                                })
                                .count();
                            complete = page["complete"] == true;
                            match page["next"].as_str() {
                                Some(next) if cursor.as_deref() != Some(next) => {
                                    cursor = Some(next.into())
                                }
                                Some(_) => {
                                    error = Some("nonAdvancingPage");
                                    break;
                                }
                                None => break,
                            }
                        }
                        Err(reason) => {
                            error = Some(reason);
                            break;
                        }
                    }
                }
            } else {
                use crate::services::trae_bridge::shared::{Client, Edition};
                match Client(Edition::parse(agent.gateway_id()).unwrap()).history(Some(&file.id)) {
                    Ok(page) => {
                        count = page["messages"].as_array().map_or(0, |messages| {
                            messages
                                .iter()
                                .filter(|m| {
                                    m["text"].as_str().is_some_and(|s| !s.trim().is_empty())
                                })
                                .count()
                        });
                        complete = page["complete"] == true;
                    }
                    Err(_) => error = Some("nativeBridgeUnavailable"),
                }
            }
            results.push(json!({"agent":agent.gateway_id(),"key":reference.key,"visible":count,"complete":complete,"error":error}));
            crate::config::atomic_write_private(
                &input.with_file_name("vary-native-history-desktop-fallbacks.json"),
                &serde_json::to_vec_pretty(&results).unwrap(),
            )
            .unwrap();
        }
    }
    eprintln!(
        "Desktop fallback audit: {} sessions, {} readable",
        results.len(),
        results
            .iter()
            .filter(|r| r["visible"].as_u64().unwrap_or(0) > 0)
            .count()
    );
}

#[test]
#[ignore = "read-only native continuation audit; requires existing user grants"]
fn inspect_native_continuation_entrypoints_without_content() {
    let output = PathBuf::from(std::env::var_os("VARY_CONTINUATION_AUDIT_OUTPUT").unwrap());
    let mut report = vec![];
    for agent in Agent::ALL {
        let mut offset = 0;
        let mut selected = None;
        let mut list_error = None;
        loop {
            let page = match list(agent, offset, None) {
                Ok(page) => page,
                Err(error) => {
                    list_error = Some(error);
                    break;
                }
            };
            for row in page.rows {
                let d = match detail(row.reference.clone(), 0) {
                    Ok(d) => d,
                    Err(_) => continue,
                };
                if selected.is_none() || (d.original_scope.is_some() && !d.messages.is_empty()) {
                    let target = handoff::Target::for_source(agent);
                    let result = target.and_then(|target| {
                        d.original_scope.as_ref().map(|scope| {
                            action(Action {
                                reference: row.reference.clone(),
                                revision: d
                                    .continuation_revision
                                    .clone()
                                    .unwrap_or_else(|| d.revision.clone()),
                                target,
                                target_scope: scope.clone(),
                                open: false,
                                desktop: false,
                                allow_partial: false,
                                terminal: None,
                            })
                        })
                    });
                    selected = Some(
                        json!({"key":row.reference.key,"messages":d.messages.len(),"complete":d.complete,"originalScope":d.original_scope.is_some(),"commandPreview":d.command_preview.is_some(),"desktop":d.desktop_available,"terminals":d.terminals,"targets":d.targets,"originalCommand":result.map(|r|r.map(|receipt|!receipt.command.is_empty()).map_err(str::to_owned)),"unavailable":d.handoff_unavailable}),
                    );
                    if d.original_scope.is_some() && !d.messages.is_empty() {
                        break;
                    }
                }
            }
            if selected
                .as_ref()
                .is_some_and(|s| s["originalScope"] == true)
                || handoff::Target::for_source(agent).is_none()
            {
                break;
            }
            match page.next {
                Some(next) if next > offset => offset = next,
                _ => break,
            }
        }
        report.push(json!({"agent":agent.gateway_id(),"listedError":list_error,"entry":selected}));
        crate::config::atomic_write_private(&output, &serde_json::to_vec_pretty(&report).unwrap())
            .unwrap();
    }
}
