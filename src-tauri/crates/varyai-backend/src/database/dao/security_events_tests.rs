use super::*;
use crate::database::Database;
use rusqlite::params;
use serde_json::{json, Value};

fn filter(value: Value) -> SecurityEventFilter {
    serde_json::from_value(value).unwrap()
}
fn default_filter() -> SecurityEventFilter {
    filter(json!({"view":"security_events"}))
}
fn tool_filter() -> SecurityEventFilter {
    filter(json!({"view":"tool_calls"}))
}

fn dlp(db: &Database, id: i64, ts: i64, action: &str, level: &str) {
    db.extension_connection().lock().unwrap().execute(
        "INSERT INTO security_audit_logs (id,timestamp,app_type,provider_id,rule_id,rule_name,rule_category,risk_level,action_taken,matched_snippet_masked,trigger_count,last_seen_at,session_id) VALUES (?1,?2,'claude','provider','deleted-rule','literal %_\\ needle','pii',?3,?4,'masked only',42,?2+100000,'session%_')",
        params![id, ts, level, action]).unwrap();
}
fn tool(db: &Database, id: i64, ts: i64, verdict: Option<&str>, severity: Option<&str>) {
    db.extension_connection().lock().unwrap().execute(
        "INSERT INTO tool_risk_events (id,timestamp,source,stage,client_category,operation_category,command_summary,detection_scope,integrity_status,verdict,risk_category,severity,policy_version,rule_ids,suppressed_count) VALUES (?1,?2,'claude','response','claude','shell','git status','tool','complete',?3,'pii',?4,999,'[\"deleted-rule\"]',88)",
        params![id, ts, verdict, severity]).unwrap();
}
fn fixture() -> Database {
    let db = Database::memory().unwrap();
    for (id, action, level) in [
        (1, "audit", "HIGH"),
        (2, "redact", "CRITICAL"),
        (3, "block", "MEDIUM"),
        (4, "allow", "LOW"),
        (5, "future-action", "ULTRA"),
    ] {
        dlp(&db, id, 1000, action, level);
    }
    for (id, verdict, severity) in [
        (1, Some("risky"), Some("high")),
        (2, Some("unchecked"), Some("high")),
        (3, Some("uncertain"), Some("medium")),
        (4, Some("low_risk"), Some("none")),
        (5, None, None),
        (6, Some("future"), Some("invalid")),
        (7, Some("risky"), None),
    ] {
        tool(&db, id, 1000, verdict, severity);
    }
    db
}
fn keys(page: &SecurityEventPage) -> Vec<String> {
    page.items.iter().map(|item| item.key.clone()).collect()
}

#[test]
fn claude_code_filter_includes_compatibility_records_for_list_summary_and_clear() {
    for enabled in ["true", "false"] {
        let db = Database::memory().unwrap();
        db.extension_connection()
            .lock()
            .unwrap()
            .execute(
                "INSERT OR REPLACE INTO security_settings VALUES ('enabled', ?1)",
                [enabled],
            )
            .unwrap();
        for (id, app) in [
            (1, "claude"),
            (2, "claude_code"),
            (3, "claude-desktop"),
            (4, "codex"),
        ] {
            dlp(&db, id, 1000, "redact", "HIGH");
            tool(&db, id, 1000, Some("risky"), Some("high"));
            let conn = db.extension_connection().lock().unwrap();
            conn.execute(
                "UPDATE security_audit_logs SET app_type=?1 WHERE id=?2",
                params![app, id],
            )
            .unwrap();
            conn.execute(
                "UPDATE tool_risk_events SET client_category=?1 WHERE id=?2",
                params![app, id],
            )
            .unwrap();
        }
        for view in ["security_events", "tool_calls"] {
            let f = filter(json!({"view":view,"appType":"claude"}));
            let page = db.get_security_events(&f, 1, 100).unwrap();
            assert_eq!(page.total, if view == "tool_calls" { 2 } else { 4 });
            assert!(page
                .items
                .iter()
                .all(|event| matches!(event.app_type.as_deref(), Some("claude" | "claude_code"))));
        }
        let f = filter(json!({"view":"security_events","appType":"claude"}));
        assert_eq!(db.get_security_events_summary(&f).unwrap().total, 4);
        let legacy = filter(json!({"view":"security_events","appType":"claude_code"}));
        assert_eq!(db.get_security_events(&legacy, 1, 100).unwrap().total, 2);
        assert_eq!(db.clear_security_events(&f).unwrap().deleted_total, 4);
        assert_eq!(
            db.get_security_events(&default_filter(), 1, 100)
                .unwrap()
                .total,
            4
        );
    }
}

