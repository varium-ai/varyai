use super::*;
use crate::app_config::AppType;
use crate::proxy::security::{self, SecurityRuntimeConfig};
use crate::session_manager::access;
use serde_json::json;
use std::{
    fs,
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};

fn write_journal(root: &Path, id: &str, prompt: &str, at: &str) {
    let chats = root.join(".gemini/tmp/project/chats");
    fs::create_dir_all(&chats).unwrap();
    fs::write(
        chats.join(format!("session-{id}.jsonl")),
        format!(
            "{}\n{}\n",
            json!({"sessionId":id,"projectHash":"project"}),
            json!({"id":"msg","type":"user","timestamp":at,"content":[{"text":"<session_context>CLI setup</session_context>"},{"text":prompt}]})
        ),
    )
    .unwrap();
}

#[test]
fn committed_gateway_redactions_reach_the_owned_native_session() {
    const MARKER: &str = "history-redaction-test.marker";
    const FIXTURE: &str = "VARY_HISTORY_REDACTION_FIXTURE";
    let Some(path) = std::env::var_os(FIXTURE) else {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        fs::write(root.join(MARKER), []).unwrap();
        let ok = Command::new(std::env::current_exe().unwrap())
            .args([
                "committed_gateway_redactions_reach_the_owned_native_session",
                "--nocapture",
            ])
            .env(FIXTURE, &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("HOME", &root)
            .env("USERPROFILE", &root)
            .env("PI_CODING_AGENT_DIR", root.join(".pi/agent"))
            .env_remove("PI_CODING_AGENT_SESSION_DIR")
            .env("XDG_DATA_HOME", root.join(".local/share"))
            .status()
            .unwrap();
        assert!(ok.success());
        return;
    };
    let root = Path::new(&path);
    assert!(
        root.starts_with(std::env::temp_dir().canonicalize().unwrap())
            && root.join(MARKER).is_file()
    );
    assert!(crate::config::get_device_config_dir().starts_with(root));
    let now = chrono::Utc::now().to_rfc3339();
    let prompt = "Vary local fixture fixture-phone 13800138000";
    let ambiguous = "Shared synthetic prompt 13900139000";
    write_journal(root, "correct", prompt, &now);
    write_journal(root, "unrelated", "Different input", &now);
    write_journal(root, "duplicate-a", ambiguous, &now);
    write_journal(root, "duplicate-b", ambiguous, &now);
    let omp = root.join(".omp/agent/sessions");
    fs::create_dir_all(&omp).unwrap();
    fs::write(omp.join("fixture.jsonl"), format!("{}\n{}\n",
        json!({"type":"session","version":3,"id":"omp-example"}),
        json!({"type":"message","id":"u","parentId":null,"timestamp":now,"message":{"role":"user","content":prompt}})
    )).unwrap();
    let harness = root.join(".dsh/sessions/project/session-example");
    fs::create_dir_all(&harness).unwrap();
    let events = [
        json!({"type":"session","id":"session-example"}),
        json!({"type":"user/message","time":chrono::Utc::now().timestamp_millis(),"data":{"source":{"kind":"user"},"content":prompt}}),
        json!({"type":"assistant/message","data":{"content":"Synthetic answer"}}),
    ];
    fs::write(
        harness.join("session.v4.jsonl"),
        events.map(|e| e.to_string()).join("\n"),
    )
    .unwrap();
    super::super::compression::pack_fixture(&harness.join("session.v4.jsonl"));
    for agent in [Agent::Gemini, Agent::Omp, Agent::DeepseekHarness] {
        let native = agent.home().unwrap().canonicalize().unwrap();
        assert!(native.starts_with(root));
        access::update(
            agent,
            Some(&super::super::digest(native.to_str().unwrap().as_bytes())),
        )
        .unwrap();
    }
    let database = root.join("varyai.db");
    let db = Arc::new(Database::init_native_at(&database).unwrap());
    security::runtime::set_security_runtime_for_test(SecurityRuntimeConfig::default());
    security::init_audit_logger(db.clone());

    let send = |app: &AppType, id: Option<&str>, input: &str, masked: bool| {
        let mut headers = http::HeaderMap::new();
        if let Some(id) = id {
            headers.insert("x-session-id", id.parse().unwrap());
        }
        let mut body = match app {
            AppType::Gemini => {
                json!({"contents":[{"role":"user","parts":[{"text":"<session_context>CLI setup</session_context>"},{"text":input}]}]})
            }
            AppType::DeepSeekHarness => json!({"messages":[
                {"role":"user","content":input},
                {"role":"user","content":[{"type":"text","text":"<system-reminder>Fixture runtime context</system-reminder>"}]},
                {"role":"user","content":"Time sampled while preparing turn 1, fixture clock"}
            ]}),
            AppType::Kimi => json!({"messages":[
                {"role":"user","content":input},
                {"role":"user","content":"<system-reminder>Fixture workspace</system-reminder>"},
                {"role":"user","content":"<system-reminder>Fixture clock</system-reminder>"}
            ]}),
            AppType::Codex | AppType::GrokBuild | AppType::T3Code => {
                json!({"input":[{"role":"user","content":[{"type":"input_text","text":input}]}]})
            }
            _ => json!({"messages":[{"role":"user","content":input}]}),
        };
        if matches!(app, AppType::Kimi) && id.is_none() {
            body["prompt_cache_key"] = json!("session_23b9123c-a603-49c9-b5d7-46307f137e21");
        }
        let before = body.clone();
        assert!(
            security::inspect_and_intercept_mut_with_headers(app, &mut body, &headers)
                .unwrap()
                .is_none()
        );
        assert_eq!(body != before, masked, "{}", app.as_str());
    };
    for agent in Agent::ALL {
        if agent == Agent::Omp {
            continue;
        }
        let app: AppType = agent.gateway_id().parse().unwrap();
        for id in ["first", "second"] {
            send(&app, Some(id), prompt, true);
        }
    }
    send(&AppType::Gemini, None, prompt, true);
    send(&AppType::DeepSeekHarness, None, prompt, true);
    send(&AppType::Kimi, None, prompt, true);
    send(&AppType::Gemini, None, ambiguous, true);
    send(&AppType::Pi, Some("omp-example"), prompt, true);

    let count = |db: &Database, agent, id: &str| -> u64 {
        let conn = db.extension_connection().lock().unwrap();
        conn.query_row(
            &format!("{} AND session_id=?2", usage::REDACTIONS),
            rusqlite::params![Agent::gateway_id(agent), session_id(agent, id).unwrap()],
            |r| r.get(1),
        )
        .unwrap()
    };
    let deadline = Instant::now() + Duration::from_secs(15);
    while count(&db, Agent::Gemini, "correct") != 1
        || count(&db, Agent::Omp, "omp-example") != 1
        || count(&db, Agent::DeepseekHarness, "session-example") != 1
        || count(
            &db,
            Agent::Kimi,
            "session_23b9123c-a603-49c9-b5d7-46307f137e21",
        ) != 1
    {
        assert!(
            Instant::now() < deadline,
            "missing native redaction attribution"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // Exercise the persisted projection with a fresh database connection.
    let reopened = Database::init_native_at(&database).unwrap();
    for agent in Agent::ALL {
        if agent != Agent::Omp {
            for id in ["first", "second"] {
                assert_eq!(count(&reopened, agent, id), 1, "{agent:?}");
            }
        }
        assert_eq!(count(&reopened, agent, "unrelated"), 0, "{agent:?}");
    }
    assert_eq!(count(&reopened, Agent::Gemini, "correct"), 1);
    assert_eq!(
        count(
            &reopened,
            Agent::Kimi,
            "session_23b9123c-a603-49c9-b5d7-46307f137e21"
        ),
        1
    );
    assert_eq!(
        count(&reopened, Agent::DeepseekHarness, "session-example"),
        1
    );
    assert_eq!(count(&reopened, Agent::Omp, "omp-example"), 1);
    for id in ["duplicate-a", "duplicate-b"] {
        assert_eq!(count(&reopened, Agent::Gemini, id), 0);
    }

    let history = super::super::list(Agent::Gemini, 0, None).unwrap();
    let mut rows = history.rows;
    usage::native(
        &reopened,
        &crate::proxy::intent::trace::Store::default(),
        Agent::Gemini,
        &mut rows,
        None,
    );
    let card = rows.iter().find(|row| row.native_id == "correct").unwrap();
    assert_eq!(
        serde_json::to_value(&card.metrics).unwrap()["redactions"],
        1
    );
    assert_eq!(
        super::super::detail(card.reference.clone(), 0)
            .unwrap()
            .messages[0]
            .text,
        prompt
    );

    access::update(Agent::Gemini, None).unwrap();
    let finding = Finding {
        agent: Agent::Gemini,
        audit_id: 1,
        turn: message_key(prompt).unwrap(),
        at: chrono::Utc::now().timestamp_millis(),
        explicit_id: None,
    };
    assert!(resolve(Agent::Gemini, &[finding]).is_err());
    security::runtime::set_security_runtime_for_test(SecurityRuntimeConfig {
        enabled: false,
        ..Default::default()
    });
    for agent in Agent::ALL {
        if agent != Agent::Omp {
            let app: AppType = agent.gateway_id().parse().unwrap();
            send(&app, Some("disabled"), prompt, false);
            assert_eq!(count(&reopened, agent, "disabled"), 0);
        }
    }
}

/// Replay a Gemini API-key request and journal created in an isolated CLI home.
/// The capture contains a synthetic prompt, request time (milliseconds) and native session ID.
#[test]
#[ignore = "requires an isolated Gemini CLI loopback capture"]
fn replay_native_gemini_redaction_capture() {
    replay_native_capture(
        Agent::Gemini,
        "VARY_TEST_GEMINI_REDACTION_CAPTURE",
        ".gemini",
    );
}

#[test]
#[ignore = "requires an isolated DeepSeek Harness headless loopback capture"]
fn replay_native_harness_redaction_capture() {
    replay_native_capture(
        Agent::DeepseekHarness,
        "VARY_TEST_HARNESS_REDACTION_CAPTURE",
        ".dsh",
    );
}

fn replay_native_capture(agent: Agent, variable: &str, home: &str) {
    let dir = std::path::PathBuf::from(std::env::var_os(variable).unwrap())
        .canonicalize()
        .unwrap();
    assert!(dir.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    let meta: Value =
        serde_json::from_slice(&fs::read(dir.join("redaction-capture.json")).unwrap()).unwrap();
    let mut body: Value =
        serde_json::from_slice(&fs::read(dir.join("sample.json")).unwrap()).unwrap();
    let turn = security::extractor::CurrentTurn::for_agent(&body, agent.gateway_id());
    let finding = Finding {
        at: meta["at"].as_i64().unwrap(),
        audit_id: 1,
        agent,
        explicit_id: None,
        turn: request_turn(&body, &turn).unwrap(),
    };
    let result = security::SecurityAuditEngine::inspect_and_redact_with_runtime(
        &mut body,
        &SecurityRuntimeConfig::default(),
    );
    assert!(
        !result.is_blocked()
            && result
                .findings
                .iter()
                .any(|f| f.rule_id == "chinese_phone_number"
                    && f.action == security::AuditAction::Redact
                    && !turn.is_historical(&f.location))
    );
    let root = dir.join(home);
    let mut candidates = Candidates::new(1);
    scan(
        agent,
        &root,
        &store(&root).unwrap(),
        &[finding],
        &mut candidates,
    )
    .unwrap();
    assert!(!candidates.ambiguous[0] && candidates.ids[0].as_deref() == meta["sessionId"].as_str());
}

#[test]
fn an_assistant_write_or_shared_index_does_not_date_an_old_user_prompt() {
    let now = chrono::Utc::now().timestamp_millis();
    let text = "synthetic repeated phrase";
    let finding = Finding {
        at: now,
        audit_id: 1,
        agent: Agent::Gemini,
        explicit_id: None,
        turn: message_key(text).unwrap(),
    };
    for (path, assistant, expected) in [
        ("session.jsonl", false, true),
        ("session.jsonl", true, false),
        ("shared.db", false, false),
    ] {
        let file = FileEntry {
            id: "session".into(),
            path: path.into(),
            key: "fixture".into(),
            modified: (now / 1000) as u64,
            model: None,
            archived: false,
            summary: None,
        };
        let mut turns = vec![Turn::text("user", text, "")];
        if assistant {
            turns.push(Turn::text("assistant", "old answer", ""));
        }
        let mut result = Candidates::new(1);
        match_turns(&file, &turns, std::slice::from_ref(&finding), &mut result);
        assert_eq!(result.ids[0].is_some(), expected);
    }
}

#[test]
fn fractional_hermes_timestamps_are_matched_within_the_same_turn_window() {
    let turn = Turn::text("user", "Synthetic prompt", "1700000000.12875");
    assert!(timely(&turn, 1700000000130, None));
    assert!(!timely(&turn, 1700000060130, None));
}
