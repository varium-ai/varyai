use super::*;
use crate::session_manager::access::Agent;
use http::{HeaderMap, HeaderValue};
use serde_json::{json, Value};

#[test]
fn explicit_history_accounting_ids_are_agent_scoped_and_exclude_side_requests() {
    let store = Store::default();
    for agent in Agent::ALL {
        let app = agent.gateway_id();
        let mut headers = HeaderMap::new();
        let body = serde_json::json!({"session_id":"fixture-history"});
        let expected = format!(
            "history v1:{}",
            store.history_match_key(app, "fixture-history")
        );
        assert_eq!(
            store.accounting_history_id(app, &headers, &body),
            Some(expected)
        );
        assert_eq!(
            store.accounting_history_id(app, &headers, &Value::Null),
            None
        );
        headers.insert(
            "x-session-id",
            HeaderValue::from_static("conflicting-history"),
        );
        assert_eq!(store.accounting_history_id(app, &headers, &body), None);
        headers.remove("x-session-id");
        headers.insert(
            "x-openai-subagent",
            HeaderValue::from_static("thread_title"),
        );
        assert_eq!(store.accounting_history_id(app, &headers, &body), None);
    }
}

fn listed(store: &Store) -> Value {
    serde_json::to_value(store.history_observations().unwrap()).unwrap()
}

#[test]
fn supplied_identity_projects_only_scoped_metadata_for_every_history_agent() {
    let store = Arc::new(Store::default());
    let id = "fixture-client-conversation";
    let body = json!({"metadata":{"session_id":id},"messages":[{"role":"user","content":"private fixture prompt"}]});
    let mut keys = BTreeSet::new();
    for agent in Agent::ALL {
        let app = agent.gateway_id();
        for _ in 0..2 {
            let trace = store.begin(
                app,
                "vary-auto/private-alias",
                "private group",
                "ordered",
                Instant::now(),
            );
            trace.observe_history(app, &HeaderMap::new(), &body);
        }
        let rows = listed(&store);
        let matches: Vec<_> = rows
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["agent"] == serde_json::to_value(agent).unwrap())
            .collect();
        assert_eq!(matches.len(), 1);
        let row = matches[0];
        assert_eq!(row.as_object().unwrap().len(), 4);
        assert!(row["updated"].is_i64());
        assert_eq!(row["model"], "");
        assert_eq!(row["key"], store.history_match_key(app, id));
        assert!(keys.insert(row["key"].as_str().unwrap().to_string()));
    }
    let output = listed(&store).to_string();
    for private in [
        id,
        "private fixture prompt",
        "private group",
        "private-alias",
    ] {
        assert!(!output.contains(private));
    }
    assert_ne!(
        Store::default().history_match_key("qoder", id),
        store.history_match_key("qoder", id)
    );
}

#[test]
fn history_requires_unambiguous_client_ids_and_skips_auxiliary_requests() {
    let store = Arc::new(Store::default());
    let body = json!({"previous_response_id":"fixture-response","prompt_cache_key":"fixture-cache",
        "metadata":{"user_id":"fixture-account"},"messages":[{"role":"user","content":"fixture"}]});
    let mut headers = HeaderMap::new();
    for name in [
        "x-request-id",
        "x-session-affinity",
        "x-magpie-session",
        "x-api-key",
    ] {
        headers.insert(name, HeaderValue::from_static("fixture-only"));
    }
    for agent in Agent::ALL {
        let app = agent.gateway_id();
        let trace = store.begin(app, "model", "group", "ordered", Instant::now());
        trace.session("routing-fallback", "consumer");
        trace.native_session("title-only-correlation");
        trace.observe_history(app, &headers, &body);
        let mut conflict = HeaderMap::new();
        conflict.append("x-session-id", HeaderValue::from_static("one"));
        conflict.append("x-session-id", HeaderValue::from_static("two"));
        trace.observe_history(app, &conflict, &body);
        trace.observe_history(app, &headers, &json!({"metadata":{"session_id":false}}));
        let aux = store.begin_with_kind(
            app,
            "model",
            "group",
            "ordered",
            Instant::now(),
            Some("compact"),
        );
        aux.observe_history(
            app,
            &headers,
            &json!({"metadata":{"session_id":"explicit"}}),
        );
    }
    assert_eq!(listed(&store), json!([]));
}

