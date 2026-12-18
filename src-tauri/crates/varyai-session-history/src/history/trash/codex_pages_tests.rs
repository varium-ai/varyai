#![allow(dead_code)]
use super::*;
use rusqlite::Connection;
use serde_json::json;

#[cfg(feature = "test-support")]
pub fn paginated_codex_family_includes_compression_and_explicit_workers_but_not_forks() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    fs::create_dir_all(root.join("sessions")).unwrap();
    let id = Uuid::new_v4().to_string();
    let worker = Uuid::new_v4().to_string();
    let fork = Uuid::new_v4().to_string();
    let page = Uuid::new_v4().to_string();
    let path = PathBuf::from(format!("sessions/rollout-{id}_{page}.jsonl"));
    let worker_path = PathBuf::from(format!(
        "sessions/rollout-{worker}_{}.jsonl",
        Uuid::new_v4()
    ));
    let fork_path = PathBuf::from(format!("sessions/rollout-{fork}.jsonl"));
    let header = json!({"type":"session_meta","payload":{"id":id,"history_mode":"paginated","history_base":null}});
    let bytes = format!("{header}\n");
    fs::write(root.join(&path), &bytes).unwrap();
    let packed = PathBuf::from(format!("{}.zst", path.display()));
    fs::write(
        root.join(&packed),
        zstd::encode_all(bytes.as_bytes(), 1).unwrap(),
    )
    .unwrap();
    fs::write(root.join(&worker_path), format!("{}\n",json!({"type":"session_meta","payload":{"id":worker,"history_mode":"paginated","source":{"subagent":{"thread_spawn":{"parent_thread_id":id}}}}}))).unwrap();
    fs::write(
        root.join(&fork_path),
        format!(
            "{}\n",
            json!({"type":"session_meta","payload":{"id":fork,"forked_from_id":id}})
        ),
    )
    .unwrap();
    let home = store(&root).unwrap();
    let selected = walk(&home, Agent::Codex, &root)
        .unwrap()
        .0
        .into_iter()
        .find(|f| f.id == id)
        .unwrap();
    let owned = codex::owned(&home, &root, &selected).unwrap();
    assert_eq!(owned.len(), 3);
    for p in [&path, &packed, &worker_path] {
        assert!(owned.iter().any(|(_, found)| found == p));
    }
    assert!(!owned.iter().any(|(_, found)| found == &fork_path));
    for p in [&path, &packed, &worker_path, &fork_path] {
        super::super::trash_tests::idle(&root.join(p));
    }
    let plan = || {
        files::plan(
            &home,
            &root,
            Agent::Codex,
            &selected,
            display_row(Agent::Codex, &root, &home, &selected, &mut 0).unwrap(),
        )
    };
    assert!(plan().is_ok());
    // A live worker blocks the entire operation without downgrading it to hiding.
    fs::write(root.join(&worker_path),format!("{}\n",json!({"type":"session_meta","payload":{"id":worker,"history_mode":"paginated","source":{"subagent":{"thread_spawn":{"parent_thread_id":id}}}}}))).unwrap();
    assert!(matches!(plan(), Err("sessionHistory.nativeActive")));
    // Missing continuation ancestry must leave every source artifact untouched.
    let mut bad = header.clone();
    bad["payload"]["history_base"] = json!({"thread_id":Uuid::new_v4().to_string(),"end_ordinal_exclusive":2,"end_byte_offset":20});
    fs::write(root.join(&path), format!("{bad}\n")).unwrap();
    assert!(codex::owned(&home, &root, &selected).is_err());
    assert!(root.join(&path).exists());
    assert!(root.join(&worker_path).exists());
}

