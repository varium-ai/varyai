use super::*;
use serde_json::json;

#[test]
fn activity_uses_only_valid_conversation_timestamps_for_every_agent() {
    for agent in Agent::ALL {
        let mut parsed = native::Parsed::empty(true, None);
        parsed.turns = vec![
            Turn::text("user", "Synthetic question", "2026-12-15T12:00:00+08:00"),
            Turn::text("assistant", "Synthetic reply", "2026-12-15T04:01:00Z"),
            Turn::text("assistant", "", "2026-12-15T04:10:00Z"),
            Turn::text("system", "Metadata", "2026-12-15T05:00:00Z"),
            Turn::text("user", "Malformed date", "invalid"),
            Turn::text("assistant", "Negative epoch", "1960-01-01T00:00:00Z"),
        ];
        parsed.note(
            "call",
            "fixture-call",
            "fixture-tool",
            &json!({}),
            "2026-12-15T06:00:00Z",
            None,
        );
        assert_eq!(activity::latest(&parsed), Some(1_797_307_260), "{agent:?}");
    }
}

#[test]
fn activity_claude_list_ignores_file_touch_and_metadata_then_refreshes_message_time() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder = root.join("projects/fixture");
    std::fs::create_dir_all(&folder).unwrap();
    let id = Uuid::new_v4().to_string();
    let path = folder.join(format!("{id}.jsonl"));
    let question = json!({"type":"user","uuid":"question","sessionId":id,"timestamp":"2026-12-15T12:00:00+08:00","message":{"role":"user","content":"Synthetic question"}});
    let metadata = json!({"type":"custom-title","sessionId":id,"timestamp":"2026-12-15T15:00:00+08:00","customTitle":"Synthetic title"});
    std::fs::write(&path, format!("{question}\n{metadata}\n")).unwrap();
    let rows = || {
        list_page(
            Agent::Claude,
            0,
            &[(root, store(root).unwrap())],
            &trash::Index::new(),
            None,
        )
        .unwrap()
        .rows
    };
    assert_eq!(rows()[0].updated, 1_797_307_200);
    let answer = json!({"type":"assistant","uuid":"answer","parentUuid":"question","sessionId":id,"timestamp":"2026-12-15T04:02:00Z","message":{"role":"assistant","content":"Synthetic answer"}});
    std::fs::write(&path, format!("{question}\n{answer}\n{metadata}\n")).unwrap();
    assert_eq!(rows()[0].updated, 1_797_307_320);
}

#[test]
fn activity_message_order_is_applied_before_list_pagination() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder = root.join("projects/fixture");
    std::fs::create_dir_all(&folder).unwrap();
    let newest = Uuid::new_v4().to_string();
    for index in 0..=PAGE {
        let id = if index == 0 {
            newest.clone()
        } else {
            Uuid::new_v4().to_string()
        };
        let stamp = if index == 0 {
            "2026-12-15T04:02:00Z"
        } else {
            "2026-12-15T04:00:00Z"
        };
        let message = json!({"type":"user","uuid":"question","sessionId":id,"timestamp":stamp,"message":{"role":"user","content":"Synthetic question"}});
        let path = folder.join(format!("{id}.jsonl"));
        std::fs::write(&path, format!("{message}\n")).unwrap();
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(
            std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_000 + index as u64),
        )
        .unwrap();
    }
    let page = list_page(
        Agent::Claude,
        0,
        &[(root, store(root).unwrap())],
        &trash::Index::new(),
        None,
    )
    .unwrap();
    assert_eq!(page.rows.len(), PAGE);
    assert_eq!(page.next, Some(PAGE));
    assert_eq!(page.rows[0].native_id, newest);
}

