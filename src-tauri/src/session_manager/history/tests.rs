use super::*;
use serde_json::json;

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
        let commit = || {
            action(Action {
                reference: r.clone(),
                revision: d.revision.clone(),
                target: other,
                target_scope: digest(target.to_str().unwrap().as_bytes()),
                open: false,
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
