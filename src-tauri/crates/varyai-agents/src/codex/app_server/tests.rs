use super::*;
use serde_json::json;
use std::fs;

fn server(pid: i32) -> Instance {
    Instance {
        pid,
        started_us: pid as u64 * 1_000_000,
    }
}

#[test]
fn route_change_waits_for_settling_and_running_turns() {
    let mut m = Monitor::default();
    let old = vec![server(10)];
    assert_eq!(m.observe([1; 32], old.clone(), false, 0), Action::None);
    assert_eq!(m.observe([2; 32], old.clone(), false, 1), Action::None);
    assert_eq!(m.observe([2; 32], old.clone(), false, 3), Action::None);
    assert_eq!(m.observe([2; 32], old.clone(), true, 8), Action::None);
    assert_eq!(
        m.observe([2; 32], old.clone(), false, 9),
        Action::Restart(old.clone())
    );
    assert_eq!(
        m.observe([2; 32], old.clone(), false, 10),
        Action::Restart(old)
    );
    assert_eq!(
        m.observe([2; 32], vec![server(11)], false, 11),
        Action::Recovered
    );
    assert_eq!(
        m.observe([2; 32], vec![server(11)], false, 20),
        Action::None
    );
}

#[test]
fn disconnecting_native_route_refreshes_the_old_app_server_when_idle(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let config = dir.path().join("config.toml");
    let restored = "model='synthetic'\n";
    fs::write(&config, restored)?;
    let original_route = fingerprint(&config).map_err(|_| "original route")?;
    fs::write(
        &config,
        format!("{restored}openai_base_url='http://127.0.0.1:1234/backend-api/codex'\n"),
    )?;
    let connected_route = fingerprint(&config).map_err(|_| "connected route")?;
    assert_ne!(connected_route, original_route);
    let mut monitor = Monitor::default();
    let old = vec![server(10)];
    assert_eq!(
        monitor.observe(connected_route, old.clone(), false, 0),
        Action::None
    );

    fs::write(&config, restored)?;
    let restored_route = fingerprint(&config).map_err(|_| "restored route")?;
    assert_eq!(restored_route, original_route);
    assert_eq!(
        monitor.observe(restored_route, old.clone(), true, 1),
        Action::None
    );
    assert_eq!(
        monitor.observe(restored_route, old.clone(), true, 10),
        Action::None
    );
    assert_eq!(
        monitor.observe(restored_route, old.clone(), false, 11),
        Action::Restart(old)
    );
    let replacement = vec![server(11)];
    assert_eq!(
        monitor.observe(restored_route, replacement.clone(), false, 12),
        Action::Recovered
    );
    assert_eq!(
        monitor.observe(restored_route, replacement, false, 20),
        Action::None
    );
    Ok(())
}

#[test]
fn another_tools_restart_is_adopted_without_terminating_its_replacement() {
    let mut m = Monitor::default();
    m.observe([1; 32], vec![server(10)], false, 0);
    m.observe([2; 32], vec![server(10)], false, 1);
    assert_eq!(
        m.observe([2; 32], vec![server(11)], false, 2),
        Action::Recovered
    );
    assert_eq!(
        m.observe([2; 32], vec![server(11)], false, 10),
        Action::None
    );
}

#[test]
fn rapid_switches_restart_only_the_final_route_and_timeout_is_bounded() {
    let mut m = Monitor::default();
    let old = vec![server(10)];
    m.observe([1; 32], old.clone(), false, 0);
    m.observe([2; 32], old.clone(), false, 1);
    m.observe([3; 32], old.clone(), false, 3);
    assert_eq!(m.observe([3; 32], old.clone(), false, 5), Action::None);
    assert_eq!(
        m.observe([3; 32], old.clone(), false, 6),
        Action::Restart(old.clone())
    );
    assert_eq!(m.observe([3; 32], vec![], false, 7), Action::None);
    assert_eq!(m.observe([3; 32], vec![], false, 36), Action::None);
    assert_eq!(m.observe([3; 32], vec![], false, 37), Action::TimedOut);
    assert_eq!(m.observe([3; 32], old, false, 40), Action::None);
}

