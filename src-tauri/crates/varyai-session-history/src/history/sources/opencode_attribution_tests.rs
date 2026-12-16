use super::*;

#[test]
fn native_multimodel_bills_retain_all_models_without_repricing_or_changing_documents() {
    for layout in ["v1", "v2", "shared"] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let db = Connection::open(root.join("opencode.db")).unwrap();
        let header = if layout == "v2" {
            "session_v2"
        } else {
            "session"
        };
        db.execute_batch(&format!("CREATE TABLE {header}(id TEXT PRIMARY KEY,title TEXT,directory TEXT,time_created INTEGER,time_updated INTEGER); INSERT INTO {header} VALUES('ses_fixture','Multiple model bills','/fixture',1,2);")).unwrap();
        if layout == "v1" {
            db.execute_batch("CREATE TABLE message(id TEXT PRIMARY KEY,session_id TEXT,time_created INTEGER,data TEXT)").unwrap();
        } else {
            db.execute_batch(&format!("CREATE TABLE session_message(id TEXT PRIMARY KEY,session_id TEXT REFERENCES {header}(id),type TEXT,seq INTEGER,time_created INTEGER,data TEXT)")).unwrap();
        }
        let mut originals = Vec::new();
        for (index, model, cost) in [(1, "unpriced-a", 0.125), (2, "unpriced-b", 0.25)] {
            let doc = if layout == "v1" {
                json!({"role":"assistant","modelID":model,"cost":cost})
            } else {
                json!({"model":{"modelID":model},"cost":cost})
            }
            .to_string();
            if layout == "v1" {
                db.execute(
                    "INSERT INTO message VALUES(?,'ses_fixture',?,?)",
                    rusqlite::params![format!("msg-{index}"), index, doc],
                )
                .unwrap();
            } else {
                db.execute(
                    "INSERT INTO session_message VALUES(?,'ses_fixture','assistant',?,?,?)",
                    rusqlite::params![format!("msg-{index}"), index, index, doc],
                )
                .unwrap();
            }
            originals.push(doc);
        }
        let home = store(root).unwrap();
        let file = entries(Agent::Opencode, root, &home)
            .unwrap()
            .0
            .pop()
            .unwrap();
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
        assert_eq!(card.cost_usd.as_deref(), Some("0.375"), "{layout}");
        assert_eq!(card.model.as_deref(), Some("unpriced-b"), "{layout}");
        assert_eq!(card.models, vec!["unpriced-a", "unpriced-b"], "{layout}");
        let table = if layout == "v1" {
            "message"
        } else {
            "session_message"
        };
        let preserved = db
            .prepare(&format!("SELECT data FROM {table} ORDER BY id"))
            .unwrap()
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert_eq!(preserved, originals, "{layout}");
    }
}
