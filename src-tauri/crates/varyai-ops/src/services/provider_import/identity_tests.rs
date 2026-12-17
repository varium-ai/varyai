use super::*;

fn picks(db: &Database, paths: &ImportPaths) -> Result<Vec<Pick>, String> {
    Ok(preview(db, paths)?
        .remove(4)
        .items
        .into_iter()
        .map(|item| Pick {
            source: "magpie".into(),
            reference: item.reference,
            fingerprint: item.fingerprint,
            mode: ImportMode::Add,
            name: None,
        })
        .collect())
}
fn relay(id: &str, name: &str, host: &str, key: &str) -> Value {
    json!({"id":id,"name":name,"chat":format!("https://{host}.example.test/v1"),"key":key})
}

#[tokio::test]
async fn production_import_skips_existing_magpie_configuration_and_allows_import_after_delete(
) -> Result<(), Box<dyn std::error::Error>> {
    use varyai_backend::proxy::providers::codex_oauth_auth::CodexOAuthManager;
    use std::sync::Arc;
    let (dir, paths) = fixture()?;
    write(
        &paths.provider_backup,
        json!({"providers":[relay("source-relay","Display name","one","synthetic-one")]}),
    )?;
    let original = std::fs::read(&paths.provider_backup)?;
    let db = Arc::new(Database::memory()?);
    let mut choices = picks(&db, &paths)?;
    choices[0].name = Some("Custom display name".into());
    let manager = Arc::new(CodexOAuthManager::new(dir.path().join("accounts")));
    import_with_accounts(db.clone(), manager.clone(), paths.clone(), choices).await?;
    let saved = db.list_routing_upstreams()?.remove(0);
    assert_eq!(saved.id, "source-relay");
    assert_eq!(saved.name, "Custom display name");
    let shown = preview_with_accounts(db.clone(), manager.clone(), paths.clone()).await?;
    assert_eq!(shown[4].items[0].status, "same");
    let repeated = import_with_accounts(
        db.clone(),
        manager.clone(),
        paths.clone(),
        picks(&db, &paths)?,
    )
    .await?;
    assert_eq!(
        repeated,
        ImportResult {
            added: 0,
            skipped: 1,
            filtered_models: vec![],
        }
    );
    let records = db.list_routing_upstreams()?;
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].id, "source-relay");
    assert_eq!(records[0].name, "Custom display name");
    assert_eq!(records[0].revision, saved.revision);
    db.delete_routing_upstream(&saved.id, saved.revision)?;
    assert_eq!(preview(&db, &paths)?[4].items[0].status, "new");
    let restored =
        import_with_accounts(db.clone(), manager, paths.clone(), picks(&db, &paths)?).await?;
    assert_eq!(restored.added, 1);
    assert_eq!(db.list_routing_upstreams()?.remove(0).id, "source-relay");
    assert_eq!(std::fs::read(&paths.provider_backup)?, original);
    Ok(())
}

#[test]
fn magpie_id_collisions_overwrite_instead_of_generating_suffixes(
) -> Result<(), Box<dyn std::error::Error>> {
    let (_dir, paths) = fixture()?;
    let db = Database::memory()?;
    write(
        &paths.provider_backup,
        json!({"providers":[relay("relay","Existing","existing","synthetic-existing")]}),
    )?;
    import(&db, &paths, picks(&db, &paths)?)?;
    write(
        &paths.provider_backup,
        json!({"providers":[relay("relay","Incoming one","one","synthetic-one"),relay("relay","Incoming two","two","synthetic-two")]}),
    )?;
    import(&db, &paths, picks(&db, &paths)?)?;
    let saved = db.list_routing_upstreams()?;
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].id, "relay");
    assert_eq!(saved[0].name, "Incoming two");
    assert_eq!(saved[0].revision, 3);
    Ok(())
}

#[test]
fn reimport_keeps_an_existing_equivalent_uuid_configuration(
) -> Result<(), Box<dyn std::error::Error>> {
    let (_dir, paths) = fixture()?;
    write(
        &paths.provider_backup,
        json!({"providers":[relay("relay","Relay","one","synthetic-one")]}),
    )?;
    let db = Database::memory()?;
    let mut legacy = readers::provider_backup(&paths.provider_backup)?
        .remove(0)
        .record;
    let old = "11111111-1111-4111-8111-111111111111";
    legacy.id = old.into();
    db.save_routing_upstream(legacy)?;
    assert_eq!(import(&db, &paths, picks(&db, &paths)?)?.skipped, 1);
    let saved = db.list_routing_upstreams()?;
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].id, old);
    let providers = db.routing_providers()?;
    assert_eq!(
        varyai_backend::services::routing_upstreams::execution_identity(&providers[0]),
        old
    );
    Ok(())
}

#[test]
fn invalid_magpie_ids_are_rejected_instead_of_inventing_an_id(
) -> Result<(), Box<dyn std::error::Error>> {
    let (_dir, paths) = fixture()?;
    for id in [String::new(), "bad\nidentity".into(), "x".repeat(129)] {
        let db = Database::memory()?;
        write(
            &paths.provider_backup,
            json!({"providers":[relay(&id,"Team Relay","one","synthetic-one")]}),
        )?;
        assert!(preview(&db, &paths)?[4].items[0].skip.is_some());
        assert!(import(&db, &paths, picks(&db, &paths)?).is_err());
        assert!(db.list_routing_upstreams()?.is_empty());
    }
    Ok(())
}