#[test]
fn accepted_signals_retry_still_running_servers_three_times_and_preserve_replacements() {
    let mut m = Monitor::default();
    let old = vec![server(10), server(11)];
    m.observe([1; 32], old.clone(), false, 0);
    m.observe([2; 32], old.clone(), false, 1);
    assert_eq!(
        m.observe([2; 32], old.clone(), false, 5),
        Action::Restart(old)
    );
    let running = vec![server(11), server(12)];
    for now in [7, 9] {
        assert_eq!(
            m.observe([2; 32], running.clone(), false, now),
            Action::Restart(vec![server(11)])
        );
    }
    assert_eq!(m.observe([2; 32], running, false, 11), Action::None);
    assert_eq!(m.snapshot(), ReloadState::Restarting);
    assert_eq!(
        m.observe([2; 32], vec![server(12)], false, 12),
        Action::Recovered
    );
}

#[test]
fn final_recheck_deferral_refunds_retry_budget_without_forgetting_prior_signals() {
    let mut m = Monitor::default();
    let old = vec![server(10)];
    m.observe([1; 32], old.clone(), false, 0);
    m.observe([2; 32], old.clone(), false, 1);
    for now in [5, 7, 9, 11] {
        assert_eq!(
            m.observe([2; 32], old.clone(), false, now),
            Action::Restart(old.clone())
        );
        m.defer();
    }
    assert_eq!(
        m.observe([2; 32], old.clone(), false, 15),
        Action::Restart(old.clone())
    );
    assert_eq!(m.observe([2; 32], old.clone(), true, 17), Action::None);
    assert_eq!(
        m.observe([2; 32], old.clone(), false, 19),
        Action::Restart(old.clone())
    );
    m.defer();
    assert!(m.running[0].attempted);
    for now in [21, 23] {
        assert_eq!(
            m.observe([2; 32], old.clone(), false, now),
            Action::Restart(old.clone())
        );
    }
    assert_eq!(m.observe([2; 32], old, false, 24), Action::None);
}

#[test]
fn failed_termination_does_not_skip_other_desktop_servers() {
    let targets = vec![server(10), server(11), server(12)];
    let mut attempted = Vec::new();
    let failed = terminate_targets(&targets, |target| {
        attempted.push(target.pid);
        if target.pid == 11 {
            Err(())
        } else {
            Ok(())
        }
    });
    assert_eq!(attempted, vec![10, 11, 12]);
    assert_eq!(failed, vec![server(11)]);
}

#[test]
fn replacement_gets_thirty_seconds_after_a_slow_old_server_exits() {
    let mut m = Monitor::default();
    let old = vec![server(10)];
    m.observe([1; 32], old.clone(), false, 0);
    m.observe([2; 32], old.clone(), false, 1);
    assert_eq!(
        m.observe([2; 32], old.clone(), false, 5),
        Action::Restart(old.clone())
    );
    assert_eq!(
        m.observe([2; 32], old.clone(), false, 24),
        Action::Restart(old)
    );
    assert_eq!(m.observe([2; 32], vec![], false, 25), Action::None);
    assert_eq!(m.observe([2; 32], vec![], false, 54), Action::None);
    assert_eq!(
        m.observe([2; 32], vec![server(11)], false, 55),
        Action::Recovered
    );
}

#[test]
fn startup_and_pid_reuse_do_not_restart_a_new_server() {
    let mut m = Monitor::default();
    m.observe([1; 32], vec![server(10)], false, 0);
    let replacement = Instance {
        pid: 10,
        started_us: 99_000_000,
    };
    assert_eq!(
        m.observe([2; 32], vec![replacement.clone()], false, 2),
        Action::None
    );
    assert_eq!(
        m.observe([2; 32], vec![replacement], false, 10),
        Action::None
    );
}

#[test]
fn a_turn_starting_during_the_final_recheck_defers_instead_of_losing_the_restart() {
    let mut m = Monitor::default();
    let old = vec![server(10)];
    m.observe([1; 32], old.clone(), false, 0);
    m.observe([2; 32], old.clone(), false, 1);
    assert_eq!(
        m.observe([2; 32], old.clone(), false, 5),
        Action::Restart(old.clone())
    );
    m.defer();
    assert_eq!(m.observe([2; 32], old.clone(), true, 7), Action::None);
    assert_eq!(
        m.observe([2; 32], old.clone(), false, 50),
        Action::Restart(old)
    );
}

#[test]
fn selected_profile_overrides_the_top_level_route() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let config = dir.path().join("config.toml");
    let text = "model_provider='unused'\nprofile='active'\n[profiles.active]\nmodel_provider='varyai'\n[model_providers.varyai]\nbase_url='http://127.0.0.1:1234/intent/v1'\n[model_providers.unused]\nbase_url='https://synthetic.example/v1'\n";
    fs::write(&config, text)?;
    let before = fingerprint(&config).map_err(|_| "fingerprint")?;
    fs::write(
        &config,
        text.replace(
            "https://synthetic.example",
            "https://other.synthetic.example",
        ),
    )?;
    assert_eq!(fingerprint(&config).map_err(|_| "fingerprint")?, before);
    fs::write(&config, text.replace("profile='active'", "profile='other'"))?;
    assert!(fingerprint(&config).is_err());
    Ok(())
}