#[test]
fn mixed_paging_is_stable_and_ids_are_namespaced() {
    let db = fixture();
    let first = db.get_security_events(&default_filter(), 1, 4).unwrap();
    let second = db.get_security_events(&default_filter(), 2, 4).unwrap();
    assert_eq!(first.total, 7);
    assert_eq!(second.total, 7);
    assert_eq!(keys(&first), ["dlp:5", "dlp:4", "dlp:3", "dlp:2"]);
    assert_eq!(keys(&second), ["dlp:1", "tool_risk:7", "tool_risk:1"]);
    assert_eq!(
        db.get_security_events(&default_filter(), 3, 4)
            .unwrap()
            .items
            .len(),
        0
    );
    let value = serde_json::to_value(&second).unwrap();
    assert_eq!(value["pageSize"], 4);
    assert_eq!(value["items"][0]["eventType"], "dlp");
    assert_eq!(value["items"][0]["record"]["triggerCount"], 42);
    assert_eq!(value["items"][1]["triggerCount"], 1);
    assert_eq!(value["items"][1]["lastSeenAt"], 1000);
    assert!(value["items"][1]["sessionId"].is_null());
    assert_eq!(value["items"][1]["record"]["suppressedCount"], 88);
}

#[test]
fn summary_counts_rows_and_preserves_unknown_dlp_values() {
    let db = fixture();
    let summary = db.get_security_events_summary(&default_filter()).unwrap();
    assert_eq!(
        serde_json::to_value(summary).unwrap(),
        json!({"total":7,"dlpCount":5,"toolRiskCount":2,"redacted":1,"warnings":3,"protectiveBlocked":1,"other":2})
    );
    let page = db.get_security_events(&default_filter(), 1, 100).unwrap();
    let row = serde_json::to_value(&page.items[0]).unwrap();
    assert_eq!(row["result"], "unknown");
    assert!(row["riskLevel"].is_null());
    assert_eq!(row["record"]["actionTaken"], "future-action");
    assert_eq!(row["record"]["riskLevel"], "ULTRA");
    assert_eq!(
        db.get_security_events_summary(&tool_filter()),
        Err(SecurityEventError::InvalidParameters)
    );
}