#[test]
fn magpie_ids_are_kept_verbatim_at_the_utf8_byte_limit() -> Result<(), Box<dyn std::error::Error>> {
    let (_dir, paths) = fixture()?;
    for id in ["x".repeat(128), "供应商".into()] {
        let db = Database::memory()?;
        write(
            &paths.provider_backup,
            json!({"providers":[relay(&id,"Relay","one","synthetic-one")]}),
        )?;
        import(&db, &paths, picks(&db, &paths)?)?;
        assert_eq!(db.list_routing_upstreams()?.remove(0).id, id);
    }
    Ok(())
}

#[tokio::test]
async fn every_source_blocks_duplicate_imports_without_changing_saved_configuration_and_allows_reimport_after_delete(
) -> Result<(), Box<dyn std::error::Error>> {
    use varyai_backend::proxy::providers::codex_oauth_auth::CodexOAuthManager;
    use std::sync::Arc;
    for source in ["magpie", "cc-switch", "claude-code", "codex", "opencode"] {
        let (dir, paths) = fixture()?;
        let config = json!({"env":{"ANTHROPIC_BASE_URL":"https://fixture.invalid/anthropic","ANTHROPIC_AUTH_TOKEN":"synthetic-key","ANTHROPIC_MODEL":"synthetic-model"}});
        let source_path = match source {
            "magpie" => {
                write(
                    &paths.provider_backup,
                    json!({"providers":[relay("relay", "Relay", "fixture", "synthetic-key")]}),
                )?;
                &paths.provider_backup
            }
            "cc-switch" => {
                std::fs::create_dir_all(paths.cc_switch.parent().ok_or("parent")?)?;
                let conn = rusqlite::Connection::open(&paths.cc_switch)?;
                conn.execute_batch(
                    "CREATE TABLE providers(id TEXT,app_type TEXT,name TEXT,settings_config TEXT);",
                )?;
                conn.execute(
                    "INSERT INTO providers VALUES('fixture','claude','Relay',?1)",
                    [config.to_string()],
                )?;
                &paths.cc_switch
            }
            "claude-code" => {
                write(&paths.claude, config)?;
                &paths.claude
            }
            "codex" => {
                std::fs::create_dir_all(paths.codex.parent().ok_or("parent")?)?;
                std::fs::write(&paths.codex, "model_provider='relay'\nmodel='synthetic-model'\n[model_providers.relay]\nbase_url='https://fixture.invalid/v1'\nwire_api='responses'\nexperimental_bearer_token='synthetic-key'\n")?;
                &paths.codex
            }
            _ => {
                write(
                    &paths.opencode,
                    json!({"provider":{"relay":{"npm":"@ai-sdk/openai-compatible","options":{"baseURL":"https://fixture.invalid/v1","apiKey":"synthetic-key"},"models":{"synthetic-model":{}}}}}),
                )?;
                &paths.opencode
            }
        };
        let original = std::fs::read(source_path)?;
        let db = Arc::new(Database::memory()?);
        let manager = Arc::new(CodexOAuthManager::new(dir.path().join("accounts")));
        let select = || -> Result<Vec<Pick>, String> {
            Ok(preview(&db, &paths)?
                .into_iter()
                .find(|s| s.id == source)
                .ok_or("source")?
                .items
                .into_iter()
                .map(|i| Pick {
                    source: source.into(),
                    reference: i.reference,
                    fingerprint: i.fingerprint,
                    mode: ImportMode::Add,
                    name: None,
                })
                .collect())
        };
        assert_eq!(
            import_with_accounts(db.clone(), manager.clone(), paths.clone(), select()?)
                .await?
                .added,
            1,
            "{source}"
        );
        let saved = db.private_routing_upstreams()?;
        let shown = preview_with_accounts(db.clone(), manager.clone(), paths.clone()).await?;
        assert_eq!(
            shown.iter().find(|s| s.id == source).ok_or("source")?.items[0].status,
            "same",
            "{source}"
        );
        let repeated =
            import_with_accounts(db.clone(), manager.clone(), paths.clone(), select()?).await?;
        assert_eq!((repeated.added, repeated.skipped), (0, 1), "{source}");
        assert!(
            serde_json::to_value(&saved)? == serde_json::to_value(db.private_routing_upstreams()?)?,
            "saved configuration changed"
        );
        db.delete_routing_upstream(&saved[0].id, saved[0].revision)?;
        assert_eq!(
            preview(&db, &paths)?
                .into_iter()
                .find(|s| s.id == source)
                .ok_or("source")?
                .items[0]
                .status,
            "new"
        );
        assert_eq!(
            import_with_accounts(db.clone(), manager, paths.clone(), select()?)
                .await?
                .added,
            1
        );
        assert!(std::fs::read(source_path)? == original, "source changed");
    }
    Ok(())
}
