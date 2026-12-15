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
