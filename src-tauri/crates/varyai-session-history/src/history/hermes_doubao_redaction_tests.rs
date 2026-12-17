use super::*;
use crate::access;
use crate::history::{digest, list, list_page};
use serde_json::json;
use std::{
    fs,
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};
use varyai_backend::app_config::AppType;
use varyai_backend::proxy::security::{self, SecurityRuntimeConfig};

#[test]
fn hermes_numeric_timestamps_in_jsonl_and_export_correlate_headerless_redactions() {
    let now_ms = chrono::Utc::now().timestamp_millis();
    let now_secs = now_ms as f64 / 1000.0;
    let prompt = "Synthetic Hermes numeric timestamp phone 13800138000";

    // 1. sessions/<id>.jsonl with numeric timestamp and a following assistant turn
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let sessions = root.join("sessions");
    fs::create_dir_all(&sessions).unwrap();
    let jsonl = format!(
        "{}\n{}\n{}\n",
        json!({"type":"session","session_id":"hermes-jsonl-1"}),
        json!({"role":"user","timestamp":now_secs,"content":prompt}),
        json!({"role":"assistant","timestamp":now_secs + 0.2,"content":"Answer"}),
    );
    fs::write(sessions.join("hermes-jsonl-1.jsonl"), jsonl).unwrap();

    // 2. sessions/session_<id>.json export with numeric timestamp and assistant turn
    let export = json!({
        "session_id": "hermes-export-1",
        "model": "fixture-model",
        "messages": [
            {"role": "user", "timestamp": now_secs, "content": prompt},
            {"role": "assistant", "timestamp": now_secs + 0.2, "content": "Answer"}
        ]
    });
    fs::write(
        sessions.join("session_hermes-export-1.json"),
        export.to_string(),
    )
    .unwrap();

    // Verify jsonl alone
    let temp_jsonl = tempfile::tempdir().unwrap();
    fs::create_dir_all(temp_jsonl.path().join("sessions")).unwrap();
    fs::write(
        temp_jsonl.path().join("sessions/hermes-jsonl-1.jsonl"),
        format!(
            "{}\n{}\n{}\n",
            json!({"type":"session","session_id":"hermes-jsonl-1"}),
            json!({"role":"user","timestamp":now_secs,"content":prompt}),
            json!({"role":"assistant","timestamp":now_secs + 0.2,"content":"Answer"}),
        ),
    )
    .unwrap();
    let finding = Finding {
        audit_id: 1,
        agent: Agent::Hermes,
        at: now_ms,
        turn: message_key(prompt).unwrap(),
        explicit_id: None,
    };
    let mut c_jsonl = Candidates::new(1);
    scan(
        Agent::Hermes,
        temp_jsonl.path(),
        &store(temp_jsonl.path()).unwrap(),
        std::slice::from_ref(&finding),
        &mut c_jsonl,
    )
    .unwrap();
    assert_eq!(
        c_jsonl.attributable_id(0, &finding),
        Some("hermes-jsonl-1"),
        "Hermes JSONL with numeric timestamp and assistant reply must attribute"
    );

    // Verify export json alone
    let temp_export = tempfile::tempdir().unwrap();
    fs::create_dir_all(temp_export.path().join("sessions")).unwrap();
    fs::write(
        temp_export
            .path()
            .join("sessions/session_hermes-export-1.json"),
        export.to_string(),
    )
    .unwrap();
    let mut c_export = Candidates::new(1);
    scan(
        Agent::Hermes,
        temp_export.path(),
        &store(temp_export.path()).unwrap(),
        std::slice::from_ref(&finding),
        &mut c_export,
    )
    .unwrap();
    assert_eq!(
        c_export.attributable_id(0, &finding),
        Some("hermes-export-1"),
        "Hermes session_*.json export with numeric timestamp must attribute"
    );
}

