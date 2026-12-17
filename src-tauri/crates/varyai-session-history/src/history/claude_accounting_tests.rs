use super::*;

#[test]
fn subagent_scope_totals_are_independent_of_proxy_or_native_billing_source() {
    use varyai_backend::services::usage_scope::{self, UsageScope};
    for proxy in [false, true] {
        let db = Database::memory().unwrap();
        let conn = db.conn.lock().unwrap();
        for (request, kind, tokens, cost) in [
            ("main", "main", [16, 18, 0, 0], "0.1"),
            ("child", "subagent", [59676, 1020, 10240, 0], "0.130576"),
            ("helper", "auxiliary", [10, 2, 0, 0], "0.02"),
        ] {
            insert(
                &conn,
                request,
                "claude",
                200,
                tokens,
                cost,
                if proxy { "proxy" } else { "session_log" },
            );
            usage_scope::record(
                &conn,
                request,
                "claude",
                &UsageScope {
                    kind,
                    subagent: (kind == "subagent").then(|| "fixture-agent".into()),
                },
            )
            .unwrap();
        }
        let usage = lookup(
            &conn,
            Agent::Claude,
            "fixture",
            Some("fixture-session"),
            &[],
            true,
        )
        .unwrap();
        assert_eq!(usage.metrics.input_tokens, Some(59702));
        assert_eq!(usage.metrics.output_tokens, Some(1040));
        assert_eq!(usage.cost.as_deref(), Some("0.250576"));
        let child = usage
            .metrics
            .usage_breakdown
            .iter()
            .find(|b| b.kind == "subagent")
            .unwrap();
        assert_eq!(
            child.input_tokens
                + child.output_tokens
                + child.cache_read_tokens
                + child.cache_creation_tokens,
            70936
        );
        assert_eq!(child.cost_usd.as_deref(), Some("0.130576"));
        assert_eq!(
            usage
                .metrics
                .usage_breakdown
                .iter()
                .map(|b| b.input_tokens)
                .sum::<u64>(),
            59702
        );
    }
}

#[test]
fn unassigned_proxy_reconciliation_restores_session_totals_without_global_double_counting() {
    use varyai_backend::services::usage_stats::{reconcile_proxy_session, DedupKey};
    let db = Database::memory().unwrap();
    for agent in Agent::ALL {
        let conn = db.conn.lock().unwrap();
        conn.execute("DELETE FROM proxy_request_logs", []).unwrap();
        insert(
            &conn,
            "unassigned",
            agent.gateway_id(),
            200,
            [17609, 63, 10240, 0],
            "0.37183",
            "proxy",
        );
        conn.execute("UPDATE proxy_request_logs SET session_id=NULL", [])
            .unwrap();
        let before = lookup(&conn, agent, "fixture", Some("fixture-session"), &[], true).unwrap();
        assert!(before.metrics.is_empty());
        let key = DedupKey {
            app_type: agent.gateway_id(),
            model: "unpriced-fixture-model",
            input_tokens: 17609,
            output_tokens: 63,
            cache_read_tokens: 10240,
            cache_creation_tokens: 0,
            created_at: 1,
        };
        assert!(
            reconcile_proxy_session(&conn, &key, "fixture-session").unwrap(),
            "{agent:?}"
        );
        assert!(!reconcile_proxy_session(&conn, &key, "fixture-session").unwrap());
        let usage = lookup(&conn, agent, "fixture", Some("fixture-session"), &[], true).unwrap();
        assert_eq!(usage.metrics.input_tokens, Some(17609));
        assert_eq!(usage.metrics.output_tokens, Some(63));
        assert_eq!(usage.metrics.cache_read_tokens, Some(10240));
        assert_eq!(usage.cost.as_deref(), Some("0.37183"));
        assert!(lookup(&conn, agent, "other", Some("other"), &[], true)
            .unwrap()
            .metrics
            .is_empty());
        drop(conn);
        let global = db
            .get_usage_summary(None, None, Some(agent.gateway_id()), None, None)
            .unwrap();
        assert_eq!(global.total_requests, 1);
        assert_eq!(global.total_input_tokens, 17609);
        assert_eq!(global.total_output_tokens, 63);
        assert_eq!(
            global.total_cost.parse::<Decimal>().unwrap(),
            Decimal::new(37183, 5)
        );
    }
}

