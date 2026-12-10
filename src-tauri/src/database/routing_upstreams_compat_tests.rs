//! Breaking provider-contract reset and native storage invariants.
use super::{Database, EXTENSION_SCHEMA_VERSION, SHARED_SCHEMA_VERSION};
use crate::provider::Provider;
use crate::services::routing_upstreams::{RoutingUpstream, UpstreamSource};
use serde_json::json;

fn custom() -> RoutingUpstream {
    RoutingUpstream {
        notes: None,
        icon: None,
        transport: None,
        schema_version: 1,
        preset_id: None,
        region: None,
        codex_settings: None,
        id: String::new(),
        name: "Portable fixture".into(),
        revision: 0,
        has_api_key: false,
        enabled: true,
        source: UpstreamSource::Api {
            catalog: vec![],
            mode: crate::services::codex_provider::ModelMode::Picked,
            groups_only: false,
            base_url: "https://synthetic.example/v1".into(),
            api_key: Some("synthetic-portable-key".into()),
            api_format: "openai_chat".into(),
            models: vec![json!({"model":"exact-model", "custom":{"keep":true}})],
            auth_type: None,
        },
    }
}

#[test]
fn provider_names_are_unique_for_create_copy_and_rename() -> Result<(), Box<dyn std::error::Error>>
{
    let db = Database::memory()?;
    let first = db.save_routing_upstream(custom())?;
    for id in ["", "explicit-duplicate"] {
        let mut duplicate = custom();
        duplicate.id = id.into();
        duplicate.name = "  PORTABLE FIXTURE  ".into();
        assert_eq!(
            db.save_routing_upstream(duplicate).err().as_deref(),
            Some("routingUpstreams.nameExists")
        );
    }
    let mut duplicate = first.clone();
    duplicate.id.clear();
    duplicate.revision = 0;
    assert_eq!(
        db.save_routing_upstream_copy(duplicate, &first.id, first.revision)
            .err()
            .as_deref(),
        Some("routingUpstreams.nameExists")
    );
    let mut other = custom();
    other.name = "Second relay".into();
    let other = db.save_routing_upstream(other)?;
    let mut rename = other.clone();
    rename.name = " portable fixture ".into();
    assert_eq!(
        db.save_routing_upstream(rename).err().as_deref(),
        Some("routingUpstreams.nameExists")
    );
    assert_eq!(
        db.routing_upstream_editor(&other.id, other.revision)?.name,
        "Second relay"
    );
    let mut own = first.clone();
    own.name = " PORTABLE FIXTURE ".into();
    let saved = db.save_routing_upstream(own)?;
    assert_eq!(saved.id, first.id);
    assert_eq!(saved.name, "PORTABLE FIXTURE");
    assert_eq!(db.list_routing_upstreams()?.len(), 2);
    Ok(())
}

#[test]
fn provider_names_allow_legacy_refreshes_and_require_distinct_renames(
) -> Result<(), Box<dyn std::error::Error>> {
    let db = Database::memory()?;
    let first = db.save_routing_upstream(custom())?;
    let mut other = custom();
    other.name = "Other fixture".into();
    let saved = db.save_routing_upstream(other)?;
    let mut other = db
        .private_routing_upstreams()?
        .into_iter()
        .find(|record| record.id == saved.id)
        .ok_or("fixture missing")?;
    other.name = first.name.clone();
    db.extension_connection()
        .lock()
        .map_err(|_| "fixture")?
        .execute(
            "UPDATE routing_upstreams SET config=?1 WHERE id=?2",
            rusqlite::params![serde_json::to_string(&other)?, other.id],
        )?;
    let mut other = db.routing_upstream_editor(&other.id, other.revision)?;
    other.enabled = false;
    let mut refreshed = db.save_routing_upstream(other)?;
    assert!(!refreshed.enabled);
    refreshed.name = "Distinct relay".into();
    assert_eq!(db.save_routing_upstream(refreshed)?.name, "Distinct relay");
    Ok(())
}

