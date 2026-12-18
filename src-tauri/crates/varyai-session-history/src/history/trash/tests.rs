#![allow(dead_code)]
use super::*;
use crate::access::AgentAccessExt;
use rusqlite::Connection;
use serde_json::json;

#[cfg(feature = "test-support")]
pub fn journal_trash_titles_match_history() {
    const NAME: &str = "VARY_JOURNAL_TITLE_FIXTURE";
    let Some(path) = std::env::var_os(NAME) else {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        fs::write(root.join("title.marker"), []).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "journal_trash_titles_match_history"])
            .env(NAME, &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("HOME", &root)
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let fixture = PathBuf::from(path);
    assert!(fixture.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    assert!(fixture.join("title.marker").is_file());
    assert!(varyai_backend::config::get_device_config_dir().starts_with(&fixture));
    for (agent, folder, local) in [
        (Agent::Qoder, "projects/demo", true),
        (Agent::Qoder, "projects/demo/transcript", true),
        (Agent::Qwen, "projects/demo/chats", false),
    ] {
        let root = agent.home().unwrap();
        assert!(root.starts_with(&fixture));
        let path = Path::new(folder).join("example.jsonl");
        let row = json!({"type":"user","sessionId":"example","uuid":"u","parentUuid":null,"cwd":"/fixture","message":{"role":"user","content":"Synthetic question"}});
        write(&root, &path, format!("{row}\n").as_bytes());
        age(&root);
        let scope = digest(root.canonicalize().unwrap().to_str().unwrap().as_bytes());
        super::super::super::access::update(agent, Some(&scope)).unwrap();
        let native = super::super::list(agent, 0, None)
            .unwrap()
            .rows
            .pop()
            .unwrap();
        assert_eq!(native.title.as_deref(), Some("Synthetic question"));
        assert_eq!(
            native.cleanup_effect,
            if local {
                Effect::VaryOnly
            } else {
                Effect::NativeRecycle
            }
        );
        move_sessions(agent, vec![native.reference.clone()]).unwrap();
        let read = || {
            list(agent, |_| String::new())
                .unwrap()
                .entries
                .pop()
                .unwrap()
        };
        let entry = read();
        assert_eq!(entry.title, native.title);
        assert_eq!(
            entry.cleanup_effect,
            if local {
                Effect::VaryOnly
            } else {
                Effect::NativeRecycle
            }
        );
        assert_eq!(root.join(&path).exists(), local);
        if !local {
            let grant = Grant::acquire(agent).unwrap();
            let mut index = load(&grant).unwrap();
            let deleted = index.get_mut("example").unwrap().as_mut().unwrap();
            let bin = files::bin(&store(&root).unwrap(), &deleted.key, false).unwrap();
            let mut plan = files::read(&bin, deleted.manifest.as_deref().unwrap()).unwrap();
            plan.title = None;
            plan.qoder = None;
            bin.remove_file("manifest.json").unwrap();
            deleted.manifest = Some(files::save(&bin, &plan).unwrap());
            save_index(&grant, &index).unwrap();
            let before = bin.read("manifest.json").unwrap();
            assert_eq!(read().title, native.title);
            assert!(
                sources::readonly::staged_journal_title(agent, &bin, &path, "foreign").is_none()
            );
            assert_eq!(bin.read("manifest.json").unwrap(), before);
        }
        restore(entry.reference).unwrap();
        fs::remove_file(root.join(path)).unwrap();
    }
}

fn write(root: &Path, path: &Path, bytes: &[u8]) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn age(path: &Path) {
    if path.is_dir() {
        for item in fs::read_dir(path).unwrap() {
            age(&item.unwrap().path());
        }
    }
    super::super::trash_tests::idle(path);
}

#[cfg(feature = "test-support")]
pub fn cleanup_effects_distinguish_native_files_from_shared_stores() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let mut file = FileEntry {
        codex_pages: Vec::new(),
        id: "synthetic".into(),
        key: "synthetic".into(),
        path: "sessions/session_synthetic.json".into(),
        modified: 0,
        model: None,
        archived: false,
        summary: None,
    };
    assert_eq!(effect(Agent::Hermes, &root, &file), Effect::VaryOnly);
    write(&root, Path::new("state.db"), b"unsupported database");
    assert_eq!(effect(Agent::Hermes, &root, &file), Effect::VaryOnly);
    file.path = "state.db".into();
    assert_eq!(effect(Agent::Hermes, &root, &file), Effect::VaryOnly);
    file.path = "storage/session/project/ses_synthetic.json".into();
    file.id = "ses_synthetic".into();
    assert_eq!(effect(Agent::Opencode, &root, &file), Effect::VaryOnly);
    file.path = "opencode.db/session/ses_synthetic".into();
    assert_eq!(effect(Agent::Opencode, &root, &file), Effect::VaryOnly);
    for (agent, path) in [
        (
            Agent::ClaudeDesktop,
            "claude-code-sessions/acct/org/local_synthetic.json",
        ),
        (Agent::Workbuddy, "workbuddy.db"),
        (Agent::Workbuddy, "projects/p/synthetic.jsonl"),
        (Agent::WorkbuddyAi, "workbuddy.db"),
        (Agent::Qoder, "projects/p/transcript/synthetic.jsonl"),
        (Agent::DoubaoWork, "conversation.jsonl"),
        (Agent::T3code, "conversation.jsonl"),
        (Agent::Bosagent, "conversation.jsonl"),
        (Agent::Zcode, "tasks-index.sqlite"),
    ] {
        file.path = path.into();
        assert_eq!(effect(agent, &root, &file), Effect::VaryOnly, "{agent:?}");
    }
    file.path = "opencode.db/session/ses_synthetic".into();
    for agent in Agent::ALL {
        let actual = effect(agent, &root, &file);
        assert!(eligible(agent, &file));
        if adapter(agent).is_vary_only() {
            assert_eq!(actual, Effect::VaryOnly, "{agent:?}");
            let staging = tempfile::tempdir().unwrap();
            let bin = store(staging.path()).unwrap();
            let home = store(&root).unwrap();
            let path = PathBuf::from("synthetic-session");
            let plan = files::Manifest {
                task_scope: String::new(),
                archive: None,
                workbuddy: None,
                qoder: None,
                title: None,
                project: None,
                paths: vec![path.clone()],
                catalogs: Vec::new(),
            };
            let hash = files::save(&bin, &plan).unwrap();
            let stage = std::cell::Cell::new("test");
            for purge in [false, true] {
                bin.write("item-0", b"staged").unwrap();
                home.write(&path, b"replacement").unwrap();
                let recover = || recover_legacy(&home, &root, &bin, &hash, purge, &stage);
                assert_eq!(recover(), Err(STALE), "{agent:?}");
                assert_eq!(bin.read("item-0").unwrap(), b"staged");
                assert_eq!(home.read(&path).unwrap(), b"replacement");
                home.remove_file(&path).unwrap();
                recover().unwrap();
                recover().unwrap();
                assert_eq!(home.read(&path).unwrap(), b"staged");
                home.remove_file(&path).unwrap();
            }
        }
    }
}

