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
fn historical_group_aliases_do_not_price_today_s_preview_model_for_any_agent() {
    let db = database();
    let group_id = "00000000-0000-4000-8000-000000000002";
    let group: crate::services::intent_routing::RoutingGroup = serde_json::from_value(
        serde_json::json!({
            "id": group_id, "name": "Synthetic mutable group", "enabled": true,
            "revision": 0, "members": [{"id":"member", "providerId":"fixture", "modelId":"fixture-a"}],
            "defaultMemberId":"member", "fallbackMemberIds":[],
            "intentRecognitionEnabled":false, "classifierTarget":null,
            "classificationBudgetMs":1000, "rules":[]
        }),
    )
    .unwrap();
    assert!(group.preview(None).is_ok());
    db.extension_connection()
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO intent_routing_groups(id,revision,config) VALUES(?1,0,?2)",
            params![group_id, serde_json::to_string(&group).unwrap()],
        )
        .unwrap();
    assert!(!db
        .get_usage_model_labels(&[group_id.into()])
        .unwrap()
        .is_empty());
    assert!(db
        .history_price_models(&[group_id.into()])
        .unwrap()
        .is_empty());
    let temp = tempfile::tempdir().unwrap();
    let store = Store::with_history(temp.path().to_path_buf()).unwrap();
    for agent in Agent::ALL {
        for recorded_bill in [None, Some("12.345".to_owned())] {
            let mut card = row(agent);
            card.model = None;
            card.model_alias = Some(format!("vary-auto/{group_id}"));
            card.cost_usd = recorded_bill.clone();
            card.native_usage.insert(
                format!("vary-auto/{group_id}"),
                TokenUsage {
                    input_tokens: 100,
                    cache_read_tokens: 1_000,
                    ..Default::default()
                },
            );
            let mut cards = [card];
            native(&db, &store, agent, &mut cards, None);
            assert_eq!(cards[0].cost_usd, recorded_bill, "{agent:?}");
            assert_eq!(cards[0].metrics.cache_saved_usd, None, "{agent:?}");
            assert_eq!(cards[0].metrics.cache_read_tokens, Some(1_000), "{agent:?}");
        }
    }
}

#[test]
fn ledger_estimates_do_not_replace_native_bills_but_recorded_proxy_bills_do() {
    let db = database();
    let temp = tempfile::tempdir().unwrap();
    let store = Store::with_history(temp.path().to_path_buf()).unwrap();
    for agent in Agent::ALL {
        for (ledger_cost, expected) in [("0", "12.345"), ("0.125", "0.125")] {
            db.conn.lock().unwrap().execute(
                "INSERT OR REPLACE INTO proxy_request_logs(request_id,provider_id,app_type,session_id,model,input_tokens,total_cost_usd,latency_ms,status_code,created_at) VALUES(?1,'fixture',?2,'pricing-session','fixture-a',100,?3,0,200,1)",
                params![format!("native-bill-{}", agent.gateway_id()), agent.gateway_id(), ledger_cost],
            ).unwrap();
            let mut card = row(agent);
            card.cost_usd = Some("12.345".into());
            let mut cards = [card];
            native(&db, &store, agent, &mut cards, None);
            assert_eq!(cards[0].cost_usd.as_deref(), Some(expected), "{agent:?}");
        }
    }
}

#[test]
fn mixed_recorded_and_estimated_ledger_costs_do_not_replace_native_bills() {
    let db = database();
    let temp = tempfile::tempdir().unwrap();
    let store = Store::with_history(temp.path().to_path_buf()).unwrap();
    for agent in Agent::ALL {
        for (request, cost) in [("recorded", "0.125"), ("estimated", "0")] {
            db.conn.lock().unwrap().execute(
                "INSERT INTO proxy_request_logs(request_id,provider_id,app_type,session_id,model,input_tokens,total_cost_usd,latency_ms,status_code,created_at) VALUES(?1,'fixture',?2,'pricing-session','fixture-a',100,?3,0,200,1)",
                params![format!("{}-{request}", agent.gateway_id()), agent.gateway_id(), cost],
            ).unwrap();
        }
        let mut card = row(agent);
        card.cost_usd = Some("12.345".into());
        let mut cards = [card];
        native(&db, &store, agent, &mut cards, None);
        assert_eq!(cards[0].cost_usd.as_deref(), Some("12.345"), "{agent:?}");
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