#[test]
fn native_carriers_keep_ids_and_editions_distinct() {
    let store = Arc::new(Store::default());
    for (app, header, id) in [
        ("grokbuild", "x-grok-conv-id", "grok_unchanged"),
        ("qoder", "x-qoder-session-id", "qoder_unchanged"),
        ("opencode", "x-opencode-session", "ses-fixture"),
        ("gemini", "x-session-id", "fixture-gemini"),
        ("t3code", "thread-id", "fixture-thread"),
        ("claude-desktop", "x-conversation-id", "desktop-fixture"),
        ("workbuddy", "x-conversation-id", "same-id"),
        ("workbuddy-ai", "x-conversation-id", "same-id"),
        ("trae", "x-session-id", "same-id"),
        ("trae-intl", "x-session-id", "same-id"),
    ] {
        let mut headers = HeaderMap::new();
        headers.insert(header, HeaderValue::from_static(id));
        let trace = store.begin(app, "model", "group", "ordered", Instant::now());
        trace.observe_history(app, &headers, &Value::Null);
        let key = store.history_match_key(app, id);
        assert!(listed(&store)
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["key"] == key));
    }
}

#[test]
fn gateway_bin_survives_restart_and_only_hides_through_observed_cutoff(
) -> Result<(), Box<dyn std::error::Error>> {
    for source in Agent::ALL {
        let other = match source {
            Agent::Trae => Agent::TraeIntl,
            Agent::TraeIntl => Agent::Trae,
            Agent::WorkbuddyAi => Agent::Workbuddy,
            _ => Agent::WorkbuddyAi,
        };
        verify_gateway_bin(source, other).map_err(|e| format!("{source:?}: {e}"))?;
    }
    Ok(())
}

