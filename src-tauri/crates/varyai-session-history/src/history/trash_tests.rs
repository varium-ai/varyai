//! Run the public history paths with real grants in a process with disposable homes.
#![allow(dead_code)]
use super::*;
use std::{fs, process::Command};
use varyai_backend::proxy::intent::trace::Store;

pub(super) fn idle(path: &Path) {
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_WRITE_ATTRIBUTES,
        };
        opts.access_mode(FILE_WRITE_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    }
    opts.open(path)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(180))
        .unwrap();
}

fn write_session(agent: Agent, root: &Path, id: &str, users: usize) -> PathBuf {
    let path = match agent {
        Agent::Codex => root.join(format!("sessions/rollout-{id}.jsonl")),
        Agent::Claude => root.join(format!("projects/example/{id}.jsonl")),
        _ => panic!("unexpected native fixture format"),
    };
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut turns = vec![Turn::text("user", "Synthetic title", ""); users];
    turns.push(Turn::text("assistant", "Private fixture body", ""));
    fs::write(
        &path,
        native::encode(agent, id, "/example", "test", &turns).unwrap(),
    )
    .unwrap();
    idle(&path);
    path
}

#[cfg(feature = "test-support")]
pub fn unsupported_native_deletion_still_supports_recycle_restore_and_local_purge() {
    const FIXTURE: &str = "VARY_VISIBILITY_RECYCLE_FIXTURE";
    let Some(root) = std::env::var_os(FIXTURE) else {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "unsupported_native_deletion_still_supports_recycle_restore_and_local_purge",
            ])
            .env(FIXTURE, &root)
            .env("HOME", &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("XDG_DATA_HOME", root.join("data"))
            .env("APPDATA", root.join("AppData/Roaming"))
            .env("LOCALAPPDATA", root.join("AppData/Local"))
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let isolated = PathBuf::from(root);
    assert!(isolated.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    for agent in [Agent::T3code, Agent::DoubaoWork] {
        let root = agent.home().unwrap();
        assert!(root.starts_with(&isolated));
        fs::create_dir_all(&root).unwrap();
        let native_path = if agent == Agent::T3code {
            let path = root.join("state.sqlite");
            let db = rusqlite::Connection::open(&path).unwrap();
            db.execute_batch("CREATE TABLE projection_threads(thread_id,title,updated_at,deleted_at); INSERT INTO projection_threads VALUES('s','Synthetic',1,NULL); CREATE TABLE projection_thread_messages(thread_id,role,text,created_at,message_id); INSERT INTO projection_thread_messages VALUES('s','user','Synthetic prompt','1','m');").unwrap();
            path
        } else {
            let path = root.join("Default/.doubaowork/agent_mode/workspace/.sessions/123/agents/m_fixture/system/trajectory.jsonl");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(
                &path,
                "{\"role\":\"user\",\"content\":\"Synthetic prompt\"}\n",
            )
            .unwrap();
            path
        };
        idle(&native_path);
        let original = fs::read(&native_path).unwrap();
        crate::access::list().unwrap();
        let scope = digest(root.canonicalize().unwrap().to_str().unwrap().as_bytes());
        crate::access::update(agent, Some(&scope)).unwrap();
        let rows = list(agent, 0, None).unwrap().rows;
        assert_eq!(rows.len(), 1, "{agent:?}");
        assert!(rows[0].trashable);
        assert_eq!(rows[0].cleanup_effect, trash::Effect::VaryOnly);
        let reference = rows[0].reference.clone();
        if agent == Agent::T3code {
            let home = store(&root).unwrap();
            let file = locate(&home, &root, &reference).unwrap();
            let parsed = sources::load(agent, &root, &home, &file, None).unwrap().0;
            assert_eq!(
                parsed.turn_count(),
                Some(1),
                "native count before selection"
            );
            let selection = trash::short_selection(agent, vec![reference.clone()]).unwrap();
            assert_eq!(
                serde_json::to_value(selection).unwrap()["matches"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
        }
        trash::move_sessions(agent, vec![reference.clone()]).unwrap();
        assert!(list(agent, 0, None).unwrap().rows.is_empty());
        let entry = trash::list(agent, str::to_owned)
            .unwrap()
            .entries
            .pop()
            .unwrap();
        assert_eq!(entry.native_reference.as_ref().unwrap().key, reference.key);
        assert_ne!(entry.reference.key, reference.key);
        assert_eq!(entry.cleanup_effect, trash::Effect::VaryOnly);
        trash::restore(entry.reference).unwrap();
        assert_eq!(list(agent, 0, None).unwrap().rows.len(), 1);
        trash::move_sessions(agent, vec![reference]).unwrap();
        let entry = trash::list(agent, str::to_owned)
            .unwrap()
            .entries
            .pop()
            .unwrap();
        trash::purge(entry.reference).unwrap();
        assert!(trash::list(agent, str::to_owned)
            .unwrap()
            .entries
            .is_empty());
        assert!(list(agent, 0, None).unwrap().rows.is_empty());
        assert_eq!(fs::read(native_path).unwrap(), original);
    }
}

#[cfg(feature = "test-support")]
pub fn recycle_bin_with_disposable_grants() {
    const FIXTURE: &str = "VARY_TRASH_TEST_FIXTURE";
    let Some(dir) = std::env::var_os(FIXTURE) else {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        fs::write(root.join("trash-test.marker"), []).unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "recycle_bin_with_disposable_grants",
                "--nocapture",
            ])
            .env(FIXTURE, &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("HOME", &root)
            .env("CODEX_HOME", root.join("codex"))
            .env("CLAUDE_CONFIG_DIR", root.join("claude"))
            .env_remove("CODEX_SQLITE_HOME")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let fixture = PathBuf::from(dir);
    assert!(fixture.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    assert!(fixture.join("trash-test.marker").is_file());
    assert!(varyai_backend::config::get_device_config_dir().starts_with(&fixture));
    let id = Uuid::new_v4().to_string();
    let traces = Store::default();
    for (agent, name) in [(Agent::Claude, "claude"), (Agent::Codex, "codex")] {
        let root = agent.home().unwrap();
        assert_eq!(root, fixture.join(name));
        let first = write_session(agent, &root, &id, 1);
        let before = fs::read(&first).unwrap();
        let zero_id = Uuid::new_v4().to_string();
        write_session(agent, &root, &zero_id, 0);
        write_session(agent, &root, &Uuid::new_v4().to_string(), 2);
        let partial = write_session(agent, &root, &Uuid::new_v4().to_string(), 1);
        let mut partial_bytes = fs::read(&partial).unwrap();
        partial_bytes.pop();
        fs::write(&partial, partial_bytes).unwrap();
        idle(&partial);
        let listing = |store: &Store| trash::list(agent, |id| store.history_match_key(name, id));
        assert!(matches!(listing(&traces), Err("sessionHistory.denied")));
        let scope = digest(root.canonicalize().unwrap().to_str().unwrap().as_bytes());
        super::super::access::update(agent, Some(&scope)).unwrap();
        let active = Grant::acquire(agent).unwrap();
        super::super::access::update_global(super::super::access::GlobalMode::Off).unwrap();
        assert!(matches!(list(agent, 0, None), Err("sessionHistory.denied")));
        assert!(matches!(listing(&traces), Err("sessionHistory.denied")));
        super::super::access::update_global(super::super::access::GlobalMode::On).unwrap();
        assert_eq!(active.finish(|| Ok(())), Err("sessionHistory.denied"));
        let rows = list(agent, 0, None).unwrap().rows;
        let r = rows
            .iter()
            .find(|r| r.native_id == id)
            .unwrap()
            .reference
            .clone();
        let zero = rows
            .iter()
            .find(|r| r.native_id == zero_id)
            .unwrap()
            .reference
            .clone();
        let state_db = root.join(varyai_backend::codex_state_db::CODEX_STATE_DB_FILENAME);
        if agent == Agent::Codex {
            let db = rusqlite::Connection::open(&state_db).unwrap();
            db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE threads(id TEXT, name TEXT, title TEXT, model_provider TEXT, history_mode TEXT, rollout_path TEXT)").unwrap();
            db.execute(
                "INSERT INTO threads VALUES (?1, NULL, NULL, 'test', 'legacy', ?2)",
                rusqlite::params![id, first.to_string_lossy()],
            )
            .unwrap();
        }
        let all: Vec<_> = rows.into_iter().map(|r| r.reference).collect();
        let short = trash::short_sessions(agent, all).unwrap();
        assert!(!state_db.with_extension("sqlite-wal").exists());
        assert!(!state_db.with_extension("sqlite-shm").exists());
        assert_eq!(short.len(), 2);
        if agent == Agent::Codex {
            let db = rusqlite::Connection::open(&state_db).unwrap();
            db.execute(
                "UPDATE threads SET history_mode='paginated' WHERE id=?1",
                [&id],
            )
            .unwrap();
            let wal = state_db.with_extension("sqlite-wal");
            let shm = state_db.with_extension("sqlite-shm");
            let sidecars = (fs::read(&wal).unwrap(), fs::read(&shm).unwrap());
            assert!(trash::short_sessions(agent, vec![r.clone()])
                .unwrap()
                .is_empty());
            assert_eq!((fs::read(wal).unwrap(), fs::read(shm).unwrap()), sidecars);
        }
        assert!(short.iter().any(|s| s.key == r.key));
        assert!(short.iter().any(|s| s.key == zero.key));
        let other = if agent == Agent::Codex {
            Agent::Claude
        } else {
            Agent::Codex
        };
        for bad in [
            Reference {
                agent: other,
                key: r.key.clone(),
            },
            Reference {
                agent,
                key: "../some-file".into(),
            },
            Reference {
                agent,
                key: "f".repeat(64),
            },
        ] {
            assert!(trash::move_sessions(agent, vec![r.clone(), bad]).is_err());
            assert!(listing(&traces).unwrap().hidden_match_keys.is_empty());
        }
        let collision_dir = root.join(if agent == Agent::Codex {
            "archived_sessions"
        } else {
            "projects/collision"
        });
        fs::create_dir_all(&collision_dir).unwrap();
        let collision = collision_dir.join(first.file_name().unwrap());
        fs::copy(&first, &collision).unwrap();
        assert!(matches!(
            trash::move_sessions(agent, vec![zero.clone(), r.clone()]),
            Err("sessionHistory.duplicate")
        ));
        assert!(listing(&traces).unwrap().entries.is_empty());
        fs::remove_file(collision).unwrap();

        std::thread::scope(|s| {
            for item in [&r, &zero] {
                s.spawn(|| trash::move_sessions(agent, vec![item.clone()]).unwrap());
            }
        });
        assert!(
            !first.exists(),
            "trashed transcript still present in the native store"
        );
        let active_index = fs::read_to_string(trash::index_path(agent, &scope)).unwrap();
        for private in [
            "Synthetic title",
            "Private fixture body",
            "/example",
            ".jsonl",
        ] {
            assert!(!active_index.contains(private));
        }
        let json = serde_json::to_value(listing(&traces).unwrap()).unwrap();
        assert_eq!(json["entries"].as_array().unwrap().len(), 2);
        let index = trash::load(&Grant::acquire(agent).unwrap()).unwrap();
        let receipt = |id: &str| Reference {
            agent,
            key: index[id].as_ref().unwrap().key.clone(),
        };
        let moved = receipt(&id);
        let moved_zero = receipt(&zero_id);
        let entry = json["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["reference"]["key"] == moved.key)
            .unwrap();
        assert_eq!(entry["title"], "Synthetic title");
        assert_eq!(entry["project"], "/example");
        assert_eq!(entry["reference"]["agent"], name);
        assert!(entry["deletedAt"].is_u64());
        assert!(json["hiddenMatchKeys"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!(traces.history_match_key(name, &id))));
        assert!(!json.to_string().contains(&id));
        assert!(matches!(detail(r.clone(), 0), Err(STALE)));
        assert!(matches!(
            action(Action {
                reference: r.clone(),
                revision: digest(&before),
                target: handoff::Target::for_source(agent).unwrap(),
                target_scope: scope.clone(),
                open: false,
                desktop: false,
                allow_partial: false,
                terminal: None
            }),
            Err(STALE)
        ));
        assert!(trash::short_sessions(agent, vec![r.clone()])
            .unwrap()
            .is_empty());
        fs::write(&first, b"Newer session at same path").unwrap();
        assert!(trash::restore(moved.clone()).is_err());
        assert_eq!(fs::read(&first).unwrap(), b"Newer session at same path");
        fs::remove_file(&first).unwrap();
        trash::restore(moved.clone()).unwrap();
        assert_eq!(fs::read(&first).unwrap(), before);
        trash::restore(moved_zero).unwrap();
        assert!(list(agent, 0, None)
            .unwrap()
            .rows
            .iter()
            .any(|v| v.reference.key == r.key));

        let expired = chrono::Utc::now().timestamp() as u64 - 7 * 86400;
        let packed = compression::pack_fixture(&first);
        idle(&packed);
        let todo = root.join(format!("todos/{id}-agent.json"));
        if agent == Agent::Claude {
            fs::create_dir_all(todo.parent().unwrap()).unwrap();
            fs::write(&todo, b"[]").unwrap();
            idle(&todo);
        }
        let r = list(agent, 0, None)
            .unwrap()
            .rows
            .into_iter()
            .find(|row| row.native_id == id)
            .unwrap()
            .reference;
        trash::move_at(agent, vec![r.clone()], expired).unwrap();
        let listing_before = listing(&traces).unwrap();
        assert_eq!(listing_before.entries.len(), 1);
        let old_receipt = listing_before.entries[0].reference.clone();
        assert!(trash::purge(moved).is_err());
        if agent == Agent::Codex {
            let db = rusqlite::Connection::open(&state_db).unwrap();
            let saved = first.to_string_lossy();
            let ordinary = saved.strip_prefix(r"\\?\").unwrap_or(&saved);
            db.execute(
                "UPDATE threads SET rollout_path=?1 WHERE id=?2",
                rusqlite::params![ordinary, id],
            )
            .unwrap();
            let index_path = trash::index_path(agent, &scope);
            let packed = &packed;
            fs::write(&first, b"replacement").unwrap();
            assert_eq!(trash::purge(old_receipt.clone()), Err(STALE));
            assert_eq!(fs::read(&first).unwrap(), b"replacement");
            fs::remove_file(&first).unwrap();
            trash::restore(old_receipt.clone()).unwrap();
            assert!(packed.is_file());
            idle(packed);
            trash::move_at(agent, vec![r.clone()], expired).unwrap();
            let old_receipt = listing(&traces).unwrap().entries[0].reference.clone();
            let mut index: serde_json::Value =
                serde_json::from_slice(&fs::read(&index_path).unwrap()).unwrap();
            index[&id]["phase"] = serde_json::json!("Purging");
            fs::write(&index_path, serde_json::to_vec(&index).unwrap()).unwrap();
            trash::restore(old_receipt.clone()).unwrap();
            assert_eq!(
                zstd::decode_all(fs::File::open(packed).unwrap()).unwrap(),
                before
            );
            idle(packed);
            trash::move_at(agent, vec![r.clone()], expired).unwrap();
        } else {
            assert!(!todo.exists());
            fs::write(&first, b"replacement").unwrap();
            assert_eq!(trash::restore(old_receipt.clone()), Err(STALE));
            assert_eq!(fs::read(&first).unwrap(), b"replacement");
            fs::remove_file(&first).unwrap();
            trash::restore(old_receipt).unwrap();
            assert_eq!(fs::read(&todo).unwrap(), b"[]");
            assert_eq!(
                zstd::decode_all(fs::File::open(&packed).unwrap()).unwrap(),
                before
            );
            idle(&packed);
            trash::move_at(agent, vec![r.clone()], expired).unwrap();
        }
        let old_receipt = listing(&traces).unwrap().entries[0].reference.clone();
        trash::purge(old_receipt.clone()).unwrap();
        assert!(!packed.exists() && !todo.exists());
        assert!(trash::restore(old_receipt.clone()).is_err());
        let restarted = Store::default();
        let after = listing(&restarted).unwrap();
        assert!(after.entries.is_empty());
        assert_eq!(
            after.hidden_match_keys,
            [restarted.history_match_key(name, &id)]
        );
        let index = fs::read_to_string(trash::index_path(agent, &scope)).unwrap();
        assert!(
            !index.contains(&r.key)
                && !index.contains("Synthetic title")
                && !index.contains("/example")
        );
        assert!(!index.contains("Private fixture body"));
        assert!(!first.exists());
        verify_pages_and_home_scope(agent, &fixture, &root, &id, &r);
        super::super::access::update(agent, None).unwrap();
        assert!(matches!(
            trash::purge(old_receipt),
            Err("sessionHistory.denied")
        ));
        assert!(matches!(listing(&traces), Err("sessionHistory.denied")));
    }
    let agent = Agent::Gemini;
    let root = agent.home().unwrap();
    assert!(root.starts_with(&fixture));
    let path = root.join("tmp/project/chats/session-fixture.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let contents =
        br#"{"sessionId":"fixture","messages":[{"type":"user","content":[{"text":"Fixture"}]}]}"#;
    fs::write(&path, contents).unwrap();
    idle(&path);
    let scope = digest(root.canonicalize().unwrap().to_str().unwrap().as_bytes());
    super::super::access::update(agent, Some(&scope)).unwrap();
    let rows = list(agent, 0, None).unwrap().rows;
    assert_eq!(rows.len(), 1);
    assert!(rows[0].trashable);
    let reference = rows[0].reference.clone();
    assert_eq!(detail(reference.clone(), 0).unwrap().turn_count, Some(1));
    let short = trash::short_sessions(agent, vec![reference.clone()]).unwrap();
    assert_eq!(short.len(), 1);
    assert_eq!(short[0].key, reference.key);
    trash::move_sessions(agent, vec![reference.clone()]).unwrap();
    assert!(list(agent, 0, None).unwrap().rows.is_empty());
    assert!(!path.exists());
    trash::restore(
        trash::list(agent, |_| String::new())
            .unwrap()
            .entries
            .remove(0)
            .reference,
    )
    .unwrap();
    assert_eq!(fs::read(&path).unwrap(), contents);
    assert_eq!(list(agent, 0, None).unwrap().rows.len(), 1);
}

fn verify_pages_and_home_scope(
    agent: Agent,
    fixture: &Path,
    root: &Path,
    hidden_id: &str,
    old: &Reference,
) {
    for _ in 0..PAGE {
        write_session(agent, root, &Uuid::new_v4().to_string(), 1);
    }
    let first = list(agent, 0, None).unwrap();
    assert_eq!(first.rows.len(), PAGE);
    let removals = first
        .rows
        .into_iter()
        .take(3)
        .map(|row| row.reference)
        .collect();
    trash::move_sessions(agent, removals).unwrap();
    let page = list(agent, 0, None).unwrap();
    assert_eq!(page.rows.len(), PAGE);
    assert_eq!(page.next, None);
    assert!(page.rows.iter().all(|r| r.native_id != hidden_id));

    let variable = if agent == Agent::Codex {
        "CODEX_HOME"
    } else {
        "CLAUDE_CONFIG_DIR"
    };
    let other = fixture.join(format!("{agent:?}-other-home"));
    write_session(agent, &other, hidden_id, 1);
    std::env::set_var(variable, &other);
    assert!(matches!(list(agent, 0, None), Err("sessionHistory.denied")));
    let scope = digest(other.canonicalize().unwrap().to_str().unwrap().as_bytes());
    super::super::access::update(agent, Some(&scope)).unwrap();
    assert!(trash::list(agent, |id| digest(id.as_bytes()))
        .unwrap()
        .hidden_match_keys
        .is_empty());
    assert_eq!(list(agent, 0, None).unwrap().rows[0].native_id, hidden_id);
    assert!(matches!(
        trash::move_sessions(agent, vec![old.clone()]),
        Err(STALE)
    ));
    assert!(matches!(trash::restore(old.clone()), Err(STALE)));
    std::env::set_var(variable, root);
}

#[cfg(test)]
#[test]
fn compacted_histories_and_unpaired_user_events_do_not_qualify_as_short() {
    use serde_json::json;
    let id = Uuid::new_v4().to_string();
    let records = |agent, values: &[serde_json::Value]| {
        let bytes = values.iter().map(|v| format!("{v}\n")).collect::<String>();
        native::decode(agent, &id, bytes.as_bytes(), true).unwrap()
    };
    let meta = json!({"type":"session_meta","payload":{"id":id}});
    let event = json!({"type":"event_msg","payload":{"type":"user_message","message":"Synthetic user turn"}});
    assert!(!records(Agent::Codex, &[meta.clone(), event.clone(), event]).is_short());
    let compacted = json!({"type":"compacted","payload":{"replacement_history":[]}});
    assert!(!records(Agent::Codex, &[meta, compacted]).is_short());

    let user = json!({"type":"user","sessionId":id,"message":{"role":"user","content":"Synthetic user turn"}});
    assert!(!records(Agent::Claude, &[user]).is_short());
    let boundary =
        json!({"uuid":"boundary","sessionId":id,"type":"system","subtype":"compact_boundary"});
    let summary = json!({"uuid":"summary","parentUuid":"boundary","sessionId":id,"type":"user","isCompactSummary":true,"message":{"role":"user","content":"Summary"}});
    assert!(!records(Agent::Claude, &[boundary, summary]).is_short());
}

#[cfg(test)]
#[test]
fn native_recycle_actions_follow_the_source_record() {
    let mut file = FileEntry {
        codex_pages: Vec::new(),
        id: "fixture".into(),
        key: "key".into(),
        path: PathBuf::from("transcript.jsonl"),
        modified: 0,
        model: None,
        archived: false,
        summary: None,
    };
    for agent in Agent::ALL {
        file.path = match agent {
            Agent::Workbuddy | Agent::WorkbuddyAi => "projects/p/id.jsonl",
            Agent::DeepseekHarness => "sessions/p/session-id/session.jsonl",
            Agent::Kimi => "sessions/p/fixture/state.json",
            Agent::Qoder => "projects/p/transcript/id.jsonl",
            _ => "conversation.jsonl",
        }
        .into();
        assert!(trash::eligible(agent, &file), "{agent:?}");
    }
    file.path = "workbuddy.db".into();
    for agent in [Agent::Workbuddy, Agent::WorkbuddyAi] {
        assert!(trash::eligible(agent, &file));
    }
}

/// Exercise the normal grant/list/move/restore/purge paths between real client runs in a disposable home.
#[cfg(feature = "test-support")]
pub fn grok_recycle_after_search_write_failure() {
    const FIXTURE: &str = "VARY_GROK_RECYCLE_FIXTURE";
    let Some(dir) = std::env::var_os(FIXTURE) else {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "grok_recycle_after_search_write_failure"])
            .env(FIXTURE, &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("HOME", &root)
            .env("GROK_HOME", root.join(".grok"))
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let fixture = PathBuf::from(dir);
    assert!(fixture.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    let agent = Agent::Grok;
    let root = agent.home().unwrap();
    assert_eq!(root, fixture.join(".grok/sessions"));
    let id = Uuid::new_v4().to_string();
    let dir = root.join("project").join(&id);
    fs::create_dir_all(&dir).unwrap();
    let summary = serde_json::json!({"info":{"id":id,"cwd":"/fixture"}});
    fs::write(dir.join("summary.json"), summary.to_string()).unwrap();
    let event = serde_json::json!({"method":"session/update","params":{"sessionId":id,
        "update":{"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"Fixture"}}}});
    let updates = dir.join("updates.jsonl");
    fs::write(&updates, event.to_string()).unwrap();
    idle(&updates);
    idle(&dir.join("summary.json"));
    idle(&dir);
    let db = rusqlite::Connection::open(root.join("session_search.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TABLE session_docs(session_id TEXT PRIMARY KEY);
         CREATE TRIGGER reject_delete BEFORE DELETE ON session_docs
         BEGIN SELECT RAISE(ABORT, 'fixture'); END;",
    )
    .unwrap();
    db.execute("INSERT INTO session_docs VALUES (?1)", [&id])
        .unwrap();
    super::super::access::list().unwrap();
    let reference = list(agent, 0, None).unwrap().rows.pop().unwrap().reference;
    super::super::access::update_global(super::super::access::GlobalMode::Off).unwrap();
    assert_eq!(
        trash::move_sessions(agent, vec![reference.clone()]),
        Err("sessionHistory.denied")
    );
    super::super::access::update_global(super::super::access::GlobalMode::On).unwrap();
    for purge in [false, true] {
        // Exercise both a rejected DELETE and a successful DELETE followed by a blocked move.
        #[cfg(windows)]
        let _journal = purge.then(|| {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
            db.execute_batch("DROP TRIGGER reject_delete").unwrap();
            fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .open(&updates)
                .unwrap()
        });
        trash::move_sessions(agent, vec![reference.clone()]).unwrap();
        assert!(list(agent, 0, None).unwrap().rows.is_empty());
        let entry = trash::list(agent, str::to_owned)
            .unwrap()
            .entries
            .pop()
            .unwrap();
        assert_eq!(entry.cleanup_effect, trash::Effect::VaryOnly);
        if purge {
            trash::purge(entry.reference).unwrap();
        } else {
            trash::restore(entry.reference).unwrap();
        }
        assert_eq!(list(agent, 0, None).unwrap().rows.is_empty(), purge);
        assert_eq!(fs::read(&updates).unwrap(), event.to_string().as_bytes());
        assert!(db
            .query_row(
                "SELECT 1 FROM session_docs WHERE session_id=?1",
                [&id],
                |_| Ok(())
            )
            .is_ok());
    }
}

#[cfg(feature = "test-support")]
pub fn desktop_cleanup_across_granted_profiles() {
    const FIXTURE: &str = "VARY_DESKTOP_RECYCLE_FIXTURE";
    let Some(root) = std::env::var_os(FIXTURE) else {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "desktop_cleanup_across_granted_profiles"])
            .env(FIXTURE, &root)
            .env("HOME", &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("XDG_DATA_HOME", root.join("data"))
            .env("APPDATA", root.join("AppData/Roaming"))
            .env("LOCALAPPDATA", root.join("AppData/Local"))
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let temp = PathBuf::from(root);
    assert!(temp.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    assert!(varyai_backend::config::get_device_config_dir().starts_with(&temp));
    let agent = Agent::ClaudeDesktop;
    let roots: Vec<_> = varyai_backend::claude_desktop_config::history_data_dirs()
        .into_iter()
        .filter(|p| p.starts_with(&temp))
        .collect();
    let first = roots.iter().find(|p| p.ends_with("Claude")).unwrap();
    let second = roots.iter().find(|p| p.ends_with("Claude-3p")).unwrap();
    let mut cards = Vec::new();
    for (root, kind) in [
        (first, "claude-code-sessions"),
        (second, "local-agent-mode-sessions"),
    ] {
        let id = Uuid::new_v4().to_string();
        let name = format!("local_{id}");
        let dir = root.join(kind).join("account/org");
        fs::create_dir_all(&dir).unwrap();
        let card = dir.join(format!("{name}.json"));
        fs::write(&card,serde_json::json!({"sessionId":name,"cliSessionId":id,"createdAt":1000,"isArchived":false,"title":"Test card","initialMessage":"Original message"}).to_string()).unwrap();
        if kind == "local-agent-mode-sessions" {
            let project = dir.join(&id[..8]).join(".claude/projects/fixture");
            fs::create_dir_all(&project).unwrap();
            let first = serde_json::json!({"type":"user","uuid":"a","parentUuid":null,"sessionId":id,"message":{"role":"user","content":"Original message"}});
            let reply = serde_json::json!({"type":"assistant","uuid":"b","parentUuid":"a","sessionId":id,"message":{"role":"assistant","content":"Original reply"}});
            let journal = project.join(format!("{id}.jsonl"));
            fs::write(&journal, format!("{first}\n{reply}\n")).unwrap();
            idle(&journal);
            for folder in project.ancestors().take(4) {
                idle(folder);
            }
        }
        idle(&card);
        cards.push((id, card));
    }
    let acc = serde_json::to_value(crate::access::list().unwrap()).unwrap();
    let scope = acc
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["agent"] == "claude-desktop")
        .unwrap()["scope"]
        .as_str()
        .unwrap();
    crate::access::update(agent, Some(scope)).unwrap();
    let refs: Vec<_> = list(agent, 0, None)
        .unwrap()
        .rows
        .into_iter()
        .map(|r| {
            assert!(r.trashable);
            assert_eq!(r.cleanup_effect, trash::Effect::VaryOnly);
            r.reference
        })
        .collect();
    assert_eq!(refs.len(), 2);
    let short = trash::short_sessions(agent, refs.clone()).unwrap();
    assert_eq!(short.len(), 1);
    assert_eq!(
        detail(short[0].clone(), 0).unwrap().messages[1].text,
        "Original reply"
    );
    trash::move_sessions(agent, refs).unwrap();
    assert!(list(agent, 0, None).unwrap().rows.is_empty());
    for (_, path) in &cards {
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&fs::read(path).unwrap()).unwrap()
                ["isArchived"],
            false
        );
    }
    let recycled = || trash::list(agent, str::to_owned).unwrap().entries;
    let entries = recycled();
    assert_eq!(entries.len(), 2);
    assert!(entries
        .iter()
        .all(|e| e.cleanup_effect == trash::Effect::VaryOnly));
    for e in entries {
        trash::restore(e.reference).unwrap();
    }
    let restored = list(agent, 0, None).unwrap().rows;
    assert_eq!(restored.len(), 2);
    assert_eq!(
        detail(short[0].clone(), 0).unwrap().messages[1].text,
        "Original reply"
    );
    for (id, path) in cards {
        let r = restored.iter().find(|r| r.native_id == id).unwrap();
        let native: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(native["isArchived"], false);
        assert_eq!(native["cliSessionId"], id);
        assert_eq!(native["initialMessage"], "Original message");
        trash::move_sessions(agent, vec![r.reference.clone()]).unwrap();
        let entry = recycled().pop().unwrap();
        assert_eq!(entry.cleanup_effect, trash::Effect::VaryOnly);
        trash::purge(entry.reference).unwrap();
        assert!(path.exists());
        let after: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(after, native);
    }
    assert!(recycled().is_empty() && list(agent, 0, None).unwrap().rows.is_empty());
}

#[cfg(feature = "test-support")]
pub fn workbuddy_editions_use_native_archive_restore_delete_and_keep_failed_receipts() {
    const FIXTURE: &str = "VARY_WORKBUDDY_NATIVE_TRASH_FIXTURE";
    let Some(root) = std::env::var_os(FIXTURE) else {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "workbuddy_editions_use_native_archive_restore_delete_and_keep_failed_receipts",
            ])
            .env(FIXTURE, &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let temp = PathBuf::from(root);
    assert!(temp.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    for agent in [Agent::Workbuddy, Agent::WorkbuddyAi] {
        let root = agent.home().unwrap();
        assert!(root.starts_with(&temp));
        fs::create_dir_all(root.join("projects/test")).unwrap();
        let path = root.join("workbuddy.db");
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE sessions(id TEXT PRIMARY KEY,user_id TEXT,created_at INTEGER,cwd TEXT,status TEXT,deleted_at INTEGER,transport TEXT,title TEXT,custom_title TEXT); INSERT INTO sessions VALUES('fixture','owner',1000,'/synthetic','active',NULL,'local','Fixture',NULL),('neighbor','owner',2000,'/synthetic','active',NULL,'local','Neighbor',NULL);").unwrap();
        let journal = root.join("projects/test/fixture.jsonl");
        fs::write(&journal, "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"Synthetic prompt\"}}\n").unwrap();
        idle(&journal);
        let original = fs::read(&journal).unwrap();
        crate::access::list().unwrap();
        let row = list(agent, 0, None)
            .unwrap()
            .rows
            .into_iter()
            .find(|r| r.native_id == "fixture")
            .unwrap();
        assert_eq!(row.cleanup_effect, trash::Effect::VaryOnly);
        let reference = row.reference;
        let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let recorded = calls.clone();
        trash::workbuddy::with_native(
            move |input| {
                let operation = input["operation"].as_str().unwrap_or("unknown");
                recorded.borrow_mut().push(operation.to_owned());
                panic!("WorkBuddy native delete hook must not be called in VaryOnly mode");
            },
            || {
                trash::move_sessions(agent, vec![reference.clone()]).unwrap();
                assert_eq!(fs::read(&journal).unwrap(), original);
                let entries = || trash::list(agent, str::to_owned).unwrap().entries;
                let entry = entries().pop().unwrap();
                assert!(calls.borrow().is_empty());
                assert_eq!(entry.cleanup_effect, trash::Effect::VaryOnly);
                assert!(entry.workbuddy_token.is_none());
                trash::restore(entry.reference).unwrap();
                assert!(calls.borrow().is_empty());
                // Even if purge_workbuddy is called with a stale token, cleanup stays VaryAI-only.
                trash::move_sessions(agent, vec![reference.clone()]).unwrap();
                let entry = entries().pop().unwrap();
                assert_eq!(entry.cleanup_effect, trash::Effect::VaryOnly);
                assert!(entry.workbuddy_token.is_none());
                trash::purge_workbuddy(entry.reference, "stale-token").unwrap();
                assert!(entries().is_empty());
                assert!(calls.borrow().is_empty());
                assert_eq!(fs::read(&journal).unwrap(), original);
                assert_eq!(
                    db.query_row(
                        "SELECT count(*) FROM sessions WHERE id IN ('fixture','neighbor') AND status='active' AND deleted_at IS NULL",
                        [],
                        |r| r.get::<_, i64>(0),
                    )
                    .unwrap(),
                    2
                );
                // Re-show by removing the hidden record, then verify normal purge stays VaryAI-only.
                let grant = Grant::acquire(agent).unwrap();
                let mut index = trash::load(&grant).unwrap();
                index.remove("fixture");
                varyai_backend::config::atomic_write_private(
                    &trash::index_path(agent, &grant.scope),
                    &serde_json::to_vec(&index).unwrap(),
                )
                .unwrap();
                trash::move_sessions(agent, vec![reference.clone()]).unwrap();
                let entry = entries().pop().unwrap();
                assert_eq!(entry.cleanup_effect, trash::Effect::VaryOnly);
                trash::purge(entry.reference).unwrap();
                assert!(entries().is_empty());
                assert!(calls.borrow().is_empty());
                assert_eq!(
                    db.query_row(
                        "SELECT count(*) FROM sessions WHERE id IN ('fixture','neighbor') AND status='active' AND deleted_at IS NULL",
                        [],
                        |r| r.get::<_, i64>(0),
                    )
                    .unwrap(),
                    2
                );
                crate::access::update_global(crate::access::GlobalMode::Off).unwrap();
                assert!(trash::move_sessions(agent, vec![reference]).is_err());
                crate::access::update_global(crate::access::GlobalMode::On).unwrap();
            },
        );
    }
}

#[cfg(feature = "test-support")]
pub fn trae_and_trae_intl_hide_restore_and_purge_without_touching_logs() {
    const FIXTURE: &str = "VARY_TRAE_RECYCLE_FIXTURE";
    let Some(root) = std::env::var_os(FIXTURE) else {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "trae_and_trae_intl_hide_restore_and_purge_without_touching_logs",
            ])
            .env(FIXTURE, &root)
            .env("HOME", &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("XDG_CONFIG_HOME", root.join(".config"))
            .env("XDG_DATA_HOME", root.join("data"))
            .env("APPDATA", root.join("AppData/Roaming"))
            .env("LOCALAPPDATA", root.join("AppData/Local"))
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let temp = PathBuf::from(root);
    assert!(temp.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    for (agent, scope_id) in [(Agent::Trae, "trae"), (Agent::TraeIntl, "trae-intl")] {
        let home = agent.home().unwrap();
        assert!(home.starts_with(&temp), "{agent:?}: {}", home.display());
        let log_dir = home.join("20261207T120000/window1");
        fs::create_dir_all(&log_dir).unwrap();
        let log_path = log_dir.join("renderer.log");
        let session_id = "685cf837cfaa001122334455";
        let task = serde_json::json!({
            "sessionId": session_id,
            "session_id": session_id,
            "message_type": "task",
            "user_message_context": {
                "query": "[{\"type\":\"text\",\"data\":{\"content\":\"Fixture question\"}}]",
                "model_info": {"model": "fixture"}
            }
        });
        let payload = serde_json::json!({
            "chat_session_id": session_id,
            "title": "Synthetic Trae session",
            "updated_at": 1700000001000_i64,
        });
        let log_body = format!(
            "2026-12-07T12:00:00Z [info] [trae-chat-core] [MetadataHandler] received metadata {task}\n\
             2026-12-07T12:00:01Z [info] [trae-chat-core] [RealtimeEventService] Session updated: one local {payload}\n"
        );
        fs::write(&log_path, &log_body).unwrap();
        idle(&log_path);

        let acc = serde_json::to_value(crate::access::list().unwrap()).unwrap();
        let scope = acc
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["agent"] == scope_id)
            .unwrap()["scope"]
            .as_str()
            .unwrap();
        crate::access::update(agent, Some(scope)).unwrap();

        let rows = list(agent, 0, None).unwrap().rows;
        assert_eq!(rows.len(), 1, "{agent:?}");
        assert!(rows[0].trashable, "{agent:?}");
        let reference = rows[0].reference.clone();

        // Incomplete log-only sessions must not be falsely flagged by short_sessions.
        assert!(trash::short_sessions(agent, vec![reference.clone()])
            .unwrap()
            .is_empty());

        trash::move_sessions(agent, vec![reference]).unwrap();
        assert!(list(agent, 0, None).unwrap().rows.is_empty(), "{agent:?}");
        assert_eq!(fs::read_to_string(&log_path).unwrap(), log_body);

        let recycled = || trash::list(agent, str::to_owned).unwrap().entries;
        let entries = recycled();
        assert_eq!(entries.len(), 1, "{agent:?}");
        trash::restore(entries[0].reference.clone()).unwrap();
        assert_eq!(list(agent, 0, None).unwrap().rows.len(), 1, "{agent:?}");

        let restored_ref = list(agent, 0, None).unwrap().rows[0].reference.clone();
        trash::move_sessions(agent, vec![restored_ref]).unwrap();
        trash::purge(recycled().pop().unwrap().reference).unwrap();
        assert!(recycled().is_empty(), "{agent:?}");
        assert!(list(agent, 0, None).unwrap().rows.is_empty(), "{agent:?}");
        assert_eq!(fs::read_to_string(&log_path).unwrap(), log_body);
    }
}

#[cfg(feature = "test-support")]
pub fn trae_editions_select_confirmed_native_short_sessions_with_disposable_grants() {
    use serde_json::json;
    const FIXTURE: &str = "VARY_TRAE_SHORT_FIXTURE";
    let Some(root) = std::env::var_os(FIXTURE) else {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "trae_editions_select_confirmed_native_short_sessions_with_disposable_grants",
            ])
            .env(FIXTURE, &root)
            .env("HOME", &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("XDG_CONFIG_HOME", root.join(".config"))
            .env("XDG_DATA_HOME", root.join("data"))
            .env("APPDATA", root.join("AppData/Roaming"))
            .env("LOCALAPPDATA", root.join("AppData/Local"))
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let temp = PathBuf::from(root);
    assert!(temp.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    for agent in [Agent::Trae, Agent::TraeIntl] {
        let home = agent.home().unwrap();
        assert!(home.starts_with(&temp));
        let log = home.join("20261210T120000/window1/renderer.log");
        fs::create_dir_all(log.parent().unwrap()).unwrap();
        let ids: Vec<_> = (0..6)
            .map(|n| format!("685cf837cfaa0011223344{n:02x}"))
            .collect();
        let log_body = ids
            .iter()
            .map(|id| {
                format!(
                    "2026-12-10T12:00:00Z [info] [trae-chat-core] [RealtimeEventService] Session updated: {id} local {}\n",
                    json!({
                        "chat_session_id":id,"title":"Fixture","updated_at":1760000001000_u64,
                    })
                )
            })
            .collect::<String>();
        fs::write(&log, &log_body).unwrap();
        let inventory = json!({"partial":false,"sessions":ids.iter().map(|id| json!({
            "id":id,"title":"Fixture","model":"fixture","time":1760000001000_u64,
        })).collect::<Vec<_>>()});
        let transcripts = ids
            .iter()
            .take(5)
            .enumerate()
            .map(|(n, id)| {
                let payload = if n == 4 {
                    json!({"complete":true,"messages":"invalid"})
                } else {
                    let users = if n == 3 { 1 } else { n.min(2) };
                    let mut messages = (0..users)
                        .map(|_| json!({"role":"user","text":"Synthetic question","time":0}))
                        .collect::<Vec<_>>();
                    if users > 0 {
                        messages
                            .push(json!({"role":"assistant","text":"Synthetic answer","time":0}));
                    }
                    json!({"complete":n != 3,"messages":messages})
                };
                (id.clone(), payload)
            })
            .collect();
        sources::readonly::trae_fixtures::with(agent, inventory, transcripts, || {
            assert!(matches!(list(agent, 0, None), Err("sessionHistory.denied")));
            let root = home.canonicalize().unwrap();
            let media = root.parent().unwrap().join("User/workspaceStorage");
            let mut identity = Sha256::new();
            identity.update(root.to_str().unwrap());
            identity.update([0]);
            identity.update(media.to_str().unwrap());
            let scope = format!("{:x}", identity.finalize());
            super::super::access::update(agent, Some(&scope)).unwrap();
            let rows = list(agent, 0, None).unwrap().rows;
            assert_eq!(rows.len(), ids.len());
            assert!(rows.iter().all(|row| row.trashable));
            let refs: Vec<_> = rows.iter().map(|row| row.reference.clone()).collect();
            let expected: HashSet<_> = rows
                .iter()
                .filter(|row| ids[..2].contains(&row.native_id))
                .map(|row| row.reference.key.clone())
                .collect();
            let selected = trash::short_sessions(agent, refs.clone()).unwrap();
            assert_eq!(
                selected
                    .iter()
                    .map(|r| r.key.clone())
                    .collect::<HashSet<_>>(),
                expected,
                "{agent:?}"
            );
            for row in rows.iter().filter(|row| ids[..3].contains(&row.native_id)) {
                let count = ids.iter().position(|id| id == &row.native_id).unwrap();
                assert_eq!(
                    detail(row.reference.clone(), 0).unwrap().turn_count,
                    Some(count)
                );
            }
            let wrong_agent = if agent == Agent::Trae {
                Agent::TraeIntl
            } else {
                Agent::Trae
            };
            assert!(trash::short_sessions(
                agent,
                vec![Reference {
                    agent: wrong_agent,
                    key: refs[0].key.clone()
                }]
            )
            .is_err());
            trash::move_sessions(agent, selected).unwrap();
            assert_eq!(list(agent, 0, None).unwrap().rows.len(), 4);
            for entry in trash::list(agent, str::to_owned).unwrap().entries {
                trash::restore(entry.reference).unwrap();
            }
            assert_eq!(list(agent, 0, None).unwrap().rows.len(), 6);
            super::super::access::update_global(super::super::access::GlobalMode::Off).unwrap();
            assert!(matches!(
                trash::short_sessions(agent, refs),
                Err("sessionHistory.denied")
            ));
            super::super::access::update_global(super::super::access::GlobalMode::On).unwrap();
            assert_eq!(fs::read_to_string(&log).unwrap(), log_body);
        });
    }
}

#[cfg(feature = "test-support")]
pub fn hermes_and_openclaw_cleanup_preserves_effects() {
    const FIXTURE: &str = "VARY_HERMES_OPENCLAW_RECYCLE_FIXTURE";
    let Some(root) = std::env::var_os(FIXTURE) else {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        fs::write(root.join("recycle-test.marker"), []).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let cli = root.join("hermes-bin/hermes");
            fs::create_dir_all(cli.parent().unwrap()).unwrap();
            fs::write(&cli, "#!/bin/sh\nexit 1\n").unwrap();
            fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();
            child.env("SHELL", "/bin/sh").env(
                "PATH",
                std::env::join_paths([
                    cli.parent().unwrap(),
                    Path::new("/usr/bin"),
                    Path::new("/bin"),
                ])
                .unwrap(),
            );
        }
        let status = child
            .args(["--exact", "hermes_and_openclaw_cleanup_preserves_effects"])
            .env(FIXTURE, &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("HERMES_HOME", root.join("hermes"))
            .env("OPENCLAW_STATE_DIR", root.join("openclaw"))
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let root = PathBuf::from(root);
    assert!(root.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    assert!(root.join("recycle-test.marker").is_file());
    #[cfg(unix)]
    assert_eq!(
        varyai_backend::commands::session_cli("hermes").unwrap(),
        root.join("hermes-bin/hermes")
    );
    for (agent, relative) in [
        (Agent::Hermes, "hermes/sessions"),
        (Agent::Openclaw, "openclaw/agents/main/sessions"),
    ] {
        let path = root.join(relative);
        assert!(agent.home().unwrap().starts_with(&root));
        fs::create_dir_all(&path).unwrap();
        let mut originals = Vec::new();
        for (id, count) in [("empty", 0), ("first", 1), ("second", 1), ("long", 2)] {
            let messages =
                std::iter::once(serde_json::json!({"role":"assistant", "content":"Greeting"}))
                    .chain(
                        (0..count).map(
                            |_| serde_json::json!({"role":"user", "content":"Synthetic prompt"}),
                        ),
                    )
                    .collect::<Vec<_>>();
            let (file, data) = if agent == Agent::Hermes {
                (
                    path.join(format!("session_{id}.json")),
                    serde_json::json!({"session_id": id, "messages": messages}).to_string(),
                )
            } else {
                let mut data = format!("{}\n", serde_json::json!({"type":"session","id":id}));
                for message in messages {
                    data.push_str(&format!(
                        "{}\n",
                        serde_json::json!({"type":"message","message":message})
                    ));
                }
                (path.join(format!("{id}.jsonl")), data)
            };
            fs::write(&file, &data).unwrap();
            idle(&file);
            originals.push((file, data));
        }
        super::super::access::list().unwrap();
        let rows = || list(agent, 0, None).unwrap().rows;
        let listed = rows();
        assert_eq!(listed.len(), 4);
        let selected =
            trash::short_sessions(agent, listed.iter().map(|r| r.reference.clone()).collect())
                .unwrap();
        assert_eq!(selected.len(), 3, "{agent:?}");
        for row in &listed {
            assert!(row.trashable);
            assert_eq!(
                selected.iter().any(|r| r.key == row.reference.key),
                row.native_id != "long"
            );
        }
        trash::move_sessions(agent, selected).unwrap();
        let visible = rows();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].native_id, "long");
        let mut bin = trash::list(agent, str::to_owned).unwrap().entries;
        assert_eq!(bin.len(), 3);
        assert!(bin
            .iter()
            .all(|entry| entry.cleanup_effect == trash::Effect::VaryOnly));
        trash::restore(bin.pop().unwrap().reference).unwrap();
        assert_eq!(rows().len(), 2);
        for entry in bin {
            trash::purge(entry.reference).unwrap();
        }
        assert!(trash::list(agent, str::to_owned)
            .unwrap()
            .entries
            .is_empty());
        assert_eq!(rows().len(), 2);
        for (file, data) in originals {
            assert!(file.exists(), "{agent:?} must retain native session files");
            assert_eq!(fs::read_to_string(file).unwrap(), data);
        }
    }
}

#[cfg(test)]
#[test]
fn opencode_cleanup_does_not_depend_on_an_installed_cli() {
    let file = FileEntry {
        codex_pages: Vec::new(),
        id: "ses_0123456789abcdefABCDEFGHIJ".into(),
        key: "synthetic-key".into(),
        path: PathBuf::from("opencode.db/session/ses_0123456789abcdefABCDEFGHIJ"),
        modified: 0,
        model: None,
        archived: false,
        summary: None,
    };
    assert!(trash::eligible(Agent::Opencode, &file));
}

#[cfg(feature = "test-support")]
pub fn opencode_cleanup_distinguishes_legacy_files_and_databases() {
    const FIXTURE: &str = "VARY_OPENCODE_RECYCLE_FIXTURE";
    let Some(root) = std::env::var_os(FIXTURE) else {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "opencode_cleanup_distinguishes_legacy_files_and_databases",
            ])
            .env(FIXTURE, &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("XDG_DATA_HOME", root.join("data"))
            .env_remove("OPENCODE_DB")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let root = PathBuf::from(root);
    assert!(root.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    let home = root.join("data/opencode");
    assert_eq!(Agent::Opencode.home().unwrap(), home);
    fs::create_dir_all(&home).unwrap();
    let write_json = |path: PathBuf, value: serde_json::Value| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, value.to_string()).unwrap();
    };
    let snapshot = || {
        fn collect(root: &Path, base: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
            for file in fs::read_dir(root).unwrap() {
                let path = file.unwrap().path();
                if path.is_dir() {
                    collect(&path, base, out);
                } else {
                    out.push((
                        path.strip_prefix(base).unwrap().into(),
                        fs::read(&path).unwrap(),
                    ));
                }
            }
        }
        let mut out = vec![];
        collect(&home, &home, &mut out);
        out.sort();
        out
    };
    for layout in ["legacy", "v1", "v2"] {
        if layout != "legacy" {
            fs::remove_dir_all(&home).unwrap();
            fs::create_dir_all(&home).unwrap();
        }
        let db_path = home.join("opencode.db");
        let db = (layout != "legacy").then(|| rusqlite::Connection::open(&db_path).unwrap());
        if let Some(db) = &db {
            if layout == "v1" {
                db.execute_batch("CREATE TABLE session(id TEXT PRIMARY KEY,title TEXT,directory TEXT,time_created INTEGER,time_updated INTEGER,revert TEXT); CREATE TABLE message(id TEXT PRIMARY KEY,session_id TEXT,time_created INTEGER,data TEXT); CREATE TABLE part(id TEXT PRIMARY KEY,message_id TEXT,session_id TEXT,data TEXT);").unwrap();
            } else {
                db.execute_batch("CREATE TABLE session_v2(id TEXT PRIMARY KEY,title TEXT,directory TEXT,time_created INTEGER,time_updated INTEGER); CREATE TABLE session_message(id TEXT PRIMARY KEY,session_id TEXT,type TEXT,seq INTEGER,time_created INTEGER,data TEXT);").unwrap();
            }
        }
        for (sid, turns) in [("ses_short", 1), ("ses_long", 2), ("ses_partial", 1)] {
            let title = format!("{layout} fixture");
            if let Some(db) = &db {
                let table = if layout == "v1" {
                    "session"
                } else {
                    "session_v2"
                };
                let extra = if layout == "v1" { ",NULL" } else { "" };
                db.execute(
                    &format!("INSERT INTO {table} VALUES(?1,?2,'/fixture',1,2{extra})"),
                    rusqlite::params![sid, title],
                )
                .unwrap();
            } else {
                write_json(
                    home.join(format!("storage/session/project/{sid}.json")),
                    serde_json::json!({"id":sid,"title":title,"directory":"/fixture","time":{"created":1,"updated":2}}),
                );
            }
            for index in 0..turns {
                let mid = format!("msg_{sid}_{index}");
                let pid = format!("prt_{sid}_{index}");
                let message = serde_json::json!({"id":mid,"sessionID":sid,"role":"user","time":{"created":index+1}});
                let part = serde_json::json!({"id":pid,"sessionID":sid,"messageID":mid,"type": if sid == "ses_partial" {"unsupported"} else {"text"},"text":"Synthetic prompt"});
                if let Some(db) = &db {
                    if layout == "v1" {
                        db.execute(
                            "INSERT INTO message VALUES(?1,?2,?3,?4)",
                            rusqlite::params![mid, sid, index, message.to_string()],
                        )
                        .unwrap();
                        db.execute(
                            "INSERT INTO part VALUES(?1,?2,?3,?4)",
                            rusqlite::params![pid, mid, sid, part.to_string()],
                        )
                        .unwrap();
                    } else {
                        let content = if sid == "ses_partial" {
                            serde_json::json!({"files":[{"mime":"application/pdf"}]})
                        } else {
                            serde_json::json!({"text":"Synthetic prompt"})
                        };
                        db.execute(
                            "INSERT INTO session_message VALUES(?1,?2,'user',?3,?3,?4)",
                            rusqlite::params![mid, sid, index, content.to_string()],
                        )
                        .unwrap();
                    }
                } else {
                    write_json(
                        home.join(format!("storage/message/{sid}/{mid}.json")),
                        message,
                    );
                    write_json(home.join(format!("storage/part/{mid}/{pid}.json")), part);
                }
            }
        }
        drop(db);
        let before = snapshot();
        fn age_tree(path: &Path) {
            if path.is_dir() {
                for entry in fs::read_dir(path).unwrap() {
                    age_tree(&entry.unwrap().path());
                }
            }
            idle(path);
        }
        age_tree(&home);
        super::super::access::list().unwrap();
        let rows = || list(Agent::Opencode, 0, None).unwrap().rows;
        let scope = Grant::acquire(Agent::Opencode).unwrap().scope;
        let listed = rows();
        assert_eq!(listed.len(), 3);
        assert!(listed.iter().all(|row| row.trashable));
        assert!(listed
            .iter()
            .all(|row| row.cleanup_effect == trash::Effect::VaryOnly));
        let refs = listed
            .iter()
            .map(|row| row.reference.clone())
            .collect::<Vec<_>>();
        let stats =
            serde_json::to_value(trash::short_selection(Agent::Opencode, refs.clone()).unwrap())
                .unwrap();
        assert_eq!(stats["matches"].as_array().unwrap().len(), 1);
        assert_eq!(stats["skippedUnverified"], 1);
        let matches = trash::short_sessions(Agent::Opencode, refs).unwrap();
        assert_eq!(matches.len(), 1);
        let expected = listed
            .iter()
            .find(|row| row.native_id == "ses_short")
            .unwrap();
        assert_eq!(matches[0].key, expected.reference.key);
        super::super::access::update_global(super::super::access::GlobalMode::Off).unwrap();
        assert!(matches!(
            trash::move_sessions(Agent::Opencode, matches.clone()),
            Err("sessionHistory.denied")
        ));
        super::super::access::update_global(super::super::access::GlobalMode::On).unwrap();
        trash::move_sessions(Agent::Opencode, matches).unwrap();
        assert_eq!(rows().len(), 2);
        let entry = trash::list(Agent::Opencode, str::to_owned)
            .unwrap()
            .entries
            .pop()
            .unwrap();
        assert_eq!(entry.cleanup_effect, trash::Effect::VaryOnly);
        trash::restore(entry.reference).unwrap();
        assert_eq!(rows().len(), 3);
        age_tree(&home);
        trash::move_sessions(Agent::Opencode, vec![expected.reference.clone()]).unwrap();
        let entry = trash::list(Agent::Opencode, str::to_owned)
            .unwrap()
            .entries
            .pop()
            .unwrap();
        assert_eq!(entry.cleanup_effect, trash::Effect::VaryOnly);
        trash::purge(entry.reference).unwrap();
        assert_eq!(rows().len(), 2);
        assert!(trash::list(Agent::Opencode, str::to_owned)
            .unwrap()
            .entries
            .is_empty());
        assert_eq!(snapshot(), before);
        fs::remove_file(trash::index_path(Agent::Opencode, &scope)).unwrap();
    }
}

#[cfg(feature = "test-support")]
pub fn export_command_checks_consent_and_recycle_bin_in_disposable_homes() {
    const RUN: &str = "VARY_HISTORY_EXPORT_FIXTURE";
    const ID: &str = "00000000-0000-4000-8000-000000000001";
    const PROJECT: &str = "/fixture/project";
    let Some(root) = std::env::var_os(RUN) else {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fs::write(root.join("export-test.marker"), []).unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "export_command_checks_consent_and_recycle_bin_in_disposable_homes",
            ])
            .env(RUN, &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("CODEX_HOME", root.join("codex"))
            .env("CLAUDE_CONFIG_DIR", root.join("claude"))
            .env_remove("CODEX_SQLITE_HOME")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let root = PathBuf::from(root);
    assert!(root.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    assert!(root.join("export-test.marker").is_file());
    assert!(varyai_backend::config::get_device_config_dir().starts_with(&root));
    varyai_backend::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    for (agent, name) in [(Agent::Codex, "codex"), (Agent::Claude, "claude")] {
        let home = agent.home().unwrap();
        assert_eq!(home, root.join(name));
        let path = match agent {
            Agent::Codex => home.join(format!("sessions/rollout-{ID}.jsonl")),
            Agent::Claude => home.join(format!("projects/sample/{ID}.jsonl")),
            _ => panic!("unexpected native fixture format"),
        };
        let bytes = native::encode(
            agent,
            ID,
            PROJECT,
            "test",
            &[Turn::text(
                "user",
                "visible fixture API_KEY=synthetic-export-value",
                "",
            )],
        )
        .unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, &bytes).unwrap();
        let file = walk(&store(&home).unwrap(), agent, &home)
            .unwrap()
            .0
            .pop()
            .unwrap();
        let r = Reference {
            agent,
            key: file.key,
        };
        let export = || {
            tauri::async_runtime::block_on(export::native_history_markdown(
                r.clone(),
                digest(&bytes),
                false,
            ))
        };
        let preview = || {
            tauri::async_runtime::block_on(export::preview_native_history_markdown(
                r.clone(),
                digest(&bytes),
                false,
            ))
        };
        assert_eq!(preview(), Err("sessionHistory.denied"));
        assert_eq!(export(), Err("sessionHistory.denied"));
        let scope = digest(home.to_str().unwrap().as_bytes());
        super::super::access::update(agent, Some(&scope)).unwrap();
        assert_eq!(preview(), Ok(1));
        let copied = export().unwrap();
        assert!(copied.contains("visible fixture") && !copied.contains("synthetic-export-value"));
        // Active (< 60s) native-capable sessions fail closed rather than downgrading to VaryOnly.
        assert_eq!(
            trash::move_sessions(agent, vec![r.clone()]),
            Err("sessionHistory.nativeActive")
        );
        assert!(trash::list(agent, |_| String::new())
            .unwrap()
            .entries
            .is_empty());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        idle(&path);
        trash::move_sessions(agent, vec![r.clone()]).unwrap();
        assert!(!path.exists());
        assert_eq!(preview(), Err(STALE));
        assert_eq!(export(), Err(STALE));
        let receipt = trash::list(agent, |_| String::new())
            .unwrap()
            .entries
            .remove(0)
            .reference;
        trash::restore(receipt).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(preview(), Ok(1));
        assert!(export().unwrap().contains("visible fixture"));
        super::super::access::update(agent, None).unwrap();
        assert_eq!(preview(), Err("sessionHistory.denied"));
        assert_eq!(export(), Err("sessionHistory.denied"));
    }
}
