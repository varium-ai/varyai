use crate::access::Agent;
use crate::history::usage;
use http::HeaderMap;
use serde_json::json;
use std::sync::Arc;
use std::time::Instant;
use varyai_backend::database::Database;
use varyai_backend::proxy::intent::trace::Store;
use varyai_backend::services::usage_model_labels::UsageModelLabel;

#[test]
fn gateway_cards_resolve_only_admitted_usage_across_agents() {
    let db = Database::memory().unwrap();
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
    usage::gateway(&db, &store, &mut rows, None);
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
    usage::gateway(&db, &store, &mut rows, None);
    let key = store.history_match_key("qoder", "direct-fixture");
    let row = rows.iter().find(|r| r.key == key).unwrap();
    assert_eq!(row.cost_usd.as_deref(), Some("0.008"));
    assert_eq!(row.model, "direct-model");
}

#[test]
fn history_model_ids_resolve_or_keep_the_original_for_every_agent() {
    let store = Store::default();
    let db = Database::memory().unwrap();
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
            store.set_direct_history_model_for_test(&key, recorded);
        }
        let mut rows = store.history_observations().unwrap();
        usage::gateway(&db, &store, &mut rows, None);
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
