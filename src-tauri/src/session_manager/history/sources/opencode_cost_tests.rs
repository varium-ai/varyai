use super::*;
use rusqlite::params;

#[test]
fn native_cost_survives_large_assistant_documents_in_every_sqlite_layout() {
    for layout in ["v1", "v2", "desktop"] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let db = Connection::open(root.join("opencode.db")).unwrap();
        let sid = "ses_cost_fixture";
        let header = if layout == "v2" {
            "session_v2"
        } else {
            "session"
        };
        db.execute_batch(&format!("CREATE TABLE {header}(id TEXT PRIMARY KEY,title TEXT,directory TEXT,time_created INTEGER,time_updated INTEGER);")).unwrap();
        db.execute(
            &format!("INSERT INTO {header} VALUES(?,'Saved title','/fixture',1,2)"),
            [sid],
        )
        .unwrap();
        if layout == "v1" {
            db.execute_batch("CREATE TABLE message(id TEXT PRIMARY KEY,session_id TEXT,time_created INTEGER,data TEXT);").unwrap();
        } else {
            db.execute_batch(&format!("CREATE TABLE session_message(id TEXT PRIMARY KEY,session_id TEXT REFERENCES {header}(id),type TEXT,seq INTEGER,time_created INTEGER,data TEXT);")).unwrap();
        }
        for (seq, cost, text) in [
            (1, json!(0.125), "x".repeat(HEAD + 4096)),
            (2, json!(0.25), "small".into()),
        ] {
            let document = if layout == "v1" {
                json!({"role":"assistant","modelID":"fixture-unpriced","cost":cost,"content":text})
            } else {
                json!({"model":{"modelID":"fixture-unpriced"},"cost":cost,"content":[{"type":"text","text":text}]})
            };
            if layout == "v1" {
                db.execute(
                    "INSERT INTO message VALUES(?,?,?,?)",
                    params![format!("msg_{seq}"), sid, seq, document.to_string()],
                )
                .unwrap();
            } else {
                db.execute(
                    "INSERT INTO session_message VALUES(?,?,'assistant',?,?,?)",
                    params![format!("msg_{seq}"), sid, seq, seq, document.to_string()],
                )
                .unwrap();
            }
        }
        let home = store(root).unwrap();
        let file = entries(Agent::Opencode, root, &home)
            .unwrap()
            .0
            .pop()
            .unwrap();
        let (model, cost, _) = card_metadata(root, &home, &file, false).unwrap();
        assert_eq!(model.as_deref(), Some("fixture-unpriced"));
        assert_eq!(
            cost.as_deref(),
            Some("0.375"),
            "native bill must include the long reply in {layout}"
        );
        let card = super::super::super::build_card(
            Agent::Opencode,
            root,
            &home,
            &file,
            &mut (64 * 1024 * 1024),
            false,
        )
        .unwrap()
        .unwrap();
        assert_eq!(card.cost_usd.as_deref(), Some("0.375"));
        let table = if layout == "v1" {
            "message"
        } else {
            "session_message"
        };
        let preserved: String = db
            .query_row(
                &format!("SELECT data FROM {table} WHERE id='msg_1'"),
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(preserved.len() > HEAD);
    }
}

#[test]
fn cost_metadata_does_not_invent_prices_from_malformed_or_unpriced_messages() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let db = Connection::open(root.join("opencode.db")).unwrap();
    db.execute_batch("CREATE TABLE session_v2(id TEXT PRIMARY KEY,title TEXT,directory TEXT,time_created INTEGER,time_updated INTEGER); CREATE TABLE session_message(id TEXT PRIMARY KEY,session_id TEXT,type TEXT,seq INTEGER,time_created INTEGER,data TEXT);").unwrap();
    let sid = "ses_unpriced_fixture";
    db.execute(
        "INSERT INTO session_v2 VALUES(?,'title','/fixture',1,2)",
        [sid],
    )
    .unwrap();
    for (seq, raw) in [
        "{broken".to_owned(),
        json!({"cost":"0.75","model":{"modelID":"unknown-model"}}).to_string(),
        json!({"cost":-1,"model":{"modelID":"unknown-model"}}).to_string(),
        json!({"cost":0,"model":{"modelID":"unknown-model"},"tokens":{"input":100}}).to_string(),
    ]
    .into_iter()
    .enumerate()
    {
        db.execute(
            "INSERT INTO session_message VALUES(?,?,'assistant',?,?,?)",
            params![format!("msg_{seq}"), sid, seq, seq, raw],
        )
        .unwrap();
    }
    let home = store(root).unwrap();
    let file = entries(Agent::Opencode, root, &home)
        .unwrap()
        .0
        .pop()
        .unwrap();
    assert_eq!(card_metadata(root, &home, &file, false).unwrap().1, None);
    let before: String = db
        .query_row(
            "SELECT data FROM session_message WHERE id='msg_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    db.execute(
        "INSERT INTO session_message VALUES('bill',?,'assistant',10,10,?)",
        params![
            sid,
            json!({"cost":0.0625,"model":{"modelID":"unknown-model"}}).to_string()
        ],
    )
    .unwrap();
    assert_eq!(
        card_metadata(root, &home, &file, false)
            .unwrap()
            .1
            .as_deref(),
        Some("0.0625")
    );
    let after: String = db
        .query_row(
            "SELECT data FROM session_message WHERE id='msg_1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(after, before);
}