#[test]
fn activity_codex_pages_use_only_the_selected_active_prefix() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder = root.join("sessions");
    std::fs::create_dir_all(&folder).unwrap();
    let id = Uuid::new_v4().to_string();
    let page = Uuid::new_v4().to_string();
    let metadata = json!({"type":"session_meta","payload":{"id":id,"session_id":id,"history_mode":"paginated","cwd":"/fixture"}});
    let message = |text: &str, timestamp: &str| json!({"type":"response_item","timestamp":timestamp,"payload":{"type":"message","role":"user","content":[{"type":"input_text","text":text}]}});
    let prefix = format!(
        "{metadata}\n{}\n",
        message("Synthetic retained question", "2026-12-15T04:00:00Z")
    );
    std::fs::write(
        folder.join(format!("rollout-2026-{id}.jsonl")),
        format!(
            "{prefix}{}\n",
            message("Abandoned question", "2026-12-15T08:00:00Z")
        ),
    )
    .unwrap();
    let mut leaf = metadata;
    leaf["payload"]["history_base"] =
        json!({"thread_id":id,"end_ordinal_exclusive":2,"end_byte_offset":prefix.len()});
    std::fs::write(
        folder.join(format!("rollout-2026-{id}_{page}.jsonl")),
        format!(
            "{leaf}\n{}\n",
            message("Synthetic active question", "2026-12-15T04:01:00Z")
        ),
    )
    .unwrap();
    let page = list_page(
        Agent::Codex,
        0,
        &[(root, store(root).unwrap())],
        &trash::Index::new(),
        None,
    )
    .unwrap();
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].updated, 1_797_307_260);
}

#[test]
fn activity_gemini_uses_message_time_instead_of_json_or_file_update() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder = root.join("tmp/project/chats");
    std::fs::create_dir_all(&folder).unwrap();
    let document = json!({"sessionId":"one","lastUpdated":"2026-12-15T10:00:00Z","messages":[
        {"type":"user","timestamp":"2026-12-15T12:00:00+08:00","content":[{"text":"Synthetic question"}]},
        {"type":"gemini","timestamp":"2026-12-15T04:01:00Z","content":[{"text":"Synthetic reply"}]}
    ]});
    std::fs::write(folder.join("session-a.json"), document.to_string()).unwrap();
    let page = list_page(
        Agent::Gemini,
        0,
        &[(root, store(root).unwrap())],
        &trash::Index::new(),
        None,
    )
    .unwrap();
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].updated, 1_797_307_260);
}

#[test]
fn activity_unknown_sources_preserve_fallback_and_source_revision() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder = root.join("projects/fixture");
    std::fs::create_dir_all(&folder).unwrap();
    let id = Uuid::new_v4().to_string();
    let path = folder.join(format!("{id}.jsonl"));
    let message = json!({"type":"user","uuid":"question","sessionId":id,"timestamp":"invalid","message":{"role":"user","content":"Synthetic question"}});
    let text = format!("{message}\n");
    std::fs::write(&path, &text).unwrap();
    let home = store(root).unwrap();
    let mut files = walk(&home, Agent::Claude, root)
        .unwrap()
        .0
        .into_iter()
        .map(|file| (0, file))
        .collect::<Vec<_>>();
    let modified = files[0].1.modified;
    let revision = load_snapshot(Agent::Claude, root, &home, &files[0].1, None)
        .unwrap()
        .1;
    assert!(activity::refresh(
        Agent::Claude,
        &[(root, home.try_clone().unwrap())],
        &mut files
    )
    .is_empty());
    assert_eq!(files[0].1.modified, modified);
    assert_eq!(
        load_snapshot(Agent::Claude, root, &home, &files[0].1, None)
            .unwrap()
            .1,
        revision
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(4 * 1024 * 1024 + 1)
        .unwrap();
    assert!(activity::refresh(Agent::Claude, &[(root, home)], &mut files).is_empty());
}

fn codex_activity_fixture(root: &Path, stamp: &str, padding: usize) -> PathBuf {
    use std::io::Write;
    let folder = root.join("sessions");
    std::fs::create_dir_all(&folder).unwrap();
    let id = Uuid::new_v4().to_string();
    let path = folder.join(format!("rollout-2026-{id}.jsonl"));
    let mut file = std::fs::File::create(&path).unwrap();
    writeln!(
        file,
        "{}",
        json!({"type":"session_meta","payload":{"id":id}})
    )
    .unwrap();
    let block = [b' '; 64 * 1024];
    for _ in 0..padding / block.len() {
        file.write_all(&block).unwrap();
        file.write_all(b"\n").unwrap();
    }
    writeln!(file, "{}", json!({"type":"response_item","timestamp":stamp,"payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Synthetic question"}]}})).unwrap();
    file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_000))
        .unwrap();
    path
}

