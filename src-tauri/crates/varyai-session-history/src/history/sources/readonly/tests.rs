use super::*;
use std::fs;
mod reply_media;
mod steps;
mod user_images;

fn fixture(root: &Path, path: &str, bytes: impl AsRef<[u8]>) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

#[test]
fn openclaw_cards_read_reported_costs_and_native_tokens_without_changing_the_journal() {
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let path = "agents/main/sessions/fixture.jsonl";
    let rows = [
        json!({"type":"session","id":"fixture"}),
        json!({"type":"message","id":"user","message":{"role":"user","usage":{"cost":{"total":9}}}}),
        json!({"type":"message","id":"reply","message":{"role":"assistant","model":"fixture-model","usage":{"input":8,"output":3,"cacheRead":2,"cacheWrite":1,"cost":{"total":0.0012}}}}),
    ];
    let text = rows
        .iter()
        .chain(std::iter::once(&rows[2]))
        .map(|r| format!("{r}\n"))
        .collect::<String>();
    fixture(root, path, &text);
    let page = list_page(
        Agent::Openclaw,
        0,
        &[(root, store(root).unwrap())],
        &Default::default(),
        None,
    )
    .unwrap();
    assert_eq!(page.rows[0].cost_usd.as_deref(), Some("0.0012"));
    assert_eq!(page.rows[0].native_usage["fixture-model"].input_tokens, 8);
    assert_eq!(
        page.rows[0].native_usage["fixture-model"].cache_read_tokens,
        2
    );
    assert_eq!(fs::read_to_string(root.join(path)).unwrap(), text);
    let (files, _) = entries(Agent::Openclaw, root, &store(root).unwrap()).unwrap();
    let file = &files[0];
    let home = store(root).unwrap();
    let mut budget = 1;
    assert!(openclaw_card_usage(root, &home, file, &mut budget).is_none());
    for invalid in [
        text.replace("\"id\":\"fixture\"", "\"id\":\"another\""),
        format!("{text}{{\"type\":\"session\",\"id\":\"another\"}}\n"),
        format!("{text}{{\"type\":\"message\",\"sessionId\":\"another\"}}\n"),
        format!("{text}malformed\n"),
    ] {
        fixture(root, path, invalid);
        let mut budget = MAX_BYTES;
        assert!(openclaw_card_usage(root, &home, file, &mut budget).is_none());
    }
    fixture(root, path, &text);
    use std::io::Write;
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gzip.write_all(text.as_bytes()).unwrap();
    let compressed = gzip.finish().unwrap();
    fs::remove_file(root.join(path)).unwrap();
    fixture(root, &format!("{path}.gz"), &compressed);
    let page = list_page(
        Agent::Openclaw,
        0,
        &[(root, store(root).unwrap())],
        &Default::default(),
        None,
    )
    .unwrap();
    assert_eq!(page.rows[0].cost_usd.as_deref(), Some("0.0012"));
    assert_eq!(
        fs::read(root.join(format!("{path}.gz"))).unwrap(),
        compressed
    );
}

#[test]
fn native_files_validate_identity_and_never_follow_sibling_paths() {
    let cases = [
        (Agent::Openclaw, "agents/main/sessions/one.jsonl",
         "{\"type\":\"session\",\"id\":\"one\",\"cwd\":\"/project\"}\n{\"type\":\"message\",\"message\":{\"role\":\"user\",\"content\":\"Hello\"}}\n"),
        (Agent::Gemini, "tmp/project/chats/session-a.json",
         "{\"sessionId\":\"one\",\"messages\":[{\"type\":\"user\",\"content\":[{\"text\":\"Hello\"}]}]}"),
        (Agent::Hermes, "sessions/one.jsonl",
         "{\"type\":\"session\",\"id\":\"one\",\"title\":\"Fixture\"}\n{\"role\":\"user\",\"content\":\"Hello\"}\n"),
        (Agent::DeepseekHarness, "sessions/work/session-one/session.v4.jsonl",
         "{\"type\":\"session\",\"id\":\"session-one\",\"version\":4}\n{\"type\":\"user/message\",\"data\":{\"content\":\"Hello\"}}\n"),
        (Agent::Qoder, "projects/work/transcript/one.jsonl",
         "{\"type\":\"session_meta\",\"sessionId\":\"one\"}\n{\"type\":\"user\",\"sessionId\":\"one\",\"message\":{\"role\":\"user\",\"content\":\"Hello\"}}\n"),
    ];
    for (agent, path, bytes) in cases {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fixture(&root, path, bytes);
        let home = store(&root).unwrap();
        let (mut rows, partial) = entries(agent, &root, &home).unwrap();
        assert!(!partial);
        assert_eq!(rows.len(), 1);
        let mut row = rows.pop().unwrap();
        assert!(row.summary.is_some());
        let (parsed, rev) = load(agent, &root, &home, &row, None).unwrap();
        assert_eq!(parsed.turns.len(), 1);
        if agent != Agent::Openclaw {
            assert!(parsed.is_short(), "{agent:?}");
        }
        assert_eq!(parsed.turns[0].text, "Hello");
        assert_eq!(rev.len(), 64);
        use std::io::Write;
        let suffix = if agent == Agent::DeepseekHarness {
            "zstd"
        } else {
            "gz"
        };
        let packed_path = format!("{path}.{suffix}");
        let compressed = if suffix == "zstd" {
            zstd::stream::encode_all(bytes.as_bytes(), 1).unwrap()
        } else {
            let mut writer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            writer.write_all(bytes.as_bytes()).unwrap();
            writer.finish().unwrap()
        };
        fs::remove_file(root.join(path)).unwrap();
        fixture(&root, &packed_path, &compressed);
        let (packed, partial) = entries(agent, &root, &home).unwrap();
        assert!(!partial, "{agent:?}");
        assert_eq!(packed.len(), 1, "{agent:?}");
        let (parsed, _) = load(agent, &root, &home, &packed[0], None).unwrap();
        assert_eq!(parsed.turns[0].text, "Hello", "{agent:?}");
        assert_eq!(fs::read(root.join(packed_path)).unwrap(), compressed);
        fixture(&root, path, bytes);
        let sibling = tempfile::tempdir().unwrap();
        fixture(sibling.path(), path, bytes);
        assert!(load(
            agent,
            sibling.path(),
            &store(sibling.path()).unwrap(),
            &row,
            None
        )
        .is_err());
        row.path = PathBuf::from("../other/file.jsonl");
        assert!(load(agent, &root, &home, &row, None).is_err());
        assert_eq!(fs::read(root.join(path)).unwrap(), bytes.as_bytes());
    }
}

#[test]
fn sqlite_rows_have_separate_refs_and_edition_scoped_metadata_only_detail() {
    for agent in [Agent::Workbuddy, Agent::WorkbuddyAi, Agent::Zcode] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let name = if agent == Agent::Zcode {
            "tasks-index.sqlite"
        } else {
            "workbuddy.db"
        };
        let path = root.join(name);
        let db = rusqlite::Connection::open(&path).unwrap();
        let sql = if agent == Agent::Zcode {
            "CREATE TABLE hosts(host_id,kind); INSERT INTO hosts VALUES (1,'local'),(2,'remote');
             CREATE TABLE tasks(task_id,title,host_id,deleted,cli_deleted,model);
             INSERT INTO tasks VALUES ('sess_a','First',1,0,0,'Fixture · Provider'),('sess_b','Second',1,0,0,NULL),('sess_c','Remote',2,0,0,'wrong');"
        } else {
            "CREATE TABLE sessions(id,title,custom_title,deleted_at,model);
             INSERT INTO sessions VALUES ('a','Default','First',NULL,'Fixture · Provider'),('b','Second',NULL,NULL,NULL),('c','Gone',NULL,1,'wrong');"
        };
        db.execute_batch(sql).unwrap();
        drop(db);
        let before = fs::read(&path).unwrap();
        let home = store(&root).unwrap();
        let (rows, partial) = entries(agent, &root, &home).unwrap();
        assert!(!partial);
        assert_eq!(rows.len(), 2);
        assert_ne!(rows[0].key, rows[1].key);
        let row = rows.iter().find(|r| r.id == "a").unwrap();
        assert_eq!(row.summary.as_ref().unwrap().0.as_deref(), Some("First"));
        assert_eq!(row.model.as_deref(), Some("Fixture · Provider"));
        let (parsed, _) = load(agent, &root, &home, row, None).unwrap();
        assert!(!parsed.complete && parsed.turns.is_empty());
        assert_eq!(
            parsed.turn_count(),
            None,
            "{agent:?} index is not a transcript"
        );
        assert!(load(agent, &root, &home, row, Some(false)).is_err());
        if agent == Agent::Workbuddy {
            assert!(load(Agent::WorkbuddyAi, &root, &home, row, None).is_err());
        }
        assert_eq!(fs::read(path).unwrap(), before);
        assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    }
}

#[test]
fn desktop_lists_code_and_cowork_metadata_without_using_config_or_audit_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_owned();
    let home = store(&root).unwrap();
    let base = "claude-code-sessions/acct/org";
    fixture(
        &root,
        &format!("{base}/local_a.json"),
        r#"{"sessionId":"local_a","cliSessionId":"cli-a","title":"Code title","cwd":"/demo","model":"sonnet","lastActivityAt":1722000000123,"isArchived":true}"#,
    );
    fixture(
        &root,
        &format!("{base}/local_b.json"),
        r#"{"sessionId":"local_wrong","title":"Foreign title"}"#,
    );
    fixture(
        &root,
        &format!("{base}/scheduled-tasks.json"),
        r#"{"title":"Not a chat"}"#,
    );
    fixture(
        &root,
        "local-agent-mode-sessions/acct/org/local_c.json",
        r#"{"sessionId":"local_c","title":"Cowork title","initialMessage":"My question","promptAppendSnapshot":"private instruction"}"#,
    );
    let (rows, partial) = entries(Agent::ClaudeDesktop, &root, &home).unwrap();
    assert!(partial);
    assert_eq!(rows.len(), 2);
    let code = rows.iter().find(|f| f.id == "cli-a").unwrap();
    assert_eq!(
        code.summary.clone().unwrap(),
        (Some("Code title".into()), Some("/demo".into()))
    );
    assert_eq!(code.model.as_deref(), Some("sonnet"));
    assert_eq!(code.modified, 1722000000);
    let cowork = rows
        .iter()
        .find(|f| f.path.ends_with("local_c.json"))
        .unwrap();
    let (detail, _) = load(Agent::ClaudeDesktop, &root, &home, cowork, None).unwrap();
    assert_eq!(detail.turns.len(), 1);
    assert_eq!(detail.turns[0].text, "My question");
    assert!(!detail.complete);
}

#[test]
fn visual_results_cowork_reads_only_the_linked_sessions_presented_outputs() {
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let local = "45e50000-0000-4000-8000-000000000001";
    let cli = "10000000-0000-4000-8000-000000000002";
    let base = "local-agent-mode-sessions/acct/org";
    let session = root.join(base).join("45e50000");
    let output = session.join("outputs/result.svg");
    let other = root.join(base).join("another/outputs/result.svg");
    fixture(
        &session,
        "outputs/forest scene.svg",
        r#"<svg><rect width="8" height="4"/></svg>"#,
    );
    for path in [&output, &other] {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, r#"<svg viewBox="0 0 10 10"><circle r="3"/></svg>"#).unwrap();
    }
    fixture(
        &root,
        &format!("{base}/local_{local}.json"),
        json!({"sessionId":format!("local_{local}"),"cliSessionId":cli}).to_string(),
    );
    let journal = [
        json!({"sessionId":cli,"type":"user","uuid":"u","message":{"role":"user","content":"Draw"}}),
        json!({"sessionId":cli,"type":"assistant","uuid":"a","parentUuid":"u","message":{"role":"assistant","content":[
            {"type":"tool_use","name":"mcp__cowork__present_files","id":"p","input":{"files":[
                {"file_path":output},{"file_path":other},{"file_path":"forest scene.svg"},
                {"file_path":Path::new("..").join(base).join("45e50000/outputs/result.svg")},
                {"file_path":"../result.svg"},{"file_path":"sub/result.svg"},
                {"file_path":r"..\result.svg"},{"file_path":"result.svg:extra.svg"},
                {"file_path":"result.svg/"},{"file_path":"ignored.txt"}
            ]}},
            {"type":"tool_use","name":"mcp__cowork__present_files","id":"failed","input":{"files":[{"file_path":"result.svg"}]}}
        ]}}),
        json!({"sessionId":cli,"type":"user","uuid":"r","parentUuid":"a","message":{"role":"user","content":[
            {"type":"tool_result","tool_use_id":"p","content":"ok"},
            {"type":"tool_result","tool_use_id":"failed","is_error":true}
        ]}}),
        json!({"sessionId":cli,"type":"assistant","uuid":"z","parentUuid":"r","message":{"role":"assistant","content":"Done"}}),
    ].map(|v|v.to_string()).join("\n");
    fixture(
        &session,
        &format!(".claude/projects/project/{cli}.jsonl"),
        journal,
    );
    let (rows, _) = entries(Agent::ClaudeDesktop, &root, &home).unwrap();
    let parsed = load(Agent::ClaudeDesktop, &root, &home, &rows[0], None)
        .unwrap()
        .0;
    let primary = root.join("primary");
    fs::create_dir(&primary).unwrap();
    let roots = images::session_roots(&root, &primary, std::slice::from_ref(&root));
    let messages = images::messages(parsed.turns.into_iter(), &roots);
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[1].images, 2);
    assert_eq!(messages[1].image_urls.len(), 2);
    assert!(svg::valid_svg_data_url(&messages[1].image_urls[0]));
    assert!(svg::valid_svg_data_url(&messages[1].image_urls[1]));
    assert_ne!(messages[1].image_urls[0], messages[1].image_urls[1]);
    assert_eq!(messages[2].text, "Done");
}

#[test]
fn cowork_reads_assistant_replies_from_short_session_directories() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = store(root).unwrap();
    let local = "45e50000-0000-4000-8000-000000000001";
    let cli = "10000000-0000-4000-8000-000000000002";
    let base = "local-agent-mode-sessions/acct/org";
    fixture(root, &format!("{base}/local_{local}.json"),
        serde_json::json!({"sessionId":format!("local_{local}"),"cliSessionId":cli,"initialMessage":"Question"}).to_string());
    fixture(root, &format!("{base}/45e50000/.claude/projects/project/{cli}.jsonl"),
        ["user","assistant"].iter().enumerate().map(|(i,role)| serde_json::json!({"sessionId":cli,"type":role,"uuid":i.to_string(),"parentUuid":if i==0 {None} else {Some("0")},"message":{"role":role,"content":role}}).to_string()).collect::<Vec<_>>().join("\n"));
    let (rows, _) = entries(Agent::ClaudeDesktop, root, &home).unwrap();
    assert_eq!(rows.len(), 1);
    let detail = load(Agent::ClaudeDesktop, root, &home, &rows[0], None)
        .unwrap()
        .0;
    assert_eq!(
        detail
            .turns
            .iter()
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>(),
        ["user", "assistant"]
    );
}

#[test]
fn cowork_usage_reads_only_the_exact_linked_transcript() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = store(root).unwrap();
    let local = "45e50000-0000-4000-8000-000000000001";
    let cli = "10000000-0000-4000-8000-000000000002";
    let base = "local-agent-mode-sessions/acct/org";
    fixture(
        root,
        &format!("{base}/local_{local}.json"),
        serde_json::json!({"sessionId":format!("local_{local}"),"cliSessionId":cli}).to_string(),
    );
    fixture(root, &format!("{base}/45e50000/.claude/projects/project/{cli}.jsonl"), serde_json::json!({"sessionId":cli,"type":"assistant","message":{"id":"reply","model":"fixture","usage":{"input_tokens":8,"output_tokens":3,"cache_read_input_tokens":2}}}).to_string());
    let (rows, _) = entries(Agent::ClaudeDesktop, root, &home).unwrap();
    let mut budget = MAX_BYTES;
    let tokens = standard_card_usage(Agent::ClaudeDesktop, &home, &rows[0], &mut budget).unwrap();
    assert_eq!(tokens["fixture"].input_tokens, 8);
    assert_eq!(tokens["fixture"].output_tokens, 3);
    assert_eq!(tokens["fixture"].cache_read_tokens, 2);
    assert!(standard_card_usage(Agent::ClaudeDesktop, &home, &rows[0], &mut 1).is_none());
}

#[test]
fn cowork_uses_embedded_projects_and_workbuddy_files_supersede_index_metadata() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let embedded = "local-agent-mode-sessions/acct/org/local_fixture/.claude/projects/p/one.jsonl";
    let text="{\"type\":\"user\",\"uuid\":\"msg\",\"parentUuid\":null,\"sessionId\":\"one\",\"entrypoint\":\"local-agent\",\"message\":{\"role\":\"user\",\"content\":\"Cowork text\"}}\n";
    fixture(&root, embedded, text);
    fixture(
        &root,
        "local-agent-mode-sessions/acct/org/local_fixture.json",
        r#"{"sessionId":"local_fixture","cliSessionId":"one","title":"Cowork title","model":"Desktop · Provider"}"#,
    );
    fixture(
        &root,
        "local-agent-mode-sessions/acct/org/local_fixture/audit.jsonl",
        text,
    );
    let (rows, _) = entries(Agent::ClaudeDesktop, &root, &home).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].model.as_deref(), Some("Desktop · Provider"));
    assert_eq!(
        rows[0].summary.as_ref().unwrap().0.as_deref(),
        Some("Cowork title")
    );
    assert_eq!(
        load(Agent::ClaudeDesktop, &root, &home, &rows[0], None)
            .unwrap()
            .0
            .turns[0]
            .text,
        "Cowork text"
    );
    assert!(recycle_eligible(Agent::ClaudeDesktop, &rows[0].path));
    compression::pack_fixture(&root.join(embedded));
    compression::pack_fixture(&root.join("local-agent-mode-sessions/acct/org/local_fixture.json"));
    let (packed, partial) = entries(Agent::ClaudeDesktop, &root, &home).unwrap();
    assert!(!partial);
    assert_eq!(packed.len(), 1);
    assert_eq!(packed[0].model.as_deref(), Some("Desktop · Provider"));
    assert_eq!(
        load(Agent::ClaudeDesktop, &root, &home, &packed[0], None)
            .unwrap()
            .0
            .turns[0]
            .text,
        "Cowork text"
    );

    let db = rusqlite::Connection::open(root.join("workbuddy.db")).unwrap();
    db.execute_batch("CREATE TABLE sessions(id,title,custom_title,deleted_at); INSERT INTO sessions VALUES ('one','DB title',NULL,NULL),('two','DB only',NULL,NULL);").unwrap();
    drop(db);
    fixture(&root,"projects/p/one.jsonl","{\"type\":\"message\",\"sessionId\":\"one\",\"role\":\"user\",\"content\":[{\"type\":\"input_text\",\"text\":\"Buddy text\"}]}\n");
    let db = rusqlite::Connection::open(root.join("workbuddy.db")).unwrap();
    db.execute(
        "INSERT INTO sessions VALUES ('removed','Deleted',NULL,1)",
        [],
    )
    .unwrap();
    drop(db);
    fixture(
        &root,
        "projects/p/removed.jsonl",
        r#"{"type":"message","sessionId":"removed","role":"user","content":"Removed"}"#,
    );
    compression::pack_fixture(&root.join("projects/p/one.jsonl"));
    compression::pack_fixture(&root.join("projects/p/removed.jsonl"));
    for a in [Agent::Workbuddy, Agent::WorkbuddyAi] {
        let (rows, _) = entries(a, &root, &home).unwrap();
        assert_eq!(rows.len(), 2);
        let row = rows.iter().find(|r| r.id == "one").unwrap();
        assert_eq!(row.summary.as_ref().unwrap().0.as_deref(), Some("DB title"));
        assert!(recycle_eligible(a, &row.path));
        assert!(load(a, &root, &home, row, None).unwrap().0.is_short());
        assert_eq!(
            load(a, &root, &home, row, None).unwrap().0.turns[0].text,
            "Buddy text"
        );
        assert!(recycle_eligible(
            a,
            &rows.iter().find(|r| r.id == "two").unwrap().path
        ));
    }
}

