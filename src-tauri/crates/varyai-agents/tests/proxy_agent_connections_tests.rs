#![allow(dead_code, unused_imports)]
use std::env;
use std::sync::Arc;

use serde_json::{json, Value};
use serial_test::serial;
use tempfile::TempDir;
use varyai_backend::database::Database;
use varyai_backend::provider::Provider;
use varyai_backend::services::agent_connections;
use varyai_backend::services::proxy::ProxyService;
use varyai_ops::services::profile_bundle;

struct TempHome {
    #[allow(dead_code)]
    dir: TempDir,
    original_home: Option<String>,
    original_userprofile: Option<String>,
    original_test_home: Option<String>,
}

impl TempHome {
    fn new() -> Self {
        let dir = TempDir::new().expect("failed to create temp home");
        let original_home = env::var("HOME").ok();
        let original_userprofile = env::var("USERPROFILE").ok();
        let original_test_home = env::var("CC_SWITCH_TEST_HOME").ok();

        env::set_var("HOME", dir.path());
        env::set_var("USERPROFILE", dir.path());
        env::set_var("CC_SWITCH_TEST_HOME", dir.path());

        Self {
            dir,
            original_home,
            original_userprofile,
            original_test_home,
        }
    }
}

impl Drop for TempHome {
    fn drop(&mut self) {
        match &self.original_home {
            Some(v) => env::set_var("HOME", v),
            None => env::remove_var("HOME"),
        }
        match &self.original_userprofile {
            Some(v) => env::set_var("USERPROFILE", v),
            None => env::remove_var("USERPROFILE"),
        }
        match &self.original_test_home {
            Some(v) => env::set_var("CC_SWITCH_TEST_HOME", v),
            None => env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }
}

async fn use_ephemeral_proxy_port(db: &Arc<Database>) {
    let mut proxy_config = db.get_proxy_config().await.expect("get test proxy config");
    proxy_config.listen_port = 0;
    db.update_proxy_config(proxy_config)
        .await
        .expect("set test proxy config to an ephemeral port");
}

async fn agent_latency_fixture() -> Result<ProxyService, Box<dyn std::error::Error>> {
    let db = Arc::new(Database::memory()?);
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    let info = service.start().await?;
    let menu = varyai_backend::services::intent_routing::menu::prepare(
        service.codex_oauth_manager.clone(),
        vec![Provider::with_id(
            "synthetic".into(),
            "Synthetic".into(),
            json!({"auth":{"OPENAI_API_KEY":"synthetic-key"},"apiFormat":"openai_responses",
                "config":"model='synthetic-model'\nmodel_provider='synthetic'\n[model_providers.synthetic]\nbase_url='https://synthetic.invalid/v1'\nwire_api='responses'"}),
            None,
        )],
        vec![],
        None,
    )
    .await?;
    let selected = menu
        .models
        .values()
        .next()
        .ok_or("missing model")?
        .alias
        .clone();
    for app in ["claude", "gemini"] {
        let receipt = service.agent_connections.build(
            app,
            &menu,
            &format!("http://127.0.0.1:{}", info.port),
            &selected,
        )?;
        service.agent_connections.install(receipt)?;
    }
    service
        .intent_runtime
        .set_global(menu, db.routing_generation())?;
    Ok(service)
}

#[tokio::test]
#[serial]
async fn resource_edit_does_not_wait_for_busy_client_catalogs(
) -> Result<(), Box<dyn std::error::Error>> {
    varyai_agents::ensure_installed();
    for busy_app in ["global", "codex", "trae", "claude"] {
        let _home = TempHome::new();
        let service = agent_latency_fixture().await?;
        let held = if busy_app == "global" {
            service.global_routing_lock.clone().lock_owned().await
        } else {
            service.lock_switch_for_app(busy_app).await
        };
        let completed = tokio::time::timeout(
            std::time::Duration::from_millis(250),
            varyai_backend::services::intent_routing::menu::refresh_after_change(&service),
        )
        .await;
        drop(held);
        service.drain_catalog_sync().await;
        service.stop().await?;
        assert!(completed.is_ok(), "resource edit waited for {busy_app}");
    }
    Ok(())
}

#[tokio::test]
#[serial]
async fn queued_resource_edits_reach_other_agents_while_codex_is_busy(
) -> Result<(), Box<dyn std::error::Error>> {
    varyai_agents::ensure_installed();
    use varyai_backend::services::intent_routing::menu::refresh_after_change;
    let _home = TempHome::new();
    let service = agent_latency_fixture().await?;
    let provider = Provider::with_id(
        "synthetic".into(),
        "Synthetic".into(),
        json!({"auth":{"OPENAI_API_KEY":"synthetic-key"},"apiFormat":"openai_responses",
            "config":"model='synthetic-model'\nmodel_provider='synthetic'\n[model_providers.synthetic]\nbase_url='https://synthetic.invalid/v1'\nwire_api='responses'"}),
        None,
    );
    service.db.save_provider("codex", &provider)?;
    service.db.set_intent_routing_auto_create(false)?;
    let mut record = service.db.register_routing_fixture("codex", "synthetic")?;
    service.refresh_global_routing().await?;
    service.connect_codex_menu(true, false).await?;
    let token = service
        .intent_runtime
        .menu_snapshot()?
        .ok_or("menu")?
        .token
        .clone();
    let held = service.lock_switch_for_app("codex").await;
    let ready = async {
        for model in ["synthetic-first-edit", "synthetic-newest-edit"] {
            if let varyai_backend::services::routing_upstreams::UpstreamSource::Api {
                models, ..
            } = &mut record.source
            {
                *models = vec![json!({"model":model})];
            }
            record = service.db.save_routing_upstream(record.clone())?;
            refresh_after_change(&service).await;
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                loop {
                    if service
                        .agent_connections
                        .load("gemini")?
                        .is_some_and(|receipt| {
                            service
                                .intent_runtime
                                .global_snapshot()
                                .ok()
                                .flatten()
                                .and_then(|menu| menu.groups.get(&receipt.model).cloned())
                                .is_some_and(|session| {
                                    session.targets.iter().any(|target| target.model == model)
                                })
                        })
                    {
                        return Ok::<_, String>(());
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
            })
            .await??;
        }
        assert!(!service
            .intent_runtime
            .menu_publication()?
            .ok_or("menu")?
            .current(service.db.routing_generation()));
        Ok::<_, Box<dyn std::error::Error>>(())
    }
    .await;
    drop(held);
    tokio::time::timeout(
        std::time::Duration::from_secs(5),
        service.drain_catalog_sync(),
    )
    .await?;
    let current = service.intent_runtime.menu_publication()?.ok_or("menu")?;
    service.stop().await?;
    ready?;
    assert!(current.current(service.db.routing_generation()));
    assert_eq!(current.token, token);
    assert!(current.groups.values().any(|session| session
        .targets
        .iter()
        .any(|target| target.model == "synthetic-newest-edit")));
    Ok(())
}

#[tokio::test]
#[serial]
async fn late_catalog_sync_does_not_resume_a_client_during_shutdown(
) -> Result<(), Box<dyn std::error::Error>> {
    varyai_agents::ensure_installed();
    let _home = TempHome::new();
    let service = agent_latency_fixture().await?;
    let menu = service.intent_runtime.global_snapshot()?.ok_or("menu")?;
    let held = service.lock_switch_for_app("claude").await;
    let stopping = service.clone();
    let stop = tokio::spawn(async move { stopping.stop().await });
    let suspended = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            if service
                .agent_connections
                .load("gemini")?
                .is_some_and(|receipt| receipt.suspended)
            {
                return Ok::<_, String>(());
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await;
    service.sync_shared_agent_catalog("gemini").await;
    let stayed_suspended = service
        .agent_connections
        .load("gemini")?
        .is_some_and(|receipt| receipt.suspended);
    drop(held);
    stop.await??;
    suspended??;
    assert!(
        stayed_suspended,
        "late publication must not undo shutdown restoration"
    );
    service.start().await?;
    service
        .intent_runtime
        .set_global((*menu).clone(), service.db.routing_generation())?;
    service.sync_shared_agent_catalog("gemini").await;
    let resumed = service
        .agent_connections
        .load("gemini")?
        .is_some_and(|receipt| !receipt.suspended);
    service.stop().await?;
    assert!(
        resumed,
        "an explicit restart must allow catalog synchronization again"
    );
    Ok(())
}

#[tokio::test]
#[serial]
async fn slow_agent_catalog_does_not_delay_other_agent_catalogs(
) -> Result<(), Box<dyn std::error::Error>> {
    varyai_agents::ensure_installed();
    for busy_app in ["codex", "trae", "trae-intl", "claude"] {
        let _home = TempHome::new();
        let service = agent_latency_fixture().await?;
        let held = service.lock_switch_for_app(busy_app).await;
        let cloned = service.clone();
        let worker = tokio::spawn(async move { cloned.sync_shared_agent_catalogs().await });
        let ready = tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while !service.intent_runtime.connections.active("gemini") {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await;
        let waited_for_busy_agent = !worker.is_finished();
        drop(held);
        worker.await?;
        service.stop().await?;
        assert!(ready.is_ok(), "Gemini catalog waited for {busy_app}");
        assert!(
            waited_for_busy_agent,
            "bulk refresh must still await all agents"
        );
    }
    Ok(())
}

#[tokio::test]
#[serial]
async fn slow_agent_restore_does_not_delay_other_agent_restoration(
) -> Result<(), Box<dyn std::error::Error>> {
    varyai_agents::ensure_installed();
    use varyai_backend::services::trae_bridge::shared::Edition;
    for preserve_intent in [true, false] {
        for busy_app in ["trae", "trae-intl", "claude"] {
            let _home = TempHome::new();
            let service = agent_latency_fixture().await?;
            let receipt = service
                .agent_connections
                .load("gemini")?
                .ok_or("missing receipt")?;
            service.intent_runtime.connections.install(&receipt)?;
            if let Some(edition) = Edition::parse(busy_app) {
                service
                    .agent_connections
                    .bridge_for(edition)
                    .bridge_select(true)?;
            }
            let held = service.lock_switch_for_app(busy_app).await;
            let cloned = service.clone();
            let worker = tokio::spawn(async move {
                cloned
                    .restore_shared_connections(preserve_intent, false)
                    .await
            });
            let ready = tokio::time::timeout(std::time::Duration::from_secs(1), async {
                while service
                    .agent_connections
                    .status("gemini")
                    .map_or(true, |status| status.configured)
                {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                }
            })
            .await;
            let revoked = !service.intent_runtime.connections.active("gemini");
            let waited_for_busy_agent = !worker.is_finished();
            drop(held);
            worker.await??;
            service.stop().await?;
            assert!(ready.is_ok(), "Gemini restoration waited for {busy_app}");
            assert!(revoked);
            assert!(
                waited_for_busy_agent,
                "bulk restoration must still await all agents"
            );
            assert_eq!(
                service.agent_connections.load("gemini")?.is_some(),
                preserve_intent
            );
        }
    }
    Ok(())
}

#[tokio::test]
#[serial]
#[cfg(target_os = "macos")]
async fn desktop_model_visibility_survives_refresh_resume_and_reapply(
) -> Result<(), Box<dyn std::error::Error>> {
    varyai_agents::ensure_installed();
    use varyai_backend::services::{
        agent_connections::{self, ModelVisibility},
        routing_upstreams::{RoutingUpstream, UpstreamSource},
    };
    let _home = TempHome::new();
    varyai_backend::settings::reload_settings()?;
    let db = Arc::new(Database::memory()?);
    use_ephemeral_proxy_port(&db).await;
    let mut upstream = RoutingUpstream {
        notes: None,
        icon: None,
        transport: None,
        schema_version: 1,
        preset_id: None,
        region: None,
        codex_settings: None,
        id: uuid::Uuid::new_v4().to_string(),
        name: "Synthetic provider".into(),
        revision: 0,
        has_api_key: false,
        enabled: true,
        source: UpstreamSource::Api {
            catalog: vec![],
            mode: varyai_backend::services::codex_provider::ModelMode::Picked,
            groups_only: false,
            base_url: "https://synthetic.invalid/v1".into(),
            api_key: Some("synthetic-only".into()),
            api_format: "openai_responses".into(),
            models: vec![json!({"model":"first"}), json!({"model":"second"})],
            auth_type: None,
        },
    };
    upstream = db.save_routing_upstream(upstream)?;
    let service = ProxyService::new(db.clone());
    let info = service.start().await?;
    let menu = service
        .intent_runtime
        .global_snapshot()?
        .ok_or("missing menu")?;
    let catalog = agent_connections::models(&menu);
    assert_eq!(catalog.len(), 2);
    let manager = &service.agent_connections;
    let origin = format!("http://127.0.0.1:{}", info.port);
    let receipt = manager.build("claude-desktop", &menu, &origin, &catalog[0].id)?;
    manager.install(receipt.clone())?;
    service.intent_runtime.connections.install(&receipt)?;
    let policy = ModelVisibility {
        only: true,
        ids: vec![catalog[0].id.clone()],
        order: vec![],
    };
    let receipt = manager
        .set_model_visibility("claude-desktop", &policy, &menu, &origin)?
        .ok_or("missing receipt")?;
    assert_eq!(receipt.model_map.len(), 2);
    assert_eq!(
        receipt
            .model_map
            .get(&varyai_backend::claude_desktop_config::shared_plain_model_name(&catalog[1].id)),
        Some(&catalog[1].id)
    );
    assert_eq!(
        receipt
            .visible_models
            .as_ref()
            .ok_or("missing visibility")?
            .iter()
            .collect::<Vec<_>>(),
        vec![&catalog[0].id]
    );
    service.intent_runtime.connections.install(&receipt)?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    let response: Value = client
        .get(format!("{origin}/connections/claude-desktop/v1/models"))
        .bearer_auth(&receipt.token)
        .send()
        .await?
        .json()
        .await?;
    assert_eq!(
        response["data"].as_array().ok_or("missing models")?.len(),
        1
    );
    assert!(receipt
        .model_map
        .contains_key(response["data"][0]["id"].as_str().ok_or("missing wire")?));
    // Locate the profile from the owned receipt instead of relying on a product-specific ID.
    let files = serde_json::to_value(&receipt)?;
    let path = files["files"]
        .as_array()
        .ok_or("missing files")?
        .iter()
        .find(|file| file["installed"].get("inferenceModels").is_some())
        .and_then(|file| file["path"].as_str())
        .ok_or("missing profile")?;
    let profile = std::path::PathBuf::from(path);
    let read_profile = || -> Result<Value, Box<dyn std::error::Error>> {
        Ok(serde_json::from_slice(&std::fs::read(&profile)?)?)
    };
    assert_eq!(
        read_profile()?["inferenceModels"]
            .as_array()
            .ok_or("missing inference models")?
            .len(),
        1
    );
    assert_eq!(agent_connections::models(&menu).len(), 2);
    if let UpstreamSource::Api { models, .. } = &mut upstream.source {
        models.push(json!({"model":"new-model"}));
    }
    db.save_routing_upstream(upstream)?;
    service.refresh_global_routing().await?;
    service.sync_shared_agent_catalogs().await;
    assert_eq!(
        manager
            .load("claude-desktop")?
            .ok_or("missing receipt")?
            .visible_models
            .as_ref()
            .ok_or("missing visibility")?
            .len(),
        1
    );
    let current = service
        .intent_runtime
        .global_snapshot()?
        .ok_or("missing menu")?;
    assert_eq!(agent_connections::models(&current).len(), 3);
    service.stop().await?;
    assert!(
        manager
            .load("claude-desktop")?
            .ok_or("missing receipt")?
            .suspended
    );
    service.start().await?;
    service.sync_shared_agent_catalogs().await;
    assert_eq!(
        manager
            .load("claude-desktop")?
            .ok_or("missing receipt")?
            .visible_models
            .as_ref()
            .ok_or("missing visibility")?
            .len(),
        1
    );
    service.reapply_agent_connection("claude-desktop").await?;
    let active_port = service.get_status().await?.port;
    let catalog_url =
        format!("http://127.0.0.1:{active_port}/connections/claude-desktop/v1/models");
    assert_eq!(
        client
            .get(&catalog_url)
            .bearer_auth(&receipt.token)
            .send()
            .await?
            .status(),
        reqwest::StatusCode::OK
    );
    assert_eq!(
        manager
            .load("claude-desktop")?
            .ok_or("missing receipt")?
            .visible_models
            .as_ref()
            .ok_or("missing visibility")?
            .len(),
        1
    );
    let menu = service
        .intent_runtime
        .global_snapshot()?
        .ok_or("missing menu")?;
    let hidden = ModelVisibility {
        only: true,
        ids: vec![],
        order: vec![],
    };
    let receipt = manager
        .set_model_visibility("claude-desktop", &hidden, &menu, &origin)?
        .ok_or("missing receipt")?;
    service.intent_runtime.connections.install(&receipt)?;
    assert_eq!(read_profile()?["inferenceModels"], json!([]));
    let port = service.get_status().await?.port;
    let response: Value = client
        .get(format!(
            "http://127.0.0.1:{port}/connections/claude-desktop/v1/models"
        ))
        .bearer_auth(&receipt.token)
        .send()
        .await?
        .json()
        .await?;
    assert_eq!(response["data"], json!([]));
    assert_eq!(receipt.model_map.len(), 3);
    let mut external = read_profile()?;
    external["inferenceProvider"] = json!("external");
    std::fs::write(&profile, serde_json::to_vec(&external)?)?;
    assert!(manager
        .set_model_visibility(
            "claude-desktop",
            &ModelVisibility::default(),
            &menu,
            &origin
        )
        .is_err());
    assert_eq!(manager.model_visibility("claude-desktop")?, hidden);
    assert_eq!(read_profile()?, external);
    external["inferenceProvider"] = json!("gateway");
    std::fs::write(&profile, serde_json::to_vec(&external)?)?;
    service.reapply_agent_connection("claude-desktop").await?;
    manager.disconnect("claude-desktop")?;
    assert_eq!(manager.model_visibility("claude-desktop")?, hidden);
    let retired = receipt.token;
    let receipt = manager.build("claude-desktop", &menu, &origin, &catalog[0].id)?;
    assert!(retired != receipt.token);
    assert_eq!(receipt.visible_models, Some(vec![]));
    manager.install(receipt)?;
    let receipt = manager
        .set_model_visibility(
            "claude-desktop",
            &ModelVisibility::default(),
            &menu,
            &origin,
        )?
        .ok_or("missing receipt")?;
    assert_eq!(receipt.model_map.len(), 3);
    service.stop().await?;
    Ok(())
}

#[tokio::test]
#[serial]
async fn shared_catalog_profiles_capture_apply_and_undo_without_legacy_providers(
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    varyai_agents::ensure_installed();
    tokio::task::spawn_blocking(|| -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        use varyai_backend::services::{
            agent_connections,
            routing_upstreams::{RoutingUpstream, UpstreamSource},
        };
        use varyai_ops::services::profile_bundle;
        let _home = TempHome::new();
        varyai_backend::settings::reload_settings()?;
        let db = Arc::new(Database::memory()?);
        futures::executor::block_on(use_ephemeral_proxy_port(&db));
        db.save_routing_upstream(RoutingUpstream {
            notes: None,
            icon: None,
            transport: None,
            schema_version: 1,
            preset_id: None,
            region: None,
            codex_settings: None,
            id: String::new(),
            name: "Profile fixture".into(),
            revision: 0,
            has_api_key: false,
            enabled: true,
            source: UpstreamSource::Api {
                catalog: vec![],
                mode: varyai_backend::services::codex_provider::ModelMode::Picked,
                groups_only: false,
                base_url: "https://synthetic.invalid/v1".into(),
                api_key: Some("synthetic-profile-secret".into()),
                api_format: "openai_responses".into(),
                models: vec![json!({"model":"fixture-a"}), json!({"model":"fixture-b"})],
                auth_type: None,
            },
        })?;
        let state = varyai_backend::store::AppState::new(db);
        let service = &state.proxy_service;
        let info = futures::executor::block_on(service.start())?;
        let menu = service
            .intent_runtime
            .global_snapshot()?
            .ok_or("missing menu")?;
        let models = agent_connections::models(&menu);
        let model_a = &models[0].id;
        let model_b = &models[1].id;
        let origin = format!("http://127.0.0.1:{}", info.port);
        let mut apps = vec![
            "deepseek-harness",
            "gemini",
            "qoder",
            "opencode",
            "openclaw",
            "hermes",
            "pi",
            "workbuddy",
            "workbuddy-ai",
        ];
        if !cfg!(target_os = "linux") {
            apps.push("claude-desktop");
        }
        for app in &apps {
            assert!(state.db.get_all_providers(app)?.is_empty());
            let receipt = service
                .agent_connections
                .build(app, &menu, &origin, model_a)?;
            service.agent_connections.install(receipt.clone())?;
            service.intent_runtime.connections.install(&receipt)?;
            assert!(
                profile_bundle::agents(&state)?
                    .iter()
                    .any(|agent| agent.app.as_str() == *app && agent.available),
                "shared connection must be selectable: {app}"
            );
        }
        let visibility = |id: &str| agent_connections::ModelVisibility {
            only: true,
            ids: vec![id.into()],
            order: vec![],
        };
        if apps.contains(&"claude-desktop") {
            service.agent_connections.set_model_visibility(
                "claude-desktop",
                &visibility(model_a),
                &menu,
                &origin,
            )?;
        }
        let saved = profile_bundle::ProfileBundleService::capture(
            &state,
            "Shared fixture",
            &apps.iter().map(|app| (*app).into()).collect::<Vec<_>>(),
            None,
        )?;
        assert!(!saved.payload.contains("synthetic-profile-secret"));
        assert!(!saved.payload.contains("127.0.0.1"));
        for app in &apps {
            let receipt = service
                .agent_connections
                .update(app, &menu, &origin, Some(model_b))?
                .ok_or("missing receipt")?;
            assert!(!saved.payload.contains(&receipt.token));
            service.intent_runtime.connections.install(&receipt)?;
        }
        if apps.contains(&"claude-desktop") {
            service.agent_connections.set_model_visibility(
                "claude-desktop",
                &visibility(model_b),
                &menu,
                &origin,
            )?;
        }
        let preview = profile_bundle::ProfileBundleService::preview(&state, &saved.id)?;
        assert_eq!(preview.changes.len(), apps.len());
        let harness_path =
            varyai_backend::services::agent_clients::config_path("deepseek-harness")?;
        let live = std::fs::read_to_string(&harness_path)?;
        std::fs::write(&harness_path, format!("# Synthetic external edit\n{live}"))?;
        assert!(
            profile_bundle::ProfileBundleService::apply(&state, &saved.id, &preview.revision)
                .is_err()
        );
        let preview = profile_bundle::ProfileBundleService::preview(&state, &saved.id)?;
        let result =
            profile_bundle::ProfileBundleService::apply(&state, &saved.id, &preview.revision)?;
        assert!(result.success);
        for app in &apps {
            assert_eq!(
                service
                    .agent_connections
                    .load(app)?
                    .ok_or("missing receipt")?
                    .model,
                *model_a
            );
            assert!(service.intent_runtime.connections.active(app));
            assert!(state.db.get_all_providers(app)?.is_empty());
        }
        if apps.contains(&"claude-desktop") {
            assert_eq!(
                service
                    .agent_connections
                    .model_visibility("claude-desktop")?,
                visibility(model_a)
            );
        }
        profile_bundle::ProfileBundleService::undo(
            &state,
            result.undo_id.as_deref().ok_or("missing undo")?,
        )?;
        for app in &apps {
            if *app != "claude-desktop" {
                assert_eq!(
                    service
                        .agent_connections
                        .load(app)?
                        .ok_or("missing receipt")?
                        .model,
                    *model_b,
                    "restored starting model for {app}"
                );
            }
            assert!(service.agent_connections.status(app)?.configured);
        }
        if apps.contains(&"claude-desktop") {
            assert_eq!(
                service
                    .agent_connections
                    .model_visibility("claude-desktop")?,
                visibility(model_b)
            );
        }
        service.agent_connections.disconnect("deepseek-harness")?;
        service
            .intent_runtime
            .connections
            .revoke("deepseek-harness", "test");
        let preview = profile_bundle::ProfileBundleService::preview(&state, &saved.id)?;
        let restored =
            profile_bundle::ProfileBundleService::apply(&state, &saved.id, &preview.revision)?;
        assert!(restored.success);
        assert!(state.db.get_all_providers("deepseek-harness")?.is_empty());
        assert!(service
            .intent_runtime
            .connections
            .active("deepseek-harness"));
        profile_bundle::ProfileBundleService::undo(
            &state,
            restored.undo_id.as_deref().ok_or("missing undo")?,
        )?;
        assert!(service
            .agent_connections
            .load("deepseek-harness")?
            .is_none());
        assert!(!service
            .intent_runtime
            .connections
            .active("deepseek-harness"));
        let mut upstream = state.db.list_routing_upstreams()?.remove(0);
        upstream.enabled = false;
        state.db.save_routing_upstream(upstream)?;
        futures::executor::block_on(service.refresh_global_routing())?;
        let missing = profile_bundle::ProfileBundleService::preview(&state, &saved.id)?;
        assert!(missing.changes.is_empty());
        assert_eq!(missing.skipped.len(), apps.len());
        futures::executor::block_on(service.stop())?;
        Ok(())
    })
    .await?
}

#[tokio::test]
#[serial]
async fn shared_agents_suspend_resume_and_restore_without_legacy_provider_projection() {
    varyai_agents::ensure_installed();
    use varyai_backend::services::{
        agent_connections,
        routing_upstreams::{RoutingUpstream, UpstreamSource},
    };
    let _home = TempHome::new();
    varyai_backend::settings::reload_settings().expect("isolated settings");
    let db = Arc::new(Database::memory().expect("database"));
    use_ephemeral_proxy_port(&db).await;
    db.save_routing_upstream(RoutingUpstream {
        notes: None,
        icon: None,
        transport: None,
        schema_version: 1,
        preset_id: None,
        region: None,
        codex_settings: None,
        id: uuid::Uuid::new_v4().to_string(),
        name: "Synthetic shared".into(),
        revision: 0,
        has_api_key: false,
        enabled: true,
        source: UpstreamSource::Api {
            catalog: vec![],
            mode: varyai_backend::services::codex_provider::ModelMode::Picked,
            groups_only: false,
            base_url: "https://synthetic.invalid/v1".into(),
            api_key: Some("synthetic-only".into()),
            api_format: "openai_responses".into(),
            models: vec![
                json!({"model":"synthetic","contextWindow":1_000_000}),
                json!({"model":"synthetic-second"}),
            ],
            auth_type: None,
        },
    })
    .expect("global provider");
    let state = varyai_backend::store::AppState::new(db.clone());
    let service = &state.proxy_service;
    let original = r#"{"env":{"USER_SETTING":"keep"},"theme":"light"}"#;
    let path = varyai_backend::config::get_claude_settings_path();
    std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
    std::fs::write(&path, original).expect("original config");
    let info = service.start().await.expect("gateway");
    let menu = service
        .intent_runtime
        .global_snapshot()
        .expect("snapshot")
        .expect("menu");
    let alias = menu.default_model.clone().expect("default");
    let receipt = agent_connections::build(
        "claude",
        &menu,
        &format!("http://127.0.0.1:{}", info.port),
        &alias,
    )
    .expect("projection");
    service
        .agent_connections
        .install(receipt.clone())
        .expect("install");
    service
        .intent_runtime
        .connections
        .install(&receipt)
        .expect("auth");
    for app in ["kimi", "qwen"] {
        let receipt = service
            .agent_connections
            .build(
                app,
                &menu,
                &format!("http://127.0.0.1:{}", info.port),
                &alias,
            )
            .expect("native projection");
        let chosen = receipt
            .model_map
            .iter()
            .find(|(_, id)| **id != alias)
            .map(|(name, _)| name.clone())
            .expect("second model");
        service
            .agent_connections
            .install(receipt.clone())
            .expect("native install");
        service
            .intent_runtime
            .connections
            .install(&receipt)
            .expect("native auth");
        let path = varyai_backend::services::agent_clients::config_path(app).expect("native path");
        let mut doc = varyai_backend::services::agent_clients::Document::read(app, &path)
            .expect("native configuration");
        let selection = if app == "kimi" {
            json!(chosen)
        } else {
            let mut selection = doc.selection(app);
            selection["model"] = json!(chosen);
            selection
        };
        doc.set_selection(app, &selection)
            .expect("native model switch");
        doc.write(&path).expect("persist native choice");
        let mut upstream = db.list_routing_upstreams().expect("upstreams").remove(0);
        if let UpstreamSource::Api { models, .. } = &mut upstream.source {
            models.push(json!({"model":format!("new-{app}")}));
        }
        db.save_routing_upstream(upstream).expect("catalog update");
        service
            .refresh_global_routing()
            .await
            .expect("refresh menu");
        service.sync_shared_agent_catalogs().await;
        assert!(
            service
                .agent_connections
                .status(app)
                .expect("status")
                .configured
        );
        assert!(service.intent_runtime.connections.active(app));
        assert_eq!(
            varyai_backend::services::agent_clients::Document::read(app, &path)
                .expect("updated configuration")
                .selection(app),
            selection
        );
        assert!(std::fs::read_to_string(&path)
            .expect("updated catalog")
            .contains(&format!("new-{app}")));
    }
    assert!(service.set_takeover_for_app("claude", true).await.is_err());
    service.stop().await.expect("suspend without deadlock");
    assert_eq!(std::fs::read_to_string(&path).expect("restored"), original);
    assert!(
        service
            .agent_connections
            .load("claude")
            .expect("receipt")
            .expect("desired")
            .suspended
    );
    let changed = r#"{"env":{"USER_SETTING":"new"},"theme":"dark"}"#;
    std::fs::write(&path, changed).expect("edit while suspended");
    varyai_backend::restore_proxy_state_on_startup(&state).await;
    assert!(
        service
            .agent_connections
            .status("claude")
            .expect("status")
            .configured
    );
    assert!(service.intent_runtime.connections.active("claude"));
    service.stop_with_restore().await.expect("explicit restore");
    assert_eq!(std::fs::read_to_string(&path).expect("restored"), changed);
    assert!(!service.agent_connections.owns("claude"));
    assert!(db
        .get_all_providers("claude")
        .expect("providers")
        .is_empty());
}

#[tokio::test]
#[serial]
async fn explicit_agent_reapply_preserves_external_settings_and_does_not_require_a_live_runtime(
) -> Result<(), Box<dyn std::error::Error>> {
    varyai_agents::ensure_installed();
    use varyai_backend::services::{
        agent_connections,
        routing_upstreams::{RoutingUpstream, UpstreamSource},
    };
    let _home = TempHome::new();
    varyai_backend::settings::reload_settings()?;
    let db = Arc::new(Database::memory()?);
    use_ephemeral_proxy_port(&db).await;
    let upstream = db.save_routing_upstream(RoutingUpstream {
        notes: None,
        icon: None,
        transport: None,
        schema_version: 1,
        preset_id: None,
        region: None,
        codex_settings: None,
        id: String::new(),
        name: "Synthetic".into(),
        revision: 0,
        has_api_key: false,
        enabled: true,
        source: UpstreamSource::Api {
            catalog: vec![],
            mode: varyai_backend::services::codex_provider::ModelMode::Picked,
            groups_only: false,
            base_url: "https://synthetic.example/v1".into(),
            api_key: Some("synthetic-reapply-fixture".into()),
            api_format: "openai_responses".into(),
            models: vec![json!({"model":"synthetic-model"})],
            auth_type: None,
        },
    })?;
    let service = ProxyService::new(db.clone());
    let info = service.start().await?;
    service.refresh_global_routing().await?;
    let menu = service.intent_runtime.global_snapshot()?.ok_or("menu")?;
    let model = menu.default_model.clone().ok_or("default model")?;
    let path = varyai_backend::config::get_claude_settings_path();
    std::fs::create_dir_all(path.parent().ok_or("parent")?)?;
    std::fs::write(&path, r#"{"env":{"USER_SETTING":"original"}}"#)?;
    let receipt = agent_connections::build(
        "claude",
        &menu,
        &format!("http://127.0.0.1:{}", info.port),
        &model,
    )?;
    service.agent_connections.install(receipt)?;
    let mut edited: Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
    edited["env"]["ANTHROPIC_MODEL"] = json!("external-choice");
    edited["env"]["ANTHROPIC_BASE_URL"] = json!("https://synthetic-external.invalid");
    edited["env"]["USER_SETTING"] = json!("keep-external");
    std::fs::write(&path, edited.to_string())?;
    // Passive refresh silently merges external changes back instead of
    // surfacing a conflict.
    service
        .agent_connections
        .refresh("claude", &menu, "http://127.0.0.1:1234")
        .map_err(|error| format!("synthetic Claude passive refresh: {error}"))?;
    assert!(service.agent_connections.status("claude")?.configured);
    service
        .reapply_agent_connection("claude")
        .await
        .map_err(|error| format!("synthetic Claude reapply: {error}"))?;
    assert!(service.agent_connections.status("claude")?.configured);
    assert!(service.intent_runtime.connections.active("claude"));
    service
        .agent_connections
        .disconnect("claude")
        .map_err(|error| format!("synthetic Claude disconnect: {error}"))?;
    let restored: Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
    assert_eq!(restored["env"]["ANTHROPIC_MODEL"], "external-choice");
    assert_eq!(restored["env"]["USER_SETTING"], "keep-external");

    let codex = service.intent_client.config_path().to_owned();
    std::fs::create_dir_all(codex.parent().ok_or("parent")?)?;
    std::fs::write(&codex, "model='original'\nmodel_provider='external'\n")?;
    let auth = codex.parent().ok_or("parent")?.join("auth.json");
    std::fs::write(&auth, r#"{"auth_mode":"headers","fixture":"unchanged"}"#)?;
    let auth_before = std::fs::read(&auth)?;
    service
        .connect_codex_agent(true, false, Some(model.clone()))
        .await?;
    service
        .agent_connections
        .set_codex_intent(Some(&model), true)?;
    let codex_home = codex.parent().ok_or("fixture home")?;
    let sessions = codex_home.join("sessions");
    std::fs::create_dir_all(&sessions)?;
    let rollout = sessions.join("rollout-synthetic-reapply-chat.jsonl");
    let history = json!({"type":"session_meta","payload":{"id":"synthetic-reapply-chat","model_provider":"varyai"}}).to_string();
    std::fs::write(&rollout, &history)?;
    let thread_db = rusqlite::Connection::open(codex_home.join("state_5.sqlite"))?;
    thread_db.execute("CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT NOT NULL, model_provider TEXT NOT NULL)", [])?;
    thread_db.execute(
        "INSERT INTO threads VALUES (?1, ?2, ?3)",
        rusqlite::params![
            "synthetic-reapply-chat",
            rollout.to_string_lossy(),
            "varyai"
        ],
    )?;
    service.intent_runtime.clear_menu();
    assert!(service.intent_client.status()?.configuration_owned);
    service
        .reapply_agent_connection("codex")
        .await
        .map_err(|error| format!("synthetic Codex reapply: {error}"))?;
    assert!(service.intent_client.status()?.enabled);
    assert_eq!(std::fs::read_to_string(&rollout)?, history);
    let mut edited: toml_edit::DocumentMut = std::fs::read_to_string(&codex)?.parse()?;
    edited["model_provider"] = toml_edit::value("external");
    edited["model"] = toml_edit::value("external-choice");
    edited["theme"] = toml_edit::value("keep-external");
    std::fs::write(&codex, edited.to_string())?;
    assert!(!service.intent_client.status()?.configuration_owned);
    service
        .connect_codex_agent(true, false, Some(model.clone()))
        .await
        .map_err(|error| format!("synthetic Codex explicit reconnect: {error}"))?;
    assert!(service.intent_client.status()?.configuration_owned);
    service
        .reapply_agent_connection("codex")
        .await
        .map_err(|error| format!("synthetic Codex reapply: {error}"))?;
    assert!(service.intent_client.status()?.enabled);
    assert_eq!(std::fs::read(&auth)?, auth_before);
    assert_eq!(std::fs::read_to_string(&rollout)?, history);

    let mut disabled = upstream;
    disabled.enabled = false;
    db.save_routing_upstream(disabled)?;
    let before = std::fs::read(&codex)?;
    assert_eq!(
        service
            .reapply_agent_connection("codex")
            .await
            .err()
            .as_deref(),
        Some(agent_connections::EMPTY)
    );
    assert_eq!(std::fs::read(&codex)?, before);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&rollout)?
        .set_times(
            std::fs::FileTimes::new()
                .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(120)),
        )?;
    service.stop_with_restore().await?;
    let restored: toml::Value = std::fs::read_to_string(&codex)?.parse()?;
    assert_eq!(restored["model"].as_str(), Some("external-choice"));
    assert_eq!(restored["model_provider"].as_str(), Some("external"));
    assert_eq!(restored["theme"].as_str(), Some("keep-external"));
    assert_eq!(std::fs::read(&auth)?, auth_before);
    let restored_provider: String = thread_db.query_row(
        "SELECT model_provider FROM threads WHERE id = ?1",
        ["synthetic-reapply-chat"],
        |row| row.get(0),
    )?;
    assert_eq!(restored_provider, "external");
    Ok(())
}

#[tokio::test]
#[serial]
async fn automatic_groups_reach_global_execution_and_reseat_clients_when_discovery_is_off(
) -> Result<(), Box<dyn std::error::Error>> {
    varyai_agents::ensure_installed();
    use varyai_backend::services::routing_upstreams::{RoutingUpstream, UpstreamSource};
    let _home = TempHome::new();
    let db = Arc::new(Database::memory()?);
    db.set_intent_routing_auto_create(true)?;
    let mut upstreams = Vec::new();
    for name in ["First", "Second"] {
        upstreams.push(db.save_routing_upstream(RoutingUpstream {
            notes: None,
            icon: None,
            transport: None,
            schema_version: 1,
            preset_id: None,
            region: None,
            codex_settings: None,
            id: String::new(),
            name: name.into(),
            revision: 0,
            has_api_key: false,
            enabled: true,
            source: UpstreamSource::Api {
                catalog: vec![],
                mode: varyai_backend::services::codex_provider::ModelMode::Picked,
                groups_only: false,
                base_url: "https://synthetic.example/v1".into(),
                api_key: Some("synthetic-fixture-only".into()),
                api_format: "openai_responses".into(),
                models: vec![json!({"model":"shared-model"})],
                auth_type: None,
            },
        })?);
    }
    let group = db
        .intent_routing_catalog_with_providers(None)?
        .groups
        .remove(0);
    let alias = group.alias();
    let first = group.members[0].provider_id.clone();
    assert_eq!(first, upstreams[0].id);
    let service = ProxyService::new(db.clone());
    service.refresh_global_routing().await?;
    let menu = service.intent_runtime.global_snapshot()?.ok_or("menu")?;
    assert_eq!(menu.groups[&alias].targets.len(), 2);
    assert!(menu.listed_aliases().any(|model| model == &alias));
    let origin = "http://127.0.0.1:1234";
    let receipt =
        varyai_backend::services::agent_connections::build("claude", &menu, origin, &alias)?;
    service.agent_connections.install(receipt)?;
    let config = _home.dir.path().join("codex-fixture.toml");
    let codex = varyai_backend::services::intent_routing::client::Manager::new(
        config.clone(),
        _home.dir.path().join("codex-fixture-receipt.json"),
        Arc::default(),
    );
    codex.activate_menu_with_selection(
        varyai_backend::proxy::intent::PublishedMenu {
            menu: menu.clone(),
            generation: None,
        },
        origin,
        None,
        true,
        Some(&alias),
    )?;

    let mut idle = upstreams
        .iter()
        .find(|upstream| upstream.id != first)
        .ok_or("second")?
        .clone();
    idle.enabled = false;
    let idle = db.save_routing_upstream(idle)?;
    service.refresh_global_routing().await?;
    let partial = service
        .intent_runtime
        .global_snapshot()?
        .ok_or("partial menu")?;
    assert_eq!(partial.groups[&alias].group.members.len(), 2);
    assert_eq!(partial.groups[&alias].targets.len(), 1);
    assert_eq!(partial.groups[&alias].targets[0].provider_id, first);
    assert_eq!(partial.groups[&alias].group.off.len(), 1);
    let mut resumed = idle;
    resumed.enabled = true;
    db.save_routing_upstream(resumed)?;
    db.set_intent_routing_auto_create(false)?;
    service.refresh_global_routing().await?;
    let off = service
        .intent_runtime
        .global_snapshot()?
        .ok_or("off menu")?;
    assert!(!off.listed_aliases().any(|model| model == &alias));
    assert_eq!(off.groups[&alias].targets.len(), 1);
    let direct = off.stand_in_direct(&alias).ok_or("stand-in")?;
    assert_eq!(off.groups[direct].targets[0].provider_id, first);
    let refreshed = service
        .agent_connections
        .refresh("claude", &off, origin)?
        .ok_or("receipt")?;
    assert_eq!(refreshed.model, direct);
    codex.activate_menu_with_selection(
        varyai_backend::proxy::intent::PublishedMenu {
            menu: off.clone(),
            generation: None,
        },
        origin,
        None,
        false,
        None,
    )?;
    let projection = std::fs::read_to_string(&config)?.parse::<toml::Value>()?;
    assert_eq!(projection["model"].as_str(), Some("first/shared-model"));
    assert_eq!(codex.selected_model()?.as_deref(), Some(direct));
    service.agent_connections.disconnect("claude")?;
    codex.restore()?;
    assert!(!service.is_running().await);
    Ok(())
}
