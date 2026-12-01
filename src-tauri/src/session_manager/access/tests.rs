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
    let mut grants = read_grants(&prefs).unwrap();
    let codex = probe(Agent::Codex, &first, &grants);
    let scope = codex.scope.unwrap();
    assert!(!codex.granted);
    assert!(!prefs.exists());
    assert!(set_grant(&prefs, &mut grants, Agent::Codex, &first, Some(&scope)).is_ok());
    let mut grants = read_grants(&prefs).unwrap();
    assert!(probe(Agent::Codex, &first, &grants).granted);
    assert!(!probe(Agent::Claude, &first, &grants).granted);
    let moved = probe(Agent::Codex, &second, &grants);
    assert!(!moved.granted && moved.has_saved_grant);
    assert!(set_grant(&prefs, &mut grants, Agent::Codex, &second, Some(&scope)).is_err());
    set_grant(&prefs, &mut grants, Agent::Codex, &second, None).unwrap();
    assert!(!probe(Agent::Codex, &first, &read_grants(&prefs).unwrap()).granted);
    assert_eq!(fs::read_dir(first).unwrap().count(), 0);
}

#[test]
fn missing_store_cannot_be_created_by_granting_and_invalid_preferences_fail_closed() {
    let dir = tempdir().unwrap();
    let prefs = dir.path().join("history.json");
    let missing = dir.path().join("missing");
    let mut grants = Grants::default();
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
    assert!(read_grants(&prefs).is_err());
    assert!(serde_json::from_str::<Agent>("\"claude-desktop\"").is_err());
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