#[test]
fn activity_compressed_codex_uses_message_time_for_every_archive_format() {
    use std::io::Write;
    for suffix in ["zst", "zstd", "gz"] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let path = codex_activity_fixture(root, "2026-12-15T04:01:00Z", 0);
        let contents = std::fs::read(&path).unwrap();
        let packed = path.with_extension(format!("jsonl.{suffix}"));
        if suffix == "gz" {
            let mut encoder = flate2::write::GzEncoder::new(
                std::fs::File::create(&packed).unwrap(),
                flate2::Compression::fast(),
            );
            encoder.write_all(&contents).unwrap();
            encoder.finish().unwrap();
        } else {
            zstd::stream::copy_encode(
                contents.as_slice(),
                std::fs::File::create(&packed).unwrap(),
                1,
            )
            .unwrap();
        }
        std::fs::remove_file(path).unwrap();
        let before = std::fs::read(&packed).unwrap();
        let page = list_page(
            Agent::Codex,
            0,
            &[(root, store(root).unwrap())],
            &trash::Index::new(),
            None,
        )
        .unwrap();
        assert_eq!(page.rows.len(), 1, "{suffix}");
        assert_eq!(page.rows[0].updated, 1_797_307_260, "{suffix}");
        assert_eq!(std::fs::read(&packed).unwrap(), before);
    }
}

#[test]
fn activity_large_codex_and_discovery_over_64_mib_keep_message_order() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    // The newest session crosses the old per-session limit. Smaller sources
    // exhaust the old discovery budget before its older file mtime is reached.
    let newest = codex_activity_fixture(root, "2026-12-15T04:02:00Z", 5 * 1024 * 1024);
    std::fs::File::options()
        .write(true)
        .open(&newest)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000))
        .unwrap();
    for _ in 0..33 {
        codex_activity_fixture(root, "2026-12-15T04:01:00Z", 2 * 1024 * 1024);
    }
    let page = list_page(
        Agent::Codex,
        0,
        &[(root, store(root).unwrap())],
        &trash::Index::new(),
        None,
    )
    .unwrap();
    assert_eq!(page.rows.len(), 34);
    assert_eq!(page.rows[0].updated, 1_797_307_320);
    assert!(page.rows[1..]
        .iter()
        .all(|row| row.updated == 1_797_307_260));
}

#[test]
fn activity_compressed_large_claude_preserves_selected_branch_and_revision() {
    use std::io::Write;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder = root.join("projects/fixture");
    std::fs::create_dir_all(&folder).unwrap();
    let id = Uuid::new_v4().to_string();
    let path = folder.join(format!("{id}.jsonl"));
    let mut file = std::fs::File::create(&path).unwrap();
    let message = |uuid: &str, parent: &str, timestamp: &str| json!({"type":"user","uuid":uuid,"parentUuid":parent,"sessionId":id,"timestamp":timestamp,"message":{"role":"user","content":"Synthetic question"}});
    writeln!(file, "{}", message("root", "", "2026-12-15T04:00:00Z")).unwrap();
    writeln!(
        file,
        "{}",
        message("abandoned", "root", "2026-12-15T09:00:00Z")
    )
    .unwrap();
    for _ in 0..80 {
        file.write_all(&[b' '; 64 * 1024]).unwrap();
        file.write_all(b"\n").unwrap();
    }
    writeln!(
        file,
        "{}",
        message("selected", "root", "2026-12-15T04:01:00Z")
    )
    .unwrap();
    drop(file);
    let packed = compression::pack_fixture(&path);
    let home = store(root).unwrap();
    let entry = walk(&home, Agent::Claude, root).unwrap().0.remove(0);
    let revision = load_snapshot(Agent::Claude, root, &home, &entry, None)
        .unwrap()
        .1;
    let page = list_page(
        Agent::Claude,
        0,
        &[(root, home.try_clone().unwrap())],
        &trash::Index::new(),
        None,
    )
    .unwrap();
    assert_eq!(page.rows[0].updated, 1_797_307_260);
    assert_eq!(
        load_snapshot(Agent::Claude, root, &home, &entry, None)
            .unwrap()
            .1,
        revision
    );
    assert!(packed.exists());
    assert!(!path.exists());
}