#[tokio::test]
async fn provider_names_qualify_agent_models_and_rename_without_changing_aliases(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::services::intent_routing::{catalog, menu};
    let db = std::sync::Arc::new(Database::memory()?);
    let mut first = custom();
    first.id = "opaque-source-a".into();
    first.name = "Relay Alpha".into();
    let first = db.save_routing_upstream(first)?;
    let mut second = custom();
    second.id = "opaque-source-b".into();
    second.name = "Relay Beta".into();
    db.save_routing_upstream(second)?;
    let root = tempfile::tempdir()?;
    let manager = std::sync::Arc::new(
        crate::proxy::providers::codex_oauth_auth::CodexOAuthManager::new(root.path().to_owned()),
    );
    let (providers, _) = catalog::prepare_providers(db.clone(), manager.clone(), false).await?;
    let before = menu::prepare(manager.clone(), providers, vec![], None).await?;
    let before_models = crate::services::agent_connections::models(&before);
    assert!(before_models
        .iter()
        .any(|m| m.name == "exact-model · Relay Alpha"));
    assert!(before_models
        .iter()
        .any(|m| m.name == "exact-model · Relay Beta"));
    let mut renamed = first;
    renamed.name = "Relay Gamma".into();
    db.save_routing_upstream(renamed)?;
    let (providers, _) = catalog::prepare_providers(db, manager.clone(), false).await?;
    let after = menu::prepare(manager, providers, vec![], None).await?;
    let after_models = crate::services::agent_connections::models(&after);
    assert_eq!(
        before_models.iter().map(|m| &m.id).collect::<Vec<_>>(),
        after_models.iter().map(|m| &m.id).collect::<Vec<_>>()
    );
    assert!(after_models
        .iter()
        .any(|m| m.name == "exact-model · Relay Gamma"));
    assert!(after_models
        .iter()
        .any(|m| m.name == "exact-model · Relay Beta"));
    let projected = crate::services::intent_routing::client::menu_catalog(&after, "")?;
    let labels = projected["models"].as_array().ok_or("catalog missing")?;
    assert!(labels
        .iter()
        .any(|m| m["display_name"] == "exact-model · Relay Gamma"));
    assert!(!labels.iter().any(|m| m["display_name"]
        .as_str()
        .is_some_and(|name| name.contains("Relay Alpha"))));
    Ok(())
}

#[test]
fn provider_names_cover_imports_and_roll_back_conflicting_batches(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::services::provider_import::Selected;
    let db = Database::memory()?;
    db.save_routing_upstream(custom())?;
    let mut imported = custom();
    imported.id = "imported-relay".into();
    imported.name = " PORTABLE FIXTURE ".into();
    if let UpstreamSource::Api { base_url, .. } = &mut imported.source {
        *base_url = "https://imported.example/v1".into();
    }
    let mut distinct = custom();
    distinct.id = "distinct-import".into();
    distinct.name = "Distinct import".into();
    let result = db.import_native_providers(vec![
        Selected {
            record: distinct,
            join: false,
            overwrite: true,
            filtered_models: vec![],
        },
        Selected {
            record: imported.clone(),
            join: false,
            overwrite: true,
            filtered_models: vec![],
        },
    ]);
    assert_eq!(result.err().as_deref(), Some("routingUpstreams.nameExists"));
    assert_eq!(db.list_routing_upstreams()?.len(), 1);
    db.import_native_providers(vec![Selected {
        record: imported,
        join: false,
        overwrite: false,
        filtered_models: vec![],
    }])?;
    assert!(db
        .list_routing_upstreams()?
        .iter()
        .any(|record| record.name == "PORTABLE FIXTURE (2)"));
    Ok(())
}

#[test]
fn provider_copy_ids_follow_magpie_name_slug_and_collision_rules(
) -> Result<(), Box<dyn std::error::Error>> {
    let db = Database::memory()?;
    let mut original = custom();
    original.id = "gs".into();
    original.name = "gs".into();
    let original = db.save_routing_upstream(original)?;
    for (name, expected, expected_name) in [
        ("gs 副本", "gs-2", "gs 副本"),
        ("gs 另一副本", "gs-3", "gs 另一副本"),
        ("GS 第三副本", "gs-4", "GS 第三副本"),
        ("gs 複本", "gs-5", "gs 複本"),
        ("gs コピー", "gs-6", "gs コピー"),
        ("gs copy", "gs-copy", "gs copy"),
        ("GS  -- copy", "gs-copy-2", "GS  -- copy"),
        ("Renamed relay", "renamed-relay", "Renamed relay"),
        ("gs 新副本", "gs-7", "gs 新副本"),
    ] {
        let mut draft = original.clone();
        draft.id.clear();
        draft.revision = 0;
        draft.name = name.into();
        let saved = db.save_routing_upstream_copy(draft, &original.id, original.revision)?;
        assert_eq!(saved.id, expected);
        assert_eq!(saved.name, expected_name);
        assert!(saved.has_api_key);
        let provider = db
            .private_routing_upstreams()?
            .into_iter()
            .find(|provider| provider.id == saved.id)
            .ok_or("copy missing")?;
        assert!(serde_json::to_value(provider.source)? == serde_json::to_value(custom().source)?);
    }
    assert_eq!(
        db.routing_upstream_editor("gs", original.revision)?.name,
        "gs"
    );
    Ok(())
}