fn verify_gateway_bin(source: Agent, other: Agent) -> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let home = root.path();
    let make = || Arc::new(Store::default().with_gateway_index(home));
    let store = make();
    let id = "synthetic-private-conversation-id";
    let now = chrono::Utc::now().timestamp();
    let old = (now - 100) * 1000;
    let seen = |store: &Arc<Store>, agent: Agent, at: i64| {
        let trace = store.begin(
            agent.gateway_id(),
            "private fixture model",
            "private fixture group",
            "ordered",
            Instant::now(),
        );
        trace.observe_history(
            agent.gateway_id(),
            &HeaderMap::new(),
            &json!({"metadata":{"session_id":id},"input":"synthetic private content"}),
        );
        trace.update(|r| r.started_at = at);
    };
    for agent in [source, other] {
        seen(&store, agent, old);
    }
    let key = store.history_match_key(source.gateway_id(), id);
    let selected = GatewayRef {
        agent: source,
        key: key.clone(),
        updated: old,
    };
    let forged = GatewayRef {
        agent: other,
        ..selected.clone()
    };
    assert!(store
        .gateway_trash_move(&[selected.clone(), forged])
        .is_err());
    assert_eq!(listed(&store).as_array().unwrap().len(), 2);
    store.gateway_trash_move(std::slice::from_ref(&selected))?;
    let remaining = listed(&store);
    assert_eq!(remaining.as_array().unwrap().len(), 1);
    assert_eq!(remaining[0]["agent"], serde_json::to_value(other)?);
    let bin = serde_json::to_value(store.gateway_trash_list()?)?;
    assert_eq!(bin["entries"][0]["key"], key);
    assert_eq!(bin["entries"][0]["updated"], old);
    let db = rusqlite::Connection::open(home.join("gateway-sessions.sqlite"))?;
    db.execute_batch("BEGIN IMMEDIATE")?;
    assert_eq!(listed(&store).as_array().unwrap().len(), 1);
    db.execute_batch("ROLLBACK")?;
    let count: i64 = db.query_row("SELECT COUNT(*) FROM trash", [], |row| row.get(0))?;
    assert_eq!(count, 1);
    let unrelated = store.history_match_key(other.gateway_id(), id);
    let bytes = std::fs::read(home.join("gateway-sessions.sqlite"))?;
    assert!(!bytes
        .windows(unrelated.len())
        .any(|s| s == unrelated.as_bytes()));
    let count: i64 = db.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE name='recent'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(count, 0);
    drop(db);
    drop(store);
    let store = make();
    assert_eq!(store.history_match_key(source.gateway_id(), id), key);
    assert_eq!(listed(&store), json!([]));
    store.gateway_trash_restore(&selected)?;
    drop(store);
    let store = make();
    assert_eq!(listed(&store)[0]["updated"], old);
    store.gateway_trash_move(std::slice::from_ref(&selected))?;
    seen(&store, source, now * 1000);
    assert_eq!(listed(&store).as_array().unwrap().len(), 1);
    let next = GatewayRef {
        updated: now * 1000,
        ..selected.clone()
    };
    assert_eq!(
        store.gateway_trash_move(std::slice::from_ref(&next)),
        Err("sessionHistory.gatewayActive")
    );
    assert_eq!(
        store.gateway_trash_move(std::slice::from_ref(&selected)),
        Err("sessionHistory.changed")
    );
    store.gateway_trash_restore(&selected)?;
    assert_eq!(listed(&store)[0]["updated"], next.updated);
    let idx = store
        .gateway_index
        .as_ref()
        .ok_or("missing fixture index")?;
    let live = store.recent_observations()?;
    idx.move_rows(std::slice::from_ref(&next), live, (now + 61) * 1000)?;
    assert!(idx.restore(&selected).is_err());
    assert!(idx.purge(&selected).is_err());
    assert_eq!(
        serde_json::to_value(idx.bin()?)?["entries"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    idx.purge(&next)?;
    assert!(idx.restore(&next).is_err());
    assert_eq!(serde_json::to_value(idx.bin()?)?["entries"], json!([]));
    assert_eq!(listed(&store), json!([]));
    drop(store);
    for file in std::fs::read_dir(home)? {
        let bytes = std::fs::read(file?.path())?;
        for raw in [
            id,
            "synthetic private content",
            "private fixture model",
            "private fixture group",
        ] {
            assert!(!bytes.windows(raw.len()).any(|part| part == raw.as_bytes()));
        }
    }
    Ok(())
}

#[test]
fn unavailable_gateway_storage_preserves_live_route_completion() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("fixture-file");
    std::fs::write(&file, b"fixture").unwrap();
    let store = Arc::new(Store::default().with_gateway_index(&file));
    let trace = store.begin("qwen", "fixture", "fixture", "ordered", Instant::now());
    trace.observe_history(
        "qwen",
        &HeaderMap::new(),
        &json!({"session_id":"fixture-id"}),
    );
    trace.finish(200, State::Completed);
    assert_eq!(
        store.rows.read().unwrap().front().unwrap().status,
        Some(200)
    );
    assert!(store.history_observations().is_err());
}

#[test]
fn direct_provider_requests_use_the_same_identity_without_creating_live_routes() {
    let store = Arc::new(Store::default());
    let body = json!({"metadata":{"session_id":"synthetic-direct"}});
    for agent in Agent::ALL {
        store.observe_direct_history(agent.gateway_id(), &HeaderMap::new(), &body);
        store.observe_direct_history(agent.gateway_id(), &HeaderMap::new(), &Value::Null);
    }
    assert!(store.rows.read().unwrap().is_empty());
    assert_eq!(listed(&store).as_array().unwrap().len(), Agent::ALL.len());
    let trace = store.begin("qwen", "routed", "group", "ordered", Instant::now());
    trace.observe_history("qwen", &HeaderMap::new(), &body);
    assert_eq!(listed(&store).as_array().unwrap().len(), Agent::ALL.len());
}

