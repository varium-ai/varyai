use super::*;
use rusqlite::params;
use std::fs;

#[test]
fn first_real_prompt_titles_match_cards_and_details_in_both_sqlite_layouts() {
    for projected in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let db = Connection::open(root.join("opencode.db")).unwrap();
        let sid = "ses_title_fixture";
        if projected {
            db.execute_batch("CREATE TABLE session_v2(id TEXT PRIMARY KEY,title TEXT,directory TEXT,time_created INTEGER,time_updated INTEGER); CREATE TABLE session_message(id TEXT PRIMARY KEY,session_id TEXT,type TEXT,seq INTEGER,time_created INTEGER,data TEXT);").unwrap();
            db.execute("INSERT INTO session_v2 VALUES(?,'','/fixture',1,2)", [sid])
                .unwrap();
        } else {
            db.execute_batch("CREATE TABLE session(id TEXT PRIMARY KEY,title TEXT,directory TEXT,time_created INTEGER,time_updated INTEGER,revert TEXT); CREATE TABLE message(id TEXT PRIMARY KEY,session_id TEXT,time_created INTEGER,data TEXT); CREATE TABLE part(id TEXT PRIMARY KEY,message_id TEXT,session_id TEXT,data TEXT);").unwrap();
            db.execute(
                "INSERT INTO session VALUES(?,'','/fixture',1,2,NULL)",
                [sid],
            )
            .unwrap();
        }
        for (seq, (origin, text)) in [
            ("system", "Runtime instructions"),
            ("real_user", "  "),
            (
                "real_user",
                "<system-reminder>Runtime context</system-reminder>",
            ),
            ("real_user", "  First real request  "),
            ("real_user", "Later request"),
        ]
        .into_iter()
        .enumerate()
        {
            let mid = format!("msg_{seq}");
            if projected {
                let body = json!({"id":mid,"sessionID":sid,"type":"user","text":text,"semantics":{"origin":origin}});
                db.execute(
                    "INSERT INTO session_message VALUES(?,?,'user',?,?,?)",
                    params![mid, sid, seq, seq, body.to_string()],
                )
                .unwrap();
            } else {
                let body =
                    json!({"id":mid,"sessionID":sid,"role":"user","semantics":{"origin":origin}});
                db.execute(
                    "INSERT INTO message VALUES(?,?,?,?)",
                    params![mid, sid, seq, body.to_string()],
                )
                .unwrap();
                let part = json!({"type":"text","text":text});
                db.execute(
                    "INSERT INTO part VALUES(?,?,?,?)",
                    params![format!("prt_{seq}"), mid, sid, part.to_string()],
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
        let (_, _, title) = card_metadata(root, &home, &file, true).unwrap();
        assert_eq!(title.as_deref(), Some("First real request"));
        let (parsed, _) = load(Agent::Opencode, root, &home, &file, None).unwrap();
        assert_eq!(parsed.title.as_deref(), Some("First real request"));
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
        assert_eq!(card.title.as_deref(), Some("First real request"));
        let table = if projected { "session_v2" } else { "session" };
        db.execute(
            &format!("UPDATE {table} SET title='Saved custom title'"),
            [],
        )
        .unwrap();
        let named = entries(Agent::Opencode, root, &home)
            .unwrap()
            .0
            .pop()
            .unwrap();
        let card = super::super::super::build_card(
            Agent::Opencode,
            root,
            &home,
            &named,
            &mut (64 * 1024 * 1024),
            false,
        )
        .unwrap()
        .unwrap();
        assert_eq!(card.title.as_deref(), Some("Saved custom title"));
        assert_eq!(
            load(Agent::Opencode, root, &home, &named, None)
                .unwrap()
                .0
                .title
                .as_deref(),
            Some("Saved custom title")
        );
        drop(db);
        assert!(fs::metadata(root.join("opencode.db")).unwrap().is_file());
    }
}

#[test]
fn legacy_title_skips_system_synthetic_and_ignored_parts_without_writing_sources() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let sid = "ses_legacy_title";
    let session = root.join("storage/session/global");
    let messages = root.join(format!("storage/message/{sid}"));
    fs::create_dir_all(&session).unwrap();
    fs::create_dir_all(&messages).unwrap();
    fs::write(
        session.join(format!("{sid}.json")),
        json!({"id":sid,"title":"  ","directory":"/fixture"}).to_string(),
    )
    .unwrap();
    for (seq, (origin, text, synthetic, ignored)) in [
        ("system", "Injected user role", false, false),
        ("real_user", "Synthetic scaffold", true, false),
        ("real_user", "Ignored scaffold", false, true),
        (
            "real_user",
            "<system-reminder>Runtime</system-reminder>",
            false,
            false,
        ),
        ("real_user", "  First genuine request  ", false, false),
        ("real_user", "Later prompt", false, false),
    ]
    .into_iter()
    .enumerate()
    {
        let mid = format!("msg_{seq}");
        let folder = root.join(format!("storage/part/{mid}"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(messages.join(format!("{mid}.json")),json!({"id":mid,"sessionID":sid,"role":"user","semantics":{"origin":origin},"time":{"created":seq}}).to_string()).unwrap();
        fs::write(folder.join(format!("prt_{seq}.json")),json!({"id":format!("prt_{seq}"),"messageID":mid,"sessionID":sid,"type":"text","text":text,"synthetic":synthetic,"ignored":ignored}).to_string()).unwrap();
    }
    let before = fs::read(session.join(format!("{sid}.json"))).unwrap();
    let home = store(root).unwrap();
    let file = entries(Agent::Opencode, root, &home)
        .unwrap()
        .0
        .pop()
        .unwrap();
    assert_eq!(
        card_metadata(root, &home, &file, true)
            .unwrap()
            .2
            .as_deref(),
        Some("First genuine request")
    );
    assert_eq!(
        load(Agent::Opencode, root, &home, &file, None)
            .unwrap()
            .0
            .title
            .as_deref(),
        Some("First genuine request")
    );
    assert_eq!(
        fs::read(session.join(format!("{sid}.json"))).unwrap(),
        before
    );
}

#[test]
fn fallback_title_respects_revert_boundary_and_has_no_assistant_substitute() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let db = Connection::open(root.join("opencode.db")).unwrap();
    db.execute_batch("CREATE TABLE session(id TEXT PRIMARY KEY,title TEXT,directory TEXT,time_created INTEGER,time_updated INTEGER,revert TEXT); CREATE TABLE message(id TEXT PRIMARY KEY,session_id TEXT,time_created INTEGER,data TEXT); CREATE TABLE part(id TEXT PRIMARY KEY,message_id TEXT,session_id TEXT,data TEXT);").unwrap();
    let sid = "ses_revert_title";
    db.execute(
        "INSERT INTO session VALUES(?,'','/fixture',1,2,?)",
        params![sid, json!({"messageID":"msg_2"}).to_string()],
    )
    .unwrap();
    for (seq, role, text) in [
        (1, "assistant", "Assistant must not title"),
        (2, "user", "Withdrawn user request"),
    ] {
        let mid = format!("msg_{seq}");
        db.execute(
            "INSERT INTO message VALUES(?,?,?,?)",
            params![
                mid,
                sid,
                seq,
                json!({"role":role,"id":mid,"sessionID":sid}).to_string()
            ],
        )
        .unwrap();
        db.execute(
            "INSERT INTO part VALUES(?,?,?,?)",
            params![
                format!("prt_{seq}"),
                mid,
                sid,
                json!({"type":"text","text":text}).to_string()
            ],
        )
        .unwrap();
    }
    let home = store(root).unwrap();
    let file = entries(Agent::Opencode, root, &home)
        .unwrap()
        .0
        .pop()
        .unwrap();
    assert_eq!(card_metadata(root, &home, &file, true).unwrap().2, None);
    assert_eq!(
        load(Agent::Opencode, root, &home, &file, None)
            .unwrap()
            .0
            .title,
        None
    );
}