#[test]
fn immediate_provider_copy_preserves_configuration_and_private_credentials(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::services::routing_upstreams::{ImportedKey, ImportedTransport};
    for format in [
        "anthropic",
        "openai_chat",
        "openai_responses",
        "gemini_native",
    ] {
        for enabled in [true, false] {
            let db = Database::memory()?;
            let mut original = custom();
            original.enabled = enabled;
            original.notes = Some("Synthetic provider notes".into());
            original.icon = Some("openai".into());
            if let UpstreamSource::Api {
                api_format,
                auth_type,
                catalog,
                ..
            } = &mut original.source
            {
                *api_format = format.into();
                *auth_type = Some("bearer".into());
                *catalog = vec![json!({"model": "catalog-model", "contextWindow": 128000})];
            }
            original.transport = Some(ImportedTransport {
                primary_name: Some("Primary fixture".into()),
                preferred_key: Some("backup".into()),
                full_url: true,
                endpoints: [(format.into(), "https://synthetic.example/v1".into())].into(),
                headers: Some(
                    [(
                        "X-Synthetic-Header".into(),
                        "synthetic-private-header".into(),
                    )]
                    .into(),
                ),
                keys: vec![ImportedKey {
                    id: "backup".into(),
                    name: "Backup fixture".into(),
                    key: Some("synthetic-backup-key".into()),
                    enabled: false,
                    api_format: Some(format.into()),
                    models: Some(vec!["exact-model".into()]),
                }],
                ..Default::default()
            });
            let saved = db.save_routing_upstream(original)?;
            let before = db.private_routing_upstreams()?.remove(0);
            let mut draft = saved.clone();
            draft.id.clear();
            draft.revision = 0;
            draft.name = "Immediate copy".into();
            let copy = db.save_routing_upstream_copy(draft, &saved.id, saved.revision)?;
            assert_ne!(copy.id, saved.id);
            assert!(copy.has_api_key);
            assert_eq!(copy.revision, 1);
            let private_rows = db.private_routing_upstreams()?;
            let source = private_rows
                .iter()
                .find(|row| row.id == saved.id)
                .ok_or("source missing")?;
            let private_copy = private_rows
                .iter()
                .find(|row| row.id == copy.id)
                .ok_or("copy missing")?;
            assert!(serde_json::to_value(source)? == serde_json::to_value(&before)?);
            let mut expected = serde_json::to_value(&before)?;
            expected["id"] = json!(copy.id);
            expected["name"] = json!(copy.name);
            assert!(serde_json::to_value(private_copy)? == expected);
            let summaries = db.routing_upstream_keys(&copy.id, copy.revision)?;
            assert_eq!(summaries.len(), 2);
            assert!(summaries.iter().all(|key| key.label.contains('…')));
            assert!(
                db.reveal_routing_upstream_key(&copy.id, copy.revision, "")?
                    == "synthetic-portable-key"
            );
            assert!(
                db.reveal_routing_upstream_key(&copy.id, copy.revision, "backup")?
                    == "synthetic-backup-key"
            );
            let editor = db.routing_upstream_editor(&copy.id, copy.revision)?;
            assert!(editor.has_api_key);
            let serialized = serde_json::to_string(&editor)?;
            for secret in [
                "synthetic-portable-key",
                "synthetic-backup-key",
                "synthetic-private-header",
            ] {
                assert!(!serialized.contains(secret));
            }
            db.save_routing_upstream(editor)?;
            let unchanged = db
                .private_routing_upstreams()?
                .into_iter()
                .find(|row| row.id == copy.id)
                .ok_or("copy missing after edit")?;
            expected["revision"] = json!(2);
            assert!(serde_json::to_value(unchanged)? == expected);
        }
    }
    Ok(())
}

#[test]
fn provider_copy_ids_without_ascii_names_follow_magpie_host_fallback(
) -> Result<(), Box<dyn std::error::Error>> {
    for (endpoint, expected) in [
        ("https://api.relay.example/v1", "relay"),
        ("https://www.api.relay.example:8443/v1", "relay"),
        ("https://api.sub.relay.example/v1", "sub-relay"),
        ("https://localhost:8443/v1", "localhost"),
        ("https://127.0.0.1:8443/v1", "custom"),
        ("https://[::1]:8443/v1", "custom"),
    ] {
        let db = Database::memory()?;
        let mut original = custom();
        original.id = "source".into();
        if let UpstreamSource::Api { base_url, .. } = &mut original.source {
            *base_url = endpoint.into();
        }
        let original = db.save_routing_upstream(original)?;
        let mut draft = original.clone();
        draft.id.clear();
        draft.revision = 0;
        draft.name = "中转站 副本".into();
        let saved = db.save_routing_upstream_copy(draft, &original.id, original.revision)?;
        assert_eq!(saved.id, expected);
    }
    Ok(())
}