#[test]
fn activity_discovery_budget_cannot_exclude_newer_small_sessions() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for _ in 0..33 {
        codex_activity_fixture(root, "2026-12-15T04:01:00Z", 2 * 1024 * 1024);
    }
    let path = codex_activity_fixture(root, "2026-12-15T04:02:00Z", 0);
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000))
        .unwrap();
    let page = list_page(
        Agent::Codex,
        0,
        &[(root, store(root).unwrap())],
        &trash::Index::new(),
        None,
    )
    .unwrap();
    assert_eq!(page.rows.len(), 34);
    assert_eq!(page.rows[0].updated, 1_797_307_320);
}

#[test]
fn activity_native_file_adapters_read_compressed_conversation_dates() {
    let stamp = "2026-12-15T04:01:00Z";
    let cases = [
        (
            Agent::Openclaw,
            "agents/main/sessions/one.jsonl",
            vec![
                json!({"type":"session","id":"one"}),
                json!({"type":"message","timestamp":stamp,"message":{"role":"user","content":"Synthetic question"}}),
            ],
        ),
        (
            Agent::Hermes,
            "sessions/one.jsonl",
            vec![
                json!({"type":"session","id":"one"}),
                json!({"role":"user","timestamp":stamp,"content":"Synthetic question"}),
            ],
        ),
        (
            Agent::DeepseekHarness,
            "sessions/work/session-one/session.v4.jsonl",
            vec![
                json!({"type":"session","id":"session-one","version":4}),
                json!({"type":"user/message","timestamp":stamp,"data":{"content":"Synthetic question"}}),
            ],
        ),
        (
            Agent::Qoder,
            "projects/work/transcript/one.jsonl",
            vec![
                json!({"type":"session_meta","sessionId":"one"}),
                json!({"type":"user","sessionId":"one","timestamp":stamp,"message":{"role":"user","content":"Synthetic question"}}),
            ],
        ),
        (
            Agent::ClaudeDesktop,
            "local-agent-mode-sessions/acct/org/local_one/.claude/projects/work/one.jsonl",
            vec![
                json!({"type":"user","uuid":"question","parentUuid":null,"sessionId":"one","timestamp":stamp,"message":{"role":"user","content":"Synthetic question"}}),
            ],
        ),
        (
            Agent::Workbuddy,
            "projects/work/one.jsonl",
            vec![
                json!({"type":"session-meta","sessionId":"one"}),
                json!({"type":"message","sessionId":"one","role":"user","timestamp":stamp,"content":[{"type":"input_text","text":"Synthetic question"}]}),
            ],
        ),
        (
            Agent::WorkbuddyAi,
            "projects/work/one.jsonl",
            vec![
                json!({"type":"session-meta","sessionId":"one"}),
                json!({"type":"message","sessionId":"one","role":"user","timestamp":stamp,"content":[{"type":"input_text","text":"Synthetic question"}]}),
            ],
        ),
        (
            Agent::Qwen,
            "projects/work/chats/one.jsonl",
            vec![
                json!({"type":"user","uuid":"question","parentUuid":null,"sessionId":"one","timestamp":stamp,"message":{"parts":[{"text":"Synthetic question"}]}}),
            ],
        ),
    ];
    for (agent, path, records) in cases {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            records
                .iter()
                .map(|record| format!("{record}\n"))
                .collect::<String>(),
        )
        .unwrap();
        compression::pack_fixture(&path);
        let page = list_page(
            agent,
            0,
            &[(root, store(root).unwrap())],
            &trash::Index::new(),
            None,
        )
        .unwrap();
        assert_eq!(page.rows.len(), 1, "{agent:?}");
        assert_eq!(page.rows[0].updated, 1_797_307_260, "{agent:?}");
    }
}

#[test]
fn activity_pi_family_reads_compressed_selected_native_messages() {
    for agent in [Agent::Pi, Agent::Omp, Agent::Bosagent] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let folder = root.join("--fixture--");
        std::fs::create_dir_all(&folder).unwrap();
        let id = Uuid::new_v4().to_string();
        let path = folder.join(format!("2026-12-15_{id}.jsonl"));
        let header = json!({"type":"session","version":3,"id":id});
        let message = json!({"type":"message","id":"question","parentId":null,"timestamp":"2026-12-15T04:01:00Z","message":{"role":"user","content":[{"type":"text","text":"Synthetic question"}]}});
        std::fs::write(&path, format!("{header}\n{message}\n")).unwrap();
        compression::pack_fixture(&path);
        let page = list_page(
            agent,
            0,
            &[(root, store(root).unwrap())],
            &trash::Index::new(),
            None,
        )
        .unwrap();
        assert_eq!(page.rows.len(), 1, "{agent:?}");
        assert_eq!(page.rows[0].updated, 1_797_307_260, "{agent:?}");
    }
}

