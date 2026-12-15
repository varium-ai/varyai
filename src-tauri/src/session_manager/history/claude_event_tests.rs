use super::*;

fn journal(extra: Vec<Value>) -> (String, Vec<u8>) {
    let id = "11111111-1111-4111-8111-111111111111".to_owned();
    let mut rows = vec![
        json!({"type":"user","uuid":"u","sessionId":id,"message":{"role":"user","content":"Question"}}),
    ];
    rows.extend(extra.into_iter().map(|mut row| {
        row["sessionId"] = json!(id);
        row
    }));
    (
        id,
        rows.into_iter()
            .map(|r| format!("{r}\n"))
            .collect::<String>()
            .into_bytes(),
    )
}

#[test]
fn claude_native_events_preserve_answers_and_retry_reason_without_extra_rounds() {
    let (id, bytes) = journal(vec![
        json!({"type":"assistant","uuid":"e","parentUuid":"u","isApiErrorMessage":true,"message":{"role":"assistant","content":[{"type":"text","text":"API Error: synthetic failure"}]}}),
        json!({"type":"system","subtype":"api_error","uuid":"r","parentUuid":"e","error":{"message":"Synthetic retry exhausted","status":503},"retryAttempt":2}),
        json!({"type":"user","uuid":"i","parentUuid":"r","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user for tool use]"}]}}),
        json!({"type":"assistant","uuid":"a","parentUuid":"i","message":{"role":"assistant","model":"<synthetic>","content":"Normal answer explaining API Error: examples"}}),
    ]);
    let parsed = decode(Agent::Claude, &id, &bytes, true).unwrap();
    assert!(parsed.complete);
    assert_eq!(parsed.turn_count(), Some(1));
    assert_eq!(
        parsed
            .turns
            .iter()
            .map(|t| t.role.as_str())
            .collect::<Vec<_>>(),
        ["user", "error", "error", "system", "assistant"]
    );
    assert_eq!(parsed.turns[2].text, "Synthetic retry exhausted");
    assert_eq!(
        parsed.turns[4].text,
        "Normal answer explaining API Error: examples"
    );
    let converted = encode(Agent::Codex, &id, "/fixture", "", &parsed.turns).unwrap();
    let converted = decode(Agent::Codex, &id, &converted, true).unwrap();
    assert_eq!(converted.turns.len(), 2);
    for tools in [false, true] {
        let exported = decode_with_export(Agent::Claude, &id, &bytes, true, Some(tools)).unwrap();
        assert!(exported
            .turns
            .iter()
            .any(|t| t.role == "error" && t.text == "Synthetic retry exhausted"));
    }
}

#[test]
fn claude_native_trailing_retry_is_visible_and_other_branches_are_not() {
    let (id, bytes) = journal(vec![
        json!({"type":"system","subtype":"api_error","uuid":"r","parentUuid":"u","error":{"message":"Synthetic unavailable"}}),
        json!({"type":"assistant","uuid":"side","parentUuid":"u","isSidechain":true,"isApiErrorMessage":true,"message":{"role":"assistant","content":"Other branch"}}),
    ]);
    let parsed = decode(Agent::Claude, &id, &bytes, true).unwrap();
    assert_eq!(parsed.turns.len(), 2);
    assert_eq!(parsed.turns[1].role, "error");
    assert_eq!(parsed.turns[1].text, "Synthetic unavailable");
}

#[test]
fn claude_native_malformed_errors_do_not_serialize_private_fields_or_guess_answers() {
    let (id, bytes) = journal(vec![
        json!({"type":"assistant","uuid":"a","parentUuid":"u","isApiErrorMessage":false,"error":"unrelated","message":{"role":"assistant","content":"[Request interrupted by user] quoted by assistant"}}),
        json!({"type":"user","uuid":"q","parentUuid":"a","message":{"role":"user","content":"[Request interrupted by user] explain this notice"}}),
        json!({"type":"system","subtype":"api_error","uuid":"r","parentUuid":"q","error":{"private_fixture":"not-a-display-field"}}),
    ]);
    let parsed = decode(Agent::Claude, &id, &bytes, true).unwrap();
    assert_eq!(parsed.turn_count(), Some(2));
    assert_eq!(parsed.turns[1].role, "assistant");
    assert_eq!(parsed.turns[2].role, "user");
    assert_eq!(parsed.turns[3].text, "API request failed.");
    let temp = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(temp.path(), &bytes).unwrap();
    let legacy = super::super::super::providers::claude::load_messages(temp.path()).unwrap();
    assert_eq!(
        legacy.iter().map(|m| m.role.as_str()).collect::<Vec<_>>(),
        ["user", "assistant", "user", "error"]
    );
    assert_eq!(legacy[3].content, "API request failed.");
}