#[test]
fn workbuddy_history_uses_conversation_time_and_skips_metadata_only_journals() {
    for agent in [Agent::Workbuddy, Agent::WorkbuddyAi] {
        let tmp = tempfile::tempdir().unwrap();
        let root = &tmp.path().canonicalize().unwrap();
        let db = rusqlite::Connection::open(root.join("workbuddy.db")).unwrap();
        db.execute_batch("CREATE TABLE sessions(id,title,custom_title,deleted_at,created_at,updated_at,last_activity_at);
            INSERT INTO sessions VALUES
            ('index','Indexed',NULL,-1,1700000100000,1900000000000,0),
            ('unknown','Unknown time',NULL,-1,NULL,1900000000000,'bad timestamp'),
            ('active','Last activity',NULL,-1,1700000000000,1900000000000,'2023-11-14T22:15:50Z'),
            ('empty','Empty',NULL,-1,1700000300000,1900000000000,NULL),
            ('zero',NULL,NULL,-1,1700000330000,1900000000000,NULL),
            ('packed-zero',NULL,NULL,-1,1700000340000,1900000000000,NULL),
            ('used','Used',NULL,-1,1700000000000,1900000000000,1700000200000);")
            .unwrap();
        drop(db);
        fixture(root, "projects/p/zero.jsonl", "");
        fixture(root, "projects/p/packed-zero.jsonl", "");
        compression::pack_fixture(&root.join("projects/p/packed-zero.jsonl"));
        fixture(
            root,
            "projects/p/empty.jsonl",
            r#"{"type":"session-meta","sessionId":"empty"}
{"type":"ai-title","sessionId":"empty","aiTitle":"Empty"}"#,
        );
        fixture(
            root,
            "projects/p/used.jsonl",
            r#"{"type":"message","role":"user","sessionId":"used","content":"Synthetic conversation","timestamp":1700000200000}
{"type":"context-usage","sessionId":"used","timestamp":1900000000000}"#,
        );
        let list = || {
            list_page(
                agent,
                0,
                &[(root, store(root).unwrap())],
                &Default::default(),
                None,
            )
            .unwrap()
            .rows
            .into_iter()
            .map(|row| (row.native_id, row.updated))
            .collect::<Vec<_>>()
        };
        let expected = [
            ("used", 1700000200),
            ("active", 1700000150),
            ("index", 1700000100),
            ("unknown", 0),
        ]
        .map(|(id, time)| (id.to_owned(), time));
        assert_eq!(list(), expected);
        rusqlite::Connection::open(root.join("workbuddy.db"))
            .unwrap()
            .execute("UPDATE sessions SET updated_at=1950000000000", [])
            .unwrap();
        assert_eq!(list(), expected);

        let search = HistorySearch {
            text: "empty".into(),
            project: None,
        };
        assert!(list_page(
            agent,
            0,
            &[(root, store(root).unwrap())],
            &Default::default(),
            Some(&search)
        )
        .unwrap()
        .rows
        .is_empty());

        fixture(
            root,
            "projects/p/partial.jsonl",
            r#"{"type":"session-meta","sessionId":"partial"}
{"type":"message"#,
        );
        rusqlite::Connection::open(root.join("workbuddy.db"))
            .unwrap()
            .execute(
                "INSERT INTO sessions VALUES ('partial','Partial',NULL,-1,NULL,NULL,NULL)",
                [],
            )
            .unwrap();
        fixture(
            root,
            "projects/p/attachment.jsonl",
            r#"{"type":"message","role":"user","sessionId":"attachment","timestamp":"1700000350","content":[{"type":"input_image","image_url":"data:image/png;base64,iVBORw0KGgo="}]}"#,
        );
        let rows = list();
        assert!(rows.contains(&("partial".into(), 0)));
        assert_eq!(rows[0], ("attachment".into(), 1700000350));
        fixture(
            root,
            "projects/p/empty.jsonl",
            r#"{"type":"session-meta","sessionId":"empty"}
{"type":"message","role":"user","sessionId":"empty","content":"First prompt","timestamp":1700000400000}"#,
        );
        assert_eq!(list()[0], ("empty".into(), 1700000400));
    }
}

#[test]
fn workbuddy_native_archive_state_survives_file_metadata_precedence_in_both_editions() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let db = rusqlite::Connection::open(root.join("workbuddy.db")).unwrap();
    db.execute_batch("CREATE TABLE sessions(id,title,custom_title,deleted_at,status); INSERT INTO sessions VALUES('one','Archived',NULL,-1,'archived'),('neighbor','Neighbor',NULL,-1,'active');").unwrap();
    fixture(
        &root,
        "projects/p/one.jsonl",
        r#"{"type":"message","sessionId":"one","role":"user","content":"Synthetic archive fixture"}"#,
    );
    for agent in [Agent::Workbuddy, Agent::WorkbuddyAi] {
        let rows = entries(agent, &root, &home).unwrap().0;
        assert!(rows.iter().find(|r| r.id == "one").unwrap().archived);
        assert!(!rows.iter().find(|r| r.id == "neighbor").unwrap().archived);
    }
    db.execute("UPDATE sessions SET status='active' WHERE id='one'", [])
        .unwrap();
    assert!(
        !entries(Agent::Workbuddy, &root, &home)
            .unwrap()
            .0
            .iter()
            .find(|r| r.id == "one")
            .unwrap()
            .archived
    );
}

#[test]
fn gemini_short_count_includes_file_only_prompts_and_skips_unreadable_history() {
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = store(root).unwrap();
    let path = "tmp/project/chats/session-a.json";
    let read = |messages| {
        fixture(
            root,
            path,
            json!({"sessionId":"one","messages":messages}).to_string(),
        );
        let entry = entries(Agent::Gemini, root, &home).unwrap().0.remove(0);
        load(Agent::Gemini, root, &home, &entry, None).unwrap().0
    };
    assert!(read(json!([])).is_short());
    let question = json!({"type":"user","content":[{"text":"One"},{"text":"prompt"}]});
    let reply = json!({"type":"gemini","content":[{"text":"One reply"}]});
    assert_eq!(read(json!([question, reply, reply])).turn_count(), Some(1));
    let media = read(
        json!([{"type":"gemini","displayContent":[{"text":"caption"}],"content":[{"inlineData":{"mimeType":"image/png","data":"iVBORw0KGgo="}}]}]),
    );
    assert_eq!(media.turns[0].text, "caption");
    assert_eq!(
        media.turns[0].images,
        ["data:image/png;base64,iVBORw0KGgo="]
    );
    let attachment = json!({"type":"user","content":[{"inlineData":{"mimeType":"image/png"}}]});
    assert_eq!(
        read(json!([question, reply, attachment])).turn_count(),
        Some(2)
    );
    assert!(!read(json!([question,{"type":"user","content":null}])).is_short());
}

#[test]
fn deepseek_turns_skip_harness_generated_user_records() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = store(root).unwrap();
    let mut lines = vec![serde_json::json!({"type":"session","id":"session-one"}).to_string()];
    for kind in [
        "runtime-context",
        "time-context",
        "user",
        "agent-message",
        "agent-instructions",
        "skill-catalog",
        "user",
    ] {
        lines.push(serde_json::json!({"type":"user/message","data":{"source":{"kind":kind},"content":kind}}).to_string());
    }
    fixture(
        root,
        "sessions/work/session-one/session.v4.jsonl",
        lines.join("\n"),
    );
    let (rows, _) = entries(Agent::DeepseekHarness, root, &home).unwrap();
    let (parsed, _) = load(Agent::DeepseekHarness, root, &home, &rows[0], None).unwrap();
    assert_eq!(parsed.title.as_deref(), Some("user"));
    assert_eq!(parsed.turn_count(), Some(2));
    assert!(!parsed.is_short());
    assert_eq!(parsed.turns.len(), 2);
}

#[test]
fn deepseek_cards_resolve_late_titles_and_fall_back_to_the_first_real_prompt() {
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let agent = Agent::DeepseekHarness;
    for (id, compressed, titles, expected) in [
        (
            "session-renamed",
            true,
            vec!["Initial", "Renamed", " "],
            Some("Renamed"),
        ),
        ("session-prompt", false, vec![], Some("First question")),
        ("session-empty", false, vec![], None),
    ] {
        let mut events = vec![
            json!({"type":"session","id":id}),
            json!({"type":"user/message","data":{"source":{"kind":"runtime-context"},"content":"x".repeat(HEAD * 2)}}),
        ];
        if expected.is_some() {
            for text in ["First question", "Follow-up"] {
                events.push(json!({"type":"user/message","data":{"source":{"kind":"user"},"content":[{"type":"text","text":text}]}}));
            }
        }
        // Missing step usage must not prevent a later rename from being displayed.
        events.push(json!({"type":"assistant/message","data":{"content":"Answer"}}));
        for title in titles {
            events.push(json!({"type":"session/title","data":{"title":title}}));
        }
        events.push(json!({"type":"log","data":"x".repeat(256 * 1024)}));
        let bytes = events
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n")
            .into_bytes();
        let (name, bytes) = if compressed {
            (
                "session.v4.jsonl.zstd",
                zstd::encode_all(bytes.as_slice(), 1).unwrap(),
            )
        } else {
            ("session.v4.jsonl", bytes)
        };
        fixture(root, &format!("sessions/w/{id}/{name}"), bytes);
        let page = list_page(
            agent,
            0,
            &[(root, store(root).unwrap())],
            &Default::default(),
            None,
        )
        .unwrap();
        let row = page.rows.iter().find(|r| r.native_id == id).unwrap();
        assert_eq!(row.title.as_deref(), expected);
        let home = store(root).unwrap();
        let files = entries(agent, root, &home).unwrap().0;
        let file = files.iter().find(|f| f.id == id).unwrap();
        // Late-page and trash cards can have no remaining usage budget.
        assert_eq!(
            display_row(agent, root, &home, file, &mut 0)
                .unwrap()
                .title
                .as_deref(),
            expected
        );
        assert_eq!(
            load(agent, root, &home, file, None)
                .unwrap()
                .0
                .title
                .as_deref(),
            expected
        );
    }
}

#[test]
fn deepseek_card_reads_reply_and_selection_models_without_cost_data() {
    use serde_json::json;
    let root = tempfile::tempdir().unwrap();
    let path = "sessions/work/session-one/session.v4.jsonl";
    let name = "Demo/2 · Fixture（EU）";
    let selected = json!({"type":"model/selection","data":{"model":"Selected · Provider"}});
    let reply = json!({"type":"assistant/message","data":{"message":{"source":{"model":"requested","replayState":{"response":{"responseModel":name}}}}}});
    let fake = json!({"type":"user/message","data":{"model":"wrong","content":"model=wrong"}});
    for (events, expected) in [
        (vec![fake.clone()], None),
        (
            vec![selected.clone(), fake.clone()],
            Some("Selected · Provider"),
        ),
        (vec![selected, reply, fake], Some(name)),
    ] {
        let journal = std::iter::once(json!({"type":"session","id":"session-one"}))
            .chain(events)
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        fixture(root.path(), path, journal);
        let page = list_page(
            Agent::DeepseekHarness,
            0,
            &[(root.path(), store(root.path()).unwrap())],
            &Default::default(),
            None,
        )
        .unwrap();
        assert_eq!(page.rows[0].model.as_deref(), expected);
        assert!(page.rows[0].cost_usd.is_none());
    }
}

#[test]
fn deepseek_suppliers_belong_to_the_selected_reply_or_model_selection() {
    use serde_json::json;
    let root = tempfile::tempdir().unwrap();
    let selection =
        json!({"type":"model/selection","data":{"model":"selected","provider":"Direct Provider"}});
    let reply = |provider: &str, request: &str, served: &str| json!({"type":"assistant/message","data":{"message":{"source":{"model":request,"provider":provider,"replayState":{"response":{"model":request,"responseModel":served,"provider":provider}}}}}});
    for (events, name, provider, gateway) in [
        (
            vec![selection.clone()],
            "selected",
            Some("Direct Provider"),
            None,
        ),
        (
            vec![
                selection.clone(),
                reply("Reply Provider", "asked", "served"),
            ],
            "served",
            Some("Reply Provider"),
            None,
        ),
        (
            vec![reply(
                "varyai-shared-catalog",
                "Asked · Routed Supplier",
                "served",
            )],
            "served",
            Some("Routed Supplier"),
            Some("Vary AI"),
        ),
        (
            vec![selection.clone(), reply("", "selected", "served")],
            "served",
            Some("Direct Provider"),
            None,
        ),
        (
            vec![
                json!({"type":"model/selection","data":{"model":"selected","provider":"varyai-shared-catalog"}}),
                reply("", "selected", "served"),
            ],
            "served",
            None,
            Some("Vary AI"),
        ),
        (
            vec![selection.clone(), reply("", "different", "served")],
            "served",
            None,
            None,
        ),
        (
            vec![selection, reply("magpie-responses", "asked", "served")],
            "served",
            None,
            Some("Magpie"),
        ),
        (
            vec![reply("https://example.invalid", "asked", "served")],
            "served",
            None,
            None,
        ),
    ] {
        let lines = std::iter::once(json!({"type":"session","id":"session-one"}))
            .chain(events)
            .map(|r| r.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        fixture(
            root.path(),
            "sessions/p/session-one/session.v4.jsonl",
            lines,
        );
        let page = list_page(
            Agent::DeepseekHarness,
            0,
            &[(root.path(), store(root.path()).unwrap())],
            &Default::default(),
            None,
        )
        .unwrap();
        let r = &page.rows[0];
        assert_eq!(
            (r.model.as_deref(), r.provider.as_deref(), r.model_gateway),
            (Some(name), provider, gateway)
        );
    }
}

#[test]
fn zcode_history_displays_catalog_suppliers_and_preserves_unmapped_selectors() {
    use serde_json::json;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let db = varyai_backend::database::Database::memory().unwrap();
    let manager = varyai_backend::services::agent_connections::Manager { root: root.clone() };
    let direct = format!("model-{}", "a".repeat(64));
    let key = "vendor/demo · Supplier";
    let unmapped = "varyai-removed/demo";
    fixture(&root,"runtime/provider/platform/version/endpoint-sample/zcode-builtin.json",
        json!({"config":{"providerConfigRules":{"providerRules":[{"providerId":"account:plan","providerName":"Official supplier"}]}}}).to_string());
    let selectors = [
        (
            "account:plan/vendor/demo".to_owned(),
            "vendor/demo · Official supplier".to_owned(),
            None,
        ),
        (
            format!("varyai-shared-catalog/{key}"),
            "Catalog name".to_owned(),
            Some("Supplier"),
        ),
        (
            format!("varyai-shared-catalog/{key} · VaryAI"),
            "Catalog name".to_owned(),
            Some("Supplier"),
        ),
        (
            "varyai-local/vendor/demo".to_owned(),
            "vendor/demo".to_owned(),
            Some("Local supplier"),
        ),
        (unmapped.to_owned(), unmapped.to_owned(), None),
    ];
    let source = rusqlite::Connection::open(root.join("tasks-index.sqlite")).unwrap();
    source.execute_batch("CREATE TABLE hosts(host_id,kind); INSERT INTO hosts VALUES (1,'local'); CREATE TABLE tasks(task_id,title,host_id,deleted,cli_deleted,model,provider);").unwrap();
    for (i, (selector, _, _)) in selectors.iter().enumerate() {
        source
            .execute(
                "INSERT INTO tasks VALUES (?1,'Title',1,0,0,?2,'glm')",
                rusqlite::params![format!("sess_{i}"), selector],
            )
            .unwrap();
    }
    drop(source);
    std::fs::write(root.join("zcode.json"), json!({
        "app":"zcode","model":"demo","token":"synthetic","model_map":{(key):format!("vary-provider/{direct}")},
        "files":[{"path":root.join("fixture.json"),"original":null,"installed":{},"fields":[]}]
    }).to_string()).unwrap();
    db.remember_usage_model_labels(&[
        varyai_backend::services::usage_model_labels::UsageModelLabel {
            id: direct,
            model: "vendor/demo".into(),
            display_name: "Catalog name".into(),
            provider_name: "Supplier".into(),
        },
    ])
    .unwrap();
    db.save_provider(
        "zcode",
        &varyai_backend::provider::Provider::with_id(
            "local".into(),
            "Local supplier".into(),
            json!({}),
            None,
        ),
    )
    .unwrap();
    let agent = Agent::Zcode;
    let mut page = list_page(
        agent,
        0,
        &[(&root, store(&root).unwrap())],
        &Default::default(),
        None,
    )
    .unwrap();
    usage::native(&db, &Default::default(), agent, &mut page.rows, None);
    usage::zcode(
        &db,
        &manager,
        page.rows
            .iter_mut()
            .filter_map(|r| Some((r.model.as_mut()?, &mut r.provider))),
    );
    assert_eq!(page.rows.len(), selectors.len());
    for row in page.rows {
        let (_, name, supplier) = &selectors[row.native_id.parse::<usize>().unwrap()];
        assert_eq!(row.model.as_ref(), Some(name));
        assert_eq!(row.provider.as_deref(), *supplier);
    }
}

#[test]
fn desktop_history_resolves_shared_model_ids_for_code_and_cowork() {
    use serde_json::json;
    use varyai_backend::claude_desktop_config as desktop;

    let dir = tempfile::tempdir().unwrap();
    let db = varyai_backend::database::Database::memory().unwrap();
    let id = "e44ea5a8-b978-42de-b350-0427d58dfe82";
    let group = json!({
        "id":id, "name":"Fixture routing group", "enabled":true, "revision":0,
        "members":[{"id":"m","providerId":"fixture","modelId":"demo"}],
        "defaultMemberId":"m", "fallbackMemberIds":[], "intentRecognitionEnabled":false,
        "classifierTarget":null, "classificationBudgetMs":1000, "rules":[]
    });
    db.extension_connection()
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO intent_routing_groups(id,revision,config) VALUES (?1,0,?2)",
            rusqlite::params![id, group.to_string()],
        )
        .unwrap();
    let alias = format!("vary-auto/{id}");
    let direct = format!("model-{}", "3".repeat(64));
    db.remember_usage_model_labels(&[
        varyai_backend::services::usage_model_labels::UsageModelLabel {
            id: direct.clone(),
            model: "demo".into(),
            display_name: "Fixture model".into(),
            provider_name: "Fixture supplier".into(),
        },
    ])
    .unwrap();
    let unknown = desktop::legacy_shared_model_name("missing");
    for (base, wire, expected) in [
        (
            "local-agent-mode-sessions",
            desktop::shared_reasoning_model_name(&alias),
            Some("Fixture routing group"),
        ),
        (
            "claude-code-sessions",
            desktop::shared_model_name(&alias),
            Some("Fixture routing group"),
        ),
        (
            "local-agent-mode-sessions",
            desktop::shared_plain_model_name(&format!("vary-provider/{direct}")),
            Some("Fixture model · Fixture supplier"),
        ),
        (
            "claude-code-sessions",
            unknown.clone(),
            Some(unknown.as_str()),
        ),
        (
            "local-agent-mode-sessions",
            "claude-mythos-5".into(),
            Some("claude-mythos-5"),
        ),
    ] {
        let root = tempfile::tempdir_in(dir.path()).unwrap();
        fixture(
            root.path(),
            &format!("{base}/acct/org/local_demo.json"),
            json!({
                "sessionId":"local_demo","cliSessionId":"fixture","model":wire,"title":"Demo"
            })
            .to_string(),
        );
        let agent = Agent::ClaudeDesktop;
        let mut page = list_page(
            agent,
            0,
            &[(root.path(), store(root.path()).unwrap())],
            &Default::default(),
            None,
        )
        .unwrap();
        usage::native(&db, &Default::default(), agent, &mut page.rows, None);
        assert_eq!(page.rows[0].model.as_deref(), expected);
        if expected != Some(wire.as_str()) {
            assert!(!serde_json::to_string(&page).unwrap().contains(&wire));
        }
    }
}

#[test]
fn native_history_model_labels_preserve_unmapped_ids_for_every_agent() {
    let db = varyai_backend::database::Database::memory().unwrap();
    let direct = format!("model-{}", "1".repeat(64));
    let alias = format!("vary-provider/{direct}");
    db.remember_usage_model_labels(&[
        varyai_backend::services::usage_model_labels::UsageModelLabel {
            id: direct,
            model: "demo".into(),
            display_name: "Public model".into(),
            provider_name: "Fixture".into(),
        },
    ])
    .unwrap();
    let unknown = format!(
        "varyai/{}",
        varyai_backend::services::agent_connections::wire_id("retired")
    );
    for agent in Agent::ALL {
        for (recorded, expected) in [
            (Some(alias.as_str()), Some("Public model · Fixture")),
            (Some(unknown.as_str()), Some(unknown.as_str())),
            (None, None),
        ] {
            let mut row = Row {
                reference: Reference {
                    agent,
                    key: "fixture".into(),
                },
                title: None,
                project: None,
                updated: 0,
                archived: false,
                trashable: false,
                cleanup_effect: trash::Effect::Unsupported,
                model: None,
                models: Vec::new(),
                model_alias: recorded
                    .and_then(varyai_backend::services::usage_model_labels::history_alias),
                provider: None,
                model_gateway: None,
                response_id: None,
                cost_usd: None,
                cost_status: None,
                model_costs: Vec::new(),
                cost_credits: None,
                metrics: Default::default(),
                native_usage: Default::default(),
                native_total_tokens: None,
                native_usage_events: None,
                hermes_audit_scope: None,
                gateway_session_ids: Vec::new(),
                native_id: "fixture".into(),
                match_key: None,
                extra_match_keys: Vec::new(),
            };
            usage::native(
                &db,
                &Default::default(),
                agent,
                std::slice::from_mut(&mut row),
                None,
            );
            assert_eq!(row.model.as_deref(), expected, "{agent:?}");
        }
    }
}

#[test]
fn direct_model_aliases_resolve_from_the_catalog_without_exposing_the_id() {
    let root = tempfile::tempdir().unwrap();
    let db = varyai_backend::database::Database::memory().unwrap();
    let alias = format!("model-{}", "a".repeat(64));
    let data =
        serde_json::json!({"type":"model/selection","data":{"model":format!("vary-auto/{alias}")}});
    fixture(
        root.path(),
        "sessions/p/session-one/session.v4.jsonl",
        format!("{{\"type\":\"session\",\"id\":\"session-one\"}}\n{data}"),
    );
    let agent = Agent::DeepseekHarness;
    let mut page = list_page(
        agent,
        0,
        &[(root.path(), store(root.path()).unwrap())],
        &Default::default(),
        None,
    )
    .unwrap();
    assert!(page.rows[0].model.is_none());
    assert!(!serde_json::to_string(&page).unwrap().contains(&alias));
    db.remember_usage_model_labels(&[
        varyai_backend::services::usage_model_labels::UsageModelLabel {
            id: alias,
            model: "fixture".into(),
            display_name: "Demo/2".into(),
            provider_name: "Fixture".into(),
        },
    ])
    .unwrap();
    usage::native(&db, &Default::default(), agent, &mut page.rows, None);
    assert_eq!(page.rows[0].model.as_deref(), Some("Demo/2 · Fixture"));
    assert_eq!(page.rows[0].provider.as_deref(), Some("Fixture"));
}

