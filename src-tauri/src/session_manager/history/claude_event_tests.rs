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
