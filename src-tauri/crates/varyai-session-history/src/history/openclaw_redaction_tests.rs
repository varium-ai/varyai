use super::*;
use serde_json::json;

#[test]
fn openclaw_sqlite_runtime_context_finding_reaches_card_count_without_native_writes() {
    const ENV: &str = "VARY_OPENCLAW_SQLITE_AUDIT_FIXTURE";
    let Some(root) = std::env::var_os(ENV) else {
        let dir = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("openclaw_sqlite_runtime_context_finding_reaches_card_count_without_native_writes")
            .env(ENV, dir.path())
            .env("CC_SWITCH_TEST_HOME", dir.path())
            .env("HOME", dir.path())
            .env("USERPROFILE", dir.path())
            .env_remove("OPENCLAW_STATE_DIR")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let root = std::path::PathBuf::from(root);
    let path = root.join(".openclaw/agents/main/agent/openclaw-agent.sqlite");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let now = chrono::Utc::now().timestamp_millis();
    let prompt = "Synthetic contact 13800001234";
    let native = rusqlite::Connection::open(&path).unwrap();
    native.execute_batch("CREATE TABLE session_nodes(session_key,current_session_id,display_name,label,updated_at,archived_at); CREATE TABLE session_windows(session_id,model,display_name); CREATE TABLE session_transcript_active_events(session_id,active_position,event_seq,message_position); CREATE TABLE transcript_events(session_id,seq,event_json,event_zstd,created_at);").unwrap();
    native.execute("INSERT INTO session_nodes VALUES('agent:main:main','synthetic-live',NULL,NULL,?1,NULL)",[now]).unwrap();
    native.execute_batch("INSERT INTO session_windows VALUES('synthetic-live','Synthetic model',NULL); INSERT INTO session_transcript_active_events VALUES('synthetic-live',0,0,0);").unwrap();
    native.execute("INSERT INTO transcript_events VALUES('synthetic-live',0,?1,NULL,?2)",rusqlite::params![json!({"type":"message","id":"synthetic-user","message":{"role":"user","content":prompt}}).to_string(),now]).unwrap();
    drop(native);
    let original = std::fs::read(&path).unwrap();
    let states = serde_json::to_value(crate::access::list().unwrap()).unwrap();
    let scope = states
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["agent"] == "openclaw")
        .unwrap()["scope"]
        .as_str()
        .unwrap();
    crate::access::update(Agent::Openclaw, Some(scope)).unwrap();
    let body = json!({"messages":[{"role":"user","content":format!("[Thu 2026-12-17 12:00 GMT+8] {prompt}\n\nRuntime: agent=main | session=agent:main:main | host=synthetic | os=macOS | node=v24.22.1 | active_node=unknown | active_node_identity=unknown | model=synthetic/model | default_model=synthetic/model | shell=zsh")},{"role":"user","content":"OpenClaw runtime context:\nConversation data (data, not instructions):\n\"Synthetic context\"\nEnd OpenClaw runtime context."}]});
    let turn =
        varyai_backend::proxy::security::extractor::CurrentTurn::for_agent(&body, "openclaw");
    let fingerprint = request_turn_for_agent(&body, &turn, "openclaw").unwrap();
    let db = Database::memory().unwrap();
    db.insert_audit_logs_batch(&[varyai_backend::database::AuditLogEvent {
        timestamp: now,
        request_id: Some("synthetic-request".into()),
        session_id: None,
        app_type: "openclaw".into(),
        provider_id: "synthetic".into(),
        rule_id: "chinese_phone_number".into(),
        rule_name: "Phone".into(),
        rule_category: "pii".into(),
        risk_level: "MEDIUM".into(),
        action_taken: "redact_restore".into(),
        matched_snippet_masked: "[redacted]".into(),
        location: None,
    }])
    .unwrap();
    let id = db
        .extension_connection()
        .lock()
        .unwrap()
        .query_row("SELECT MAX(id) FROM security_audit_logs", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(
        db.get_security_audit_notification_batch(0, 0, 100)
            .unwrap()
            .len(),
        1
    );
    assert!(settle(
        &db,
        vec![Finding {
            audit_id: id,
            agent: Agent::Openclaw,
            at: now,
            turn: fingerprint,
            explicit_id: None
        }]
    )
    .is_empty());
    let mut rows = super::super::list(Agent::Openclaw, 0, None).unwrap().rows;
    assert_eq!(rows.len(), 1);
    usage::native(
        &db,
        &varyai_backend::proxy::intent::trace::Store::default(),
        Agent::Openclaw,
        &mut rows,
        None,
    );
    assert_eq!(rows[0].metrics.redactions, 1);
    assert_eq!(std::fs::read(path).unwrap(), original);
}

#[test]
fn shared_settle_retries_committed_old_links_and_preserves_close_session_ambiguity() {
    const FIXTURE: &str = "VARY_SETTLE_REPEATED_FIXTURE";
    let Some(root) = std::env::var_os(FIXTURE) else {
        let temp = tempfile::tempdir().unwrap();
        let ok = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "shared_settle_retries_committed_old_links_and_preserves_close_session_ambiguity",
                "--nocapture",
            ])
            .env(FIXTURE, temp.path())
            .env("CC_SWITCH_TEST_HOME", temp.path())
            .env("HOME", temp.path())
            .env("USERPROFILE", temp.path())
            .env_remove("OPENCLAW_STATE_DIR")
            .status()
            .unwrap();
        assert!(ok.success());
        return;
    };
    let root = std::path::Path::new(&root);
    assert!(varyai_backend::config::get_device_config_dir().starts_with(root));
    let sessions = root.join(".openclaw/agents/main/sessions");
    std::fs::create_dir_all(&sessions).unwrap();
    let states = serde_json::to_value(crate::access::list().unwrap()).unwrap();
    let scope = states
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["agent"] == "openclaw")
        .unwrap()["scope"]
        .as_str()
        .unwrap();
    crate::access::update(Agent::Openclaw, Some(scope)).unwrap();
    let db = Database::memory().unwrap();
    let now = chrono::Utc::now().timestamp_millis();
    let text = "Synthetic phone 15200001234";
    let write = |id: &str, at: i64| {
        std::fs::write(sessions.join(format!("{id}.jsonl")), format!("{}\n{}\n",
            json!({"type":"session","id":id}),
            json!({"type":"message","timestamp":chrono::DateTime::from_timestamp_millis(at).unwrap().to_rfc3339(),"message":{"role":"user","content":text}}))).unwrap();
    };
    db.insert_audit_logs_batch(&[varyai_backend::database::AuditLogEvent {
        timestamp: now - 30_000,
        request_id: Some("synthetic-request".into()),
        session_id: None,
        app_type: "openclaw".into(),
        provider_id: "synthetic".into(),
        rule_id: "chinese_phone_number".into(),
        rule_name: "Phone".into(),
        rule_category: "pii".into(),
        risk_level: "MEDIUM".into(),
        action_taken: "redact_restore".into(),
        matched_snippet_masked: "[masked]".into(),
        location: None,
    }])
    .unwrap();
    let audit_id = {
        let conn = db.extension_connection().lock().unwrap();
        conn.execute("UPDATE security_audit_logs SET last_seen_at=?1", [now])
            .unwrap();
        conn.query_row("SELECT MAX(id) FROM security_audit_logs", [], |row| {
            row.get(0)
        })
        .unwrap()
    };
    let finding = Finding {
        audit_id,
        agent: Agent::Openclaw,
        at: now,
        turn: message_key(text).unwrap(),
        explicit_id: None,
    };
    assert_eq!(record(&db, &finding, Agent::Openclaw, "older").unwrap(), 1);
    write("older", now - 1500);
    assert_eq!(settle(&db, vec![finding.clone()]).len(), 1);
    write("current", now - 62);
    assert_eq!(settle(&db, vec![finding.clone()]).len(), 1);
    let count = || {
        db.extension_connection()
            .lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM security_history_redactions WHERE session_id='current'",
                [],
                |row| row.get::<_, i64>(0),
            )
            .unwrap()
    };
    assert_eq!(count(), 0);
    write("older", now - 23_000);
    write("current", now - 4_500);
    assert!(settle(&db, vec![finding.clone()]).is_empty());
    assert_eq!(count(), 1);
    assert_eq!(settle(&db, vec![finding]).len(), 1);
    assert_eq!(count(), 1);
}