#[test]
fn session_models_use_agent_owned_records_and_preserve_the_provider() {
    use serde_json::json;
    let name = "Demo/2 · Fixture（EU）";
    for (agent,path,header,reply) in [
        (Agent::Qoder,"projects/p/one.jsonl",json!({"type":"runtime-config","sessionId":"one","model":"selected"}),json!({"type":"assistant","sessionId":"one","message":{"role":"assistant","model":name}})),
        (Agent::Qwen,"projects/p/chats/one.jsonl",json!({"type":"user","uuid":"u","sessionId":"one","executionContext":{"modelId":"selected"}}),json!({"type":"assistant","sessionId":"one","message":{"role":"model"},"model":name})),
        (Agent::Hermes,"sessions/one.jsonl",json!({"type":"session","id":"one","model":"selected"}),json!({"role":"assistant","model":name})),
        (Agent::Openclaw,"agents/main/sessions/one.jsonl",json!({"type":"session","id":"one"}),json!({"type":"message","message":{"role":"assistant","model":name}})),
        (Agent::Workbuddy,"projects/p/one.jsonl",json!({"type":"session-meta","sessionId":"one"}),json!({"type":"message","role":"assistant","sessionId":"one","providerData":{"model":name}})),
        (Agent::WorkbuddyAi,"projects/p/one.jsonl",json!({"type":"session-meta","sessionId":"one"}),json!({"type":"message","role":"assistant","sessionId":"one","providerData":{"model":name}})),
        (Agent::Kimi,"sessions/w/one/agents/main/wire.jsonl",json!({"type":"llm.request","model":"selected"}),json!({"type":"usage.record","agentId":"main","model":name})),
        (Agent::DoubaoWork,"Default/.doubaowork/agent_mode/workspace/.sessions/12/agents/m_1/system/trajectory.jsonl",json!({"role":"user","content":"Fixture","model":"wrong"}),json!({"role":"assistant","model":name,"content":"Answer"})),
    ] {
        let root=tempfile::tempdir().unwrap();
        if agent == Agent::Kimi {
            fixture(root.path(),"sessions/w/one/state.json",r#"{"sessionId":"one"}"#);
        }
        let tool=json!({"type":"tool","role":"tool","model":"wrong","message":{"model":"wrong"}});
        fixture(root.path(),path,format!("{header}\n{reply}\n{tool}\n"));
        let page=list_page(agent,0,&[(root.path(),store(root.path()).unwrap())],&Default::default(),None).unwrap();
        assert_eq!(page.rows.first().and_then(|r| r.model.as_deref()),Some(name),"{agent:?}");
        compression::pack_fixture(&root.path().join(path));
        if agent == Agent::Kimi {
            compression::pack_fixture(&root.path().join("sessions/w/one/state.json"));
        }
        let page = list_page(agent, 0, &[(root.path(), store(root.path()).unwrap())], &Default::default(), None).unwrap();
        assert_eq!(page.rows.len(), 1, "{agent:?}");
        assert_eq!(page.rows[0].model.as_deref(), Some(name), "{agent:?}");
    }
}

#[test]
fn openclaw_history_prefers_an_explicit_state_directory_and_lists_a_new_chat() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let fallback = root.join("fallback");
    let chosen = openclaw_home(None, Some(root.clone()), fallback.clone()).unwrap();
    assert_eq!(chosen, root);
    assert_eq!(
        openclaw_home(Some(fallback.clone()), Some(root.clone()), fallback.clone()),
        Some(fallback.clone())
    );
    assert!(openclaw_home(None, Some(PathBuf::from("relative")), fallback).is_none());
    fixture(&chosen,"agents/team/sessions/one.jsonl",concat!(
        "{\"type\":\"session\",\"id\":\"one\"}\n",
        "{\"type\":\"message\",\"message\":{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"New question\"}]}}\n"));
    let page = list_page(
        Agent::Openclaw,
        0,
        &[(&chosen, store(&chosen).unwrap())],
        &Default::default(),
        None,
    )
    .unwrap();
    assert_eq!(page.rows[0].title.as_deref(), Some("New question"));
}

#[test]
fn openclaw_index_fills_only_the_owned_session_model() {
    let root = tempfile::tempdir().unwrap();
    fixture(
        root.path(),
        "agents/main/sessions/one.jsonl",
        r#"{"type":"session","id":"one"}"#,
    );
    fixture(
        root.path(),
        "agents/main/sessions/sessions.json",
        r#"{"main":{"sessionId":"one","model":"Fixture · Provider"},"sibling":{"sessionId":"other","model":"wrong"}}"#,
    );
    let page = list_page(
        Agent::Openclaw,
        0,
        &[(root.path(), store(root.path()).unwrap())],
        &Default::default(),
        None,
    )
    .unwrap();
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].model.as_deref(), Some("Fixture · Provider"));
}

#[test]
fn t3_modern_and_older_thread_models_are_scoped_to_the_listed_session() {
    let tmp = tempfile::tempdir().unwrap();
    let root = &tmp.path().canonicalize().unwrap();
    let db = rusqlite::Connection::open(root.join("statev2.sqlite")).unwrap();
    db.execute_batch(r#"CREATE TABLE orchestration_v2_projection_threads(thread_id,title,updated_at,deleted_at,payload_json);
        INSERT INTO orchestration_v2_projection_threads VALUES('one','Modern',1,NULL,'{"modelSelection":{"model":"Model · Modern"}}');
        CREATE TABLE orchestration_v2_projection_messages(thread_id,message_id,created_at,role,payload_json);
        INSERT INTO orchestration_v2_projection_messages VALUES('one','m',1,'assistant','{"text":"Reply","attachments":[{"type":"image","dataUrl":"data:image/png;base64,iVBORw0KGgo="}]}');
        CREATE TABLE projection_threads(thread_id,title,updated_at,model_selection_json);
        INSERT INTO projection_threads VALUES('two','Old',1,'{"model":"Model · Old"}'),('one','Obsolete',1,'{"model":"wrong"}');
        CREATE TABLE projection_projects(project_id,workspace_root);
        INSERT INTO projection_projects VALUES('p','fixture-project');
        ALTER TABLE orchestration_v2_projection_threads ADD COLUMN project_id DEFAULT 'p';
        ALTER TABLE projection_threads ADD COLUMN project_id DEFAULT 'p';
        ALTER TABLE projection_threads ADD COLUMN worktree_path DEFAULT 'fixture-worktree';"#).unwrap();
    drop(db);
    let home = store(root).unwrap();
    let (rows, partial) = entries(Agent::T3code, root, &home).unwrap();
    assert!(!partial);
    assert_eq!(rows.len(), 2);
    let modern = rows.iter().find(|r| r.id == "one").unwrap();
    assert_eq!(modern.model.as_deref(), Some("Model · Modern"));
    let (projected, _) = load(Agent::T3code, root, &home, modern, None).unwrap();
    assert_eq!(projected.cwd.as_deref(), Some("fixture-project"));
    let old = rows.iter().find(|r| r.id == "two").unwrap();
    assert_eq!(
        old.summary.as_ref().unwrap().1.as_deref(),
        Some("fixture-worktree")
    );
    assert_eq!(
        projected.turns[0].images,
        ["data:image/png;base64,iVBORw0KGgo="]
    );
    assert_eq!(
        load(Agent::T3code, root, &home, modern, None)
            .unwrap()
            .0
            .turns[0]
            .text,
        "Reply"
    );
    assert_eq!(
        rows.iter()
            .find(|r| r.id == "two")
            .unwrap()
            .model
            .as_deref(),
        Some("Model · Old")
    );
}

#[test]
fn deepseek_usage_requires_complete_nonduplicated_steps_and_uses_cache_dimensions() {
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let db = varyai_backend::database::Database::memory().unwrap();
    let conn = db.conn.lock().unwrap();
    conn.execute("INSERT INTO model_pricing(model_id, display_name,input_cost_per_million,output_cost_per_million,cache_read_cost_per_million,cache_creation_cost_per_million) VALUES('fixture-dsh','Fixture','1','2','3','4')",[]).unwrap();
    let record = json!({"type":"assistant/message","data":{"turn":1,"step":2,"message":{"source":{"replayState":{"response":{"responseModel":"fixture-dsh"}}}},"usage":{"inputTokens":10,"outputTokens":2,"cacheReadTokens":3,"cacheWriteTokens":1,"totalTokens":16}}});
    for (events, expected) in [
        (vec![record.clone()], Some("0.000027")),
        (vec![record.clone(), record.clone()], None),
        (
            vec![json!({"type":"assistant/message","data":{"step":1,"turn":1}})],
            None,
        ),
    ] {
        let lines = std::iter::once(json!({"type":"session","id":"session-one"}))
            .chain(events)
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        fixture(root, "sessions/work/session-one/session.v4.jsonl", lines);
        let page = list_page(
            Agent::DeepseekHarness,
            0,
            &[(root, store(root).unwrap())],
            &Default::default(),
            None,
        )
        .unwrap();
        assert_eq!(
            usage::estimate(&conn, &page.rows[0].native_usage, &HashMap::new()).as_deref(),
            expected
        );
    }
}

#[test]
fn workbuddy_credits_use_only_the_listed_session_in_the_current_edition() {
    for agent in [Agent::Workbuddy, Agent::WorkbuddyAi] {
        let tmp = tempfile::tempdir().unwrap();
        let root = &tmp.path().canonicalize().unwrap();
        let db = rusqlite::Connection::open(root.join("workbuddy.db")).unwrap();
        db.execute_batch(r#"CREATE TABLE sessions(id,title,custom_title,deleted_at);
            INSERT INTO sessions VALUES ('a','File',NULL,NULL),('b','Index',NULL,NULL),('c','Invalid',NULL,NULL);
            CREATE TABLE session_usage(session_id TEXT PRIMARY KEY,credit_json TEXT);
            INSERT INTO session_usage VALUES ('a','{"m":1.25,"n":0.5}'),('b','{"m":0}'),('c','{"m":-1}'),('unknown','{"n":9}');"#).unwrap();
        drop(db);
        fixture(
            root,
            "projects/work/a.jsonl",
            r#"{"type":"message","sessionId":"a","role":"user","content":"Hi"}"#,
        );
        let page = list_page(
            agent,
            0,
            &[(root, store(root).unwrap())],
            &Default::default(),
            None,
        )
        .unwrap();
        for (id, credits) in [("a", Some("1.75")), ("b", Some("0")), ("c", None)] {
            assert_eq!(
                page.rows
                    .iter()
                    .find(|r| r.native_id == id)
                    .unwrap()
                    .cost_credits
                    .as_deref(),
                credits
            );
        }
    }
}

#[test]
fn workbuddy_journal_billing_counts_each_provider_step_once_in_both_editions() {
    use serde_json::json;
    for agent in [Agent::Workbuddy, Agent::WorkbuddyAi] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let message = json!({"type":"message","role":"assistant","sessionId":"session-a","content":"Reply",
            "providerData":{"conversationRequestId":"req","stepSeq":1,"rawUsage":{"cost_in_usd_ticks":123000000}}});
        let mut tool = message.clone();
        tool["type"] = json!("function_call");
        let mut credits = message.clone();
        credits["providerData"]["stepSeq"] = json!(2);
        credits["providerData"]["rawUsage"] = json!({"credit":0.75});
        let mut user = message.clone();
        user["role"] = json!("user");
        user["providerData"]["stepSeq"] = json!(3);
        let lines = [user, message, tool, credits]
            .map(|r| r.to_string())
            .join("\n");
        fixture(root, "projects/work/session-a.jsonl", lines);
        let page = list_page(
            agent,
            0,
            &[(root, store(root).unwrap())],
            &Default::default(),
            None,
        )
        .unwrap();
        assert_eq!(page.rows[0].cost_usd.as_deref(), Some("0.0123"));
        assert_eq!(page.rows[0].cost_credits.as_deref(), Some("0.75"));
    }
}

#[test]
fn gemini_large_chats_show_native_title_model_and_only_visible_prompts() {
    use serde_json::json;
    for journal in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let home = store(root).unwrap();
        let rows = vec![
            json!({"id":"s","type":"user","content":[{"text":format!("  <session_context>{}</session_context>","x".repeat(HEAD))}]}),
            json!({"id":"h","type":"user","content":"<hook_context>setup</hook_context>"}),
            json!({"id":"u","type":"user","displayContent":[{"text":"Visible prompt"}],"content":"expanded prompt"}),
            json!({"id":"a","type":"gemini","content":"answer","model":"Gemini · 测试线路"}),
        ];
        let (path, body) = if journal {
            (
                "tmp/project/chats/session-a.jsonl",
                std::iter::once(json!({"sessionId":"one"}))
                    .chain(rows)
                    .map(|v| v.to_string())
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
        } else {
            (
                "tmp/project/chats/session-a.json",
                json!({"sessionId":"one","summary":"Saved title","messages":rows}).to_string(),
            )
        };
        fixture(root, path, body);
        let page = list_page(
            Agent::Gemini,
            0,
            &[(root, store(root).unwrap())],
            &Default::default(),
            None,
        )
        .unwrap();
        assert_eq!(
            page.rows[0].title.as_deref(),
            Some(if journal {
                "Visible prompt"
            } else {
                "Saved title"
            })
        );
        assert_eq!(page.rows[0].model.as_deref(), Some("Gemini · 测试线路"));
        let (files, _) = entries(Agent::Gemini, root, &home).unwrap();
        let (parsed, _) = load(Agent::Gemini, root, &home, &files[0], None).unwrap();
        assert_eq!(
            parsed
                .turns
                .iter()
                .map(|t| t.text.as_str())
                .collect::<Vec<_>>(),
            ["Visible prompt", "answer"]
        );
    }
}

#[test]
fn gemini_journal_replays_native_updates_and_excludes_removed_messages() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let path = "tmp/project/chats/session-short.jsonl";
    fixture(
        &root,
        path,
        concat!(
            r#"{"sessionId":"full-id","projectHash":"project"}"#,
            "\n",
            r#"{"id":"u","type":"user","content":"old"}"#,
            "\n",
            r#"{"id":"a","type":"gemini","model":"gemini-one","content":"old answer"}"#,
            "\n",
            r#"{"id":"x","type":"gemini","content":"discard this"}"#,
            "\n",
            r#"{"$rewindTo":"x"}"#,
            "\n",
            r#"{"$patch":{"id":"u","content":[{"text":"Real question"}],"updates":[{"id":"a","content":"Edited answer"}]}}"#,
            "\n",
            r#"{"id":"b","type":"user","content":"discard another"}"#,
            "\n",
            r#"{"id":"c","type":"gemini","model":"gemini-two","content":"Final answer"}"#,
            "\n",
            r#"{"$patch":{"removeIds":["b"],"orderIds":["c","a"]}}"#,
            "\n"
        ),
    );
    let (rows, partial) = entries(Agent::Gemini, &root, &home).unwrap();
    assert!(!partial);
    let file = &rows[0];
    assert_eq!(file.id, "full-id");
    assert_eq!(
        file.summary.as_ref().unwrap().0.as_deref(),
        Some("Real question")
    );
    let (parsed, _) = load(Agent::Gemini, &root, &home, file, None).unwrap();
    assert_eq!(
        parsed
            .turns
            .iter()
            .map(|m| m.text.as_str())
            .collect::<Vec<_>>(),
        ["Real question", "Final answer", "Edited answer"]
    );
    fixture(
        &root,
        path,
        concat!(
            r#"{"$set":{"sessionId":"full-id","projectHash":"project","messages":[{"id":"a","type":"user","content":"discard"}]}}"#,
            "\n",
            r#"{"$set":{"summary":"New title","messages":[{"id":"b","type":"gemini","content":"replacement"}]}}"#,
            "\n"
        ),
    );
    let (parsed, _) = load(Agent::Gemini, &root, &home, file, None).unwrap();
    assert_eq!(parsed.turns.len(), 1);
    assert_eq!(parsed.turns[0].text, "replacement");
    fixture(
        &root,
        path,
        r#"{"sessionId":"different","projectHash":"project"}"#,
    );
    assert!(matches!(
        load(Agent::Gemini, &root, &home, file, None),
        Err(STALE)
    ));
}

#[test]
fn gemini_large_replacement_is_stale_and_qoder_cli_requires_its_native_id() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let path = "tmp/project/chats/session-one.json";
    fixture(&root, path, r#"{"sessionId":"one","messages":[]}"#);
    let (rows, _) = entries(Agent::Gemini, &root, &home).unwrap();
    fixture(&root, path, r#"{"sessionId":"replacement","messages":["#);
    fs::OpenOptions::new()
        .write(true)
        .open(root.join(path))
        .unwrap()
        .set_len((MAX_BYTES + 1) as u64)
        .unwrap();
    assert!(matches!(
        load(Agent::Gemini, &root, &home, &rows[0], None),
        Err(STALE)
    ));

    let cli = r#"{"sessionId":"cli","type":"user","uuid":"u","parentUuid":null,"message":{"role":"user","content":"CLI fixture"}}"#;
    fixture(&root, "projects/p/cli.jsonl", cli);
    fixture(&root, "projects/p/mismatch.jsonl", cli);
    let (rows, partial) = entries(Agent::Qoder, &root, &home).unwrap();
    assert!(partial && rows.len() == 1);
    assert!(recycle_eligible(Agent::Qoder, &rows[0].path));
    assert_eq!(
        load(Agent::Qoder, &root, &home, &rows[0], None)
            .unwrap()
            .0
            .turns[0]
            .text,
        "CLI fixture"
    );
}

#[test]
fn native_header_titles_and_workbuddy_project_sidecars_populate_list_summaries() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let path = "projects/p/one.jsonl";
    fixture(
        &root,
        path,
        concat!(
        "{\"type\":\"message\",\"sessionId\":\"one\",\"role\":\"user\",\"content\":\"Prompt\"}\n",
        "{\"type\":\"custom-title\",\"sessionId\":\"one\",\"customTitle\":\"User title\"}\n",
        "{\"type\":\"ai-title\",\"sessionId\":\"one\",\"aiTitle\":\"Generated\"}\n"),
    );
    fixture(
        &root,
        "projects/p/one.meta.json",
        r#"{"cwd":"/fixture/work"}"#,
    );
    for agent in [Agent::Workbuddy, Agent::WorkbuddyAi] {
        let (rows, partial) = entries(agent, &root, &home).unwrap();
        assert!(!partial && rows.len() == 1);
        assert_eq!(
            rows[0].summary,
            Some((Some("User title".into()), Some("/fixture/work".into())))
        );
    }
    fixture(&root,path,concat!(
        "{\"type\":\"user\",\"sessionId\":\"one\",\"uuid\":\"u\",\"message\":{\"role\":\"user\",\"content\":\"Prompt\"}}\n",
        "{\"type\":\"ai-title\",\"sessionId\":\"one\",\"aiTitle\":\"Generated\"}\n"));
    let (rows, _) = entries(Agent::Qoder, &root, &home).unwrap();
    assert_eq!(rows[0].summary, Some((Some("Generated".into()), None)));
}

#[test]
fn trae_history_uses_the_recorded_model_and_ignores_picker_state() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = store(root).unwrap();
    let wire = "custom_openai_compatible//vary-provider/model-fixture";
    let notice = |stamp, category: &str, event| {
        format!("2026-12-07T12:00:{stamp:02}Z [info] [trae-chat-core] {category} {event}\n")
    };
    let history =
        "[AiChatV2SelectionFlow][core][model-store] message-derived model selection changed";
    let stream = "[AiChatV2SelectionFlow][core][request] start stream selection snapshot";
    let id = "683cf837cfaa001122334455";
    let older = "683cf837cfaa001122334456";
    let unknown = "683cf837cfaa001122334457";
    let derived = |id, index, name| {
        serde_json::json!({"sessionId":id,"next":{"messageIndex":index,
        "messageId":"recorded-message","identity":{"name":name}}})
    };
    let mut lines = notice(
        1,
        stream,
        serde_json::json!({"sessionId":id,"modelName":wire}),
    );
    lines += &notice(2, history, derived(id, 0, "older-model"));
    lines += &notice(
        3,
        history,
        derived(older, 7, "custom_anthropic_compatible//saved-model"),
    );
    lines += &notice(4, history, derived(older, 2, "previous-model"));
    lines += &notice(
        5,
        "[SessionStatusTrace] Session status changed",
        serde_json::json!({"source":"core.set","sessionId":unknown,"nextStatus":5}),
    );
    lines += &notice(
        6,
        "[AiChatV2SelectionFlow][core][model-store] session selected model changed",
        derived(unknown, 1, "current-picker"),
    );
    fixture(root, "20261207T120000/window1/renderer.log", lines);
    for agent in [Agent::Trae, Agent::TraeIntl] {
        let (rows, _) = entries(agent, root, &home).unwrap();
        let get = |id: &str| rows.iter().find(|row| row.id == id).unwrap();
        assert_eq!(
            get(id).model.as_deref(),
            Some("vary-provider/model-fixture")
        );
        assert_eq!(get(older).model.as_deref(), Some("saved-model"));
        assert_eq!(get(older).modified, 0);
        assert_eq!(get(unknown).model, None);
    }
}

#[test]
fn edition_log_titles_need_identified_events_and_never_return_log_bodies() {
    for agent in [Agent::Trae, Agent::TraeIntl] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let home = store(&root).unwrap();
        let line = |id: &str, title: &str, stamp: u64| {
            format!("2026-11-26T10:00:00Z [info] [ai-chat/v2] [RealtimeEventService] Session updated: {id} local {{\"chat_session_id\":\"{id}\",\"title\":\"{title}\",\"updated_at\":{stamp}}}\n")
        };
        let meta = |context| {
            format!(
                "2026-11-26T12:00:00Z [info] [ai-chat/v2] [MetadataHandler] received metadata {}\n",
                serde_json::json!({"sessionId":context,"session_id":"one","message_type":"task","user_message_context":{"model_info":{"model":"Fixture · Provider"}}})
            )
        };
        fixture(
            &root,
            "20261126T100000/window1/renderer.log",
            format!(
                "unused private log body\n{}{}{}{}",
                meta("one"),
                meta("different"),
                line("one", "old", 1),
                line("one", "updated", 2)
            ),
        );
        fixture(
            &root,
            "20261126T100000/window2/extension.log",
            line("other", "wrong source", 3),
        );
        let (rows, partial) = entries(agent, &root, &home).unwrap();
        assert!(!partial);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].model.as_deref(), Some("Fixture · Provider"));
        let (p, _) = load(agent, &root, &home, &rows[0], None).unwrap();
        assert_eq!(p.title.as_deref(), Some("updated"));
        assert!(p.turns.is_empty() && !p.complete);
        compression::pack_fixture(&root.join("20261126T100000/window1/renderer.log"));
        let (rows, partial) = entries(agent, &root, &home).unwrap();
        assert!(!partial);
        assert_eq!(rows.len(), 1);
        let (parsed, _) = load(agent, &root, &home, &rows[0], None).unwrap();
        assert_eq!(parsed.title.as_deref(), Some("updated"));
        assert!(parsed.turns.is_empty());
    }
}

#[test]
fn hermes_export_survives_without_the_index_and_excludes_private_fields() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = store(root).unwrap();
    let doc = serde_json::json!({"session_id":"one","model":"fixture","system_prompt":"excluded","messages":[
        {"role":"system","content":"excluded"},{"role":"user","content":"A question"},{"role":"tool","content":"excluded"},
        {"role":"assistant","content":[{"type":"text","text":"Reply"}],"reasoning":"excluded"}]});
    let bytes = serde_json::to_string_pretty(&doc).unwrap();
    fixture(root, "sessions/session_one.json", &bytes);
    fixture(root, "sessions/session_other.json", &bytes);
    let (rows, partial) = entries(Agent::Hermes, root, &home).unwrap();
    assert!(partial);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "one");
    assert_eq!(
        load(Agent::Hermes, root, &home, &rows[0], None)
            .unwrap()
            .0
            .turns
            .iter()
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>(),
        ["A question", "Reply"]
    );
}

#[test]
fn hermes_active_session_uses_native_message_timestamp() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let db = rusqlite::Connection::open(root.join("state.db")).unwrap();
    db.execute_batch("CREATE TABLE sessions(id,title,started_at REAL,ended_at REAL);
        INSERT INTO sessions VALUES ('chat','Chat',1700000000.5,NULL);
        CREATE TABLE messages(session_id,role,content,timestamp REAL, active);
        INSERT INTO messages VALUES ('chat','assistant','Reply',1700000001.2,1),('chat','user','Question',1700000000.5,1),('chat','assistant','Replaced',1,0);").unwrap();
    let (rows, _) = entries(Agent::Hermes, &root, &home).unwrap();
    assert_eq!(rows[0].modified, 1700000000);
    let detail = load(Agent::Hermes, &root, &home, &rows[0], None).unwrap().0;
    assert_eq!(detail.turn_count(), Some(1));
    assert_eq!(
        detail
            .turns
            .iter()
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>(),
        ["Question", "Reply"]
    );
}

