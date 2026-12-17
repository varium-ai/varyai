use super::*;
use varyai_backend::proxy::usage::TokenUsage;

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
        cost_status: None,
        model_costs: Vec::new(),
        metrics: Default::default(),
        cost_credits: None,
        native_usage: NativeUsage::new(),
        native_total_tokens: None,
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
fn deepseek_served_version_reuses_configured_tariff_without_inventing_prices() {
    let db = database();
    let conn = db.conn.lock().unwrap();
    conn.execute(
        "UPDATE model_pricing SET input_cost_per_million='7' WHERE model_id='deepseek-flash'",
        [],
    )
    .unwrap();
    for model in [
        "DeepSeek-V4.1-Flash",
        "DeepSeek-V4.1-Flash-1214",
        "deepseek/DeepSeek-V4.1-Flash-1214",
    ] {
        let pricing = history_pricing(&conn, model).expect("documented version must resolve");
        assert_eq!(pricing.input_cost_per_million, Decimal::from(7), "{model}");
    }
    assert!(history_pricing(&conn, "DeepSeek-V4.2-Flash").is_none());
    conn.execute(
        "INSERT INTO model_pricing VALUES('deepseek-v4.1-flash','Custom','9','10','1','0')",
        [],
    )
    .unwrap();
    assert_eq!(
        history_pricing(&conn, "DeepSeek-V4.1-Flash")
            .unwrap()
            .input_cost_per_million,
        Decimal::from(9)
    );
}

#[test]
fn native_models_cache_savings_and_real_bill_are_preserved_for_every_agent() {
    let db = database();
    let temp = tempfile::tempdir().unwrap();
    let store = Store::with_history(temp.path().to_path_buf()).unwrap();
    for agent in Agent::ALL {
        let mut card = row(agent);
        card.native_usage = HashMap::from([
            (
                "fixture-a".into(),
                TokenUsage {
                    input_tokens: 100,
                    cache_read_tokens: 1_000,
                    ..Default::default()
                },
            ),
            (
                "fixture-b".into(),
                TokenUsage {
                    input_tokens: 200,
                    cache_read_tokens: 2_000,
                    ..Default::default()
                },
            ),
        ]);
        card.cost_usd = Some("12.345".into());
        let mut cards = [card];
        native(&db, &store, agent, &mut cards, None);
        let document = serde_json::to_value(&cards[0]).unwrap();
        assert_eq!(
            document["models"],
            serde_json::json!(["fixture-a", "fixture-b"]),
            "{agent:?}"
        );
        assert_eq!(cards[0].cost_usd.as_deref(), Some("12.345"), "{agent:?}");
        assert_eq!(
            cards[0].metrics.cache_saved_usd.as_deref(),
            Some("0.0081"),
            "{agent:?}"
        );
    }
}

#[test]
fn native_unknown_model_does_not_invent_cost_or_partial_cache_savings() {
    let db = database();
    let mut card = row(Agent::DeepseekHarness);
    for name in ["fixture-a", "unpriced-model"] {
        card.native_usage.insert(
            name.into(),
            TokenUsage {
                cache_read_tokens: 1_000,
                ..Default::default()
            },
        );
    }
    let mut cards = [card];
    let temp = tempfile::tempdir().unwrap();
    let store = Store::with_history(temp.path().to_path_buf()).unwrap();
    native(&db, &store, Agent::DeepseekHarness, &mut cards, None);
    assert_eq!(cards[0].cost_usd, None);
    assert_eq!(cards[0].metrics.cache_saved_usd, None);
    assert_eq!(cards[0].metrics.cache_read_tokens, Some(2_000));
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
fn deepseek_native_steps_keep_both_models_tokens_and_source_bytes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let path = root.join("sessions/work/session-one/session.v4.jsonl");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let records = [
        serde_json::json!({"type":"session","id":"session-one","title":"Synthetic pricing fixture"}),
        serde_json::json!({"type":"assistant/message","data":{"turn":1,"step":1,"message":{"source":{"replayState":{"response":{"responseModel":"DeepSeek-V4.1-Flash"}}}},"usage":{"inputTokens":10,"outputTokens":2,"cacheReadTokens":100,"totalTokens":112}}}),
        serde_json::json!({"type":"assistant/message","data":{"turn":1,"step":2,"message":{"source":{"replayState":{"response":{"responseModel":"fixture-b"}}}},"usage":{"inputTokens":10,"outputTokens":2,"cacheReadTokens":100,"totalTokens":112}}}),
    ];
    let original = records
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(&path, &original).unwrap();
    let db = database();
    let home = super::super::store(root).unwrap();
    let mut page = super::super::list_page(
        Agent::DeepseekHarness,
        0,
        &[(root, home)],
        &Default::default(),
        None,
    )
    .unwrap();
    let trace = Store::with_history(root.join("trace")).unwrap();
    native(&db, &trace, Agent::DeepseekHarness, &mut page.rows, None);
    assert_eq!(
        page.rows[0].models,
        vec!["DeepSeek-V4.1-Flash", "fixture-b"]
    );
    assert!(page.rows[0]
        .cost_usd
        .as_deref()
        .is_some_and(|cost| cost.parse::<Decimal>().unwrap() > Decimal::ZERO));
    assert_eq!(page.rows[0].metrics.input_tokens, Some(20));
    assert_eq!(page.rows[0].metrics.cache_read_tokens, Some(200));
    assert!(page.rows[0].metrics.cache_saved_usd.is_some());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
}