#[test]
fn hermes_active_state_db_session_started_earlier_still_correlates_headerless() {
    let now_ms = chrono::Utc::now().timestamp_millis();
    let started_secs = (now_ms as f64 / 1000.0) - 3_600.0;
    let prompt_secs = now_ms as f64 / 1000.0;
    let prompt = "Synthetic Hermes long-running session phone 13800138000";

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let db = rusqlite::Connection::open(root.join("state.db")).unwrap();
    db.execute_batch(
        "CREATE TABLE sessions(id TEXT PRIMARY KEY,title TEXT,started_at REAL,ended_at REAL);
         CREATE TABLE messages(session_id TEXT,role TEXT,content TEXT,timestamp REAL,active INTEGER);",
    )
    .unwrap();
    db.execute(
        "INSERT INTO sessions VALUES('active-long','Long session',?1,NULL)",
        [started_secs],
    )
    .unwrap();
    db.execute(
        "INSERT INTO messages VALUES('active-long','user',?1,?2,1)",
        rusqlite::params![prompt, prompt_secs],
    )
    .unwrap();
    db.execute(
        "INSERT INTO sessions VALUES('stale-session','Stale session',?1,NULL)",
        [started_secs],
    )
    .unwrap();
    db.execute(
        "INSERT INTO messages VALUES('stale-session','user',?1,?2,1)",
        rusqlite::params![prompt, prompt_secs - 30.0],
    )
    .unwrap();
    drop(db);

    let finding = Finding {
        audit_id: 1,
        agent: Agent::Hermes,
        at: now_ms,
        turn: message_key(prompt).unwrap(),
        explicit_id: None,
    };
    let mut candidates = Candidates::new(1);
    scan(
        Agent::Hermes,
        &root,
        &store(&root).unwrap(),
        std::slice::from_ref(&finding),
        &mut candidates,
    )
    .unwrap();
    assert!(!candidates.ambiguous[0]);
    assert_eq!(
        candidates.attributable_id(0, &finding),
        Some("active-long"),
        "Active Hermes state.db session started >60s ago must not be filtered out before checking messages"
    );
}

#[test]
fn hermes_desktop_local_scope_counts_only_owned_source_and_generation() {
    for generation in [None, Some(3)] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let db = rusqlite::Connection::open(root.join("state.db")).unwrap();
        db.execute_batch(
            "CREATE TABLE sessions(id TEXT PRIMARY KEY,source TEXT,created_source TEXT,session_key TEXT,chat_id TEXT,parent_session_id TEXT,runtime_generation INTEGER);
             INSERT INTO sessions VALUES
             ('desktop-1','local','desktop','agent:main:local:dm:desktop-1','desktop-1',NULL,2),
             ('adjacent','local','desktop','agent:main:local:dm:adjacent','adjacent',NULL,2),
             ('fork','local','desktop','agent:main:local:dm:fork','fork','desktop-1',2),
             ('shared','local','desktop','agent:main:local:dm:shared','shared',NULL,2),
             ('sibling','local','desktop','agent:main:local:dm:shared','sibling',NULL,2);",
        )
        .unwrap();
        if let Some(generation) = generation {
            db.execute_batch(&format!(
                "CREATE TABLE conversation_generations(source TEXT,session_key TEXT,generation INTEGER,PRIMARY KEY(source,session_key));
                 INSERT INTO conversation_generations VALUES
                 ('local','agent:main:local:dm:desktop-1',{generation}),
                 ('cli','agent:main:local:dm:desktop-1',9);"
            ))
            .unwrap();
        }
        let mut page = list_page(
            Agent::Hermes,
            0,
            &[(&root, store(&root).unwrap())],
            &Default::default(),
            None,
        )
        .unwrap();
        assert_eq!(
            page.rows.len(),
            5,
            "All synthetic Desktop session cards must be exercised"
        );
        let scope = |source: &str, id: &str, boundary: &str| {
            format!(
                "hermes_gwk_{}",
                &digest(format!("{source}|agent:main:local:dm:{id}|{boundary}").as_bytes())[..24]
            )
        };
        let boundary = generation.map(|g| g.to_string()).unwrap_or_default();
        let audit = varyai_backend::database::Database::memory().unwrap();
        for (index, session) in [
            scope("local", "desktop-1", &boundary),
            scope("cli", "desktop-1", "9"),
            scope("cli", "desktop-1", &boundary),
            scope("local", "desktop-1", "2"),
            scope("local", "fork", ""),
            scope("local", "shared", ""),
        ]
        .iter()
        .enumerate()
        {
            audit.extension_connection().lock().unwrap().execute(
                "INSERT INTO security_audit_logs(id,timestamp,request_id,app_type,provider_id,rule_id,rule_name,rule_category,risk_level,action_taken,session_id,matched_snippet_masked,trigger_count)
                 VALUES (?1,1,'req','hermes','fixture','chinese_phone_number','Phone','pii','HIGH','redact_restore',?2,'[masked]',2)",
                rusqlite::params![index + 1, session],
            ).unwrap();
        }
        let trace = varyai_backend::proxy::intent::trace::Store::default();
        usage::native(&audit, &trace, Agent::Hermes, &mut page.rows, None);
        for row in &page.rows {
            assert_eq!(
                serde_json::to_value(&row.metrics).unwrap()["redactions"],
                usize::from(row.native_id == "desktop-1"),
                "Only the owned local conversation boundary counts; runtime generation, CLI source, adjacent sessions, forks and shared keys stay isolated: {}",
                row.native_id
            );
        }
        let scopes =
            crate::history::sources::readonly::hermes_audit_scopes(&root, &store(&root).unwrap());
        assert_eq!(
            scopes.get("desktop-1"),
            Some(&scope("local", "desktop-1", &boundary))
        );
        assert!(!scopes.contains_key("fork"));
        assert!(!scopes.contains_key("shared"));
        assert!(!scopes.contains_key("sibling"));
    }
}