#[test]
fn active_hermes_wal_and_t3_projection_read_only_the_requested_thread() {
    for (agent, filename) in [(Agent::Hermes, "state.db"), (Agent::T3code, "state.sqlite")] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let home = store(&root).unwrap();
        let db = rusqlite::Connection::open(root.join(filename)).unwrap();
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;")
            .unwrap();
        let sql = if agent == Agent::Hermes {
            "CREATE TABLE sessions(id,title,cwd); INSERT INTO sessions VALUES ('s','Fixture','/workspace');
             CREATE TABLE messages(session_id,role,content,created_at);
             INSERT INTO messages VALUES ('s','user','Visible',1),('s','tool','Excluded',2),('other','user','Excluded',3);"
        } else {
            "CREATE TABLE projection_threads(thread_id,title,updated_at,deleted_at);
             INSERT INTO projection_threads VALUES ('s','Fixture','2026-01-01T00:00:00Z',NULL);
             CREATE TABLE projection_thread_messages(thread_id,role,text,created_at,message_id);
             INSERT INTO projection_thread_messages VALUES ('s','user','Visible','2026-01-01T00:00:00Z','m1'),
             ('other','assistant','Excluded','2026-01-01T00:00:01Z','m2');"
        };
        db.execute_batch(sql).unwrap();
        let wal = root.join(format!("{filename}-wal"));
        let before = fs::read(&wal).unwrap();
        let (rows, partial) = entries(agent, &root, &home).unwrap();
        assert!(!partial && rows.len() == 1);
        let (p, _) = load(agent, &root, &home, &rows[0], None).unwrap();
        assert_eq!(p.turns.len(), 1);
        assert_eq!(p.turns[0].text, "Visible");
        assert_eq!(p.turn_count(), Some(1), "{agent:?}");
        let roots = [(root.as_path(), home)];
        for (text, count) in [("visible", 1), ("excluded", 0)] {
            let search = HistorySearch {
                text: text.into(),
                project: None,
            };
            let page = list_page(agent, 0, &roots, &Default::default(), Some(&search)).unwrap();
            assert_eq!(page.rows.len(), count);
        }
        assert_eq!(fs::read(wal).unwrap(), before);
    }
}

#[test]
fn missing_transcripts_are_unknown_and_existing_empty_projections_are_zero() {
    for agent in [Agent::Hermes, Agent::T3code] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let (filename, index, messages) = if agent == Agent::Hermes {
            ("state.db", "CREATE TABLE sessions(id,title,cwd); INSERT INTO sessions VALUES('s','Fixture','/p');",
             "CREATE TABLE messages(session_id,role,content,created_at);")
        } else {
            ("state.sqlite", "CREATE TABLE projection_threads(thread_id,title,updated_at,deleted_at); INSERT INTO projection_threads VALUES('s','Fixture',1,NULL);",
             "CREATE TABLE projection_thread_messages(thread_id,role,text,created_at,message_id);")
        };
        let db = rusqlite::Connection::open(root.join(filename)).unwrap();
        db.execute_batch(index).unwrap();
        let home = store(&root).unwrap();
        let row = entries(agent, &root, &home).unwrap().0.pop().unwrap();
        let read = || load(agent, &root, &home, &row, None).unwrap().0;
        assert_eq!(read().turn_count(), None, "{agent:?} missing table");
        db.execute_batch(messages).unwrap();
        assert_eq!(read().turn_count(), Some(0), "{agent:?} empty table");
    }
    for (agent, path, text) in [
        (
            Agent::ClaudeDesktop,
            "claude-code-sessions/acct/org/local_s.json",
            r#"{"sessionId":"local_s","title":"Fixture"}"#,
        ),
        (
            Agent::Kimi,
            "sessions/p/s/state.json",
            r#"{"id":"s","cwd":"/p"}"#,
        ),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fixture(&root, path, text);
        if agent == Agent::Kimi {
            fixture(&root, "sessions/p/s/agents/main/wire.jsonl", "{}\n");
        }
        let home = store(&root).unwrap();
        let row = entries(agent, &root, &home).unwrap().0.pop().unwrap();
        if agent == Agent::Kimi {
            fs::remove_file(root.join("sessions/p/s/agents/main/wire.jsonl")).unwrap();
        }
        assert_eq!(
            load(agent, &root, &home, &row, None)
                .unwrap()
                .0
                .turn_count(),
            None,
            "{agent:?}"
        );
    }
}

#[test]
fn t3_counts_full_native_prompts_for_both_projection_schemas() {
    for modern in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let db = rusqlite::Connection::open(root.join("state.sqlite")).unwrap();
        let (threads, messages, text) = if modern {
            (
                "orchestration_v2_projection_threads",
                "orchestration_v2_projection_messages",
                "payload_json",
            )
        } else {
            ("projection_threads", "projection_thread_messages", "text")
        };
        let extra = if modern { ",payload_json" } else { "" };
        let value = if modern { ",'{}'" } else { "" };
        db.execute_batch(&format!("CREATE TABLE {threads}(thread_id,title,updated_at,deleted_at{extra}); INSERT INTO {threads} VALUES('s','Fixture',1,NULL{value}); CREATE TABLE {messages}(thread_id,role,{text},created_at,message_id);")).unwrap();
        let home = store(&root).unwrap();
        let row = entries(Agent::T3code, &root, &home)
            .unwrap()
            .0
            .pop()
            .unwrap();
        for count in 0..=2 {
            let parsed = load(Agent::T3code, &root, &home, &row, None)
                .unwrap_or_else(|error| panic!("modern={modern} count={count}: {error}"))
                .0;
            assert_eq!(parsed.turn_count(), Some(count), "modern={modern}");
            assert_eq!(parsed.is_short(), count < 2);
            let content = if modern {
                r#"{"text":"Fixture"}"#
            } else {
                "Fixture"
            };
            db.execute(
                &format!("INSERT INTO {messages} VALUES('s','user',?1,CAST(?2 AS TEXT),CAST(?2 AS TEXT))"),
                rusqlite::params![content, count],
            )
            .unwrap();
        }
        db.execute_batch(&format!("DELETE FROM {messages}; INSERT INTO {messages} VALUES('s','user','malformed',1,'bad');")).unwrap();
        if modern {
            assert_eq!(
                load(Agent::T3code, &root, &home, &row, None)
                    .unwrap()
                    .0
                    .turn_count(),
                None
            );
        }
    }
}

#[test]
fn kimi_session_images_keep_upload_and_successful_media_results_in_order() {
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let session = root.join("sessions/w/s");
    fixture(
        &session,
        "state.json",
        r#"{"sessionId":"s","title":"Synthetic"}"#,
    );
    let upload = "f_12345678-1111-4111-8111-111111111111";
    let edited = format!("f_{}", "a".repeat(64));
    for (id, bytes) in [
        (upload, b"\x89PNG\r\n\x1a\nyellow".as_slice()),
        (&edited, b"\x89PNG\r\n\x1a\nred".as_slice()),
    ] {
        fixture(&session, &format!("media/{id}.png"), bytes);
        fixture(&session, &format!("media/meta/{id}.json"), json!({"version":1,"key":format!("{id}.png"),"mediaType":"image/png","name":"ignored.png"}).to_string());
    }
    let image =
        |id: &str| json!({"type":"image_url","imageUrl":{"url":format!("kimi-file://{id}")}});
    let call = |id: &str, name: &str| json!({"type":"context.append_loop_event","agentId":"main","event":{"type":"tool.call","name":name,"uuid":id,"toolCallId":id}});
    let result = |id: &str, parent: &str, failed: bool| json!({"type":"context.append_loop_event","event":{"type":"tool.result","toolCallId":id,"parentUuid":parent,"result":{"isError":failed,"output":[{"type":"text","text":"Private diagnostic"},image(&edited)]}}});
    let mut original = result("original", "original", false);
    original["event"]["result"]["output"][1] = image(upload);
    let rows = [
        json!({"type":"turn.prompt","origin":{"kind":"user"},"input":[{"type":"text","text":"Edit"},image(upload)]}),
        call("original", "ReadMediaFile"),
        call("a", "ReadMediaFile"),
        result("a", "a", false),
        original,
        result("a", "a", false),
        call("b", "ReadMediaFile"),
        result("b", "b", true),
        call("c", "ReadMediaFile"),
        result("c", "other", false),
        call("d", "Shell"),
        result("d", "d", false),
        json!({"type":"context.append_loop_event","event":{"type":"content.part","part":{"type":"text","text":"Done"}}}),
        json!({"type":"turn.steer","origin":{"kind":"user"},"input":[image("../other"),image("f_missing")]}),
        json!({"type":"context.append_loop_event","agentId":"other","event":{"type":"content.part","part":image(upload)}}),
    ];
    fixture(
        &session,
        "agents/main/wire.jsonl",
        rows.map(|r| r.to_string()).join("\n"),
    );
    let home = store(&root).unwrap();
    let (entries, _) = entries(Agent::Kimi, &root, &home).unwrap();
    let (parsed, _) = load(Agent::Kimi, &root, &home, &entries[0], None).unwrap();
    let read = || images::messages(parsed.turns.iter().cloned(), std::slice::from_ref(&root));
    let messages = read();
    assert_eq!(
        messages.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(),
        ["Edit", "", "", "", "", "Done", ""]
    );
    assert_eq!(messages[0].images, 1);
    assert_eq!(messages[1].role, "assistant");
    for (message, index) in messages[1..3].iter().zip([0, 1]) {
        assert!(message.steps.iter().any(
            |step| matches!(step, HistoryStep::ToolCall { call_index: Some(i), .. } if *i == index)
        ));
        assert!(message.steps.iter().any(|step| matches!(step, HistoryStep::ToolResult { call_index: Some(i), failed: false, .. } if *i == index)));
    }
    for m in &messages[..3] {
        assert_eq!(m.image_urls.len(), 1);
        assert!(native::valid_image(&m.image_urls[0]));
    }
    assert_eq!(messages[0].image_urls, messages[1].image_urls);
    assert_ne!(messages[0].image_urls, messages[2].image_urls);
    assert_eq!(messages[6].images, 2);
    assert!(messages[6].image_urls.is_empty());
    // Kimi can retain the source suffix after re-encoding a tool preview.
    let media_path = format!("media/{edited}.png");
    let index_path = format!("media/meta/{edited}.json");
    fixture(
        &session,
        &index_path,
        json!({"version":1,"key":format!("{edited}.png"),"mediaType":"image/jpeg"}).to_string(),
    );
    assert!(read()[2].image_urls.is_empty());
    fixture(&session, &media_path, b"\xff\xd8\xffpreview");
    let converted = read();
    assert_eq!(converted[2].images, 1);
    assert_eq!(converted[2].image_urls.len(), 1);
    assert!(converted[2].image_urls[0].starts_with("data:image/jpeg;base64,"));
    assert!(native::valid_image(&converted[2].image_urls[0]));
    fixture(
        &session,
        &index_path,
        json!({"version":1,"key":format!("{upload}.png"),"mediaType":"image/png"}).to_string(),
    );
    assert!(read()[2].image_urls.is_empty());
    fs::remove_file(session.join(format!("media/{upload}.png"))).unwrap();
    assert!(read()[0].image_urls.is_empty());
}

#[test]
fn kimi_previews_the_confirmed_write_and_leaves_existing_files_as_text() {
    use serde_json::json;

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let cwd = root.join("project");
    let svg = r#"<svg><circle r="4"/></svg>"#;
    let other = r#"<svg><rect width="2" height="2"/></svg>"#;
    for name in ["owned.svg", "failed.svg", "unmatched.svg", "unrelated.svg"] {
        fixture(&cwd, name, svg);
    }
    fixture(&cwd, "existing.svg", other);
    fixture(&root, "outside.svg", svg);
    fixture(
        &root,
        "sessions/w/s/state.json",
        json!({"sessionId":"s","workDir":cwd}).to_string(),
    );
    let event = |event| json!({"type":"context.append_loop_event","agentId":"main","event":event});
    let call = |id, name, path| {
        event(
            json!({"type":"tool.call","name":name,"uuid":id,"toolCallId":id,"args":{"path":path,"content":svg}}),
        )
    };
    let result = |id, parent, path, failed: Option<bool>| {
        let mut outcome = json!({"output":format!("Wrote {} bytes to {path}",svg.len())});
        if let Some(failed) = failed {
            outcome["isError"] = json!(failed);
        }
        event(json!({"type":"tool.result","toolCallId":id,"parentUuid":parent,"result":outcome}))
    };
    let reply = "Created `owned.svg`. Left `existing.svg` unchanged. Also mentioned `failed.svg` and `unmatched.svg`.";
    let rows = [
        json!({"type":"turn.prompt","origin":{"kind":"user"},"input":"Create an image"}),
        call("read", "Read", "existing.svg"),
        result("read", "read", "existing.svg", Some(false)),
        call("ok", "Write", "owned.svg"),
        result("ok", "ok", "owned.svg", None),
        call("failed", "Write", "failed.svg"),
        result("failed", "failed", "failed.svg", Some(true)),
        call("unmatched", "Write", "unmatched.svg"),
        result("unmatched", "other", "unmatched.svg", Some(false)),
        call("mismatch", "Write", "unrelated.svg"),
        result("mismatch", "mismatch", "other.svg", Some(false)),
        call("outside", "Write", "../outside.svg"),
        result("outside", "outside", "../outside.svg", Some(false)),
        event(json!({"type":"content.part","part":{"type":"text","text":reply}})),
        json!({"type":"turn.steer","origin":{"kind":"user"},"input":"Describe the previous file"}),
        event(
            json!({"type":"content.part","part":{"type":"text","text":"The file was `owned.svg`."}}),
        ),
    ];
    fixture(
        &root,
        "sessions/w/s/agents/main/wire.jsonl",
        rows.map(|row| row.to_string()).join("\n"),
    );
    let rows = entries(Agent::Kimi, &root, &home).unwrap().0;
    let (parsed, _) = load(Agent::Kimi, &root, &home, &rows[0], None).unwrap();
    let project = || {
        images::messages_with_assistant_roots(
            parsed.turns.iter().cloned(),
            std::slice::from_ref(&root),
            Some(&cwd),
            std::slice::from_ref(&cwd),
        )
    };
    let messages = project();
    let preview = svg::sanitize_visualize_svg(svg).unwrap();
    assert_eq!(messages.iter().map(|m| m.images).sum::<usize>(), 1);
    assert_eq!(
        messages
            .iter()
            .find(|m| m.text == reply)
            .unwrap()
            .image_urls,
        [preview]
    );
    assert_eq!(messages.last().unwrap().images, 0);

    fixture(&cwd, "owned.svg", other);
    assert!(project().iter().all(|m| m.image_urls.is_empty()));
}

#[test]
fn kimi_main_wire_and_qwen_linear_chat_exclude_internal_and_sibling_content() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    fixture(
        &root,
        "sessions/w/s/state.json",
        r#"{"sessionId":"s","workDir":"/project","title":"Kimi fixture"}"#,
    );
    fixture(&root,"sessions/w/s/agents/main/wire.jsonl",concat!(
        "{\"type\":\"turn.prompt\",\"origin\":{\"kind\":\"user\"},\"input\":[{\"type\":\"text\",\"text\":\"Hello\"}]}\n",
        "{\"type\":\"context.append_loop_event\",\"event\":{\"type\":\"content.part\",\"part\":{\"type\":\"text\",\"text\":\"Response\"}}}\n",
        "{\"type\":\"context.append_message\",\"time\":4,\"message\":{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"Mirror\"}]}}\n"));
    fixture(&root, "sessions/w/s/agents/agent-0/wire.jsonl", "other");
    fixture(&root,"projects/p/chats/s.jsonl",concat!(
        "{\"uuid\":\"u\",\"parentUuid\":null,\"sessionId\":\"s\",\"type\":\"user\",\"cwd\":\"/project\",\"message\":{\"parts\":[{\"text\":\"Hello\"}]}}\n",
        "{\"uuid\":\"a\",\"parentUuid\":\"u\",\"sessionId\":\"s\",\"type\":\"assistant\",\"message\":{\"parts\":[{\"thought\":true,\"text\":\"Hidden\"},{\"text\":\"Response\"}]}}\n"));
    for agent in [Agent::Kimi, Agent::Qwen] {
        let (rows, partial) = entries(agent, &root, &home).unwrap();
        assert!(!partial && rows.len() == 1);
        assert_eq!(
            rows[0].summary.as_ref().unwrap().1.as_deref(),
            Some("/project")
        );
        let (p, _) = load(agent, &root, &home, &rows[0], None).unwrap();
        assert_eq!(
            p.turns.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(),
            ["Hello", "Response"]
        );
    }
}

#[test]
fn qwen_preview_direct_journals_discover_and_follow_active_content_branch() {
    use serde_json::json;
    let root = tempfile::tempdir().unwrap();
    let home = store(root.path()).unwrap();
    let path = "projects/p/preview.jsonl";
    let rows = [
        json!({"type":"workspace-directories","directories":["/fixture"]}),
        json!({"type":"runtime-config","model":"configured-model"}),
        json!({"type":"worktree-state","worktreeSession":null}),
        json!({"type":"user","uuid":"u","parentUuid":null,"cwd":"/fixture","message":{"role":"user","content":"Synthetic visible question"}}),
        json!({"type":"attachment","uuid":"meta","parentUuid":"u","attachment":{"text":"Synthetic internal attachment"}}),
        json!({"type":"assistant","uuid":"a","parentUuid":"meta","message":{"id":"reply","role":"assistant","model":"reported-model","content":[{"type":"thinking","thinking":"Synthetic private reasoning"},{"type":"text","text":"Synthetic visible answer"}],"usage":{"input_tokens":8,"output_tokens":3,"cache_read_input_tokens":2}}}),
        json!({"type":"user","uuid":"other","parentUuid":null,"message":{"role":"user","content":"Synthetic inactive branch"}}),
        json!({"type":"active-leaf","leafUuid":"a","explicit":true}),
        json!({"type":"last-prompt","lastPrompt":"Synthetic internal prompt"}),
    ];
    let journal = rows
        .into_iter()
        .map(|mut row| {
            row["sessionId"] = json!("preview");
            format!("{row}\n")
        })
        .collect::<String>();
    fixture(root.path(), path, &journal);
    fixture(root.path(), "projects/p/chats/legacy.jsonl", json!({"type":"user","sessionId":"legacy","uuid":"legacy-user","parentUuid":null,"message":{"parts":[{"text":"Legacy question"}]}}).to_string());
    let (entries, partial) = entries(Agent::Qwen, root.path(), &home).unwrap();
    assert!(!partial);
    assert_eq!(entries.len(), 2);
    let file = entries.iter().find(|file| file.id == "preview").unwrap();
    assert_eq!(file.model.as_deref(), Some("reported-model"));
    let (parsed, _) = load(Agent::Qwen, root.path(), &home, file, None).unwrap();
    assert_eq!(parsed.cwd.as_deref(), Some("/fixture"));
    assert_eq!(
        parsed
            .turns
            .iter()
            .map(|turn| turn.text.as_str())
            .collect::<Vec<_>>(),
        ["Synthetic visible question", "Synthetic visible answer"]
    );
    assert_eq!(parsed.native_prompt_count, Some(1));
    let mut budget = MAX_BYTES;
    assert_eq!(
        files::prompt_title(Agent::Qwen, &home, file, &mut budget).as_deref(),
        Some("Synthetic visible question")
    );
    let mut budget = MAX_BYTES;
    let usage = standard_usage::card_usage(Agent::Qwen, &home, file, &mut budget).unwrap();
    assert_eq!(usage["reported-model"].input_tokens, 8);
    assert_eq!(usage["reported-model"].output_tokens, 3);
    assert_eq!(fs::read_to_string(root.path().join(path)).unwrap(), journal);
    assert!(!matches_path(
        Agent::Qwen,
        Path::new("projects/p/unrelated/preview.jsonl")
    ));
}

#[test]
fn qwen_direct_journal_rejects_mismatched_session_identity() {
    let root = tempfile::tempdir().unwrap();
    let home = store(root.path()).unwrap();
    fixture(
        root.path(),
        "projects/p/preview.jsonl",
        "{\"type\":\"runtime-config\",\"sessionId\":\"other\"}\n",
    );
    let (entries, partial) = entries(Agent::Qwen, root.path(), &home).unwrap();
    assert!(entries.is_empty());
    assert!(partial);
}

#[test]
fn qwen_bookkeeping_preserves_visible_turns_and_keeps_rewinds_private() {
    use serde_json::json;
    let root = tempfile::tempdir().unwrap();
    let home = store(root.path()).unwrap();
    let path = "projects/p/chats/chat.jsonl";
    let journal = [
        json!({"type":"system","subtype":"ui_telemetry","uuid":"root","parentUuid":null}),
        json!({"type":"user","provenance":"real_user","uuid":"u","parentUuid":"root","message":{"parts":[{"text":"Question"}]}}),
        json!({"type":"system","subtype":"file_history_snapshot","uuid":"meta","parentUuid":"u"}),
        json!({"type":"tool_result","uuid":"tool","parentUuid":"meta","message":{"parts":[{"text":"Internal result"}]}}),
        json!({"type":"assistant","provenance":"assistant_output","uuid":"a","parentUuid":"tool","message":{"role":"model","parts":[{"thought":true,"text":"Hidden"},{"text":"Answer"}]}}),
    ].map(|mut r| { r["sessionId"] = json!("chat"); r.to_string() }).join("\n");
    fixture(root.path(), path, &journal);
    let read = || {
        let (rows, partial) = entries(Agent::Qwen, root.path(), &home).unwrap();
        assert!(!partial);
        load(Agent::Qwen, root.path(), &home, &rows[0], None)
            .unwrap()
            .0
            .turns
    };
    assert_eq!(
        read().iter().map(|t| t.text.as_str()).collect::<Vec<_>>(),
        ["Question", "Answer"]
    );
    let count = || {
        let row = entries(Agent::Qwen, root.path(), &home)
            .unwrap()
            .0
            .remove(0);
        load(Agent::Qwen, root.path(), &home, &row, None)
            .unwrap()
            .0
            .turn_count()
    };
    assert_eq!(count(), Some(1));
    let image = json!({"sessionId":"chat","uuid":"image","parentUuid":"a","type":"user","message":{"parts":[{"inlineData":{"mimeType":"image/png"}}]}});
    fixture(root.path(), path, format!("{journal}\n{image}"));
    assert_eq!(count(), Some(2));
    let rewind = json!({"sessionId":"chat","uuid":"r","parentUuid":"root","type":"system","subtype":"rewind"});
    fixture(root.path(), path, format!("{journal}\n{rewind}"));
    assert!(read().is_empty());
    assert_eq!(count(), None);
    let resume = json!({"sessionId":"chat","uuid":"new","parentUuid":"r","type":"user","message":{"parts":[{"text":"New question"}]}});
    let reply = json!({"sessionId":"chat","uuid":"answer","parentUuid":"new","type":"assistant","message":{"parts":[{"text":"New answer"}]}});
    let notification = json!({"sessionId":"chat","uuid":"n","parentUuid":"answer","type":"user","subtype":"notification","message":{"parts":[{"text":"Internal notification"}]}});
    let steer = json!({"sessionId":"chat","uuid":"s","parentUuid":"n","type":"user","subtype":"mid_turn_user_message","systemPayload":{"displayText":"Follow-up"}});
    let artifact = json!({"sessionId":"chat","uuid":"artifact","parentUuid":null,"type":"system","subtype":"session_artifact_snapshot"});
    fixture(
        root.path(),
        path,
        format!("{journal}\n{rewind}\n{resume}\n{reply}\n{notification}\n{steer}\n{artifact}"),
    );
    assert_eq!(
        read().iter().map(|t| t.text.as_str()).collect::<Vec<_>>(),
        ["New question", "New answer", "Follow-up"]
    );
}