#[cfg(feature = "test-support")]
pub fn legacy_opencode_recycles_owned_messages_parts_and_diff() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let header = Path::new("storage/session/project/ses_synthetic.json");
    write(&root, header, br#"{"id":"ses_synthetic","directory":"/fixture","title":"Fixture","time":{"created":1,"updated":2}}"#);
    write(
        &root,
        Path::new("storage/message/ses_synthetic/msg_one.json"),
        br#"{"id":"msg_one","sessionID":"ses_synthetic","role":"user","time":{"created":1}}"#,
    );
    write(&root, Path::new("storage/part/msg_one/prt_one.json"), br#"{"id":"prt_one","messageID":"msg_one","sessionID":"ses_synthetic","type":"text","text":"Synthetic prompt"}"#);
    write(
        &root,
        Path::new("storage/session_diff/ses_synthetic.json"),
        b"[]",
    );
    write(
        &root,
        Path::new("storage/session/project/ses_neighbor.json"),
        br#"{"id":"ses_neighbor"}"#,
    );
    age(&root);
    let file = FileEntry {
        codex_pages: Vec::new(),
        id: "ses_synthetic".into(),
        key: "synthetic".into(),
        path: header.into(),
        modified: 0,
        model: None,
        archived: false,
        summary: None,
    };
    assert_eq!(effect(Agent::Opencode, &root, &file), Effect::VaryOnly);
    let row = display_row(Agent::Opencode, &root, &home, &file, &mut 0).unwrap();
    assert_eq!(
        files::plan(&home, &root, Agent::Opencode, &file, row).err(),
        Some(UNSUPPORTED)
    );
    for path in [
        "storage/session/project/ses_synthetic.json",
        "storage/message/ses_synthetic/msg_one.json",
        "storage/part/msg_one/prt_one.json",
        "storage/session_diff/ses_synthetic.json",
        "storage/session/project/ses_neighbor.json",
    ] {
        assert!(root.join(path).exists(), "{path} must remain untouched");
    }
}

#[cfg(test)]
#[test]
fn codex_purge_removes_only_the_staged_native_thread_and_owned_rows() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let bin_tmp = tempfile::tempdir().unwrap();
    let bin = store(bin_tmp.path()).unwrap();
    write(
        &root,
        Path::new("config.toml"),
        toml::to_string(&std::collections::BTreeMap::from([("sqlite_home", &root)]))
            .unwrap()
            .as_bytes(),
    );
    let id = Uuid::new_v4().to_string();
    let path = PathBuf::from(format!("sessions/2026/12/12/rollout-{id}.jsonl"));
    write(
        bin_tmp.path(),
        Path::new("item-0"),
        format!("{}\n", json!({"type":"session_meta","payload":{"id":id}})).as_bytes(),
    );
    let plan = files::Manifest {
        task_scope: String::new(),
        archive: None,
        title: None,
        project: None,
        paths: vec![path.clone()],
        catalogs: vec![],
        workbuddy: None,
        qoder: None,
    };
    let manifest_hash = files::save(&bin, &plan).unwrap();
    let plan = files::read(&bin, &manifest_hash).unwrap();
    assert_eq!(plan.paths, vec![path.clone()]);
    assert!(!root.join(&path).exists());
    let db = Connection::open(root.join(varyai_backend::codex_state_db::CODEX_STATE_DB_FILENAME))
        .unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE threads(id TEXT PRIMARY KEY,rollout_path TEXT); CREATE TABLE thread_dynamic_tools(thread_id TEXT REFERENCES threads(id) ON DELETE CASCADE); CREATE TABLE thread_read_receipts(thread_id TEXT); CREATE TABLE session_model_ids(session_id TEXT); CREATE TABLE thread_spawn_edges(parent_thread_id TEXT,child_thread_id TEXT); INSERT INTO threads VALUES('neighbor','/synthetic/neighbor'); INSERT INTO thread_dynamic_tools VALUES('neighbor'); INSERT INTO thread_read_receipts VALUES('neighbor'); INSERT INTO session_model_ids VALUES('neighbor'); INSERT INTO thread_spawn_edges VALUES('neighbor','other');").unwrap();
    db.execute(
        "INSERT INTO threads VALUES(?1,?2)",
        rusqlite::params![id, root.join(&path).to_string_lossy()],
    )
    .unwrap();
    db.execute("INSERT INTO thread_dynamic_tools VALUES(?1)", [&id])
        .unwrap();
    db.execute("INSERT INTO thread_read_receipts VALUES(?1)", [&id])
        .unwrap();
    db.execute("INSERT INTO session_model_ids VALUES(?1)", [&id])
        .unwrap();
    db.execute(
        "INSERT INTO thread_spawn_edges VALUES(?1,'neighbor')",
        [&id],
    )
    .unwrap();
    db.execute(
        "INSERT INTO thread_spawn_edges VALUES('neighbor',?1)",
        [&id],
    )
    .unwrap();
    assert_eq!(
        db.query_row(
            "SELECT rollout_path FROM threads WHERE id=?1",
            [&id],
            |row| { row.get::<_, String>(0) }
        )
        .unwrap(),
        root.join(&plan.paths[0]).to_string_lossy(),
    );
    super::codex::recoverable(&root, &bin, &plan).unwrap();
    super::codex::purge(&root, &bin, &plan, || Ok(())).unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM threads", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM thread_dynamic_tools", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    for (table, column) in [
        ("thread_dynamic_tools", "thread_id"),
        ("thread_read_receipts", "thread_id"),
        ("session_model_ids", "session_id"),
    ] {
        assert_eq!(
            db.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap(),
            1,
        );
        assert_eq!(
            db.query_row(&format!("SELECT {column} FROM {table}"), [], |row| {
                row.get::<_, String>(0)
            })
            .unwrap(),
            "neighbor",
        );
    }
    assert_eq!(
        db.query_row("SELECT count(*) FROM thread_spawn_edges", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap(),
        1,
    );
    assert_eq!(
        db.query_row(
            "SELECT parent_thread_id,child_thread_id FROM thread_spawn_edges",
            [],
            |row| { Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)) }
        )
        .unwrap(),
        ("neighbor".to_owned(), "other".to_owned()),
    );
    assert_eq!(
        db.query_row(
            "SELECT rollout_path FROM threads WHERE id='neighbor'",
            [],
            |row| { row.get::<_, String>(0) }
        )
        .unwrap(),
        "/synthetic/neighbor",
    );
    super::codex::purge(&root, &bin, &plan, || Ok(())).unwrap();
    db.execute(
        "INSERT INTO threads VALUES(?1,'/synthetic/replaced')",
        [&id],
    )
    .unwrap();
    db.execute("INSERT INTO thread_dynamic_tools VALUES(?1)", [&id])
        .unwrap();
    assert!(super::codex::purge(&root, &bin, &plan, || panic!(
        "foreign thread must stay restorable"
    ))
    .is_err());
    assert!(super::codex::recoverable(&root, &bin, &plan).is_err());
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM thread_dynamic_tools WHERE thread_id=?1",
            [&id],
            |row| row.get::<_, i64>(0),
        )
        .unwrap(),
        1,
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM threads", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert!(bin.read("item-0").is_ok());
    assert_eq!(files::read(&bin, &manifest_hash).unwrap().paths, plan.paths);
}