#[test]
fn legacy_turn_activity_and_unreadable_history_fail_safely(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let sessions = dir.path().join("sessions/2026/11/06");
    fs::create_dir_all(&sessions)?;
    let rollout = sessions.join("synthetic.jsonl");
    let start = json!({"timestamp":"2026-11-06T00:00:00Z", "type":"event_msg", "payload":{"type":"task_started"}});
    let since =
        chrono::DateTime::parse_from_rfc3339("2026-11-05T23:59:00Z")?.timestamp_micros() as u64;
    fs::write(&rollout, format!("{start}\n"))?;
    assert!(activity::busy(dir.path(), since).map_err(|_| "activity")?);
    fs::write(
        &rollout,
        format!(
            "{start}\n{}\n",
            json!({"type":"event_msg", "payload":{"type":"task_complete"}})
        ),
    )?;
    assert!(!activity::busy(dir.path(), since).map_err(|_| "activity")?);
    fs::write(&rollout, "partial JSON")?;
    assert!(activity::busy(dir.path(), since).is_err());
    fs::remove_file(&rollout)?;
    fs::write(dir.path().join("thread_history_1.sqlite"), "invalid SQLite")?;
    assert!(activity::busy(dir.path(), since).is_err());
    Ok(())
}

#[test]
fn fingerprint_ignores_editor_preferences_and_inactive_providers_but_tracks_routing(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let config = dir.path().join("config.toml");
    let text = "model_provider='magpie'\nmodel='one'\n[model_providers.magpie]\nbase_url='http://127.0.0.1:1234/v1'\nexperimental_bearer_token='synthetic-one'\n";
    fs::write(&config, text)?;
    let original = fingerprint(&config).map_err(|_| "fingerprint")?;
    fs::write(
        &config,
        format!(
            "{}\n[model_providers.unused]\nbase_url='https://synthetic.example/v1'\n",
            text.replace("model='one'", "model='two'")
        ),
    )?;
    assert_eq!(fingerprint(&config).map_err(|_| "fingerprint")?, original);
    fs::write(&config, text.replace("1234/v1", "1235/v1"))?;
    assert_ne!(fingerprint(&config).map_err(|_| "fingerprint")?, original);
    Ok(())
}