#[test]
fn all_tool_calls_keeps_four_states_null_unknown_and_history() {
    let db = fixture();
    let page = db.get_security_events(&tool_filter(), 1, 100).unwrap();
    assert_eq!(page.total, 7);
    let rows: Value = serde_json::to_value(page).unwrap();
    assert_eq!(rows["items"][1]["result"], "unknown");
    assert_eq!(rows["items"][2]["result"], "unknown");
    for row in rows["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["record"]["verdict"] != "risky")
    {
        assert!(row["riskLevel"].is_null());
    }
    assert_eq!(
        db.get_security_events(
            &filter(json!({"view":"tool_calls","toolVerdict":"uncertain"})),
            1,
            10
        )
        .unwrap()
        .total,
        1
    );
    // No current settings, policy version or rule membership joins.
    assert!(!db.get_tool_risk_settings().unwrap().enabled);
}

#[test]
fn filters_follow_projection_and_source_specific_semantics() {
    let db = fixture();
    for (extra, expected) in [
        (json!({"riskLevel":"HIGH"}), 3),
        (json!({"riskLevel":"CRITICAL"}), 1),
        (json!({"riskLevel":"LOW"}), 1),
        (json!({"riskLevel":"MEDIUM"}), 1),
        (json!({"result":"warning"}), 3),
        (json!({"result":"unknown"}), 1),
        (json!({"eventType":"tool_risk"}), 2),
        (json!({"appType":"claude"}), 7),
        (json!({"appType":"claude-desktop"}), 0),
        (json!({"category":"dlp:pii"}), 5),
        (json!({"category":"tool_risk:pii"}), 2),
        (json!({"category":"tool_risk:pii","eventType":"dlp"}), 0),
        (json!({"sessionId":"  session%_  "}), 5),
        (json!({"sessionId":"session"}), 0),
        (json!({"keyword":"  %_\\  "}), 5),
        (json!({"keyword":"git status"}), 0),
        (json!({"keyword":"%not-a-wildcard"}), 0),
        (json!({"sessionId":"   ","keyword":"  "}), 7),
    ] {
        let mut f = json!({"view":"security_events"});
        f.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let f = filter(f);
        assert_eq!(
            db.get_security_events(&f, 1, 100).unwrap().total,
            expected,
            "{f:?}"
        );
        assert_eq!(
            db.get_security_events_summary(&f).unwrap().total,
            expected,
            "{f:?}"
        );
    }
    assert_eq!(
        db.get_security_events(&filter(json!({"view":"tool_calls","keyword":"git"})), 1, 10)
            .unwrap()
            .total,
        0
    );
}

#[test]
fn timestamp_boundaries_ignore_dlp_last_seen() {
    let db = Database::memory().unwrap();
    for (id, ts) in [(1, 999), (2, 1000), (3, 1999), (4, 2000)] {
        dlp(&db, id, ts, "audit", "HIGH");
        tool(&db, id, ts, Some("risky"), Some("medium"));
    }
    let f = filter(json!({"view":"security_events","startTimestamp":1000,"endTimestamp":1999}));
    assert_eq!(db.get_security_events(&f, 1, 100).unwrap().total, 4);
    assert_eq!(db.get_security_events_summary(&f).unwrap().total, 4);
}

#[test]
fn validates_pagination_times_strings_and_combinations() {
    let db = fixture();
    for (page, size) in [(0, 10), (1, 0), (1, 101), (u64::MAX, 100), (u64::MAX, 1)] {
        assert_eq!(
            db.get_security_events(&default_filter(), page, size)
                .unwrap_err(),
            SecurityEventError::InvalidParameters
        );
    }
    for value in [
        json!({"view":"security_events","startTimestamp":-1}),
        json!({"view":"security_events","endTimestamp":9007199254740992_i64}),
        json!({"view":"security_events","startTimestamp":2,"endTimestamp":1}),
        json!({"view":"security_events","toolVerdict":"risky"}),
        json!({"view":"tool_calls","eventType":"dlp"}),
        json!({"view":"security_events","keyword":"界".repeat(513)}),
        json!({"view":"security_events","sessionId":"界".repeat(513)}),
        json!({"view":"security_events","category":"missing-prefix"}),
    ] {
        let f = filter(value);
        assert_eq!(
            db.get_security_events(&f, 1, 10).unwrap_err(),
            SecurityEventError::InvalidParameters
        );
        assert_eq!(
            db.clear_security_events(&f).unwrap_err(),
            SecurityEventError::InvalidParameters
        );
    }
    for value in [
        json!({"view":"bad"}),
        json!({"view":"security_events","riskLevel":"ULTRA"}),
        json!({"view":"security_events","result":"future"}),
        json!({"view":"tool_calls","toolVerdict":"future"}),
    ] {
        assert!(serde_json::from_value::<SecurityEventFilter>(value).is_err());
    }
    let unicode = filter(json!({"view":"security_events","keyword":"界".repeat(512)}));
    assert!(db.get_security_events(&unicode, 1, 1).is_ok());
}

#[test]
#[serial_test::serial]
fn tool_hydration_reuses_existing_privacy_projection() {
    let db = fixture();
    crate::proxy::security::reload_security_runtime(&db).unwrap();
    db.extension_connection().lock().unwrap().execute("UPDATE tool_risk_events SET command_summary=?1 WHERE id=1",["git status /workspace/project --token=super-private-token --email=alice@example.com"]).unwrap();
    let old = db.get_tool_risk_events_filtered(100, 0, None).unwrap();
    let page = db.get_security_events(&tool_filter(), 1, 100).unwrap();
    let row = page.items.iter().find(|r| r.key == "tool_risk:1").unwrap();
    let record = serde_json::to_value(row).unwrap()["record"].clone();
    assert_eq!(
        record,
        serde_json::to_value(old.iter().find(|r| r.id == 1).unwrap()).unwrap()
    );
    let text = record["commandSummary"].as_str().unwrap();
    assert!(text.contains("git status /workspace/project"));
    assert!(!text.contains("super-private-token"));
    assert!(!text.contains("alice@example.com"));
}

#[test]
fn clear_is_filtered_atomic_and_preserves_configuration() {
    let db = fixture();
    let before = db.get_tool_risk_settings().unwrap();
    let receipt = db.clear_security_events(&default_filter()).unwrap();
    assert_eq!(
        serde_json::to_value(receipt).unwrap(),
        json!({"deletedTotal":7,"deletedDlp":5,"deletedToolRisk":2})
    );
    assert_eq!(
        db.get_security_events(&tool_filter(), 1, 100)
            .unwrap()
            .total,
        5
    );
    assert_eq!(db.get_tool_risk_settings().unwrap(), before);
    let f = filter(json!({"view":"tool_calls","toolVerdict":"uncertain"}));
    assert_eq!(db.clear_security_events(&f).unwrap().deleted_tool_risk, 1);
    assert_eq!(
        db.clear_security_events(&tool_filter())
            .unwrap()
            .deleted_tool_risk,
        4
    );

    let db = fixture();
    db.extension_connection().lock().unwrap().execute_batch("CREATE TRIGGER deny_tool_delete BEFORE DELETE ON tool_risk_events BEGIN SELECT RAISE(ABORT, 'fixture-secret-do-not-echo'); END;").unwrap();
    let error = db.clear_security_events(&default_filter()).unwrap_err();
    assert_eq!(error, SecurityEventError::Database);
    assert!(!error.to_string().contains("fixture-secret"));
    assert_eq!(
        db.get_security_events(&default_filter(), 1, 100)
            .unwrap()
            .total,
        7
    );
}

#[test]
fn sql_failures_propagate_and_split_storage_never_locks_public_database() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::init_at(&dir.path().join("cc-switch.db")).unwrap();
    dlp(&db, 1, 1, "audit", "HIGH");
    tool(&db, 1, 1, Some("risky"), None);
    let public = db.conn.lock().unwrap();
    assert!(!Database::table_exists(&public, "security_audit_logs").unwrap());
    assert_eq!(
        db.get_security_events(&default_filter(), 1, 10)
            .unwrap()
            .total,
        2
    );
    assert_eq!(
        db.get_security_events_summary(&default_filter())
            .unwrap()
            .total,
        2
    );
    assert_eq!(
        db.clear_security_events(&default_filter())
            .unwrap()
            .deleted_total,
        2
    );
    drop(public);
    db.extension_connection()
        .lock()
        .unwrap()
        .execute_batch("DROP TABLE security_audit_logs")
        .unwrap();
    assert_eq!(
        db.get_security_events(&default_filter(), 1, 10)
            .unwrap_err(),
        SecurityEventError::Database
    );
    assert_eq!(
        db.get_security_events_summary(&default_filter())
            .unwrap_err(),
        SecurityEventError::Database
    );
}

