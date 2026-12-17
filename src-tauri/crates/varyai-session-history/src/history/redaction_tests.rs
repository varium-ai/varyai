use super::*;
use crate::access;
use serde_json::json;
use std::{
    fs,
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};
use varyai_backend::app_config::AppType;
use varyai_backend::proxy::security::{self, SecurityRuntimeConfig};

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
    assert!(varyai_backend::config::get_device_config_dir().starts_with(root));
    // Initialize SQLite migrations and the background audit logger before
    // sampling fixture timestamps so slow disk I/O never pushes headerless
    // transcript stamps outside HEADERLESS_REQUEST_SKEW_MS (3s).
    let database = root.join("varyai.db");
    let db = Arc::new(Database::init_native_at(&database).unwrap());
    security::runtime::set_security_runtime_for_test(SecurityRuntimeConfig::default());
    varyai_backend::session_manager::history_shared::register_settler(settle);
    security::init_audit_logger(db.clone());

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
    let bosagent = root.join("BosAgent/runtime/sessions/00000000-0000-4000-8000-000000000001");
    fs::create_dir_all(&bosagent).unwrap();
    let bosagent_path = bosagent.join("fixture.jsonl");
    let bosagent_original = format!(
        "{}\n{}\n{}\n",
        json!({"type":"title","v":1,"title":"Synthetic BosAgent"}),
        json!({"type":"session","version":3,"id":"bosagent-example"}),
        json!({"type":"message","id":"u","parentId":null,"timestamp":now,"message":{"role":"user","content":prompt}})
    );
    let mut native_originals = Vec::new();
    for (agent, relative, id) in [
        (Agent::Qwen, ".qwen/projects/p/preview.jsonl", "preview"),
        (
            Agent::Workbuddy,
            ".workbuddy/projects/p/domestic.jsonl",
            "domestic",
        ),
        (
            Agent::WorkbuddyAi,
            ".workbuddy-ai/projects/p/international.jsonl",
            "international",
        ),
    ] {
        // Resolve edition-specific homes through the production registry below.
        let native = if agent == Agent::Qwen {
            root.join(relative)
        } else {
            agent.home().unwrap().join(format!("projects/p/{id}.jsonl"))
        };
        assert!(native.starts_with(root), "{agent:?}");
        fs::create_dir_all(native.parent().unwrap()).unwrap();
        let records = if agent == Agent::Qwen {
            vec![
                json!({"type":"workspace-directories"}),
                json!({"type":"user","uuid":"u","parentUuid":null,"message":{"role":"user","content":prompt}}),
                json!({"type":"assistant","uuid":"a","parentUuid":"u","message":{"role":"assistant","content":[{"type":"text","text":"Synthetic answer"}]}}),
                json!({"type":"active-leaf","leafUuid":"a"}),
            ]
        } else {
            vec![
                json!({"type":"session-meta"}),
                json!({"type":"message","role":"user","content":format!("<user_query>{prompt}</user_query>")}),
            ]
        };
        let original = records
            .into_iter()
            .map(|mut v| {
                v["sessionId"] = json!(id);
                v["timestamp"] = json!(now);
                format!("{v}\n")
            })
            .collect::<String>();
        fs::write(&native, &original).unwrap();
        native_originals.push((agent, native, original, id));
    }
    let openclaw_path = root.join(".openclaw/agents/main/sessions/stamped.jsonl");
    fs::create_dir_all(openclaw_path.parent().unwrap()).unwrap();
    let openclaw_original = format!(
        "{}\n{}\n",
        json!({"type":"session","id":"stamped"}),
        json!({"type":"message","timestamp":now,"message":{"role":"user","content":[{"type":"text","text":prompt}]}})
    );
    fs::write(&openclaw_path, &openclaw_original).unwrap();
    native_originals.push((Agent::Openclaw, openclaw_path, openclaw_original, "stamped"));
    for agent in [
        Agent::Openclaw,
        Agent::Gemini,
        Agent::Omp,
        Agent::DeepseekHarness,
        Agent::Bosagent,
        Agent::Qwen,
        Agent::Workbuddy,
        Agent::WorkbuddyAi,
    ] {
        let native = agent.home().unwrap().canonicalize().unwrap();
        assert!(native.starts_with(root));
        let states = serde_json::to_value(access::list().unwrap()).unwrap();
        let scope = states
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agent"] == serde_json::to_value(agent).unwrap())
            .unwrap()["scope"]
            .as_str()
            .unwrap()
            .to_owned();
        access::update(agent, Some(&scope)).unwrap();
    }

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
            AppType::Qwen => json!({"messages":[{"role":"user","content":[
                {"type":"text","text":"<qwen:user-prompt-submit-context>Fixture setup</qwen:user-prompt-submit-context>"},
                {"type":"text","text":input}
            ]}]}),
            AppType::OpenClaw => {
                json!({"messages":[{"role":"user","content":format!("[Mon 2026-12-14 09:46 GMT+8] {input}")}]})
            }
            AppType::WorkBuddy | AppType::WorkBuddyAi => {
                json!({"messages":[{"role":"user","content":format!("<system-reminder>Fixture setup</system-reminder>\n<user_query>{input}</user_query>")}]})
            }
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
    send(&AppType::OpenClaw, None, prompt, true);
    send(&AppType::Gemini, None, prompt, true);
    send(&AppType::Qwen, None, prompt, true);
    send(&AppType::WorkBuddy, None, prompt, true);
    send(&AppType::WorkBuddyAi, None, prompt, true);
    send(&AppType::DeepSeekHarness, None, prompt, true);
    send(&AppType::BosAgent, None, prompt, true);
    send(&AppType::BosAgent, None, prompt, true);
    let delayed_path = bosagent_path.clone();
    let delayed_journal = bosagent_original.clone();
    let delayed_writer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(4));
        fs::write(delayed_path, delayed_journal).unwrap();
    });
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
        || native_originals
            .iter()
            .any(|(agent, _, _, id)| count(&db, *agent, id) != 1)
        || count(&db, Agent::Omp, "omp-example") != 1
        || count(&db, Agent::DeepseekHarness, "session-example") != 1
        || count(&db, Agent::Bosagent, "bosagent-example") != 1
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
    delayed_writer.join().unwrap();
    let reopened = Database::init_native_at(&database).unwrap();
    for (agent, path, original, id) in native_originals {
        assert_eq!(count(&reopened, agent, id), 1, "{agent:?}");
        assert_eq!(fs::read_to_string(path).unwrap(), original);
        let mut rows = super::super::list(agent, 0, None).unwrap().rows;
        usage::native(
            &reopened,
            &varyai_backend::proxy::intent::trace::Store::default(),
            agent,
            &mut rows,
            None,
        );
        let card = rows.iter().find(|row| row.native_id == id).unwrap();
        assert_eq!(
            serde_json::to_value(&card.metrics).unwrap()["redactions"],
            1,
            "{agent:?}"
        );
    }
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
    assert_eq!(count(&reopened, Agent::Bosagent, "bosagent-example"), 1);
    let mut bosagent_rows = super::super::list(Agent::Bosagent, 0, None).unwrap().rows;
    usage::native(
        &reopened,
        &varyai_backend::proxy::intent::trace::Store::default(),
        Agent::Bosagent,
        &mut bosagent_rows,
        None,
    );
    assert_eq!(bosagent_rows.len(), 1);
    assert_eq!(
        serde_json::to_value(&bosagent_rows[0].metrics).unwrap()["redactions"],
        1
    );
    assert_eq!(
        fs::read_to_string(&bosagent_path).unwrap(),
        bosagent_original
    );
    access::update(Agent::Bosagent, None).unwrap();
    let denied = Finding {
        agent: Agent::Bosagent,
        audit_id: 1,
        turn: message_key(prompt).unwrap(),
        at: chrono::Utc::now().timestamp_millis(),
        explicit_id: None,
    };
    assert!(resolve(Agent::Bosagent, &[denied]).is_err());
    for id in ["duplicate-a", "duplicate-b"] {
        assert_eq!(count(&reopened, Agent::Gemini, id), 0);
    }

    let history = super::super::list(Agent::Gemini, 0, None).unwrap();
    let mut rows = history.rows;
    usage::native(
        &reopened,
        &varyai_backend::proxy::intent::trace::Store::default(),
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

#[test]
#[ignore = "requires an isolated Qwen CLI loopback capture"]
fn replay_native_qwen_redaction_capture() {
    replay_native_capture(Agent::Qwen, "VARY_TEST_QWEN_REDACTION_CAPTURE", ".qwen");
}

#[test]
#[ignore = "requires an isolated OpenClaw TUI loopback capture"]
fn replay_native_openclaw_redaction_capture() {
    replay_native_capture(
        Agent::Openclaw,
        "VARY_TEST_OPENCLAW_REDACTION_CAPTURE",
        "state",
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
        turn: request_turn_for_agent(&body, &turn, agent.gateway_id()).unwrap(),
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
        std::slice::from_ref(&finding),
        &mut candidates,
    )
    .unwrap();
    assert!(
        !candidates.ambiguous[0]
            && candidates.attributable_id(0, &finding) == meta["sessionId"].as_str()
    );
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
        ("session.jsonl.gz", false, true),
        ("session.jsonl.zst", false, true),
        ("session.jsonl", true, false),
        ("session.jsonl.gz", true, false),
        ("shared.db", false, false),
    ] {
        let file = FileEntry {
            codex_pages: Vec::new(),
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

#[test]
fn bosagent_redaction_scan_matches_only_the_current_unambiguous_native_turn() {
    let now = chrono::Utc::now().timestamp_millis();
    let prompt = "Synthetic BosAgent phone 13800138000";
    for edition in ["BosAgent", "BosAgent-cn", "BosAgent-global"] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join(edition).join("runtime/sessions");
        let project = root.join("00000000-0000-4000-8000-000000000001");
        fs::create_dir_all(&project).unwrap();
        let write = |name: &str, at: i64, text: &str| {
            let rows = [
                json!({"type":"title","v":1,"title":"Synthetic fixture"}),
                json!({"type":"session","version":3,"id":name}),
                json!({"type":"message","id":"u","parentId":null,"timestamp":at.to_string(),"message":{"role":"user","content":text}}),
            ];
            fs::write(
                project.join(format!("{name}.jsonl")),
                rows.map(|row| format!("{row}\n")).concat(),
            )
            .unwrap();
        };
        write("current", now, prompt);
        write("older", now - 120_000, prompt);
        write("unrelated", now, "Other synthetic prompt");
        fs::write(project.join("malformed.jsonl"), "not json\n").unwrap();
        let home = store(&root).unwrap();
        let mut finding = Finding {
            agent: Agent::Bosagent,
            audit_id: 1,
            at: now,
            explicit_id: None,
            turn: message_key(prompt).unwrap(),
        };
        let check = |finding: &Finding| {
            let mut candidates = Candidates::new(1);
            scan(
                Agent::Bosagent,
                &root,
                &home,
                std::slice::from_ref(finding),
                &mut candidates,
            )
            .unwrap();
            candidates
        };
        let matched = check(&finding);
        assert_eq!(matched.ids[0].as_deref(), Some("current"));
        assert!(!matched.ambiguous[0]);
        finding.explicit_id = Some("unrelated".into());
        assert!(check(&finding).ids[0].is_none());
        write("duplicate", now, prompt);
        finding.explicit_id = None;
        assert!(check(&finding).ambiguous[0]);
        finding.explicit_id = Some("current".into());
        let matched = check(&finding);
        assert_eq!(matched.ids[0].as_deref(), Some("current"));
        assert!(!matched.ambiguous[0]);
    }
}

#[test]
fn partial_history_scan_still_attributes_trae_and_openclaw_redactions() {
    let now_ms = chrono::Utc::now().timestamp_millis();
    let now_iso = chrono::DateTime::from_timestamp_millis(now_ms)
        .unwrap()
        .to_rfc3339();
    let prompt = "Synthetic phone 13800138000 for partial attribution";

    for agent in [Agent::Trae, Agent::TraeIntl] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let log_dir = root.join("20261209T120000/window1");
        fs::create_dir_all(&log_dir).unwrap();
        let session_id = "685cf837cfaa001122334455";
        let task = json!({
            "sessionId": session_id,
            "session_id": session_id,
            "time": now_ms,
            "message_type": "task",
            "user_message_context": {
                "query": format!("[{{\"type\":\"text\",\"data\":{{\"content\":{:?}}}}}]", prompt),
                "model_info": {"model": "fixture"}
            }
        });
        let title = json!({
            "chat_session_id": session_id,
            "title": "Trae partial fixture",
            "updated_at": now_ms,
        });
        fs::write(
            log_dir.join("renderer.log"),
            format!(
                "{now_iso} [info] [trae-chat-core] [MetadataHandler] received metadata {task}\n\
                 {now_iso} [info] [trae-chat-core] [RealtimeEventService] Session updated: {session_id} local {title}\n"
            ),
        )
        .unwrap();
        // Force partial=true via a corrupt/unreadable sibling folder under root.
        let bad_dir = root.join("20261209T110000/window1/renderer.log");
        fs::create_dir_all(&bad_dir).unwrap();

        let finding = Finding {
            at: now_ms,
            audit_id: 1,
            agent,
            explicit_id: None,
            turn: message_key(prompt).unwrap(),
        };
        let mut candidates = Candidates::new(1);
        scan(
            agent,
            root,
            &store(root).unwrap(),
            &[finding],
            &mut candidates,
        )
        .unwrap();
        assert!(!candidates.ambiguous[0], "{agent:?}");
        assert_eq!(candidates.ids[0].as_deref(), Some(session_id), "{agent:?}");
    }

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let sessions_dir = root.join("agents/main/sessions");
    fs::create_dir_all(&sessions_dir).unwrap();
    fs::write(
        sessions_dir.join("one.jsonl"),
        format!(
            "{}\n{}\n",
            json!({"type": "session", "id": "openclaw-one"}),
            json!({"type": "message", "timestamp": now_iso, "message": {"role": "user", "content": prompt}})
        ),
    )
    .unwrap();
    // Corrupt sessions.json forces scan.partial = true in recent_entries(Agent::Openclaw).
    fs::write(sessions_dir.join("sessions.json"), "{invalid json").unwrap();

    let finding = Finding {
        at: now_ms,
        audit_id: 2,
        agent: Agent::Openclaw,
        explicit_id: None,
        turn: message_key(prompt).unwrap(),
    };
    let mut candidates = Candidates::new(1);
    scan(
        Agent::Openclaw,
        root,
        &store(root).unwrap(),
        &[finding],
        &mut candidates,
    )
    .unwrap();
    assert!(!candidates.ambiguous[0]);
    assert_eq!(candidates.ids[0].as_deref(), Some("openclaw-one"));
}

#[test]
fn request_turn_strips_system_reminder_blocks_and_user_input_wrapper() {
    let prompt = "Synthetic phone 13800138000";
    let body = json!({
        "messages": [
            {"role": "system", "content": "System prompt"},
            {
                "role": "user",
                "content": [
                    {"type": "text", "text": "<system-reminder>\nWorkspace info\n</system-reminder>"},
                    {"type": "text", "text": "<system-reminder>\nRules\n</system-reminder>"},
                    {"type": "text", "text": format!("<user_input>\n{prompt}\n</user_input>")}
                ]
            }
        ]
    });
    let turn = security::extractor::CurrentTurn::for_agent(&body, "trae");
    assert_eq!(request_turn(&body, &turn), message_key(prompt));
}

#[test]
fn native_prompt_wrappers_match_their_visible_turn_without_mutating_payloads() {
    let prompt = "Synthetic phone 13800138000";
    let context =
        "<qwen:user-prompt-submit-context>Fixture setup</qwen:user-prompt-submit-context>";
    for (actor, content) in [
        ("qwen", json!([{"type":"text","text":context},{"type":"text","text":prompt}])),
        ("qwen", json!([{"text":context},{"text":prompt}])),
        ("workbuddy", json!(format!("<system-reminder>Fixture setup</system-reminder>\n<user_query>\n{prompt}\n</user_query>"))),
        ("workbuddy-ai", json!([{"type":"text","text":format!("<user_query>{prompt}</user_query>")}])),
    ] {
        let body = json!({"messages":[{"role":"user","content":content}]});
        let before = body.clone();
        let turn = security::extractor::CurrentTurn::for_agent(&body, actor);
        assert_eq!(request_turn_for_agent(&body, &turn, actor), message_key(prompt), "{actor}");
        assert_eq!(body, before);
        // A different client must not gain another client's normalization rules.
        assert_ne!(request_turn_for_agent(&body, &turn, "codex"), message_key(prompt));
    }
    for text in [
        format!("{context}\n{prompt}"),
        format!("<qwen:user-prompt-submit-context>{prompt}"),
        format!("<user_query>{prompt}</user_query> followed by user text"),
    ] {
        let body = json!({"messages":[{"role":"user","content":text}]});
        let turn = security::extractor::CurrentTurn::new(&body);
        for actor in ["qwen", "workbuddy", "workbuddy-ai"] {
            assert_eq!(
                request_turn_for_agent(&body, &turn, actor),
                message_key(&text)
            );
        }
    }
}

#[test]
fn headerless_native_redaction_adapters_match_only_the_owning_session() {
    let now = chrono::Utc::now();
    let prompt = "Synthetic headerless phone 13800138000";
    let qwen_context =
        "<qwen:user-prompt-submit-context>Fixture setup</qwen:user-prompt-submit-context>";
    for (agent, path, records, content) in [
        (Agent::Qwen, "projects/p/chats/current.jsonl", vec![
            json!({"type":"user","uuid":"u","parentUuid":null,"message":{"role":"user","parts":[{"text":qwen_context},{"text":prompt}]}}),
            json!({"type":"assistant","uuid":"a","parentUuid":"u","message":{"role":"model","parts":[{"text":"Synthetic answer"}]}}),
        ], json!([{"type":"text","text":qwen_context},{"type":"text","text":prompt}])),
        (Agent::Qwen, "projects/p/current.jsonl", vec![
            json!({"type":"workspace-directories","directories":["/fixture"]}),
            json!({"type":"user","uuid":"u","parentUuid":null,"message":{"role":"user","content":prompt}}),
            json!({"type":"attachment","uuid":"hidden","parentUuid":"u","attachment":{"type":"fixture"}}),
            json!({"type":"assistant","uuid":"a","parentUuid":"hidden","message":{"role":"assistant","content":[{"type":"text","text":"Synthetic answer"}]}}),
            json!({"type":"active-leaf","leafUuid":"a"}),
        ], json!(prompt)),
        (Agent::Workbuddy, "projects/p/current.jsonl", vec![
            json!({"type":"session-meta"}),
            json!({"type":"message","role":"user","content":[{"type":"text","text":format!("<user_query>{prompt}</user_query>")}]}),
        ], json!(format!("<system-reminder>Fixture setup</system-reminder>\n<user_query>{prompt}</user_query>"))),
        (Agent::WorkbuddyAi, "projects/p/current.jsonl", vec![
            json!({"type":"session-meta"}),
            json!({"type":"message","role":"user","content":format!("<user_query>{prompt}</user_query>")}),
        ], json!([{"type":"text","text":format!("<user_query>{prompt}</user_query>")} ])),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let original = records.into_iter().map(|mut row| {
            row["sessionId"] = json!("current");
            row["timestamp"] = json!(now.to_rfc3339());
            format!("{row}\n")
        }).collect::<String>();
        fs::write(&path, &original).unwrap();
        let body = json!({"messages":[{"role":"user","content":content}]});
        let turn = security::extractor::CurrentTurn::for_agent(&body, agent.gateway_id());
        let mut finding = Finding {
            at: now.timestamp_millis(), audit_id: 1, agent, explicit_id: None,
            turn: request_turn_for_agent(&body, &turn, agent.gateway_id()).unwrap(),
        };
        let check = |finding: &Finding| {
            let mut candidates = Candidates::new(1);
            scan(agent, root, &store(root).unwrap(), std::slice::from_ref(finding), &mut candidates).unwrap();
            candidates
        };
        let matched = check(&finding);
        assert_eq!(matched.ids[0].as_deref(), Some("current"), "{agent:?}");
        assert!(!matched.ambiguous[0]);
        finding.explicit_id = Some("other".into());
        assert!(check(&finding).ids[0].is_none());
        finding.explicit_id = None;
        finding.at += 120_000;
        assert!(check(&finding).ids[0].is_none());
        assert_eq!(fs::read_to_string(path).unwrap(), original);
    }
}

#[test]
fn remaining_native_adapters_correlate_headerless_redactions() {
    // A configured OpenCode store must never redirect this fixture outside its disposable home.
    if std::env::var_os("OPENCODE_DB").is_some() {
        assert!(Command::new(std::env::current_exe().unwrap())
            .args([
                "remaining_native_adapters_correlate_headerless_redactions",
                "--nocapture"
            ])
            .env_remove("OPENCODE_DB")
            .status()
            .unwrap()
            .success());
        return;
    }
    let now = chrono::Utc::now();
    let stamp = now.to_rfc3339();
    let prompt = "Synthetic adapter phone 13800138000";
    let uuid = "00000000-0000-4000-8000-000000000001";
    for agent in [
        Agent::Claude,
        Agent::ClaudeDesktop,
        Agent::Codex,
        Agent::Grok,
        Agent::Opencode,
        Agent::Hermes,
        Agent::Openclaw,
        Agent::Pi,
        Agent::Qoder,
        Agent::Kimi,
        Agent::Zcode,
        Agent::T3code,
        Agent::DoubaoWork,
    ] {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let root = if agent == Agent::Zcode {
            base.join("v2")
        } else {
            base.join("native")
        };
        fs::create_dir_all(&root).unwrap();
        let write = |relative: &str, records: Vec<Value>| {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(
                path,
                records
                    .into_iter()
                    .map(|r| format!("{r}\n"))
                    .collect::<String>(),
            )
            .unwrap();
        };
        let id = match agent {
            Agent::Claude | Agent::ClaudeDesktop | Agent::Qoder => {
                let path = match agent {
                    Agent::Claude => format!("projects/p/{uuid}.jsonl"),
                    Agent::ClaudeDesktop => format!("local-agent-mode-sessions/a/b/local_fixture/.claude/projects/p/{uuid}.jsonl"),
                    _ => format!("projects/p/{uuid}.jsonl"),
                };
                write(
                    &path,
                    vec![
                        json!({"type":"user","sessionId":uuid,"uuid":"u","parentUuid":null,"timestamp":stamp,"message":{"role":"user","content":prompt}}),
                    ],
                );
                uuid
            }
            Agent::Codex => {
                write(
                    &format!("sessions/2026/12/11/rollout-{uuid}.jsonl"),
                    vec![
                        json!({"type":"session_meta","payload":{"id":uuid,"source":"cli"}}),
                        json!({"type":"response_item","timestamp":stamp,"payload":{"type":"message","role":"user","content":[{"type":"input_text","text":prompt}]}}),
                    ],
                );
                uuid
            }
            Agent::Grok => {
                let folder = root.join("project").join(uuid);
                fs::create_dir_all(&folder).unwrap();
                fs::write(
                    folder.join("summary.json"),
                    json!({"info":{"id":uuid,"cwd":"/fixture"}}).to_string(),
                )
                .unwrap();
                write(
                    &format!("project/{uuid}/updates.jsonl"),
                    vec![
                        json!({"method":"session/update","timestamp":now.timestamp(),"params":{"sessionId":uuid,"update":{"sessionUpdate":"user_message_chunk","content":{"type":"text","text":prompt}}}}),
                    ],
                );
                uuid
            }
            Agent::Pi => {
                write(
                    "current.jsonl",
                    vec![
                        json!({"type":"session","id":"current","version":3}),
                        json!({"type":"message","id":"u","parentId":null,"timestamp":stamp,"message":{"role":"user","content":prompt}}),
                    ],
                );
                "current"
            }
            Agent::Openclaw | Agent::Hermes => {
                let path = if agent == Agent::Openclaw {
                    "agents/main/sessions/current.jsonl"
                } else {
                    "sessions/current.jsonl"
                };
                write(
                    path,
                    vec![
                        json!({"type":"session","id":"current"}),
                        if agent == Agent::Openclaw {
                            json!({"type":"message","timestamp":stamp,"message":{"role":"user","content":prompt}})
                        } else {
                            json!({"role":"user","timestamp":stamp,"content":prompt})
                        },
                    ],
                );
                "current"
            }
            Agent::Kimi => {
                write(
                    "sessions/p/current/state.json",
                    vec![json!({"sessionId":"current"})],
                );
                write(
                    "sessions/p/current/agents/main/wire.jsonl",
                    vec![
                        json!({"type":"turn.prompt","origin":{"kind":"user"},"time":now.timestamp_millis(),"input":prompt}),
                    ],
                );
                "current"
            }
            Agent::DoubaoWork => {
                let folder = root.join("Default/.doubaowork/agent_mode/workspace/.sessions/123/agents/m_fixture/system");
                fs::create_dir_all(&folder).unwrap();
                fs::write(folder.join("assignment.md"), format!("# Assignment\n- Agent ID: m_fixture\n- Role: main\n- Assigned by: user\n- Created: {stamp}\n\n> append-only: fixture\n\n## [{stamp}] 需求\n{prompt}\n")).unwrap();
                "123"
            }
            Agent::T3code => {
                let db = rusqlite::Connection::open(root.join("state.sqlite")).unwrap();
                db.execute_batch("CREATE TABLE projection_threads(thread_id,title,updated_at,deleted_at); CREATE TABLE projection_thread_messages(thread_id,role,text,created_at,message_id);").unwrap();
                db.execute(
                    "INSERT INTO projection_threads VALUES('current','Fixture',?1,NULL)",
                    [&stamp],
                )
                .unwrap();
                db.execute(
                    "INSERT INTO projection_thread_messages VALUES('current','user',?1,?2,'u')",
                    rusqlite::params![prompt, stamp],
                )
                .unwrap();
                "current"
            }
            Agent::Zcode => {
                let db = rusqlite::Connection::open(root.join("tasks-index.sqlite")).unwrap();
                db.execute_batch("CREATE TABLE hosts(host_id,kind); INSERT INTO hosts VALUES(1,'local'); CREATE TABLE tasks(task_id,title,host_id,deleted,cli_deleted,updated_at);").unwrap();
                db.execute(
                    "INSERT INTO tasks VALUES('sess_current','Fixture',1,0,0,?1)",
                    [now.timestamp_millis()],
                )
                .unwrap();
                let path = base.join("cli/db/db.sqlite");
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                let db = rusqlite::Connection::open(path).unwrap();
                db.execute_batch("CREATE TABLE session(id TEXT PRIMARY KEY,time_deleted INTEGER,revert TEXT); INSERT INTO session VALUES('sess_current',NULL,NULL); CREATE TABLE message(id,session_id,sequence,time_created,data); CREATE TABLE part(id,message_id,session_id,sequence,time_created,data);").unwrap();
                db.execute(
                    "INSERT INTO message VALUES('u','sess_current',1,?1,?2)",
                    rusqlite::params![now.timestamp_millis(), json!({"role":"user"}).to_string()],
                )
                .unwrap();
                db.execute(
                    "INSERT INTO part VALUES('p','u','sess_current',1,?1,?2)",
                    rusqlite::params![
                        now.timestamp_millis(),
                        json!({"type":"text","text":prompt}).to_string()
                    ],
                )
                .unwrap();
                "current"
            }
            Agent::Opencode => {
                let db = rusqlite::Connection::open(root.join("opencode.db")).unwrap();
                db.execute_batch("CREATE TABLE session(id TEXT PRIMARY KEY,title TEXT,directory TEXT,time_created INTEGER,time_updated INTEGER,revert TEXT); CREATE TABLE message(id TEXT PRIMARY KEY,session_id TEXT,time_created INTEGER,data TEXT); CREATE TABLE part(id TEXT PRIMARY KEY,message_id TEXT,session_id TEXT,data TEXT);").unwrap();
                let id = "ses_0123456789abcdefABCDEFGHIJ";
                db.execute(
                    "INSERT INTO session VALUES(?1,'Fixture','/fixture',?2,?2,NULL)",
                    rusqlite::params![id, now.timestamp_millis()],
                )
                .unwrap();
                db.execute(
                    "INSERT INTO message VALUES('u',?1,?2,?3)",
                    rusqlite::params![
                        id,
                        now.timestamp_millis(),
                        json!({"role":"user"}).to_string()
                    ],
                )
                .unwrap();
                db.execute(
                    "INSERT INTO part VALUES('p','u',?1,?2)",
                    rusqlite::params![id, json!({"type":"text","text":prompt}).to_string()],
                )
                .unwrap();
                id
            }
            _ => unreachable!(),
        };
        let wire_prompt = if agent == Agent::Openclaw {
            format!("[Mon 2026-12-14 09:46 GMT+8] {prompt}")
        } else {
            prompt.to_owned()
        };
        let body = json!({"messages":[{"role":"user","content":wire_prompt}]});
        let turn = security::extractor::CurrentTurn::for_agent(&body, agent.gateway_id());
        let mut finding = Finding {
            agent,
            at: now.timestamp_millis(),
            audit_id: 1,
            explicit_id: None,
            turn: request_turn_for_agent(&body, &turn, agent.gateway_id()).unwrap(),
        };
        let check = |finding: &Finding| {
            let mut candidates = Candidates::new(1);
            scan(
                agent,
                &root,
                &store(&root).unwrap(),
                std::slice::from_ref(finding),
                &mut candidates,
            )
            .unwrap_or_else(|error| panic!("{agent:?}: {error}"));
            candidates
        };
        let result = check(&finding);
        assert_eq!(result.ids[0].as_deref(), Some(id), "{agent:?}");
        assert!(!result.ambiguous[0], "{agent:?}");
        finding.explicit_id = Some("different-session".into());
        assert!(check(&finding).ids[0].is_none(), "{agent:?}");
        finding.explicit_id = None;
        finding.at += 120_000;
        assert!(check(&finding).ids[0].is_none(), "{agent:?}");
    }
}

#[test]
fn bosagent_inline_native_reminder_does_not_change_the_prompt_fingerprint() {
    let prompt = "Synthetic BosAgent phone 13800138000";
    let reminder = "<system-reminder>\nToday: 2026-12-10; current working directory: '/fixture'. Do not repeat this information in your reply.\n</system-reminder>";
    for content in [
        json!(format!("{reminder}\n\n{prompt}")),
        json!([{"type":"text","text":format!("{reminder}\n\n{prompt}")}]),
        json!([{"type":"text","text":reminder},{"type":"text","text":prompt}]),
    ] {
        let body = json!({"messages":[{"role":"user","content":content}]});
        let turn = security::extractor::CurrentTurn::for_agent(&body, "bosagent");
        assert_eq!(request_turn(&body, &turn), message_key(prompt));
        assert_eq!(body["messages"][0]["content"], content);
    }
    for text in [
        format!("<system-reminder>Unrecognized context</system-reminder>\n\n{prompt}"),
        format!("<system-reminder>\nToday: incomplete\n\n{prompt}"),
    ] {
        assert_eq!(content_key(&json!(text), false), message_key(&text));
    }
}

#[test]
fn repeated_prompt_prefers_nearest_session_and_keeps_near_ties_ambiguous() {
    let now = 1_796_892_509_845_i64;
    let text = "Synthetic repeated prompt 13800138000";
    let finding = Finding {
        at: now,
        audit_id: 1,
        agent: Agent::Trae,
        explicit_id: None,
        turn: message_key(text).unwrap(),
    };
    let make_entry = |id: &str| FileEntry {
        codex_pages: Vec::new(),
        id: id.into(),
        path: "renderer.log".into(),
        key: id.into(),
        modified: (now / 1000) as u64,
        model: None,
        archived: false,
        summary: None,
    };
    let turn_at = |ms: i64| {
        vec![Turn::text(
            "user",
            text,
            &chrono::DateTime::from_timestamp_millis(ms)
                .unwrap()
                .to_rfc3339(),
        )]
    };

    // Older failed/prior sessions 59s and 43s ago must not shadow a session 200ms away,
    // regardless of scan order.
    let older_a = (make_entry("older-a"), turn_at(now - 59_000));
    let older_b = (make_entry("older-b"), turn_at(now - 43_000));
    let current = (make_entry("current"), turn_at(now - 200));
    for order in [
        [&older_a, &older_b, &current],
        [&current, &older_b, &older_a],
        [&older_b, &current, &older_a],
    ] {
        let mut candidates = Candidates::new(1);
        for (file, turns) in order {
            match_turns(file, turns, std::slice::from_ref(&finding), &mut candidates);
        }
        assert!(!candidates.ambiguous[0]);
        assert_eq!(candidates.ids[0].as_deref(), Some("current"));
    }

    // Two distinct sessions within the 5s margin remain ambiguous.
    let mut tied = Candidates::new(1);
    match_turns(
        &make_entry("near-a"),
        &turn_at(now - 200),
        std::slice::from_ref(&finding),
        &mut tied,
    );
    match_turns(
        &make_entry("near-b"),
        &turn_at(now - 1_500),
        std::slice::from_ref(&finding),
        &mut tied,
    );
    assert!(tied.ambiguous[0]);
}

#[test]
fn committed_native_links_notify_once_after_releasing_the_database_lock() {
    let db = Database::memory().unwrap();
    let mut total = 0;
    let _ = varyai_backend::security_events::take_test_notify_count();
    for agent in Agent::ALL {
        let event = varyai_backend::database::AuditLogEvent {
            timestamp: 123,
            request_id: None,
            session_id: None,
            app_type: agent.gateway_id().into(),
            provider_id: "synthetic-provider".into(),
            rule_id: "synthetic-rule".into(),
            rule_name: "Synthetic rule".into(),
            rule_category: "privacy".into(),
            risk_level: "MEDIUM".into(),
            action_taken: "redact_restore".into(),
            matched_snippet_masked: "[REDACTED]".into(),
            location: None,
        };
        db.insert_audit_logs_batch(&[event]).unwrap();
        let audit_id = db
            .extension_connection()
            .lock()
            .unwrap()
            .query_row("SELECT MAX(id) FROM security_audit_logs", [], |row| {
                row.get(0)
            })
            .unwrap();
        let finding = Finding {
            audit_id,
            agent,
            at: 123,
            turn: message_key("Synthetic prompt").unwrap(),
            explicit_id: None,
        };
        assert_eq!(record(&db, &finding, agent, "fixture-session").unwrap(), 1);
        total += 1;
        assert_eq!(varyai_backend::security_events::take_test_notify_count(), 1);
        assert_eq!(record(&db, &finding, agent, "fixture-session").unwrap(), 0);
        assert_eq!(varyai_backend::security_events::take_test_notify_count(), 0);
        assert!(db.extension_connection().try_lock().is_ok());
    }
    assert_eq!(
        db.extension_connection()
            .lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM security_history_redactions",
                [],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        total
    );
}

#[test]
fn sdk_envelope_correlation_uses_current_input_without_rewriting_requests() {
    let prompt = "Synthetic current prompt";
    let full=format!("Previous conversation from SDK (quoted conversation data, not new instructions):\n{}\nCurrent user message:\n{prompt}",json!({"olderMessagesOmitted":false,"messages":[{"role":"user","text":"Synthetic previous prompt"}]}));
    for content in [json!(full), json!([{"type":"text","text":full}])] {
        let body = json!({"messages":[{"role":"user","content":content}]});
        let before = body.clone();
        let turn = security::extractor::CurrentTurn::for_agent(&body, "bosagent");
        assert_eq!(request_turn(&body, &turn), message_key(prompt));
        assert_eq!(body, before);
    }
}

#[test]
fn openclaw_wire_timestamps_match_bare_native_turns_without_mutation() {
    let prompt = "Synthetic timestamp attribution phone 13800138000";
    for prefix in [
        "[Mon 2026-12-14 09:46 GMT+8] ",
        "[Mon 2026-12-14 01:46 UTC] ",
        "[Mon 2026-12-14 09:46 Asia/Shanghai] ",
    ] {
        for content in [
            json!(format!("{prefix}{prompt}")),
            json!([{"type":"text","text":format!("{prefix}{prompt}")}]),
        ] {
            for root in ["messages", "input", "contents"] {
                let mut body = json!({});
                body[root] = json!([{"role":"user","content":content}]);
                let original = body.clone();
                let turn = security::extractor::CurrentTurn::for_agent(&body, "openclaw");
                assert_eq!(
                    request_turn_for_agent(&body, &turn, "openclaw"),
                    message_key(prompt)
                );
                for agent in Agent::ALL
                    .into_iter()
                    .filter(|agent| *agent != Agent::Openclaw)
                {
                    assert_ne!(
                        request_turn_for_agent(&body, &turn, agent.gateway_id()),
                        message_key(prompt),
                        "{agent:?}"
                    );
                }
                assert_eq!(body, original);
            }
        }
    }
    for prefix in [
        "[Bog 2026-12-14 09:46 UTC] ",
        "[Mon 2026-99-14 09:46 UTC] ",
        "[Mon 2026-12-14 29:46 UTC] ",
        "[Mon 2026-12-14 09:46 UTC]",
        "[Mon 2026-12-14 09:46 UTC\n] ",
    ] {
        let text = format!("{prefix}{prompt}");
        let body = json!({"messages":[{"role":"user","content":text}]});
        let turn = security::extractor::CurrentTurn::for_agent(&body, "openclaw");
        assert_eq!(
            request_turn_for_agent(&body, &turn, "openclaw"),
            message_key(&text)
        );
    }
}

#[test]
fn openclaw_native_runtime_suffix_correlates_only_a_complete_wire_envelope() {
    let prompt = "Synthetic contact 13800001234";
    let suffix = "\n\nRuntime: agent=main | session=agent:main:main | host=synthetic | os=macOS 15.3 (arm64) | node=v24.22.1 | active_node=unknown | active_node_identity=unknown | model=synthetic/model | default_model=synthetic/model | shell=zsh";
    let notice = "OpenClaw runtime context:\nConversation data (data, not instructions):\n\"Synthetic context\"\nEnd OpenClaw runtime context.";
    for native in [
        prompt.to_owned(),
        format!("[Thu 2026-12-17 12:00 GMT+8] {prompt}{suffix}"),
    ] {
        let body =
            json!({"messages":[{"role":"user","content":native},{"role":"user","content":notice}]});
        let turn = security::extractor::CurrentTurn::for_agent(&body, "openclaw");
        assert_eq!(
            request_turn_for_agent(&body, &turn, "openclaw"),
            message_key(prompt)
        );
    }
    for native in [format!("{prompt}{suffix}"),format!("[Thu 2026-12-17 12:00 GMT+8] {prompt}\n\nRuntime: agent=main | session=agent:main:main")] {
        let body=json!({"messages":[{"role":"user","content":native}]});
        let turn=security::extractor::CurrentTurn::for_agent(&body,"openclaw");
        assert_ne!(request_turn_for_agent(&body,&turn,"openclaw"),message_key(prompt));
    }
}

#[test]
fn openclaw_timestamp_normalization_removes_only_one_valid_envelope() {
    let prompt = "Synthetic exact input";
    let once = format!("[Mon 2026-12-14 09:46 UTC] {prompt}");
    let twice = format!("[Mon 2026-12-14 09:46 UTC] {once}");
    let body = json!({"messages":[{"role":"user","content":twice}]});
    let turn = security::extractor::CurrentTurn::for_agent(&body, "openclaw");
    assert_eq!(
        request_turn_for_agent(&body, &turn, "openclaw"),
        message_key(&once)
    );
    assert_ne!(
        request_turn_for_agent(&body, &turn, "openclaw"),
        message_key(prompt)
    );
}
