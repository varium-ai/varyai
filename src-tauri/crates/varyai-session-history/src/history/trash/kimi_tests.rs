#![allow(dead_code)]
use super::*;
use crate::access::AgentAccessExt;
use serde_json::json;
use std::process::Command;

fn write(root: &Path, path: &Path, bytes: &[u8]) {
    let target = root.join(path);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(target, bytes).unwrap();
}

fn age(root: &Path) {
    if root.is_dir() {
        for entry in fs::read_dir(root).unwrap() {
            age(&entry.unwrap().path());
        }
    }
    super::super::trash_tests::idle(root);
}

#[cfg(feature = "test-support")]
pub fn kimi_trash_titles_survive_new_legacy_reload_and_restore() {
    const FIXTURE: &str = "VARY_KIMI_TRASH_TITLE_FIXTURE";
    let Some(fixture) = std::env::var_os(FIXTURE) else {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        fs::write(root.join("kimi-trash.marker"), []).unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "kimi_trash_titles_survive_new_legacy_reload_and_restore",
                "--nocapture",
            ])
            .env(FIXTURE, &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("HOME", &root)
            .env("XDG_DATA_HOME", root.join("data"))
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("APPDATA", root.join("AppData/Roaming"))
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let fixture = PathBuf::from(fixture);
    assert!(fixture.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    assert!(fixture.join("kimi-trash.marker").is_file());
    assert!(varyai_backend::config::get_device_config_dir().starts_with(&fixture));
    let root = Agent::Kimi.home().unwrap();
    assert!(root.starts_with(&fixture));
    fs::create_dir_all(&root).unwrap();
    let scope = digest(root.canonicalize().unwrap().to_str().unwrap().as_bytes());
    super::super::super::access::update(Agent::Kimi, Some(&scope)).unwrap();
    for mode in [
        "new",
        "legacy",
        "moved",
        "compressed",
        "suppressed",
        "saved",
        "empty",
        "malformed",
        "missing",
        "identity",
    ] {
        let session = PathBuf::from(format!("sessions/work/{mode}"));
        let mut state = session.join("state.json");
        let journal = session.join("agents/main/wire.jsonl");
        let mut metadata = json!({"sessionId":mode,"createdAt":1001,"workDir":"/synthetic/project","custom":{"fixture":true}});
        if mode == "saved" {
            metadata["title"] = json!("Saved synthetic title");
        }
        let prompt = format!("Synthetic question {mode}");
        let wire = match mode {
            "empty" | "missing" => String::new(),
            "malformed" => "{invalid synthetic record}\n".into(),
            _ => [
                json!({"type":"turn.prompt","origin":{"kind":"agent"},"input":"Internal synthetic prompt"}),
                json!({"type":"turn.prompt","origin":{"kind":"user"},"input":[{"type":"text","text":prompt}]}),
                json!({"type":"turn.prompt","origin":{"kind":"user"},"input":"Later synthetic question"}),
            ].map(|row| row.to_string()).join("\n") + "\n",
        };
        write(&root, &state, metadata.to_string().as_bytes());
        write(&root, &journal, wire.as_bytes());
        write(
            &root,
            &session.join("agents/child/wire.jsonl"),
            b"Synthetic child context",
        );
        if mode == "compressed" {
            state = compression::pack_fixture(&root.join(&state))
                .strip_prefix(&root)
                .unwrap()
                .to_owned();
        }
        age(&root);
        let native = super::super::list(Agent::Kimi, 0, None)
            .unwrap()
            .rows
            .into_iter()
            .find(|row| row.native_id == mode)
            .unwrap();
        let expected = match mode {
            "saved" => Some("Saved synthetic title".to_owned()),
            "empty" | "malformed" | "missing" => None,
            _ => Some(prompt.clone()),
        };
        assert_eq!(native.title, expected);
        move_sessions(Agent::Kimi, vec![native.reference]).unwrap();
        let grant = Grant::acquire(Agent::Kimi).unwrap();
        let home = store(&root).unwrap();
        let mut index = load(&grant).unwrap();
        let deleted = index.get_mut(mode).unwrap().as_mut().unwrap();
        let reference = Reference {
            agent: Agent::Kimi,
            key: deleted.key.clone(),
        };
        let bin = files::bin(&home, &deleted.key, false).unwrap();
        let mut plan = files::read(&bin, deleted.manifest.as_deref().unwrap()).unwrap();
        if mode == "new" {
            assert_eq!(plan.title, expected);
        }
        if matches!(mode, "legacy" | "moved" | "compressed" | "identity") {
            plan.title = None;
            if mode == "moved" {
                plan.archive = None;
                files::transfer(&home, &bin, &plan, false, |_| false).unwrap();
            }
            bin.remove_file("manifest.json").unwrap();
            deleted.manifest = Some(files::save(&bin, &plan).unwrap());
            save_index(&grant, &index).unwrap();
        } else if mode == "suppressed" {
            deleted.manifest = None;
            save_index(&grant, &index).unwrap();
        }
        if mode == "identity" {
            metadata["sessionId"] = json!("another-synthetic-session");
            write(&root, &state, metadata.to_string().as_bytes());
        }
        if mode == "missing" {
            fs::remove_file(root.join(&journal)).unwrap();
        }
        let manifest_before = bin.read("manifest.json").unwrap();
        let index_before = fs::read(grant_index_path(&grant)).unwrap();
        for _reload in 0..2 {
            let listing = list(Agent::Kimi, |id| format!("synthetic-{id}")).unwrap();
            assert_eq!(listing.entries.len(), 1);
            assert_eq!(
                listing.entries[0].title,
                if mode == "identity" {
                    None
                } else {
                    expected.clone()
                }
            );
            assert_eq!(bin.read("manifest.json").unwrap(), manifest_before);
            assert_eq!(fs::read(grant_index_path(&grant)).unwrap(), index_before);
        }
        if mode == "identity" {
            metadata["sessionId"] = json!(mode);
            metadata["archived"] = json!(true);
            write(&root, &state, metadata.to_string().as_bytes());
        }
        drop(bin);
        restore(reference).unwrap();
        assert!(list(Agent::Kimi, str::to_owned).unwrap().entries.is_empty());
        if mode == "missing" {
            assert!(!root.join(&journal).exists());
        } else {
            assert_eq!(fs::read(root.join(&journal)).unwrap(), wire.as_bytes());
        }
        assert_eq!(
            fs::read(root.join(session.join("agents/child/wire.jsonl"))).unwrap(),
            b"Synthetic child context"
        );
        let (_, restored) = archive::document(&home, &state).unwrap();
        assert_eq!(restored["custom"], json!({"fixture":true}));
        assert_eq!(
            restored["archived"],
            if matches!(mode, "moved" | "suppressed") {
                json!(true)
            } else {
                serde_json::Value::Null
            }
        );
        if mode != "missing" {
            let restored_card = super::super::list(Agent::Kimi, 0, None)
                .unwrap()
                .rows
                .into_iter()
                .find(|row| row.native_id == mode)
                .unwrap();
            assert_eq!(restored_card.title, expected);
        }
    }
}

#[cfg(feature = "test-support")]
pub fn kimi_purge_updates_session_index_and_dirty_markers_and_upgrades_legacy_receipts() {
    const FIXTURE: &str = "VARY_KIMI_PURGE_SYNC_FIXTURE";
    let Some(fixture) = std::env::var_os(FIXTURE) else {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "kimi_purge_updates_session_index_and_dirty_markers_and_upgrades_legacy_receipts",
            ])
            .env(FIXTURE, &root)
            .env("CC_SWITCH_TEST_HOME", &root)
            .env("HOME", &root)
            .env("USERPROFILE", &root)
            .env("XDG_DATA_HOME", root.join("data"))
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("APPDATA", root.join("AppData/Roaming"))
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let fixture = PathBuf::from(fixture);
    assert!(fixture.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    let root = Agent::Kimi.home().unwrap();
    assert!(root.starts_with(&fixture));
    fs::create_dir_all(&root).unwrap();
    let scope = digest(root.canonicalize().unwrap().to_str().unwrap().as_bytes());
    super::super::super::access::update(Agent::Kimi, Some(&scope)).unwrap();

    let dirty_entries = || -> Vec<String> {
        let dir = root.join("sessions/.index-dirty");
        if !dir.is_dir() {
            return Vec::new();
        }
        fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    };

    for id in ["session_primary", "session_legacy", "session_neighbor"] {
        let session = PathBuf::from(format!("sessions/work/{id}"));
        let state = session.join("state.json");
        let meta = json!({"sessionId":id,"createdAt":1001,"updatedAt":2002,"archived":false,"workDir":"/synthetic/project"});
        write(&root, &state, meta.to_string().as_bytes());
        write(
            &root,
            &session.join("agents/main/wire.jsonl"),
            format!(
                "{}\n",
                json!({"type":"turn.prompt","origin":{"kind":"user"},"input":format!("Prompt {id}")})
            )
            .as_bytes(),
        );
    }
    let index_file = root.join("session_index.jsonl");
    let initial_index = format!(
        "{}\n{}\n{}",
        json!({"sessionId":"session_primary","sessionDir":"sessions/work/session_primary","workDir":"/synthetic/project"}),
        json!({"sessionId":"session_legacy","sessionDir":"sessions/work/session_legacy","workDir":"/synthetic/project"}),
        json!({"sessionId":"session_neighbor","sessionDir":"sessions/work/session_neighbor","workDir":"/synthetic/project"}),
    );
    // Intentionally omit trailing newline to verify mark_purged separates JSONL records cleanly.
    fs::write(&index_file, &initial_index).unwrap();

    // Active (< 60s) session must fail closed with nativeActive instead of downgrading to VaryOnly.
    let rows = super::super::list(Agent::Kimi, 0, None).unwrap().rows;
    let primary_ref = rows
        .iter()
        .find(|r| r.native_id == "session_primary")
        .unwrap()
        .reference
        .clone();
    assert_eq!(
        move_sessions(Agent::Kimi, vec![primary_ref.clone()]),
        Err("sessionHistory.nativeActive")
    );
    assert!(list(Agent::Kimi, str::to_owned).unwrap().entries.is_empty());

    // Normal idle archive -> restore -> archive -> purge lifecycle writes dirty markers and tombstone.
    age(&root);
    move_sessions(Agent::Kimi, vec![primary_ref.clone()]).unwrap();
    assert!(
        dirty_entries()
            .iter()
            .any(|name| name.starts_with("session_primary.")),
        "archiving Kimi session must write .index-dirty marker"
    );
    fs::remove_dir_all(root.join("sessions/.index-dirty")).unwrap();
    let entry = list(Agent::Kimi, str::to_owned)
        .unwrap()
        .entries
        .pop()
        .unwrap();
    assert_eq!(entry.cleanup_effect, Effect::NativeArchive);
    restore(entry.reference).unwrap();
    assert!(
        dirty_entries()
            .iter()
            .any(|name| name.starts_with("session_primary.")),
        "restoring Kimi session must write .index-dirty marker"
    );
    fs::remove_dir_all(root.join("sessions/.index-dirty")).unwrap();
    age(&root);
    move_sessions(Agent::Kimi, vec![primary_ref]).unwrap();
    fs::remove_dir_all(root.join("sessions/.index-dirty")).unwrap();
    let entry = list(Agent::Kimi, str::to_owned)
        .unwrap()
        .entries
        .pop()
        .unwrap();
    purge(entry.reference).unwrap();
    assert!(!root.join("sessions/work/session_primary").exists());
    assert!(root.join("sessions/work/session_neighbor").exists());
    assert!(
        dirty_entries()
            .iter()
            .any(|name| name.starts_with("session_primary.")),
        "purging Kimi session must write .index-dirty marker"
    );
    let index_lines: Vec<serde_json::Value> = fs::read_to_string(&index_file)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(index_lines
        .iter()
        .any(|row| row["sessionId"] == "session_primary" && row["deleted"] == true));

    // Pre-existing manifest-less receipt (created before this fix) must list as NativeArchive and delete natively on purge.
    let legacy_ref = super::super::list(Agent::Kimi, 0, None)
        .unwrap()
        .rows
        .into_iter()
        .find(|r| r.native_id == "session_legacy")
        .unwrap()
        .reference;
    let grant = Grant::acquire(Agent::Kimi).unwrap();
    let key = digest(Uuid::new_v4().as_bytes());
    let mut index = load(&grant).unwrap();
    index.insert(
        "session_legacy".into(),
        Some(Deleted {
            key: key.clone(),
            native_key: Some(legacy_ref.key),
            deleted_at: 1,
            root_index: 0,
            gateway_cutoff: None,
            manifest: None,
            phase: Phase::Ready,
        }),
    );
    save_index(&grant, &index).unwrap();
    let legacy_entry = list(Agent::Kimi, str::to_owned)
        .unwrap()
        .entries
        .pop()
        .unwrap();
    assert_eq!(legacy_entry.cleanup_effect, Effect::NativeArchive);
    age(&root);
    purge(legacy_entry.reference).unwrap();
    assert!(!root.join("sessions/work/session_legacy").exists());
    assert!(root.join("sessions/work/session_neighbor").exists());
    let index_lines: Vec<serde_json::Value> = fs::read_to_string(&index_file)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(index_lines
        .iter()
        .any(|row| row["sessionId"] == "session_legacy" && row["deleted"] == true));
}