#[cfg(test)]
#[test]
fn codex_purge_resumes_after_staged_rollout_was_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let bin_tmp = tempfile::tempdir().unwrap();
    let bin = store(bin_tmp.path()).unwrap();
    let id = Uuid::new_v4().to_string();
    let path = PathBuf::from(format!("sessions/rollout-{id}.jsonl"));
    write(
        bin_tmp.path(),
        Path::new("item-0"),
        format!("{}\n", json!({"type":"session_meta","payload":{"id":id}})).as_bytes(),
    );
    let plan = files::Manifest {
        task_scope: String::new(),
        archive: None,
        title: None,
        project: None,
        paths: vec![path],
        catalogs: vec![],
        workbuddy: None,
        qoder: None,
    };
    super::codex::purge(&root, &bin, &plan, || Ok(())).unwrap();
    bin.remove_file("item-0").unwrap();
    assert!(super::codex::recoverable(&root, &bin, &plan).is_err());
    super::codex::purge(&root, &bin, &plan, || Ok(())).unwrap();
    let db = Connection::open(root.join(varyai_backend::codex_state_db::CODEX_STATE_DB_FILENAME))
        .unwrap();
    db.execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY,rollout_path TEXT)")
        .unwrap();
    db.execute(
        "INSERT INTO threads VALUES(?1,?2)",
        rusqlite::params![id, root.join(&plan.paths[0]).to_string_lossy()],
    )
    .unwrap();
    assert!(super::codex::purge(&root, &bin, &plan, || Ok(())).is_err());
    assert_eq!(
        db.query_row("SELECT count(*) FROM threads", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[cfg(test)]
#[test]
fn deepseek_purge_removes_only_identical_recreated_projection_cache() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let bin_tmp = tempfile::tempdir().unwrap();
    let bin = store(bin_tmp.path()).unwrap();
    let cache = PathBuf::from("storages/session_projcache/sessions/session-fixture.json");
    let plan = files::Manifest {
        task_scope: String::new(),
        archive: None,
        title: None,
        project: None,
        paths: vec![cache.clone()],
        catalogs: vec![],
        workbuddy: None,
        qoder: None,
    };
    let is_cache = |p: &Path| {
        p.parent() == Some(Path::new("storages/session_projcache/sessions"))
            && p.extension().is_some_and(|ext| ext == "json")
    };
    write(&root, &cache, b"{\"version\":1}");
    write(bin_tmp.path(), Path::new("item-0"), b"{\"version\":1}");
    files::purge_recreated_identical_paths(&home, &bin, &plan, is_cache).unwrap();
    assert!(!root.join(&cache).exists());
    write(&root, &cache, b"{\"version\":2}");
    assert!(files::purge_recreated_identical_paths(&home, &bin, &plan, is_cache).is_err());
    assert_eq!(fs::read(root.join(&cache)).unwrap(), b"{\"version\":2}");
    files::purge_recreated_identical_paths(
        &home,
        &bin,
        &files::Manifest {
            paths: vec![PathBuf::from("unrelated.json")],
            ..plan
        },
        is_cache,
    )
    .unwrap();
}

#[cfg(test)]
#[test]
fn identical_deepseek_projection_cache_can_be_restored_after_native_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let bin_tmp = tempfile::tempdir().unwrap();
    let bin = store(bin_tmp.path()).unwrap();
    let cache = PathBuf::from("storages/session_projcache/sessions/session-fixture.json");
    let plan = files::Manifest {
        task_scope: String::new(),
        archive: None,
        title: None,
        project: None,
        paths: vec![cache.clone()],
        catalogs: vec![],
        workbuddy: None,
        qoder: None,
    };
    let is_cache = |p: &Path| {
        p.parent() == Some(Path::new("storages/session_projcache/sessions"))
            && p.extension().is_some_and(|ext| ext == "json")
    };
    write(&root, &cache, b"{\"version\":1,\"record\":{}}\n");
    write(
        bin_tmp.path(),
        Path::new("item-0"),
        b"{\"version\":1,\"record\":{}}\n",
    );
    files::transfer(&home, &bin, &plan, true, is_cache).unwrap();
    write(&root, &cache, b"{\"version\":2}");
    assert!(files::transfer(&home, &bin, &plan, true, is_cache).is_err());
    assert_eq!(fs::read(root.join(cache)).unwrap(), b"{\"version\":2}");
}

#[cfg(test)]
#[test]
fn codex_unrelated_legacy_filename_does_not_block_owned_family_selection() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let id = Uuid::new_v4().to_string();
    let old = Uuid::new_v4().to_string();
    let selected_path = PathBuf::from(format!("sessions/2026/12/12/rollout-{id}.jsonl"));
    let legacy = PathBuf::from(format!(
        "sessions/2026/12/04/rollout-{old}_{}.jsonl",
        Uuid::new_v4()
    ));
    for (path, native) in [(&selected_path, &id), (&legacy, &old)] {
        write(
            &root,
            path,
            format!(
                "{}\n",
                json!({"type":"session_meta","payload":{"id":native,"source":"vscode"}})
            )
            .as_bytes(),
        );
    }
    let file = FileEntry {
        codex_pages: Vec::new(),
        id: id.clone(),
        key: "fixture".into(),
        path: selected_path.clone(),
        modified: 0,
        model: None,
        archived: false,
        summary: None,
    };
    assert_eq!(
        codex::owned(&home, &root, &file).unwrap(),
        vec![(id, selected_path)]
    );
    let original = fs::read(root.join(&legacy)).unwrap();
    assert!(!original.is_empty());
    let file = FileEntry {
        codex_pages: Vec::new(),
        id: old,
        key: "legacy".into(),
        path: legacy,
        modified: 0,
        model: None,
        archived: false,
        summary: None,
    };
    assert!(codex::owned(&home, &root, &file).is_err());
}