#[test]
fn activity_codex_fast_scanner_matches_full_snapshot_across_edge_cases() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder = root.join("sessions");
    std::fs::create_dir_all(&folder).unwrap();
    let home = store(root).unwrap();

    let assert_equivalent = |label: &str, id: &str, lines: &[String]| {
        let rel = PathBuf::from(format!("sessions/rollout-2026-{id}.jsonl"));
        let full = root.join(&rel);
        std::fs::write(&full, lines.join("\n") + "\n").unwrap();
        let entry = FileEntry {
            codex_pages: Vec::new(),
            id: id.to_owned(),
            path: rel.clone(),
            key: digest(format!("Codex\0{}\0{}", root.display(), rel.display()).as_bytes()),
            modified: 0,
            model: None,
            archived: false,
            summary: None,
        };
        let expected = load_snapshot(Agent::Codex, root, &home, &entry, None)
            .ok()
            .and_then(|(parsed, _)| {
                parsed
                    .body_unavailable
                    .is_none()
                    .then(|| activity::latest(&parsed))
                    .flatten()
            });
        let actual = activity::codex_file_activity_timestamp(home.open(&rel).unwrap(), &rel, id)
            .ok()
            .flatten();
        assert_eq!(actual, expected, "case {label}");
    };

    // 1. Compacted after user turn is ignored; compacted before user turn is scanned; tool outputs & reasoning ignored.
    let id = Uuid::new_v4().to_string();
    assert_equivalent(
        "compacted-after-user-and-tools",
        &id,
        &[
            json!({"type":"session_meta","payload":{"id":id,"cwd":"/fixture"}}).to_string(),
            json!({"timestamp":"2026-12-15T04:01:00Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Hello"}]}}).to_string(),
            json!({"timestamp":"2026-12-15T09:00:00Z","type":"compacted","payload":{"replacement_history":[{"type":"message","role":"user","content":[{"type":"input_text","text":"Replayed"}]}]}}).to_string(),
            json!({"timestamp":"2026-12-15T10:00:00Z","type":"response_item","payload":{"type":"custom_tool_call_output","call_id":"c1","output":"huge"}}).to_string(),
            json!({"timestamp":"2026-12-15T10:05:00Z","type":"event_msg","payload":{"type":"item_completed","thread_id":id,"turn_id":"t1","item":{"type":"CommandExecution","id":"i1"}}}).to_string(),
            json!({"timestamp":"2026-12-15T10:10:00Z","type":"turn_context","payload":{"model":"gpt-5"}}).to_string(),
        ],
    );

    // 2. Compacted before first user turn contributes timestamp.
    let id = Uuid::new_v4().to_string();
    assert_equivalent(
        "compacted-before-user",
        &id,
        &[
            json!({"type":"session_meta","payload":{"id":id,"cwd":"/fixture"}}).to_string(),
            json!({"timestamp":"2026-12-15T04:03:00Z","type":"compacted","payload":{"replacement_history":[{"type":"message","role":"user","content":[{"type":"input_text","text":"Recovered"}]}]}}).to_string(),
        ],
    );

    // 3. thread_rolled_back resets seen_user and timestamps; subsequent compacted is read again.
    let id = Uuid::new_v4().to_string();
    assert_equivalent(
        "rollback-resets-compacted-and-timestamp",
        &id,
        &[
            json!({"type":"session_meta","payload":{"id":id,"cwd":"/fixture"}}).to_string(),
            json!({"timestamp":"2026-12-15T08:00:00Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Rolled back"}]}}).to_string(),
            json!({"timestamp":"2026-12-15T08:01:00Z","type":"event_msg","payload":{"type":"thread_rolled_back"}}).to_string(),
            json!({"timestamp":"2026-12-15T04:05:00Z","type":"compacted","payload":{"replacement_history":[{"type":"message","role":"user","content":[{"type":"input_text","text":"Post-rollback"}]}]}}).to_string(),
        ],
    );

    // 4. Mirrored vs unmirrored agent_message and item_completed AgentMessage events.
    let id = Uuid::new_v4().to_string();
    assert_equivalent(
        "mirrored-and-unmirrored-events",
        &id,
        &[
            json!({"type":"session_meta","payload":{"id":id,"cwd":"/fixture"}}).to_string(),
            json!({"timestamp":"2026-12-15T04:00:00Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Question"}]}}).to_string(),
            json!({"timestamp":"2026-12-15T04:01:00Z","type":"response_item","payload":{"type":"message","id":"m1","role":"assistant","content":[{"type":"output_text","text":"Mirrored reply"}]}}).to_string(),
            json!({"timestamp":"2026-12-15T09:00:00Z","type":"event_msg","payload":{"type":"agent_message","message":"Mirrored reply"}}).to_string(),
            json!({"timestamp":"2026-12-15T09:05:00Z","type":"event_msg","payload":{"type":"item_completed","item":{"type":"AgentMessage","id":"m1","content":[{"type":"Text","text":"Mirrored reply"}]}}}).to_string(),
            json!({"timestamp":"2026-12-15T04:06:00Z","type":"event_msg","payload":{"type":"item_completed","item":{"type":"AgentMessage","id":"m2","content":[{"type":"Text","text":"Unmirrored reply"}]}}}).to_string(),
        ],
    );

    // 5. User image turn (even with invalid base64), runtime-only user turn, unusual key ordering & unicode escapes.
    let id = Uuid::new_v4().to_string();
    assert_equivalent(
        "image-runtime-key-order-unicode-escape",
        &id,
        &[
            json!({"type":"session_meta","payload":{"id":id,"cwd":"/fixture"}}).to_string(),
            json!({"timestamp":"2026-12-15T09:00:00Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>only runtime</environment_context>"}]}}).to_string(),
            json!({"timestamp":"2026-12-15T04:07:00Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_image","image_url":"data:image/png;base64,not-valid-base64"}]}}).to_string(),
            format!(r#"{{"payload":{{"type":"message","role":"assistant","content":[{{"type":"output_text","text":"Out of order keys"}}]}},"\u0074ype":"response_item","timestamp":"2026-12-15T04:08:00Z"}}"#),
        ],
    );

    // 6. Duplicate session_meta or subagent rejects identically.
    let id = Uuid::new_v4().to_string();
    assert_equivalent(
        "duplicate-session-meta",
        &id,
        &[
            json!({"type":"session_meta","payload":{"id":id}}).to_string(),
            json!({"timestamp":"2026-12-15T04:01:00Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Hi"}]}}).to_string(),
            json!({"type":"session_meta","payload":{"id":id}}).to_string(),
        ],
    );
}