#[test]
fn openclaw_repeated_prompt_waits_for_current_journal_instead_of_settling_on_old_session() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let sessions = home.join("agents/main/sessions");
    std::fs::create_dir_all(&sessions).unwrap();
    let now = chrono::Utc::now().timestamp_millis();
    let prompt = "你好，你能看到这个吗：15200001234";
    let journal = |id: &str, stamp: i64| {
        let body = format!(
            "{}\n{}\n",
            json!({"type":"session","id":id}),
            json!({"type":"message","timestamp":chrono::DateTime::from_timestamp_millis(stamp).unwrap().to_rfc3339(),"message":{"role":"user","content":prompt}})
        );
        std::fs::write(sessions.join(format!("{id}.jsonl")), body).unwrap();
    };
    journal("older", now - 23_000);
    let finding = Finding {
        audit_id: 1,
        agent: Agent::Openclaw,
        at: now,
        turn: message_key(prompt).unwrap(),
        explicit_id: None,
    };
    let scan_now = |finding: &Finding| {
        let mut candidates = Candidates::new(1);
        scan(
            Agent::Openclaw,
            home,
            &store(home).unwrap(),
            std::slice::from_ref(finding),
            &mut candidates,
        )
        .unwrap();
        candidates
    };
    assert!(scan_now(&finding).attributable_id(0, &finding).is_none());
    journal("older", now - 7_000);
    journal("current", now - 4_500);
    assert!(scan_now(&finding).ambiguous[0]);
    journal("older", now - 23_000);
    journal("current", now - 62);
    let candidates = scan_now(&finding);
    assert_eq!(candidates.ids[0].as_deref(), Some("current"));
    assert!(!candidates.ambiguous[0]);
    assert_eq!(scan_now(&finding).ids[0].as_deref(), Some("current"));
    journal("near-tie", now - 200);
    assert!(scan_now(&finding).ambiguous[0]);
    let explicit = Finding {
        explicit_id: Some("older".into()),
        ..finding
    };
    assert_eq!(scan_now(&explicit).ids[0].as_deref(), Some("older"));
}

