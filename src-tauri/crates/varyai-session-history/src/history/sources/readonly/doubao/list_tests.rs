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
    let mut payload = vec![1, 255, 21, 254];
    payload.extend([0; 12]);
    payload.extend([255, 15]);
    value(&doc, &mut payload);
    let mut batch = 1_u64.to_le_bytes().to_vec();
    batch.extend(2_u32.to_le_bytes());
    for (key, body) in [
        (vec![0, 1, 0, 0, 50, 2, 0], store),
        (vec![0, 1, 2, 1, 0], payload),
    ] {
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