#[cfg(feature = "test-support")]
pub fn native_artifacts_and_catalogs_restore_by_identity() {
    for agent in [
        Agent::Pi,
        Agent::Omp,
        Agent::Grok,
        Agent::DeepseekHarness,
        Agent::Qwen,
        Agent::Gemini,
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let id = if agent == Agent::DeepseekHarness {
            "session-parent".into()
        } else {
            Uuid::new_v4().to_string()
        };
        let child = if agent == Agent::DeepseekHarness {
            "session-child".into()
        } else {
            Uuid::new_v4().to_string()
        };
        let fork = if agent == Agent::DeepseekHarness {
            "session-fork".into()
        } else {
            Uuid::new_v4().to_string()
        };
        let mut owned = Vec::new();
        let mut unrelated = Vec::new();
        let mut db = None;
        let path = match agent {
            Agent::Grok | Agent::DeepseekHarness => {
                let mut selected = PathBuf::new();
                for who in [&id, &child, &fork] {
                    let (dir, header, journal) = if agent == Agent::Grok {
                        (
                            Path::new("project").join(who),
                            json!({"info":{"id":who},"parent_session_id": if who==&id {None} else {Some(&id)},"session_kind":if who==&child {"subagent"} else {"main"}}),
                            "summary.json",
                        )
                    } else {
                        (
                            Path::new("sessions/project").join(who),
                            json!({"type":"session","id":who,"parentSession":id,"delegationDepth": if who==&child {1} else {0}}),
                            "session.v4.jsonl",
                        )
                    };
                    let head = dir.join(journal);
                    write(&root, &head, header.to_string().as_bytes());
                    if agent == Agent::Grok {
                        write(&root, &dir.join("updates.jsonl"), b"");
                    }
                    if who == &id {
                        selected = if agent == Agent::Grok {
                            dir.join("updates.jsonl")
                        } else {
                            head
                        };
                    }
                    if who == &fork {
                        unrelated.push(dir);
                    } else {
                        owned.push(dir);
                    }
                    if agent == Agent::DeepseekHarness {
                        let cache = Path::new("storages/session_projcache/sessions")
                            .join(format!("{who}.json"));
                        write(&root, &cache, b"{}");
                        if who == &fork {
                            unrelated.push(cache);
                        } else {
                            owned.push(cache);
                        }
                    }
                }
                if agent == Agent::Grok {
                    let connection = Connection::open(root.join("session_search.sqlite")).unwrap();
                    connection.execute_batch("CREATE TABLE session_docs(session_id TEXT PRIMARY KEY,content BLOB) WITHOUT ROWID").unwrap();
                    for who in [&id, &child, &fork] {
                        connection
                            .execute("INSERT INTO session_docs VALUES (?1,x'00ff')", [who])
                            .unwrap();
                    }
                    db = Some(connection);
                }
                selected
            }
            Agent::Pi | Agent::Omp => Path::new("--project--").join(format!("stamp_{id}.jsonl")),
            Agent::Gemini => Path::new("tmp/test/chats").join(format!("session-{}.json", &id[..8])),
            Agent::Qwen => Path::new("projects/test/chats").join(format!("{id}.jsonl")),
            _ => unreachable!(),
        };
        if !matches!(agent, Agent::Grok | Agent::DeepseekHarness) {
            write(&root, &path, b"{}\n");
            owned.push(path.clone());
            if agent == Agent::Omp {
                let sidecar = path.with_extension("");
                write(&root, &sidecar.join("owned"), b"fixture");
                owned.push(sidecar);
            } else if agent == Agent::Qwen {
                for ext in ["title.json", "pr.json", "ledger.jsonl", "worktree.json"] {
                    let p = path.with_extension(ext);
                    write(&root, &p, b"fixture");
                    owned.push(p);
                }
            } else if agent == Agent::Gemini {
                let p = Path::new("tmp/test/chats").join(&id);
                write(&root, &p.join(format!("{child}.jsonl")), b"{}");
                owned.push(p);
                let log = Path::new("tmp/test/logs").join(format!("session-{child}.jsonl"));
                write(&root, &log, b"fixture");
                owned.push(log);
            }
            let other = path.with_file_name("neighbor.jsonl");
            write(&root, &other, b"untouched");
            unrelated.push(other);
        }
        let home = store(&root).unwrap();
        let file = FileEntry {
            codex_pages: Vec::new(),
            id: id.clone(),
            path: path.clone(),
            modified: 0,
            key: digest(id.as_bytes()),
            summary: Some((Some("Fixture".into()), None)),
            archived: false,
            model: None,
        };
        let plan = || {
            files::plan(&home, &root, agent, &file, {
                let mut row = display_row(agent, &root, &home, &file, &mut 0).unwrap();
                row.project = Some("/fixture".into());
                row
            })
        };
        assert!(
            matches!(plan(), Err("sessionHistory.nativeActive")),
            "{agent:?}"
        );
        age(&root);
        let plan = plan().unwrap();
        let bin_dir = tempfile::tempdir_in(&root).unwrap();
        let bin = store(bin_dir.path()).unwrap();
        catalog::apply(&plan.catalogs, &root, false).unwrap();
        files::transfer(&home, &bin, &plan, false, |_| false).unwrap();
        assert!(owned.iter().all(|p| !root.join(p).exists()), "{agent:?}");
        assert!(unrelated.iter().all(|p| root.join(p).exists()), "{agent:?}");
        if let Some(db) = &db {
            let visible = if agent == Agent::Grok {
                "SELECT count(*) FROM session_docs"
            } else {
                "SELECT count(*) FROM sessions WHERE deleted_at IS NULL"
            };
            assert_eq!(
                db.query_row(visible, [], |r| r.get::<_, u32>(0)).unwrap(),
                1
            );
            catalog::apply(&plan.catalogs, &root, true).unwrap();
            assert_eq!(
                db.query_row(visible, [], |r| r.get::<_, u32>(0)).unwrap(),
                if agent == Agent::Grok { 3 } else { 2 }
            );
        }
        files::transfer(&home, &bin, &plan, true, |_| false).unwrap();
        assert!(owned.iter().all(|p| root.join(p).exists()), "{agent:?}");
    }
}

