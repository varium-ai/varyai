use super::*;
use serde_json::json;

fn varint(mut n: usize, bytes: &mut Vec<u8>) {
    while n >= 128 {
        bytes.push(n as u8 | 128);
        n >>= 7;
    }
    bytes.push(n as u8);
}
fn string(text: &str, bytes: &mut Vec<u8>) {
    bytes.push(b'"');
    varint(text.len(), bytes);
    bytes.extend(text.as_bytes());
}
fn value(row: &Value, bytes: &mut Vec<u8>) {
    match row {
        Value::Null => bytes.push(b'0'),
        Value::String(text) => string(text, bytes),
        Value::Bool(flag) => bytes.push(if *flag { b'T' } else { b'F' }),
        Value::Array(rows) => {
            bytes.push(b'A');
            varint(rows.len(), bytes);
            for row in rows {
                value(row, bytes);
            }
            bytes.extend([b'$', 0]);
            varint(rows.len(), bytes);
        }
        Value::Object(fields) => {
            bytes.push(b'o');
            for (key, row) in fields {
                string(key, bytes);
                value(row, bytes);
            }
            bytes.push(b'{');
            varint(fields.len(), bytes);
        }
        _ => panic!("unsupported synthetic catalog field"),
    }
}
fn physical(data: &[u8]) -> Vec<u8> {
    let crc = crc32c::crc32c_append(crc32c::crc32c(&[1]), data)
        .rotate_right(15)
        .wrapping_add(0xa282ead8);
    [
        crc.to_le_bytes().as_slice(),
        &(data.len() as u16).to_le_bytes(),
        &[1],
        data,
    ]
    .concat()
}
fn write_catalog(root: &Path, profile: &str, doc: Value) {
    write_catalogs(root, profile, &[doc]);
}
fn write_catalogs(root: &Path, profile: &str, docs: &[Value]) {
    let folder = root.join(profile).join(catalog::DATABASE);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("CURRENT"), "MANIFEST-000001\n").unwrap();
    std::fs::write(
        folder.join("MANIFEST-000001"),
        physical(&[
            1, 8, b'i', b'd', b'b', b'_', b'c', b'm', b'p', b'1', 2, 0, 3, 2, 4, 0,
        ]),
    )
    .unwrap();
    let store: Vec<_> = "conversationListDataSnapshots"
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .collect();
    let mut batch = 1_u64.to_le_bytes().to_vec();
    batch.extend((docs.len() as u32 + 1).to_le_bytes());
    let mut records = vec![(vec![0, 1, 0, 0, 50, 2, 0], store)];
    for (i, doc) in docs.iter().enumerate() {
        let mut payload = vec![1, 255, 21, 254];
        payload.extend([0; 12]);
        payload.extend([255, 15]);
        value(doc, &mut payload);
        records.push((vec![0, 1, 2, 1, i as u8], payload));
    }
    for (key, body) in records {
        batch.push(1);
        varint(key.len(), &mut batch);
        batch.extend(key);
        varint(body.len(), &mut batch);
        batch.extend(body);
    }
    std::fs::write(folder.join("000003.log"), physical(&batch)).unwrap();
}
fn doc(more: Option<bool>) -> Value {
    let mut row = json!({"schema":"conversation-list-data-overall-v2","uid":"fixture-owner","data":{"conversations":[{"conversation_id":"100","name":"Cached conversation"},{"conversation_id":"200","conversation_status":"8"}]}});
    if let Some(more) = more {
        row["data"]["hasMore"] = json!(more);
    }
    row
}
#[test]
fn history_owner_does_not_require_supported_sidebar_body() {
    let root = tempfile::tempdir().unwrap();
    for body in [
        json!({"conversations": "new-format"}),
        json!({"future": []}),
    ] {
        write_catalog(
            root.path(),
            "Default",
            json!({
                "schema":"conversation-list-data-overall-v2",
                "uid":"fixture-owner", "data":body
            }),
        );
        let path = root.path().join("Default/.doubaowork/agent_mode/workspace/.sessions/100/agents/m_fixture/system/trajectory.jsonl");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, br#"{"role":"user","content":"Synthetic question"}"#).unwrap();
        let home = store(root.path()).unwrap();
        let (rows, partial) = super::super::entries(Agent::DoubaoWork, root.path(), &home).unwrap();
        assert!(partial);
        assert_eq!(rows.len(), 1);
        assert_eq!(account_owner(&home, &rows[0]), Ok("fixture-owner".into()));
        let mut budget = MAX_DISCOVERY_BYTES;
        assert!(catalog::read(&home, Path::new("Default"), &mut budget).is_err());
    }
}