#[tokio::test]
async fn api_provider_id_rename_moves_references_and_preserves_agent_and_transport_identity(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::services::{
        intent_routing::{catalog, menu},
        routing_upstreams,
    };
    let db = std::sync::Arc::new(Database::memory()?);
    db.set_intent_routing_auto_create(true)?;
    let mut original = custom();
    original.transport = Some(routing_upstreams::ImportedTransport {
        keys: vec![routing_upstreams::ImportedKey {
            id: "backup".into(),
            name: "Backup".into(),
            key: Some("synthetic-backup-key".into()),
            enabled: true,
            api_format: None,
            models: None,
        }],
        ..Default::default()
    });
    let saved = db.save_routing_upstream(original)?;
    let mut other = custom();
    other.id = "portable-fixture-2".into();
    other.name = "Other fixture".into();
    db.save_routing_upstream(other)?;
    let mut group = db.intent_routing_catalog()?.groups.remove(0);
    group.name = "Owned fixture".into();
    group.classifier_target = Some(crate::services::intent_routing::Target {
        provider_id: saved.id.clone(),
        model_id: "exact-model".into(),
    });
    let group = db.save_intent_routing_group(group)?;
    db.set_routing_auto_group_skip(vec![saved.id.clone()])?;
    let dir = tempfile::tempdir()?;
    let manager = std::sync::Arc::new(
        crate::proxy::providers::codex_oauth_auth::CodexOAuthManager::new(dir.path().to_owned()),
    );
    let (providers, _) = catalog::prepare_providers(db.clone(), manager.clone(), false).await?;
    let before = menu::prepare(manager.clone(), providers, vec![group.clone()], None).await?;
    let mut edited = db.routing_upstream_editor(&saved.id, saved.revision)?;
    edited.id = "renamed-fixture".into();
    let renamed = db.save_routing_upstream_as(edited, Some(&saved.id))?;
    assert_eq!(renamed.id, "renamed-fixture");
    assert_eq!(renamed.revision, saved.revision + 1);
    assert!(db
        .routing_upstream_editor(&saved.id, saved.revision)
        .is_err());
    assert!(
        db.reveal_routing_upstream_key(&renamed.id, renamed.revision, "")?
            == "synthetic-portable-key"
    );
    assert_eq!(db.routing_auto_group_skip()?, vec![renamed.id.clone()]);
    let groups = db.list_intent_routing_groups()?;
    let updated = groups
        .iter()
        .find(|g| g.id == group.id)
        .ok_or("group missing")?;
    assert_eq!(updated.revision, group.revision + 1);
    assert!(updated.members.iter().any(|m| m.provider_id == renamed.id));
    assert!(updated.members.iter().all(|m| m.provider_id != saved.id));
    assert_eq!(
        updated
            .classifier_target
            .as_ref()
            .map(|t| t.provider_id.as_str()),
        Some(renamed.id.as_str())
    );
    let (providers, _) = catalog::prepare_providers(db.clone(), manager.clone(), false).await?;
    let after = menu::prepare(manager, providers, groups, None).await?;
    let old = crate::services::agent_connections::models(&before);
    let new = crate::services::agent_connections::models(&after);
    assert_eq!(
        old.iter().map(|m| &m.id).collect::<Vec<_>>(),
        new.iter().map(|m| &m.id).collect::<Vec<_>>()
    );
    for (alias, session) in &before.groups {
        let next = after.groups.get(alias).ok_or("model alias changed")?;
        for old in &session.targets {
            let next = next
                .targets
                .iter()
                .find(|t| {
                    t.provider_id == old.provider_id
                        && t.model == old.model
                        && t.headers == old.headers
                })
                .ok_or("target identity changed")?;
            assert_eq!(old.url, next.url);
            assert_eq!(old.headers, next.headers);
            // Transport identity survives the rename: provider_id, url and
            // headers above are immutable, and the embedded upstream snapshot
            // may only differ in its public supplier id, which now follows
            // the renamed record so traces and the UI show the configured
            // supplier instead of the opaque execution identity.
            let mut old_snapshot = serde_json::to_value(&old.upstream)?;
            let mut next_snapshot = serde_json::to_value(&next.upstream)?;
            for snapshot in [&mut old_snapshot, &mut next_snapshot] {
                if let Some(upstream) = snapshot.as_object_mut() {
                    upstream.remove("id");
                }
            }
            assert_eq!(old_snapshot, next_snapshot);
            // The public supplier id follows the current record: renamed for
            // the migrated identity, itself for every untouched one.
            let expected = if old.provider_id == saved.id {
                renamed.id.as_str()
            } else {
                next.provider_id.as_str()
            };
            assert_eq!(
                next.upstream.as_ref().map(|p| p.id.as_str()),
                Some(expected)
            );
        }
    }
    let mut stale = renamed.clone();
    stale.id = "stale-fixture".into();
    stale.revision -= 1;
    assert!(db
        .save_routing_upstream_as(stale, Some(&renamed.id))
        .is_err());
    let mut collision = renamed.clone();
    collision.id = "portable-fixture-2".into();
    assert!(db
        .save_routing_upstream_as(collision, Some(&renamed.id))
        .is_err());
    assert_eq!(db.routing_auto_group_skip()?, vec![renamed.id.clone()]);
    let record = db.routing_upstream_editor(&renamed.id, renamed.revision)?;
    assert_eq!(record.id, renamed.id);
    let provider = db.routing_discovery_provider(&renamed.id, renamed.revision)?;
    assert_eq!(routing_upstreams::variants(&provider).len(), 2);
    assert!(
        db.reveal_routing_upstream_key(&renamed.id, renamed.revision, "backup")?
            == "synthetic-backup-key"
    );
    let mut reused = custom();
    reused.id = saved.id.clone();
    reused.name = "Reused fixture".into();
    db.save_routing_upstream(reused)?;
    let providers = db.routing_providers()?;
    let current = providers
        .iter()
        .find(|p| p.id == renamed.id)
        .ok_or("renamed missing")?;
    let reused = providers
        .iter()
        .find(|p| p.id == saved.id)
        .ok_or("new owner missing")?;
    let trace_suppliers = db.routing_trace_supplier_ids()?;
    assert_eq!(
        trace_suppliers.get(routing_upstreams::execution_identity(current)),
        Some(&renamed.id)
    );
    assert_eq!(
        trace_suppliers.get(routing_upstreams::execution_identity(reused)),
        Some(&saved.id)
    );
    assert_ne!(
        routing_upstreams::execution_identity(current),
        routing_upstreams::execution_identity(reused)
    );
    Ok(())
}

