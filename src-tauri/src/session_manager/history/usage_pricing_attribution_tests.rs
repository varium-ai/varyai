use super::*;
use crate::proxy::usage::TokenUsage;

fn row(agent: Agent) -> Row {
    Row {
        reference: super::super::Reference {
            agent,
            key: "pricing-fixture".into(),
        },
        title: None,
        project: None,
        updated: 1,
        archived: false,
        trashable: false,
        cleanup_effect: super::super::trash::Effect::Unsupported,
        model: Some("fixture-a".into()),
        provider: None,
        model_gateway: None,
        models: Vec::new(),
        model_alias: None,
        response_id: None,
        cost_usd: None,
        metrics: Default::default(),
        cost_credits: None,
        native_usage: NativeUsage::new(),
        native_usage_events: None,
        hermes_audit_scope: None,
        gateway_session_ids: Vec::new(),
        native_id: "pricing-session".into(),
        match_key: None,
        extra_match_keys: Vec::new(),
    }
}

fn database() -> Database {
    let db = Database::memory().unwrap();
    db.conn.lock().unwrap().execute_batch("INSERT INTO model_pricing VALUES('fixture-a','Synthetic A','1','2','0.1','1'); INSERT INTO model_pricing VALUES('fixture-b','Synthetic B','4','8','0.4','4');").unwrap();
    db
}

#[test]
fn ledger_models_cover_the_same_requests_as_the_total_for_every_agent() {
    let db = database();
    let temp = tempfile::tempdir().unwrap();
    let store = Store::with_history(temp.path().to_path_buf()).unwrap();
    for agent in Agent::ALL {
        for (model, cost) in [("fixture-a", "0.125"), ("fixture-b", "0.25")] {
            db.conn.lock().unwrap().execute("INSERT INTO proxy_request_logs(request_id,provider_id,app_type,session_id,model,total_cost_usd,latency_ms,status_code,created_at) VALUES(?1,'fixture',?2,'pricing-session',?3,?4,0,200,1)", params![format!("{}-{model}", agent.gateway_id()), agent.gateway_id(), model, cost]).unwrap();
        }
        let mut cards = [row(agent)];
        native(&db, &store, agent, &mut cards, None);
        assert_eq!(cards[0].cost_usd.as_deref(), Some("0.375"), "{agent:?}");
        assert_eq!(
            serde_json::to_value(&cards[0]).unwrap()["models"],
            serde_json::json!(["fixture-a", "fixture-b"]),
            "{agent:?}"
        );
    }
}

#[test]
fn native_and_ledger_identity_do_not_duplicate_the_same_model() {
    let db = database();
    db.conn.lock().unwrap().execute_batch("INSERT INTO providers(id,app_type,name,settings_config) VALUES('fixture','claude','Supplier','{}'); INSERT INTO proxy_request_logs(request_id,provider_id,app_type,session_id,model,total_cost_usd,latency_ms,status_code,created_at) VALUES('model-fixture','fixture','claude','pricing-session','fixture-a','0.125',0,200,1);").unwrap();
    let mut card = row(Agent::Claude);
    card.native_usage.insert(
        "fixture-a".into(),
        TokenUsage {
            input_tokens: 10,
            ..Default::default()
        },
    );
    let mut cards = [card];
    let temp = tempfile::tempdir().unwrap();
    let store = Store::with_history(temp.path().to_path_buf()).unwrap();
    native(&db, &store, Agent::Claude, &mut cards, None);
    assert_eq!(cards[0].models, vec!["fixture-a · Supplier"]);
}