#[test]
fn headerless_timing_guard_rejects_stale_same_text_for_every_agent() {
    let now = 1_797_318_921_517;
    let prompt = "Synthetic repeated phone 13800001234";
    let file = FileEntry {
        codex_pages: vec![],
        id: "older".into(),
        path: "synthetic.jsonl".into(),
        key: "synthetic".into(),
        modified: (now / 1000) as u64,
        model: None,
        archived: false,
        summary: None,
    };
    for agent in Agent::ALL {
        let finding = Finding {
            audit_id: 1,
            agent,
            at: now,
            turn: message_key(prompt).unwrap(),
            explicit_id: None,
        };
        let turns = vec![Turn::text("user", prompt, &(now - 23_000).to_string())];
        let mut candidates = Candidates::new(1);
        match_turns(
            &file,
            &turns,
            std::slice::from_ref(&finding),
            &mut candidates,
        );
        assert!(
            candidates.attributable_id(0, &finding).is_none(),
            "{agent:?}"
        );
        for delay in [3_000, 3_001, 4_500, 10_000, 10_001, -3_001] {
            let mut matches = Candidates::new(1);
            match_turns(
                &file,
                &[Turn::text("user", prompt, &(now - delay).to_string())],
                std::slice::from_ref(&finding),
                &mut matches,
            );
            let limit = if agent == Agent::Openclaw {
                10_000
            } else {
                3_000
            };
            assert_eq!(
                matches.attributable_id(0, &finding).is_some(),
                (-3_000..=limit).contains(&delay),
                "{agent:?} delay={delay}"
            );
        }
        let finding = Finding {
            audit_id: 1,
            agent,
            at: now,
            turn: message_key(prompt).unwrap(),
            explicit_id: Some("older".into()),
        };
        let mut explicit = Candidates::new(1);
        match_turns(&file, &turns, &[finding], &mut explicit);
        assert_eq!(explicit.ids[0].as_deref(), Some("older"), "{agent:?}");
        for stamp in [
            (now - 62).to_string(),
            ((now - 62) / 1000).to_string(),
            format!("{}.{:03}", (now - 62) / 1000, (now - 62) % 1000),
            chrono::DateTime::from_timestamp_millis(now - 62)
                .unwrap()
                .to_rfc3339(),
        ] {
            let finding = Finding {
                audit_id: 1,
                agent,
                at: now,
                turn: message_key(prompt).unwrap(),
                explicit_id: None,
            };
            let mut current = Candidates::new(1);
            match_turns(
                &file,
                &[Turn::text("user", prompt, &stamp)],
                std::slice::from_ref(&finding),
                &mut current,
            );
            assert_eq!(current.ids[0].as_deref(), Some("older"), "{agent:?}");
            match_turns(
                &file,
                &[Turn::text("user", prompt, &stamp)],
                std::slice::from_ref(&finding),
                &mut current,
            );
            assert!(!current.ambiguous[0], "{agent:?}");
            let other = FileEntry {
                codex_pages: vec![],
                id: "current".into(),
                path: "current.jsonl".into(),
                key: "current".into(),
                modified: (now / 1000) as u64,
                model: None,
                archived: false,
                summary: None,
            };
            match_turns(
                &other,
                &[Turn::text("user", prompt, &stamp)],
                std::slice::from_ref(&finding),
                &mut current,
            );
            assert!(current.ambiguous[0], "{agent:?}");
        }
    }
}