#[cfg(feature = "test-support")]
pub fn zcode_cleanup_preserves_native_data_and_accepts_legacy_receipts() {
    const FIXTURE: &str = "VARY_ZCODE_LOCAL_CLEANUP_FIXTURE";
    let Some(path) = std::env::var_os(FIXTURE) else {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "zcode_cleanup_preserves_native_data_and_accepts_legacy_receipts",
            ])
            .env(FIXTURE, &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("HOME", &root)
            .env("USERPROFILE", &root)
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let fixture = PathBuf::from(path);
    assert!(fixture.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    let agent = Agent::Zcode;
    let root = agent.home().unwrap();
    assert!(root.starts_with(&fixture));
    fs::create_dir_all(&root).unwrap();
    let native = root.join("tasks-index.sqlite");
    let db = Connection::open(&native).unwrap();
    db.execute_batch(
        "CREATE TABLE hosts(host_id,kind); INSERT INTO hosts VALUES(1,'local');
        CREATE TABLE tasks(task_id,title,workspace_path,host_id,deleted,cli_deleted,archived);
        INSERT INTO tasks VALUES('sess_demo','Synthetic title','/fixture',1,0,0,1),
        ('sess_neighbor','Synthetic neighbor','/fixture',1,0,0,0);",
    )
    .unwrap();
    drop(db);
    let body = root.parent().unwrap().join("cli/db/db.sqlite");
    fs::create_dir_all(body.parent().unwrap()).unwrap();
    let db = Connection::open(&body).unwrap();
    db.execute_batch(r#"CREATE TABLE session(id TEXT PRIMARY KEY,time_deleted INTEGER,revert TEXT);
        CREATE TABLE message(id,session_id,time_created,data);
        CREATE TABLE part(id,message_id,session_id,time_created,data);
        INSERT INTO session VALUES('sess_demo',NULL,NULL),('sess_neighbor',NULL,NULL);
        INSERT INTO message VALUES('q','sess_demo',1,'{"role":"user"}'),('n','sess_neighbor',1,'{"role":"user"}');
        INSERT INTO part VALUES('q','q','sess_demo',1,'{"type":"text","text":"Synthetic prompt"}'),
        ('n','n','sess_neighbor',1,'{"type":"text","text":"Synthetic neighbor"}');"#).unwrap();
    drop(db);
    let before = (fs::read(&native).unwrap(), fs::read(&body).unwrap());
    let states = serde_json::to_value(crate::access::list().unwrap()).unwrap();
    let scope = states
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["agent"] == "zcode")
        .unwrap()["scope"]
        .as_str()
        .unwrap()
        .to_owned();
    crate::access::update(agent, Some(&scope)).unwrap();
    let rows = super::super::list(agent, 0, None).unwrap().rows;
    assert_eq!(rows.len(), 2);
    let reference = rows
        .iter()
        .find(|r| r.native_id == "demo")
        .unwrap()
        .reference
        .clone();
    assert_eq!(
        rows.iter()
            .find(|r| r.native_id == "demo")
            .unwrap()
            .cleanup_effect,
        Effect::VaryOnly
    );
    let read = || list(agent, str::to_owned).unwrap().entries.pop().unwrap();
    move_sessions(agent, vec![reference.clone()]).unwrap();
    assert_eq!(super::super::list(agent, 0, None).unwrap().rows.len(), 1);
    assert_eq!(read().cleanup_effect, Effect::VaryOnly);
    restore(read().reference).unwrap();
    assert_eq!(super::super::list(agent, 0, None).unwrap().rows.len(), 2);
    move_sessions(agent, vec![reference.clone()]).unwrap();
    let grant = Grant::acquire(agent).unwrap();
    assert!(load(&grant).unwrap()["demo"]
        .as_ref()
        .unwrap()
        .manifest
        .is_none());
    let entry = read();
    let invalid = Reference {
        agent,
        key: digest(b"unknown receipt"),
    };
    assert!(purge(invalid).is_err());
    purge(entry.reference).unwrap();
    assert!(list(agent, str::to_owned).unwrap().entries.is_empty());
    assert_eq!(super::super::list(agent, 0, None).unwrap().rows.len(), 1);
    assert!(load(&grant).unwrap()["demo"].is_none());
    // Old releases archived tasks and could fail after starting native deletion.
    // Every old phase must now finish locally, even with missing native schema/data.
    for phase in [
        Phase::Ready,
        Phase::StagingPurge,
        Phase::Purging,
        Phase::Purged,
        Phase::Restored,
    ] {
        for clear in [false, true] {
            let key = digest(Uuid::new_v4().as_bytes());
            let home = store(&root).unwrap();
            let bin = files::bin(&home, &key, true).unwrap();
            let plan = files::Manifest {
                task_scope: "obsolete identity".into(),
                archive: None,
                workbuddy: None,
                qoder: None,
                title: Some("Synthetic legacy title".into()),
                project: None,
                paths: Vec::new(),
                catalogs: Vec::new(),
            };
            let hash = files::save(&bin, &plan).unwrap();
            let mut index = load(&grant).unwrap();
            index.insert(
                "demo".into(),
                Some(Deleted {
                    key: key.clone(),
                    native_key: Some(reference.key.clone()),
                    deleted_at: 1,
                    root_index: 0,
                    gateway_cutoff: Some(1),
                    manifest: Some(hash),
                    phase,
                }),
            );
            save_index(&grant, &index).unwrap();
            assert_eq!(read().cleanup_effect, Effect::VaryOnly);
            // A damaged manifest must still allow local-only cleanup.
            if phase == Phase::Purging {
                bin.remove_file("manifest.json").unwrap();
                fs::rename(&native, root.join("unavailable.sqlite")).unwrap();
                assert_eq!(read().cleanup_effect, Effect::VaryOnly);
            }
            // cap-std directory handles deny deletion on Windows. Release the
            // fixture's setup handle before the public cleanup action removes it.
            drop(bin);
            let receipt = Reference {
                agent,
                key: key.clone(),
            };
            if clear {
                purge(receipt).unwrap();
            } else {
                restore(receipt).unwrap();
            }
            assert!(list(agent, str::to_owned).unwrap().entries.is_empty());
            assert_eq!(hides_native(&load(&grant).unwrap(), "demo"), clear);
            assert!(files::bin(&home, &key, false).is_err());
            if phase == Phase::Purging {
                fs::rename(root.join("unavailable.sqlite"), &native).unwrap();
            }
        }
    }
    let mut index = load(&grant).unwrap();
    index.remove("demo");
    save_index(&grant, &index).unwrap();
    move_sessions(agent, vec![reference.clone()]).unwrap();
    let receipt = read().reference;
    crate::access::update(agent, None).unwrap();
    assert_eq!(purge(receipt), Err("sessionHistory.denied"));
    assert_eq!(
        move_sessions(agent, vec![reference]),
        Err("sessionHistory.denied")
    );
    assert_eq!((fs::read(native).unwrap(), fs::read(body).unwrap()), before);
}

#[cfg(test)]
#[test]
fn codex_catalog_round_trip_preserves_remote_hosts_and_versioned_columns() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    fs::create_dir(root.join("sqlite")).unwrap();
    let db = Connection::open(root.join("sqlite/codex.db")).unwrap();
    db.execute_batch("CREATE TABLE local_thread_catalog_hosts(host_id TEXT,host_kind TEXT);
        CREATE TABLE local_thread_catalog(thread_id TEXT,host_id TEXT,extra BLOB,PRIMARY KEY(thread_id,host_id)) WITHOUT ROWID;
        CREATE TABLE local_thread_catalog_metadata(id INTEGER,catalog_revision INTEGER);
        INSERT INTO local_thread_catalog_hosts VALUES('a','local'),('b','remote');
        INSERT INTO local_thread_catalog VALUES('one','a',x'00ff'),('one','b',NULL),('two','a',NULL);
        INSERT INTO local_thread_catalog_metadata VALUES(1,5);").unwrap();
    let rows = catalog::capture(Agent::Codex, &root, &["one".into()]).unwrap();
    let count = || {
        db.query_row("SELECT count(*) FROM local_thread_catalog", [], |r| {
            r.get::<_, usize>(0)
        })
        .unwrap()
    };
    catalog::apply(&rows, &root, false).unwrap();
    assert_eq!(count(), 2);
    catalog::apply(&rows, &root, true).unwrap();
    assert_eq!(count(), 3);
    assert_eq!(
        db.query_row(
            "SELECT hex(extra) FROM local_thread_catalog WHERE host_id='a' AND thread_id='one'",
            [],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        "00FF"
    );
    assert_eq!(
        db.query_row(
            "SELECT catalog_revision FROM local_thread_catalog_metadata",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        7
    );
}

#[cfg(feature = "test-support")]
pub fn desktop_cleanup_preserves_the_native_card_and_its_owned_cowork_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let home = store(&root).unwrap();
    let local = "local_12345678-0000-4000-8000-000000000001";
    let cli = "80000000-0000-4000-8000-000000000002";
    for mode in ["claude-code-sessions", "local-agent-mode-sessions"] {
        let base = Path::new(mode).join("acct/org");
        let card = base.join(format!("{local}.json"));
        let original = json!({"sessionId":local,"cliSessionId":cli,"isArchived":false,"createdAt":1000,"title":"fixture","retainedField":{"v":1}});
        write(&root, &card, &serde_json::to_vec(&original).unwrap());
        let folder = base.join("12345678");
        if mode == "local-agent-mode-sessions" {
            write(&root, &folder.join("uploads/fixture.txt"), b"original");
        }
        age(&root);
        let (entries, _) = walk(&home, Agent::ClaudeDesktop, &root).unwrap();
        let file = entries.iter().find(|f| f.path == card).unwrap();
        assert!(eligible(Agent::ClaudeDesktop, file));
        assert_eq!(effect(Agent::ClaudeDesktop, &root, file), Effect::VaryOnly);
        let row = display_row(Agent::ClaudeDesktop, &root, &home, file, &mut 0).unwrap();
        assert_eq!(
            files::plan(&home, &root, Agent::ClaudeDesktop, file, row).err(),
            Some(UNSUPPORTED)
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&home.read(&card).unwrap()).unwrap(),
            original
        );
        if mode == "local-agent-mode-sessions" {
            assert_eq!(
                fs::read(root.join(&folder).join("uploads/fixture.txt")).unwrap(),
                b"original"
            );
        }
        let staging = tempfile::tempdir().unwrap();
        let bin = store(staging.path()).unwrap();
        let plan: files::Manifest = serde_json::from_value(json!({
            "paths": [&card],
            "desktop_card": {"local_id":local,"native_id":cli,"created_at":1000,"was_archived":false}
        })).unwrap();
        let hash = files::save(&bin, &plan).unwrap();
        let stage = std::cell::Cell::new("test");
        let mut archived = original.clone();
        archived["isArchived"] = json!(true);
        bin.write("item-0", serde_json::to_vec(&archived).unwrap())
            .unwrap();
        assert_eq!(
            recover_legacy(&home, &root, &bin, &hash, false, &stage),
            Err(STALE)
        );
        assert!(bin.read("item-0").is_ok());
        home.remove_file(&card).unwrap();
        recover_legacy(&home, &root, &bin, &hash, false, &stage).unwrap();
        assert_eq!(archive::document(&home, &card).unwrap().1, original);
    }
}

#[cfg(feature = "test-support")]
pub fn vary_only_purge_restores_pre_upgrade_staged_files_without_deleting_native_data() {
    const FIXTURE: &str = "VARY_LEGACY_STAGED_VARY_ONLY_FIXTURE";
    let Some(path) = std::env::var_os(FIXTURE) else {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "vary_only_purge_restores_pre_upgrade_staged_files_without_deleting_native_data",
            ])
            .env(FIXTURE, &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("HOME", &root)
            .env("USERPROFILE", &root)
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let fixture = PathBuf::from(path);
    assert!(fixture.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    let agent = Agent::Qoder;
    let root = agent.home().unwrap();
    assert!(root.starts_with(&fixture));
    let rel = PathBuf::from("projects/demo/transcript/legacy.jsonl");
    let body = format!(
        "{}\n",
        json!({"type":"user","sessionId":"legacy","uuid":"u","parentUuid":null,"cwd":"/fixture","message":{"role":"user","content":"Legacy staged prompt"}})
    );
    fs::create_dir_all(root.join("projects/demo/transcript")).unwrap();
    let scope = digest(root.canonicalize().unwrap().to_str().unwrap().as_bytes());
    super::super::super::access::update(agent, Some(&scope)).unwrap();
    let grant = Grant::acquire(agent).unwrap();
    let home = store(&root).unwrap();
    // Simulate a pre-upgrade Qoder recycle-bin entry whose native file was physically staged in `.bin`.
    let key = digest(Uuid::new_v4().as_bytes());
    let bin = files::bin(&home, &key, true).unwrap();
    bin.write("item-0", body.as_bytes()).unwrap();
    let plan = files::Manifest {
        task_scope: String::new(),
        archive: None,
        workbuddy: None,
        qoder: None,
        title: None,
        project: Some("/fixture".into()),
        paths: vec![rel.clone()],
        catalogs: Vec::new(),
    };
    let hash = files::save(&bin, &plan).unwrap();
    drop(bin);
    let mut index = load(&grant).unwrap();
    index.insert(
        "legacy".into(),
        Some(Deleted {
            key: key.clone(),
            native_key: None,
            deleted_at: 1,
            root_index: 0,
            gateway_cutoff: Some(1),
            manifest: Some(hash),
            phase: Phase::Ready,
        }),
    );
    save_index(&grant, &index).unwrap();
    let entry = list(agent, str::to_owned).unwrap().entries.pop().unwrap();
    assert_eq!(entry.cleanup_effect, Effect::VaryOnly);
    assert_eq!(entry.title.as_deref(), Some("Legacy staged prompt"));
    assert!(!root.join(&rel).exists());
    let receipt = fs::read(grant_index_path(&grant)).unwrap();
    let bin = || files::bin(&home, &key, false).unwrap();
    let manifest = bin().read("manifest.json").unwrap();
    let check_pending = || {
        assert_eq!(bin().read("item-0").unwrap(), body.as_bytes());
        assert_eq!(fs::read(grant_index_path(&grant)).unwrap(), receipt);
        assert_eq!(list(agent, str::to_owned).unwrap().entries.len(), 1);
    };
    for action in [restore, purge] {
        fs::write(root.join(&rel), b"new native file").unwrap();
        assert_eq!(action(entry.reference.clone()), Err(STALE));
        assert_eq!(fs::read(root.join(&rel)).unwrap(), b"new native file");
        check_pending();
        fs::remove_file(root.join(&rel)).unwrap();

        bin().write("manifest.json", b"damaged").unwrap();
        assert_eq!(action(entry.reference.clone()), Err(STALE));
        check_pending();
        bin().remove_file("manifest.json").unwrap();
        assert!(action(entry.reference.clone()).is_err());
        check_pending();
        bin().remove_file("item-0").unwrap();
        assert_eq!(action(entry.reference.clone()), Err(STALE));
        assert_eq!(fs::read(grant_index_path(&grant)).unwrap(), receipt);
        bin().write("item-0", body.as_bytes()).unwrap();
        bin().write("manifest.json", &manifest).unwrap();
    }
    bin().write("item-9", b"unlisted").unwrap();
    assert_eq!(purge(entry.reference.clone()), Err(STALE));
    assert_eq!(bin().read("item-9").unwrap(), b"unlisted");
    assert_eq!(bin().read("manifest.json").unwrap(), manifest);
    bin().remove_file("item-9").unwrap();
    // An interruption after moving the file can leave the native catalog unavailable.
    let db_path = root.join("session_search.sqlite");
    let db = Connection::open(&db_path).unwrap();
    db.execute_batch(
        "CREATE TABLE session_docs(session_id TEXT PRIMARY KEY, content TEXT);
        INSERT INTO session_docs VALUES ('legacy', 'original');",
    )
    .unwrap();
    let mut plan = plan;
    plan.catalogs = catalog::capture(Agent::Grok, &root, &["legacy".into()]).unwrap();
    db.execute_batch("UPDATE session_docs SET content='replacement'")
        .unwrap();
    bin().remove_file("manifest.json").unwrap();
    let hash = files::save(&bin(), &plan).unwrap();
    index.get_mut("legacy").unwrap().as_mut().unwrap().manifest = Some(hash.clone());
    save_index(&grant, &index).unwrap();
    for action in [restore, purge] {
        assert_eq!(action(entry.reference.clone()), Err(STALE));
        assert!(files::read(&bin(), &hash).is_ok());
        assert_eq!(fs::read_to_string(root.join(&rel)).unwrap(), body);
        assert_eq!(
            load(&grant).unwrap()["legacy"]
                .as_ref()
                .unwrap()
                .manifest
                .as_ref(),
            Some(&hash)
        );
    }
    db.execute_batch("DELETE FROM session_docs").unwrap();
    // Purging a VaryAI-only entry must return the staged native file back to disk rather than deleting it.
    purge(entry.reference.clone()).unwrap();
    assert!(plan.catalogs[0].original(&root));
    assert!(list(agent, str::to_owned).unwrap().entries.is_empty());
    assert_eq!(fs::read_to_string(root.join(&rel)).unwrap(), body);
    assert!(hides_native(&load(&grant).unwrap(), "legacy"));
    assert!(files::bin(&home, &key, false).is_err());
    // Simulate a crash after removing the empty directory but before saving the final index.
    index.get_mut("legacy").unwrap().as_mut().unwrap().phase = Phase::Restored;
    save_index(&grant, &index).unwrap();
    restore(entry.reference).unwrap();
    assert!(!hides_native(&load(&grant).unwrap(), "legacy"));
    assert_eq!(fs::read_to_string(root.join(&rel)).unwrap(), body);
}

#[cfg(feature = "test-support")]
pub fn kimi_cleanup_archives_restores_and_purges_only_the_selected_session() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = store(root).unwrap();
    let bin_dir = tempfile::tempdir().unwrap();
    let bin = store(bin_dir.path()).unwrap();
    let session = Path::new("sessions/work/session_case");
    let state = session.join("state.json");
    let original =
        json!({"id":"session_case","createdAt":1001,"archived":false,"custom":{"fixture":true}});
    let journal = session.join("agents/main/wire.jsonl");
    write(root, &state, original.to_string().as_bytes());
    write(root, &journal, b"fixture context");
    let sibling = Path::new("sessions/work/session_other/state.json");
    write(root, sibling, b"{}");
    let file = FileEntry {
        codex_pages: Vec::new(),
        id: "session_case".into(),
        key: "fixture".into(),
        path: state.clone(),
        modified: 0,
        summary: Some((Some("Fixture".into()), None)),
        archived: false,
        model: None,
    };
    let plan = || {
        files::plan(
            &home,
            root,
            Agent::Kimi,
            &file,
            display_row(Agent::Kimi, root, &home, &file, &mut 0).unwrap(),
        )
    };
    assert!(matches!(plan(), Err("sessionHistory.nativeActive")));
    age(root);
    let lock = Path::new("locks/sessions/session_case.lock");
    write(root, lock, b"fixture");
    assert!(matches!(plan(), Err("sessionHistory.nativeActive")));
    fs::remove_file(root.join(lock)).unwrap();
    let manifest = plan().unwrap();
    assert_eq!(manifest.paths, [session]);
    let card = manifest.archive.as_ref().unwrap();
    card.set_archived(&home, session, true).unwrap();
    let read = || {
        serde_json::from_slice::<serde_json::Value>(&fs::read(root.join(&state)).unwrap()).unwrap()
    };
    assert_eq!(read()["archived"], true);
    compression::pack_fixture(&root.join(&state));
    card.set_archived(&home, session, false).unwrap();
    assert_eq!(read(), original);
    assert_eq!(fs::read(root.join(&journal)).unwrap(), b"fixture context");
    assert!(card.verify_purge(&home, &bin, &manifest.paths).is_err());
    write(
        root,
        &state,
        br#"{"id":"session_other","createdAt":1001,"archived":true}"#,
    );
    assert!(card.verify_purge(&home, &bin, &manifest.paths).is_err());
    assert!(card.set_archived(&home, session, false).is_err());
    write(root, &state, original.to_string().as_bytes());
    card.set_archived(&home, session, true).unwrap();
    write(root, lock, b"fixture");
    assert_eq!(
        card.verify_purge(&home, &bin, &manifest.paths),
        Err("sessionHistory.nativeActive")
    );
    fs::remove_file(root.join(lock)).unwrap();
    compression::pack_fixture(&root.join(&state));
    card.verify_purge(&home, &bin, &manifest.paths).unwrap();
    files::transfer(&home, &bin, &manifest, false, |_| false).unwrap();
    card.verify_purge(&home, &bin, &manifest.paths).unwrap();
    assert!(bin_dir
        .path()
        .join("item-0/agents/main/wire.jsonl")
        .is_file());
    assert!(!root.join(session).exists());
    assert!(root.join(sibling).is_file());
}

#[cfg(feature = "test-support")]
pub fn codex_recycle_titles_preserve_native_card_names_and_recover_legacy_receipts() {
    const FIXTURE: &str = "VARY_CODEX_TRASH_TITLE_FIXTURE";
    let Some(path) = std::env::var_os(FIXTURE) else {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "codex_recycle_titles_preserve_native_card_names_and_recover_legacy_receipts",
            ])
            .env(FIXTURE, &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("HOME", &root)
            .env("CODEX_HOME", root.join("codex"))
            .env_remove("CODEX_SQLITE_HOME")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let fixture = PathBuf::from(path);
    assert!(fixture.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    let root = Agent::Codex.home().unwrap();
    assert!(root.starts_with(&fixture));
    fs::create_dir_all(&root).unwrap();
    let db = Connection::open(root.join(varyai_backend::codex_state_db::CODEX_STATE_DB_FILENAME))
        .unwrap();
    db.execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY,name TEXT,title TEXT,model TEXT)")
        .unwrap();
    for (kind, packed) in [
        ("explicit", false),
        ("index", true),
        ("generated", false),
        ("prompt", true),
    ] {
        let id = Uuid::new_v4().to_string();
        let path = PathBuf::from(format!("sessions/rollout-{id}.jsonl"));
        let turns = [Turn::text("user", "Synthetic prompt title", "")];
        write(
            &root,
            &path,
            &native::encode(Agent::Codex, &id, "/fixture", "test", &turns).unwrap(),
        );
        if packed {
            compression::pack_fixture(&root.join(&path));
        }
        let expected = match kind {
            "explicit" => "Synthetic explicit title",
            "index" => "Synthetic index title",
            "generated" => "Synthetic generated title",
            _ => "Synthetic prompt title",
        };
        if kind != "prompt" {
            db.execute(
                "INSERT INTO threads VALUES(?1,?2,'Synthetic generated title',NULL)",
                rusqlite::params![id, (kind == "explicit").then_some(expected)],
            )
            .unwrap();
            write(
                &root,
                Path::new("session_index.jsonl"),
                format!(
                    "{}\n",
                    json!({"id":id,"thread_name":"Synthetic index title"})
                )
                .as_bytes(),
            );
            if kind == "generated" {
                fs::remove_file(root.join("session_index.jsonl")).unwrap();
            }
        } else {
            let _ = fs::remove_file(root.join("session_index.jsonl"));
        }
        age(&root);
        let scope = digest(root.canonicalize().unwrap().to_str().unwrap().as_bytes());
        super::super::super::access::update(Agent::Codex, Some(&scope)).unwrap();
        let card = super::super::list(Agent::Codex, 0, None)
            .unwrap()
            .rows
            .into_iter()
            .find(|row| row.native_id == id)
            .unwrap();
        assert_eq!(card.title.as_deref(), Some(expected), "{kind} history");
        move_sessions(Agent::Codex, vec![card.reference.clone()]).unwrap();
        let read = || {
            list(Agent::Codex, str::to_owned)
                .unwrap()
                .entries
                .into_iter()
                .find(|entry| {
                    entry
                        .native_reference
                        .as_ref()
                        .is_some_and(|reference| reference.key == card.reference.key)
                })
                .unwrap()
        };
        let entry = read();
        assert_eq!(entry.title, card.title, "{kind} recycle");
        let grant = Grant::acquire(Agent::Codex).unwrap();
        let mut index = load(&grant).unwrap();
        let deleted = index.get_mut(&id).unwrap().as_mut().unwrap();
        let bin = files::bin(&store(&root).unwrap(), &deleted.key, false).unwrap();
        let mut plan = files::read(&bin, deleted.manifest.as_deref().unwrap()).unwrap();
        assert!(codex::legacy_title(
            &root,
            &store(&root).unwrap(),
            &bin,
            &plan,
            &Uuid::new_v4().to_string()
        )
        .is_none());
        db.execute(
            "UPDATE threads SET name='Later synthetic title' WHERE id=?1",
            [&id],
        )
        .unwrap();
        assert_eq!(read().title, card.title, "stored title must remain stable");
        db.execute(
            "UPDATE threads SET name=?1 WHERE id=?2",
            rusqlite::params![(kind == "explicit").then_some(expected), id],
        )
        .unwrap();
        plan.title = None;
        bin.remove_file("manifest.json").unwrap();
        deleted.manifest = Some(files::save(&bin, &plan).unwrap());
        save_index(&grant, &index).unwrap();
        let before = bin.read("manifest.json").unwrap();
        assert_eq!(read().title, card.title, "{kind} legacy");
        assert_eq!(bin.read("manifest.json").unwrap(), before);
        let staged = bin.read("item-0").unwrap();
        bin.write("item-0", b"malformed synthetic journal\n")
            .unwrap();
        assert_eq!(read().title, None, "staged identity is required");
        bin.write("item-0", &staged).unwrap();
        // Windows cannot remove the restored bin while this fixture owns its handle.
        drop(bin);
        restore(entry.reference).unwrap();
        let restored = super::super::list(Agent::Codex, 0, None)
            .unwrap()
            .rows
            .into_iter()
            .find(|row| row.native_id == id)
            .unwrap();
        assert_eq!(restored.title, card.title, "{kind} restore");
    }
}

#[cfg(test)]
#[test]
fn gemini_large_journal_recycle_card_keeps_the_list_prompt_title() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let path = Path::new("tmp/project/chats/session-fixture.jsonl");
    let records = [
        json!({"sessionId":"fixture"}),
        json!({"id":"setup","type":"user","content":format!("<session_context>{}</session_context>","x".repeat(HEAD))}),
        json!({"id":"question","type":"user","content":"Synthetic visible question"}),
        json!({"id":"answer","type":"gemini","content":"Synthetic reply","model":"fixture"}),
    ];
    write(
        root,
        path,
        records
            .iter()
            .map(|record| format!("{record}\n"))
            .collect::<String>()
            .as_bytes(),
    );
    let home = store(root).unwrap();
    let card = list_page(
        Agent::Gemini,
        0,
        &[(root, home.try_clone().unwrap())],
        &Index::new(),
        None,
    )
    .unwrap()
    .rows
    .pop()
    .unwrap();
    let file = walk(&home, Agent::Gemini, root).unwrap().0.pop().unwrap();
    let recycled = display_row(
        Agent::Gemini,
        root,
        &home,
        &file,
        &mut title_budget(Agent::Gemini),
    )
    .unwrap();
    assert_eq!(card.title.as_deref(), Some("Synthetic visible question"));
    assert_eq!(recycled.title, card.title);
}