#[test]
fn provider_id_rename_rolls_back_every_reference_on_storage_failure(
) -> Result<(), Box<dyn std::error::Error>> {
    let db = Database::memory()?;
    db.set_intent_routing_auto_create(true)?;
    let saved = db.save_routing_upstream(custom())?;
    let mut other = custom();
    other.name = "Other fixture".into();
    db.save_routing_upstream(other)?;
    let group = db.save_intent_routing_group(db.intent_routing_catalog()?.groups.remove(0))?;
    db.set_routing_auto_group_skip(vec![saved.id.clone()])?;
    db.extension_connection().lock().map_err(|_| "fixture")?.execute_batch("CREATE TRIGGER rename_failure BEFORE UPDATE ON intent_routing_groups BEGIN SELECT RAISE(ABORT,'synthetic failure'); END;")?;
    let mut next = db.routing_upstream_editor(&saved.id, saved.revision)?;
    next.id = "renamed-fixture".into();
    assert!(db.save_routing_upstream_as(next, Some(&saved.id)).is_err());
    assert_eq!(db.list_intent_routing_groups()?[0], group);
    assert_eq!(db.routing_auto_group_skip()?, vec![saved.id.clone()]);
    assert!(db
        .routing_upstream_editor(&saved.id, saved.revision)
        .is_ok());
    assert!(db
        .routing_upstream_editor("renamed-fixture", saved.revision + 1)
        .is_err());
    Ok(())
}

#[test]
fn provider_notes_survive_save_edit_and_do_not_enter_upstream_configuration(
) -> Result<(), Box<dyn std::error::Error>> {
    let db = Database::memory()?;
    let mut raw = serde_json::to_value(custom())?;
    raw["notes"] = json!("Synthetic original provider note");
    let saved = db.save_routing_upstream(serde_json::from_value(raw)?)?;
    let editor = db.routing_upstream_editor(&saved.id, saved.revision)?;
    let mut updated = serde_json::to_value(&editor)?;
    assert_eq!(updated["notes"], "Synthetic original provider note");
    updated["notes"] = json!("Synthetic revised provider note");
    let saved = db.save_routing_upstream(serde_json::from_value(updated)?)?;
    let reloaded = db.routing_upstream_editor(&saved.id, saved.revision)?;
    assert_eq!(
        serde_json::to_value(&reloaded)?["notes"],
        "Synthetic revised provider note"
    );
    assert!(!format!("{reloaded:?}").contains("provider note"));
    let executable = db.routing_discovery_provider(&reloaded.id, reloaded.revision)?;
    assert!(!executable
        .settings_config
        .to_string()
        .contains("provider note"));
    Ok(())
}

