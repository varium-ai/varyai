use super::*;
use serde_json::json;
use std::io::Write;

#[path = "codex_long_search_tests.rs"]
mod long_sessions;

#[test]
fn codex_body_search_reaches_tail_beyond_twenty_four_mib_without_serializing_body() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::create_dir(root.join("sessions")).unwrap();
    let id = Uuid::new_v4().to_string();
    let path = root.join(format!("sessions/rollout-{id}.jsonl"));
    let mut file = std::fs::File::create(&path).unwrap();
    writeln!(
        file,
        "{}",
        json!({"type":"session_meta","payload":{"id":id,"cwd":"/fixture"}})
    )
    .unwrap();
    let message = |role: &str, text: &str| json!({"type":"response_item","payload":{"type":"message","role":role,"content":[{"type":"text","text":text}]}});
    writeln!(file, "{}", message("user", "Synthetic first prompt")).unwrap();
    let padding = message("assistant", &"x".repeat(65536)).to_string();
    for _ in 0..(MAX_BYTES / padding.len() + 2) {
        writeln!(file, "{padding}").unwrap();
    }
    assert!(file.metadata().unwrap().len() > MAX_BYTES as u64);
    write!(
        file,
        "{}",
        message("assistant", "Unique TAIL marker 部署失败")
    )
    .unwrap();
    drop(file);
    let roots = [(root, store(root).unwrap())];
    for term in ["unique tail marker", "部署失败"] {
        let result = list_page(
            Agent::Codex,
            0,
            &roots,
            &trash::Index::new(),
            Some(&HistorySearch {
                text: term.into(),
                project: Some("/fixture".into()),
            }),
        )
        .unwrap();
        assert_eq!(result.rows.len(), 1, "tail term {term}");
        assert!(!serde_json::to_string(&result)
            .unwrap()
            .contains("Unique TAIL"));
    }
}

#[test]
fn codex_search_respects_visible_text_identity_rollback_and_malformed_records() {
    let id = Uuid::new_v4().to_string();
    let meta = json!({"type":"session_meta","payload":{"id":id}});
    let msg = |role: &str, text: &str| json!({"type":"response_item","payload":{"type":"message","role":role,"content":[{"type":"text","text":text}]}});
    let run = |rows: Vec<serde_json::Value>, term: &str| {
        native::search_records(&id, rows.into_iter().map(|v| Ok(Some(v))), term)
    };
    assert!(run(
        vec![
            meta.clone(),
            msg("user", "Visible User"),
            msg("assistant", "Visible Reply")
        ],
        "visible reply"
    )
    .unwrap());
    for row in [
        msg("user", "<system-reminder>hidden marker"),
        json!({"type":"response_item","payload":{"type":"reasoning","text":"hidden marker"}}),
        json!({"type":"response_item","payload":{"type":"function_call","arguments":"hidden marker"}}),
    ] {
        assert!(!run(vec![meta.clone(), row], "hidden marker").unwrap());
    }
    assert!(!run(
        vec![
            meta.clone(),
            msg("assistant", "withdrawn marker"),
            json!({"type":"event_msg","payload":{"type":"thread_rolled_back"}}),
            msg("user", "Current")
        ],
        "withdrawn marker"
    )
    .unwrap());
    assert!(run(vec![meta.clone(),json!({"type":"event_msg","payload":{"type":"agent_message","message":"Recovered Marker"}})],"recovered marker").unwrap());
    let foreign = json!({"type":"session_meta","payload":{"id":Uuid::new_v4().to_string()}});
    assert!(run(vec![foreign, msg("user", "marker")], "marker").is_err());
    assert!(native::search_records(
        &id,
        vec![
            Ok(Some(meta)),
            Ok(None),
            Ok(Some(msg("assistant", "tail marker")))
        ]
        .into_iter(),
        "tail marker"
    )
    .unwrap());
}

