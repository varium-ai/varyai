//! Run the public history paths with real grants in a process with disposable homes.
use super::*;
use crate::proxy::intent::trace::Store;
use std::{fs, process::Command};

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

#[test]
fn recycle_bin_with_disposable_grants() {
    const FIXTURE: &str = "VARY_TRASH_TEST_FIXTURE";
    let Some(dir) = std::env::var_os(FIXTURE) else {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        fs::write(root.join("trash-test.marker"), []).unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "session_manager::history::trash_tests::recycle_bin_with_disposable_grants",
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
    assert!(crate::config::get_device_config_dir().starts_with(&fixture));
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
        let state_db = root.join(crate::codex_state_db::CODEX_STATE_DB_FILENAME);
        if agent == Agent::Codex {
            let db = rusqlite::Connection::open(&state_db).unwrap();
            db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE threads(id TEXT, name TEXT, title TEXT, model_provider TEXT, history_mode TEXT)").unwrap();
            db.execute(
                "INSERT INTO threads VALUES (?1, NULL, NULL, 'test', 'legacy')",
                [&id],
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
        trash::move_at(agent, vec![r.clone()], expired).unwrap();
        let listing_before = listing(&traces).unwrap();
        assert_eq!(listing_before.entries.len(), 1);
        let old_receipt = listing_before.entries[0].reference.clone();
        assert!(trash::purge(moved).is_err());
        trash::purge(old_receipt.clone()).unwrap();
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

#[test]
fn native_recycle_actions_follow_the_source_record() {
    let mut file = FileEntry {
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
        let allowed = matches!(
            agent,
            Agent::Claude
                | Agent::Codex
                | Agent::Pi
                | Agent::Omp
                | Agent::Grok
                | Agent::Gemini
                | Agent::Zcode
                | Agent::Kimi
                | Agent::Qwen
                | Agent::DeepseekHarness
                | Agent::Qoder
                | Agent::Workbuddy
                | Agent::WorkbuddyAi
        );
        let forget = match agent {
            Agent::Hermes => !handoff::cli_present("hermes"),
            Agent::Opencode => !handoff::cli_present("opencode"),
            _ => false,
        };
        assert_eq!(
            trash::eligible(agent, &file),
            allowed || forget,
            "{agent:?}"
        );
    }
    file.path = "workbuddy.db".into();
    for agent in [Agent::Workbuddy, Agent::WorkbuddyAi] {
        assert!(!trash::eligible(agent, &file));
    }
}

/// Exercise the normal grant/list/move/restore/purge paths between real client runs in a disposable home.
#[test]
#[ignore = "requires isolated native clients and a loopback model"]
fn installed_client_recycle_step() {
    let root = PathBuf::from(std::env::var_os("CC_SWITCH_TEST_HOME").unwrap())
        .canonicalize()
        .unwrap();
    assert!(root.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    assert!(root.join("vary-native-trash-fixture").is_file());
    assert_eq!(
        root,
        PathBuf::from(std::env::var_os("HOME").unwrap())
            .canonicalize()
            .unwrap()
    );
    let agent: Agent = serde_json::from_value(serde_json::Value::String(
        std::env::var("VARY_TRASH_AGENT").unwrap(),
    ))
    .unwrap();
    let home = agent.home().unwrap().canonicalize().unwrap();
    assert!(home.starts_with(&root));
    super::super::access::list().unwrap();
    assert_eq!(Grant::acquire(agent).unwrap().root, home);
    let id = std::env::var("VARY_TRASH_NATIVE_ID").unwrap();
    let rows = || {
        list(agent, 0, None)
            .unwrap()
            .rows
            .into_iter()
            .filter(|r| r.native_id == id)
            .collect::<Vec<_>>()
    };
    let bin = || trash::list(agent, |_| String::new()).unwrap().entries;
    match std::env::var("VARY_TRASH_STEP").unwrap().as_str() {
        "protected" => {
            let visible = rows();
            assert_eq!(visible.len(), 1);
            assert!(!visible[0].trashable);
            let reference = &visible[0].reference;
            assert_eq!(
                trash::move_sessions(agent, vec![reference.clone()]),
                Err(UNSUPPORTED)
            );
            assert_eq!(rows()[0].reference.key, reference.key);
            assert!(bin().is_empty());
        }
        "move" => {
            let mut visible = rows();
            assert_eq!(visible.len(), 1);
            assert!(visible[0].trashable);
            trash::move_sessions(agent, vec![visible.pop().unwrap().reference]).unwrap();
            assert!(rows().is_empty());
            assert_eq!(bin().len(), 1);
        }
        "restore" => {
            trash::restore(bin().pop().unwrap().reference).unwrap();
            assert_eq!(rows().len(), 1);
        }
        "purge" => {
            trash::purge(bin().pop().unwrap().reference).unwrap();
            assert!(rows().is_empty() && bin().is_empty());
        }
        _ => panic!("unexpected step"),
    }
}

#[test]
fn desktop_cleanup_across_granted_profiles() {
    const FIXTURE: &str = "VARY_DESKTOP_RECYCLE_FIXTURE";
    let Some(root) = std::env::var_os(FIXTURE) else {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "session_manager::history::trash_tests::desktop_cleanup_across_granted_profiles",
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
    let temp = PathBuf::from(root);
    assert!(temp.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    assert!(crate::config::get_device_config_dir().starts_with(&temp));
    let agent = Agent::ClaudeDesktop;
    let roots: Vec<_> = crate::claude_desktop_config::history_data_dirs()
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
    let acc = serde_json::to_value(crate::session_manager::access::list().unwrap()).unwrap();
    let scope = acc
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["agent"] == "claude-desktop")
        .unwrap()["scope"]
        .as_str()
        .unwrap();
    crate::session_manager::access::update(agent, Some(scope)).unwrap();
    let refs: Vec<_> = list(agent, 0, None)
        .unwrap()
        .rows
        .into_iter()
        .map(|r| {
            assert!(r.trashable);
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
            true
        );
    }
    let recycled = || trash::list(agent, str::to_owned).unwrap().entries;
    let entries = recycled();
    assert_eq!(entries.len(), 2);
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
        idle(&path);
        trash::move_sessions(agent, vec![r.reference.clone()]).unwrap();
        trash::purge(recycled().pop().unwrap().reference).unwrap();
        assert!(!path.exists());
    }
    assert!(recycled().is_empty() && list(agent, 0, None).unwrap().rows.is_empty());
}