#[test]
fn key_pool_editor_preserves_private_keys_and_applies_enabled_preference_order(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::services::routing_upstreams::{variants, ImportedKey, ImportedTransport};
    let db = Database::memory()?;
    let mut record = custom();
    record.transport = Some(ImportedTransport {
        primary_name: Some("Personal".into()),
        keys: vec![ImportedKey {
            id: "backup".into(),
            name: "Backup".into(),
            key: Some("synthetic-backup-key".into()),
            enabled: true,
            api_format: None,
            models: None,
        }],
        ..Default::default()
    });
    let saved = db.save_routing_upstream(record)?;
    let summaries = db.routing_upstream_keys(&saved.id, saved.revision)?;
    assert_eq!(summaries.len(), 2);
    assert!(summaries.iter().all(|key| !key.label.contains("synthetic")));
    assert!(
        db.reveal_routing_upstream_key(&saved.id, saved.revision, "backup")?
            == "synthetic-backup-key"
    );
    assert!(db
        .reveal_routing_upstream_key(&saved.id, saved.revision + 1, "backup")
        .is_err());
    let mut value = serde_json::to_value(saved)?;
    value["transport"]["preferredKey"] = json!("backup");
    let preferred = db.save_routing_upstream(serde_json::from_value(value)?)?;
    let provider = db.routing_providers()?.remove(0);
    let candidates = variants(&provider);
    assert_eq!(candidates.len(), 2);
    assert_eq!(candidates[0].settings_config["routingKeyLabel"], "Backup");
    assert_eq!(candidates[1].settings_config["routingKeyLabel"], "Personal");
    assert!(candidates
        .iter()
        .all(|provider| provider.settings_config.get("routingKeyId").is_none()));
    let encoded = serde_json::to_string(&summaries)?;
    assert!(!encoded.contains("observation") && !encoded.contains("synthetic"));
    assert!(
        candidates[0]
            .resolve_usage_credentials(&crate::app_config::AppType::Codex)
            .1
            == "synthetic-backup-key"
    );
    let mut value = serde_json::to_value(preferred)?;
    value["transport"]["primaryOff"] = json!(true);
    let disabled = db.save_routing_upstream(serde_json::from_value(value)?)?;
    assert_eq!(variants(&db.routing_providers()?.remove(0)).len(), 1);
    assert!(variants(&db.routing_providers()?.remove(0))[0]
        .settings_config
        .get("routingKeyLabel")
        .is_none());
    let mut value = serde_json::to_value(disabled)?;
    value["transport"]["keys"][0]["enabled"] = json!(false);
    db.save_routing_upstream(serde_json::from_value(value)?)?;
    assert!(db.routing_providers()?.is_empty());
    Ok(())
}

#[test]
fn provider_protocol_changes_keep_saved_keys_only_at_the_same_endpoint(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::services::routing_upstreams::{ImportedKey, ImportedTransport};
    let db = Database::memory()?;
    let mut record = custom();
    record.transport = Some(ImportedTransport {
        keys: vec![ImportedKey {
            id: "backup".into(),
            name: "Backup".into(),
            key: Some("synthetic-backup-key".into()),
            enabled: true,
            api_format: None,
            models: None,
        }],
        ..Default::default()
    });
    let mut saved = db.save_routing_upstream(record)?;
    for format in [
        "openai_responses",
        "anthropic",
        "gemini_native",
        "openai_chat",
    ] {
        let mut value = serde_json::to_value(&saved)?;
        value["source"]["apiFormat"] = json!(format);
        saved = db.save_routing_upstream(serde_json::from_value(value)?)?;
        let private = db.private_routing_upstreams()?.remove(0);
        assert!(
            matches!(&private.source, UpstreamSource::Api { api_format, api_key: Some(key), .. }
            if api_format == format && key == "synthetic-portable-key")
        );
        assert!(private
            .transport
            .as_ref()
            .is_some_and(
                |transport| transport.keys[0].key.as_deref() == Some("synthetic-backup-key")
            ));
    }
    for (field, value) in [
        ("baseUrl", "https://other.example/v1"),
        ("authType", "api-key"),
    ] {
        let mut draft = serde_json::to_value(&saved)?;
        draft["source"][field] = json!(value);
        assert!(db
            .save_routing_upstream(serde_json::from_value(draft)?)
            .is_err());
    }
    Ok(())
}

#[test]
fn key_pool_edits_cannot_move_hidden_credentials_to_another_endpoint(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::services::routing_upstreams::{ImportedKey, ImportedTransport};
    let db = Database::memory()?;
    let mut record = custom();
    record.transport = Some(ImportedTransport {
        keys: vec![ImportedKey {
            id: "backup".into(),
            name: "Backup".into(),
            key: Some("synthetic-backup-key".into()),
            enabled: true,
            api_format: None,
            models: None,
        }],
        ..Default::default()
    });
    let saved = db.save_routing_upstream(record)?;
    let mut value = serde_json::to_value(&saved)?;
    value["source"]["baseUrl"] = json!("https://other.example/v1");
    value["source"]["apiKey"] = json!("synthetic-replacement");
    assert!(db
        .save_routing_upstream(serde_json::from_value(value)?)
        .is_err());
    assert!(db
        .reveal_routing_upstream_key(&saved.id, saved.revision, "unknown")
        .is_err());
    Ok(())
}