#[test]
fn tiered_native_cache_savings_require_request_boundaries() {
    let db = database();
    let conn = db.conn.lock().unwrap();
    conn.execute("INSERT INTO settings(key,value) VALUES(?1,?2)", params![format!("{}fixture-a", varyai_backend::services::model_pricing::CONTEXT_TIER_PREFIX), r#"[{"above":100,"inputCostPerMillion":"4","outputCostPerMillion":"8","cacheReadCostPerMillion":"0.4","cacheCreationCostPerMillion":"4"}]"#]).unwrap();
    let events = vec![(
        "fixture-a".into(),
        TokenUsage {
            input_tokens: 20,
            cache_read_tokens: 100,
            ..Default::default()
        },
    )];
    let totals = sum_events(&events).unwrap();
    assert_eq!(
        native_cache_savings(&conn, &totals, None, &HashMap::new()),
        None
    );
    assert_eq!(
        native_cache_savings(&conn, &totals, Some(&events), &HashMap::new()).as_deref(),
        Some("0.00036")
    );
}

#[test]
fn historical_group_aliases_do_not_price_today_s_preview_model_for_any_agent() {
    let db = database();
    let group_id = "00000000-0000-4000-8000-000000000002";
    let group: varyai_backend::services::intent_routing::RoutingGroup = serde_json::from_value(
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
fn ledger_cache_savings_apply_the_recorded_requests_context_tier() {
    let db = database();
    let conn = db.conn.lock().unwrap();
    conn.execute("INSERT INTO settings(key,value) VALUES(?1,?2)", params![format!("{}fixture-a", varyai_backend::services::model_pricing::CONTEXT_TIER_PREFIX), r#"[{"above":100,"inputCostPerMillion":"4","outputCostPerMillion":"8","cacheReadCostPerMillion":"0.4","cacheCreationCostPerMillion":"4"}]"#]).unwrap();
    conn.execute_batch("INSERT INTO proxy_request_logs(request_id,provider_id,app_type,session_id,model,input_tokens,cache_read_tokens,total_cost_usd,cost_multiplier,latency_ms,status_code,created_at) VALUES('tier-fixture','fixture','claude','pricing-session','fixture-a',20,100,'0.125','1',0,200,1)").unwrap();
    let usage = lookup(
        &conn,
        Agent::Claude,
        "fixture",
        Some("pricing-session"),
        &[],
        true,
    )
    .unwrap();
    assert_eq!(usage.cost.as_deref(), Some("0.125"));
    assert_eq!(usage.metrics.cache_saved_usd.as_deref(), Some("0.00036"));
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

#[test]
fn claude_native_multimodel_usage_prices_served_deepseek_version_and_keeps_payloads() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let path = root.join("projects/fixture/00000000-0000-4000-8000-000000000001.jsonl");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let original = [
        serde_json::json!({"type":"user","sessionId":"00000000-0000-4000-8000-000000000001","message":{"role":"user","content":"Synthetic pricing fixture"}}),
        serde_json::json!({"type":"assistant","sessionId":"00000000-0000-4000-8000-000000000001","message":{"id":"reply-one","role":"assistant","model":"DeepSeek-V4.1-Flash","content":[{"type":"text","text":"First synthetic response"}],"usage":{"input_tokens":10,"output_tokens":2,"cache_read_input_tokens":100}}}),
        serde_json::json!({"type":"assistant","sessionId":"00000000-0000-4000-8000-000000000001","message":{"id":"reply-two","role":"assistant","model":"fixture-b","content":[{"type":"text","text":"Second synthetic response"}],"usage":{"input_tokens":10,"output_tokens":2,"cache_read_input_tokens":100}}}),
    ].iter().map(ToString::to_string).collect::<Vec<_>>().join("\n");
    std::fs::write(&path, &original).unwrap();
    let db = database();
    let home = super::super::store(root).unwrap();
    let mut page =
        super::super::list_page(Agent::Claude, 0, &[(root, home)], &Default::default(), None)
            .unwrap();
    let trace = Store::with_history(root.join("trace")).unwrap();
    native(&db, &trace, Agent::Claude, &mut page.rows, None);
    assert_eq!(
        page.rows[0].models,
        vec!["DeepSeek-V4.1-Flash", "fixture-b"]
    );
    assert!(page.rows[0].cost_usd.is_some());
    assert_eq!(page.rows[0].metrics.cache_read_tokens, Some(200));
    assert!(page.rows[0].metrics.cache_saved_usd.is_some());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
}
