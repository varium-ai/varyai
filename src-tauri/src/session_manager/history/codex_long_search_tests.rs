use super::*;

fn metadata(id: &str) -> serde_json::Value {
    json!({"type":"session_meta","payload":{"id":id,"cwd":"/synthetic"}})
}

fn message(text: &str) -> serde_json::Value {
    json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":text}]}})
}

fn search(root: &Path, text: &str) -> Page {
    list_page(
        Agent::Codex,
        0,
        &[(root, store(root).unwrap())],
        &trash::Index::new(),
        Some(&HistorySearch {
            text: text.into(),
            project: Some("/synthetic".into()),
        }),
    )
    .unwrap()
}

fn padding(writer: &mut (impl Write + ?Sized), minimum: usize) {
    let row = json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"synthetic","output":"x".repeat(65536)}}).to_string();
    for _ in 0..(minimum / row.len() + 2) {
        writeln!(writer, "{row}").unwrap();
    }
}

#[test]
fn codex_long_search_compressed_tail_beyond_256_mib_preserves_sources() {
    for suffix in ["zst", "gz"] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let directory = if suffix == "gz" {
            "archived_sessions"
        } else {
            "sessions"
        };
        std::fs::create_dir(root.join(directory)).unwrap();
        let id = Uuid::new_v4().to_string();
        let path = root.join(format!("{directory}/rollout-{id}.jsonl.{suffix}"));
        let file = std::fs::File::create(&path).unwrap();
        let write_records = |writer: &mut dyn Write| {
            writeln!(writer, "{}", metadata(&id)).unwrap();
            padding(writer, 256 * 1024 * 1024);
            write!(writer, "{}", message("Synthetic final marker 尾部检索")).unwrap();
        };
        if suffix == "gz" {
            let mut encoder = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
            write_records(&mut encoder);
            encoder.finish().unwrap();
        } else {
            let mut encoder = zstd::stream::write::Encoder::new(file, 1).unwrap();
            write_records(&mut encoder);
            encoder.finish().unwrap();
        }
        let before = std::fs::read(&path).unwrap();
        let result = search(root, "final marker 尾部检索");
        assert_eq!(result.rows.len(), 1, "{suffix}");
        assert!(!result.partial, "{suffix}");
        assert!(!serde_json::to_string(&result)
            .unwrap()
            .contains("Synthetic final marker"));
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
}

#[test]
fn codex_long_search_page_parent_tail_and_unterminated_leaf_follow_boundaries() {
    for separator in [".", "_"] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        std::fs::create_dir(root.join("sessions")).unwrap();
        let id = Uuid::new_v4().to_string();
        let page = Uuid::new_v4().to_string();
        let parent = root.join(format!("sessions/rollout-{id}.jsonl"));
        let mut file = std::fs::File::create(&parent).unwrap();
        let mut header = metadata(&id);
        header["ordinal"] = json!(0);
        header["payload"]["history_mode"] = json!("paginated");
        header["payload"]["history_base"] = serde_json::Value::Null;
        writeln!(file, "{header}").unwrap();
        let mut ordinal = 1;
        let mut row = message(&"x".repeat(65536));
        while file.metadata().unwrap().len() <= MAX_BYTES as u64 {
            row["ordinal"] = json!(ordinal);
            writeln!(file, "{row}").unwrap();
            ordinal += 1;
        }
        let mut retained = message("Retained parent tail");
        retained["ordinal"] = json!(ordinal);
        writeln!(file, "{retained}").unwrap();
        ordinal += 1;
        let boundary = file.metadata().unwrap().len();
        let mut withdrawn = message("Withdrawn parent tail");
        withdrawn["ordinal"] = json!(ordinal);
        writeln!(file, "{withdrawn}").unwrap();
        drop(file);
        header["ordinal"] = json!(ordinal);
        header["payload"]["history_base"] =
            json!({"thread_id":id,"end_ordinal_exclusive":ordinal,"end_byte_offset":boundary});
        let mut leaf = message("Final leaf marker");
        leaf["ordinal"] = json!(ordinal + 1);
        let leaf_path = root.join(format!("sessions/rollout-{id}{separator}{page}.jsonl"));
        std::fs::write(&leaf_path, format!("{header}\n{leaf}")).unwrap();
        let before = std::fs::read(&leaf_path).unwrap();
        for (term, expected) in [
            ("retained parent tail", 1),
            ("final leaf marker", 1),
            ("withdrawn parent tail", 0),
        ] {
            let result = search(root, term);
            assert_eq!(result.rows.len(), expected, "{separator}: {term}");
            assert!(!result.partial, "{separator}: {term}");
        }
        assert_eq!(std::fs::read(&leaf_path).unwrap(), before);
        let mut foreign = metadata(&Uuid::new_v4().to_string());
        foreign["ordinal"] = json!(ordinal + 2);
        std::fs::write(&leaf_path, format!("{header}\n{leaf}\n{foreign}\n")).unwrap();
        let invalid = search(root, "final leaf marker");
        assert!(invalid.rows.is_empty(), "{separator}: late identity");
        assert!(invalid.partial, "{separator}: late identity");
    }
}

#[test]
fn codex_long_search_resumes_after_oversized_record_and_rejects_late_identity() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::create_dir(root.join("sessions")).unwrap();
    let id = Uuid::new_v4().to_string();
    let path = root.join(format!("sessions/rollout-{id}.jsonl"));
    let mut file = std::fs::File::create(&path).unwrap();
    writeln!(file, "{}", metadata(&id)).unwrap();
    writeln!(file, "{}", message(&"x".repeat(MAX_BYTES + 1))).unwrap();
    writeln!(file, "{}", message("Visible after oversized record")).unwrap();
    file.flush().unwrap();
    assert_eq!(search(root, "visible after oversized record").rows.len(), 1);
    writeln!(file, "{}", metadata(&Uuid::new_v4().to_string())).unwrap();
    drop(file);
    let result = search(root, "visible after oversized record");
    assert!(result.rows.is_empty());
    assert!(result.partial);
}
