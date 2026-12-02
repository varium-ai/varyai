use super::*;
use serde_json::json;

#[test]
fn list_uses_page_scoped_titles_and_never_substitutes_session_ids() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let mut ids = Vec::new();
    std::fs::create_dir(root.join("sessions")).unwrap();
    for _ in 0..4 {
        let id = Uuid::new_v4().to_string();
        let bytes = native::encode(Agent::Codex, &id, "/fixture", "fixture", &[]).unwrap();
        std::fs::write(root.join(format!("sessions/rollout-{id}.jsonl")), bytes).unwrap();
        ids.push(id);
    }
    let db = rusqlite::Connection::open(root.join(crate::codex_state_db::CODEX_STATE_DB_FILENAME))
        .unwrap();
    db.execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY, name TEXT, title TEXT)")
        .unwrap();
    db.execute(
        "INSERT INTO threads VALUES (?1,'Explicit desktop name','Generated title')",
        [&ids[0]],
    )
    .unwrap();
    db.execute("INSERT INTO threads VALUES (?1,NULL,?1)", [&ids[2]])
        .unwrap();
    db.execute(
        "INSERT INTO threads VALUES (?1,NULL,'Generated name')",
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
    let page = list_page(Agent::Codex, 0, &root, &home, &trash::Index::new()).unwrap();
    for (id, expected) in ids.iter().zip([
        Some("Explicit desktop name"),
        Some("Renamed CLI thread"),
        None,
        Some("Generated name"),
    ]) {
        let row = page.rows.iter().find(|r| &r.native_id == id).unwrap();
        assert_eq!(row.title.as_deref(), expected);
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
        let page = list_page(Agent::Claude, 0, tmp.path(), &home, &trash::Index::new()).unwrap();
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
        list_page(Agent::Claude, 0, tmp.path(), &home, &trash::Index::new())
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
        let home = agent.home().canonicalize().unwrap();
        let target = other.home().canonicalize().unwrap();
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
        let r = list(agent, 0)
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
            revision: d.revision.clone(),
            target: agent,
            target_scope: digest(home.to_str().unwrap().as_bytes()),
            open: false,
            terminal: None,
            desktop: false,
        })
        .unwrap();
        assert_eq!(original.id, id);
        assert!(!original.opened);
        assert!(original.command.contains(d.project.as_deref().unwrap()));
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let commit = || {
            action(Action {
                reference: r.clone(),
                revision: d.revision.clone(),
                target: other,
                target_scope: digest(target.to_str().unwrap().as_bytes()),
                open: false,
                terminal: None,
                desktop: false,
            })
        };
        let receipt = commit().unwrap();
        assert_eq!(receipt.id, commit().unwrap().id);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        super::super::access::update(agent, None).unwrap();
        assert!(detail(r.clone(), 0).is_err());
        assert!(commit().is_err());
        targets.insert(name.into(), json!(receipt.id));
    }
    fs::write(
        root.join("targets.json"),
        serde_json::to_vec(&targets).unwrap(),
    )
    .unwrap();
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
fn tool_history_is_inert_and_alternate_claude_branches_are_not_concatenated() {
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
    assert!(!out.contains("function_call") && !out.contains("other branch"));
}

#[test]
fn copied_histories_do_not_import_a_usage_row() {
    let db = crate::Database::memory().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let id = Uuid::new_v4().to_string();
    let turns = [
        Turn::text("user", "hello", ""),
        Turn::text("assistant", "fixture", ""),
    ];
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
