use super::*;
use tempfile::tempdir;

#[test]
fn grants_are_explicit_device_local_and_do_not_follow_an_agent_to_another_home() {
    let dir = tempdir().unwrap();
    let first = dir.path().join("first");
    let second = dir.path().join("second");
    fs::create_dir(&first).unwrap();
    fs::create_dir(&second).unwrap();
    let prefs = dir.path().join("device").join("history.json");
    let mut grants = read_settings(&prefs).unwrap();
    let codex = probe(Agent::Codex, &first, &grants);
    let scope = codex.scope.unwrap();
    assert!(!codex.granted);
    assert!(!prefs.exists());
    assert!(set_grant(&prefs, &mut grants, Agent::Codex, &first, Some(&scope)).is_ok());
    let mut grants = read_settings(&prefs).unwrap();
    assert!(probe(Agent::Codex, &first, &grants).granted);
    assert!(!probe(Agent::Claude, &first, &grants).granted);
    let moved = probe(Agent::Codex, &second, &grants);
    assert!(!moved.granted && moved.has_saved_grant);
    assert!(set_grant(&prefs, &mut grants, Agent::Codex, &second, Some(&scope)).is_err());
    set_grant(&prefs, &mut grants, Agent::Codex, &second, None).unwrap();
    assert!(!probe(Agent::Codex, &first, &read_settings(&prefs).unwrap()).granted);
    assert_eq!(fs::read_dir(first).unwrap().count(), 0);
}

#[test]
fn image_stores_require_a_current_grant() {
    let dir = tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    for (agent, name, extra) in [
        (Agent::Trae, "logs", "User/workspaceStorage"),
        (Agent::TraeIntl, "logs", "User/workspaceStorage"),
        (Agent::Zcode, "v2", "cli/artifacts"),
    ] {
        let root = base.join(name);
        fs::create_dir_all(&root).unwrap();
        let mut settings = Settings::default();
        let mut old = Sha256::new();
        old.update(root.to_str().unwrap());
        if agent == Agent::Zcode {
            old.update([0]);
            old.update(base.join("cli/db/db.sqlite").to_str().unwrap());
        }
        settings
            .grants
            .insert(agent, format!("{:x}", old.finalize()));
        let state = probe(agent, &root, &settings);
        assert!(!state.granted);
        assert!(state
            .home
            .unwrap()
            .contains(base.join(extra).to_str().unwrap()));
        settings.grants.insert(agent, state.scope.unwrap());
        assert!(probe(agent, &root, &settings).granted);
        settings.disabled.insert(agent);
        assert!(!probe(agent, &root, &settings).granted);
    }
}

#[test]
fn zcode_requires_permission_for_the_companion_message_database() {
    let dir = tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap().join(".zcode");
    let root = base.join("v2");
    fs::create_dir_all(&root).unwrap();
    let prefs = base.join("preferences.json");
    let mut settings = Settings::default();
    let old = format!("{:x}", Sha256::digest(root.to_str().unwrap().as_bytes()));
    settings.grants.insert(Agent::Zcode, old);
    let state = discover(&prefs, &mut settings, [(Agent::Zcode, root.clone())])
        .unwrap()
        .pop()
        .unwrap();
    assert!(!state.granted && state.has_saved_grant);
    assert!(state
        .home
        .unwrap()
        .contains(base.join("cli/db/db.sqlite").to_str().unwrap()));
    set_grant(
        &prefs,
        &mut settings,
        Agent::Zcode,
        &root,
        state.scope.as_deref(),
    )
    .unwrap();
    assert!(probe(Agent::Zcode, &root, &settings).granted);
}

#[test]
fn missing_store_cannot_be_created_by_granting_and_invalid_preferences_fail_closed() {
    let dir = tempdir().unwrap();
    let prefs = dir.path().join("history.json");
    let missing = dir.path().join("missing");
    let mut grants = Settings {
        enabled: true,
        ..Settings::default()
    };
    assert!(probe(Agent::Claude, &missing, &grants).scope.is_none());
    assert!(set_grant(
        &prefs,
        &mut grants,
        Agent::Claude,
        &missing,
        Some("invalid")
    )
    .is_err());
    assert!(!missing.exists());
    assert!(!prefs.exists());
    fs::write(&prefs, b"not json").unwrap();
    assert!(read_settings(&prefs).is_err());
    assert!(serde_json::from_str::<Agent>("\"unknown-agent\"").is_err());
}

#[cfg(windows)]
#[test]
fn wsl_and_unc_roots_are_rejected_before_filesystem_access() {
    for path in [
        r"\\wsl.localhost\Ubuntu\home\fixture",
        r"\\?\UNC\server\share",
        r"\\server\share",
    ] {
        assert!(!is_local_absolute(Path::new(path)));
    }
    assert!(is_local_absolute(Path::new(r"C:\Users\fixture")));
}

#[test]
fn history_inventory_covers_native_readers_and_the_external_omp_client_once() {
    use std::collections::HashSet;
    let ids: HashSet<_> = Agent::ALL.into_iter().map(Agent::gateway_id).collect();
    let expected: HashSet<String> = varyai_backend::app_config::AppType::all()
        .filter(|app| app.as_str() != "glm")
        .map(|app| app.as_str().to_owned())
        .chain(["omp".into()])
        .collect();
    assert_eq!(ids.len(), Agent::ALL.len());
    assert_eq!(ids, expected.iter().map(String::as_str).collect());
    for agent in Agent::ALL {
        assert_eq!(
            serde_json::from_value::<Agent>(serde_json::to_value(agent).unwrap()).unwrap(),
            agent
        );
    }
}