#[test]
fn activity_paginated_codex_list_skips_projection_db_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let folder = root.join("sessions");
    std::fs::create_dir_all(&folder).unwrap();
    let id = Uuid::new_v4().to_string();
    let path = folder.join(format!("rollout-2026-{id}.jsonl"));
    let meta = json!({"ordinal":0,"type":"session_meta","payload":{"id":id,"history_mode":"paginated","cwd":"/fixture"}});
    let msg = json!({"ordinal":1,"timestamp":"2026-12-15T04:12:00Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Paginated prompt"}]}});
    std::fs::write(&path, format!("{meta}\n{msg}\n")).unwrap();

    // Seed state_5.sqlite marking this thread paginated, plus a thread_history_1.sqlite
    // with a non-empty -journal file so Database::open would fail if list_page touched it.
    let state = rusqlite::Connection::open(
        root.join(varyai_backend::codex_state_db::CODEX_STATE_DB_FILENAME),
    )
    .unwrap();
    state
        .execute_batch(
            "CREATE TABLE threads(id TEXT, history_mode TEXT, model_provider TEXT, title TEXT, model TEXT)",
        )
        .unwrap();
    state
        .execute(
            "INSERT INTO threads VALUES(?1, 'paginated', 'openai', 'Paginated title', 'gpt-5')",
            [&id],
        )
        .unwrap();
    std::fs::write(root.join("thread_history_1.sqlite"), b"not-a-sqlite-db").unwrap();
    std::fs::write(root.join("thread_history_1.sqlite-journal"), b"locked").unwrap();

    let page = list_page(
        Agent::Codex,
        0,
        &[(root, store(root).unwrap())],
        &trash::Index::new(),
        None,
    )
    .unwrap();
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].native_id, id);
    assert_eq!(page.rows[0].updated, 1_797_307_920);
}

