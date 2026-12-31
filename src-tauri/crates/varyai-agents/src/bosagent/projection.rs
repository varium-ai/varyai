//! BosAgent encrypted credential vault and native registry projection.

use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use base64::{engine::general_purpose::STANDARD, Engine};
use ring::{
    aead,
    rand::{SecureRandom, SystemRandom},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use varyai_backend::services::agent_connections::bosagent::{
    desktop_document, desktop_path, has_request_override, merge_native_fields,
};
use varyai_backend::services::agent_connections::document::Format;
use varyai_backend::services::agent_connections::{
    at, io_error, parse, put, read, FileEdit, Model, Receipt, CONFLICT, EMPTY, FAILED,
    INVALID_CONFIG, PERMISSION_DENIED,
};

const PROVIDER: &str = "bosagent-custom-239d6b6f-8855-4c41-ac49-89af51d98683";
const ENVIRONMENT: &str = "BOSAGENT_OMP_CUSTOM_239D6B6F_8855_4C41_AC49_89AF51D98683";
const CREDENTIAL: &str = "custom.bosagent-custom-239d6b6f-8855-4c41-ac49-89af51d98683";
const API: &str = "openai-completions";

fn check_directory(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() && !is_redirect(&meta) => Ok(()),
        Ok(_) => Err(INVALID_CONFIG.into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error(&error)),
    }
}

fn is_redirect(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

fn read_key(path: &Path) -> Result<Option<[u8; 32]>, String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && !is_redirect(&meta) && meta.len() == 32 => meta,
        Ok(_) => return Err(INVALID_CONFIG.into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(io_error(&error)),
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.mode() & 0o777 != 0o600 || meta.uid() != unsafe { libc::geteuid() } {
            return Err(PERMISSION_DENIED.into());
        }
    }
    #[cfg(not(unix))]
    let _ = meta;
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let mut file = options.open(path).map_err(|error| io_error(&error))?;
    if is_redirect(&file.metadata().map_err(|error| io_error(&error))?) {
        return Err(INVALID_CONFIG.into());
    }
    let mut key = [0; 32];
    file.read_exact(&mut key)
        .map_err(|error| io_error(&error))?;
    Ok(Some(key))
}

fn initialize_key(directory: &Path) -> Result<[u8; 32], String> {
    let path = directory.join(".machine-key");
    if let Some(key) = read_key(&path)? {
        return Ok(key);
    }
    fs::create_dir_all(directory.parent().ok_or(FAILED)?).map_err(|error| io_error(&error))?;
    #[cfg(unix)]
    let created = {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(directory)
    };
    #[cfg(not(unix))]
    let created = fs::create_dir(directory);
    match created {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            check_directory(directory)?
        }
        Err(error) => return Err(io_error(&error)),
    }
    // An absent key with existing records indicates a damaged vault.
    if fs::read_dir(directory)
        .map_err(|error| io_error(&error))?
        .next()
        .is_some()
    {
        return read_key(&path)?.ok_or_else(|| INVALID_CONFIG.into());
    }
    #[cfg(windows)]
    secure_windows(directory)?;
    let mut key = [0; 32];
    SystemRandom::new().fill(&mut key).map_err(|_| FAILED)?;
    let mut temp = tempfile::NamedTempFile::new_in(directory).map_err(|error| io_error(&error))?;
    temp.write_all(&key)
        .and_then(|()| temp.as_file().sync_all())
        .map_err(|error| io_error(&error))?;
    match temp.persist_noclobber(&path) {
        Ok(_) => Ok(key),
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
            read_key(&path)?.ok_or_else(|| CONFLICT.into())
        }
        Err(error) => Err(io_error(&error.error)),
    }
}

#[cfg(windows)]
fn secure_windows(directory: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let user = std::env::var("USERNAME").map_err(|_| PERMISSION_DENIED)?;
    let domain = std::env::var("USERDOMAIN").unwrap_or_default();
    let windows = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or(PERMISSION_DENIED)?;
    let identity = if domain.is_empty() {
        user
    } else {
        format!("{domain}\\{user}")
    };
    let result = std::process::Command::new(windows.join("System32/icacls.exe"))
        .arg(directory)
        .args([
            "/inheritance:r",
            "/grant:r",
            &format!("{identity}:(OI)(CI)F"),
        ])
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|_| PERMISSION_DENIED)?;
    result
        .status
        .success()
        .then_some(())
        .ok_or_else(|| PERMISSION_DENIED.into())
}

fn credential_record(key: &[u8; 32], token: &str, revision: u64) -> Result<Value, String> {
    let mut nonce = [0; 12];
    SystemRandom::new().fill(&mut nonce).map_err(|_| FAILED)?;
    let mut ciphertext = serde_json::to_vec(token).map_err(|_| FAILED)?;
    let aad = json!([1, "credential", CREDENTIAL, revision, "live", {}]).to_string();
    let key =
        aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, key).map_err(|_| FAILED)?);
    let tag = key
        .seal_in_place_separate_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(aad.as_bytes()),
            &mut ciphertext,
        )
        .map_err(|_| FAILED)?;
    Ok(json!({
        "version": 1, "kind": "credential", "ref": CREDENTIAL, "revision": revision,
        "state": "live", "metadata": {}, "nonce": STANDARD.encode(nonce),
        "ciphertext": STANDARD.encode(ciphertext), "tag": STANDARD.encode(tag.as_ref())
    }))
}