#[test]
fn kimi_cards_without_a_saved_title_use_the_main_user_prompt() {
    use serde_json::json;
    let root = tempfile::tempdir().unwrap();
    fixture(
        root.path(),
        "sessions/w/s/state.json",
        r#"{"sessionId":"s","workDir":"/project"}"#,
    );
    fixture(root.path(), "sessions/w/s/agents/main/wire.jsonl", [
        json!({"type":"turn.prompt","origin":{"kind":"agent"},"input":"Internal"}),
        json!({"type":"turn.prompt","origin":{"kind":"user"},"input":[{"type":"text","text":"First question"}]}),
        json!({"type":"turn.prompt","origin":{"kind":"user"},"input":"Second question"}),
    ].map(|row|row.to_string()).join("\n"));
    let roots = [(root.path(), store(root.path()).unwrap())];
    let card = || {
        list_page(Agent::Kimi, 0, &roots, &Default::default(), None)
            .unwrap()
            .rows
            .remove(0)
    };
    assert_eq!(card().title.as_deref(), Some("First question"));
    fixture(
        root.path(),
        "sessions/w/s/state.json",
        r#"{"sessionId":"s","title":"Saved title"}"#,
    );
    assert_eq!(card().title.as_deref(), Some("Saved title"));
}

#[test]
fn deepseek_chooses_highest_compressed_version_and_uses_a_bounded_header() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let head = "{\"type\":\"session\",\"id\":\"session-one\"}\n";
    fixture(&root, "sessions/w/session-one/session.jsonl", head);
    let bytes =
        format!("{head}{{\"type\":\"session/title\",\"data\":{{\"title\":\"New title\"}}}}\n");
    fixture(
        &root,
        "sessions/w/session-one/session.v4.jsonl.zstd",
        zstd::encode_all(bytes.as_bytes(), 1).unwrap(),
    );
    let (rows, partial) = entries(Agent::DeepseekHarness, &root, &home).unwrap();
    assert!(!partial && rows.len() == 1);
    assert!(recycle_eligible(Agent::DeepseekHarness, &rows[0].path));
    assert_eq!(
        rows[0].summary.as_ref().unwrap().0.as_deref(),
        Some("New title")
    );
    assert!(!recycle_eligible(
        Agent::DeepseekHarness,
        Path::new("sessions/w/session-one/unrelated.zstd")
    ));
}

#[cfg(unix)]
#[test]
fn symlinks_and_index_paths_cannot_redirect_to_a_sibling_store() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let other = tempfile::tempdir().unwrap();
    fixture(
        other.path(),
        "private.jsonl",
        "{\"type\":\"session\",\"id\":\"external\"}\n",
    );
    fs::create_dir_all(root.join("agents/a/sessions")).unwrap();
    std::os::unix::fs::symlink(
        other.path().join("private.jsonl"),
        root.join("agents/a/sessions/external.jsonl"),
    )
    .unwrap();
    fixture(
        &root,
        "agents/a/sessions/sessions.json",
        r#"{"main":{"sessionId":"external","sessionFile":"../private.jsonl","displayName":"Outside"}}"#,
    );
    let (rows, partial) = entries(Agent::Openclaw, &root, &home).unwrap();
    assert!(partial && rows.is_empty());
}

#[test]
fn desktop_reads_both_profiles_and_requires_claude_grant_for_linked_code() {
    use serde_json::json;

    const VAR: &str = "VARY_TEST_DESKTOP_HISTORY_HOME";
    let Some(root) = std::env::var_os(VAR) else {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        std::fs::write(root.join("fixture.marker"), []).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap()])
            .env(VAR, &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("HOME", &root)
            .env("CLAUDE_CONFIG_DIR", root.join("cli"))
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let root = PathBuf::from(root).canonicalize().unwrap();
    assert!(
        root.starts_with(std::env::temp_dir().canonicalize().unwrap())
            && root.join("fixture.marker").is_file()
    );
    let id = "a1234567-1234-4567-8901-123456789abc";
    let account = "claude-code-sessions/acct/org/local_code.json";
    let standard = root.join("Claude");
    let third_party = root.join("Claude-3p");
    let cowork_cli = "10000000-0000-4000-8000-000000000002";
    let cowork_id = "45e50000-0000-4000-8000-000000000001";
    let base = "local-agent-mode-sessions/acct/org";
    fixture(
        &standard,
        &format!("{base}/local_{cowork_id}.json"),
        json!({"sessionId":format!("local_{cowork_id}"),"cliSessionId":cowork_cli,"title":"Cowork","lastActivityAt":1722000000000_u64}).to_string(),
    );
    fixture(&third_party, account, json!({"sessionId":"local_code","cliSessionId":id,"title":"Code","lastActivityAt":1722000001000_u64}).to_string());
    let cli = root.join("cli");
    assert!(varyai_backend::config::get_device_config_dir().starts_with(&root));
    let widget = r#"<svg viewBox="0 0 20 20"><circle r="5"/></svg>"#;
    let lines = [
        ("user", json!("A Desktop question")),
        (
            "assistant",
            json!([{"type":"thinking", "thinking":"omit-reasoning"}]),
        ),
        (
            "assistant",
            json!([{
                "type":"tool_use", "id":"read", "name":"mcp__visualize__read_me",
                "input":{"topic":"omit-input"}
            }]),
        ),
        (
            "user",
            json!([{"type":"tool_result", "tool_use_id":"read", "content":"omit-result"}]),
        ),
        ("assistant", json!([{"type":"text", "text":"Drawing"}])),
        (
            "assistant",
            json!([{
                "type":"tool_use", "id":"widget", "name":"mcp__visualize__show_widget",
                "input":{"widget_code":widget}
            }]),
        ),
        (
            "user",
            json!([{"type":"tool_result", "tool_use_id":"widget", "content":"omit-result"}]),
        ),
        (
            "assistant",
            json!([
                {"type":"redacted_thinking", "data":"omit-private"},
                {"type":"text", "text":"Done"}
            ]),
        ),
    ];
    let journal = |id: &str| {
        lines
            .iter()
            .enumerate()
            .map(|(i, (role, content))| {
                json!({
                    "type":role, "uuid":i.to_string(), "sessionId":id,
                    "parentUuid":i.checked_sub(1).map(|n| n.to_string()),
                    "entrypoint":"claude-desktop", "message":{"role":role, "content":content}
                })
                .to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    fixture(&cli, &format!("projects/p/{id}.jsonl"), journal(id));
    fixture(
        &standard,
        &format!("{base}/45e50000/.claude/projects/p/{cowork_cli}.jsonl"),
        journal(cowork_cli),
    );
    let home = store(&third_party).unwrap();
    let page = list_page(
        Agent::ClaudeDesktop,
        0,
        &[
            (&standard, store(&standard).unwrap()),
            (&third_party, home.try_clone().unwrap()),
        ],
        &Default::default(),
        None,
    )
    .unwrap();
    assert_eq!(
        page.rows
            .iter()
            .map(|r| r.title.as_deref().unwrap())
            .collect::<Vec<_>>(),
        ["Code", "Cowork"]
    );
    let file = locate(&home, &third_party, &page.rows[0].reference).unwrap();
    let read = || {
        load(Agent::ClaudeDesktop, &third_party, &home, &file, None)
            .unwrap()
            .0
            .turns
    };
    assert!(read().is_empty());
    let scope = digest(cli.canonicalize().unwrap().to_str().unwrap().as_bytes());
    crate::access::update(Agent::Claude, Some(&scope)).unwrap();
    let check = |turns: Vec<Turn>| {
        let messages = images::messages(turns.into_iter(), &[]);
        assert_eq!(messages[0].text, "A Desktop question");
        assert_eq!(messages[1].text, "Drawing");
        assert_eq!(messages[2].image_urls.len(), 1);
        assert_eq!(messages[3].text, "Done");
        let steps = messages.iter().flat_map(|m| &m.steps).collect::<Vec<_>>();
        assert_eq!(
            serde_json::to_value(steps).unwrap(),
            json!([
                {"kind":"thinking"},
                {"kind":"toolCall","name":"mcp__visualize__read_me","callIndex":0},
                {"kind":"toolResult","name":"mcp__visualize__read_me","callIndex":0,"failed":false},
                {"kind":"toolCall","name":"mcp__visualize__show_widget","callIndex":1},
                {"kind":"toolResult","name":"mcp__visualize__show_widget","callIndex":1,"failed":false},
                {"kind":"thinking"}
            ])
        );
        assert!(!serde_json::to_string(&messages).unwrap().contains("omit-"));
    };
    check(read());
    crate::access::update(Agent::Claude, None).unwrap();
    assert!(read().is_empty());
    let cowork = store(&standard).unwrap();
    let file = locate(&cowork, &standard, &page.rows[1].reference).unwrap();
    check(
        load(Agent::ClaudeDesktop, &standard, &cowork, &file, None)
            .unwrap()
            .0
            .turns,
    );
}

#[test]
fn doubao_recovers_task_requests_saved_separately_from_the_reply() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = store(root).unwrap();
    let folder = "Profile 2/.doubaowork/agent_mode/workspace/.sessions/321/agents/m_fixture/system";
    let path = format!("{folder}/assignment.md");
    let journal = format!("{folder}/trajectory.jsonl");
    let header = "# Assignment\n- Agent ID: m_fixture\n- Role: main\n- Assigned by: user\n- Created: 2026-12-08T00:00:00Z\n\n> append-only: fixture\n\n";
    let task = format!("{header}## [2026-12-08T10:01:00Z] 需求\nSuggested question\n");
    fixture(root, &path, &task);
    let read = || {
        let (rows, _) = entries(Agent::DoubaoWork, root, &home).unwrap();
        assert_eq!(rows.len(), 1);
        let (parsed, rev) = load(Agent::DoubaoWork, root, &home, &rows[0], None).unwrap();
        (
            parsed.turns.into_iter().map(|t| t.text).collect::<Vec<_>>(),
            rev,
        )
    };
    assert_eq!(read().0, ["Suggested question"]);
    fixture(root, &journal, r#"{"role":"assistant","content":"Reply"}"#);
    let (turns, first) = read();
    assert_eq!(turns, ["Suggested question", "Reply"]);
    fixture(
        root,
        &path,
        task.replace("Suggested question", "New question"),
    );
    let (turns, second) = read();
    assert_ne!(first, second);
    assert_eq!(turns, ["New question", "Reply"]);
    fixture(
        root,
        &path,
        task.replace("Assigned by: user", "Assigned by: agent"),
    );
    assert_eq!(read().0, ["Reply"]);
    fixture(root, &path, &task);
    fixture(root, &journal, "{\"role\":\"user\",\"content\":\"Suggested question\"}\n{\"role\":\"assistant\",\"content\":\"Reply\"}");
    assert_eq!(read().0, ["Suggested question", "Reply"]);
    fixture(
        root,
        &path,
        format!("{task}\n## [2026-12-08T10:02:00Z] 需求\nFollow-up\n"),
    );
    assert_eq!(read().0, ["Suggested question", "Reply", "Follow-up"]);
    compression::pack_fixture(&root.join(journal));
    assert_eq!(read().0, ["Suggested question", "Reply", "Follow-up"]);
    compression::pack_fixture(&root.join(path));
    assert_eq!(read().0, ["Suggested question", "Reply", "Follow-up"]);
}

#[test]
fn doubao_exposes_only_task_dialogue_across_real_profile_layouts() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let home = store(root).unwrap();
    let base = ".doubaowork/agent_mode/workspace/.sessions/123/agents/m_first";
    let path = format!("Default/{base}/system/trajectory.jsonl");
    fixture(root, &path, concat!(
        "{\"role\":\"system\",\"content\":\"internal rule\"}\n",
        "{\"role\":\"user\",\"content\":\"First question\"}\n",
        "{\"role\":\"assistant\",\"content\":null,\"tool_calls\":[{}]}\n",
        "{\"role\":\"tool\",\"content\":\"sensitive result\"}\n",
        "{\"role\":\"assistant\",\"content\":\"Visible answer\",\"reasoning_content\":\"internal thought\"}\n"
    ));
    for extra in [
        format!("Default/{base}/socket/findings.jsonl"),
        format!("Other/{base}/system/trajectory.jsonl"),
        format!("Profile abc/{base}/system/trajectory.jsonl"),
    ] {
        fixture(root, &extra, r#"{"role":"user","content":"Ignored"}"#);
    }
    let other = path
        .replace("Default", "Profile 2")
        .replace("/123/", "/456/");
    fixture(
        root,
        &other,
        "{\"role\":\"assistant\",\"content\":\"Task reply\"}\n",
    );
    let (rows, partial) = entries(Agent::DoubaoWork, root, &home).unwrap();
    assert!(!partial);
    assert_eq!(rows.len(), 2);
    let file = rows.iter().find(|f| f.id == "123").unwrap();
    assert_eq!(
        file.summary.as_ref().unwrap().0.as_deref(),
        Some("First question")
    );
    let (parsed, _) = load(Agent::DoubaoWork, root, &home, file, None).unwrap();
    assert_eq!(
        parsed
            .turns
            .iter()
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>(),
        ["First question", "Visible answer"]
    );
    assert!(!parsed.complete && !recycle_eligible(Agent::DoubaoWork, &file.path));
    fixture(
        root,
        &path.replace("m_first", "m_second"),
        "{\"role\":\"user\",\"content\":\"Separate run\"}\n",
    );
    let (rows, _) = entries(Agent::DoubaoWork, root, &home).unwrap();
    assert_eq!(rows.len(), 2);
}

#[test]
fn edition_history_keeps_dated_turns_across_rotations_without_promoting_idle_logs() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = store(root).unwrap();
    for agent in [Agent::Trae, Agent::TraeIntl] {
        let task = serde_json::json!({"sessionId":"one","session_id":"one","message_type":"task","user_message_context":{"query":"[{\"type\":\"text\",\"data\":{\"content\":\"Fixture question\"}}]","model_info":{"model":"fixture"}}});
        fixture(root,"20261126T100000/window1/renderer.1.log",format!("2026-11-26T10:00:00Z [info] [trae-chat-core] [MetadataHandler] received metadata {task}\n"));
        let list = || entries(agent, root, &home).unwrap().0;
        assert_eq!(list().len(), 1);
        let title = serde_json::json!({"chat_session_id":"one","title":"New title","updated_at":1795687201000_i64});
        fixture(root,"20261126T100000/window1/renderer.log",format!("2026-11-26T10:00:01Z [info] [trae-chat-core] [RealtimeEventService] Session updated: one local {title}\n2026-12-07T10:00:00Z [info] idle\n"));
        let rows = list();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].modified, 1795687200);
        let parsed = load(agent, root, &home, &rows[0], None).unwrap().0;
        assert_eq!(parsed.title.as_deref(), Some("New title"));
        assert_eq!(
            parsed
                .turns
                .iter()
                .map(|t| t.text.as_str())
                .collect::<Vec<_>>(),
            ["Fixture question"]
        );
        fs::remove_file(root.join("20261126T100000/window1/renderer.log")).unwrap();
    }
}

#[test]
fn edition_session_inventory_has_no_fabricated_activity() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = store(root).unwrap();
    let line = r#"2026-12-07T12:00:00Z [info] [trae-chat-core] [SessionStatusTrace] Session status changed {"source":"core.set","sessionId":"685cf837cfaa001122334455","nextStatus":5}"#;
    fixture(
        root,
        "20261207T120000/window1/renderer.log",
        format!(
            "{line}\n{}\n{}",
            line.replace("core.set", "other"),
            line.replace("685cf837cfaa001122334455", "draft")
        ),
    );
    for agent in [Agent::Trae, Agent::TraeIntl] {
        let (rows, _) = entries(agent, root, &home).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].modified, 0);
        assert!(load(agent, root, &home, &rows[0], None)
            .unwrap()
            .0
            .turns
            .is_empty());
    }
}

#[test]
fn visual_results_workbuddy_clipboard_and_presented_files_stay_scoped() {
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let cwd = root.join("project");
    let png = b"\x89PNG\r\n\x1a\nfixture";
    let hash = digest(png);
    let blob = format!("blobs/{}/{hash}.png", &hash[..2]);
    fixture(&root, &blob, png);
    let svg = r#"<svg viewBox="0 0 40 20"><circle r="5"/><script>bad()</script></svg>"#;
    fixture(&cwd, "result.svg", svg);
    let mut large_png = png.to_vec();
    large_png.resize(7 * 1024 * 1024, 0);
    fixture(&cwd, "result.png", &large_png);
    fixture(&root, "outside.svg", svg);
    let paths = json!([
        cwd.join("result.svg"),
        cwd.join("result.png"),
        cwd.join("missing.png"),
        root.join("outside.svg"),
        cwd.join("../outside.svg"),
        cwd.join("notes.txt")
    ]);
    let output = json!({"type":"present_files_result","files":paths}).to_string();
    let journal = [
        json!({"sessionId":"one","type":"session-meta"}),
        json!({"sessionId":"one","cwd":cwd,"type":"message","role":"user","content":[{"type":"image_blob_ref","blob_path":root.join(&blob),"blob_id":hash,"mime":"image/png","size":png.len()}]}),
        json!({"sessionId":"one","cwd":cwd,"type":"function_call","callId":"a","name":"present_files","arguments":json!({"files":paths}).to_string()}),
        json!({"sessionId":"one","cwd":cwd,"type":"function_call_result","callId":"a","name":"present_files","status":"completed","output":[{"type":"input_text","text":output}]}),
        json!({"sessionId":"one","cwd":cwd,"type":"function_call_result","callId":"other","name":"present_files","status":"completed","output":[{"type":"input_text","text":output}]}),
        json!({"sessionId":"one","type":"message","role":"assistant","content":"Progress"}),
        json!({"sessionId":"one","type":"message","role":"assistant","content":"Done: `result.svg`"}),
        json!({"sessionId":"one","type":"message","role":"user","content":"Again"}),
        json!({"sessionId":"one","cwd":cwd,"type":"function_call","callId":"b","name":"present_files","arguments":{"files":paths}}),
        json!({"sessionId":"one","cwd":cwd,"type":"function_call_result","callId":"b","name":"present_files","status":"completed","output":[{"type":"input_text","text":output}]}),
    ].map(|v| v.to_string()).join("\n");
    fixture(&root, "projects/test/one.jsonl", journal);
    for agent in [Agent::Workbuddy, Agent::WorkbuddyAi] {
        fixture(&root, &blob, png);
        let (rows, _) = entries(agent, &root, &home).unwrap();
        let read = || {
            let (parsed, _) = load(agent, &root, &home, &rows[0], None).unwrap();
            assert_eq!(parsed.turn_count(), Some(2));
            images::messages_with_assistant_roots(
                parsed.turns.into_iter(),
                std::slice::from_ref(&root),
                Some(&cwd),
                std::slice::from_ref(&cwd),
            )
        };
        let msgs = read();
        assert_eq!(
            msgs.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(),
            ["", "Progress", "Done: `result.svg`", "Again", ""]
        );
        assert_eq!(msgs[0].image_urls.len(), 1);
        assert!(native::valid_image(&msgs[0].image_urls[0]));
        assert_eq!(msgs[1].images, 0);
        assert_eq!(msgs[3].images, 0);
        for index in [2, 4] {
            assert_eq!(msgs[index].image_urls.len(), 2);
            assert!(svg::valid_svg_data_url(&msgs[index].image_urls[0]));
            assert!(native::valid_image(&msgs[index].image_urls[1]));
            assert!(msgs[index].images >= 2);
        }
        fixture(&root, &blob, b"\x89PNG\r\n\x1a\nchanged");
        assert!(read()[0].image_urls.is_empty());
    }
}

#[test]
fn visual_results_workbuddy_journals_keep_only_visible_widgets_in_both_editions() {
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = store(root).unwrap();
    let svg = r#"<svg width="100%" viewBox="0 0 40 20"><script>bad()</script><g><animateTransform attributeName="transform" type="rotate" dur="1s"/></g></svg>"#;
    let args = json!({"widget_code":svg}).to_string();
    let output = json!({"type":"visualizer_show_widget_result","success":true,"render_mode":"svg","widget_code":svg}).to_string();
    let journal = [
        json!({"sessionId":"one","type":"message","role":"user","content":"Draw"}),
        json!({"sessionId":"one","type":"message","role":"assistant","content":"Before"}),
        json!({"sessionId":"one","type":"function_call","callId":"a","name":"show_widget","arguments":args}),
        json!({"sessionId":"one","type":"function_call_result","callId":"a","name":"show_widget","status":"completed","output":{"type":"text","text":output}}),
        json!({"sessionId":"one","type":"message","role":"assistant","content":"After"}),
        json!({"sessionId":"one","type":"function_call","callId":"b","name":"show_widget","arguments":args}),
        json!({"sessionId":"one","type":"function_call_result","callId":"b","name":"show_widget","status":"incomplete"}),
        json!({"sessionId":"one","type":"function_call","callId":"c","name":"other","arguments":args}),
        json!({"sessionId":"one","type":"function_call","callId":"d","name":"show_widget","arguments":"{"}),
        json!({"sessionId":"one","type":"function_call","callId":"e","name":"show_widget","arguments":{"widget_code":"<html></html>"}}),
        json!({"sessionId":"one","type":"function_call","callId":"f","name":"show_widget","arguments":{"widget_code":svg}}),
    ].map(|v| v.to_string()).join("\n");
    fixture(root, "projects/test/one.jsonl", journal);
    for agent in [Agent::Workbuddy, Agent::WorkbuddyAi] {
        let (rows, _) = entries(agent, root, &home).unwrap();
        let (parsed, _) = load(agent, root, &home, &rows[0], None).unwrap();
        assert_eq!(parsed.turn_count(), Some(1));
        let messages = images::messages(parsed.turns.into_iter(), &[]);
        assert_eq!(
            messages.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(),
            ["Draw", "Before", "", "After", ""]
        );
        for index in [2, 4] {
            assert_eq!(messages[index].image_urls.len(), 1);
            assert!(svg::valid_svg_data_url(&messages[index].image_urls[0]));
        }
    }
}

