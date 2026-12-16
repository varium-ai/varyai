use super::*;
use serde_json::{json, Value};
use std::fs;

fn lines(rows: &[Value]) -> String {
    rows.iter()
        .enumerate()
        .map(|(ordinal, r)| {
            let mut r = r.clone();
            r["ordinal"] = json!(ordinal);
            format!("{r}\n")
        })
        .collect()
}
fn message(role: &str, text: &str) -> Value {
    json!({"type":"response_item","payload":{"type":"message","role":role,"content":[{"type":"output_text","text":text}]}})
}
fn projection(root: &Path, id: &str, page: &str, records: usize, size: usize) {
    let state = rusqlite::Connection::open(
        root.join(varyai_backend::codex_state_db::CODEX_STATE_DB_FILENAME),
    )
    .unwrap();
    state
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS threads(id TEXT,history_mode TEXT,model_provider TEXT)",
        )
        .unwrap();
    state
        .execute(
            "INSERT INTO threads(id,history_mode,model_provider) VALUES(?,'paginated','fixture')",
            [id],
        )
        .unwrap();
    let db = rusqlite::Connection::open(root.join("thread_history_1.sqlite")).unwrap();
    db.execute_batch("CREATE TABLE thread_history_projection_state(thread_id TEXT,next_rollout_ordinal INTEGER,next_rollout_byte_offset INTEGER)").unwrap();
    db.execute(
        "INSERT INTO thread_history_projection_state VALUES(?1,?2,?3)",
        rusqlite::params![page, records, size],
    )
    .unwrap();
}
fn head(id: &str) -> Value {
    json!({"type":"session_meta","payload":{"id":id,"cwd":"/synthetic"}})
}

#[test]
fn codex_review_standalone_replacement_real_discovery_and_detail() {
    for old_root in [false, true] {
        for separator in ["_", "."] {
            let tmp = tempfile::tempdir().unwrap();
            let canonical = tmp.path().canonicalize().unwrap();
            let root = canonical.as_path();
            fs::create_dir(root.join("sessions")).unwrap();
            let id = Uuid::new_v4().to_string();
            let replacement = Uuid::new_v4().to_string();
            let path = format!("sessions/rollout-2026-{id}{separator}{replacement}.jsonl");
            let content = lines(&[
                head(&id),
                message("user", "replacement prompt"),
                message("assistant", "replacement reply"),
            ]);
            fs::write(root.join(&path), &content).unwrap();
            if old_root {
                fs::write(
                    root.join(format!("sessions/rollout-2026-{id}.jsonl")),
                    lines(&[head(&id), message("user", "withdrawn root")]),
                )
                .unwrap();
                let db = rusqlite::Connection::open(
                    root.join(varyai_backend::codex_state_db::CODEX_STATE_DB_FILENAME),
                )
                .unwrap();
                db.execute_batch("CREATE TABLE threads(id TEXT,history_mode TEXT,model_provider TEXT,rollout_path TEXT)").unwrap();
                db.execute(
                    "INSERT INTO threads VALUES(?1,'legacy','fixture',?2)",
                    rusqlite::params![id, path],
                )
                .unwrap();
            }
            let home = store(root).unwrap();
            let (files, partial) = walk(&home, Agent::Codex, root).unwrap();
            assert!(
                !partial,
                "valid replacement old={old_root} sep={separator}; selector={:?}",
                publish::Verification::new(root).rollout_leaf(&id)
            );
            assert_eq!(files.len(), 1);
            let page = list_page(
                Agent::Codex,
                0,
                &[(root, home.try_clone().unwrap())],
                &trash::Index::new(),
                None,
            )
            .unwrap();
            assert_eq!(page.rows.len(), 1);
            assert!(!page.partial);
            let file = locate(&home, root, &page.rows[0].reference).unwrap();
            let (parsed, revision) = load_snapshot(Agent::Codex, root, &home, &file, None).unwrap();
            assert_eq!(parsed.turns.last().unwrap().text, "replacement reply");
            assert!(!parsed.turns.iter().any(|t| t.text == "withdrawn root"));
            let search = HistorySearch {
                text: "replacement reply".into(),
                project: None,
            };
            assert_eq!(
                list_page(
                    Agent::Codex,
                    0,
                    &[(root, home.try_clone().unwrap())],
                    &trash::Index::new(),
                    Some(&search)
                )
                .unwrap()
                .rows
                .len(),
                1
            );
            let document = export::markdown(
                root,
                Agent::Codex,
                &file,
                &revision,
                false,
                &Default::default(),
            )
            .unwrap();
            assert!(document.text.contains("replacement reply"));
            assert_eq!(fs::read_to_string(root.join(path)).unwrap(), content);
        }
    }
}