#[test]
fn codex_search_follows_page_boundaries_and_keeps_withdrawn_suffix_out() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::create_dir(root.join("sessions")).unwrap();
    let id = Uuid::new_v4().to_string();
    let page = Uuid::new_v4().to_string();
    let header = json!({"ordinal":0,"type":"session_meta","payload":{"id":id,"history_mode":"paginated","history_base":null,"cwd":"/fixture"}});
    let question = json!({"ordinal":1,"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Parent marker"}]}});
    let prefix = format!("{header}\n{question}\n");
    std::fs::write(root.join(format!("sessions/rollout-{id}.jsonl")),format!("{prefix}{}\n",json!({"ordinal":2,"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Withdrawn suffix"}]}}))).unwrap();
    let mut next = header;
    next["ordinal"] = json!(2);
    next["payload"]["history_base"] =
        json!({"thread_id":id,"end_ordinal_exclusive":2,"end_byte_offset":prefix.len()});
    let leaf = root.join(format!("sessions/rollout-{id}.{page}.jsonl"));
    std::fs::write(&leaf,format!("{next}\n{}\n",json!({"ordinal":3,"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Leaf marker"}]}}))).unwrap();
    let roots = [(root, store(root).unwrap())];
    for (term, count) in [
        ("parent marker", 1),
        ("leaf marker", 1),
        ("withdrawn suffix", 0),
    ] {
        assert_eq!(
            list_page(
                Agent::Codex,
                0,
                &roots,
                &trash::Index::new(),
                Some(&HistorySearch {
                    text: term.into(),
                    project: None
                })
            )
            .unwrap()
            .rows
            .len(),
            count,
            "{term}"
        );
    }
    next["payload"]["history_base"]["end_byte_offset"] = json!(prefix.len() - 1);
    std::fs::write(leaf, format!("{next}\n")).unwrap();
    let result = list_page(
        Agent::Codex,
        0,
        &roots,
        &trash::Index::new(),
        Some(&HistorySearch {
            text: "parent marker".into(),
            project: None,
        }),
    )
    .unwrap();
    assert!(result.partial);
    assert!(result.rows.is_empty());
}

#[test]
fn codex_body_search_checks_later_list_pages_and_hidden_sessions() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::create_dir(root.join("sessions")).unwrap();
    for _ in 0..PAGE + 1 {
        let id = Uuid::new_v4().to_string();
        std::fs::write(root.join(format!("sessions/rollout-{id}.jsonl")),format!("{}\n{}\n",json!({"type":"session_meta","payload":{"id":id}}),json!({"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Body list marker"}]}}))).unwrap();
    }
    let roots = [(root, store(root).unwrap())];
    let search = HistorySearch {
        text: "body list marker".into(),
        project: None,
    };
    let first = list_page(Agent::Codex, 0, &roots, &trash::Index::new(), Some(&search)).unwrap();
    let second = list_page(
        Agent::Codex,
        first.next.unwrap(),
        &roots,
        &trash::Index::new(),
        Some(&search),
    )
    .unwrap();
    assert_eq!(first.rows.len() + second.rows.len(), PAGE + 1);
    let mut hidden = trash::Index::new();
    hidden.insert(second.rows[0].native_id.clone(), None);
    assert!(
        list_page(Agent::Codex, PAGE, &roots, &hidden, Some(&search))
            .unwrap()
            .rows
            .is_empty()
    );
}

#[test]
#[ignore = "Explicit memory probe: set VARY_SEARCH_PROBE_RECORDS and run under a peak-RSS monitor"]
fn codex_stream_search_memory_probe() {
    let records = std::env::var("VARY_SEARCH_PROBE_RECORDS")
        .ok()
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(4096);
    let id = Uuid::new_v4().to_string();
    let meta = std::iter::once(Ok(Some(json!({"type":"session_meta","payload":{"id":id}}))));
    let payload = json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"x".repeat(65536)}]}});
    let rows = (0..records).map(|_| Ok(Some(payload.clone())));
    assert!(!native::search_records(&id, meta.chain(rows), "absent marker").unwrap());
}

#[test]
fn compressed_codex_body_search_reaches_full_tail_and_preserves_source_bytes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::create_dir(root.join("sessions")).unwrap();
    let id = Uuid::new_v4().to_string();
    let path = root.join(format!("sessions/rollout-{id}.jsonl.zst"));
    let mut encoder =
        zstd::stream::write::Encoder::new(std::fs::File::create(&path).unwrap(), 1).unwrap();
    writeln!(
        encoder,
        "{}",
        json!({"type":"session_meta","payload":{"id":id,"cwd":"/fixture"}})
    )
    .unwrap();
    let padding=json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"x".repeat(65536)}]}}).to_string();
    for _ in 0..(MAX_BYTES / padding.len() + 2) {
        writeln!(encoder, "{padding}").unwrap();
    }
    writeln!(encoder,"{}",json!({"type":"event_msg","payload":{"type":"agent_message","message":"Compressed tail marker"}})).unwrap();
    encoder.finish().unwrap();
    let before = std::fs::read(&path).unwrap();
    let roots = [(root, store(root).unwrap())];
    let result = list_page(
        Agent::Codex,
        0,
        &roots,
        &trash::Index::new(),
        Some(&HistorySearch {
            text: "compressed tail marker".into(),
            project: None,
        }),
    )
    .unwrap();
    assert_eq!(result.rows.len(), 1);
    assert_eq!(std::fs::read(path).unwrap(), before);
}