#[test]
fn claude_native_classification_uses_explicit_markers_and_supported_text_only() {
    use super::super::super::providers::claude_events::event;
    for content in [
        json!("[Request interrupted by user]"),
        json!([{"type":"text","text":"[Request interrupted by user]"}]),
    ] {
        assert_eq!(
            event(&json!({"type":"user","message":{"content":content}}))
                .unwrap()
                .role,
            "system"
        );
    }
    for row in [
        json!({"type":"assistant","message":{"model":"<synthetic>","content":"API Error: quoted example"}}),
        json!({"type":"assistant","isApiErrorMessage":"true","message":{"content":"An answer"}}),
        json!({"type":"system","subtype":"unrecognized","error":{"message":"Unknown"}}),
        json!({"type":"user","message":{"content":[{"type":"text","text":"[Request interrupted by user]"},{"type":"tool_result","content":"output"}]}}),
    ] {
        assert!(event(&row).is_none());
    }
    let malformed = event(&json!({"type":"assistant","isApiErrorMessage":true,"message":{"content":[{"type":"tool_use","input":{"synthetic_private":"not-a-display-field"}}]}})).unwrap();
    assert_eq!(malformed.text, "API request failed.");
}

#[test]
fn claude_native_export_labels_runtime_events_and_preserves_the_reason() {
    let (id, bytes) = journal(vec![
        json!({"type":"assistant","uuid":"e","parentUuid":"u","isApiErrorMessage":true,"message":{"role":"assistant","content":"Synthetic retry exhausted"}}),
        json!({"type":"user","uuid":"i","parentUuid":"e","message":{"role":"user","content":"[Request interrupted by user]"}}),
    ]);
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("projects/fixture");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(format!("{id}.jsonl")), &bytes).unwrap();
    let home = store(temp.path()).unwrap();
    let (files, _) = walk(&home, Agent::Claude, temp.path()).unwrap();
    let revision = digest(&bytes);
    for tools in [false, true] {
        let doc = export::markdown(
            temp.path(),
            Agent::Claude,
            &files[0],
            &revision,
            tools,
            &crate::proxy::security::SecurityRuntimeConfig::default(),
        )
        .unwrap();
        assert!(doc.text.contains("## API error"));
        assert!(doc.text.contains("Synthetic retry exhausted"));
        assert!(doc.text.contains("## Runtime notice"));
        assert!(!doc.text.contains("## Assistant"));
    }
}