fn counter(model: &str, input: u64, cached: u64, writes: u64, output: u64) -> [Value; 2] {
    [
        json!({"type":"turn_context","payload":{"model":model}}),
        json!({"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":input,"cached_input_tokens":cached,"cache_write_input_tokens":writes,"output_tokens":output}}}}),
    ]
}

#[test]
fn codex_review_page_separators_and_bounded_cross_page_card_usage() {
    for separator in ["_", "."] {
        let tmp = tempfile::tempdir().unwrap();
        let canonical = tmp.path().canonicalize().unwrap();
        let root = canonical.as_path();
        fs::create_dir(root.join("sessions")).unwrap();
        let id = Uuid::new_v4().to_string();
        let p1 = Uuid::new_v4().to_string();
        let p2 = Uuid::new_v4().to_string();
        let mut metadata = head(&id);
        metadata["payload"]["history_mode"] = json!("paginated");
        let root_records = vec![metadata.clone(), message("user", "chain prompt")];
        let root_body = lines(&root_records);
        fs::write(
            root.join(format!("sessions/rollout-{id}.jsonl")),
            format!(
                "{root_body}{}",
                lines(&counter("discarded", 999, 0, 0, 999))
            ),
        )
        .unwrap();
        metadata["payload"]["history_base"] =
            json!({"thread_id":id,"end_ordinal_exclusive":2,"end_byte_offset":root_body.len()});
        let c1 = counter("fixture-a", 100, 20, 10, 10);
        let page1 = lines(&[
            metadata.clone(),
            c1[0].clone(),
            c1[1].clone(),
            message("assistant", "middle reply"),
        ]);
        let path1 = format!("sessions/rollout-{id}{separator}{p1}.jsonl");
        fs::write(root.join(&path1), &page1).unwrap();
        metadata["payload"]["history_base"] =
            json!({"thread_id":p1,"end_ordinal_exclusive":4,"end_byte_offset":page1.len()});
        let c2 = counter("fixture-b", 150, 30, 20, 30);
        let path2 = format!("sessions/rollout-{id}{separator}{p2}.jsonl");
        let body2 = lines(&[
            metadata.clone(),
            c2[0].clone(),
            c2[1].clone(),
            message("assistant", "final page reply"),
        ]);
        fs::write(root.join(&path2), &body2).unwrap();
        let home = store(root).unwrap();
        let page = list_page(
            Agent::Codex,
            0,
            &[(root, home.try_clone().unwrap())],
            &trash::Index::new(),
            None,
        )
        .unwrap();
        assert_eq!(page.rows.len(), 1);
        assert!(!page.partial, "supported separator");
        let row = &page.rows[0];
        let events = row
            .native_usage_events
            .as_ref()
            .expect("validated chain native usage");
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].0, "fixture-a");
        assert_eq!(events[1].0, "fixture-b");
        assert_eq!(
            (
                events[0].1.input_tokens,
                events[0].1.cache_read_tokens,
                events[0].1.cache_creation_tokens,
                events[0].1.output_tokens
            ),
            (70, 20, 10, 10)
        );
        assert_eq!(
            (
                events[1].1.input_tokens,
                events[1].1.cache_read_tokens,
                events[1].1.cache_creation_tokens,
                events[1].1.output_tokens
            ),
            (30, 10, 10, 20)
        );
        let db = varyai_backend::database::Database::memory().unwrap();
        {
            let conn = db.conn.lock().unwrap();
            for model in ["fixture-a", "fixture-b"] {
                conn.execute(
                    "INSERT INTO model_pricing VALUES(?1,'Synthetic','1','2','0.5','3')",
                    [model],
                )
                .unwrap();
            }
        }
        let trace = varyai_backend::proxy::intent::trace::Store::default();
        let mut cards = page.rows;
        usage::native(&db, &trace, Agent::Codex, &mut cards, None);
        assert_eq!(cards[0].cost_usd.as_deref(), Some("0.000235"));
        assert_eq!(
            serde_json::to_value(&cards[0].metrics).unwrap()["inputTokens"],
            100
        );
        let insert = |request: &str, status: i64, source: &str, input: i64, cost: &str| {
            db.conn.lock().unwrap().execute("INSERT INTO proxy_request_logs(request_id,provider_id,app_type,session_id,model,input_tokens,output_tokens,total_cost_usd,latency_ms,status_code,created_at,data_source) VALUES(?1,'fixture','codex',?2,'fixture-a',?3,0,?4,1,?5,1,?6)",rusqlite::params![request,id,input,cost,status,source]).unwrap();
        };
        insert("failed-zero", 503, "proxy", 0, "0");
        usage::native(&db, &trace, Agent::Codex, &mut cards, None);
        assert_eq!(cards[0].cost_usd.as_deref(), Some("0.000235"));
        insert("observed-failure", 499, "proxy", 150, "0.75");
        insert("codex_session:copy", 200, "codex_session", 150, "0.75");
        usage::native(&db, &trace, Agent::Codex, &mut cards, None);
        assert_eq!(
            cards[0].cost_usd.as_deref(),
            Some("0.75"),
            "observed bill overrides native estimate without duplicate charge"
        );
        assert_eq!(
            serde_json::to_value(&cards[0].metrics).unwrap()["inputTokens"],
            150
        );
        projection(root, &id, &p2, 4, body2.len());
        let file = locate(&home, root, &cards[0].reference).unwrap();
        assert!(
            codex_pages::usage(&home, root, &file, &mut 1).is_none(),
            "metadata scan budget bounds chain usage"
        );
        let (parsed, revision) = load_snapshot(Agent::Codex, root, &home, &file, None).unwrap();
        assert_eq!(parsed.turns.last().unwrap().text, "final page reply");
        let search = HistorySearch {
            text: "final page reply".into(),
            project: None,
        };
        assert_eq!(
            list_page(
                Agent::Codex,
                0,
                &[(root, home.try_clone().unwrap())],
                &trash::Index::new(),
                Some(&search)
            )
            .unwrap()
            .rows
            .len(),
            1
        );
        assert!(export::markdown(
            root,
            Agent::Codex,
            &file,
            &revision,
            false,
            &Default::default()
        )
        .unwrap()
        .text
        .contains("final page reply"));
        metadata["payload"]["history_base"]["end_byte_offset"] = json!(page1.len() - 1);
        fs::write(
            root.join(&path2),
            lines(&[metadata, c2[0].clone(), c2[1].clone()]),
        )
        .unwrap();
        let broken =
            list_page(Agent::Codex, 0, &[(root, home)], &trash::Index::new(), None).unwrap();
        assert!(broken.rows.iter().all(|r| r.native_usage_events.is_none()));
        assert!(load_snapshot(Agent::Codex, root, &store(root).unwrap(), &file, None).is_err());
        assert_eq!(fs::read_to_string(root.join(path1)).unwrap(), page1);
    }
}

