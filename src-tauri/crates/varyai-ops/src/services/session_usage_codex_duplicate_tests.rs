use super::*;
use serde_json::{json, Value};

const THREAD_ID: &str = "00000000-0000-4000-8000-000000000015";

fn counters(input: u64, output: u64) -> Value {
    json!({
        "input_tokens": input,
        "cached_input_tokens": input / 5,
        "cache_write_input_tokens": input / 10,
        "output_tokens": output,
        "total_tokens": input + output
    })
}

fn snapshot(total: Value, last: Value, source: &str) -> Value {
    json!({
        "timestamp": "2026-12-15T00:00:00Z",
        "type": "event_msg",
        "payload": {
            "type": "token_count",
            "info": { "total_token_usage": total, "last_token_usage": last },
            "rate_limits": { "limit_id": source }
        }
    })
}

fn journal(events: &[Value], source: Value) -> String {
    [
        json!({"type":"session_meta","payload":{"id":THREAD_ID,"source":source}}),
        json!({"type":"turn_context","payload":{"model":"fixture-codex-dedup"}}),
    ]
    .iter()
    .chain(events)
    .map(|event| format!("{event}\n"))
    .collect()
}

#[test]
fn optional_last_usage_does_not_repeat_the_same_request() {
    for source in [json!("cli"), json!("vscode")] {
        for second_source in ["codex", "codex_secondary"] {
            for absent in [Value::Null, json!({})] {
                for enriched_first in [false, true] {
                    let total = counters(100, 10);
                    let sparse = snapshot(total.clone(), absent.clone(), "codex");
                    let enriched = snapshot(total.clone(), total.clone(), second_source);
                    let events = if enriched_first {
                        vec![enriched, sparse]
                    } else {
                        vec![sparse, enriched]
                    };
                    let bytes = journal(&events, source.clone());
                    let path = Path::new("rollout-fixture.jsonl");
                    let parsed =
                        parse_codex_reader(bytes.as_bytes(), path, Some(THREAD_ID.into())).unwrap();
                    assert_eq!(
                        parsed
                            .token_events
                            .iter()
                            .map(|event| event.delta.input)
                            .sum::<u32>(),
                        100,
                        "optional last usage must not change billing"
                    );
                    let usage = history_usage(path, THREAD_ID, bytes.as_bytes()).unwrap();
                    let usage = &usage["fixture-codex-dedup"];
                    assert_eq!(
                        (
                            usage.input_tokens,
                            usage.output_tokens,
                            usage.cache_read_tokens,
                            usage.cache_creation_tokens
                        ),
                        (70, 10, 20, 10)
                    );
                    assert_eq!(
                        history_usage_events(path, THREAD_ID, bytes.as_bytes())
                            .unwrap()
                            .len(),
                        1
                    );
                }
            }
        }
    }
}

#[test]
fn repeated_snapshot_is_not_reimported_after_cursor_advance() {
    let db = Database::memory().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join(format!("rollout-2026-{THREAD_ID}.jsonl"));
    let total = counters(100, 10);
    let mut events = vec![snapshot(total.clone(), Value::Null, "codex")];
    fs::write(&path, journal(&events, json!("cli"))).unwrap();
    check_history_copy(&db, &path).unwrap();
    events.push(snapshot(total.clone(), total, "codex_secondary"));
    events.push(snapshot(counters(200, 20), counters(100, 10), "codex"));
    let original = journal(&events, json!("cli"));
    fs::write(&path, &original).unwrap();
    check_history_copy(&db, &path).unwrap();
    check_history_copy(&db, &path).unwrap();
    let conn = db.conn.lock().unwrap();
    let stored: (u32, u32, u32, u32, u32) = conn.query_row(
        "SELECT COUNT(*), SUM(input_tokens), SUM(output_tokens), SUM(cache_read_tokens), SUM(cache_creation_tokens) FROM proxy_request_logs WHERE data_source='codex_session'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
    ).unwrap();
    assert_eq!(stored, (2, 200, 20, 40, 20));
    let request_ids = conn
        .prepare("SELECT request_id FROM proxy_request_logs ORDER BY request_id")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(
        request_ids,
        [
            format!("{CODEX_THREAD_REQUEST_ID_PREFIX}:{THREAD_ID}:1"),
            format!("{CODEX_THREAD_REQUEST_ID_PREFIX}:{THREAD_ID}:3"),
        ]
    );
    assert_eq!(fs::read(&path).unwrap(), original.as_bytes());
}

#[test]
fn last_only_events_and_counter_resets_remain_distinct_requests() {
    let events = [
        snapshot(counters(100, 10), counters(100, 10), "codex"),
        snapshot(counters(200, 20), counters(100, 10), "codex"),
        snapshot(counters(100, 10), Value::Null, "codex"),
        snapshot(counters(100, 10), counters(100, 10), "codex"),
        snapshot(Value::Null, counters(100, 10), "codex"),
        snapshot(Value::Null, counters(100, 10), "codex"),
        snapshot(json!({}), json!({}), "codex"),
    ];
    let bytes = journal(&events, json!("cli"));
    let parsed = parse_codex_reader(
        bytes.as_bytes(),
        Path::new("fixture.jsonl"),
        Some(THREAD_ID.into()),
    )
    .unwrap();
    assert_eq!(
        parsed
            .token_events
            .iter()
            .map(|event| event.delta.input)
            .collect::<Vec<_>>(),
        [100, 100, 0, 100, 100, 100]
    );
}

#[test]
fn populated_conflicting_last_usage_is_not_treated_as_optional_enrichment() {
    let events = [
        snapshot(counters(100, 10), counters(100, 10), "codex"),
        snapshot(counters(100, 10), counters(50, 5), "codex"),
        snapshot(counters(100, 10), counters(25, 2), "codex_secondary"),
    ];
    let bytes = journal(&events, json!("cli"));
    let parsed = parse_codex_reader(
        bytes.as_bytes(),
        Path::new("fixture.jsonl"),
        Some(THREAD_ID.into()),
    )
    .unwrap();
    assert_eq!(
        parsed
            .token_events
            .iter()
            .map(|event| event.delta.input)
            .collect::<Vec<_>>(),
        [100, 50, 25]
    );
}