#[test]
fn clear_respects_every_filter_and_keeps_rules_lists_policy_and_settings() {
    let db = fixture();
    {
        let conn = db.extension_connection().lock().unwrap();
        conn.execute_batch("INSERT INTO tool_risk_settings VALUES ('enabled','false'),('policy_version','37');
            INSERT INTO security_settings VALUES ('enabled','false');
            INSERT INTO security_custom_rules VALUES ('keep','Kept','keyword','safe','HIGH','audit',0,NULL,1);
            INSERT INTO tool_risk_custom_rules VALUES ('keep',1,'Kept','{}',0,1);
            INSERT INTO tool_risk_builtin_overrides VALUES ('keep',0,1);").unwrap();
    }
    let tables = [
        "security_custom_rules",
        "security_settings",
        "tool_risk_settings",
        "tool_risk_custom_rules",
        "tool_risk_builtin_overrides",
        "tool_risk_command_lists",
        "tool_risk_policy_changes",
    ];
    let snapshot = || {
        let conn = db.extension_connection().lock().unwrap();
        tables
            .iter()
            .map(|table| {
                let mut statement = conn
                    .prepare(&format!("SELECT * FROM {table} ORDER BY 1"))
                    .unwrap();
                let width = statement.column_count();
                statement
                    .query_map([], |row| {
                        (0..width)
                            .map(|i| row.get::<_, rusqlite::types::Value>(i))
                            .collect::<rusqlite::Result<Vec<_>>>()
                    })
                    .unwrap()
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .unwrap()
            })
            .collect::<Vec<_>>()
    };
    let before = snapshot();
    let f = filter(
        json!({"view":"security_events","eventType":"dlp","startTimestamp":1000,"endTimestamp":1000,"appType":"claude","riskLevel":"HIGH","result":"warning","category":"dlp:pii","sessionId":"session%_","keyword":"%_\\"}),
    );
    assert_eq!(db.clear_security_events(&f).unwrap().deleted_total, 1);
    assert_eq!(
        db.get_security_events_summary(&default_filter())
            .unwrap()
            .total,
        6
    );
    assert_eq!(before, snapshot());
    assert_eq!(db.get_tool_risk_settings().unwrap().policy_version, 37);
    let f = filter(json!({"view":"security_events","startTimestamp":1001}));
    assert_eq!(db.clear_security_events(&f).unwrap().deleted_total, 0);
    assert_eq!(db.clear_security_events(&filter(json!({"view":"tool_calls","category":"tool_risk:pii","toolVerdict":"risky","riskLevel":"HIGH"}))).unwrap().deleted_tool_risk,1);
    assert_eq!(before, snapshot());
}

#[test]
fn missing_or_unrecognized_tool_metadata_is_never_inferred() {
    let db = fixture();
    db.extension_connection().lock().unwrap().execute_batch("UPDATE tool_risk_events SET client_category=NULL,risk_category=NULL,severity='none' WHERE id=7;
        UPDATE tool_risk_events SET severity='invalid' WHERE id=1").unwrap();
    let page = db.get_security_events(&default_filter(), 1, 100).unwrap();
    let row =
        serde_json::to_value(page.items.iter().find(|r| r.key == "tool_risk:7").unwrap()).unwrap();
    assert!(row["appType"].is_null());
    assert!(row["sessionId"].is_null());
    assert!(row["riskLevel"].is_null());
    assert_eq!(row["result"], "warning");
    assert_eq!(
        db.get_security_events(
            &filter(json!({"view":"security_events","eventType":"tool_risk","riskLevel":"LOW"})),
            1,
            100
        )
        .unwrap()
        .total,
        0
    );
    assert_eq!(
        db.get_security_events(
            &filter(json!({"view":"security_events","eventType":"tool_risk","riskLevel":"HIGH"})),
            1,
            100
        )
        .unwrap()
        .total,
        0
    );
    assert_eq!(
        db.get_security_events(
            &filter(json!({"view":"security_events","eventType":"tool_risk","appType":"claude"})),
            1,
            100
        )
        .unwrap()
        .total,
        1
    );
}

// Test-only instrumentation measures from successful mutex acquisition until
// just before release; excludes waiting and never runs in production builds.
thread_local! { static LAST_LOCK_DURATION: std::cell::Cell<std::time::Duration> = const { std::cell::Cell::new(std::time::Duration::ZERO) }; }
pub(super) struct LockTimer(std::time::Instant);
impl LockTimer {
    pub(super) fn start() -> Self {
        Self(std::time::Instant::now())
    }
}
impl Drop for LockTimer {
    fn drop(&mut self) {
        LAST_LOCK_DURATION.with(|cell| cell.set(self.0.elapsed()));
    }
}

#[test]
fn redact_restore_is_request_redaction_without_losing_raw_action() {
    let db = Database::memory().unwrap();
    dlp(&db, 1, 1000, "redact_restore", "HIGH");
    let query = filter(json!({"view":"security_events","result":"redacted"}));
    let page = db.get_security_events(&query, 1, 100).unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].result, SecurityEventResult::Redacted);
    let row = serde_json::to_value(&page.items[0]).unwrap();
    assert_eq!(row["record"]["actionTaken"], "redact_restore");
    let summary = db.get_security_events_summary(&default_filter()).unwrap();
    assert_eq!(summary.redacted, 1);
    assert_eq!(summary.other, 0);
}