#[test]
fn codex_review_dotted_page_reaches_real_search_detail_and_export() {
    let tmp = tempfile::tempdir().unwrap();
    let canonical = tmp.path().canonicalize().unwrap();
    let root = canonical.as_path();
    std::fs::create_dir(root.join("sessions")).unwrap();
    let id = Uuid::new_v4().to_string();
    let page = Uuid::new_v4().to_string();
    let mut meta = head(&id);
    meta["payload"]["history_mode"] = json!("paginated");
    let prefix = lines(&[meta.clone(), message("user", "initial prompt")]);
    fs::write(root.join(format!("sessions/rollout-{id}.jsonl")), &prefix).unwrap();
    meta["payload"]["history_base"] =
        json!({"thread_id":id,"end_ordinal_exclusive":2,"end_byte_offset":prefix.len()});
    fs::write(
        root.join(format!("sessions/rollout-{id}.{page}.jsonl")),
        lines(&[meta, message("assistant", "dotted tail")]),
    )
    .unwrap();
    let body = fs::read(root.join(format!("sessions/rollout-{id}.{page}.jsonl"))).unwrap();
    projection(root, &id, &page, 2, body.len());
    let home = store(root).unwrap();
    let search = HistorySearch {
        text: "dotted tail".into(),
        project: None,
    };
    let page = list_page(
        Agent::Codex,
        0,
        &[(root, home.try_clone().unwrap())],
        &trash::Index::new(),
        Some(&search),
    )
    .unwrap();
    assert!(!page.partial);
    assert_eq!(page.rows.len(), 1);
    let file = locate(&home, root, &page.rows[0].reference).unwrap();
    let (parsed, revision) = load_snapshot(Agent::Codex, root, &home, &file, None).unwrap();
    assert_eq!(parsed.turns.last().unwrap().text, "dotted tail");
    assert!(export::markdown(
        root,
        Agent::Codex,
        &file,
        &revision,
        true,
        &Default::default()
    )
    .unwrap()
    .text
    .contains("dotted tail"));
}