#[cfg(feature = "test-support")]
pub fn gemini_and_grok_never_downgrade_active_sessions_and_upgrade_legacy_receipts() {
    const FIXTURE: &str = "VARY_GEMINI_GROK_NATIVE_PURGE_FIXTURE";
    let Some(path) = std::env::var_os(FIXTURE) else {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "gemini_and_grok_never_downgrade_active_sessions_and_upgrade_legacy_receipts",
            ])
            .env(FIXTURE, &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("HOME", &root)
            .env("USERPROFILE", &root)
            .env("GEMINI_CLI_HOME", root.join(".gemini-home"))
            .env("GROK_HOME", root.join(".grok"))
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let fixture = PathBuf::from(path);
    assert!(fixture.starts_with(std::env::temp_dir().canonicalize().unwrap()));

    // 1. Gemini: fresh session rejects move with nativeActive; pre-existing manifest-less receipt shows NativeRecycle and purges natively.
    {
        let agent = Agent::Gemini;
        let root = agent.home().unwrap();
        assert!(root.starts_with(&fixture));
        let target = root.join("tmp/project/chats/session-2026-12-18T02-52-3c3ebe1c.jsonl");
        let neighbor = root.join("tmp/project/chats/session-2026-12-18T02-50-neighbor1.jsonl");
        let write_gemini = |p: &Path, id: &str| {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            let lines = format!(
                "{}\n{}\n",
                json!({"sessionId":id}),
                json!({"id":"u1","type":"user","content":"Synthetic prompt"})
            );
            fs::write(p, lines).unwrap();
        };
        write_gemini(&target, "3c3ebe1c");
        write_gemini(&neighbor, "neighbor1");
        let scope = digest(root.canonicalize().unwrap().to_str().unwrap().as_bytes());
        super::super::super::access::update(agent, Some(&scope)).unwrap();
        let row = super::super::list(agent, 0, None)
            .unwrap()
            .rows
            .into_iter()
            .find(|r| r.native_id == "3c3ebe1c")
            .unwrap();
        assert_eq!(row.cleanup_effect, Effect::NativeRecycle);
        // Active (< 60s) session must fail closed rather than silently downgrading to VaryOnly.
        assert_eq!(
            move_sessions(agent, vec![row.reference.clone()]),
            Err("sessionHistory.nativeActive")
        );
        assert!(list(agent, str::to_owned).unwrap().entries.is_empty());

        // Simulate an existing manifest-less Gemini receipt created by an older build.
        let grant = Grant::acquire(agent).unwrap();
        let key = digest(Uuid::new_v4().as_bytes());
        let mut index = load(&grant).unwrap();
        index.insert(
            "3c3ebe1c".into(),
            Some(Deleted {
                key: key.clone(),
                native_key: Some(row.reference.key),
                deleted_at: 1,
                root_index: 0,
                gateway_cutoff: None,
                manifest: None,
                phase: Phase::Ready,
            }),
        );
        save_index(&grant, &index).unwrap();
        let entry = list(agent, str::to_owned).unwrap().entries.pop().unwrap();
        assert_eq!(entry.cleanup_effect, Effect::NativeRecycle);
        // Still active (< 60s): purge must fail closed rather than silently dropping only VaryAI record.
        assert_eq!(
            purge(entry.reference.clone()),
            Err("sessionHistory.nativeActive")
        );
        assert!(target.exists());
        // Once idle, purge upgrades and deletes the native file while preserving neighbor.
        age(&root);
        purge(entry.reference).unwrap();
        assert!(!target.exists());
        assert!(neighbor.exists());
        assert!(list(agent, str::to_owned).unwrap().entries.is_empty());
    }

    // 2. Grok: fresh session rejects move with nativeActive; pre-existing manifest-less receipt shows NativeRecycle and deletes folder + search row.
    {
        let agent = Agent::Grok;
        let root = agent.home().unwrap();
        assert!(root.starts_with(&fixture));
        let target_id = Uuid::new_v4().to_string();
        let neighbor_id = Uuid::new_v4().to_string();
        let write_grok = |id: &str| {
            let dir = root.join("project").join(id);
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("summary.json"),
                json!({"info":{"id":id,"cwd":"/fixture"}}).to_string(),
            )
            .unwrap();
            fs::write(
                dir.join("updates.jsonl"),
                json!({"method":"session/update","params":{"sessionId":id,"update":{"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"Synthetic prompt"}}}}).to_string(),
            )
            .unwrap();
            dir
        };
        let target_dir = write_grok(&target_id);
        let neighbor_dir = write_grok(&neighbor_id);
        let db = Connection::open(root.join("session_search.sqlite")).unwrap();
        db.execute_batch("CREATE TABLE session_docs(session_id TEXT PRIMARY KEY)")
            .unwrap();
        db.execute("INSERT INTO session_docs VALUES (?1)", [&target_id])
            .unwrap();
        db.execute("INSERT INTO session_docs VALUES (?1)", [&neighbor_id])
            .unwrap();
        let scope = digest(root.canonicalize().unwrap().to_str().unwrap().as_bytes());
        super::super::super::access::update(agent, Some(&scope)).unwrap();
        let row = super::super::list(agent, 0, None)
            .unwrap()
            .rows
            .into_iter()
            .find(|r| r.native_id == target_id)
            .unwrap();
        assert_eq!(row.cleanup_effect, Effect::NativeRecycle);
        assert_eq!(
            move_sessions(agent, vec![row.reference.clone()]),
            Err("sessionHistory.nativeActive")
        );
        assert!(list(agent, str::to_owned).unwrap().entries.is_empty());

        // Simulate an existing manifest-less Grok receipt created by an older build.
        let grant = Grant::acquire(agent).unwrap();
        let key = digest(Uuid::new_v4().as_bytes());
        let mut index = load(&grant).unwrap();
        index.insert(
            target_id.clone(),
            Some(Deleted {
                key: key.clone(),
                native_key: Some(row.reference.key),
                deleted_at: 1,
                root_index: 0,
                gateway_cutoff: None,
                manifest: None,
                phase: Phase::Ready,
            }),
        );
        save_index(&grant, &index).unwrap();
        let entry = list(agent, str::to_owned).unwrap().entries.pop().unwrap();
        assert_eq!(entry.cleanup_effect, Effect::NativeRecycle);
        assert_eq!(
            purge(entry.reference.clone()),
            Err("sessionHistory.nativeActive")
        );
        assert!(target_dir.exists());
        age(&root);
        purge(entry.reference).unwrap();
        assert!(!target_dir.exists());
        assert!(neighbor_dir.exists());
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM session_docs WHERE session_id=?1",
                [&target_id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM session_docs WHERE session_id=?1",
                [&neighbor_id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
        assert!(list(agent, str::to_owned).unwrap().entries.is_empty());
    }
}
