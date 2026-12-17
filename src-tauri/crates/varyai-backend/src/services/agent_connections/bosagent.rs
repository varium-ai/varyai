//! BosAgent desktop uses a versioned provider registry and encrypted credentials.
use super::{
    at, io_error, put, read, FileEdit, Format, Model, Receipt, CONFLICT, EMPTY, FAILED,
    INVALID_CONFIG,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::{
    aead,
    rand::{SecureRandom, SystemRandom},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const PROVIDER: &str = "bosagent-custom-239d6b6f-8855-4c41-ac49-89af51d98683";
const ENVIRONMENT: &str = "BOSAGENT_OMP_CUSTOM_239D6B6F_8855_4C41_AC49_89AF51D98683";
const CREDENTIAL: &str = "custom.bosagent-custom-239d6b6f-8855-4c41-ac49-89af51d98683";
const API: &str = "openai-completions";

pub const MACOS_BUNDLE_IDS: &[&str] = &[
    "dev.bosagent.app.cn",
    "dev.bosagent.app.global",
    "dev.bosagent.app",
];

#[cfg(any(windows, test))]
pub const WINDOWS_LAYOUTS: &[(&str, &str)] = &[
    ("bosagent-cn", "BosAgentCN.exe"),
    ("BosAgent-AI智能助手", "BosAgentCN.exe"),
    ("bosagent-global", "BosAgentGlobal.exe"),
    ("BosAgent", "BosAgentGlobal.exe"),
    ("BosAgent", "BosAgent.exe"),
];

#[cfg(any(target_os = "macos", windows, test))]
pub fn profile_directory(identity: &str) -> Option<&'static str> {
    match identity.to_ascii_lowercase().as_str() {
        "dev.bosagent.app.cn" | "bosagentcn.exe" => Some("BosAgent-cn"),
        "dev.bosagent.app.global" | "bosagentglobal.exe" => Some("BosAgent-global"),
        "dev.bosagent.app" | "bosagent.exe" => Some("BosAgent"),
        _ => None,
    }
}

pub fn root() -> Result<PathBuf, String> {
    #[cfg(test)]
    if let Some(root) = TEST_ROOT.with(|root| root.borrow().clone()) {
        return Ok(root);
    }
    if let Some(home) = std::env::var_os("CC_SWITCH_TEST_HOME").filter(|home| !home.is_empty()) {
        return Ok(PathBuf::from(home).join("BosAgent"));
    }
    #[cfg(any(target_os = "macos", windows))]
    {
        let identity = crate::commands::installed_bosagent_identity().ok_or(FAILED)?;
        let directory = profile_directory(&identity).ok_or(FAILED)?;
        dirs::config_dir()
            .map(|path| path.join(directory))
            .ok_or_else(|| FAILED.into())
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    Err(FAILED.into())
}

#[cfg(test)]
thread_local! {
    static TEST_ROOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn uses_root(receipt: &Receipt, root: &Path) -> bool {
    receipt.files.iter().any(|file| {
        matches!(file.format, Format::BosAgentDesktop) && file.path == desktop_path(root)
    })
}

pub(super) fn desktop_path(root: &Path) -> PathBuf {
    root.join("host/desktop.json")
}

pub(super) fn registry(text: Option<&str>) -> Result<Value, String> {
    let Some(text) = text else {
        return Ok(json!({}));
    };
    let native: Value = serde_json::from_str(text).map_err(|_| INVALID_CONFIG)?;
    if native.as_object().is_none_or(|fields| fields.len() != 2) || native["version"] != 1 {
        return Err(INVALID_CONFIG.into());
    }
    let rows = native["connections"]
        .as_array()
        .filter(|rows| rows.len() <= 50)
        .ok_or(INVALID_CONFIG)?;
    let mut connections = serde_json::Map::new();
    for row in rows {
        let id = row["providerId"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or(INVALID_CONFIG)?;
        if connections.insert(id.to_owned(), row.clone()).is_some() {
            return Err(INVALID_CONFIG.into());
        }
    }
    if connections.is_empty() {
        return Ok(json!({}));
    }
    Ok(json!({"connections": connections}))
}

pub(super) fn encode_registry(value: &Value) -> Result<String, String> {
    let connections = value["connections"]
        .as_object()
        .into_iter()
        .flat_map(|rows| rows.values())
        .collect::<Vec<_>>();
    serde_json::to_string_pretty(&json!({"version": 1, "connections": connections}))
        .map_err(|_| FAILED.into())
}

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
            return Err(super::PERMISSION_DENIED.into());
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
    let user = std::env::var("USERNAME").map_err(|_| super::PERMISSION_DENIED)?;
    let domain = std::env::var("USERDOMAIN").unwrap_or_default();
    let windows = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or(super::PERMISSION_DENIED)?;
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
        .map_err(|_| super::PERMISSION_DENIED)?;
    result
        .status
        .success()
        .then_some(())
        .ok_or_else(|| super::PERMISSION_DENIED.into())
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

fn native_model_metadata(model: &Value) -> bool {
    model.get("reasoning").is_none_or(Value::is_boolean)
        && model.get("thinking").is_none_or(|thinking| {
            thinking.as_object().is_some_and(|fields| fields.len() == 3)
                && thinking["mode"] == "effort"
                && thinking["requiresEffort"].is_boolean()
                && thinking["efforts"].as_array().is_some_and(|levels| {
                    !levels.is_empty()
                        && levels.iter().all(|level| {
                            level.as_str().is_some_and(|level| {
                                matches!(
                                    level,
                                    "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
                                )
                            })
                        })
                })
        })
}

fn runtime_with_native_metadata(installed: &Value, live: &Value) -> Option<Value> {
    let previous = installed["providers"][PROVIDER]["models"].as_array()?;
    let current = live["providers"][PROVIDER]["models"].as_array()?;
    if previous.len() != current.len() {
        return None;
    }
    let mut normalized = live.clone();
    for (index, (before, after)) in previous.iter().zip(current).enumerate() {
        if !native_model_metadata(after) {
            return None;
        }
        for key in ["reasoning", "thinking"] {
            let model = normalized["providers"][PROVIDER]["models"][index].as_object_mut()?;
            if let Some(value) = before.get(key) {
                model.insert(key.into(), value.clone());
            } else {
                model.remove(key);
            }
        }
    }
    // Compare only our provider; unrelated providers are never adopted.
    (normalized["providers"][PROVIDER] == installed["providers"][PROVIDER]).then(|| {
        let mut next = installed.clone();
        next["providers"][PROVIDER] = live["providers"][PROVIDER].clone();
        next
    })
}

fn is_orphan_runtime(provider: &Value) -> bool {
    let Some(fields) = provider.as_object() else {
        return false;
    };
    if fields.len() != 5
        || provider["api"] != API
        || provider["apiKey"] != ENVIRONMENT
        || provider["discovery"] != json!({"type": "openai-models-list", "injectV1": false})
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
        !models.is_empty()
            && models.len() <= 500
            && models.iter().all(|model| {
                let Some(fields) = model.as_object() else {
                    return false;
                };
                fields.keys().all(|key| {
                    matches!(
                        key.as_str(),
                        "id" | "name" | "omitMaxOutputTokens" | "reasoning" | "thinking"
                    )
                }) && model["id"].as_str().is_some_and(|id| {
                    !id.is_empty()
                        && id.len() <= 200
                        && id.bytes().enumerate().all(|(i, c)| {
                            c.is_ascii_alphanumeric() || (i > 0 && b"._:/-".contains(&c))
                        })
                }) && model["name"].as_str().is_some_and(|name| {
                    !name.trim().is_empty()
                        && name.chars().count() <= 200
                        && !name.chars().any(char::is_control)
                }) && model["omitMaxOutputTokens"] == true
                    && model.get("reasoning").is_none_or(Value::is_boolean)
                    && model.get("thinking").is_none_or(|thinking| {
                        thinking.as_object().is_some_and(|fields| fields.len() == 3)
                            && thinking["mode"] == "effort"
                            && thinking["requiresEffort"].is_boolean()
                            && thinking["efforts"].as_array().is_some_and(|levels| {
                                !levels.is_empty()
                                    && levels.iter().all(|level| {
                                        level.as_str().is_some_and(|level| {
                                            matches!(
                                                level,
                                                "minimal"
                                                    | "low"
                                                    | "medium"
                                                    | "high"
                                                    | "xhigh"
                                                    | "max"
                                            )
                                        })
                                    })
                            })
                    })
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

pub(super) fn project(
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
            put(
                doc,
                &provider_path,
                Some(json!({
                    "providerId": PROVIDER, "label": "Vary AI", "baseUrl": format!("{base}/v1"),
                    "api": API, "models": models, "credentialStoreKey": CREDENTIAL, "environmentName": ENVIRONMENT
                })),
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
                        deleted_credential_revision(&super::parse(Some(&text))?, &vault)?.is_some()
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
            let models: Vec<_> = models
            .iter()
            .map(
                |model| json!({"id":model["id"], "name":model["name"], "omitMaxOutputTokens":true}),
            )
            .collect();
            put(
                doc,
                &runtime_path,
                Some(json!({
                    "baseUrl": format!("{base}/v1"), "apiKey": ENVIRONMENT, "api": API,
                    "discovery": {"type": "openai-models-list", "injectV1": false}, "models": models
                })),
            )
        },
    )?;
    runtime.fields = vec![runtime_path];
    if let Some(prior) = previous.and_then(|receipt| {
        receipt
            .files
            .iter()
            .find(|file| matches!(file.format, Format::BosAgentRuntime))
    }) {
        if let (Some(old), Some(models)) = (
            prior.installed["providers"][PROVIDER]["models"].as_array(),
            runtime.installed["providers"][PROVIDER]["models"].as_array_mut(),
        ) {
            for model in models {
                if let Some(native) = old
                    .iter()
                    .find(|native| native["id"] == model["id"] && native_model_metadata(native))
                {
                    for key in ["reasoning", "thinking"] {
                        if let Some(value) = native.get(key) {
                            model[key] = value.clone();
                        }
                    }
                }
            }
        }
    }
    let desktop = FileEdit::prepare_format(desktop_path(root), Format::BosAgentDesktop, |doc| {
        let path = vec!["authCatalogs".into(), PROVIDER.into()];
        if at(doc, &path).is_some() && previous.is_none() {
            return Err(CONFLICT.into());
        }
        put(
            doc,
            &path,
            Some(json!({"models": models, "selectedModel": selected})),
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

pub(super) fn desktop_document(text: Option<&str>) -> Result<Value, String> {
    let mut state = super::parse(text)?;
    if state.get("version").is_some_and(|version| version != 1) || !state.is_object() {
        return Err(INVALID_CONFIG.into());
    }
    // The client changes this on every native model update. It is not route ownership.
    state
        .as_object_mut()
        .ok_or(INVALID_CONFIG)?
        .remove("configRevision");
    Ok(state)
}

pub(super) fn encode_desktop(value: &Value) -> Result<String, String> {
    let mut state = value.clone();
    state["version"] = json!(1);
    state["configRevision"] = json!(uuid::Uuid::new_v4());
    serde_json::to_string_pretty(&state).map_err(|_| FAILED.into())
}

pub(super) fn starting_model(value: &Value) -> Option<&Value> {
    let provider = value["selectedProvider"].as_str()?;
    value
        .get("authCatalogs")?
        .get(provider)?
        .get("selectedModel")
}

pub(super) fn adopt(receipt: &mut Receipt) -> Result<(), String> {
    if receipt.suspended {
        return Ok(());
    }
    for file in receipt
        .files
        .iter_mut()
        .filter(|file| matches!(file.format, Format::BosAgentRuntime))
    {
        let live = file.format.parse(read(&file.path)?.as_deref())?;
        if let Some(adopted) = runtime_with_native_metadata(&file.installed, &live) {
            file.installed = adopted;
        }
    }
    let file = receipt
        .files
        .iter_mut()
        .find(|file| matches!(file.format, Format::BosAgentDesktop))
        .ok_or(FAILED)?;
    let live = desktop_document(read(&file.path)?.as_deref())?;
    let path = [
        "authCatalogs".into(),
        PROVIDER.into(),
        "selectedModel".into(),
    ];
    if let Some(model) = at(&live, &path).and_then(Value::as_str).filter(|id| {
        file.installed["authCatalogs"][PROVIDER]["models"]
            .as_array()
            .is_some_and(|models| models.iter().any(|row| row["id"] == *id))
    }) {
        receipt.model = receipt
            .model_map
            .get(model)
            .cloned()
            .unwrap_or_else(|| model.to_owned());
        put(&mut file.installed, &path, Some(json!(model)))?;
    }
    let selected = ["selectedProvider".into()];
    if live["selectedProvider"] != PROVIDER
        && file.installed["selectedProvider"] != live["selectedProvider"]
        && live["selectedProvider"]
            .as_str()
            .is_some_and(|id| live["authCatalogs"][id].is_object())
    {
        let mut original = desktop_document(file.original.as_deref())?;
        let selected_value = at(&live, &selected).cloned();
        put(&mut original, &selected, selected_value.clone())?;
        put(&mut file.installed, &selected, selected_value)?;
        file.original = Some(encode_desktop(&original)?);
    }
    Ok(())
}

pub(super) fn preserve_provider(old: &Receipt, next: &mut Receipt) -> Result<(), String> {
    let settings = |file: &&FileEdit| matches!(file.format, Format::BosAgentDesktop);
    let previous = old.files.iter().find(settings).ok_or(FAILED)?;
    let current = next
        .files
        .iter_mut()
        .find(|file| matches!(file.format, Format::BosAgentDesktop))
        .ok_or(FAILED)?;
    let path = ["selectedProvider".into()];
    put(
        &mut current.installed,
        &path,
        at(&previous.installed, &path).cloned(),
    )
}

pub(super) fn owns_changed_endpoint(field: &[String], live: &Value, installed: &Value) -> bool {
    if !matches!(field, [kind, provider] if matches!(kind.as_str(), "connections" | "providers") && provider == PROVIDER)
    {
        return false;
    }
    let (Some(current), Some(previous)) = (at(live, field), at(installed, field)) else {
        return false;
    };
    let Some(base) = current["baseUrl"]
        .as_str()
        .and_then(|url| url::Url::parse(url).ok())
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
    let mut normalized = current.clone();
    normalized["baseUrl"] = previous["baseUrl"].clone();
    &normalized == previous
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::agent_connections::Manager;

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
        struct ResetRoot;
        impl Drop for ResetRoot {
            fn drop(&mut self) {
                TEST_ROOT.with(|root| root.replace(None));
            }
        }
        let _reset = ResetRoot;
        for edition in ["BosAgent", "BosAgent-cn", "BosAgent-global"] {
            for runtime_retained in [false, true] {
                let dir = tempfile::tempdir().map_err(|_| FAILED)?;
                let root = dir.path().join(edition);
                TEST_ROOT.with(|slot| slot.replace(Some(root.clone())));
                let manager = Manager {
                    root: dir.path().join("receipts"),
                };
                let menu = super::super::tests::fixture_menu();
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
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let root = dir.path().join("BosAgent-cn");
        struct ResetRoot;
        impl Drop for ResetRoot {
            fn drop(&mut self) {
                TEST_ROOT.with(|root| root.replace(None));
            }
        }
        let _reset = ResetRoot;
        TEST_ROOT.with(|override_root| override_root.replace(Some(root.clone())));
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
        TEST_ROOT.with(|root| root.replace(Some(international.clone())));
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
        struct ResetRoot;
        impl Drop for ResetRoot {
            fn drop(&mut self) {
                TEST_ROOT.with(|root| root.replace(None));
            }
        }
        let _reset = ResetRoot;
        for edition in ["BosAgent", "BosAgent-cn", "BosAgent-global"] {
            let dir = tempfile::tempdir().map_err(|_| FAILED)?;
            let root = dir.path().join(edition);
            TEST_ROOT.with(|slot| slot.replace(Some(root.clone())));
            let manager = Manager {
                root: dir.path().join("receipts"),
            };
            let menu = super::super::tests::fixture_menu();
            let model = menu.default_model.as_deref().ok_or(EMPTY)?;
            manager.install(manager.build("bosagent", &menu, "http://127.0.0.1:1", model)?)?;
            let receipt = manager.load("bosagent")?.ok_or(FAILED)?;
            let file = receipt
                .files
                .iter()
                .find(|f| matches!(f.format, Format::BosAgentRuntime))
                .ok_or(FAILED)?;
            let mut live = file.installed.clone();
            for model in live["providers"][PROVIDER]["models"]
                .as_array_mut()
                .ok_or(FAILED)?
            {
                model["reasoning"] = json!(true);
                model["thinking"] =
                    json!({"mode":"effort","efforts":["low","high"],"requiresEffort":false});
            }
            fs::write(&file.path, live.to_string()).map_err(|_| FAILED)?;
            for _ in 0..3 {
                assert!(manager.status("bosagent")?.configured, "{edition}");
            }
            assert!(manager
                .refresh_for_reapply("bosagent", &menu, "http://127.0.0.1:1", model)?
                .is_some());
            assert!(manager.status("bosagent")?.configured);
            for change in [
                "endpoint",
                "credential",
                "protocol",
                "model",
                "headers",
                "malformed-thinking",
            ] {
                let mut edited = live.clone();
                let provider = &mut edited["providers"][PROVIDER];
                match change {
                    "endpoint" => provider["baseUrl"] = json!("https://example.invalid/v1"),
                    "credential" => provider["apiKey"] = json!("SYNTHETIC_OTHER_KEY"),
                    "protocol" => provider["api"] = json!("anthropic-messages"),
                    "model" => provider["models"][0]["id"] = json!("unmanaged-model"),
                    "headers" => provider["headers"] = json!({"X-Fixture":"synthetic"}),
                    "malformed-thinking" => {
                        provider["models"][0]["thinking"] = json!({"mode":"unknown"})
                    }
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
            manager.disconnect("bosagent")?;
            assert!(!file.path.exists());
        }
        Ok(())
    }

    #[test]
    fn bosagent_reconnects_orphan_runtime_without_claiming_other_configuration(
    ) -> Result<(), String> {
        for edition in ["BosAgent", "BosAgent-cn", "BosAgent-global"] {
            let dir = tempfile::tempdir().map_err(|_| FAILED)?;
            let root = dir.path().join(edition);
            let catalog = [fixture_model("auto/first")];
            let mut initial = receipt();
            project(&root, &catalog, BASE, &mut initial, None)?;
            let runtime = &initial.files[2];
            let mut orphan = runtime.installed.clone();
            orphan["providers"][PROVIDER]["models"][0]["reasoning"] = json!(true);
            orphan["providers"][PROVIDER]["models"][0]["thinking"] = json!({
                "mode": "effort", "efforts": ["low", "high"], "requiresEffort": false
            });
            orphan["providers"]["synthetic-other"] =
                json!({"baseUrl": "https://example.invalid/v1"});
            fs::create_dir_all(runtime.path.parent().ok_or(FAILED)?).map_err(|_| FAILED)?;
            fs::write(&runtime.path, orphan.to_string()).map_err(|_| FAILED)?;
            let mut next = receipt();
            project(&root, &catalog, BASE, &mut next, None)?;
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
            manager.disconnect("bosagent")?;
            assert_eq!(
                Format::BosAgentRuntime.parse(read(&runtime.path)?.as_deref())?,
                orphan
            );
            assert!(!initial.files[0].path.exists());
        }
        Ok(())
    }

    #[test]
    fn bosagent_orphan_recovery_rejects_foreign_or_ambiguous_identity() -> Result<(), String> {
        for case in [
            "external",
            "other-agent",
            "credential-name",
            "headers",
            "model-headers",
            "malformed-model",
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
