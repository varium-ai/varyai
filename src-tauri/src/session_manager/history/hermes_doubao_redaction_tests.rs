use super::*;
use crate::app_config::AppType;
use crate::proxy::security::{self, SecurityRuntimeConfig};
use crate::session_manager::access;
use crate::session_manager::history::{digest, list, list_page};
use serde_json::json;
use std::{
    fs,
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};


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
    let audit = crate::database::Database::memory().unwrap();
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
    let store = crate::proxy::intent::trace::Store::default();
    usage::native(&audit, &store, Agent::Hermes, &mut page.rows, None);
    assert_eq!(
        serde_json::to_value(&page.rows[0].metrics).unwrap()["redactions"],
        1,
        "Hermes local scope must resolve even when conversation_generations table is absent"
    );
}