fn is_orphan_runtime(provider: &Value) -> bool {
    if provider["api"] != API
        || provider["apiKey"] != ENVIRONMENT
        || provider.get("headers").is_some()
        || provider.get("credentialStoreKey").is_some()
        || provider.get("environmentName").is_some()
        || provider["discovery"]["type"] != "openai-models-list"
        || provider["discovery"]["injectV1"] != false
        || has_request_override(&provider["discovery"])
    {
        return false;
    }
    let Some(base) = provider["baseUrl"]
        .as_str()
        .and_then(|s| url::Url::parse(s).ok())
    else {
        return false;
    };
    if base.scheme() != "http"
        || base.host_str() != Some("127.0.0.1")
        || !base.username().is_empty()
        || base.password().is_some()
        || base.query().is_some()
        || base.fragment().is_some()
        || base.path() != "/connections/bosagent/v1"
    {
        return false;
    }
    provider["models"].as_array().is_some_and(|models| {
        let mut ids = std::collections::HashSet::new();
        !models.is_empty()
            && models.len() <= 500
            && models.iter().all(|model| {
                !has_request_override(model)
                    && model["id"].as_str().is_some_and(|id| {
                        !id.is_empty()
                            && id.len() <= 200
                            && ids.insert(id)
                            && id.bytes().enumerate().all(|(i, c)| {
                                c.is_ascii_alphanumeric() || (i > 0 && b"._:/-".contains(&c))
                            })
                    })
                    && model["name"].as_str().is_some_and(|name| {
                        !name.trim().is_empty()
                            && name.chars().count() <= 200
                            && !name.chars().any(char::is_control)
                    })
                    && model["omitMaxOutputTokens"] == true
            })
    })
}

fn deleted_credential_revision(record: &Value, vault: &Path) -> Result<Option<u64>, String> {
    if record["state"] != "tombstone" {
        return Ok(None);
    }
    let revision = record["revision"]
        .as_u64()
        .filter(|revision| *revision < 9_007_199_254_740_991)
        .ok_or(CONFLICT)?;
    if record.as_object().is_none_or(|fields| fields.len() != 9)
        || record["version"] != 1
        || record["kind"] != "credential"
        || record["ref"] != CREDENTIAL
        || record["metadata"] != json!({})
        || record["ciphertext"] != ""
    {
        return Err(CONFLICT.into());
    }
    let decode = |field: &str, length: usize| -> Result<Vec<u8>, String> {
        let encoded = record[field].as_str().ok_or(CONFLICT)?;
        let bytes = STANDARD.decode(encoded).map_err(|_| CONFLICT)?;
        if bytes.len() != length || STANDARD.encode(&bytes) != encoded {
            return Err(CONFLICT.into());
        }
        Ok(bytes)
    };
    let nonce = decode("nonce", 12)?;
    let mut tag = decode("tag", 16)?;
    let key = read_key(&vault.join(".machine-key"))?.ok_or(CONFLICT)?;
    let key = aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_256_GCM, &key).map_err(|_| FAILED)?,
    );
    let aad = json!([1, "credential", CREDENTIAL, revision, "tombstone", {}]).to_string();
    key.open_in_place(
        aead::Nonce::try_assume_unique_for_key(&nonce).map_err(|_| CONFLICT)?,
        aead::Aad::from(aad.as_bytes()),
        &mut tag,
    )
    .map_err(|_| CONFLICT)?;
    Ok(Some(revision))
}