#[test]
fn gateway_cards_resolve_only_admitted_usage_across_agents() {
    let db = crate::database::Database::memory().unwrap();
    let store = Arc::new(Store::default());
    for agent in Agent::ALL {
        let app = agent.gateway_id();
        let body = json!({"metadata":{"session_id":"fixture-session"}});
        let trace = store.begin(app, "alias", "group", "ordered", Instant::now());
        let ledger_key = trace
            .observe_history(app, &HeaderMap::new(), &body)
            .unwrap();
        assert!(!ledger_key.contains("fixture-session"));
        db.conn.lock().unwrap().execute("INSERT INTO proxy_request_logs(request_id,provider_id,app_type,session_id,model,total_cost_usd,latency_ms,status_code,created_at)
            VALUES(?1,'fixture',?1,?2,'real-model','0.021',0,200,1)",[app,&ledger_key]).unwrap();
    }
    {
        let conn = db.extension_connection().lock().unwrap();
        for (agent, session, action) in [
            ("codex", "codex_fixture-session", "redact"),
            ("codex", "codex_fixture-session", "redact_restore"),
            ("codex", "codex_fixture-session", "block"),
            ("codex", "codex_another-session", "redact"),
            ("claude", "fixture-session", "redact"),
            ("trae", "trae_cn_fixture-session", "redact"),
            ("trae-intl", "trae_cn_fixture-session", "redact"),
        ] {
            conn.execute("INSERT INTO security_audit_logs(timestamp,app_type,session_id,provider_id,rule_id,rule_name,rule_category,risk_level,action_taken,matched_snippet_masked,trigger_count)
                VALUES(0,?1,?2,'fixture','rule','Rule','fixture','low',?3,'',8)",[agent,session,action]).unwrap();
        }
    }
    let mut rows = store.history_observations().unwrap();
    crate::session_manager::history::usage::gateway(&db, &store, &mut rows, None);
    assert_eq!(rows.len(), Agent::ALL.len());
    for r in rows {
        let redactions = serde_json::to_value(&r).unwrap()["metrics"]["redactions"]
            .as_u64()
            .unwrap_or_default();
        assert_eq!(
            redactions,
            match r.agent {
                Agent::Codex => 2,
                Agent::Trae | Agent::Claude => 1,
                _ => 0,
            }
        );
        assert_eq!(r.cost_usd.as_deref(), Some("0.021"));
        assert_eq!(r.model, "real-model");
    }
    store.observe_direct_history(
        "qoder",
        &HeaderMap::new(),
        &json!({"session_id":"direct-fixture"}),
    );
    db.conn.lock().unwrap().execute("INSERT INTO proxy_request_logs(request_id,provider_id,app_type,session_id,model,total_cost_usd,latency_ms,status_code,created_at)
        VALUES('direct','fixture','qoder','qoder_direct-fixture','direct-model','0.008',0,200,2)",[]).unwrap();
    let mut rows = store.history_observations().unwrap();
    crate::session_manager::history::usage::gateway(&db, &store, &mut rows, None);
    let key = store.history_match_key("qoder", "direct-fixture");
    let row = rows.iter().find(|r| r.key == key).unwrap();
    assert_eq!(row.cost_usd.as_deref(), Some("0.008"));
    assert_eq!(row.model, "direct-model");
}

#[test]
fn history_model_ids_resolve_or_keep_the_original_for_every_agent() {
    use crate::services::usage_model_labels::UsageModelLabel;
    let store = Store::default();
    let db = crate::database::Database::memory().unwrap();
    let id = format!("model-{}", "a".repeat(64));
    db.remember_usage_model_labels(&[UsageModelLabel {
        id: id.clone(),
        model: "demo".into(),
        display_name: "Fixture model".into(),
        provider_name: "Fixture supplier".into(),
    }])
    .unwrap();
    let known = format!("varyai/vary-provider/{id}");
    let original = format!("varyai/vary-provider/model-{}[1m]", "c".repeat(64));
    for recorded in [&known, &original, ""] {
        for agent in Agent::ALL {
            store.observe_direct_history(
                agent.gateway_id(),
                &HeaderMap::new(),
                &json!({"metadata":{"session_id":"fixture"}}),
            );
            let key = store.history_match_key(agent.gateway_id(), "fixture");
            let mut direct = store.direct_history.write().unwrap();
            direct.iter_mut().find(|row| row.key == key).unwrap().model = recorded.to_string();
        }
        let mut rows = store.history_observations().unwrap();
        crate::session_manager::history::usage::gateway(&db, &store, &mut rows, None);
        assert_eq!(rows.len(), Agent::ALL.len());
        for row in rows {
            let expected = if recorded == known {
                "Fixture model · Fixture supplier"
            } else {
                recorded
            };
            assert_eq!(row.model, expected, "{:?}", row.agent);
        }
    }
}

#[test]
fn kimi_native_cache_carrier_is_scoped_and_rejects_conflicts() {
    use super::session_history::checked_client_id;
    let id = "session_14d2d1d2-8e41-4d1c-ae97-7490612dc068";
    let headers = HeaderMap::new();
    let native = json!({"prompt_cache_key": id});
    assert_eq!(checked_client_id("kimi", &headers, &native), Ok(Some(id)));
    assert_eq!(checked_client_id("codex", &headers, &native), Ok(None));
    assert_eq!(
        checked_client_id(
            "kimi",
            &headers,
            &json!({"prompt_cache_key":"shared-cache"})
        ),
        Ok(None)
    );
    assert!(checked_client_id(
        "kimi",
        &headers,
        &json!({"prompt_cache_key":id,"session_id":"other"})
    )
    .is_err());
}

#[test]
fn redaction_identity_rejects_conflicts_and_accepts_the_two_trae_bridge_spellings() {
    use super::session_history::checked_client_id;
    let mut headers = http::HeaderMap::new();
    headers.insert("x-session-id", "one".parse().unwrap());
    for agent in crate::session_manager::access::Agent::ALL {
        assert!(checked_client_id(
            agent.gateway_id(),
            &headers,
            &serde_json::json!({"metadata":{"session_id":"two"}})
        )
        .is_err());
    }
    let headers = http::HeaderMap::new();
    for (agent, id) in [("trae", "trae_cn_one"), ("trae-intl", "trae_one")] {
        let body = serde_json::json!({"metadata":{"session_id":id},"chat_session_id":"one"});
        assert_eq!(checked_client_id(agent, &headers, &body), Ok(Some("one")));
    }
    let body = serde_json::json!({"request":{"session_id":"oauth-session"}});
    assert_eq!(
        checked_client_id("gemini", &headers, &body),
        Ok(Some("oauth-session"))
    );
}

#[test]
fn deepseek_reply_supplier_requires_one_successful_matching_response() {
    let store = Arc::new(Store::default());
    let record = |session: &str, reply: &str| {
        let r = store.begin(
            "deepseek-harness",
            "model",
            "group",
            "ordered",
            Instant::now(),
        );
        r.observe_history(
            "deepseek-harness",
            &HeaderMap::new(),
            &json!({"session_id":session}),
        );
        let provider = crate::provider::Provider::with_id(
            "p".into(),
            "Recorded Supplier".into(),
            json!({}),
            None,
        );
        r.plan(vec![Candidate::direct(&provider, "served")], None);
        r.response_id(reply);
        r.step(Kind::Connected, Some(0), Some(200));
        r.finish(200, State::Completed);
    };
    record("one", "reply-one");
    assert_eq!(
        store.deepseek_reply_supplier("one", "reply-one").as_deref(),
        Some("Recorded Supplier")
    );
    assert!(store
        .deepseek_reply_supplier("other", "reply-one")
        .is_none());
    assert!(store.deepseek_reply_supplier("one", "different").is_none());
    record("one", "reply-one");
    assert!(store.deepseek_reply_supplier("one", "reply-one").is_none());
}