#[test]
fn proxy_session_reconciliation_rejects_ambiguous_failed_conflicting_or_malformed_evidence() {
    use varyai_backend::services::usage_stats::{reconcile_proxy_session, DedupKey};
    for change in [
        "ambiguous",
        "failed",
        "foreign-app",
        "tokens",
        "model",
        "time",
        "assigned",
        "blank",
        "malformed",
    ] {
        let db = Database::memory().unwrap();
        let conn = db.conn.lock().unwrap();
        insert(
            &conn,
            "unassigned",
            "claude",
            200,
            [10, 3, 20, 5],
            "0.125",
            "proxy",
        );
        conn.execute("UPDATE proxy_request_logs SET session_id=NULL", [])
            .unwrap();
        match change {
            "ambiguous" => {
                insert(
                    &conn,
                    "second",
                    "claude",
                    200,
                    [10, 3, 20, 5],
                    "0.125",
                    "proxy",
                );
            }
            "failed" => {
                conn.execute("UPDATE proxy_request_logs SET status_code=500", [])
                    .unwrap();
            }
            "foreign-app" => {
                conn.execute("UPDATE proxy_request_logs SET app_type='codex'", [])
                    .unwrap();
            }
            "tokens" => {
                conn.execute("UPDATE proxy_request_logs SET output_tokens=4", [])
                    .unwrap();
            }
            "model" => {
                conn.execute("UPDATE proxy_request_logs SET model='other'", [])
                    .unwrap();
            }
            "time" => {
                conn.execute("UPDATE proxy_request_logs SET created_at=10000", [])
                    .unwrap();
            }
            "assigned" => {
                conn.execute("UPDATE proxy_request_logs SET session_id='other'", [])
                    .unwrap();
            }
            _ => {}
        }
        let key = DedupKey {
            app_type: "claude",
            model: "unpriced-fixture-model",
            input_tokens: 10,
            output_tokens: 3,
            cache_read_tokens: 20,
            cache_creation_tokens: 5,
            created_at: 1,
        };
        let session = match change {
            "blank" => "",
            "malformed" => "bad session",
            _ => "fixture-session",
        };
        assert!(
            !reconcile_proxy_session(&conn, &key, session).unwrap(),
            "{change}"
        );
        let cost: String = conn
            .query_row(
                "SELECT total_cost_usd FROM proxy_request_logs WHERE request_id='unassigned'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cost, "0.125");
    }
}

fn insert(
    conn: &Connection,
    request: &str,
    app: &str,
    status: i64,
    tokens: [u32; 4],
    cost: &str,
    source: &str,
) {
    conn.execute("INSERT INTO proxy_request_logs(request_id,provider_id,app_type,session_id,model,input_tokens,output_tokens,cache_read_tokens,cache_creation_tokens,total_cost_usd,latency_ms,status_code,created_at,input_token_semantics,data_source) VALUES(?1,'fixture',?2,'fixture-session','unpriced-fixture-model',?3,?4,?5,?6,?7,0,?8,1,2,?9)",params![request,app,tokens[0],tokens[1],tokens[2],tokens[3],cost,status,source]).unwrap();
}

#[test]
fn failed_claude_requests_keep_observed_usage_but_zero_usage_failures_stay_unknown() {
    let db = Database::memory().unwrap();
    let conn = db.conn.lock().unwrap();
    insert(
        &conn,
        "observed-failure",
        "claude",
        500,
        [10, 3, 20, 5],
        "0.125",
        "proxy",
    );
    insert(
        &conn,
        "cancelled-after-usage",
        "claude",
        499,
        [7, 2, 0, 0],
        "0.025",
        "proxy",
    );
    insert(&conn, "no-usage-error", "claude", 503, [0; 4], "0", "proxy");
    let usage = lookup(
        &conn,
        Agent::Claude,
        "fixture",
        Some("fixture-session"),
        &[],
        true,
    )
    .unwrap();
    assert_eq!(usage.metrics.input_tokens, Some(17));
    assert_eq!(usage.metrics.output_tokens, Some(5));
    assert_eq!(usage.metrics.cache_read_tokens, Some(20));
    assert_eq!(usage.metrics.cache_creation_tokens, Some(5));
    assert_eq!(usage.cost.as_deref(), Some("0.15"));
    let other = lookup(
        &conn,
        Agent::Codex,
        "fixture",
        Some("fixture-session"),
        &[],
        true,
    )
    .unwrap();
    assert!(other.metrics.input_tokens.is_none());
    assert!(other.cost.is_none());
    conn.execute(
        "DELETE FROM proxy_request_logs WHERE request_id != 'no-usage-error'",
        [],
    )
    .unwrap();
    let zero = lookup(
        &conn,
        Agent::Claude,
        "fixture",
        Some("fixture-session"),
        &[],
        true,
    )
    .unwrap();
    assert!(zero.metrics.input_tokens.is_none());
    assert!(zero.cost.is_none());
}

#[test]
fn failed_observed_proxy_usage_deduplicates_native_rows_without_changing_global_filter() {
    let db = Database::memory().unwrap();
    let conn = db.conn.lock().unwrap();
    insert(
        &conn,
        "failed-proxy",
        "claude",
        499,
        [10, 3, 20, 5],
        "0.125",
        "proxy",
    );
    insert(
        &conn,
        "session:native",
        "claude",
        200,
        [10, 3, 20, 5],
        "0.15",
        "session_log",
    );
    let usage = lookup(
        &conn,
        Agent::Claude,
        "fixture",
        Some("fixture-session"),
        &[],
        true,
    )
    .unwrap();
    assert_eq!(usage.metrics.input_tokens, Some(10));
    assert_eq!(usage.cost.as_deref(), Some("0.125"));
    let filter = varyai_backend::services::usage_stats::effective_usage_log_filter("l");
    let count: i64 = conn
        .query_row(
            &format!("SELECT COUNT(*) FROM proxy_request_logs l WHERE {filter}"),
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 2, "global request completion policy stays unchanged");
}

#[test]
fn observed_failure_projection_is_agent_and_session_scoped_for_every_agent() {
    let db = Database::memory().unwrap();
    let conn = db.conn.lock().unwrap();
    for agent in Agent::ALL {
        conn.execute("DELETE FROM proxy_request_logs", []).unwrap();
        insert(
            &conn,
            "unpriced-failure",
            agent.gateway_id(),
            500,
            [10, 3, 20, 5],
            "0",
            "proxy",
        );
        let usage = lookup(&conn, agent, "fixture", Some("fixture-session"), &[], true).unwrap();
        assert_eq!(usage.metrics.input_tokens, Some(10), "{agent:?}");
        assert!(usage.cost.is_none(), "{agent:?}");
        let other = lookup(&conn, agent, "other", Some("unrelated"), &[], true).unwrap();
        assert!(other.metrics.is_empty(), "{agent:?}");
        conn.execute("DELETE FROM proxy_request_logs", []).unwrap();
        insert(
            &conn,
            "recorded-bill",
            agent.gateway_id(),
            500,
            [0; 4],
            "0.25",
            "proxy",
        );
        let usage = lookup(&conn, agent, "fixture", Some("fixture-session"), &[], true).unwrap();
        assert!(usage.metrics.input_tokens.is_none(), "{agent:?}");
        assert!(usage.metrics.output_tokens.is_none(), "{agent:?}");
        assert_eq!(usage.metrics.usage_breakdown.len(), 1);
        assert_eq!(usage.metrics.usage_breakdown[0].kind, "unclassified");
        assert_eq!(
            usage.metrics.usage_breakdown[0].cost_usd.as_deref(),
            Some("0.25")
        );
        assert_eq!(usage.cost.as_deref(), Some("0.25"), "{agent:?}");
    }
}

#[test]
fn claude_existing_native_fallback_reaches_metrics_and_preserves_recorded_bill() {
    use super::super::{build_card, store, FileEntry, MAX_BYTES};
    use serde_json::json;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let home = store(root).unwrap();
    let id = "fixture-session";
    let rows = [
        json!({"type":"user","sessionId":id,"uuid":"question","parentUuid":null,"message":{"role":"user","content":"Fixture"}}),
        json!({"type":"assistant","sessionId":id,"uuid":"answer","parentUuid":"question","message":{"role":"assistant","content":"Reply","id":"response","model":"unpriced-fixture-model","usage":{"input_tokens":10,"output_tokens":3,"cache_read_input_tokens":20,"cache_creation_input_tokens":5}}}),
    ];
    let path = std::path::Path::new("fixture.jsonl");
    std::fs::write(
        root.join(path),
        rows.iter().map(|r| format!("{r}\n")).collect::<String>(),
    )
    .unwrap();
    let file = FileEntry {
        codex_pages: Vec::new(),
        id: id.into(),
        path: path.into(),
        key: "fixture".into(),
        modified: 0,
        model: None,
        archived: false,
        summary: None,
    };
    let mut budget = MAX_BYTES;
    let row = build_card(Agent::Claude, root, &home, &file, &mut budget, false)
        .unwrap()
        .unwrap();
    assert_eq!(row.native_usage["unpriced-fixture-model"].input_tokens, 10);
    let db = Database::memory().unwrap();
    let trace = Store::default();
    let mut cards = [row];
    native(&db, &trace, Agent::Claude, &mut cards, None);
    assert_eq!(cards[0].metrics.input_tokens, Some(10));
    assert_eq!(cards[0].metrics.output_tokens, Some(3));
    assert_eq!(cards[0].metrics.cache_read_tokens, Some(20));
    assert_eq!(cards[0].metrics.cache_creation_tokens, Some(5));
    assert!(cards[0].cost_usd.is_none());
    insert(
        &db.conn.lock().unwrap(),
        "bill",
        "claude",
        200,
        [12, 4, 21, 6],
        "0.5",
        "proxy",
    );
    native(&db, &trace, Agent::Claude, &mut cards, None);
    assert_eq!(cards[0].metrics.input_tokens, Some(12));
    assert_eq!(cards[0].cost_usd.as_deref(), Some("0.5"));
}