#[test]
fn claude_native_split_assistant_message_keeps_text_bypassed_by_tool_result_parent() {
    let (id, bytes) = journal(vec![
        json!({"type":"assistant","uuid":"call","parentUuid":"u","message":{"id":"message-1","role":"assistant","content":[{"type":"tool_use","id":"tool-1","name":"Read","input":{"file_path":"/fixture"}}]}}),
        json!({"type":"assistant","uuid":"thinking","parentUuid":"call","message":{"id":"message-1","role":"assistant","content":[{"type":"thinking","thinking":"Synthetic hidden reasoning"}]}}),
        json!({"type":"assistant","uuid":"text","parentUuid":"thinking","message":{"id":"message-1","role":"assistant","content":[{"type":"text","text":"Synthetic progress before result"}]}}),
        json!({"type":"attachment","uuid":"attachment","parentUuid":"text"}),
        json!({"type":"user","uuid":"result","parentUuid":"call","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"tool-1","content":"Synthetic result"}]}}),
        json!({"type":"assistant","uuid":"answer","parentUuid":"result","message":{"id":"message-2","role":"assistant","content":"Synthetic final answer"}}),
        json!({"type":"user","uuid":"next","parentUuid":"answer","message":{"role":"user","content":"Synthetic follow-up"}}),
    ]);
    let parsed = decode(Agent::Claude, &id, &bytes, true).unwrap();
    assert!(parsed.complete);
    assert_eq!(parsed.turn_count(), Some(2));
    let texts = parsed
        .turns
        .iter()
        .map(|turn| turn.text.as_str())
        .collect::<Vec<_>>();
    assert_eq!(texts.len(), 6);
    assert_eq!(texts[2], "Synthetic progress before result");
    assert_eq!(texts[4], "Synthetic final answer");
    assert_eq!(texts[5], "Synthetic follow-up");
    assert!(!texts
        .iter()
        .any(|text| text.contains("Synthetic hidden reasoning")));
    for tools in [false, true] {
        let exported = decode_with_export(Agent::Claude, &id, &bytes, true, Some(tools)).unwrap();
        assert!(exported
            .turns
            .iter()
            .any(|turn| turn.text == "Synthetic progress before result"));
        assert!(!exported
            .turns
            .iter()
            .any(|turn| turn.text.contains("Synthetic hidden reasoning")));
    }
    let copied = encode(Agent::Codex, &id, "/fixture", "", &parsed.turns).unwrap();
    let copied = decode(Agent::Codex, &id, &copied, true).unwrap();
    assert!(copied
        .turns
        .iter()
        .any(|turn| turn.text == "Synthetic progress before result"));
}

#[test]
fn claude_native_split_message_does_not_restore_unrelated_or_untrusted_branches() {
    let (id, bytes) = journal(vec![
        json!({"type":"assistant","uuid":"abandoned","parentUuid":"u","message":{"id":"other-message","role":"assistant","content":"Synthetic abandoned branch"}}),
        json!({"type":"assistant","uuid":"call","parentUuid":"u","message":{"id":"message-1","role":"assistant","content":"Synthetic active answer"}}),
        json!({"type":"assistant","uuid":"supplement","parentUuid":"call","message":{"id":"message-1","role":"assistant","content":"Synthetic active supplement"}}),
        json!({"type":"assistant","uuid":"other","parentUuid":"call","message":{"id":"other-message","role":"assistant","content":"Synthetic different message"}}),
        json!({"type":"assistant","uuid":"unconnected","parentUuid":"abandoned","message":{"id":"message-1","role":"assistant","content":"Synthetic disconnected collision"}}),
        json!({"type":"assistant","uuid":"side","parentUuid":"call","isSidechain":true,"message":{"id":"message-1","role":"assistant","content":"Synthetic sidechain"}}),
        json!({"type":"assistant","uuid":"meta","parentUuid":"call","isMeta":true,"message":{"id":"message-1","role":"assistant","content":"Synthetic metadata"}}),
        json!({"type":"assistant","uuid":"bad-role","parentUuid":"call","message":{"id":"message-1","role":"user","content":"Synthetic malformed role"}}),
        json!({"type":"user","uuid":"next","parentUuid":"call","message":{"role":"user","content":"Synthetic follow-up"}}),
    ]);
    let parsed = decode(Agent::Claude, &id, &bytes, true).unwrap();
    assert_eq!(
        parsed
            .turns
            .iter()
            .map(|turn| turn.text.as_str())
            .collect::<Vec<_>>(),
        [
            "Question",
            "Synthetic active answer",
            "Synthetic active supplement",
            "Synthetic follow-up"
        ]
    );
}

#[test]
fn claude_native_missing_message_identity_does_not_merge_sibling_answers() {
    for message_id in [
        Value::Null,
        json!(""),
        json!(4),
        json!({"synthetic":"unsupported"}),
    ] {
        let (id, bytes) = journal(vec![
            json!({"type":"assistant","uuid":"answer","parentUuid":"u","message":{"id":message_id,"role":"assistant","content":"Synthetic active answer"}}),
            json!({"type":"assistant","uuid":"sibling","parentUuid":"answer","message":{"id":message_id,"role":"assistant","content":"Synthetic unverified sibling"}}),
            json!({"type":"user","uuid":"next","parentUuid":"answer","message":{"role":"user","content":"Synthetic follow-up"}}),
        ]);
        let parsed = decode(Agent::Claude, &id, &bytes, true).unwrap();
        assert_eq!(parsed.turns.len(), 3);
        assert!(!parsed
            .turns
            .iter()
            .any(|turn| turn.text == "Synthetic unverified sibling"));
    }
}

#[test]
fn claude_native_split_message_stream_preserves_source_bytes_and_revision() {
    let (id, bytes) = journal(vec![
        json!({"type":"assistant","uuid":"answer","parentUuid":"u","message":{"id":"message-1","role":"assistant","content":"Synthetic first fragment"}}),
        json!({"type":"assistant","uuid":"supplement","parentUuid":"answer","message":{"id":"message-1","role":"assistant","content":"Synthetic second fragment"}}),
        json!({"type":"user","uuid":"next","parentUuid":"answer","message":{"role":"user","content":"Synthetic follow-up"}}),
    ]);
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("projects/fixture");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join(format!("{id}.jsonl"));
    std::fs::write(&path, &bytes).unwrap();
    let home = store(temp.path()).unwrap();
    let (files, _) = walk(&home, Agent::Claude, temp.path()).unwrap();
    let (parsed, revision) =
        load_snapshot(Agent::Claude, temp.path(), &home, &files[0], None).unwrap();
    assert!(parsed.complete);
    assert_eq!(revision, digest(&bytes));
    assert_eq!(parsed.turns.len(), 4);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    for tools in [false, true] {
        let exported = export::markdown(
            temp.path(),
            Agent::Claude,
            &files[0],
            &revision,
            tools,
            &crate::proxy::security::SecurityRuntimeConfig::default(),
        )
        .unwrap();
        assert!(exported.text.contains("Synthetic second fragment"));
    }
}

#[test]
fn claude_native_preserves_ordinary_user_messages_across_formats_and_split_replies() {
    let (id, bytes) = (
        "22222222-2222-4222-8222-222222222222".to_owned(),
        vec![
            json!({"type":"file-history-snapshot","messageId":"snap-1","snapshot":{},"isSnapshotUpdate":false}),
            json!({"type":"queue-operation","operation":"enqueue","sessionId":"22222222-2222-4222-8222-222222222222","content":"Synthetic first prompt"}),
            json!({"type":"queue-operation","operation":"dequeue","sessionId":"22222222-2222-4222-8222-222222222222"}),
            json!({"type":"user","uuid":"caveat","parentUuid":null,"isMeta":true,"sessionId":"22222222-2222-4222-8222-222222222222","cwd":"/fixture","message":{"role":"user","content":"<local-command-caveat>Caveat</local-command-caveat>"}}),
            json!({"type":"user","uuid":"cmd","parentUuid":"caveat","sessionId":"22222222-2222-4222-8222-222222222222","cwd":"/fixture","message":{"role":"user","content":"<command-name>/clear</command-name>\n<command-message>clear</command-message>"}}),
            json!({"type":"user","uuid":"stdout","parentUuid":"cmd","sessionId":"22222222-2222-4222-8222-222222222222","cwd":"/fixture","message":{"role":"user","content":"<local-command-stdout></local-command-stdout>"}}),
            json!({"type":"attachment","uuid":"att-0","parentUuid":"stdout","sessionId":"22222222-2222-4222-8222-222222222222"}),
            json!({"type":"user","uuid":"u1","parentUuid":"att-0","sessionId":"22222222-2222-4222-8222-222222222222","cwd":"/fixture","message":{"role":"user","content":"Synthetic first prompt"}}),
            json!({"type":"attachment","uuid":"att-1","parentUuid":"u1","sessionId":"22222222-2222-4222-8222-222222222222"}),
            json!({"type":"assistant","uuid":"call-1","parentUuid":"att-1","sessionId":"22222222-2222-4222-8222-222222222222","message":{"id":"message-1","role":"assistant","content":[{"type":"tool_use","id":"tool-1","name":"Read","input":{"file_path":"/fixture"}}]}}),
            json!({"type":"assistant","uuid":"think-1","parentUuid":"call-1","sessionId":"22222222-2222-4222-8222-222222222222","message":{"id":"message-1","role":"assistant","content":[{"type":"thinking","thinking":"Synthetic hidden thinking"}]}}),
            json!({"type":"assistant","uuid":"text-1","parentUuid":"think-1","sessionId":"22222222-2222-4222-8222-222222222222","message":{"id":"message-1","role":"assistant","content":[{"type":"text","text":"Synthetic progress before result"}]}}),
            json!({"type":"attachment","uuid":"att-2","parentUuid":"text-1","sessionId":"22222222-2222-4222-8222-222222222222"}),
            json!({"type":"user","uuid":"res-1","parentUuid":"call-1","sessionId":"22222222-2222-4222-8222-222222222222","toolUseResult":{"type":"text"},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"tool-1","content":"Synthetic tool output"}]}}),
            json!({"type":"attachment","uuid":"att-3","parentUuid":"res-1","sessionId":"22222222-2222-4222-8222-222222222222"}),
            json!({"type":"user","uuid":"u2","parentUuid":"att-3","sessionId":"22222222-2222-4222-8222-222222222222","message":{"role":"user","content":[{"type":"text","text":"Synthetic block prompt"}]}}),
            json!({"type":"assistant","uuid":"call-2","parentUuid":"u2","sessionId":"22222222-2222-4222-8222-222222222222","message":{"id":"message-2","role":"assistant","content":[{"type":"tool_use","id":"tool-2","name":"Read","input":{"file_path":"/fixture"}}]}}),
            json!({"type":"user","uuid":"u3","parentUuid":"call-2","sessionId":"22222222-2222-4222-8222-222222222222","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"tool-2","content":"Synthetic second output"},{"type":"text","text":"Synthetic follow-up with tool result"}]}}),
            json!({"type":"user","uuid":"u4","parentUuid":"u3","sessionId":"22222222-2222-4222-8222-222222222222","message":{"role":"user","content":[{"type":"text","text":"<system-reminder>Synthetic hidden reminder</system-reminder>"},{"type":"text","text":"Synthetic prompt after reminder"}]}}),
            json!({"type":"user","uuid":"interrupt","parentUuid":"u4","sessionId":"22222222-2222-4222-8222-222222222222","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user]"}]}}),
        ]
        .into_iter()
        .map(|row| format!("{row}\n"))
        .collect::<String>()
        .into_bytes(),
    );

    let parsed = decode(Agent::Claude, &id, &bytes, true).unwrap();
    assert!(parsed.complete);
    assert_eq!(parsed.turn_count(), Some(4));
    assert_eq!(parsed.title.as_deref(), Some("Synthetic first prompt"));
    let user_texts: Vec<&str> = parsed
        .turns
        .iter()
        .filter(|turn| turn.role == "user")
        .map(|turn| turn.text.as_str())
        .collect();
    assert_eq!(
        user_texts,
        [
            "Synthetic first prompt",
            "Synthetic block prompt",
            "Synthetic follow-up with tool result",
            "Synthetic prompt after reminder",
        ]
    );
    assert!(parsed
        .turns
        .iter()
        .any(|turn| turn.role == "assistant" && turn.text == "Synthetic progress before result"));
    assert!(parsed
        .turns
        .iter()
        .any(|turn| turn.role == "system" && turn.text == "[Request interrupted by user]"));
    for hidden in [
        "Caveat",
        "/clear",
        "Synthetic hidden thinking",
        "Synthetic hidden reminder",
    ] {
        assert!(!parsed.turns.iter().any(|turn| turn.text.contains(hidden)));
    }

    for tools in [false, true] {
        let exported = decode_with_export(Agent::Claude, &id, &bytes, true, Some(tools)).unwrap();
        let exported_users: Vec<&str> = exported
            .turns
            .iter()
            .filter(|turn| turn.role == "user")
            .map(|turn| turn.text.as_str())
            .collect();
        assert_eq!(exported_users, user_texts);
        assert!(exported.turns.iter().any(
            |turn| turn.role == "assistant" && turn.text == "Synthetic progress before result"
        ));
    }

    let copied = encode(Agent::Codex, &id, "/fixture", "", &parsed.turns).unwrap();
    let copied = decode(Agent::Codex, &id, &copied, true).unwrap();
    let copied_users: Vec<&str> = copied
        .turns
        .iter()
        .filter(|turn| turn.role == "user")
        .map(|turn| turn.text.as_str())
        .collect();
    assert_eq!(copied_users, user_texts);
    assert!(copied
        .turns
        .iter()
        .any(|turn| turn.role == "assistant" && turn.text == "Synthetic progress before result"));

    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("projects/fixture");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(format!("{id}.jsonl")), &bytes).unwrap();
    let home = store(temp.path()).unwrap();
    let roots = [(temp.path(), home)];
    let page = list_page(Agent::Claude, 0, &roots, &trash::Index::new(), None).unwrap();
    assert_eq!(page.rows.len(), 1);
    assert_eq!(
        page.rows[0].title.as_deref(),
        Some("Synthetic first prompt")
    );
    for needle in ["synthetic block prompt", "synthetic progress before result"] {
        let search = HistorySearch {
            text: needle.into(),
            project: None,
        };
        let found = list_page(
            Agent::Claude,
            0,
            &roots,
            &trash::Index::new(),
            Some(&search),
        )
        .unwrap();
        assert_eq!(found.rows.len(), 1);
    }
}