#[test]
fn hermes_local_scope_without_generations_table_counts_redactions() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let db = rusqlite::Connection::open(root.join("state.db")).unwrap();
    db.execute_batch(
        "CREATE TABLE sessions(id TEXT PRIMARY KEY,source TEXT,session_key TEXT,chat_id TEXT,parent_session_id TEXT);
         INSERT INTO sessions VALUES('local-1','local','agent:main:local:dm:local-1','local-1',NULL);",
    )
    .unwrap();
    let mut page = list_page(
        Agent::Hermes,
        0,
        &[(&root, store(&root).unwrap())],
        &Default::default(),
        None,
    )
    .unwrap();
    let audit = varyai_backend::database::Database::memory().unwrap();
    let scope = format!(
        "hermes_gwk_{}",
        &digest(b"cli|agent:main:local:dm:local-1|")[..24]
    );
    audit
        .extension_connection()
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO security_audit_logs(id,timestamp,request_id,app_type,provider_id,rule_id,rule_name,rule_category,risk_level,action_taken,session_id,matched_snippet_masked)
             VALUES (1,1,'req','hermes','fixture','chinese_phone_number','Phone','pii','HIGH','redact',?1,'[masked]')",
            [&scope],
        )
        .unwrap();
    let store = varyai_backend::proxy::intent::trace::Store::default();
    usage::native(&audit, &store, Agent::Hermes, &mut page.rows, None);
    assert_eq!(
        serde_json::to_value(&page.rows[0].metrics).unwrap()["redactions"],
        1,
        "Hermes local scope must resolve even when conversation_generations table is absent"
    );
}