#[cfg(test)]
#[test]
fn paginated_codex_purge_checks_selector_and_missing_page_before_deleting_rows() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let staging = tempfile::tempdir().unwrap();
    let bin = store(staging.path()).unwrap();
    fs::write(
        root.join("config.toml"),
        toml::to_string(&BTreeMap::from([("sqlite_home", &root)])).unwrap(),
    )
    .unwrap();
    let id = Uuid::new_v4().to_string();
    let paths: Vec<_> = (0..2)
        .map(|_| PathBuf::from(format!("sessions/rollout-{id}_{}.jsonl", Uuid::new_v4())))
        .collect();
    for slot in 0..2 {
        fs::write(
            staging.path().join(format!("item-{slot}")),
            format!(
                "{}\n",
                json!({"type":"session_meta","payload":{"id":id,"history_mode":"paginated"}})
            ),
        )
        .unwrap();
    }
    let plan = files::Manifest {
        task_scope: String::new(),
        archive: None,
        title: None,
        project: None,
        paths: paths.clone(),
        catalogs: vec![],
        workbuddy: None,
        qoder: None,
    };
    let db = Connection::open(root.join(varyai_backend::codex_state_db::CODEX_STATE_DB_FILENAME))
        .unwrap();
    db.execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY,rollout_path TEXT)")
        .unwrap();
    db.execute(
        "INSERT INTO threads VALUES(?1,?2)",
        rusqlite::params![id, root.join("sessions/recreated.jsonl").to_string_lossy()],
    )
    .unwrap();
    assert!(codex::purge(&root, &bin, &plan, || panic!(
        "identity failure must precede irreversible cleanup"
    ))
    .is_err());
    db.execute(
        "UPDATE threads SET rollout_path=?2 WHERE id=?1",
        rusqlite::params![id, root.join(&paths[1]).to_string_lossy()],
    )
    .unwrap();
    codex::recoverable(&root, &bin, &plan).unwrap();
    fs::remove_file(staging.path().join("item-0")).unwrap();
    assert!(codex::purge(&root, &bin, &plan, || panic!(
        "missing evidence cannot delete a surviving thread"
    ))
    .is_err());
    assert_eq!(
        db.query_row("SELECT count(*) FROM threads", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    db.execute("DELETE FROM threads", []).unwrap();
    codex::purge(&root, &bin, &plan, || Ok(())).unwrap();
    assert!(codex::recoverable(&root, &bin, &plan).is_err());
}

#[cfg(feature = "test-support")]
pub fn paginated_codex_recycle_restore_and_purge_own_every_page_not_neighbor() {
    const FIXTURE: &str = "VARY_CODEX_PAGE_TRASH_FIXTURE";
    let Some(path) = std::env::var_os(FIXTURE) else {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "paginated_codex_recycle_restore_and_purge_own_every_page_not_neighbor",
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
    let root = Agent::Codex.home().unwrap();
    assert!(root.starts_with(&fixture));
    fs::create_dir_all(root.join("sessions")).unwrap();
    let db = Connection::open(root.join(varyai_backend::codex_state_db::CODEX_STATE_DB_FILENAME))
        .unwrap();
    db.execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY,rollout_path TEXT,history_mode TEXT,model_provider TEXT); CREATE TABLE thread_read_receipts(thread_id TEXT);").unwrap();
    for (separator, single, legacy) in [
        ('_', false, false),
        ('.', false, false),
        ('_', true, false),
        ('.', true, true),
    ] {
        let id = Uuid::new_v4().to_string();
        let page = Uuid::new_v4().to_string();
        let old = Uuid::new_v4().to_string();
        let neighbor = Uuid::new_v4().to_string();
        let primary = PathBuf::from(format!("sessions/rollout-{id}.jsonl"));
        let continuation = PathBuf::from(format!("sessions/rollout-{id}{separator}{page}.jsonl"));
        let replacement = PathBuf::from(format!("sessions/rollout-{id}{separator}{old}.jsonl"));
        let other = PathBuf::from(format!("sessions/rollout-{neighbor}.jsonl"));
        let head = json!({"ordinal":0,"type":"session_meta","payload":{"id":id,"cwd":"/fixture","history_mode":"paginated","history_base":null}});
        let user = json!({"ordinal":1,"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Synthetic greeting"}]}});
        let body = format!("{head}\n{user}\n");
        fs::write(root.join(&primary), &body).unwrap();
        let child = json!({"ordinal":2,"type":"session_meta","payload":{"id":id,"cwd":"/fixture","history_mode":"paginated","history_base":{"thread_id":id,"end_ordinal_exclusive":2,"end_byte_offset":body.len()}}});
        let reply = json!({"ordinal":3,"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Synthetic reply"}]}});
        fs::write(root.join(&continuation), format!("{child}\n{reply}\n")).unwrap();
        fs::write(root.join(&replacement), format!("{head}\n")).unwrap();
        fs::write(
            root.join(&other),
            format!(
                "{}\n",
                json!({"type":"session_meta","payload":{"id":neighbor}})
            ),
        )
        .unwrap();
        db.execute(
            "INSERT INTO threads VALUES(?1,?2,'paginated','fixture')",
            rusqlite::params![id, root.join(&continuation).to_string_lossy()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO threads VALUES(?1,?2,'legacy','fixture')",
            rusqlite::params![neighbor, root.join(&other).to_string_lossy()],
        )
        .unwrap();
        db.execute("INSERT INTO thread_read_receipts VALUES(?1)", [&id])
            .unwrap();
        for p in [&primary, &continuation, &replacement, &other] {
            super::super::trash_tests::idle(&root.join(p));
        }
        let scope = digest(root.canonicalize().unwrap().to_str().unwrap().as_bytes());
        super::super::super::access::update(Agent::Codex, Some(&scope)).unwrap();
        let card = super::super::list(Agent::Codex, 0, None)
            .unwrap()
            .rows
            .into_iter()
            .find(|row| row.native_id == id)
            .unwrap();
        assert_eq!(card.cleanup_effect, Effect::NativeRecycle);
        if single {
            fs::remove_file(root.join(&primary)).unwrap();
            fs::remove_file(root.join(&continuation)).unwrap();
            fs::write(root.join(&replacement), &body).unwrap();
            super::super::trash_tests::idle(&root.join(&replacement));
            db.execute(
                "UPDATE threads SET rollout_path=?2 WHERE id=?1",
                rusqlite::params![id, root.join(&replacement).to_string_lossy()],
            )
            .unwrap();
        }
        let worker = Uuid::new_v4().to_string();
        let worker_path = PathBuf::from(format!(
            "sessions/rollout-{worker}_{}.jsonl",
            Uuid::new_v4()
        ));
        let packed = PathBuf::from(format!("{}.zst", continuation.display()));
        if !single {
            let worker_header = json!({"type":"session_meta","payload":{"id":worker,"history_mode":"paginated","source":{"subagent":{"thread_spawn":{"parent_thread_id":id}}}}});
            fs::write(root.join(&worker_path), format!("{worker_header}\n")).unwrap();
            fs::write(
                root.join(&packed),
                zstd::encode_all(fs::read(root.join(&continuation)).unwrap().as_slice(), 1)
                    .unwrap(),
            )
            .unwrap();
            for p in [&worker_path, &packed] {
                super::super::trash_tests::idle(&root.join(p));
            }
            db.execute(
                "INSERT INTO threads VALUES(?1,?2,'paginated','fixture')",
                rusqlite::params![worker, root.join(&worker_path).to_string_lossy()],
            )
            .unwrap();
            db.execute("INSERT INTO thread_read_receipts VALUES(?1)", [&worker])
                .unwrap();
        }
        let owned: Vec<_> = if single {
            vec![&replacement]
        } else {
            vec![&primary, &continuation, &replacement, &worker_path, &packed]
        };
        let card = super::super::list(Agent::Codex, 0, None)
            .unwrap()
            .rows
            .into_iter()
            .find(|row| row.native_id == id)
            .unwrap();
        let originals: Vec<_> = owned
            .iter()
            .map(|p| fs::read(root.join(p)).unwrap())
            .collect();
        fs::write(root.join(owned[0]), &originals[0]).unwrap();
        assert_eq!(
            move_sessions(Agent::Codex, vec![card.reference.clone()]),
            Err("sessionHistory.nativeActive")
        );
        assert!(!hides_native(
            &load(&Grant::acquire(Agent::Codex).unwrap()).unwrap(),
            &id
        ));
        super::super::trash_tests::idle(&root.join(owned[0]));
        move_sessions(Agent::Codex, vec![card.reference.clone()]).unwrap();
        let entry = list(Agent::Codex, str::to_owned)
            .unwrap()
            .entries
            .pop()
            .unwrap();
        assert_eq!(entry.cleanup_effect, Effect::NativeRecycle);
        for p in &owned {
            assert!(!root.join(p).exists());
        }
        assert!(root.join(&other).exists());
        fs::write(root.join(owned[0]), b"synthetic replacement").unwrap();
        assert!(restore(entry.reference.clone()).is_err());
        assert_eq!(
            fs::read(root.join(owned[0])).unwrap(),
            b"synthetic replacement"
        );
        fs::remove_file(root.join(owned[0])).unwrap();
        restore(entry.reference).unwrap();
        for (p, bytes) in owned.iter().zip(&originals) {
            assert_eq!(&fs::read(root.join(p)).unwrap(), bytes);
        }
        if legacy {
            let grant = Grant::acquire(Agent::Codex).unwrap();
            let mut index = load(&grant).unwrap();
            index.insert(
                id.clone(),
                Some(Deleted {
                    key: digest(Uuid::new_v4().as_bytes()),
                    native_key: Some(card.reference.key.clone()),
                    deleted_at: now(),
                    root_index: 0,
                    gateway_cutoff: None,
                    manifest: None,
                    phase: Phase::Ready,
                }),
            );
            save_index(&grant, &index).unwrap();
            let entry = list(Agent::Codex, str::to_owned)
                .unwrap()
                .entries
                .pop()
                .unwrap();
            let staged_away = root.join("unavailable-fixture.jsonl");
            fs::rename(root.join(owned[0]), &staged_away).unwrap();
            assert_eq!(
                list(Agent::Codex, str::to_owned)
                    .unwrap()
                    .entries
                    .pop()
                    .unwrap()
                    .cleanup_effect,
                Effect::NativeRecycle
            );
            assert!(purge(entry.reference.clone()).is_err());
            assert!(load(&grant).unwrap()[&id]
                .as_ref()
                .unwrap()
                .manifest
                .is_none());
            fs::rename(&staged_away, root.join(owned[0])).unwrap();
        } else {
            move_sessions(Agent::Codex, vec![card.reference]).unwrap();
        }
        let entry = list(Agent::Codex, str::to_owned)
            .unwrap()
            .entries
            .pop()
            .unwrap();
        assert_eq!(entry.cleanup_effect, Effect::NativeRecycle);
        purge(entry.reference).unwrap();
        assert_eq!(
            db.query_row("SELECT count(*) FROM threads WHERE id=?1", [&worker], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM thread_read_receipts WHERE thread_id=?1",
                [&worker],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM threads WHERE id=?1", [&id], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM thread_read_receipts WHERE thread_id=?1",
                [&id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM threads WHERE id=?1",
                [&neighbor],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
        assert!(root.join(&other).exists());
    }
}