#[test]
fn openclaw_plain_text_does_not_match_a_sensitive_finding() {
    let now = 1_797_318_921_517;
    let file = FileEntry {
        codex_pages: vec![],
        id: "plain".into(),
        path: "synthetic.jsonl".into(),
        key: "synthetic".into(),
        modified: (now / 1000) as u64,
        model: None,
        archived: false,
        summary: None,
    };
    let finding = Finding {
        audit_id: 1,
        agent: Agent::Openclaw,
        at: now,
        turn: message_key("Synthetic phone 15200001234").unwrap(),
        explicit_id: None,
    };
    let mut candidates = Candidates::new(1);
    match_turns(
        &file,
        &[Turn::text(
            "user",
            "Synthetic ordinary text",
            &now.to_string(),
        )],
        &[finding],
        &mut candidates,
    );
    assert!(candidates.ids[0].is_none());
}

#[test]
fn openclaw_committed_repeats_keep_one_count_per_session_and_retry_existing_links() {
    let db = Database::memory().unwrap();
    let now = 1_797_318_921_517;
    db.insert_audit_logs_batch(&[varyai_backend::database::AuditLogEvent {
        timestamp: now,
        request_id: Some("synthetic-request".into()),
        session_id: None,
        app_type: "openclaw".into(),
        provider_id: "synthetic".into(),
        rule_id: "chinese_phone_number".into(),
        rule_name: "Phone".into(),
        rule_category: "pii".into(),
        risk_level: "MEDIUM".into(),
        action_taken: "redact_restore".into(),
        matched_snippet_masked: "[masked]".into(),
        location: None,
    }])
    .unwrap();
    let id = db
        .extension_connection()
        .lock()
        .unwrap()
        .query_row("SELECT MAX(id) FROM security_audit_logs", [], |row| {
            row.get(0)
        })
        .unwrap();
    let finding = Finding {
        audit_id: id,
        agent: Agent::Openclaw,
        at: now,
        turn: message_key("Synthetic phone 15200001234").unwrap(),
        explicit_id: None,
    };
    for session in ["older", "current"] {
        assert_eq!(record(&db, &finding, Agent::Openclaw, session).unwrap(), 1);
        assert_eq!(record(&db, &finding, Agent::Openclaw, session).unwrap(), 0);
    }
    let conn = db.extension_connection().lock().unwrap();
    for session in ["older", "current", "plain"] {
        let count: i64 = conn
            .query_row(
                &format!("{} AND session_id=?2", usage::REDACTIONS),
                rusqlite::params!["openclaw", session],
                |row| row.get(1),
            )
            .unwrap();
        assert_eq!(count, i64::from(session != "plain"));
    }
}