#[test]
fn hermes_affinity_header_and_different_sources_attribute_redaction_cards() {
    const FIXTURE: &str = "VARY_HERMES_REDACTION_FIXTURE";
    let Some(path) = std::env::var_os(FIXTURE) else {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let ok = Command::new(std::env::current_exe().unwrap())
            .args([
                "hermes_affinity_header_and_different_sources_attribute_redaction_cards",
                "--nocapture",
            ])
            .env(FIXTURE, &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("HOME", &root)
            .env("USERPROFILE", &root)
            .env("HERMES_HOME", root.join(".hermes"))
            .status()
            .unwrap();
        assert!(ok.success());
        return;
    };
    let root = Path::new(&path);
    let hermes_home = root.join(".hermes");
    fs::create_dir_all(hermes_home.join("sessions")).unwrap();
    assert_eq!(
        super::super::sources::readonly::home(Agent::Hermes),
        Some(hermes_home.clone()),
    );
    let states = serde_json::to_value(access::list().unwrap()).unwrap();
    let scope = states
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["agent"] == "hermes")
        .unwrap()["scope"]
        .as_str()
        .unwrap()
        .to_owned();
    access::update(Agent::Hermes, Some(&scope)).unwrap();

    // Initialize the SQLite database and background audit worker before
    // sampling fixture timestamps so slow disk migrations never push transcript
    // stamps outside HEADERLESS_REQUEST_SKEW_MS (3s).
    let db = Arc::new(Database::init_native_at(&root.join("varyai.db")).unwrap());
    security::runtime::set_security_runtime_for_test(SecurityRuntimeConfig::default());
    varyai_backend::session_manager::history_shared::register_settler(settle);
    security::init_audit_logger(db.clone());

    let now_ms = chrono::Utc::now().timestamp_millis();
    let now_secs = now_ms as f64 / 1000.0;
    let prompt_fork = "Synthetic Hermes fork gwk phone 13800138001";
    let prompt_jsonl = "Synthetic Hermes jsonl gwk phone 13800138002";
    let prompt_physical = "Synthetic Hermes physical header phone 13800138003";
    let prompt_export = "Synthetic Hermes export gwk phone 13800138004";
    let prompt_shared = "Synthetic Hermes distinct gwk shared 13800138005";

    // state.db with a forked session (parent_session_id IS NOT NULL -> no hermes_audit_scope)
    let state_db = rusqlite::Connection::open(hermes_home.join("state.db")).unwrap();
    state_db
        .execute_batch(
            "CREATE TABLE sessions(id TEXT PRIMARY KEY,source TEXT,session_key TEXT,chat_id TEXT,parent_session_id TEXT,started_at REAL,last_activity_at REAL);
             CREATE TABLE messages(session_id TEXT,role TEXT,content TEXT,timestamp REAL,active INTEGER);",
        )
        .unwrap();
    state_db
        .execute(
            "INSERT INTO sessions VALUES('fork-1','local','agent:main:local:dm:parent-1','fork-1','parent-1',?1,?2)",
            [now_secs - 120.0, now_secs],
        )
        .unwrap();
    state_db
        .execute(
            "INSERT INTO messages VALUES('fork-1','user',?1,?2,1),('fork-1','assistant','Reply',?3,1)",
            rusqlite::params![prompt_fork, now_secs, now_secs + 0.1],
        )
        .unwrap();
    state_db
        .execute(
            "INSERT INTO sessions VALUES('physical-1','local','agent:main:local:dm:physical-1','physical-1',NULL,?1,?2)",
            [now_secs, now_secs],
        )
        .unwrap();
    state_db
        .execute(
            "INSERT INTO messages VALUES('physical-1','user',?1,?2,1)",
            rusqlite::params![prompt_physical, now_secs],
        )
        .unwrap();
    for (id, delta) in [("scope-a", 0.0), ("scope-b", -0.5)] {
        state_db
            .execute(
                "INSERT INTO sessions VALUES(?1,'local',?2,?1,NULL,?3,?3)",
                rusqlite::params![id, format!("agent:main:local:dm:{id}"), now_secs + delta],
            )
            .unwrap();
        state_db
            .execute(
                "INSERT INTO messages VALUES(?1,'user',?2,?3,1)",
                rusqlite::params![id, prompt_shared, now_secs + delta],
            )
            .unwrap();
    }
    drop(state_db);

    // File-backed JSONL session and export JSON session (not in state.db)
    fs::write(
        hermes_home.join("sessions/file-gwk-1.jsonl"),
        format!(
            "{}\n{}\n{}\n",
            json!({"type":"session","id":"file-gwk-1"}),
            json!({"role":"user","timestamp":now_secs,"content":prompt_jsonl}),
            json!({"role":"assistant","timestamp":now_secs + 0.1,"content":"Answer"}),
        ),
    )
    .unwrap();
    fs::write(
        hermes_home.join("sessions/stale-gwk.jsonl"),
        format!(
            "{}\n{}\n",
            json!({"type":"session","id":"stale-gwk"}),
            json!({"role":"user","timestamp":now_secs - 30.0,"content":prompt_export}),
        ),
    )
    .unwrap();
    fs::write(
        hermes_home.join("sessions/session_export-gwk-1.json"),
        json!({
            "session_id": "export-gwk-1",
            "messages": [
                {"role": "user", "timestamp": now_secs, "content": prompt_export},
                {"role": "assistant", "timestamp": now_secs + 0.1, "content": "Answer"}
            ]
        })
        .to_string(),
    )
    .unwrap();

    let send = |header_name: Option<&str>, header_val: Option<&str>, text: &str| {
        let mut headers = http::HeaderMap::new();
        if let (Some(k), Some(v)) = (header_name, header_val) {
            headers.insert(
                http::header::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                v.parse().unwrap(),
            );
        }
        let mut body = json!({"messages":[{"role":"user","content":text}]});
        assert!(security::inspect_and_intercept_mut_with_headers(
            &AppType::Hermes,
            &mut body,
            &headers
        )
        .unwrap()
        .is_none());
    };

    // 1. Affinity header gwk_ on forked state.db session
    send(
        Some("x-vary-hermes-session-id"),
        Some("gwk_0123456789abcdef01234567"),
        prompt_fork,
    );
    // 2. Affinity header gwk_ on file-backed JSONL session
    send(
        Some("x-vary-hermes-session-id"),
        Some("gwk_fedcba9876543210fedcba98"),
        prompt_jsonl,
    );
    // 3. Explicit physical header matching native_id
    send(
        Some("x-hermes-session-id"),
        Some("physical-1"),
        prompt_physical,
    );
    // 4. Affinity header gwk_ on session_*.json export (must not settle on stale-gwk)
    send(
        Some("x-vary-hermes-session-id"),
        Some("gwk_aaaaaaaaaaaaaaaaaaaaaaaa"),
        prompt_export,
    );
    // 5. Distinct gwk_ scopes sending same prompt near-simultaneously must isolate to scope-a
    let gwk_a = format!("gwk_{}", &digest(b"cli|agent:main:local:dm:scope-a|")[..24]);
    send(
        Some("x-vary-hermes-session-id"),
        Some(&gwk_a),
        prompt_shared,
    );
    // 6. Wrong explicit physical header must not match fork-1
    send(
        Some("x-hermes-session-id"),
        Some("unrelated-physical"),
        prompt_fork,
    );

    let redaction_count = |id: &str| -> u64 {
        let mut rows = list(Agent::Hermes, 0, None).unwrap().rows;
        usage::native(
            &db,
            &varyai_backend::proxy::intent::trace::Store::default(),
            Agent::Hermes,
            &mut rows,
            None,
        );
        let row = rows.iter().find(|r| r.native_id == id).unwrap();
        serde_json::to_value(&row.metrics).unwrap()["redactions"]
            .as_u64()
            .unwrap_or(0)
    };

    let deadline = Instant::now() + Duration::from_secs(12);
    while redaction_count("fork-1") != 1
        || redaction_count("file-gwk-1") != 1
        || redaction_count("physical-1") != 1
        || redaction_count("export-gwk-1") != 1
        || redaction_count("scope-a") != 1
    {
        assert!(
            Instant::now() < deadline,
            "missing Hermes redaction attribution: fork-1={} file-gwk-1={} physical-1={} export-gwk-1={} scope-a={}",
            redaction_count("fork-1"),
            redaction_count("file-gwk-1"),
            redaction_count("physical-1"),
            redaction_count("export-gwk-1"),
            redaction_count("scope-a"),
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(redaction_count("stale-gwk"), 0);
    assert_eq!(redaction_count("scope-b"), 0);
}

#[test]
fn hermes_known_affinity_owner_never_falls_back_to_foreign_transcript() {
    let now_ms = chrono::Utc::now().timestamp_millis();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let db = rusqlite::Connection::open(root.join("state.db")).unwrap();
    db.execute_batch(
        "CREATE TABLE sessions(id TEXT PRIMARY KEY,source TEXT,session_key TEXT,chat_id TEXT,parent_session_id TEXT,started_at REAL);
         INSERT INTO sessions VALUES('owned','local','agent:main:local:dm:owned','owned',NULL,1);
         CREATE TABLE messages(session_id TEXT,role TEXT,content TEXT,timestamp REAL);",
    )
    .unwrap();
    drop(db);
    let prompt = "Synthetic repeated Hermes fixture";
    fs::create_dir_all(root.join("sessions")).unwrap();
    fs::write(
        root.join("sessions/foreign.jsonl"),
        format!(
            "{}\n{}\n",
            json!({"type":"session","id":"foreign"}),
            json!({"role":"user","content":prompt,"timestamp":now_ms})
        ),
    )
    .unwrap();
    let finding = Finding {
        audit_id: 1,
        agent: Agent::Hermes,
        at: now_ms,
        turn: message_key(prompt).unwrap(),
        explicit_id: Some(format!(
            "hermes_gwk_{}",
            &digest(b"cli|agent:main:local:dm:owned|")[..24]
        )),
    };
    let mut candidates = Candidates::new(1);
    scan(
        Agent::Hermes,
        &root,
        &store(&root).unwrap(),
        std::slice::from_ref(&finding),
        &mut candidates,
    )
    .unwrap();
    assert_eq!(candidates.attributable_id(0, &finding), None);
}

#[test]
fn doubao_agent_mode_trajectory_and_assignment_correlate_headerless_redactions() {
    let now_ms = chrono::Utc::now().timestamp_millis();
    let stamp = chrono::DateTime::from_timestamp_millis(now_ms)
        .unwrap()
        .to_rfc3339();
    let prompt = "Synthetic Doubao task phone 13800138000";

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder =
        root.join("Default/.doubaowork/agent_mode/workspace/.sessions/998877/agents/m_run/system");
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("assignment.md"),
        format!(
            "# Assignment\n- Agent ID: m_run\n- Role: main\n- Assigned by: user\n- Created: {stamp}\n\n> append-only: fixture\n\n## [{stamp}] 需求\n{prompt}\n"
        ),
    )
    .unwrap();
    fs::write(
        folder.join("trajectory.jsonl"),
        format!(
            "{}\n{}\n",
            json!({"role":"user","content":prompt}),
            json!({"role":"assistant","content":"Done"}),
        ),
    )
    .unwrap();

    let finding = Finding {
        audit_id: 1,
        agent: Agent::DoubaoWork,
        at: now_ms,
        turn: message_key(prompt).unwrap(),
        explicit_id: None,
    };
    let mut candidates = Candidates::new(1);
    scan(
        Agent::DoubaoWork,
        root,
        &store(root).unwrap(),
        std::slice::from_ref(&finding),
        &mut candidates,
    )
    .unwrap();
    assert!(!candidates.ambiguous[0]);
    assert_eq!(
        candidates.attributable_id(0, &finding),
        Some("998877"),
        "Doubao Work with both assignment.md and trajectory.jsonl (including assistant turn) must keep assignment timestamp for headerless correlation"
    );
}

#[test]
fn doubao_proxy_audit_session_id_is_prefixed_without_doubling() {
    let mut headers = http::HeaderMap::new();
    headers.insert("x-session-id", "123456".parse().unwrap());
    assert_eq!(
        security::audit_session_id(&AppType::DoubaoWork, &headers, &json!({})).as_deref(),
        Some("doubaowork_123456")
    );
    assert_eq!(
        security::audit_session_id(
            &AppType::DoubaoWork,
            &http::HeaderMap::new(),
            &json!({"metadata":{"session_id":"doubaowork_123456"}})
        )
        .as_deref(),
        Some("doubaowork_123456")
    );
}

#[test]
fn doubao_turn_without_client_meta_session_falls_back_to_assignment_headerless() {
    const FIXTURE: &str = "VARY_DOUBAO_TURN_FALLBACK_FIXTURE";
    let Some(path) = std::env::var_os(FIXTURE) else {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let ok = Command::new(std::env::current_exe().unwrap())
            .args([
                "doubao_turn_without_client_meta_session_falls_back_to_assignment_headerless",
                "--nocapture",
            ])
            .env(FIXTURE, &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("HOME", &root)
            .env("USERPROFILE", &root)
            .env("LOCALAPPDATA", root.join("AppData/Local"))
            .env("XDG_DATA_HOME", root.join(".local/share"))
            .status()
            .unwrap();
        assert!(ok.success());
        return;
    };
    let root = Path::new(&path);
    let data_home = if cfg!(target_os = "windows") {
        root.join("AppData/Local/DoubaoWork/User Data")
    } else if cfg!(target_os = "macos") {
        root.join("Library/Application Support/DoubaoWork")
    } else {
        root.join(".local/share/DoubaoWork")
    };
    let prompt = "Synthetic Doubao headerless fallback phone 13800138000";
    let folder = data_home
        .join("Default/.doubaowork/agent_mode/workspace/.sessions/555666/agents/m_1/system");
    fs::create_dir_all(&folder).unwrap();
    assert_eq!(
        super::super::sources::readonly::home(Agent::DoubaoWork),
        Some(data_home),
    );
    let states = serde_json::to_value(access::list().unwrap()).unwrap();
    let scope = states
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["agent"] == "doubaowork")
        .unwrap()["scope"]
        .as_str()
        .unwrap()
        .to_owned();
    access::update(Agent::DoubaoWork, Some(&scope)).unwrap();

    // Initialize SQLite and the audit logger before stamping assignment.md so
    // slow migration I/O never exceeds HEADERLESS_REQUEST_SKEW_MS (3s).
    let db = Arc::new(Database::init_native_at(&root.join("varyai.db")).unwrap());
    security::runtime::set_security_runtime_for_test(SecurityRuntimeConfig::default());
    varyai_backend::session_manager::history_shared::register_settler(settle);
    security::init_audit_logger(db.clone());

    let now_ms = chrono::Utc::now().timestamp_millis();
    let stamp = chrono::DateTime::from_timestamp_millis(now_ms)
        .unwrap()
        .to_rfc3339();
    fs::write(
        folder.join("assignment.md"),
        format!(
            "# Assignment\n- Agent ID: m_1\n- Role: main\n- Assigned by: user\n- Created: {stamp}\n\n> append-only: fixture\n\n## [{stamp}] 需求\n{prompt}\n"
        ),
    )
    .unwrap();
    fs::write(
        folder.join("trajectory.jsonl"),
        format!(
            "{}\n{}\n",
            json!({"role":"user","content":prompt}),
            json!({"role":"assistant","content":"Reply"}),
        ),
    )
    .unwrap();

    let mut envelope = json!({"messages":[{"role":"user","content":prompt}]});
    let _turn =
        varyai_backend::proxy::security::doubao_restoration::DoubaoTurn::prepare(&mut envelope)
            .unwrap();

    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        let mut rows = list(Agent::DoubaoWork, 0, None).unwrap().rows;
        usage::native(
            &db,
            &varyai_backend::proxy::intent::trace::Store::default(),
            Agent::DoubaoWork,
            &mut rows,
            None,
        );
        let count = rows
            .iter()
            .find(|r| r.native_id == "555666")
            .and_then(|r| serde_json::to_value(&r.metrics).unwrap()["redactions"].as_u64())
            .unwrap_or(0);
        if count == 1 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "DoubaoTurn without client_meta session did not attribute to assignment.md"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn hermes_and_doubao_card_counts_deduplicate_links_and_survive_database_reopen() {
    for (agent, native_id, relative) in [
        (Agent::Hermes, "fixture", "sessions/fixture.jsonl"),
        (
            Agent::DoubaoWork,
            "123456",
            "Default/.doubaowork/agent_mode/workspace/.sessions/123456/agents/m_1/system/trajectory.jsonl",
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            format!(
                "{}\n{}\n{}\n",
                json!({"type":"session","id":native_id}),
                json!({"role":"user","content":"Synthetic ordinary fixture","timestamp":1700000000}),
                json!({"role":"assistant","content":"Synthetic reply","timestamp":1700000001})
            ),
        )
        .unwrap();
        let database_path = root.join("varyai.db");
        {
            let db = Database::init_native_at(&database_path).unwrap();
            let conn = db.extension_connection().lock().unwrap();
            let session = session_id(agent, native_id).unwrap();
            for (audit_id, app, action) in [
                (1, agent.gateway_id(), "redact"),
                (2, agent.gateway_id(), "audit"),
                (3, "codex", "redact"),
            ] {
                conn.execute(
                    "INSERT INTO security_audit_logs(id,timestamp,request_id,app_type,provider_id,rule_id,rule_name,rule_category,risk_level,action_taken,session_id,matched_snippet_masked)
                     VALUES(?1,1,'fixture',?2,'fixture','fixture','Fixture','pii','HIGH',?3,?4,'[masked]')",
                    rusqlite::params![audit_id, app, action, &session],
                )
                .unwrap();
            }
            for _ in 0..2 {
                conn.execute(
                    "INSERT OR IGNORE INTO security_history_redactions VALUES(1,?1,?2)",
                    rusqlite::params![agent.gateway_id(), &session],
                )
                .unwrap();
            }
        }
        for _ in 0..2 {
            let db = Database::init_native_at(&database_path).unwrap();
            let home = store(&root).unwrap();
            let mut page = list_page(agent, 0, &[(&root, home)], &Default::default(), None).unwrap();
            usage::native(
                &db,
                &varyai_backend::proxy::intent::trace::Store::default(),
                agent,
                &mut page.rows,
                None,
            );
            let row = page.rows.iter().find(|row| row.native_id == native_id).unwrap();
            assert_eq!(serde_json::to_value(&row.metrics).unwrap()["redactions"], 1);
        }
    }
}