#[test]
fn fingerprint_tracks_account_identity_but_ignores_catalog_contents_and_token_refresh(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let config = dir.path().join("config.toml");
    let auth = dir.path().join("auth.json");
    fs::write(&config, "model_catalog_json='catalog.json'\n")?;
    fs::write(dir.path().join("catalog.json"), r#"{"models":[]}"#)?;
    let login = json!({"auth_mode":"chatgpt", "tokens":{"account_id":"synthetic-account", "access_token":"synthetic-old"}});
    fs::write(&auth, serde_json::to_vec(&login)?)?;
    let original = fingerprint(&config).map_err(|_| "fingerprint")?;
    let mut refreshed = login;
    refreshed["tokens"]["access_token"] = json!("synthetic-new");
    fs::write(&auth, serde_json::to_vec(&refreshed)?)?;
    assert_eq!(fingerprint(&config).map_err(|_| "fingerprint")?, original);
    refreshed["tokens"]["account_id"] = json!("synthetic-other");
    fs::write(&auth, serde_json::to_vec(&refreshed)?)?;
    let account_route = fingerprint(&config).map_err(|_| "fingerprint")?;
    assert_ne!(account_route, original);
    fs::write(
        dir.path().join("catalog.json"),
        r#"{"models":[{"slug":"synthetic"}]}"#,
    )?;
    let changed = fingerprint(&config).map_err(|_| "fingerprint")?;
    fs::write(dir.path().join("catalog.json"), "invalid")?;
    assert_eq!(fingerprint(&config).map_err(|_| "fingerprint")?, changed);
    assert_eq!(changed, account_route);
    Ok(())
}

#[test]
fn catalog_flaps_and_partial_writes_only_affect_manual_freshness(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let config = dir.path().join("config.toml");
    let catalog = dir.path().join("models.json");
    fs::write(&config, "model_catalog_json='models.json'\n")?;
    fs::write(&catalog, r#"{"models":[{"slug":"one"},{"slug":"two"}]}"#)?;
    let route = fingerprint(&config).map_err(|_| "fingerprint")?;
    let (original, modified) = catalog_sample(&config).map_err(|_| "catalog")?;
    assert!(modified > 0);
    for contents in [r#"{"models":[{"slug":"one"}]}"#, r#"{"models":[]}"#] {
        fs::write(&catalog, contents)?;
        assert_eq!(fingerprint(&config).map_err(|_| "fingerprint")?, route);
        assert_ne!(
            catalog_fingerprint(&config).map_err(|_| "catalog")?,
            original
        );
    }
    fs::write(&catalog, r#"{"models":[{"slug":"partial"#)?;
    assert!(catalog_sample(&config).is_err());
    assert_eq!(fingerprint(&config).map_err(|_| "fingerprint")?, route);
    fs::remove_file(&catalog)?;
    assert!(catalog_sample(&config).is_err());
    assert_eq!(fingerprint(&config).map_err(|_| "fingerprint")?, route);
    Ok(())
}

#[test]
fn invalid_selected_route_fields_are_unknown_instead_of_a_default_route(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let config = dir.path().join("config.toml");
    for invalid in [
        "model_provider=42\n",
        "openai_base_url=42\n",
        "model_provider='relay'\n[model_providers.relay]\nrequires_openai_auth='false'\n",
        "model_provider='relay'\n[model_providers.relay]\nbase_url=42\n",
    ] {
        fs::write(&config, invalid)?;
        assert!(fingerprint(&config).is_err());
    }
    Ok(())
}

#[test]
fn final_rechecks_require_a_valid_catalog_and_preserve_the_route(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let config = dir.path().join("config.toml");
    let catalog = dir.path().join("models.json");
    fs::write(&config, "model_catalog_json='models.json'\n")?;
    fs::write(&catalog, "invalid")?;
    let route = fingerprint(&config).map_err(|_| "fingerprint")?;
    assert!(!files_unchanged(&config, route, None));
    fs::write(&catalog, r#"{"models":[]}"#)?;
    let digest = catalog_fingerprint(&config).map_err(|_| "catalog")?;
    assert!(files_unchanged(&config, route, Some(digest)));
    fs::write(&catalog, "partial")?;
    assert!(!files_unchanged(&config, route, Some(digest)));
    fs::write(&catalog, r#"{"models":[]}"#)?;
    fs::write(&config, "model_provider='")?;
    assert!(!files_unchanged(&config, route, Some(digest)));
    Ok(())
}

#[test]
fn catalog_pointer_and_provider_label_are_not_routing_changes(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let config = dir.path().join("config.toml");
    let text = "model_provider='relay'\nmodel_catalog_json='one.json'\n[model_providers.relay]\nname='Before'\nbase_url='https://synthetic.example/v1'\n";
    fs::write(&config, text)?;
    let before = fingerprint(&config).map_err(|_| "fingerprint")?;
    fs::write(
        &config,
        text.replace("one.json", "two.json")
            .replace("Before", "After"),
    )?;
    assert_eq!(fingerprint(&config).map_err(|_| "fingerprint")?, before);
    Ok(())
}

#[test]
fn identical_provider_labels_and_endpoints_do_not_hide_an_identity_switch(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let config = dir.path().join("config.toml");
    let text = "model_provider='previous'\n[model_providers.previous]\nname='Synthetic gateway'\nbase_url='http://127.0.0.1:1234/v1'\n[model_providers.varyai]\nname='Synthetic gateway'\nbase_url='http://127.0.0.1:1234/v1'\n";
    fs::write(&config, text)?;
    let before = fingerprint(&config).map_err(|_| "fingerprint")?;
    fs::write(
        &config,
        text.replacen("model_provider='previous'", "model_provider='varyai'", 1),
    )?;
    let after = fingerprint(&config).map_err(|_| "fingerprint")?;
    assert_ne!(before, after);
    let mut monitor = Monitor::default();
    let old = vec![server(10)];
    monitor.observe(before, old.clone(), false, 0);
    monitor.observe(after, old.clone(), false, 1);
    assert_eq!(
        monitor.observe(after, old.clone(), false, 5),
        Action::Restart(old)
    );
    Ok(())
}

#[test]
fn providers_without_openai_auth_ignore_account_switches() -> Result<(), Box<dyn std::error::Error>>
{
    let dir = tempfile::tempdir()?;
    let config = dir.path().join("config.toml");
    let text = "model_provider='relay'\n[model_providers.relay]\nbase_url='https://synthetic.example/v1'\nrequires_openai_auth=false\n";
    fs::write(&config, text)?;
    let before = fingerprint(&config).map_err(|_| "fingerprint")?;
    fs::write(
        dir.path().join("auth.json"),
        r#"{"tokens":{"account_id":"synthetic"}}"#,
    )?;
    assert_eq!(fingerprint(&config).map_err(|_| "fingerprint")?, before);
    fs::write(&config, text.replace("false", "true"))?;
    let with_auth = fingerprint(&config).map_err(|_| "fingerprint")?;
    fs::write(
        dir.path().join("auth.json"),
        r#"{"tokens":{"account_id":"other"}}"#,
    )?;
    assert_ne!(fingerprint(&config).map_err(|_| "fingerprint")?, with_auth);
    Ok(())
}

#[test]
fn missing_config_restores_default_route_but_invalid_profile_is_unknown(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let config = dir.path().join("config.toml");
    let default = fingerprint(&config).map_err(|_| "default route")?;
    fs::write(&config, "model='synthetic'\n")?;
    assert_eq!(fingerprint(&config).map_err(|_| "fingerprint")?, default);
    fs::write(&config, "profile='missing'\n")?;
    assert!(fingerprint(&config).is_err());
    Ok(())
}

#[test]
fn returning_to_loaded_route_cancels_an_unsignalled_restart() {
    let mut m = Monitor::default();
    let old = vec![server(10)];
    m.observe([1; 32], old.clone(), false, 0);
    m.observe([2; 32], old.clone(), true, 1);
    m.observe([1; 32], old.clone(), false, 2);
    assert_eq!(m.observe([1; 32], old, false, 10), Action::None);
}

#[test]
fn later_route_changes_do_not_reset_a_still_running_instances_retry_limit() {
    let mut m = Monitor::default();
    let old = vec![server(10)];
    m.observe([1; 32], old.clone(), false, 0);
    m.observe([2; 32], old.clone(), false, 1);
    assert_eq!(
        m.observe([2; 32], old.clone(), false, 5),
        Action::Restart(old.clone())
    );
    assert_eq!(m.observe([3; 32], old.clone(), false, 6), Action::None);
    assert_eq!(
        m.observe([3; 32], old.clone(), false, 10),
        Action::Restart(old.clone())
    );
    assert_eq!(
        m.observe([3; 32], old.clone(), false, 12),
        Action::Restart(old.clone())
    );
    assert_eq!(m.observe([3; 32], old.clone(), false, 14), Action::None);
    assert_eq!(m.observe([3; 32], old.clone(), false, 25), Action::TimedOut);
    assert_eq!(m.observe([3; 32], old, false, 40), Action::None);
}

#[test]
fn missing_replacement_failure_remains_visible_until_a_new_server_appears() {
    let mut m = Monitor::default();
    let old = vec![server(10)];
    m.observe([1; 32], old.clone(), false, 0);
    m.observe([2; 32], old.clone(), false, 1);
    assert_eq!(
        m.observe([2; 32], old.clone(), false, 5),
        Action::Restart(old)
    );
    m.observe([2; 32], vec![], false, 6);
    assert_eq!(m.observe([2; 32], vec![], false, 35), Action::None);
    assert_eq!(m.observe([2; 32], vec![], false, 36), Action::TimedOut);
    assert_eq!(m.snapshot(), ReloadState::Failed);
    m.observe([2; 32], vec![], false, 40);
    assert_eq!(m.snapshot(), ReloadState::Failed);
    m.observe([2; 32], vec![server(11)], false, 41);
    assert_eq!(m.snapshot(), ReloadState::Current);
}

#[test]
fn partial_replacements_receive_a_later_route_with_bounded_retries() {
    let mut m = Monitor::default();
    let old = vec![server(10), server(11)];
    m.observe([1; 32], old.clone(), false, 0);
    m.observe([2; 32], old.clone(), false, 1);
    assert_eq!(
        m.observe([2; 32], old.clone(), false, 5),
        Action::Restart(old)
    );
    let running = vec![server(11), server(12)];
    m.observe([2; 32], running.clone(), false, 6);
    m.observe([3; 32], running.clone(), false, 7);
    assert_eq!(
        m.observe([3; 32], running.clone(), false, 10),
        Action::Restart(vec![server(11), server(12)])
    );
    assert_eq!(
        m.observe([3; 32], running, false, 12),
        Action::Restart(vec![server(12)])
    );
}

#[test]
fn catalog_changes_wait_for_a_manual_restart_and_adopt_its_replacement() {
    let mut m = Monitor::default();
    let old = vec![server(10)];
    m.observe([1; 32], old.clone(), false, 0);
    m.observe_catalog(Some([10; 32]), None);
    assert_eq!(m.snapshot(), ReloadState::Current);
    m.observe_catalog(Some([11; 32]), None);
    assert_eq!(m.snapshot(), ReloadState::StaleCatalog);
    assert_eq!(m.observe([1; 32], old.clone(), false, 10), Action::None);
    assert_eq!(m.observe([1; 32], old.clone(), true, 15), Action::None);
    assert_eq!(m.observe([1; 32], old, false, 16), Action::None);
    assert_eq!(m.snapshot(), ReloadState::StaleCatalog);
    assert_eq!(
        m.observe([1; 32], vec![server(11)], false, 17),
        Action::None
    );
    m.observe_catalog(Some([11; 32]), None);
    assert_eq!(m.snapshot(), ReloadState::Current);
}

#[test]
fn startup_freshness_offers_a_manual_refresh_without_an_automatic_restart() {
    let mut m = Monitor::default();
    let old = vec![server(10)];
    m.observe([1; 32], old.clone(), false, 0);
    m.observe_catalog(Some([10; 32]), Some(13_000_000));
    assert_eq!(m.snapshot(), ReloadState::StaleCatalog);
    assert_eq!(m.observe([1; 32], old, false, 10), Action::None);
    m.observe([1; 32], vec![server(20)], false, 11);
    m.observe_catalog(Some([10; 32]), Some(13_000_000));
    assert_eq!(m.snapshot(), ReloadState::Current);
}

#[test]
fn invalid_catalog_samples_do_not_forget_known_staleness() {
    let mut m = Monitor::default();
    m.observe([1; 32], vec![server(10)], false, 0);
    m.observe_catalog(Some([10; 32]), None);
    m.observe_catalog(Some([11; 32]), None);
    m.observe_catalog(None, None);
    assert_eq!(m.snapshot(), ReloadState::StaleCatalog);
}

#[test]
fn abandoned_rollouts_expire_only_after_their_last_file_activity(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    fs::create_dir_all(dir.path().join("sessions"))?;
    let rollout = dir.path().join("sessions/synthetic.jsonl");
    let now = std::time::SystemTime::now();
    let started = chrono::Utc::now() - chrono::Duration::minutes(45);
    let since = (started - chrono::Duration::minutes(15)).timestamp_micros() as u64;
    fs::write(
        &rollout,
        format!(
            "{}\n",
            json!({"timestamp":started.to_rfc3339(), "type":"event_msg", "payload":{"type":"task_started"}})
        ),
    )?;
    assert!(activity::busy(dir.path(), since).map_err(|_| "activity")?);
    // Windows timestamp updates require a writable file handle.
    fs::File::options().write(true).open(&rollout)?.set_times(
        fs::FileTimes::new().set_modified(now - std::time::Duration::from_secs(40 * 60)),
    )?;
    assert!(!activity::busy(dir.path(), since).map_err(|_| "activity")?);
    Ok(())
}

#[test]
fn held_open_session_uses_its_current_write_time() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    let dir = tempfile::tempdir()?;
    fs::create_dir_all(dir.path().join("sessions"))?;
    let rollout = dir.path().join("sessions/held.jsonl");
    let mut file = fs::File::create(&rollout)?;
    writeln!(
        file,
        "{}",
        json!({"type":"event_msg", "payload":{"type":"task_complete"}})
    )?;
    file.set_times(
        fs::FileTimes::new()
            .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(90 * 60)),
    )?;
    let started = chrono::Utc::now();
    writeln!(
        file,
        "{}",
        json!({"timestamp":started.to_rfc3339(), "type":"event_msg", "payload":{"type":"task_started"}})
    )?;
    // Keep the writer open, as Codex does. Windows directory-entry metadata
    // can still describe the old timestamp until another handle closes.
    assert!(activity::busy(dir.path(), started.timestamp_micros() as u64).map_err(|_| "activity")?);
    Ok(())
}

#[test]
fn recent_rollout_events_override_a_stale_file_timestamp() -> Result<(), Box<dyn std::error::Error>>
{
    let dir = tempfile::tempdir()?;
    fs::create_dir_all(dir.path().join("sessions"))?;
    let rollout = dir.path().join("sessions/stale-metadata.jsonl");
    let started = chrono::Utc::now();
    let since = started.timestamp_micros() as u64;
    let stale = std::time::SystemTime::now() - std::time::Duration::from_secs(90 * 60);
    for (kind, expected) in [("task_started", true), ("task_complete", false)] {
        let mut events = format!(
            "{}\n",
            json!({"timestamp":started.to_rfc3339(), "type":"event_msg", "payload":{"type":"task_started"}})
        );
        if kind == "task_complete" {
            events.push_str(&format!(
                "{}\n",
                json!({"timestamp":started.to_rfc3339(), "type":"event_msg", "payload":{"type":kind}})
            ));
        }
        fs::write(&rollout, events)?;
        fs::File::options()
            .write(true)
            .open(&rollout)?
            .set_times(fs::FileTimes::new().set_modified(stale))?;
        assert_eq!(
            activity::busy(dir.path(), since).map_err(|_| "activity")?,
            expected,
        );
    }
    // A partial write after a recent event must still block restart.
    fs::write(
        &rollout,
        format!(
            "{}\n{{",
            json!({"timestamp":started.to_rfc3339(), "type":"event_msg", "payload":{"type":"task_started"}})
        ),
    )?;
    fs::File::options()
        .write(true)
        .open(&rollout)?
        .set_times(fs::FileTimes::new().set_modified(stale))?;
    assert!(activity::busy(dir.path(), since).is_err());
    // Expired malformed archives retain their existing non-blocking behavior.
    fs::write(&rollout, "incomplete archive\n")?;
    fs::File::options()
        .write(true)
        .open(&rollout)?
        .set_times(fs::FileTimes::new().set_modified(stale))?;
    assert!(!activity::busy(dir.path(), since).map_err(|_| "activity")?);
    Ok(())
}

#[test]
fn abandoned_database_turns_expire_by_database_and_wal_activity(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("thread_history_1.sqlite");
    let conn = rusqlite::Connection::open(&db)?;
    conn.execute_batch(
        "PRAGMA journal_mode=WAL; CREATE TABLE thread_turns(status TEXT, started_at INTEGER);",
    )?;
    let now = std::time::SystemTime::now();
    let started = chrono::Utc::now().timestamp() - 45 * 60;
    let since = (started - 15 * 60) as u64 * 1_000_000;
    conn.execute(
        "INSERT INTO thread_turns VALUES('inProgress', ?1)",
        [started],
    )?;
    fs::File::options().write(true).open(&db)?.set_times(
        fs::FileTimes::new().set_modified(now - std::time::Duration::from_secs(40 * 60)),
    )?;
    assert!(activity::busy(dir.path(), since).map_err(|_| "activity")?);
    drop(conn);
    fs::File::options().write(true).open(&db)?.set_times(
        fs::FileTimes::new().set_modified(now - std::time::Duration::from_secs(40 * 60)),
    )?;
    assert!(!activity::busy(dir.path(), since).map_err(|_| "activity")?);
    Ok(())
}

#[test]
fn paginated_in_progress_turns_block_restart_until_completed(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let conn = rusqlite::Connection::open(dir.path().join("thread_history_1.sqlite"))?;
    conn.execute_batch("CREATE TABLE thread_turns(status TEXT, started_at INTEGER); INSERT INTO thread_turns VALUES('inProgress', 20);")?;
    assert!(activity::busy(dir.path(), 10_000_000).map_err(|_| "activity")?);
    conn.execute_batch("UPDATE thread_turns SET status='completed'")?;
    assert!(!activity::busy(dir.path(), 10_000_000).map_err(|_| "activity")?);
    conn.execute_batch("UPDATE thread_turns SET status='inProgress', started_at=1")?;
    assert!(!activity::busy(dir.path(), 10_000_000).map_err(|_| "activity")?);
    Ok(())
}

#[test]
fn catalog_freshness_ignores_order_metadata_and_model_picks_but_tracks_visibility(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let config = dir.path().join("config.toml");
    let catalog = dir.path().join("models.json");
    fs::write(&config, "model_catalog_json='models.json'\nmodel='one'\n")?;
    fs::write(
        &catalog,
        r#"{"models":[{"slug":"one","visibility":"list","priority":1},{"slug":"two"}]}"#,
    )?;
    let original = catalog_fingerprint(&config).map_err(|_| "catalog")?;
    fs::write(
        &catalog,
        r#"{"models":[{"slug":"two","description":"new metadata"},{"slug":"one","visibility":"list","priority":99}]}"#,
    )?;
    fs::write(
        &config,
        "model_catalog_json='models.json'\nmodel='two'\nmodel_reasoning_effort='high'\n",
    )?;
    assert_eq!(
        catalog_fingerprint(&config).map_err(|_| "catalog")?,
        original
    );
    fs::write(
        &catalog,
        r#"{"models":[{"slug":"two"},{"slug":"one","visibility":"hide"}]}"#,
    )?;
    assert_ne!(
        catalog_fingerprint(&config).map_err(|_| "catalog")?,
        original
    );
    Ok(())
}

#[test]
fn unknown_startup_route_offers_manual_refresh_without_ending_any_server() {
    let mut monitor = Monitor::default();
    let old = vec![server(10)];
    monitor.observe([1; 32], old.clone(), false, 0);
    monitor.observe_catalog(Some([2; 32]), Some(13_000_000));
    assert_eq!(monitor.snapshot(), ReloadState::StaleCatalog);
    assert_eq!(monitor.observe([1; 32], old, false, 6), Action::None);
    monitor.observe([1; 32], vec![server(20)], false, 7);
    monitor.observe_catalog(Some([2; 32]), Some(13_000_000));
    assert_eq!(monitor.snapshot(), ReloadState::Current);
}

#[cfg(any(target_os = "macos", windows))]
#[tokio::test]
async fn worker_signals_first_sample_and_stops_without_sampling_subsequent_restore(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let config = dir.path().join("config.toml");
    let catalog = dir.path().join("models.json");
    fs::write(&catalog, r#"{"models":[{"slug":"synthetic-model"}]}"#)?;
    fs::write(
        &config,
        "model='synthetic-model'\nmodel_catalog_json='models.json'\n",
    )?;
    let runtime = std::sync::Arc::new(varyai_backend::proxy::intent::Runtime::default());
    let client = std::sync::Arc::new(
        varyai_backend::services::intent_routing::client::Manager::new(
            config.clone(),
            dir.path().join("receipt.json"),
            runtime.clone(),
        ),
    );
    let connections = std::sync::Arc::new(varyai_backend::services::agent_connections::Manager {
        root: dir.path().join("agent-connections"),
    });
    let locks = varyai_backend::proxy::switch_lock::SwitchLockManager::new();
    let worker = start(
        std::sync::Arc::downgrade(&client),
        locks,
        runtime.codex_activity.clone(),
        connections,
    );
    let mut ready = worker.first_sample_receiver();
    tokio::time::timeout(
        std::time::Duration::from_secs(5),
        ready.wait_for(|done| *done),
    )
    .await??;
    let freshness_path = dir
        .path()
        .join("agent-connections")
        .join("codex-startup-freshness.json");
    let before = freshness::load(&freshness_path)
        .map_err(|_| "load freshness")?
        .ok_or("missing freshness snapshot after first sample")?;

    worker.stop().await;

    fs::write(&config, "model='synthetic-restored'\n")?;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let after = freshness::load(&freshness_path)
        .map_err(|_| "load freshness")?
        .ok_or("missing freshness snapshot after stop")?;
    assert_eq!(after, before);
    Ok(())
}

#[cfg(any(target_os = "macos", windows))]
#[tokio::test]
async fn stop_before_exit_stops_codex_worker() -> Result<(), Box<dyn std::error::Error>> {
    use std::sync::Arc;
    use varyai_backend::{
        database::Database,
        proxy::providers::codex_oauth_auth::CodexOAuthManager,
        services::{codex_app_server::register_worker_starter, proxy::ProxyService},
    };
    register_worker_starter(start_boxed);
    let dir = tempfile::tempdir()?;
    let mut service = ProxyService::new_with_codex_oauth_manager(
        Arc::new(Database::memory()?),
        Arc::new(CodexOAuthManager::new(dir.path().join("oauth"))),
    );
    let config = dir.path().join("config.toml");
    std::fs::write(&config, "model='synthetic'\n")?;
    service.intent_client = Arc::new(
        varyai_backend::services::intent_routing::client::Manager::new(
            config.clone(),
            dir.path().join("receipt.json"),
            service.intent_runtime.clone(),
        ),
    );
    service.start_codex_app_server_worker();
    service
        .wait_codex_app_server_first_sample(std::time::Duration::from_secs(2))
        .await;
    assert!(service.codex_reload_state().is_some());

    let _ = service.stop_before_exit().await;
    assert!(service.codex_reload_state().is_none());
    // Calling again is a safe no-op.
    service.stop_codex_app_server_worker().await;
    Ok(())
}