#[test]
fn custom_rule_placeholder_resolves_to_rule_name_across_events_and_search() {
    let db = Database::memory().unwrap();
    db.save_custom_security_rule(&crate::database::CustomSecurityRule {
        id: "rule-uuid-bosagent".into(),
        name: "Synthetic Custom Rule".into(),
        rule_type: "keyword".into(),
        pattern: "synthetic-pattern".into(),
        risk_level: "HIGH".into(),
        action: "redact".into(),
        enabled: true,
        description: None,
        updated_at: 10,
    })
    .unwrap();
    {
        let conn = db.extension_connection().lock().unwrap();
        conn.execute_batch(
            "INSERT INTO security_audit_logs (id, timestamp, app_type, provider_id, rule_id, rule_name, rule_category, risk_level, action_taken, matched_snippet_masked)
             VALUES
               (1, 1000, 'bosagent', 'p', 'rule-uuid-bosagent', 'Custom security rule', 'custom', 'HIGH', 'redact', '[redacted]'),
               (2, 1001, 'codex', 'p', 'rule-uuid-bosagent', 'Synthetic Custom Rule', 'custom', 'HIGH', 'redact', '[redacted]'),
               (3, 1002, 'bosagent', 'p', 'removed-rule-id', 'Custom security rule', 'custom', 'HIGH', 'redact', '[redacted]'),
               (4, 1003, 'bosagent', 'p', 'rule-uuid-bosagent', 'Custom security rule', 'pii', 'HIGH', 'redact', '[redacted]');",
        )
        .unwrap();
    }
    let page = db.get_security_events(&default_filter(), 1, 100).unwrap();
    let names: Vec<_> = page
        .items
        .iter()
        .map(|item| match &item.record {
            crate::database::SecurityEventRecord::Dlp(log) => log.rule_name.as_str(),
            _ => "",
        })
        .collect();
    assert_eq!(
        names,
        vec![
            "Custom security rule",
            "Custom security rule",
            "Synthetic Custom Rule",
            "Synthetic Custom Rule"
        ]
    );
    let searched = db
        .get_security_events(
            &filter(json!({"view":"security_events","keyword":"Synthetic Custom Rule"})),
            1,
            100,
        )
        .unwrap();
    assert_eq!(searched.total, 2);
}