#[test]
fn history_owner_rejects_absent_or_invalid_snapshot_identity() {
    let root = tempfile::tempdir().unwrap();
    for identity in [json!(null), json!(""), json!([])] {
        write_catalog(
            root.path(),
            "Default",
            json!({
                "schema":"conversation-list-data-overall-v2", "uid":identity,
                "data":{"conversations": []}
            }),
        );
        let home = store(root.path()).unwrap();
        let file = entry(Agent::DoubaoWork, root.path(), "100".into(), PathBuf::from("Default/.doubaowork/agent_mode/workspace/.sessions/100/agents/m_fixture/system/trajectory.jsonl"), 0);
        assert!(account_owner(&home, &file).is_err());
    }
}

#[test]
fn stale_secondary_row_from_previous_account_is_ignored_while_newer_conflict_is_rejected() {
    let root = tempfile::tempdir().unwrap();
    // Simulate an account switch: seq=0 is a stale non-device snapshot from the previous account,
    // while seq=1 is the newer overall-v2 snapshot from the active account.
    write_catalogs(
        root.path(),
        "Default",
        &[
            json!({
                "schema": "conversation-list-data-non-device-v1",
                "uid": "previous-owner",
                "data": {"conversations": [{"conversation_id": "999", "name": "Stale previous"}]}
            }),
            json!({
                "schema": "conversation-list-data-overall-v2",
                "uid": "active-owner",
                "data": {
                    "conversations": [{"conversation_id": "100", "name": "Active title"}],
                    "hasMore": false
                }
            }),
        ],
    );
    let home = store(root.path()).unwrap();
    let path = root.path().join("Default/.doubaowork/agent_mode/workspace/.sessions/100/agents/m_fixture/system/trajectory.jsonl");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, br#"{"role":"user","content":"Hello"}"#).unwrap();

    let (rows, partial) = super::super::entries(Agent::DoubaoWork, root.path(), &home).unwrap();
    assert!(!partial);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "100");
    assert_eq!(
        rows[0].summary.as_ref().and_then(|s| s.0.as_deref()),
        Some("Active title")
    );
    assert_eq!(account_owner(&home, &rows[0]), Ok("active-owner".into()));
    assert!(rows.iter().all(|row| row.id != "999"));

    // A stale row with an invalid/empty uid still fails envelope validation.
    write_catalogs(
        root.path(),
        "Default",
        &[
            json!({
                "schema": "conversation-list-data-non-device-v1",
                "uid": "",
                "data": {"conversations": []}
            }),
            doc(Some(false)),
        ],
    );
    let file = entry(Agent::DoubaoWork, root.path(), "100".into(), PathBuf::from("Default/.doubaowork/agent_mode/workspace/.sessions/100/agents/m_fixture/system/trajectory.jsonl"), 0);
    assert!(account_owner(&home, &file).is_err());

    // Without overall-v2, conflicting uids remain rejected.
    write_catalogs(
        root.path(),
        "Default",
        &[
            json!({
                "schema": "conversation-list-data-non-device-v1",
                "uid": "previous-owner",
                "data": {"conversations": []}
            }),
            json!({
                "schema": "conversation-list-data-non-project-v2",
                "uid": "active-owner",
                "data": {"conversations": []}
            }),
        ],
    );
    assert!(account_owner(&home, &file).is_err());
    let mut budget = MAX_DISCOVERY_BYTES;
    assert!(catalog::read(&home, Path::new("Default"), &mut budget).is_err());
}

