use super::*;
use std::fs;

fn fixture(root: &Path, path: &str, bytes: impl AsRef<[u8]>) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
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
        assert_eq!(parsed.turns[0].text, "Hello");
        assert_eq!(rev.len(), 64);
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
             CREATE TABLE tasks(task_id,title,host_id,deleted,cli_deleted);
             INSERT INTO tasks VALUES ('sess_a','First',1,0,0),('sess_b','Second',1,0,0),('sess_c','Remote',2,0,0);"
        } else {
            "CREATE TABLE sessions(id,title,custom_title,deleted_at);
             INSERT INTO sessions VALUES ('a','Default','First',NULL),('b','Second',NULL,NULL),('c','Gone',NULL,1);"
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
        let (parsed, _) = load(agent, &root, &home, row, None).unwrap();
        assert!(!parsed.complete && parsed.turns.is_empty());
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
        r#"{"sessionId":"local_fixture","cliSessionId":"one","title":"Cowork title"}"#,
    );
    fixture(
        &root,
        "local-agent-mode-sessions/acct/org/local_fixture/audit.jsonl",
        text,
    );
    let (rows, _) = entries(Agent::ClaudeDesktop, &root, &home).unwrap();
    assert_eq!(rows.len(), 1);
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
    assert!(!recycle_eligible(Agent::ClaudeDesktop, &rows[0].path));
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
    for a in [Agent::Workbuddy, Agent::WorkbuddyAi] {
        let (rows, _) = entries(a, &root, &home).unwrap();
        assert_eq!(rows.len(), 2);
        let row = rows.iter().find(|r| r.id == "one").unwrap();
        assert_eq!(row.summary.as_ref().unwrap().0.as_deref(), Some("DB title"));
        assert!(recycle_eligible(a, &row.path));
        assert_eq!(
            load(a, &root, &home, row, None).unwrap().0.turns[0].text,
            "Buddy text"
        );
        assert!(!recycle_eligible(
            a,
            &rows.iter().find(|r| r.id == "two").unwrap().path
        ));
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
fn edition_log_titles_need_identified_events_and_never_return_log_bodies() {
    for agent in [Agent::Trae, Agent::TraeIntl] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let home = store(&root).unwrap();
        let line = |id: &str, title: &str, stamp: u64| {
            format!("2026-11-26T10:00:00Z [info] [ai-chat/v2] [RealtimeEventService] Session updated: {id} local {{\"chat_session_id\":\"{id}\",\"title\":\"{title}\",\"updated_at\":{stamp}}}\n")
        };
        fixture(
            &root,
            "20261126T100000/window1/renderer.log",
            format!(
                "unused private log body\n{}{}",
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
        let (p, _) = load(agent, &root, &home, &rows[0], None).unwrap();
        assert_eq!(p.title.as_deref(), Some("updated"));
        assert!(p.turns.is_empty() && !p.complete);
    }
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
        assert_eq!(fs::read(wal).unwrap(), before);
    }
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
    const VAR: &str = "VARY_TEST_DESKTOP_HISTORY_HOME";
    let Some(root) = std::env::var_os(VAR) else {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        std::fs::write(root.join("fixture.marker"), []).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "session_manager::history::sources::readonly::tests::desktop_reads_both_profiles_and_requires_claude_grant_for_linked_code"])
            .env(VAR, &root).env("CC_SWITCH_TEST_HOME", &root).env("HOME", &root)
            .env("CLAUDE_CONFIG_DIR", root.join("cli"))
            .status().unwrap();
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
    fixture(
        &standard,
        "local-agent-mode-sessions/acct/org/local_task.json",
        r#"{"sessionId":"local_task","title":"Cowork","lastActivityAt":1722000000000}"#,
    );
    fixture(&third_party, account, serde_json::json!({"sessionId":"local_code","cliSessionId":id,"title":"Code","lastActivityAt":1722000001000_u64}).to_string());
    let cli = root.join("cli");
    assert!(crate::config::get_device_config_dir().starts_with(&root));
    fixture(&cli, &format!("projects/p/{id}.jsonl"), serde_json::json!({"type":"user","uuid":"u","sessionId":id,"entrypoint":"claude-desktop","message":{"role":"user","content":"A Desktop question"}}).to_string());
    let home = store(&third_party).unwrap();
    let page = list_page(
        Agent::ClaudeDesktop,
        0,
        &[
            (&standard, store(&standard).unwrap()),
            (&third_party, home.try_clone().unwrap()),
        ],
        &Default::default(),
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
    crate::session_manager::access::update(Agent::Claude, Some(&scope)).unwrap();
    assert_eq!(read()[0].text, "A Desktop question");
    crate::session_manager::access::update(Agent::Claude, None).unwrap();
    assert!(read().is_empty());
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