#[test]
fn workbuddy_message_envelopes_project_only_the_authored_question() {
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let messages = [
        json!({"sessionId":"one","type":"session-meta"}),
        json!({"sessionId":"one","type":"message","role":"user","content":[{"type":"input_text","text":"<system-reminder type=\"context\">fixture setup</system-reminder>\n<user_query>What is 2 + 2?</user_query>"}]}),
        json!({"sessionId":"one","type":"message","role":"user","content":[{"type":"input_text","text":"<system-reminder>fixture context</system-reminder>"}]}),
        json!({"sessionId":"one","type":"message","role":"assistant","content":[{"type":"output_text","text":"Four."}]}),
    ].map(|v| v.to_string()).join("\n");
    fixture(&root, "projects/test/one.jsonl", messages);
    for agent in [Agent::Workbuddy, Agent::WorkbuddyAi] {
        let (rows, _) = entries(agent, &root, &home).unwrap();
        let (parsed, _) = load(agent, &root, &home, &rows[0], None).unwrap();
        assert_eq!(
            parsed
                .turns
                .iter()
                .map(|t| t.text.as_str())
                .collect::<Vec<_>>(),
            ["What is 2 + 2?", "Four."]
        );
    }
}

#[test]
#[serial_test::serial]
fn zcode_reads_the_selected_tasks_visible_messages_from_the_cli_wal() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap().join(".zcode");
    let root = base.join("v2");
    fs::create_dir_all(&root).unwrap();
    let index = rusqlite::Connection::open(root.join("tasks-index.sqlite")).unwrap();
    index
        .execute_batch(
            "CREATE TABLE hosts(host_id,kind); INSERT INTO hosts VALUES(1,'local');
        CREATE TABLE tasks(task_id,title,host_id,deleted,cli_deleted);
        INSERT INTO tasks VALUES('sess_one','Fixture',1,0,0);",
        )
        .unwrap();
    let home = store(&root).unwrap();
    let row = entries(Agent::Zcode, &root, &home)
        .unwrap()
        .0
        .pop()
        .unwrap();
    let read = || load(Agent::Zcode, &root, &home, &row, None).unwrap();
    assert_eq!(read().0.turn_count(), None);
    assert!(read().0.turns.is_empty());
    assert_eq!(
        read().0.body_unavailable,
        Some("sessionHistory.bodySourceMissing")
    );
    fs::create_dir_all(base.join("cli/db")).unwrap();
    let db = rusqlite::Connection::open(base.join("cli/db/db.sqlite")).unwrap();
    db.execute_batch(
        r#"PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
        CREATE TABLE session(id TEXT PRIMARY KEY,time_deleted INTEGER,revert TEXT);
        CREATE TABLE message(id,session_id,sequence,time_created,data);
        CREATE TABLE part(id,message_id,session_id,sequence,time_created,data);
        INSERT INTO session VALUES('sess_one',NULL,NULL),('one',NULL,NULL);
        INSERT INTO message VALUES
          ('a','sess_one',3,100,'{"role":"assistant"}'),
          ('q','sess_one',1,101,'{"role":"user"}'),
          ('s','sess_one',2,101,'{"role":"user","semantics":{"transcriptVisibility":"hidden"}}'),
          ('other','one',1,110,'{"role":"assistant"}');
        INSERT INTO part VALUES
          ('p2','a','sess_one',2,100,'{"type":"text","text":"second"}'),
          ('p1','a','sess_one',1,100,'{"type":"text","text":"first"}'),
          ('r','a','sess_one',0,100,'{"type":"reasoning","text":"internal"}'),
          ('q','q','sess_one',1,101,'{"type":"text","text":"Question?"}'),
          ('i','q','sess_one',2,101,'{"type":"text","text":"injected","synthetic":true}'),
          ('s','s','sess_one',1,101,'{"type":"text","text":"reminder"}'),
          ('m','other','one',1,110,'{"type":"text","text":"other session"}'),
          ('x','a','one',3,110,'{"type":"text","text":"mismatched session"}');"#,
    )
    .unwrap();
    db.execute("UPDATE session SET id='unrelated' WHERE id='sess_one'", [])
        .unwrap();
    assert!(!read().0.is_short());
    assert_eq!(read().0.turn_count(), None);
    db.execute("UPDATE session SET id='sess_one' WHERE id='unrelated'", [])
        .unwrap();
    let (parsed, rev) = read();
    assert!(parsed.is_short());
    assert_eq!(
        parsed
            .turns
            .iter()
            .map(|t| (t.role.as_str(), t.text.as_str()))
            .collect::<Vec<_>>(),
        [("user", "Question?"), ("assistant", "first\nsecond")]
    );
    db.execute_batch(r#"INSERT INTO message VALUES ('process','sess_one',2,102,'{"role":"assistant","finish":"tool-calls"}');
        INSERT INTO part VALUES
          ('p','process','sess_one',1,102,'{"type":"text","text":"Checking"}'),
          ('t','process','sess_one',2,102,'{"type":"tool","tool":"Read","state":{"status":"completed","output":"private"}}'),
          ('h','process','sess_one',3,102,'{"type":"tool","tool":"Hidden","ignored":true}');"#).unwrap();
    steps::verify("zcode", read().0, "first\nsecond", false);
    let with_steps = display_row(Agent::Zcode, &root, &home, &row, &mut 0).unwrap();
    for (term, expected) in [
        ("checking", true),
        ("read", true),
        ("private", false),
        ("hidden", false),
    ] {
        let query = HistorySearch {
            text: term.into(),
            project: None,
        };
        assert_eq!(
            query.matches(&with_steps, &root, &home, &row).unwrap(),
            expected,
            "{term}"
        );
    }
    varyai_backend::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    db.execute_batch(r#"UPDATE part SET data='{"type":"tool","tool":"Bash","state":{"status":"completed","input":{"command":"printf fixture"},"output":"command fixture"}}' WHERE id='t';"#).unwrap();
    let view = serde_json::to_value(images::messages(read().0.turns.into_iter(), &[])).unwrap();
    let activity = view
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|message| message["steps"].as_array().into_iter().flatten());
    assert!(activity
        .clone()
        .any(|step| step["command"] == "printf fixture"));
    assert!(activity
        .clone()
        .any(|step| step["output"] == "command fixture"));
    db.execute_batch(
        "DELETE FROM part WHERE message_id='process'; DELETE FROM message WHERE id='process';",
    )
    .unwrap();
    let listed = display_row(Agent::Zcode, &root, &home, &row, &mut 0).unwrap();
    db.execute("UPDATE message SET data=json_set(data,'$.modelId','fixture','$.tokens',json('{\"input\":8,\"output\":3,\"reasoning\":1,\"cache\":{\"read\":2,\"write\":1}}')) WHERE id='a'", []).unwrap();
    let usage_page = list_page(
        Agent::Zcode,
        0,
        &[(&root, home.try_clone().unwrap())],
        &Default::default(),
        None,
    )
    .unwrap();
    let tokens = &usage_page.rows[0].native_usage["fixture"];
    assert_eq!(
        (
            tokens.input_tokens,
            tokens.output_tokens,
            tokens.cache_read_tokens,
            tokens.cache_creation_tokens
        ),
        (8, 4, 2, 1)
    );
    assert!(usage_page.rows[0].cost_usd.is_none());
    for (term, expected) in [("second", true), ("reminder", false)] {
        let search = HistorySearch {
            text: term.into(),
            project: None,
        };
        assert_eq!(
            search.matches(&listed, &root, &home, &row).unwrap(),
            expected
        );
    }
    db.execute(
        "UPDATE part SET data=json_set(data,'$.text','edited') WHERE id='p2'",
        [],
    )
    .unwrap();
    assert_ne!(read().1, rev);
    db.execute_batch(
        r#"INSERT INTO message VALUES ('q2','sess_one',4,110,'{"role":"user"}');
        INSERT INTO part VALUES ('f','q2','sess_one',1,110,'{"type":"file"}');"#,
    )
    .unwrap();
    assert_eq!(read().0.turn_count(), Some(2));
    assert!(!read().0.is_short());
    db.execute(
        "UPDATE session SET revert=json_object('messageID','a','partID','p2') WHERE id='sess_one'",
        [],
    )
    .unwrap();
    assert_eq!(read().0.turn_count(), None);
    assert_eq!(read().0.turns[1].text, "first");
    db.execute(
        "UPDATE session SET time_deleted=111 WHERE id='sess_one'",
        [],
    )
    .unwrap();
    assert_eq!(read().0.turn_count(), None);
    db.execute_batch(
        "UPDATE session SET time_deleted=NULL, revert=NULL WHERE id='sess_one';
        DELETE FROM message WHERE session_id='sess_one';",
    )
    .unwrap();
    assert_eq!(read().0.turn_count(), Some(0));
    assert!(read().0.turns.is_empty());
}

#[test]
fn zcode_keeps_untitled_tasks_and_orders_by_each_tasks_native_activity() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let db = rusqlite::Connection::open(root.join("tasks-index.sqlite")).unwrap();
    db.execute_batch("CREATE TABLE hosts(host_id,kind); INSERT INTO hosts VALUES(1,'local');
        CREATE TABLE tasks(task_id,title,cli_title,workspace_path,updated_at,cli_updated_at,cli_created_at,host_id,deleted,cli_deleted);
        INSERT INTO tasks VALUES
            ('sess_new','', 'CLI title','/fixture',0,1700000200000,1700000000000,1,0,0),
            ('sess_empty',NULL,NULL,'/fixture',1700000100000,0,NULL,1,0,0),
            ('sess_created',NULL,NULL,'/fixture',NULL,NULL,1700000000000,1,0,0),
            ('sess_undated',NULL,NULL,'/fixture',0,NULL,NULL,1,0,0);").unwrap();
    let roots = [(root.as_path(), store(&root).unwrap())];
    let page = list_page(Agent::Zcode, 0, &roots, &Default::default(), None).unwrap();
    assert!(!page.partial);
    assert_eq!(
        page.rows
            .iter()
            .map(|r| (r.native_id.as_str(), r.updated))
            .collect::<Vec<_>>(),
        [
            ("new", 1700000200),
            ("empty", 1700000100),
            ("created", 1700000000),
            ("undated", 0)
        ]
    );
    assert_eq!(page.rows[0].title.as_deref(), Some("CLI title"));
    assert_eq!(page.rows[0].project.as_deref(), Some("/fixture"));
}