#[test]
fn history_owner_rejects_conflicting_live_owners_and_missing_envelopes() {
    let root = tempfile::tempdir().unwrap();
    for docs in [
        vec![],
        vec![json!({"uid":"fixture-owner", "data":{}})],
        vec![json!({"schema":"fixture", "uid":"fixture-owner"})],
        vec![
            doc(Some(false)),
            json!({"schema":"future-sidebar-v1", "uid":"another-owner", "data":{}}),
        ],
    ] {
        write_catalogs(root.path(), "Default", &docs);
        let home = store(root.path()).unwrap();
        let file = entry(Agent::DoubaoWork, root.path(), "100".into(), PathBuf::from("Default/.doubaowork/agent_mode/workspace/.sessions/100/agents/m_fixture/system/trajectory.jsonl"), 0);
        assert!(account_owner(&home, &file).is_err());
    }
}
#[test]
fn incomplete_account_catalog_is_reported_without_inventing_or_hiding_cached_sessions() {
    for (more, partial) in [(Some(true), true), (Some(false), false), (None, true)] {
        let root = tempfile::tempdir().unwrap();
        write_catalog(root.path(), "Default", doc(more));
        for id in ["200", "300"] {
            let path = root.path().join(format!("Default/.doubaowork/agent_mode/workspace/.sessions/{id}/agents/m_fixture/system/trajectory.jsonl"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, r#"{"role":"user","content":"Saved local question"}"#).unwrap();
        }
        let home = store(root.path()).unwrap();
        let (rows, incomplete) =
            super::super::entries(Agent::DoubaoWork, root.path(), &home).unwrap();
        assert_eq!(incomplete, partial, "hasMore={more:?}");
        let mut ids: Vec<_> = rows.iter().map(|row| row.id.as_str()).collect();
        ids.sort();
        assert_eq!(
            ids,
            if partial {
                vec!["100", "300"]
            } else {
                vec!["100"]
            }
        );
        assert_eq!(
            account_owner(&home, rows.iter().find(|row| row.id == "100").unwrap()).unwrap(),
            "fixture-owner"
        );
        assert!(
            rows.iter().all(|row| row.id != "200"),
            "archived session stays excluded"
        );
    }
}
#[test]
fn incomplete_profile_keeps_other_profiles_and_empty_catalog_uncertainty_explicit() {
    let root = tempfile::tempdir().unwrap();
    let mut first = doc(Some(true));
    first["data"]["conversations"] = json!([]);
    write_catalog(root.path(), "Default", first);
    let mut second = doc(Some(false));
    second["uid"] = json!("second-owner");
    write_catalog(root.path(), "Profile 2", second);
    let home = store(root.path()).unwrap();
    let (rows, partial) = super::super::entries(Agent::DoubaoWork, root.path(), &home).unwrap();
    assert!(
        partial,
        "an empty first page is not a complete account history"
    );
    assert_eq!(rows.len(), 1);
    assert!(rows[0].path.starts_with("Profile 2"));
    assert_eq!(account_owner(&home, &rows[0]).unwrap(), "second-owner");
}

#[test]
fn local_image_replies_require_matching_successful_generation_results() {
    let url =
        "https://p26-flow-imagex-sign.byteimg.com/fixture?x-expires=4102444800&x-signature=fixture";
    let request = json!({"role":"user","content":"Synthetic image request"});
    let call = json!({"role":"assistant","content":null,"tool_calls":[{"type":"function","id":"generate","function":{"name":"image_gen","arguments":{"request_list":[{"prompt":"Synthetic private tool input"}]}}}]});
    let result = json!({"role":"tool","tool_call_id":"generate","image_link_list":[url],"content":"Synthetic private tool output"});
    let parse = |rows: &[Value]| {
        let journal = rows
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        super::dialogue(journal.as_bytes(), true, false).unwrap()
    };
    let parsed = parse(&[request.clone(), call.clone(), result.clone()]);
    assert_eq!(parsed.turns.len(), 2);
    assert_eq!(parsed.turns[1].role, "assistant");
    assert!(parsed.turns[1].text.is_empty());
    assert_eq!(parsed.turns[1].attachments.len(), 1);
    for rows in [
        vec![request.clone(), result.clone()],
        vec![
            request.clone(),
            call.clone(),
            request.clone(),
            result.clone(),
        ],
        vec![
            request.clone(),
            call.clone(),
            json!({"role":"tool","tool_call_id":"generate","is_error":true,"image_link_list":[url]}),
        ],
        vec![
            request,
            call,
            json!({"role":"tool","tool_call_id":"generate","image_link_list":["https://fixture.invalid/image"]}),
        ],
    ] {
        assert!(parse(&rows)
            .turns
            .iter()
            .all(|turn| turn.attachments.is_empty()));
    }
}

#[test]
fn history_media_doubao_local_journal_includes_visible_image_parts() {
    let png = "data:image/png;base64,iVBORw0KGgo=";
    let line=serde_json::json!({"role":"user","content":[{"type":"text","text":"visible"},{"type":"image_url","image_url":{"url":png}}]}).to_string();
    let parsed = super::dialogue(line.as_bytes(), true, false).unwrap();
    assert_eq!(parsed.turns.len(), 1);
    assert_eq!(parsed.turns[0].text, "visible");
    assert_eq!(parsed.turns[0].images, [png]);
}
