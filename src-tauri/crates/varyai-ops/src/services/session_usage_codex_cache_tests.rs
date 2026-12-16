use super::*;
use serde_json::json;

#[test]
fn native_cache_write_survives_history_import_and_repeated_sync() {
    let db = Database::memory().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let id = "00000000-0000-4000-8000-000000000054";
    let path = temp.path().join(format!("rollout-2026-{id}.jsonl"));
    let meta = json!({"type":"session_meta","payload":{"id":id}});
    let context = json!({"type":"turn_context","payload":{"model":"fixture-cache-write"}});
    let usage = json!({"input_tokens":100,"cached_input_tokens":20,"cache_write_input_tokens":30,"output_tokens":10});
    let event = json!({"type":"event_msg","timestamp":"2026-12-14T00:00:00Z","payload":{"type":"token_count","info":{"total_token_usage":usage,"last_token_usage":usage}}});
    let body = format!("{meta}\n{context}\n{event}\n");
    fs::write(&path, &body).unwrap();
    let original = fs::read(&path).unwrap();
    let events = history_usage_events(&path, id, &original).unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].1.cache_creation_tokens, 30);
    assert_eq!(events[0].1.input_tokens, 50);
    let total = history_usage(&path, id, &original).unwrap();
    assert_eq!(total["fixture-cache-write"].cache_creation_tokens, 30);
    let conn = db.conn.lock().unwrap();
    let parsed = parse_codex_file(&path, Some(id.into())).unwrap();
    let mut pricing = HashMap::from([(
        "fixture-cache-write".into(),
        Some(ModelPricing {
            input_cost_per_million: Decimal::from(1),
            output_cost_per_million: Decimal::from(2),
            cache_read_cost_per_million: Decimal::from(3),
            cache_creation_cost_per_million: Decimal::from(4),
            context_tiers: Vec::new(),
        }),
    )]);
    let mut duplicates = 0;
    let delta = &parsed.token_events[0].delta;
    assert!(insert_codex_session_entry_on_conn(
        &conn,
        "fixture-cache-write",
        delta,
        "fixture-cache-write",
        Some(id),
        Some("2026-12-14T00:00:00Z"),
        &mut duplicates,
        &mut pricing
    )
    .unwrap());
    assert!(!insert_codex_session_entry_on_conn(
        &conn,
        "fixture-cache-write",
        delta,
        "fixture-cache-write",
        Some(id),
        Some("2026-12-14T00:00:00Z"),
        &mut duplicates,
        &mut pricing
    )
    .unwrap());
    let stored: (u32,u32,u32,String) = conn.query_row("SELECT input_tokens,cache_read_tokens,cache_creation_tokens,total_cost_usd FROM proxy_request_logs WHERE request_id='fixture-cache-write'",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).unwrap();
    assert_eq!(stored, (100, 20, 30, "0.00025".into()));
    assert_eq!(fs::read(&path).unwrap(), original);
}

fn fixture_event(total: serde_json::Value, last: Option<serde_json::Value>) -> serde_json::Value {
    json!({"type":"event_msg","timestamp":"2026-12-14T00:00:00Z","payload":{"type":"token_count","info":{"total_token_usage":total,"last_token_usage":last}}})
}

#[test]
fn cumulative_cache_write_deltas_and_signature_changes_are_preserved() {
    let id = "00000000-0000-4000-8000-000000000054";
    let first = json!({"input_tokens":100,"cached_input_tokens":20,"cache_write_input_tokens":30,"output_tokens":10});
    let second = json!({"input_tokens":200,"cached_input_tokens":40,"cache_write_input_tokens":70,"output_tokens":20});
    let events = [
        json!({"type":"session_meta","payload":{"id":id}}),
        json!({"type":"turn_context","payload":{"model":"fixture"}}),
        fixture_event(first.clone(), None),
        fixture_event(second.clone(), None),
        fixture_event(second, None),
    ];
    let body = events
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    let path = Path::new("rollout-fixture.jsonl");
    let parsed = parse_codex_reader(body.as_bytes(), path, Some(id.into())).unwrap();
    assert_eq!(
        parsed
            .token_events
            .iter()
            .map(|e| e.delta.cache_write)
            .collect::<Vec<_>>(),
        [30, 40, 0]
    );
    let totals = history_usage(path, id, body.as_bytes()).unwrap();
    assert_eq!(
        (
            totals["fixture"].input_tokens,
            totals["fixture"].cache_read_tokens,
            totals["fixture"].cache_creation_tokens
        ),
        (90, 40, 70)
    );
    let mut changed = first.clone();
    changed["cache_write_input_tokens"] = json!(31);
    assert_ne!(
        parse_signature_counters(Some(&first)),
        parse_signature_counters(Some(&changed))
    );
    let previous = parse_cumulative_tokens(&changed).unwrap();
    let current = parse_cumulative_tokens(&first).unwrap();
    assert_eq!(compute_delta(&Some(previous), &current).cache_write, 0);
}

#[test]
fn legacy_missing_invalid_and_excessive_cache_write_are_bounded() {
    let id = "00000000-0000-4000-8000-000000000054";
    for (field, expected) in [
        (serde_json::Value::Null, 0),
        (json!("invalid"), 0),
        (json!(-1), 0),
        (json!(80), 30),
    ] {
        let usage = json!({"input_tokens":50,"cached_input_tokens":20,"cache_write_input_tokens":field,"output_tokens":10});
        let body = format!(
            "{}\n{}\n{}\n",
            json!({"type":"session_meta","payload":{"id":id}}),
            json!({"type":"turn_context","payload":{"model":"fixture"}}),
            fixture_event(usage, None)
        );
        let totals = history_usage(Path::new("fixture.jsonl"), id, body.as_bytes()).unwrap();
        assert_eq!(totals["fixture"].cache_creation_tokens, expected);
        assert_eq!(totals["fixture"].input_tokens, 30 - expected);
    }
    let old = parse_cumulative_tokens(&json!({"input_tokens":50,"output_tokens":10})).unwrap();
    assert_eq!(old.cache_write, 0);
}

#[test]
fn cache_write_survives_the_real_sync_cursor() {
    let db = Database::memory().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let id = "00000000-0000-4000-8000-000000000054";
    let path = temp.path().join(format!("rollout-2026-{id}.jsonl"));
    let meta = json!({"type":"session_meta","payload":{"id":id}});
    let context = json!({"type":"turn_context","payload":{"model":"fixture-cache-write"}});
    let event = fixture_event(
        json!({"input_tokens":100,"cached_input_tokens":20,"cache_write_input_tokens":30,"output_tokens":10}),
        None,
    );
    fs::write(&path, format!("{meta}\n{context}\n{event}\n")).unwrap();
    check_history_copy(&db, &path).unwrap();
    check_history_copy(&db, &path).unwrap();
    let conn = db.conn.lock().unwrap();
    let actual:(u32,u32,u32) = conn.query_row("SELECT COUNT(*), SUM(input_tokens),SUM(cache_creation_tokens) FROM proxy_request_logs WHERE data_source='codex_session'",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
    assert_eq!(actual, (1, 100, 30));
}