#[test]
#[serial_test::serial]
fn openclaw_sqlite_keeps_terminal_pairs_inside_the_active_window() {
    use serde_json::json;
    varyai_backend::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let path = "agents/main/agent/openclaw-agent.sqlite";
    fixture(&root, path, "");
    let db = rusqlite::Connection::open(root.join(path)).unwrap();
    db.execute_batch("CREATE TABLE session_nodes(session_key,current_session_id,display_name,label,updated_at,archived_at);
        CREATE TABLE session_windows(session_id,model,display_name);
        CREATE TABLE session_transcript_active_events(session_id,active_position,event_seq,message_position);
        CREATE TABLE transcript_events(session_id,seq,event_json TEXT,created_at);
        INSERT INTO session_nodes VALUES('agent:main:main','one',NULL,'Test chat',1700000000000,NULL);
        INSERT INTO session_windows VALUES('one',NULL,NULL);").unwrap();
    let events = [
        json!({"type":"message","id":"old","message":{"role":"assistant","content":[{"type":"toolCall","id":"orphan","name":"exec","arguments":{"command":"omit-old"}}]}}),
        json!({"type":"reset","firstKeptEntryId":null}),
        json!({"type":"message","id":"prompt","message":{"role":"user","content":"Question"}}),
        json!({"type":"message","id":"call","message":{"role":"assistant","content":[{"type":"toolCall","id":"c","name":"exec","arguments":{"command":"printf fixture"}}]}}),
        json!({"type":"message","id":"stray","message":{"role":"toolResult","toolName":"exec","toolCallId":"orphan","content":"omit-unmatched"}}),
        json!({"type":"message","id":"result","message":{"role":"toolResult","toolName":"exec","toolCallId":"c","content":[{"type":"text","text":"fixture output"}]}}),
        json!({"type":"message","id":"reply","message":{"role":"assistant","content":"Answer"}}),
    ];
    for (n, event) in events.iter().enumerate() {
        db.execute(
            "INSERT INTO transcript_events VALUES('one',?1,?2,1700000000000)",
            rusqlite::params![n, event.to_string()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO session_transcript_active_events VALUES('one',?1,?1,?2)",
            rusqlite::params![n, (n != 1).then_some(n)],
        )
        .unwrap();
    }
    let home = store(&root).unwrap();
    let rows = entries(Agent::Openclaw, &root, &home).unwrap().0;
    let (parsed, _) = load(Agent::Openclaw, &root, &home, &rows[0], None).unwrap();
    let view = serde_json::to_value(images::messages(parsed.turns.into_iter(), &[])).unwrap();
    let answer = &view[1];
    assert_eq!(answer["text"], "Answer");
    assert_eq!(answer["steps"][0]["command"], "printf fixture");
    assert_eq!(answer["steps"][1]["output"], "fixture output");
    assert!(!view.to_string().contains("omit-"));
}

#[test]
fn openclaw_sqlite_follows_live_session_and_visible_transcript_positions() {
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let path = "agents/main/agent/openclaw-agent.sqlite";
    fixture(&root, path, "");
    let db = rusqlite::Connection::open(root.join(path)).unwrap();
    db.execute_batch("CREATE TABLE session_nodes(session_key,current_session_id,display_name,label,updated_at,archived_at);
        CREATE TABLE session_windows(session_id,model,display_name);
        CREATE TABLE session_transcript_active_events(session_id,active_position,event_seq,message_position);
        CREATE TABLE transcript_events(session_id,seq,event_json TEXT,event_zstd BLOB,created_at);
        INSERT INTO session_nodes VALUES('agent:main:main','live',NULL,'Test chat',1700000000000,NULL),('agent:main:hidden','archived',NULL,NULL,1,1);
        INSERT INTO session_windows VALUES('live','Test model',NULL),('archived',NULL,NULL),('previous',NULL,NULL);
        CREATE TABLE session_transcript_index_state(session_id,indexed_seq,needs_rebuild);
        INSERT INTO session_transcript_index_state VALUES('live',5,0);
        INSERT INTO session_transcript_active_events VALUES('live',0,0,0),('live',1,1,1),('live',2,3,2),('live',3,4,NULL),('live',4,5,3);
        INSERT INTO transcript_events VALUES('live',4,'{\"type\":\"reset\",\"firstKeptEntryId\":\"e1\"}',NULL,1700000000000);").unwrap();
    for (seq, role, content) in [
        (0, "user", "Before reset"),
        (1, "user", "Question"),
        (2, "assistant", "Abandoned reply"),
        (3, "assistant", "Answer"),
        (5, "user", "After reset"),
    ] {
        let event = json!({"type":"message","id":format!("e{seq}"),"message":{"role":role,"content":[{"type":"text","text":content}],"model":"fixture-model","usage":{"input":8,"output":3,"cost":{"total":0.0012}}}}).to_string();
        let packed = (seq == 3).then(|| zstd::encode_all(event.as_bytes(), 1).unwrap());
        db.execute(
            "INSERT INTO transcript_events VALUES('live',?1,?2,?3,1700000000000)",
            rusqlite::params![seq, (seq != 3).then_some(event), packed],
        )
        .unwrap();
    }
    fixture(
        &root,
        "agents/main/sessions/previous.jsonl",
        r#"{"type":"session","id":"previous"}"#,
    );
    let home = store(&root).unwrap();
    let (rows, partial) = entries(Agent::Openclaw, &root, &home).unwrap();
    assert!(!partial);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "live");
    assert_eq!(rows[0].model.as_deref(), Some("Test model"));
    let mut budget = MAX_BYTES;
    let (cost, usage) = openclaw_card_usage(&root, &home, &rows[0], &mut budget).unwrap();
    assert_eq!(cost.as_deref(), Some("0.0012"));
    assert_eq!(usage["fixture-model"].input_tokens, 8);
    assert!(budget < MAX_BYTES);
    let (parsed, _) = load(Agent::Openclaw, &root, &home, &rows[0], None).unwrap();
    assert_eq!(
        parsed
            .turns
            .iter()
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>(),
        ["Question", "Answer", "After reset"]
    );
    assert_eq!(parsed.turn_count(), Some(2));
    assert!(!parsed.is_short());
    db.execute(
        "UPDATE transcript_events SET event_json='{\"type\":\"reset\"}' WHERE seq=4",
        [],
    )
    .unwrap();
    let (parsed, _) = load(Agent::Openclaw, &root, &home, &rows[0], None).unwrap();
    assert!(parsed.is_short());
    assert_eq!(parsed.turn_count(), Some(1));
    assert_eq!(parsed.turns.len(), 1);
    assert_eq!(parsed.turns[0].text, "After reset");
    let attachment = json!({"type":"message","id":"e5","message":{"role":"user","content":[]}});
    db.execute(
        "UPDATE transcript_events SET event_json=?1 WHERE seq=5",
        [attachment.to_string()],
    )
    .unwrap();
    let (parsed, _) = load(Agent::Openclaw, &root, &home, &rows[0], None).unwrap();
    assert_eq!(parsed.turn_count(), Some(1));
    assert!(parsed.turns.is_empty());
    db.execute(
        "UPDATE transcript_events SET event_json=?1 WHERE seq=4",
        [json!({"type":"reset","firstKeptEntryId":"missing"}).to_string()],
    )
    .unwrap();
    let (parsed, _) = load(Agent::Openclaw, &root, &home, &rows[0], None).unwrap();
    assert_eq!(parsed.turn_count(), None);
    assert!(!parsed.is_short());
    db.execute(
        "UPDATE session_transcript_index_state SET needs_rebuild=1",
        [],
    )
    .unwrap();
    assert!(load(Agent::Openclaw, &root, &home, &rows[0], None).is_err());
    let mut budget = MAX_BYTES;
    assert!(openclaw_card_usage(&root, &home, &rows[0], &mut budget).is_none());
}

#[test]
fn hermes_prices_only_reconciled_main_conversation_model_usage() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let db = rusqlite::Connection::open(root.join("state.db")).unwrap();
    db.execute_batch("CREATE TABLE sessions(id,title,input_tokens,output_tokens,cache_read_tokens,cache_write_tokens,estimated_cost_usd,cost_status);
        CREATE TABLE session_model_usage(session_id,model,task,input_tokens,output_tokens,cache_read_tokens,cache_write_tokens);
        INSERT INTO sessions VALUES('ok','A',20,6,8,2,0,'unknown'),('partial','B',30,4,0,0,0,'unknown');
        INSERT INTO session_model_usage VALUES('ok','first','',12,4,3,1),('ok','second','',8,2,5,1),
        ('ok','side','title_generation',99,10,0,0),('partial','first','',10,4,0,0);").unwrap();
    let rows = list_page(
        Agent::Hermes,
        0,
        &[(&root, store(&root).unwrap())],
        &Default::default(),
        None,
    )
    .unwrap()
    .rows;
    let usage = &rows
        .iter()
        .find(|r| r.native_id == "ok")
        .unwrap()
        .native_usage;
    assert_eq!(usage.len(), 2);
    assert_eq!(usage["first"].input_tokens, 12);
    assert_eq!(usage["second"].cache_read_tokens, 5);
    let pricing = varyai_backend::database::Database::memory().unwrap();
    let conn = pricing.conn.lock().unwrap();
    conn.execute("INSERT INTO model_pricing(model_id,display_name,input_cost_per_million,output_cost_per_million,cache_read_cost_per_million,cache_creation_cost_per_million)
        VALUES('first','First','1','2','3','4'),('second','Second','2','3','4','5')", []).unwrap();
    assert_eq!(
        usage::estimate(&conn, usage, &HashMap::new()).as_deref(),
        Some("0.00008")
    );
    assert!(rows
        .iter()
        .find(|r| r.native_id == "partial")
        .unwrap()
        .native_usage
        .is_empty());
    db.execute(
        "UPDATE sessions SET estimated_cost_usd=0.25,cost_status='estimated' WHERE id='ok'",
        [],
    )
    .unwrap();
    let page = list_page(
        Agent::Hermes,
        0,
        &[(&root, store(&root).unwrap())],
        &Default::default(),
        None,
    )
    .unwrap();
    let priced = page.rows.iter().find(|r| r.native_id == "ok").unwrap();
    assert_eq!(priced.cost_usd.as_deref(), Some("0.25"));
    assert_eq!(priced.cost_status, Some(usage::CostStatus::Estimated));
    assert_eq!(priced.native_usage["first"].input_tokens, 12);
    assert_eq!(priced.native_usage["second"].cache_read_tokens, 5);
}

#[test]
fn hermes_local_cache_scope_counts_existing_redactions_on_the_owning_conversation() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let db = rusqlite::Connection::open(root.join("state.db")).unwrap();
    db.execute_batch("CREATE TABLE sessions(id TEXT PRIMARY KEY,source,session_key,chat_id,parent_session_id);
        CREATE TABLE conversation_generations(source,session_key,generation);
        INSERT INTO sessions VALUES ('local-first','local','agent:main:local:dm:local-first','local-first',NULL),
          ('local-other','local','agent:main:local:dm:local-other','local-other',NULL),
          ('local-child','local','agent:main:local:dm:local-child','local-child','local-first');
        INSERT INTO conversation_generations VALUES ('cli','agent:main:local:dm:local-other',2);").unwrap();
    let mut page = list_page(
        Agent::Hermes,
        0,
        &[(&root, store(&root).unwrap())],
        &Default::default(),
        None,
    )
    .unwrap();
    let audit = varyai_backend::database::Database::memory().unwrap();
    let conn = audit.extension_connection().lock().unwrap();
    let declared = format!(
        "hermes_gwk_{}",
        &digest(b"cli|agent:main:local:dm:local-first|")[..24]
    );
    let other = format!(
        "hermes_gwk_{}",
        &digest(b"cli|agent:main:local:dm:local-other|2")[..24]
    );
    for (i, id, action) in [(1, &declared, "redact"), (2, &other, "audit")] {
        conn.execute("INSERT INTO security_audit_logs(id,timestamp,request_id,app_type,provider_id,rule_id,rule_name,rule_category,risk_level,action_taken,session_id,matched_snippet_masked)
            VALUES (?1,1,'fixture','hermes','fixture','fixture','fixture','pii','warning',?3,?2,'[masked]')",rusqlite::params![i,id,action]).unwrap();
    }
    conn.execute(
        "INSERT INTO security_history_redactions VALUES(1,'hermes','hermes_local-first')",
        [],
    )
    .unwrap();
    drop(conn);
    let store = varyai_backend::proxy::intent::trace::Store::default();
    for linked in [true, false] {
        if !linked {
            audit
                .extension_connection()
                .lock()
                .unwrap()
                .execute("DELETE FROM security_history_redactions", [])
                .unwrap();
        }
        usage::native(&audit, &store, Agent::Hermes, &mut page.rows, None);
        assert!(page
            .rows
            .iter()
            .all(|r| serde_json::to_value(&r.metrics).unwrap()["redactions"]
                == u64::from(r.native_id == "local-first")));
    }
}

#[test]
fn hermes_uses_its_sessions_recorded_price_and_fractional_message_clock() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let db = rusqlite::Connection::open(root.join("state.db")).unwrap();
    db.execute_batch("CREATE TABLE sessions(id,title,last_activity_at,started_at,actual_cost_usd,estimated_cost_usd,cost_status);
      INSERT INTO sessions VALUES('priced','Test',1700000900.0,1700000000.0,0.017,0.025,'actual'),('unknown','Other',1700000100.0,1700000000.0,NULL,0.0,'unknown');
      CREATE TABLE messages(session_id,role,content,timestamp);
      INSERT INTO messages VALUES('priced','user','Fixture',1700000900.125);").unwrap();
    let page = list_page(
        Agent::Hermes,
        0,
        &[(&root, home)],
        &Default::default(),
        None,
    )
    .unwrap();
    assert_eq!(page.rows[0].cost_usd.as_deref(), Some("0.017"));
    assert_eq!(page.rows[0].cost_status, Some(usage::CostStatus::Complete));
    assert_eq!(page.rows[0].updated, 1700000900);
    assert!(page.rows[1].cost_usd.is_none());
    assert!(page.rows[1].cost_status.is_none());
}

#[test]
fn qoder_and_kimi_short_selection_counts_native_prompts_conservatively() {
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    for count in [1usize, 2] {
        let qoder=(0..count).map(|i|json!({"type":"user","sessionId":"chat","uuid":format!("u{i}"),"parentUuid":i.checked_sub(1usize).map(|n|format!("u{n}")),"message":{"role":"user","content":"Expanded context"},"origin":{"kind":"human"},"humanInput":{"text":"Authored title"}}).to_string()).collect::<Vec<_>>().join("\n");
        fixture(&root, "projects/p/chat.jsonl", qoder);
        fixture(
            &root,
            "sessions/p/chat/state.json",
            r#"{"id":"chat","cwd":"/p"}"#,
        );
        fixture(&root,"sessions/p/chat/agents/main/wire.jsonl",(0..count).map(|_|json!({"type":"turn.prompt","time":1700000000123i64,"origin":{"kind":"user"},"input":"Fixture"}).to_string()).collect::<Vec<_>>().join("\n"));
        for agent in [Agent::Qoder, Agent::Kimi] {
            let (rows, _) = entries(agent, &root, &home).unwrap();
            assert_eq!(
                load(agent, &root, &home, &rows[0], None)
                    .unwrap()
                    .0
                    .turn_count(),
                Some(count)
            );
            if agent == Agent::Qoder {
                assert_eq!(
                    files::prompt_title(agent, &home, &rows[0], &mut { MAX_BYTES }).as_deref(),
                    Some("Authored title")
                );
            } else {
                let (p, _) = load(agent, &root, &home, &rows[0], None).unwrap();
                assert_eq!(p.turns[0].at, "1700000000123");
            }
        }
    }
}

#[test]
fn workbuddy_prices_token_only_steps_without_counting_tool_mirrors_twice() {
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let alias = format!("model-{}", "a".repeat(64));
    let message = json!({"sessionId":"fixture","type":"message","role":"assistant","providerData":{"model":alias,"conversationRequestId":"request","stepSeq":1,"rawUsage":{"prompt_tokens":25,"completion_tokens":5,"prompt_tokens_details":{"cached_tokens":10}}}});
    let mut tool = message.clone();
    tool["type"] = json!("function_call");
    fixture(
        root,
        "projects/p/fixture.jsonl",
        format!("{message}\n{tool}"),
    );
    for agent in [Agent::Workbuddy, Agent::WorkbuddyAi] {
        let page = list_page(
            agent,
            0,
            &[(root, store(root).unwrap())],
            &Default::default(),
            None,
        )
        .unwrap();
        let tokens = &page.rows[0].native_usage[&alias];
        assert_eq!(
            (
                tokens.input_tokens,
                tokens.cache_read_tokens,
                tokens.output_tokens
            ),
            (15, 10, 5)
        );
    }
}

#[test]
fn doubao_active_catalog_filters_archived_tasks_and_lists_account_projects() {
    fn varint(mut n: usize, buf: &mut Vec<u8>) {
        while n >= 128 {
            buf.push((n as u8) | 128);
            n >>= 7;
        }
        buf.push(n as u8);
    }
    fn string(s: &str, b: &mut Vec<u8>) {
        b.push(b'"');
        varint(s.len(), b);
        b.extend(s.as_bytes());
    }
    fn value(v: &Value, b: &mut Vec<u8>) {
        match v {
            Value::String(s) => string(s, b),
            Value::Array(a) => {
                b.push(b'A');
                varint(a.len(), b);
                for v in a {
                    value(v, b)
                }
                b.extend([b'$', 0]);
                varint(a.len(), b);
            }
            Value::Object(o) => {
                b.push(b'o');
                for (k, v) in o {
                    string(k, b);
                    value(v, b)
                }
                b.push(b'{');
                varint(o.len(), b);
            }
            Value::Bool(v) => b.push(if *v { b'T' } else { b'F' }),
            _ => panic!("unsupported fixture value"),
        }
    }
    fn physical(data: &[u8]) -> Vec<u8> {
        let crc = crc32c::crc32c_append(crc32c::crc32c(&[1]), data)
            .rotate_right(15)
            .wrapping_add(0xa282ead8);
        [
            crc.to_le_bytes().as_slice(),
            &(data.len() as u16).to_le_bytes(),
            &[1],
            data,
        ]
        .concat()
    }
    fn batch(items: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
        let mut b = 1u64.to_le_bytes().to_vec();
        b.extend((items.len() as u32).to_le_bytes());
        for (k, v) in items {
            b.push(1);
            varint(k.len(), &mut b);
            b.extend(k);
            varint(v.len(), &mut b);
            b.extend(v);
        }
        physical(&b)
    }
    let root = tempfile::tempdir().unwrap();
    let db = "Default/IndexedDB/chrome_doubaowork-chat_0.indexeddb.leveldb";
    fixture(root.path(), &format!("{db}/CURRENT"), "MANIFEST-000001\n");
    fixture(
        root.path(),
        &format!("{db}/MANIFEST-000001"),
        physical(&[
            1, 8, b'i', b'd', b'b', b'_', b'c', b'm', b'p', b'1', 2, 0, 3, 2, 4, 0,
        ]),
    );
    let overall = serde_json::json!({"schema":"conversation-list-data-overall-v2","uid":"fixture","data":{"conversations":[{"conversation_id":"100","name":"Account fixture","project_reference":{"project_id":"22"}},{"conversation_id":"200","conversation_status":"8"}],"hasMore":false}});
    let projects = serde_json::json!({"schema":"conversation-list-data-project-v4","uid":"fixture","data":{"projects":[{"project":{"projectId":"22","name":"Test project"},"conversations":[]}]}});
    let write_docs = |docs: &[(u8, &Value)]| {
        let mut rows = vec![(
            vec![0, 1, 0, 0, 50, 2, 0],
            "conversationListDataSnapshots"
                .encode_utf16()
                .flat_map(u16::to_be_bytes)
                .collect::<Vec<_>>(),
        )];
        rows.push((vec![0, 2, 0, 0, 50, 2, 0], rows[0].1.clone()));
        for (i, (db_id, doc)) in docs.iter().enumerate() {
            let mut body = vec![1, 255, 21, 254];
            body.extend([0; 12]);
            body.extend([255, 15]);
            value(doc, &mut body);
            rows.push((vec![0, *db_id, 2, 1, i as u8], body));
        }
        fixture(root.path(), &format!("{db}/000003.log"), batch(&rows));
    };
    let devices = serde_json::json!({"schema":"conversation-list-data-device-group-v1","uid":"fixture","data":{"devices":[{"conversations":[{"conversation_id":"400","name":"Device card"},{"conversation_id":"200","name":"Archived in overall"}]}],"hasMore":false}});
    let stale = serde_json::json!({"schema":"conversation-list-data-non-device-v1","uid":"fixture","data":{"conversations":[{"conversation_id":"300","name":"Removed before overall refresh"}],"hasMore":false}});
    let previous_account = serde_json::json!({"schema":"conversation-list-data-overall-v2","uid":"previous","data":{"conversations":[{"conversation_id":"500","name":"Previous account only"}],"hasMore":false}});
    write_docs(&[
        (2, &previous_account),
        (1, &stale),
        (1, &overall),
        (1, &projects),
        (1, &devices),
    ]);
    for id in ["200", "300"] {
        fixture(root.path(),&format!("Default/.doubaowork/agent_mode/workspace/.sessions/{id}/agents/m_run/system/trajectory.jsonl"),r#"{"role":"user","content":"Old question"}"#);
    }
    let home = store(root.path()).unwrap();
    let (rows, partial) = entries(Agent::DoubaoWork, root.path(), &home).unwrap();
    assert!(!partial);
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|row| row.id == "400"));
    let row = rows.iter().find(|row| row.id == "100").unwrap();
    assert_eq!(
        row.summary.as_ref().unwrap(),
        &(Some("Account fixture".into()), Some("Test project".into()))
    );
    let (detail, _) = load(Agent::DoubaoWork, root.path(), &home, row, None).unwrap();
    assert!(detail.turns.is_empty() && !detail.complete);
    assert_eq!(detail.turn_count(), None);
    assert_eq!(doubao_account_owner(&home, row).unwrap(), "fixture");

    fixture(root.path(), "Default/.doubaowork/agent_mode/workspace/.sessions/100/agents/m_run/system/trajectory.jsonl",
        "{\"role\":\"user\",\"content\":\"Continued from a local folder\"}\n{\"role\":\"assistant\",\"content\":\"New reply\"}\n");
    fixture(root.path(), "Default/.doubaowork/agent_mode/workspace/.sessions/100/agents/m_run/system/assignment.md",
        "# Assignment\n- Agent ID: m_run\n- Assigned by: user\n- Role: main\n> append-only: true\n\n## [2026-12-21T01:00:00Z] 需求\nContinued from assignment\n");
    let (rows, partial) = entries(Agent::DoubaoWork, root.path(), &home).unwrap();
    assert!(!partial);
    assert_eq!(rows.len(), 2);
    let row = rows.iter().find(|row| row.id == "100").unwrap();
    assert_eq!(
        row.summary.as_ref().unwrap(),
        &(Some("Account fixture".into()), Some("Test project".into()))
    );
    let (detail, _) = load(Agent::DoubaoWork, root.path(), &home, row, None).unwrap();
    assert_eq!(detail.title.as_deref(), Some("Account fixture"));
    assert_eq!(detail.turns[0].text, "Continued from a local folder");
    assert_eq!(detail.turns[1].text, "New reply");

    // When the sidebar entry has an empty name, fall back to the local task title.
    let unnamed = serde_json::json!({"schema":"conversation-list-data-overall-v2","uid":"fixture","data":{"conversations":[{"conversation_id":"100","name":"","project_reference":{"project_id":"22"}},{"conversation_id":"200","conversation_status":"8"}],"hasMore":false}});
    write_docs(&[(1, &unnamed), (1, &projects), (1, &devices)]);
    let (rows, partial) = entries(Agent::DoubaoWork, root.path(), &home).unwrap();
    assert!(!partial);
    let row = rows.iter().find(|row| row.id == "100").unwrap();
    assert_eq!(
        row.summary.as_ref().unwrap(),
        &(
            Some("Continued from assignment".into()),
            Some("Test project".into())
        )
    );
    let (detail, _) = load(Agent::DoubaoWork, root.path(), &home, row, None).unwrap();
    assert_eq!(detail.title.as_deref(), Some("Continued from assignment"));
}

#[test]
fn t3_native_thread_scope_uses_explicit_codex_binding() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    conn.execute_batch("CREATE TABLE orchestration_v2_projection_provider_threads(thread_id TEXT,payload_json TEXT);").unwrap();
    conn.execute("INSERT INTO orchestration_v2_projection_provider_threads VALUES(?1,?2)",rusqlite::params!["app-thread",serde_json::json!({"appThreadId":"app-thread","nativeThreadRef":{"driver":"codex","nativeId":"native-thread","strength":"strong"}}).to_string()]).unwrap();
    assert_eq!(
        indexes::t3_audit_scope(&conn, "app-thread").as_deref(),
        Some("t3code_native-thread")
    );
    assert!(indexes::t3_audit_scope(&conn, "foreign").is_none());
}

#[test]
fn t3_usage_and_match_key_correlate_through_codex_native_thread_binding() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let t3_db = rusqlite::Connection::open(root.join("statev2.sqlite")).unwrap();
    let native_active = "019a1111-1111-7111-8111-111111111111";
    let native_older = "019a2222-2222-7222-8222-222222222222";
    let native_unpriced = "019a3333-3333-7333-8333-333333333333";
    let native_shared = "019a5555-5555-7555-8555-555555555555";
    let native_weak = "019a6666-6666-7666-8666-666666666666";
    t3_db
        .execute_batch(
            "CREATE TABLE orchestration_v2_projection_threads(
                thread_id TEXT PRIMARY KEY,
                title TEXT,
                active_provider_thread_id TEXT,
                updated_at TEXT,
                deleted_at TEXT,
                payload_json TEXT
            );
            CREATE TABLE orchestration_v2_projection_provider_threads(
                provider_thread_id TEXT PRIMARY KEY,
                thread_id TEXT,
                updated_at TEXT,
                payload_json TEXT
            );",
        )
        .unwrap();
    for (tid, title, active_pt, model) in [
        (
            "thread-modern",
            "Modern",
            "pt-active",
            "zai-org/GLM-5.3-Flash-Fixture-4",
        ),
        (
            "thread-unpriced",
            "Unpriced",
            "pt-unpriced",
            "zai-org/GLM-5-FP8-Fixture-2",
        ),
        (
            "thread-shared-a",
            "Shared A",
            "pt-shared-a",
            "zai-org/GLM-5.3-Flash-Fixture-4",
        ),
        (
            "thread-shared-b",
            "Shared B",
            "pt-shared-b",
            "zai-org/GLM-5.3-Flash-Fixture-4",
        ),
        (
            "thread-weak",
            "Weak",
            "pt-weak",
            "zai-org/GLM-5.3-Flash-Fixture-4",
        ),
    ] {
        t3_db
            .execute(
                "INSERT INTO orchestration_v2_projection_threads VALUES(?1,?2,?3,'2026-12-14T00:00:00Z',NULL,?4)",
                rusqlite::params![
                    tid,
                    title,
                    active_pt,
                    serde_json::json!({"modelSelection":{"model":model}}).to_string()
                ],
            )
            .unwrap();
    }
    for (pt_id, tid, updated, driver, native_id, strength) in [
        (
            "pt-older",
            "thread-modern",
            "2026-12-14T00:00:01Z",
            "codex",
            native_older,
            "strong",
        ),
        (
            "pt-active",
            "thread-modern",
            "2026-12-14T00:00:02Z",
            "codex",
            native_active,
            "strong",
        ),
        (
            "pt-unpriced",
            "thread-unpriced",
            "2026-12-14T00:00:03Z",
            "codex",
            native_unpriced,
            "strong",
        ),
        (
            "pt-shared-a",
            "thread-shared-a",
            "2026-12-14T00:00:04Z",
            "codex",
            native_shared,
            "strong",
        ),
        (
            "pt-shared-b",
            "thread-shared-b",
            "2026-12-14T00:00:05Z",
            "codex",
            native_shared,
            "strong",
        ),
        (
            "pt-weak",
            "thread-weak",
            "2026-12-14T00:00:06Z",
            "codex",
            native_weak,
            "weak",
        ),
    ] {
        t3_db
            .execute(
                "INSERT INTO orchestration_v2_projection_provider_threads VALUES(?1,?2,?3,?4)",
                rusqlite::params![
                    pt_id,
                    tid,
                    updated,
                    serde_json::json!({
                        "appThreadId": tid,
                        "nativeThreadRef": {
                            "driver": driver,
                            "nativeId": native_id,
                            "strength": strength
                        }
                    })
                    .to_string()
                ],
            )
            .unwrap();
    }
    drop(t3_db);

    let mut page = list_page(
        Agent::T3code,
        0,
        &[(&root, store(&root).unwrap())],
        &Default::default(),
        None,
    )
    .unwrap();
    let db = varyai_backend::database::Database::memory().unwrap();
    let traces = varyai_backend::proxy::intent::trace::Store::default();
    let active_sid = format!(
        "history v1:{}",
        traces.history_match_key("t3code", native_active)
    );
    let unpriced_sid = format!(
        "history v1:{}",
        traces.history_match_key("t3code", native_unpriced)
    );
    let shared_sid = format!(
        "history v1:{}",
        traces.history_match_key("t3code", native_shared)
    );
    let weak_sid = format!(
        "history v1:{}",
        traces.history_match_key("t3code", native_weak)
    );
    {
        let conn = db.conn.lock().unwrap();
        for (req, sid, model, input, output, cached, cost) in [
            (
                "req-active",
                active_sid.as_str(),
                "zai-org/GLM-5.3-Flash",
                100,
                20,
                50,
                "0.012",
            ),
            (
                "req-older",
                &format!("t3code_{native_older}"),
                "zai-org/GLM-5.3-Flash",
                40,
                10,
                0,
                "0.008",
            ),
            (
                "req-unpriced",
                unpriced_sid.as_str(),
                "zai-org/GLM-5-FP8",
                80,
                15,
                0,
                "0",
            ),
            (
                "req-shared",
                shared_sid.as_str(),
                "zai-org/GLM-5.3-Flash",
                50,
                5,
                0,
                "0.99",
            ),
            (
                "req-weak",
                weak_sid.as_str(),
                "zai-org/GLM-5.3-Flash",
                50,
                5,
                0,
                "0.88",
            ),
        ] {
            conn.execute(
                "INSERT INTO proxy_request_logs(
                    request_id,provider_id,app_type,session_id,model,pricing_model,
                    input_tokens,output_tokens,cache_read_tokens,total_cost_usd,
                    latency_ms,status_code,created_at,input_token_semantics
                 ) VALUES(?1,'fixture','t3code',?2,?3,?3,?4,?5,?6,?7,1,200,1,2)",
                rusqlite::params![req, sid, model, input, output, cached, cost],
            )
            .unwrap();
        }
    }
    {
        let audit = db.extension_connection().lock().unwrap();
        for (id, sid) in [
            (1_i64, format!("t3code_{native_active}")),
            (2_i64, format!("t3code_{native_older}")),
        ] {
            audit
                .execute(
                    "INSERT INTO security_audit_logs(
                        id,timestamp,request_id,app_type,provider_id,rule_id,rule_name,
                        rule_category,risk_level,action_taken,session_id,matched_snippet_masked
                     ) VALUES(?1,1,'fixture','t3code','fixture','fixture','fixture','pii','warning','redact',?2,'[masked]')",
                    rusqlite::params![id, sid],
                )
                .unwrap();
        }
    }

    usage::native(&db, &traces, Agent::T3code, &mut page.rows, None);

    let find = |id: &str| page.rows.iter().find(|r| r.native_id == id).unwrap();
    let modern = find("thread-modern");
    assert_eq!(
        modern.match_key.as_deref(),
        Some(traces.history_match_key("t3code", native_active).as_str())
    );
    assert!(modern
        .extra_match_keys
        .contains(&traces.history_match_key("t3code", native_older)));
    assert_eq!(modern.cost_usd.as_deref(), Some("0.02"));
    assert_eq!(
        modern.model.as_deref(),
        Some("zai-org/GLM-5.3-Flash-Fixture-4"),
        "without receipt, readable wire slug stays intact while cost and tokens still correlate"
    );
    let modern_metrics = serde_json::to_value(&modern.metrics).unwrap();
    assert_eq!(modern_metrics["inputTokens"], 140);
    assert_eq!(modern_metrics["outputTokens"], 30);
    assert_eq!(modern_metrics["cacheReadTokens"], 50);
    assert_eq!(modern_metrics["redactions"], 2);

    let unpriced = find("thread-unpriced");
    assert_eq!(
        unpriced.match_key.as_deref(),
        Some(traces.history_match_key("t3code", native_unpriced).as_str())
    );
    assert!(unpriced.cost_usd.is_none());
    assert!(unpriced.cost_status.is_none());
    let unpriced_metrics = serde_json::to_value(&unpriced.metrics).unwrap();
    assert_eq!(unpriced_metrics["inputTokens"], 80);
    assert_eq!(unpriced_metrics["outputTokens"], 15);

    for isolated in ["thread-shared-a", "thread-shared-b", "thread-weak"] {
        let row = find(isolated);
        assert!(row.cost_usd.is_none(), "{isolated}");
        assert!(row.metrics.is_empty(), "{isolated}");
    }
}