#[test]
fn activity_index_cache_persists_opaque_entries_and_respects_racy_window() {
    let temp = tempfile::tempdir().unwrap();
    let cache_path = temp.path().join("session-history-index-cache.json");
    let now = std::time::SystemTime::now();
    assert!(index_cache::is_racy(now, now));
    assert!(!index_cache::is_racy(
        now - std::time::Duration::from_secs(10),
        now
    ));

    let fp = index_cache::ActivityFingerprint {
        files: vec![index_cache::FileStamp {
            len: 4096,
            mtime_secs: 1_797_307_200,
            mtime_nanos: 123,
        }],
        leaf_hash: None,
    };
    let opaque_key = digest(b"synthetic-session-key");
    let mut store = index_cache::CacheStore::default();
    let activity = index_cache::Activity {
        updated: Some(1_797_307_260),
        metadata_only: false,
    };
    store.put_activity(opaque_key.clone(), fp.clone(), activity);
    store.put_subagent(
        opaque_key.clone(),
        fp.files[0].clone(),
        index_cache::SubagentStatus::NotSubagent,
    );
    store.save_to(&cache_path);

    let raw = std::fs::read_to_string(&cache_path).unwrap();
    assert!(!raw.contains("synthetic-session-key"));
    assert!(raw.contains(&opaque_key));

    let reloaded = index_cache::CacheStore::load_from(&cache_path);
    assert_eq!(reloaded.get_activity(&opaque_key, &fp), Some(activity));
    assert_eq!(
        reloaded.get_subagent(&opaque_key, &fp.files[0]),
        Some(index_cache::SubagentStatus::NotSubagent)
    );

    let mut changed_fp = fp.clone();
    changed_fp.files[0].len = 8192;
    assert_eq!(reloaded.get_activity(&opaque_key, &changed_fp), None);
}

#[test]
fn activity_projection_verification_cache_reads_wal_and_invalidates_on_update() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let state_path = root.join(varyai_backend::codex_state_db::CODEX_STATE_DB_FILENAME);
    let state = rusqlite::Connection::open(&state_path).unwrap();
    state
        .execute_batch("CREATE TABLE threads(id TEXT, history_mode TEXT, model_provider TEXT)")
        .unwrap();
    let id = Uuid::new_v4().to_string();
    state
        .execute(
            "INSERT INTO threads VALUES(?1, 'paginated', 'openai')",
            [&id],
        )
        .unwrap();
    drop(state);

    let proj_path = root.join("thread_history_1.sqlite");
    let proj = rusqlite::Connection::open(&proj_path).unwrap();
    proj.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
         CREATE TABLE thread_history_projection_state(thread_id TEXT, next_rollout_ordinal INTEGER, next_rollout_byte_offset INTEGER);",
    )
    .unwrap();
    proj.execute(
        "INSERT INTO thread_history_projection_state VALUES(?1, 2, 128)",
        [&id],
    )
    .unwrap();
    drop(proj);

    // Backdate files beyond the 2-second racy window so the projection cache activates.
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    for suffix in ["", "-wal"] {
        let p = PathBuf::from(format!("{}{}", proj_path.display(), suffix));
        if p.exists() {
            std::fs::File::options()
                .write(true)
                .open(p)
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
    }

    let mut parsed = native::Parsed::empty(true, None);
    parsed.paginated = true;
    parsed.records = 2;
    assert!(publish::Verification::new(&root).verified(&id, &parsed, 128, 128));
    // Second call hits the cached projection map.
    assert!(publish::Verification::new(&root).verified(&id, &parsed, 128, 128));
    assert!(!publish::Verification::new(&root).verified(&id, &parsed, 999, 999));

    // Updating the WAL invalidates the cached projection immediately.
    let proj = rusqlite::Connection::open(&proj_path).unwrap();
    proj.execute(
        "UPDATE thread_history_projection_state SET next_rollout_ordinal = 5, next_rollout_byte_offset = 512 WHERE thread_id = ?1",
        [&id],
    )
    .unwrap();
    drop(proj);
    parsed.records = 5;
    assert!(publish::Verification::new(&root).verified(&id, &parsed, 512, 512));
}