#[test]
fn provider_icons_round_trip_and_reach_the_shared_catalog() -> Result<(), Box<dyn std::error::Error>>
{
    let db = Database::memory()?;
    let mut value = serde_json::to_value(custom())?;
    value["icon"] = json!("deepseek");
    let record: RoutingUpstream = serde_json::from_value(value)?;
    let saved = db.save_routing_upstream(record)?;
    assert_eq!(serde_json::to_value(&saved)?["icon"], "deepseek");
    assert_eq!(
        serde_json::to_value(db.list_routing_upstreams()?.remove(0))?["icon"],
        "deepseek"
    );
    let resolved = db.routing_discovery_provider(&saved.id, saved.revision)?;
    assert_eq!(resolved.icon.as_deref(), Some("deepseek"));
    Ok(())
}

#[test]
fn automatic_group_exclusions_preserve_owned_groups_and_unlisted_stand_ins() {
    let db = Database::memory().expect("database");
    db.set_intent_routing_auto_create(true).expect("on");
    let mut saved = Vec::new();
    for index in 0..2 {
        let mut provider = custom();
        provider.name = format!("Fixture {index}");
        saved.push(db.save_routing_upstream(provider).expect("provider"));
    }
    let catalog = db.intent_routing_catalog().expect("discovered");
    assert_eq!(catalog.groups.len(), 1);
    let alias = catalog.groups[0].alias();
    db.set_routing_auto_group_skip(vec![saved[0].id.clone()])
        .expect("exclude");
    let skipped = db.intent_routing_catalog().expect("skipped");
    assert!(skipped.groups.is_empty());
    let stand_in = skipped
        .stand_ins
        .iter()
        .find(|g| g.alias() == alias)
        .expect("stand-in");
    assert_eq!(stand_in.members[0].provider_id, saved[1].id);
    db.set_routing_auto_group_skip(vec![]).expect("restore");
    let mut group = db
        .intent_routing_catalog()
        .expect("restored")
        .groups
        .remove(0);
    group.name = "Owned fixture".into();
    db.save_intent_routing_group(group).expect("take ownership");
    db.set_routing_auto_group_skip(vec![saved[0].id.clone()])
        .expect("exclude again");
    let owned = db.intent_routing_catalog().expect("owned");
    assert_eq!(owned.groups.len(), 1);
    assert_eq!(owned.groups[0].members.len(), 2);
    assert!(!owned.groups[0].auto_generated);
    assert!(db
        .set_routing_auto_group_skip(vec!["bad\nidentity".into()])
        .is_err());
}