#[test]
fn t3_wire_labels_and_managed_codex_rollout_fallback_resolve_without_double_counting() {
    use varyai_backend::services::agent_connections::Manager as ConnectionManager;
    use varyai_backend::services::usage_model_labels::UsageModelLabel;

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let t3_db = rusqlite::Connection::open(root.join("statev2.sqlite")).unwrap();
    let native_ledger = "019b1111-1111-7111-8111-111111111111";
    let native_rollout = "019b2222-2222-7222-8222-222222222222";
    let native_unpriced_rollout = "019b3333-3333-7333-8333-333333333333";
    let native_personal = "019b4444-4444-7444-8444-444444444444";
    t3_db
        .execute_batch(
            "CREATE TABLE orchestration_v2_projection_threads(
                thread_id TEXT PRIMARY KEY,
                title TEXT,
                active_provider_thread_id TEXT,
                updated_at TEXT,
                deleted_at TEXT,
                payload_json TEXT
            );
            CREATE TABLE orchestration_v2_projection_provider_threads(
                provider_thread_id TEXT PRIMARY KEY,
                thread_id TEXT,
                updated_at TEXT,
                payload_json TEXT
            );",
        )
        .unwrap();
    for (tid, pt, native_id, model) in [
        (
            "t-ledger",
            "pt-1",
            native_ledger,
            "zai-org/GLM-5.3-Flash-Fixture-4",
        ),
        (
            "t-rollout",
            "pt-2",
            native_rollout,
            "zai-org/GLM-5.3-Flash-Fixture-4",
        ),
        (
            "t-unpriced",
            "pt-3",
            native_unpriced_rollout,
            "zai-org/GLM-5-FP8-Fixture-2",
        ),
        ("t-personal", "pt-4", native_personal, "gpt-5.4"),
    ] {
        t3_db
            .execute(
                "INSERT INTO orchestration_v2_projection_threads VALUES(?1,?1,?2,'2026-12-14T00:00:00Z',NULL,?3)",
                rusqlite::params![
                    tid,
                    pt,
                    serde_json::json!({"modelSelection":{"model":model}}).to_string()
                ],
            )
            .unwrap();
        t3_db
            .execute(
                "INSERT INTO orchestration_v2_projection_provider_threads VALUES(?1,?2,'2026-12-14T00:00:00Z',?3)",
                rusqlite::params![
                    pt,
                    tid,
                    serde_json::json!({
                        "appThreadId": tid,
                        "nativeThreadRef": {
                            "driver": "codex",
                            "nativeId": native_id,
                            "strength": "strong"
                        }
                    })
                    .to_string()
                ],
            )
            .unwrap();
    }
    drop(t3_db);

    let write_rollout = |native_id: &str, model: &str, input: u64, cached: u64, output: u64| {
        let rel = format!(
            "varyai-codex/sessions/2026/12/14/rollout-2026-12-14T00-00-00-{native_id}.jsonl"
        );
        let lines = [
            serde_json::json!({"type":"session_meta","payload":{"id":native_id}}),
            serde_json::json!({"type":"turn_context","payload":{"model":model}}),
            serde_json::json!({
                "timestamp":"2026-12-14T00:00:01Z",
                "type":"event_msg",
                "payload":{
                    "type":"token_count",
                    "info":{
                        "total_token_usage":{
                            "input_tokens": input,
                            "cached_input_tokens": cached,
                            "output_tokens": output
                        }
                    }
                }
            }),
        ]
        .into_iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join("\n")
            + "\n";
        fixture(&root, &rel, lines);
    };
    write_rollout(
        native_ledger,
        "zai-org/GLM-5.3-Flash-Fixture-4",
        1_000_000,
        0,
        0,
    );
    write_rollout(
        native_rollout,
        "zai-org/GLM-5.3-Flash-Fixture-4",
        1_000_000,
        200_000,
        100_000,
    );
    write_rollout(
        native_unpriced_rollout,
        "zai-org/GLM-5-FP8-Fixture-2",
        500_000,
        0,
        50_000,
    );

    let db = varyai_backend::database::Database::memory().unwrap();
    let flash_id = format!("model-{}", "a".repeat(64));
    let fp8_id = format!("model-{}", "b".repeat(64));
    db.remember_usage_model_labels(&[
        UsageModelLabel {
            id: flash_id.clone(),
            model: "zai-org/GLM-5.3-Flash".into(),
            display_name: "zai-org/GLM-5.3-Flash".into(),
            provider_name: "Fixture Supplier".into(),
        },
        UsageModelLabel {
            id: fp8_id.clone(),
            model: "zai-org/GLM-5-FP8".into(),
            display_name: "zai-org/GLM-5-FP8".into(),
            provider_name: "Fixture Supplier".into(),
        },
    ])
    .unwrap();

    let receipts_dir = root.join("receipts");
    fs::create_dir_all(&receipts_dir).unwrap();
    let connections = ConnectionManager {
        root: receipts_dir.clone(),
    };
    fs::write(
        receipts_dir.join("t3code.json"),
        serde_json::json!({
            "app": "t3code",
            "token": "synthetic-token",
            "model": format!("vary-provider/{flash_id}"),
            "model_map": {
                "zai-org/GLM-5.3-Flash-Fixture-4": format!("vary-provider/{flash_id}"),
                "zai-org/GLM-5-FP8-Fixture-2": format!("vary-provider/{fp8_id}")
            },
            "files": [{
                "path": root.join("settings.json"),
                "original": null,
                "installed": {},
                "fields": []
            }]
        })
        .to_string(),
    )
    .unwrap();

    let traces = varyai_backend::proxy::intent::trace::Store::default();
    let ledger_sid = format!(
        "history v1:{}",
        traces.history_match_key("t3code", native_ledger)
    );
    db.conn
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO proxy_request_logs(
                request_id,provider_id,app_type,session_id,model,pricing_model,
                input_tokens,output_tokens,cache_read_tokens,total_cost_usd,
                latency_ms,status_code,created_at,input_token_semantics
             ) VALUES('req-ledger','fixture','t3code',?1,'zai-org/GLM-5.3-Flash','zai-org/GLM-5.3-Flash',500,50,0,'0.05',1,200,1,2)",
            rusqlite::params![ledger_sid],
        )
        .unwrap();

    let mut page = list_page(
        Agent::T3code,
        0,
        &[(&root, store(&root).unwrap())],
        &Default::default(),
        None,
    )
    .unwrap();
    usage::t3code(&db, &connections, &mut page.rows);
    usage::native(&db, &traces, Agent::T3code, &mut page.rows, None);

    let find = |id: &str| page.rows.iter().find(|r| r.native_id == id).unwrap();
    let ledger = find("t-ledger");
    assert_eq!(ledger.model.as_deref(), Some("zai-org/GLM-5.3-Flash"));
    assert_eq!(ledger.provider.as_deref(), Some("Fixture Supplier"));
    assert_eq!(ledger.cost_usd.as_deref(), Some("0.05"));
    assert_eq!(ledger.cost_status, Some(usage::CostStatus::Complete));
    assert_eq!(
        serde_json::to_value(&ledger.metrics).unwrap()["inputTokens"],
        500,
        "ledger tokens must take precedence over rollout fallback"
    );

    // Rollout fallback: 800k fresh input * 0.15/M + 200k cache read * 0.03/M + 100k output * 0.50/M = 0.12 + 0.006 + 0.05 = 0.176
    let rollout = find("t-rollout");
    assert_eq!(rollout.model.as_deref(), Some("zai-org/GLM-5.3-Flash"));
    assert_eq!(rollout.provider.as_deref(), Some("Fixture Supplier"));
    assert_eq!(rollout.cost_usd.as_deref(), Some("0.176"));
    assert_eq!(rollout.cost_status, Some(usage::CostStatus::Estimated));
    let rollout_metrics = serde_json::to_value(&rollout.metrics).unwrap();
    assert_eq!(rollout_metrics["inputTokens"], 800_000);
    assert_eq!(rollout_metrics["cacheReadTokens"], 200_000);
    assert_eq!(rollout_metrics["outputTokens"], 100_000);

    let unpriced = find("t-unpriced");
    assert_eq!(unpriced.model.as_deref(), Some("zai-org/GLM-5-FP8"));
    assert_eq!(unpriced.provider.as_deref(), Some("Fixture Supplier"));
    assert!(unpriced.cost_usd.is_none());
    assert!(unpriced.cost_status.is_none());
    let unpriced_metrics = serde_json::to_value(&unpriced.metrics).unwrap();
    assert_eq!(unpriced_metrics["inputTokens"], 500_000);
    assert_eq!(unpriced_metrics["outputTokens"], 50_000);

    let personal = find("t-personal");
    assert_eq!(personal.model.as_deref(), Some("gpt-5.4"));
    assert!(personal.provider.is_none());
}

#[test]
fn t3_legacy_state_sqlite_correlates_exclusive_codex_session_and_rejects_foreign_or_shared() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let t3_db = rusqlite::Connection::open(root.join("state.sqlite")).unwrap();
    t3_db
        .execute_batch(
            "CREATE TABLE projection_threads(
                thread_id TEXT PRIMARY KEY,
                title TEXT,
                updated_at TEXT,
                deleted_at TEXT,
                model_selection_json TEXT
            );
            CREATE TABLE projection_thread_sessions(
                thread_id TEXT PRIMARY KEY,
                provider_name TEXT,
                provider_thread_id TEXT,
                provider_instance_id TEXT
            );
            INSERT INTO projection_threads VALUES
                ('legacy-codex','Legacy Codex','2026-12-14T00:00:00Z',NULL,'{\"model\":\"zai-org/GLM-5.3-Flash\"}'),
                ('legacy-claude','Legacy Claude','2026-12-14T00:00:01Z',NULL,'{\"model\":\"claude-sonnet-5\"}'),
                ('legacy-shared-a','Shared A','2026-12-14T00:00:02Z',NULL,'{\"model\":\"zai-org/GLM-5.3-Flash\"}'),
                ('legacy-shared-b','Shared B','2026-12-14T00:00:03Z',NULL,'{\"model\":\"zai-org/GLM-5.3-Flash\"}');
            INSERT INTO projection_thread_sessions VALUES
                ('legacy-codex','codex','native-legacy-1','varyai'),
                ('legacy-claude','claude','native-claude-1','claude'),
                ('legacy-shared-a','codex','native-shared-legacy','varyai'),
                ('legacy-shared-b','codex','native-shared-legacy','varyai');",
        )
        .unwrap();
    drop(t3_db);

    let mut page = list_page(
        Agent::T3code,
        0,
        &[(&root, store(&root).unwrap())],
        &Default::default(),
        None,
    )
    .unwrap();
    let db = varyai_backend::database::Database::memory().unwrap();
    let traces = varyai_backend::proxy::intent::trace::Store::default();
    {
        let conn = db.conn.lock().unwrap();
        for (req, native_id, cost) in [
            ("req-leg", "native-legacy-1", "0.031"),
            ("req-cl", "native-claude-1", "0.77"),
            ("req-sh", "native-shared-legacy", "0.66"),
        ] {
            let sid = format!(
                "history v1:{}",
                traces.history_match_key("t3code", native_id)
            );
            conn.execute(
                "INSERT INTO proxy_request_logs(
                    request_id,provider_id,app_type,session_id,model,pricing_model,
                    input_tokens,output_tokens,total_cost_usd,latency_ms,status_code,created_at,input_token_semantics
                 ) VALUES(?1,'fixture','t3code',?2,'zai-org/GLM-5.3-Flash','zai-org/GLM-5.3-Flash',10,5,?3,1,200,1,2)",
                rusqlite::params![req, sid, cost],
            )
            .unwrap();
        }
    }

    usage::native(&db, &traces, Agent::T3code, &mut page.rows, None);

    let find = |id: &str| page.rows.iter().find(|r| r.native_id == id).unwrap();
    let codex = find("legacy-codex");
    assert_eq!(
        codex.match_key.as_deref(),
        Some(
            traces
                .history_match_key("t3code", "native-legacy-1")
                .as_str()
        )
    );
    assert_eq!(codex.cost_usd.as_deref(), Some("0.031"));

    for isolated in ["legacy-claude", "legacy-shared-a", "legacy-shared-b"] {
        let row = find(isolated);
        assert!(row.cost_usd.is_none(), "{isolated}");
        assert!(row.metrics.is_empty(), "{isolated}");
    }
}

#[test]
fn zcode_list_filters_orphan_and_empty_indexes_but_keeps_text_attachments_and_uncertain_reads() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap().join(".zcode");
    let root = base.join("v2");
    fs::create_dir_all(&root).unwrap();
    let index = rusqlite::Connection::open(root.join("tasks-index.sqlite")).unwrap();
    index
        .execute_batch(
            "CREATE TABLE hosts(host_id,kind); INSERT INTO hosts VALUES(1,'local');
        CREATE TABLE tasks(task_id,title,workspace_path,host_id,deleted,cli_deleted);
        INSERT INTO tasks VALUES('sess_orphan',NULL,'/fixture',1,0,0),
            ('sess_empty',NULL,'/fixture',1,0,0),('sess_empty2',NULL,'/fixture',1,0,0),('sess_text',NULL,'/fixture',1,0,0),
            ('sess_image',NULL,'/fixture',1,0,0),('sess_hidden',NULL,'/fixture',1,0,0);",
        )
        .unwrap();
    let roots = [(root.as_path(), store(&root).unwrap())];
    let listed = |search: Option<&HistorySearch>| {
        list_page(Agent::Zcode, 0, &roots, &Default::default(), search).unwrap()
    };
    // The metadata-only card path models the old list behavior against the
    // same temporary store without changing the live filtering implementation.
    let home = store(&root).unwrap();
    let (candidates, _) = sources::entries(Agent::Zcode, &root, &home).unwrap();
    let orphan = candidates
        .iter()
        .find(|entry| entry.id == "orphan")
        .unwrap();
    let mut budget = MAX_BYTES;
    assert_eq!(
        display_row(Agent::Zcode, &root, &home, orphan, &mut budget)
            .unwrap()
            .native_id,
        "orphan"
    );
    assert!(
        listed(None).rows.is_empty(),
        "missing body database must not create blank cards"
    );
    fs::create_dir_all(base.join("cli/db")).unwrap();
    let db = rusqlite::Connection::open(base.join("cli/db/db.sqlite")).unwrap();
    db.execute_batch(r#"CREATE TABLE session(id TEXT PRIMARY KEY,time_deleted INTEGER,revert TEXT);
        CREATE TABLE message(id,session_id,time_created,data);
        CREATE TABLE part(id,message_id,session_id,time_created,data);
        INSERT INTO session VALUES('sess_empty',NULL,NULL),('sess_empty2',NULL,NULL),('sess_text',NULL,NULL),('sess_image',NULL,NULL),('sess_hidden',NULL,NULL);
        INSERT INTO message VALUES('text','sess_text',1,'{"role":"user"}'),
            ('image','sess_image',1,'{"role":"user"}'),
            ('hidden','sess_hidden',1,'{"role":"user","semantics":{"transcriptVisibility":"hidden"}}');
        INSERT INTO part VALUES('text','text','sess_text',1,'{"type":"text","text":"Visible fixture"}'),
            ('image','image','sess_image',1,'{"type":"file","mime":"image/png","url":"data:image/png;base64,synthetic"}'),
            ('hidden','hidden','sess_hidden',1,'{"type":"text","text":"Hidden fixture"}');"#).unwrap();
    let mut ids: Vec<_> = listed(None)
        .rows
        .into_iter()
        .map(|row| row.native_id)
        .collect();
    ids.sort();
    assert_eq!(ids, ["image", "text"]);
    db.execute_batch(r#"INSERT INTO message VALUES('answer','sess_image',2,'{"role":"assistant"}');
    INSERT INTO part VALUES('preview','answer','sess_image',2,'{"type":"file","mime":"image/png","url":"data:image/png;base64,iVBORw0KGgo="}');"#).unwrap();
    let entry = candidates.iter().find(|e| e.id == "image").unwrap();
    let (parsed, _) = load(Agent::Zcode, &root, &home, entry, None).unwrap();
    assert_eq!(
        parsed.turns.last().unwrap().images,
        ["data:image/png;base64,iVBORw0KGgo="]
    );
    let search = HistorySearch {
        text: "visible fixture".into(),
        project: None,
    };
    let page = listed(Some(&search));
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].native_id, "text");
    // A formerly blank default task becomes visible as soon as authored text exists.
    db.execute_batch(r#"INSERT INTO message VALUES('new','sess_empty',2,'{"role":"user"}');
        INSERT INTO part VALUES('new','new','sess_empty',2,'{"type":"text","text":"First authored prompt"}');"#).unwrap();
    assert!(listed(None).rows.iter().any(|row| row.native_id == "empty"));
    assert!(!listed(None)
        .rows
        .iter()
        .any(|row| row.native_id == "empty2"));
    // Unsupported schemas represent an uncertain read rather than a confirmed empty task.
    db.execute_batch("DROP TABLE part;").unwrap();
    assert!(listed(None).rows.iter().any(|row| row.native_id == "text"));
    let count: i64 = index
        .query_row("SELECT COUNT(*) FROM tasks", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 6);
}

#[test]
fn visual_results_claude_widget_projects_only_the_visible_drawing() {
    use serde_json::json;
    let widget = json!({"type":"tool_use", "id":"draw", "name":"mcp__visualize__show_widget",
        "input":{"widget_code":r#"<h2 class="sr-only">Example</h2>
        <svg width="100%" viewBox="0 0 10 8"><circle r="2" onclick="bad()"/></svg>
        <button>Pause</button><script>bad()</script>"#}});
    for flag in ["ignored", "synthetic", "isSidechain", "isMeta", "thought"] {
        let mut hidden = widget.clone();
        hidden[flag] = json!(true);
        assert!(native::claude_widget_preview(&hidden).is_none());
    }
    let mut unrelated = widget.clone();
    unrelated["name"] = json!("another_tool");
    let content =
        json!([unrelated, {"type":"text","text":"Before"}, widget, {"type":"text","text":"After"}]);
    for desktop in [true, false] {
        let mut parsed = native::Parsed::empty(true, None);
        if desktop {
            files::message(&mut parsed, Some("assistant"), &content, None);
        } else {
            parsed.blocks("assistant", &content, "", false);
        }
        let messages = images::messages(parsed.turns.into_iter().filter(|t| t.tool.is_none()), &[]);
        assert_eq!(
            messages.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(),
            ["Before", "", "After"]
        );
        assert_eq!(messages[1].image_urls.len(), 1);
        assert_eq!(
            messages[1].image_urls[0],
            svg::sanitize_visualize_svg(
                r#"<svg width="100%" viewBox="0 0 10 8"><circle r="2"/></svg>"#
            )
            .unwrap()
        );
    }
}

#[test]
fn claude_desktop_branch_extracts_sanitized_show_widget_svg_and_preserves_order() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use serde_json::json;
    let rows = [
        json!({
            "type": "user",
            "uuid": "u1",
            "parentUuid": null,
            "sessionId": "s1",
            "timestamp": "2026-12-22T02:50:00Z",
            "message": {"role": "user", "content": "draw a pelican"}
        }),
        json!({
            "type": "assistant",
            "uuid": "a1",
            "parentUuid": "u1",
            "sessionId": "s1",
            "timestamp": "2026-12-22T02:50:01Z",
            "message": {
                "role": "assistant",
                "content": [
                    {"type": "text", "text": "Drawing:"},
                    {
                        "type": "tool_use",
                        "id": "call-1",
                        "name": "mcp__visualize__show_widget",
                        "input": {
                            "title": "pelican",
                            "widget_code": r##"<svg width="100%" viewBox="0 0 100 80"><script>alert(1)</script><circle cx="50" cy="40" r="10"/></svg>"##
                        }
                    },
                    {"type": "text", "text": "Done."}
                ]
            }
        }),
    ];
    let buf = rows
        .iter()
        .map(|r| serde_json::to_string(r).expect("json"))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    let mut parsed = native::Parsed::empty(true, None);
    files::claude_branch(
        Agent::ClaudeDesktop,
        &mut parsed,
        buf.as_bytes(),
        true,
        "s1",
    )
    .expect("claude_branch succeeds");
    assert!(!parsed.complete);
    assert_eq!(parsed.turns.len(), 4);
    assert_eq!(parsed.turns[0].text, "draw a pelican");
    assert_eq!(parsed.turns[1].text, "Drawing:");
    assert_eq!(parsed.turns[2].images.len(), 1);
    assert!(crate::history::svg::valid_svg_data_url(
        &parsed.turns[2].images[0]
    ));
    let b64 = parsed.turns[2].images[0]
        .strip_prefix("data:image/svg+xml;base64,")
        .expect("svg prefix");
    let decoded = String::from_utf8(STANDARD.decode(b64).expect("base64")).expect("utf8");
    assert!(!decoded.contains("<script"));
    assert!(decoded.contains(r##"xmlns="http://www.w3.org/2000/svg""##));
    assert!(decoded.contains(r##"width="100""##));
    assert!(decoded.contains(r##"height="80""##));
    assert_eq!(parsed.turns[3].text, "Done.");
}

#[test]
fn history_media_readonly_keeps_images_and_visible_text_without_private_blocks() {
    let mut parsed = native::Parsed::empty(true, None);
    let png = "data:image/png;base64,iVBORw0KGgo=";
    for role in ["user", "assistant"] {
        files::message(
            &mut parsed,
            Some(role),
            &serde_json::json!([
                {"type":"text","text":"visible"},
                {"type":"image","source":{"type":"base64","media_type":"image/png","data":"iVBORw0KGgo="}},
                {"type":"image_url","image_url":{"url":png}},
                {"inlineData":{"mimeType":"image/png","data":"iVBORw0KGgo="}},
                {"type":"file","mime":"image/png","url":png},
                {"thought":true,"inlineData":{"mimeType":"image/png","data":"iVBORw0KGgo="}},
                {"type":"tool_result","content":[{"type":"image","image_url":png}]}
            ]),
            None,
        );
    }
    assert_eq!(parsed.turns.len(), 2);
    for t in parsed.turns {
        assert_eq!(t.text, "visible");
        assert_eq!(t.images, [png; 4]);
    }
}

#[test]
fn history_media_hermes_keeps_ordinary_json_literals_and_projects_image_arrays() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let db = rusqlite::Connection::open(root.join("state.db")).unwrap();
    db.execute_batch(r#"CREATE TABLE sessions(id,title,cwd); INSERT INTO sessions VALUES ('s','Fixture','/workspace');
        CREATE TABLE messages(session_id,role,content,created_at);
        INSERT INTO messages VALUES ('s','user','[1,2]',1),('s','assistant','[{"type":"image_url","image_url":{"url":"data:image/png;base64,iVBORw0KGgo="}},{"type":"text","text":"caption"}]',2);"#).unwrap();
    let home = store(&root).unwrap();
    let entry = entries(Agent::Hermes, &root, &home).unwrap().0.remove(0);
    let (parsed, _) = load(Agent::Hermes, &root, &home, &entry, None).unwrap();
    assert_eq!(parsed.turns[0].text, "[1,2]");
    assert_eq!(parsed.turns[1].text, "caption");
    assert_eq!(
        parsed.turns[1].images,
        ["data:image/png;base64,iVBORw0KGgo="]
    );
}