#[test]
fn every_history_agent_respects_disabled_global_and_changed_home_grants() {
    for agent in Agent::ALL {
        let dir = tempdir().unwrap();
        let first = dir.path().join("first");
        let second = dir.path().join("second");
        fs::create_dir(&first).unwrap();
        fs::create_dir(&second).unwrap();
        let prefs = dir.path().join("history.json");
        let mut settings = Settings::default();
        let scope = probe(agent, &first, &settings).scope.unwrap();
        set_grant(&prefs, &mut settings, agent, &first, Some(&scope)).unwrap();
        assert!(probe(agent, &first, &settings).granted);
        assert!(!probe(agent, &second, &settings).granted);
        set_global(&prefs, &mut settings, GlobalMode::Off).unwrap();
        assert!(!probe(agent, &first, &settings).granted);
        set_global(&prefs, &mut settings, GlobalMode::On).unwrap();
        assert!(probe(agent, &first, &settings).granted);
        set_grant(&prefs, &mut settings, agent, &first, None).unwrap();
        assert!(!probe(agent, &first, &settings).granted);
    }
}

#[test]
fn obsolete_glm_key_keeps_other_grants_readable() {
    let dir = tempdir().unwrap();
    let prefs = dir.path().join("history.json");
    fs::write(&prefs, br#"{"glm":"old","pi":"valid"}"#).unwrap();
    let grants = read_settings(&prefs).unwrap();
    assert!(grants.disabled.contains(&Agent::Gemini));
    assert_eq!(grants.grants.len(), 1);
    assert_eq!(
        grants.grants.get(&Agent::Pi).map(String::as_str),
        Some("valid")
    );
    assert!(serde_json::from_str::<Agent>(r#""glm""#).is_err());
}

#[test]
fn global_pause_preserves_agent_choices_and_reset_restores_discovery() {
    let dir = tempdir().unwrap();
    let prefs = dir.path().join("history.json");
    let a = Agent::Pi;
    let b = Agent::Codex;
    let mut settings = read_settings(&prefs).unwrap();
    assert!(settings.enabled);
    let homes = || [(a, dir.path().to_owned()), (b, dir.path().to_owned())];
    assert!(discover(&prefs, &mut settings, homes())
        .unwrap()
        .iter()
        .all(|s| s.granted));
    set_grant(&prefs, &mut settings, a, dir.path(), None).unwrap();
    set_global(&prefs, &mut settings, GlobalMode::Off).unwrap();
    assert!(discover(&prefs, &mut settings, homes())
        .unwrap()
        .iter()
        .all(|s| !s.granted));
    let mut settings = read_settings(&prefs).unwrap();
    set_global(&prefs, &mut settings, GlobalMode::On).unwrap();
    let stores = discover(&prefs, &mut settings, homes()).unwrap();
    assert!(!stores[0].granted && stores[1].granted);
    set_global(&prefs, &mut settings, GlobalMode::Restore).unwrap();
    assert!(discover(&prefs, &mut settings, homes())
        .unwrap()
        .iter()
        .all(|s| s.granted));
    let other = dir.path().join("other");
    fs::create_dir(&other).unwrap();
    assert!(!discover(&prefs, &mut settings, [(a, other)]).unwrap()[0].granted);
}

#[test]
fn bosagent_titles_reuse_existing_reading_settings_without_reauthorization() {
    let temp = tempdir().unwrap();
    let root = temp.path().join("BosAgent-cn/runtime/sessions");
    fs::create_dir_all(&root).unwrap();
    let canonical = root.canonicalize().unwrap();
    let mut settings = Settings::default();
    let stable_scope = format!(
        "{:x}",
        Sha256::digest(canonical.to_str().unwrap().as_bytes())
    );
    settings
        .grants
        .insert(Agent::Bosagent, stable_scope.clone());
    let state = probe(Agent::Bosagent, &canonical, &settings);
    assert!(state.granted);
    assert_eq!(state.scope.as_deref(), Some(stable_scope.as_str()));
    let mut expanded = Sha256::new();
    expanded.update(canonical.to_str().unwrap().as_bytes());
    expanded.update([0]);
    expanded.update(
        canonical
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("host/sessions.json")
            .to_str()
            .unwrap()
            .as_bytes(),
    );
    settings
        .grants
        .insert(Agent::Bosagent, format!("{:x}", expanded.finalize()));
    assert!(probe(Agent::Bosagent, &canonical, &settings).granted);
    let prefs = temp.path().join("history.json");
    assert!(
        discover(
            &prefs,
            &mut settings,
            [(Agent::Bosagent, canonical.clone())]
        )
        .unwrap()[0]
            .granted
    );
    assert_eq!(settings.grants.get(&Agent::Bosagent), Some(&stable_scope));
    settings.disabled.insert(Agent::Bosagent);
    assert!(!probe(Agent::Bosagent, &canonical, &settings).granted);
    settings.disabled.clear();
    settings.enabled = false;
    assert!(!probe(Agent::Bosagent, &canonical, &settings).granted);
    settings.enabled = true;
    let other = temp.path().join("BosAgent-global/runtime/sessions");
    fs::create_dir_all(&other).unwrap();
    assert!(!probe(Agent::Bosagent, &other, &settings).granted);
}