#[test]
fn v6_provider_contract_is_discarded_once_without_touching_other_resources(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("cc-switch.db");
    let db = Database::init_at(&path)?;
    db.save_provider(
        "codex",
        &Provider::with_id(
            "native-config".into(),
            "Native fixture".into(),
            json!({"auth":{"untouched":true}}),
            None,
        ),
    )?;
    let ext = db.extension_connection().lock().map_err(|_| "lock")?;
    ext.execute_batch("CREATE TABLE IF NOT EXISTS routing_upstream_origins(app_type TEXT NOT NULL, provider_id TEXT NOT NULL, upstream_id TEXT NOT NULL UNIQUE, deleted INTEGER NOT NULL DEFAULT 0, last_revision INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(app_type,provider_id));
        INSERT INTO routing_upstreams VALUES ('retired',1,'{\"source\":{\"kind\":\"legacy\"}}');
        INSERT INTO intent_routing_groups VALUES ('retired-group',1,'{}');
        INSERT INTO intent_routing_preferences VALUES ('retired-selection','{}');
        INSERT INTO security_settings VALUES ('preserve-fixture','yes');
        PRAGMA user_version=6;")?;
    drop(ext);
    drop(db);
    let db = Database::init_at(&path)?;
    assert!(db.list_routing_upstreams()?.is_empty());
    assert!(db.list_intent_routing_groups()?.is_empty());
    assert!(db.get_provider_by_id("native-config", "codex")?.is_some());
    let ext = db.extension_connection().lock().map_err(|_| "lock")?;
    assert_eq!(
        ext.query_row(
            "SELECT value FROM security_settings WHERE key='preserve-fixture'",
            [],
            |r| r.get::<_, String>(0)
        )?,
        "yes"
    );
    assert_eq!(Database::get_user_version(&ext)?, EXTENSION_SCHEMA_VERSION);
    assert!(!Database::table_exists(&ext, "routing_upstream_origins")?);
    drop(ext);
    let saved = db.save_routing_upstream(custom())?;
    drop(db);
    let db = Database::init_at(&path)?;
    assert_eq!(db.list_routing_upstreams()?[0].id, saved.id);
    let shared = db.conn.lock().map_err(|_| "lock")?;
    assert_eq!(Database::get_user_version(&shared)?, SHARED_SCHEMA_VERSION);
    Ok(())
}

#[test]
fn native_provider_modes_keep_catalog_and_picks_independent(
) -> Result<(), Box<dyn std::error::Error>> {
    let db = Database::memory()?;
    let mut record = custom();
    if let UpstreamSource::Api {
        mode,
        models,
        catalog,
        ..
    } = &mut record.source
    {
        *mode = crate::services::codex_provider::ModelMode::Vendor;
        *catalog = vec![json!({"model":"catalog-a"}), json!({"model":"catalog-b"})];
        *models = vec![json!({"model":"picked-only"})];
    }
    let mut saved = db.save_routing_upstream(record)?;
    let vendor = db.routing_discovery_provider(&saved.id, saved.revision)?;
    assert_eq!(
        vendor.settings_config["modelCatalog"]["models"]
            .as_array()
            .ok_or("models")?
            .len(),
        2
    );
    if let UpstreamSource::Api { mode, .. } = &mut saved.source {
        *mode = crate::services::codex_provider::ModelMode::Picked;
    }
    saved = db.save_routing_upstream(saved)?;
    let picked = db.routing_discovery_provider(&saved.id, saved.revision)?;
    assert_eq!(
        picked.settings_config["modelCatalog"]["models"][0]["model"],
        "picked-only"
    );
    if let UpstreamSource::Api { mode, .. } = &mut saved.source {
        *mode = crate::services::codex_provider::ModelMode::Usage;
    }
    let saved = db.save_routing_upstream(saved)?;
    assert!(db
        .routing_discovery_provider(&saved.id, saved.revision)?
        .settings_config["modelCatalog"]["models"]
        .as_array()
        .ok_or("models")?
        .is_empty());
    Ok(())
}

#[test]
fn sync_subscription_catalog_updates_matching_account_without_bumping_revision(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::services::codex_provider::ModelMode;
    use crate::services::routing_upstreams::SubscriptionProvider;

    let db = Database::memory()?;
    let antigravity: RoutingUpstream = serde_json::from_value(json!({
        "schemaVersion": 1,
        "id": "ag-1",
        "name": "Antigravity",
        "revision": 0,
        "source": {
            "kind": "subscription",
            "provider": "antigravity",
            "accountId": "acct-1",
            "models": [{"model": "pinned-model"}],
            "catalog": [{"model": "old-model"}],
            "mode": "picked"
        }
    }))?;
    let other_account: RoutingUpstream = serde_json::from_value(json!({
        "schemaVersion": 1,
        "id": "ag-2",
        "name": "Antigravity 2",
        "revision": 0,
        "source": {
            "kind": "subscription",
            "provider": "antigravity",
            "accountId": "acct-2",
            "models": [],
            "catalog": [{"model": "other-old"}],
            "mode": "vendor"
        }
    }))?;
    let saved_ag = db.save_routing_upstream(antigravity)?;
    let saved_other = db.save_routing_upstream(other_account)?;

    let next_catalog = vec![
        json!({"model": "gemini-4-argon", "displayName": "Gemini 4 Argon"}),
        json!({"model": "gemini-4-neon", "displayName": "Gemini 4 Neon"}),
    ];
    assert!(db.sync_subscription_catalog(
        SubscriptionProvider::Antigravity,
        "acct-1",
        &next_catalog,
    )?);
    assert!(!db.sync_subscription_catalog(
        SubscriptionProvider::Antigravity,
        "acct-1",
        &next_catalog,
    )?);
    assert!(!db.sync_subscription_catalog(SubscriptionProvider::Antigravity, "acct-1", &[],)?);

    let list = db.list_routing_upstreams()?;
    let updated = list.iter().find(|r| r.id == saved_ag.id).ok_or("ag-1")?;
    assert_eq!(updated.revision, saved_ag.revision);
    match &updated.source {
        UpstreamSource::Subscription {
            models,
            catalog,
            mode,
            ..
        } => {
            assert!(matches!(*mode, ModelMode::Picked));
            assert_eq!(models, &vec![json!({"model": "pinned-model"})]);
            assert_eq!(catalog, &next_catalog);
        }
        _ => panic!("expected subscription source"),
    }

    let untouched = list.iter().find(|r| r.id == saved_other.id).ok_or("ag-2")?;
    match &untouched.source {
        UpstreamSource::Subscription { catalog, .. } => {
            assert_eq!(catalog, &vec![json!({"model": "other-old"})]);
        }
        _ => panic!("expected subscription source"),
    }
    Ok(())
}