pub fn project(
    root: &Path,
    catalog: &[Model],
    base: &str,
    receipt: &mut Receipt,
    previous: Option<&Receipt>,
) -> Result<(), String> {
    let host = root.join("host");
    let vault = host.join("secrets-v1");
    for path in [
        root.to_path_buf(),
        host.clone(),
        vault.clone(),
        root.join("runtime"),
        root.join("runtime/config"),
    ] {
        check_directory(&path)?;
    }

    let mut models = Vec::new();
    let mut selected = None;
    // BosAgent limits each provider to 500 models. Always keep the selected model.
    let chosen = catalog
        .iter()
        .find(|model| model.id == receipt.model)
        .ok_or(EMPTY)?;
    let catalog_rows = catalog.iter().take(500);
    let catalog_rows = if catalog_rows.clone().any(|model| model.id == chosen.id) {
        catalog_rows.collect::<Vec<_>>()
    } else {
        catalog
            .iter()
            .take(499)
            .chain(std::iter::once(chosen))
            .collect()
    };
    for model in catalog_rows {
        let alias = &model.id;
        let id = if alias.len() <= 200
            && alias
                .bytes()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric())
            && alias
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._:/-".contains(&c))
        {
            alias.clone()
        } else {
            format!("varyai-{:x}", Sha256::digest(alias.as_bytes()))
        };
        if id != *alias {
            if catalog.iter().any(|model| model.id == id)
                || receipt
                    .model_map
                    .get(&id)
                    .is_some_and(|current| current != alias)
            {
                return Err(CONFLICT.into());
            }
            receipt.model_map.insert(id.clone(), alias.clone());
        }
        if alias == &receipt.model {
            selected = Some(id.clone());
        }
        let name: String = model
            .name
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(100)
            .collect();
        models.push(json!({"id": id, "name": if name.is_empty() { &id } else { &name }}));
    }
    let selected = selected.ok_or(EMPTY)?;
    receipt.visible_models = Some(
        models
            .iter()
            .filter_map(|model| model["id"].as_str().map(str::to_owned))
            .collect(),
    );
    // During suspension the generated entries are absent from disk. Use the
    // saved native settings only when there is no newer entry to merge.
    let put_provider = |format: Format, doc: &mut Value, path: &[String], mut provider: Value| {
        let saved = previous
            .filter(|old| old.suspended)
            .and_then(|old| old.files.iter().find_map(|file| at(&file.installed, path)));
        if let Some(native) = at(doc, path).or(saved) {
            merge_native_fields(format, native, &mut provider);
        }
        put(doc, path, Some(provider))
    };
    let provider_path = vec!["connections".into(), PROVIDER.into()];
    let mut registry = FileEdit::prepare_format(
        host.join("custom-openai-compatible-connections.json"),
        Format::BosAgentRegistry,
        |doc| {
            if at(doc, &provider_path).is_some() && previous.is_none() {
                return Err(CONFLICT.into());
            }
            if doc["connections"]
                .as_object()
                .is_some_and(|rows| rows.len() == 50 && !rows.contains_key(PROVIDER))
            {
                return Err(INVALID_CONFIG.into());
            }
            put_provider(
                Format::BosAgentRegistry,
                doc,
                &provider_path,
                json!({
                    "providerId": PROVIDER, "label": "Vary AI", "baseUrl": format!("{base}/v1"),
                    "api": API, "models": models, "credentialStoreKey": CREDENTIAL, "environmentName": ENVIRONMENT
                }),
            )
        },
    )?;
    registry.fields = vec![provider_path];
    let credential_path = vault.join(format!(
        "{:x}.json",
        Sha256::digest(format!("credential\0{CREDENTIAL}").as_bytes())
    ));
    let runtime_path = vec!["providers".into(), PROVIDER.into()];
    let mut runtime = FileEdit::prepare_format(
        root.join("runtime/config/models.yml"),
        Format::BosAgentRuntime,
        |doc| {
            if let Some(provider) = at(doc, &runtime_path).filter(|_| previous.is_none()) {
                // Recover only a detached generated cache, never a live connection.
                let desktop = desktop_document(read(&desktop_path(root))?.as_deref())?;
                let registry_before =
                    Format::BosAgentRegistry.parse(registry.original.as_deref())?;
                let credential_inactive = match read(&credential_path)? {
                    None => true,
                    Some(text) => {
                        deleted_credential_revision(&parse(Some(&text))?, &vault)?.is_some()
                    }
                };
                if registry_before["connections"].get(PROVIDER).is_some()
                    || desktop["authCatalogs"].get(PROVIDER).is_some()
                    || desktop["selectedProvider"] == PROVIDER
                    || !credential_inactive
                    || !is_orphan_runtime(provider)
                {
                    return Err(CONFLICT.into());
                }
            }
            let mut models = models.clone();
            for model in &mut models {
                model["omitMaxOutputTokens"] = json!(true);
            }
            put_provider(
                Format::BosAgentRuntime,
                doc,
                &runtime_path,
                json!({
                    "baseUrl": format!("{base}/v1"), "apiKey": ENVIRONMENT, "api": API,
                    "discovery": {"type": "openai-models-list", "injectV1": false}, "models": models
                }),
            )
        },
    )?;
    runtime.fields = vec![runtime_path];
    let desktop = FileEdit::prepare_format(desktop_path(root), Format::BosAgentDesktop, |doc| {
        let path = vec!["authCatalogs".into(), PROVIDER.into()];
        if at(doc, &path).is_some() && previous.is_none() {
            return Err(CONFLICT.into());
        }
        put_provider(
            Format::BosAgentDesktop,
            doc,
            &path,
            json!({"models": models, "selectedModel": selected}),
        )?;
        doc["selectedProvider"] = json!(PROVIDER);
        Ok(())
    })?;
    let prior = previous.and_then(|r| r.files.iter().find(|file| file.path == credential_path));
    let mut credential = FileEdit::prepare(credential_path, |doc| {
        if !doc.as_object().is_some_and(|fields| fields.is_empty()) {
            if prior.is_some_and(|file| file.installed == *doc) {
                // Preserve the encrypted record on catalog-only refreshes.
                read_key(&vault.join(".machine-key"))?.ok_or(INVALID_CONFIG)?;
                return Ok(());
            }
            if let Some(revision) = deleted_credential_revision(doc, &vault)? {
                // Native removal retains an authenticated deletion marker. Reconnect
                // advances its revision and journals it for reversible restoration.
                *doc = credential_record(
                    &read_key(&vault.join(".machine-key"))?.ok_or(CONFLICT)?,
                    &receipt.token,
                    revision + 1,
                )?;
                return Ok(());
            }
            return Err(CONFLICT.into());
        }
        *doc = credential_record(&initialize_key(&vault)?, &receipt.token, 1)?;
        Ok(())
    })?;
    // Treat the authenticated JSON envelope as one owned record, including empty metadata.
    credential.fields = vec![vec![]];
    receipt
        .files
        .extend([credential, registry, runtime, desktop]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use varyai_backend::proxy::intent::Menu;
    use varyai_backend::services::agent_connections::bosagent::{
        encode_desktop, encode_registry, profile_directory, registry, set_test_root, starting_model,
    };
    use varyai_backend::services::agent_connections::Manager;

    const BASE: &str = "http://127.0.0.1:1/connections/bosagent";
    const TOKEN: &str = "synthetic-bosagent-token";

    fn deleted_credential(key: &[u8; 32], revision: u64) -> Result<Value, String> {
        let nonce = [7; 12];
        let key = aead::LessSafeKey::new(
            aead::UnboundKey::new(&aead::AES_256_GCM, key).map_err(|_| FAILED)?,
        );
        let aad = json!([1, "credential", CREDENTIAL, revision, "tombstone", {}]).to_string();
        let tag = key
            .seal_in_place_separate_tag(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::from(aad.as_bytes()),
                &mut [],
            )
            .map_err(|_| FAILED)?;
        Ok(
            json!({"version":1, "kind":"credential", "ref":CREDENTIAL, "revision":revision,
            "state":"tombstone", "metadata":{}, "nonce":STANDARD.encode(nonce),
            "ciphertext":"", "tag":STANDARD.encode(tag.as_ref())}),
        )
    }

    #[test]
    fn bosagent_rejects_unverified_deleted_credentials_without_writing() -> Result<(), String> {
        for case in ["tag", "identity", "revision", "ciphertext", "extra"] {
            let dir = tempfile::tempdir().map_err(|_| FAILED)?;
            let root = dir.path().join("BosAgent-cn");
            let catalog = [fixture_model("auto/first")];
            let mut initial = receipt();
            project(&root, &catalog, BASE, &mut initial, None)?;
            let path = &initial.files[0].path;
            let key = read_key(&path.with_file_name(".machine-key"))?.ok_or(FAILED)?;
            let mut tombstone = deleted_credential(&key, 2)?;
            match case {
                "tag" => tombstone["tag"] = json!(STANDARD.encode([0; 16])),
                "identity" => tombstone["ref"] = json!("custom.synthetic-other"),
                "revision" => tombstone["revision"] = json!(9_007_199_254_740_991_u64),
                "ciphertext" => tombstone["ciphertext"] = json!("eA=="),
                "extra" => tombstone["extra"] = json!(true),
                _ => return Err(FAILED.into()),
            }
            fs::write(path, tombstone.to_string()).map_err(|_| FAILED)?;
            assert_eq!(
                project(&root, &catalog, BASE, &mut receipt(), None),
                Err(CONFLICT.into()),
                "{case}"
            );
            assert_eq!(
                serde_json::from_str::<Value>(&read(path)?.ok_or(FAILED)?).map_err(|_| FAILED)?,
                tombstone
            );
            assert!(!initial.files[1].path.exists());
        }
        Ok(())
    }

    #[test]
    fn bosagent_reapply_after_native_connection_deletion_restores_authenticated_credentials(
    ) -> Result<(), String> {
        crate::ensure_installed();
        struct ResetRoot;
        impl Drop for ResetRoot {
            fn drop(&mut self) {
                set_test_root(None);
            }
        }
        let _reset = ResetRoot;
        for edition in ["BosAgent", "BosAgent-cn", "BosAgent-global"] {
            for runtime_retained in [false, true] {
                let dir = tempfile::tempdir().map_err(|_| FAILED)?;
                let root = dir.path().join(edition);
                set_test_root(Some(root.clone()));
                let manager = Manager {
                    root: dir.path().join("receipts"),
                };
                let menu = bosagent_fixture_menu();
                let selected = menu.default_model.as_deref().ok_or(EMPTY)?;
                manager.install(manager.build(
                    "bosagent",
                    &menu,
                    "http://127.0.0.1:1",
                    selected,
                )?)?;
                let old = manager.load("bosagent")?.ok_or(FAILED)?;
                let credential = &old.files[0].path;
                let key = read_key(&credential.with_file_name(".machine-key"))?.ok_or(FAILED)?;
                let tombstone = deleted_credential(&key, 2)?;
                fs::write(credential, tombstone.to_string()).map_err(|_| FAILED)?;
                fs::write(&old.files[1].path, encode_registry(&json!({}))?).map_err(|_| FAILED)?;
                if !runtime_retained {
                    fs::write(&old.files[2].path, json!({"providers":{}}).to_string())
                        .map_err(|_| FAILED)?;
                }
                fs::write(
                    &old.files[3].path,
                    encode_desktop(&json!({"theme":"light","selectedProvider":null}))?,
                )
                .map_err(|_| FAILED)?;
                assert!(manager.status("bosagent")?.recovery_pending);
                assert!(manager
                    .refresh_for_reapply("bosagent", &menu, "http://127.0.0.1:1", selected)?
                    .is_none());
                manager.release_for_reapply("bosagent")?;
                manager.install(manager.build(
                    "bosagent",
                    &menu,
                    "http://127.0.0.1:1",
                    selected,
                )?)?;
                assert!(manager.status("bosagent")?.configured);
                let record: Value =
                    serde_json::from_str(&read(credential)?.ok_or(FAILED)?).map_err(|_| FAILED)?;
                assert_eq!(record["state"], "live");
                assert_eq!(record["revision"], 3);
                manager.disconnect("bosagent")?;
                assert_eq!(
                    serde_json::from_str::<Value>(&read(credential)?.ok_or(FAILED)?)
                        .map_err(|_| FAILED)?,
                    tombstone
                );
                assert_eq!(
                    desktop_document(read(&desktop_path(&root))?.as_deref())?["theme"],
                    "light"
                );
            }
        }
        Ok(())
    }

    fn bosagent_fixture_menu() -> varyai_backend::proxy::intent::Menu {
        use std::{collections::HashMap, sync::Arc, time::Instant};
        use varyai_backend::{
            proxy::intent::{MenuModel, Session, Target},
            services::intent_routing::RoutingGroup,
        };
        let group: RoutingGroup = serde_json::from_value(json!({
            "id":"fixture","name":"Fixture","revision":0,"enabled":true,"members":[],
            "defaultMemberId":"a","fallbackMemberIds":[],"intentRecognitionEnabled":false,
            "classifierTarget":null,"classificationBudgetMs":2000,"rules":[]
        }))
        .expect("fixture group");
        let alias = group.alias();
        let target = Target {
            provider_id: "fixture".into(),
            model: "exact".into(),
            upstream: None,
            effort: Default::default(),
            url: "http://127.0.0.1:1/responses".parse().expect("fixture url"),
            headers: Default::default(),
            official: false,
            credentials: None,
            scheduling: Arc::default(),
            fixed_effort: None,
        };
        Menu {
            token: String::new(),
            models: HashMap::from([(
                alias.clone(),
                MenuModel {
                    alias: alias.clone(),
                    label: "Fixture".into(),
                    description: "VaryAI routing group",
                    order: 0,
                },
            )]),
            default_model: Some(alias.clone()),
            omitted_entries: 0,
            context_settings: Default::default(),
            groups: HashMap::from([(
                alias,
                Arc::new(Session {
                    group,
                    targets: vec![target],
                    classifier: None,
                    client: reqwest::Client::new(),
                    created: Instant::now(),
                    bindings: Arc::default(),
                }),
            )]),
        }
    }

    fn fixture_model(id: &str) -> Model {
        Model {
            api: "openai_chat",
            native_model: None,
            output_tokens: None,
            cost: None,
            id: id.into(),
            name: format!("Synthetic {id}"),
            context_window: None,
            compact_at: None,
            group: "Synthetic".into(),
            reasoning_levels: vec![],
            reasoning: false,
            default_reasoning_level: None,
            images: false,
            icon: None,
        }
    }

    fn receipt() -> Receipt {
        Receipt {
            app: "bosagent".into(),
            token: TOKEN.into(),
            model: "auto/first".into(),
            model_map: Default::default(),
            files: vec![],
            suspended: false,
            visible_models: None,
            applied_at_ms: None,
        }
    }

    #[test]
    fn bosagent_edition_profiles_are_isolated() {
        for (bundle, executable, directory) in [
            ("dev.bosagent.app.cn", "BosAgentCN.exe", "BosAgent-cn"),
            (
                "dev.bosagent.app.global",
                "BosAgentGlobal.exe",
                "BosAgent-global",
            ),
            ("dev.bosagent.app", "BosAgent.exe", "BosAgent"),
        ] {
            assert_eq!(profile_directory(bundle), Some(directory));
            assert_eq!(profile_directory(executable), Some(directory));
        }
        assert_eq!(profile_directory("dev.bosagent.app.cn.test"), None);
        assert_eq!(profile_directory("BosAgentCNTest.exe"), None);
    }

    #[test]
    fn bosagent_native_store_projects_adopts_and_restores_owned_fields() -> Result<(), String> {
        crate::ensure_installed();
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let root = dir.path().join("BosAgent-cn");
        struct ResetRoot;
        impl Drop for ResetRoot {
            fn drop(&mut self) {
                set_test_root(None);
            }
        }
        let _reset = ResetRoot;
        set_test_root(Some(root.clone()));
        fs::create_dir_all(root.join("host")).map_err(|_| FAILED)?;
        let state_path = desktop_path(&root);
        let original = json!({
            "version": 1, "configRevision": "original", "theme": "dark",
            "selectedProvider": "bos-official",
            "authCatalogs": {"bos-official": {"models": [{"id":"fixture", "name":"Fixture"}], "selectedModel":"fixture"}}
        });
        fs::write(&state_path, original.to_string()).map_err(|_| FAILED)?;
        let catalog = [fixture_model("auto/first"), fixture_model("Unicode 模型")];
        let mut receipt = receipt();
        project(&root, &catalog, BASE, &mut receipt, None)?;
        let paths: Vec<_> = receipt.files.iter().map(|file| file.path.clone()).collect();
        let manager = Manager {
            root: dir.path().join("connections"),
        };
        manager.install(receipt)?;

        let record: Value =
            serde_json::from_str(&read(&paths[0])?.ok_or(FAILED)?).map_err(|_| FAILED)?;
        let key = read_key(&paths[0].with_file_name(".machine-key"))?.ok_or(FAILED)?;
        let mut ciphertext = STANDARD
            .decode(record["ciphertext"].as_str().ok_or(FAILED)?)
            .map_err(|_| FAILED)?;
        ciphertext.extend(
            STANDARD
                .decode(record["tag"].as_str().ok_or(FAILED)?)
                .map_err(|_| FAILED)?,
        );
        let nonce = STANDARD
            .decode(record["nonce"].as_str().ok_or(FAILED)?)
            .map_err(|_| FAILED)?;
        let aad = json!([1, "credential", CREDENTIAL, 1, "live", {}]).to_string();
        let key = aead::LessSafeKey::new(
            aead::UnboundKey::new(&aead::AES_256_GCM, &key).map_err(|_| FAILED)?,
        );
        let plaintext = key
            .open_in_place(
                aead::Nonce::try_assume_unique_for_key(&nonce).map_err(|_| FAILED)?,
                aead::Aad::from(aad.as_bytes()),
                &mut ciphertext,
            )
            .map_err(|_| FAILED)?;
        assert!(serde_json::from_slice::<String>(plaintext).is_ok_and(|secret| secret == TOKEN));

        let registry = registry(read(&paths[1])?.as_deref())?;
        let catalog = &registry["connections"][PROVIDER]["models"];
        assert_eq!(
            registry["connections"][PROVIDER]["baseUrl"],
            format!("{BASE}/v1")
        );
        let mut state = desktop_document(read(&state_path)?.as_deref())?;
        assert_eq!(
            state["authCatalogs"]["bos-official"],
            original["authCatalogs"]["bos-official"]
        );
        assert_eq!(starting_model(&state), Some(&json!("auto/first")));
        let second = &catalog[1]["id"];
        state["authCatalogs"][PROVIDER]["selectedModel"] = second.clone();
        state["theme"] = json!("light");
        fs::write(&state_path, encode_desktop(&state)?).map_err(|_| FAILED)?;
        let status = manager.status("bosagent")?;
        assert!(status.configured);
        assert_eq!(status.model.as_deref(), Some("Unicode 模型"));

        let international = dir.path().join("BosAgent-global");
        set_test_root(Some(international.clone()));
        let status = manager.status("bosagent")?;
        assert!(!status.configured);
        assert!(status.recovery_pending);
        assert!(!international.exists());

        manager.disconnect("bosagent")?;
        let state = desktop_document(read(&state_path)?.as_deref())?;
        assert_eq!(starting_model(&state), Some(&json!("fixture")));
        assert_eq!(state["theme"], "light");
        assert!(state["authCatalogs"].get(PROVIDER).is_none());
        assert!(paths[..3].iter().all(|path| !path.exists()));
        assert!(paths[0].with_file_name(".machine-key").is_file());
        Ok(())
    }

    #[test]
    fn bosagent_native_runtime_metadata_does_not_disconnect_or_overwrite_edits(
    ) -> Result<(), String> {
        crate::ensure_installed();
        struct ResetRoot;
        impl Drop for ResetRoot {
            fn drop(&mut self) {
                set_test_root(None);
            }
        }
        let _reset = ResetRoot;
        for edition in ["BosAgent", "BosAgent-cn", "BosAgent-global"] {
            let dir = tempfile::tempdir().map_err(|_| FAILED)?;
            let root = dir.path().join(edition);
            set_test_root(Some(root.clone()));
            let manager = Manager {
                root: dir.path().join("receipts"),
            };
            let mut menu = bosagent_fixture_menu();
            let model = menu.default_model.as_deref().ok_or(EMPTY)?;
            let mut second = menu.models[model].clone();
            second.alias = "auto/second".into();
            second.order = 1;
            menu.groups
                .insert(second.alias.clone(), menu.groups[model].clone());
            menu.models.insert(second.alias.clone(), second);
            manager.install(manager.build("bosagent", &menu, "http://127.0.0.1:1", model)?)?;
            let receipt = manager.load("bosagent")?.ok_or(FAILED)?;
            let file = receipt
                .files
                .iter()
                .find(|f| matches!(f.format, Format::BosAgentRuntime))
                .ok_or(FAILED)?;
            let mut live = file.installed.clone();
            live["providers"][PROVIDER]["nativeSettings"] = json!({"future": [1, null]});
            live["providers"][PROVIDER]["label"] = json!("Native runtime label");
            live["providers"][PROVIDER]["discovery"]["nativeCache"] = json!(true);
            for model in live["providers"][PROVIDER]["models"]
                .as_array_mut()
                .ok_or(FAILED)?
            {
                model["reasoning"] = json!(true);
                model["thinking"] = json!({"mode":"future","levels":["adaptive"]});
                model["futureCapabilities"] = json!({"original":model["id"]});
                model["input"] = if model["id"] == "auto/second" {
                    json!(["text"])
                } else {
                    json!(["text", "image"])
                };
            }
            fs::write(&file.path, live.to_string()).map_err(|_| FAILED)?;
            let registry_path = &receipt.files[1].path;
            let mut native_registry = parse(read(registry_path)?.as_deref())?;
            native_registry["futureRegistry"] = json!([true]);
            native_registry["connections"][0]["nativeOption"] = json!("keep");
            native_registry["connections"][0]["models"][1]["nativeOption"] = json!(42);
            native_registry["connections"][0]["models"][1]["omitMaxOutputTokens"] = json!(false);
            fs::write(registry_path, native_registry.to_string()).map_err(|_| FAILED)?;
            let desktop = desktop_path(&root);
            let mut state = parse(read(&desktop)?.as_deref())?;
            state["authCatalogs"][PROVIDER]["models"][0]["newOption"] = json!([1, 2]);
            state["authCatalogs"][PROVIDER]["futureCatalog"] = json!(true);
            state["authCatalogs"][PROVIDER]["label"] = json!("Native catalog label");
            fs::write(&desktop, state.to_string()).map_err(|_| FAILED)?;
            for _ in 0..3 {
                assert!(manager.status("bosagent")?.configured, "{edition}");
            }
            manager.refresh("bosagent", &menu, "http://127.0.0.1:1")?;
            assert_eq!(file.format.parse(read(&file.path)?.as_deref())?, live);
            assert!(manager
                .refresh_for_reapply("bosagent", &menu, "http://127.0.0.1:1", "auto/second")?
                .is_some());
            let status = manager.status("bosagent")?;
            assert!(status.configured);
            assert_eq!(status.model.as_deref(), Some("auto/second"));
            assert_eq!(file.format.parse(read(&file.path)?.as_deref())?, live);
            assert_eq!(parse(read(registry_path)?.as_deref())?, native_registry);
            let updated = desktop_document(read(&desktop)?.as_deref())?;
            assert_eq!(
                updated["authCatalogs"][PROVIDER]["models"],
                state["authCatalogs"][PROVIDER]["models"]
            );
            assert_eq!(updated["authCatalogs"][PROVIDER]["futureCatalog"], true);
            assert_eq!(
                updated["authCatalogs"][PROVIDER]["label"],
                "Native catalog label"
            );
            live["providers"][PROVIDER]["models"][0]["input"] = json!(["text", "audio"]);
            live["providers"][PROVIDER]
                .as_object_mut()
                .ok_or(FAILED)?
                .remove("nativeSettings");
            fs::write(&file.path, live.to_string()).map_err(|_| FAILED)?;
            assert!(manager.status("bosagent")?.configured);
            manager.refresh("bosagent", &menu, "http://127.0.0.1:1")?;
            assert_eq!(file.format.parse(read(&file.path)?.as_deref())?, live);
            manager.suspend("bosagent")?;
            assert!(!manager.status("bosagent")?.configured);
            let restored = desktop_document(read(&desktop)?.as_deref())?;
            assert!(restored["authCatalogs"].get(PROVIDER).is_none());
            manager.refresh("bosagent", &menu, "http://127.0.0.1:1")?;
            assert!(manager.status("bosagent")?.configured);
            assert_eq!(file.format.parse(read(&file.path)?.as_deref())?, live);
            assert_eq!(parse(read(registry_path)?.as_deref())?, native_registry);
            assert_eq!(desktop_document(read(&desktop)?.as_deref())?, updated);
            for change in [
                "endpoint",
                "credential",
                "protocol",
                "model",
                "headers",
                "discovery",
            ] {
                let mut edited = live.clone();
                let provider = &mut edited["providers"][PROVIDER];
                match change {
                    "endpoint" => provider["baseUrl"] = json!("https://example.invalid/v1"),
                    "credential" => provider["apiKey"] = json!("SYNTHETIC_OTHER_KEY"),
                    "protocol" => provider["api"] = json!("anthropic-messages"),
                    "model" => provider["models"][0]["id"] = json!("unmanaged-model"),
                    "headers" => provider["headers"] = json!({"X-Fixture":"synthetic"}),
                    "discovery" => provider["discovery"]["injectV1"] = json!(true),
                    _ => return Err(FAILED.into()),
                }
                fs::write(&file.path, edited.to_string()).map_err(|_| FAILED)?;
                assert!(
                    manager.status("bosagent")?.recovery_pending,
                    "{edition}/{change}"
                );
                assert_eq!(
                    serde_json::from_str::<Value>(&read(&file.path)?.ok_or(FAILED)?)
                        .map_err(|_| FAILED)?,
                    edited
                );
            }
            fs::write(&file.path, live.to_string()).map_err(|_| FAILED)?;
            menu.models.get_mut(model).ok_or(FAILED)?.order = 2;
            manager.refresh("bosagent", &menu, "http://127.0.0.1:1")?;
            live["providers"][PROVIDER]["models"]
                .as_array_mut()
                .ok_or(FAILED)?
                .reverse();
            assert_eq!(file.format.parse(read(&file.path)?.as_deref())?, live);
            manager.disconnect("bosagent")?;
            assert!(!file.path.exists());
            assert!(manager
                .build("bosagent", &menu, "http://127.0.0.1:1", model)
                .is_ok());
            assert_eq!(
                parse(read(registry_path)?.as_deref())?,
                json!({"version":1,"connections":[],"futureRegistry":[true]})
            );
        }
        Ok(())
    }

    #[test]
    fn bosagent_reconnects_orphan_runtime_without_claiming_other_configuration(
    ) -> Result<(), String> {
        crate::ensure_installed();
        for edition in ["BosAgent", "BosAgent-cn", "BosAgent-global"] {
            let dir = tempfile::tempdir().map_err(|_| FAILED)?;
            let root = dir.path().join(edition);
            let catalog = [fixture_model("auto/first")];
            let mut initial = receipt();
            project(&root, &catalog, BASE, &mut initial, None)?;
            let runtime = &initial.files[2];
            let mut orphan = runtime.installed.clone();
            orphan["providers"][PROVIDER]["future"] = json!({"keep":true});
            orphan["providers"][PROVIDER]["discovery"]["nativeMode"] = json!(1);
            orphan["providers"][PROVIDER]["models"][0]["future"] = json!([1, null]);
            orphan["providers"][PROVIDER]["models"][0]["input"] = json!(["text", "image"]);
            orphan["providers"][PROVIDER]["models"][0]["reasoning"] = json!(true);
            orphan["providers"][PROVIDER]["models"][0]["thinking"] = json!({
                "mode": "effort", "efforts": ["low", "high"], "requiresEffort": false
            });
            orphan["providers"]["synthetic-other"] =
                json!({"baseUrl": "https://example.invalid/v1"});
            fs::create_dir_all(runtime.path.parent().ok_or(FAILED)?).map_err(|_| FAILED)?;
            fs::write(&runtime.path, orphan.to_string()).map_err(|_| FAILED)?;
            let credential = &initial.files[0].path;
            let key = read_key(&credential.with_file_name(".machine-key"))?.ok_or(FAILED)?;
            let tombstone = deleted_credential(&key, 2)?;
            fs::write(credential, tombstone.to_string()).map_err(|_| FAILED)?;
            let mut next = receipt();
            project(&root, &catalog, BASE, &mut next, None)?;
            assert_eq!(next.files[2].installed, orphan);
            let manager = Manager {
                root: dir.path().join("connections"),
            };
            manager.install(next)?;
            assert!(manager.load("bosagent")?.is_some());
            assert_eq!(
                Format::BosAgentRuntime.parse(read(&runtime.path)?.as_deref())?["providers"]
                    ["synthetic-other"],
                orphan["providers"]["synthetic-other"]
            );
            orphan["providers"][PROVIDER]["models"][0]["future"] = json!({"updated":true});
            fs::write(&runtime.path, orphan.to_string()).map_err(|_| FAILED)?;
            manager.disconnect("bosagent")?;
            assert_eq!(
                Format::BosAgentRuntime.parse(read(&runtime.path)?.as_deref())?,
                orphan
            );
            assert_eq!(parse(read(credential)?.as_deref())?, tombstone);
        }
        Ok(())
    }

    #[test]
    fn bosagent_orphan_recovery_rejects_foreign_or_ambiguous_identity() -> Result<(), String> {
        crate::ensure_installed();
        for case in [
            "external",
            "other-agent",
            "credential-name",
            "headers",
            "model-headers",
            "malformed-model",
            "duplicate-id",
            "registry",
            "desktop",
            "credential",
        ] {
            let dir = tempfile::tempdir().map_err(|_| FAILED)?;
            let root = dir.path().join("BosAgent-cn");
            let catalog = [fixture_model("auto/first")];
            let mut initial = receipt();
            project(&root, &catalog, BASE, &mut initial, None)?;
            let mut orphan = initial.files[2].installed.clone();
            let provider = &mut orphan["providers"][PROVIDER];
            match case {
                "external" => {
                    provider["baseUrl"] = json!("https://example.invalid/connections/bosagent/v1")
                }
                "other-agent" => {
                    provider["baseUrl"] = json!("http://127.0.0.1:1/connections/pi/v1")
                }
                "credential-name" => provider["apiKey"] = json!("SYNTHETIC_OTHER_KEY"),
                "headers" => provider["headers"] = json!({"X-Fixture": "synthetic"}),
                "model-headers" => {
                    provider["models"][0]["headers"] = json!({"X-Fixture": "synthetic"})
                }
                "malformed-model" => provider["models"] = json!("invalid"),
                "duplicate-id" => {
                    provider["models"] = json!([provider["models"][0], provider["models"][0]])
                }
                "registry" => initial.files[1].write()?,
                "desktop" => initial.files[3].write()?,
                "credential" => initial.files[0].write()?,
                _ => return Err(FAILED.into()),
            }
            let path = &initial.files[2].path;
            fs::create_dir_all(path.parent().ok_or(FAILED)?).map_err(|_| FAILED)?;
            let original = orphan.to_string();
            fs::write(path, &original).map_err(|_| FAILED)?;
            assert_eq!(
                project(&root, &catalog, BASE, &mut receipt(), None),
                Err(CONFLICT.into()),
                "{case}"
            );
            assert_eq!(read(path)?.as_deref(), Some(original.as_str()));
        }
        Ok(())
    }

    #[test]
    fn bosagent_rejects_unsupported_documents_before_creating_credentials() -> Result<(), String> {
        crate::ensure_installed();
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let root = dir.path().join("BosAgent");
        fs::create_dir_all(root.join("host")).map_err(|_| FAILED)?;
        let path = root.join("host/custom-openai-compatible-connections.json");
        let invalid = r#"{"version":2,"connections":[]}"#;
        fs::write(&path, invalid).map_err(|_| FAILED)?;
        assert_eq!(
            project(
                &root,
                &[fixture_model("auto/first")],
                BASE,
                &mut receipt(),
                None
            ),
            Err(INVALID_CONFIG.into())
        );
        assert_eq!(read(&path)?.as_deref(), Some(invalid));
        assert!(!root.join("host/secrets-v1").exists());
        Ok(())
    }
}