#[test]
#[ignore = "requires explicit read-only local Claude history consent"]
fn claude_native_split_message_read_only_acceptance_without_content() {
    let root = PathBuf::from(std::env::var_os("VARY_TEST_CLAUDE_SPLIT_HISTORY").unwrap());
    let mut journals = 0;
    let mut checked = 0;
    let mut checked_users = 0;
    for project in std::fs::read_dir(root.join("projects")).unwrap().flatten() {
        if !project.file_type().unwrap().is_dir() {
            continue;
        }
        for file in std::fs::read_dir(project.path()).unwrap().flatten() {
            let path = file.path();
            if path
                .extension()
                .is_none_or(|extension| extension != "jsonl")
                || file.metadata().unwrap().len() > 32 * 1024 * 1024
            {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            let bytes = std::fs::read(&path).unwrap();
            journals += 1;
            let rows = bytes
                .split(|byte| *byte == b'\n')
                .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
                .collect::<Vec<_>>();
            let nodes = rows
                .iter()
                .filter_map(|row| row["uuid"].as_str().map(|key| (key, row)))
                .collect::<HashMap<_, _>>();
            let Some(mut leaf) = rows
                .iter()
                .rev()
                .find(|row| {
                    row["isSidechain"] != true
                        && matches!(row["type"].as_str(), Some("user" | "assistant"))
                })
                .and_then(|row| row["uuid"].as_str())
            else {
                assert!(
                    std::fs::read(&path).unwrap() == bytes,
                    "Native source changed during read-only check"
                );
                continue;
            };
            let mut active = HashSet::new();
            while active.insert(leaf) {
                let Some(node) = nodes.get(leaf) else {
                    break;
                };
                if node["subtype"] == "compact_boundary" {
                    break;
                }
                let Some(parent) = node["parentUuid"].as_str() else {
                    break;
                };
                leaf = parent;
            }
            let expected = rows
                .iter()
                .filter(|row| {
                    row["type"] == "assistant"
                        && row["isSidechain"] != true
                        && row["isMeta"] != true
                        && row["message"]["role"] == "assistant"
                        && row["uuid"]
                            .as_str()
                            .is_some_and(|key| !active.contains(key))
                        && row["message"]["id"].as_str().is_some_and(|message| {
                            !message.is_empty()
                                && rows.iter().any(|anchor| {
                                    anchor["uuid"]
                                        .as_str()
                                        .is_some_and(|key| active.contains(key))
                                        && anchor["message"]["id"] == message
                                })
                        })
                })
                .flat_map(|row| {
                    row["message"]["content"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|block| block["type"] == "text")
                        .filter_map(|block| block["text"].as_str())
                })
                .filter(|text| !text.trim().is_empty())
                .collect::<Vec<_>>();
            let expected_users = rows
                .iter()
                .filter(|row| {
                    row["type"] == "user"
                        && row["isSidechain"] != true
                        && row["isMeta"] != true
                        && row["message"]["role"] == "user"
                        && row["uuid"].as_str().is_some_and(|key| active.contains(key))
                        && super::super::super::providers::claude_events::event(row).is_none()
                })
                .flat_map(|row| {
                    let content = &row["message"]["content"];
                    content
                        .as_str()
                        .into_iter()
                        .chain(
                            content
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter(|block| block["type"] == "text")
                                .filter_map(|block| block["text"].as_str()),
                        )
                        .filter(|text| !runtime_text(text) && !text.trim().is_empty())
                })
                .collect::<Vec<_>>();
            if expected.is_empty() && expected_users.is_empty() {
                assert!(
                    std::fs::read(&path).unwrap() == bytes,
                    "Native source changed during read-only check"
                );
                continue;
            }
            let parsed = decode(Agent::Claude, id, &bytes, true).unwrap();
            for text in expected {
                assert!(
                    parsed
                        .turns
                        .iter()
                        .any(|turn| turn.role == "assistant" && turn.text.contains(text)),
                    "A selected native assistant text fragment was omitted"
                );
                checked += 1;
            }
            for text in expected_users {
                assert!(
                    parsed
                        .turns
                        .iter()
                        .any(|turn| turn.role == "user" && turn.text.contains(text)),
                    "An ordinary native user message was omitted"
                );
                checked_users += 1;
            }
            assert!(
                std::fs::read(&path).unwrap() == bytes,
                "Native source changed during read-only check"
            );
        }
    }
    assert!(checked > 0, "No native split text fixture was available");
    assert!(
        checked_users > 0,
        "No native ordinary user fixture was available"
    );
    if let Ok(expected) = std::env::var("VARY_TEST_CLAUDE_SPLIT_EXPECTED_JOURNALS") {
        assert_eq!(journals, expected.parse::<usize>().unwrap());
    }
    eprintln!(
        "Verified {journals} read-only native journals, {checked} split assistant text fragments and {checked_users} ordinary user messages without reporting content"
    );
}
