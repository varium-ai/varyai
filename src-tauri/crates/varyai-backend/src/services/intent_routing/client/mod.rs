//! Codex model-menu publication with durable, field-owned configuration recovery.
use super::RoutingGroup;
use crate::proxy::intent::Runtime;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use toml_edit::DocumentMut;

pub mod aliases;
mod catalog_file;
mod health;
pub use health::ConfigurationIssue;
mod model_cache;
#[cfg(test)]
mod model_cache_tests;
mod thread_lifecycle;
pub use varyai_intent_core::routing::client::threads;
#[cfg(test)]
mod alias_tests;
#[cfg(test)]
mod catalog_publication_tests;
#[cfg(test)]
mod mode_tests;
#[cfg(test)]
mod parity_tests;
#[cfg(test)]
mod restart_tests;

const PROVIDER: &str = "varyai";
const FIELDS: &[&str] = &[
    "model",
    "model_provider",
    "model_catalog_json",
    "web_search",
];
const FAILED: &str = "intentRouting.clientFailed";
const CONFLICT: &str = "intentRouting.clientConflict";

#[derive(Clone, Copy, PartialEq, Eq)]
enum ApplyIntent {
    Refresh,
    Connect,
    Reapply,
}

pub struct Manager {
    config: PathBuf,
    receipt: PathBuf,
    pub runtime: Arc<Runtime>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub enabled: bool,
    pub configuration_owned: bool,
    pub provider_enabled: bool,
    pub recovery_pending: bool,
    pub orphaned_config: bool,
    pub orphan_cleanup_available: bool,
    pub group_ids: Vec<String>,
    pub omitted_entries: usize,
    pub native_compatibility: String,
    pub configuration_issue: Option<ConfigurationIssue>,
}
#[derive(Serialize, Deserialize)]
struct Receipt {
    version: u32,
    config: PathBuf,
    original: Option<String>,
    installed: String,
    previous: Option<String>,
    group_ids: Vec<String>,
    catalogs: Vec<PathBuf>,
    #[serde(default)]
    previous_group_ids: Vec<String>,
    #[serde(default)]
    model_aliases: Vec<String>,
    #[serde(default)]
    previous_model_aliases: Vec<String>,
    #[serde(default)]
    model_map: BTreeMap<String, String>,
    #[serde(default)]
    native: Option<NativeOwnership>,
    #[serde(default)]
    pre_write: Option<ConfigSnapshot>,
    #[serde(default)]
    thread_recovery_id: Option<String>,
    #[serde(default)]
    thread_sync_pending: bool,
    #[serde(default)]
    thread_restore_pending: bool,
    #[serde(default)]
    credential_revoked: bool,
}
#[derive(Clone, Serialize, Deserialize)]
struct NativeOwnership {
    // A present baseline proves explicit acquisition, even when the file was absent.
    #[serde(default)]
    acquisition_baseline: Option<String>,
    #[serde(default)]
    replaced_url: Option<String>,
    #[serde(default)]
    installed: Option<String>,
    #[serde(default)]
    previous_owned: Option<String>,
}
#[derive(Serialize, Deserialize)]
struct ConfigSnapshot {
    text: Option<String>,
}
#[derive(Serialize, Deserialize)]
struct ConnectionIdentity {
    config: PathBuf,
    token: Option<String>,
    model_map: BTreeMap<String, String>,
    catalogs: Vec<PathBuf>,
}
fn valid_native_url(value: &str) -> bool {
    let Some(authority) = value
        .strip_prefix("http://")
        .and_then(|rest| rest.strip_suffix("/backend-api/codex"))
    else {
        return false;
    };
    if authority.is_empty()
        || authority.contains(['@', '/', '?', '#', '\\'])
        || value
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
    {
        return false;
    }
    url::Url::parse(value).ok().is_some_and(|url| {
        url.scheme() == "http"
            && url.username().is_empty()
            && url.password().is_none()
            && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
            && url.port().is_some()
            && url.path() == "/backend-api/codex"
            && url.query().is_none()
            && url.fragment().is_none()
    })
}
fn valid_local_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 256
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

impl Receipt {
    fn local_token(&self) -> Result<Option<String>, String> {
        if self.credential_revoked {
            return Ok(None);
        }
        let installed: toml::Value = self.installed.parse().map_err(|_| FAILED)?;
        let token = installed
            .get("model_providers")
            .and_then(|providers| providers.get(PROVIDER))
            .and_then(|provider| provider.get("experimental_bearer_token"))
            .and_then(toml::Value::as_str);
        if token.is_some_and(|key| !valid_local_token(key)) {
            return Err(CONFLICT.into());
        }
        Ok(token.map(str::to_owned))
    }

    fn native_ownership(&self) -> Option<&NativeOwnership> {
        let native = self.native.as_ref().filter(|_| self.version == 2)?;
        let baseline: toml::Value = native.acquisition_baseline.as_ref()?.parse().ok()?;
        let installed: toml::Value = self.installed.parse().ok()?;
        let url = native.installed.as_deref()?;
        let baseline_owned = match baseline.get("openai_base_url") {
            None => native.replaced_url.is_none(),
            Some(value) => value
                .as_str()
                .is_some_and(|url| native.replaced_url.as_deref() == Some(url)),
        };
        (baseline_owned
            && valid_native_url(url)
            && installed
                .get("openai_base_url")
                .and_then(toml::Value::as_str)
                == Some(url)
            && native
                .previous_owned
                .as_deref()
                .is_none_or(valid_native_url))
        .then_some(native)
    }
}
fn read(path: &Path) -> Result<Option<String>, String> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() || m.len() > 4 * 1024 * 1024 => Err(FAILED.into()),
        Ok(_) => fs::read_to_string(path)
            .map(Some)
            .map_err(|_| FAILED.into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(FAILED.into()),
    }
}
fn read_private_file(path: &Path) -> Result<Option<String>, String> {
    use std::io::Read;
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(FAILED.into()),
    };
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > 1024 * 1024 {
        return Err(FAILED.into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(FAILED.into());
        }
    }
    let mut text = String::new();
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000);
    }
    let file = options.open(path).map_err(|_| FAILED)?;
    if !file
        .metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.len() <= 1024 * 1024)
    {
        return Err(FAILED.into());
    }
    file.take(1024 * 1024 + 1)
        .read_to_string(&mut text)
        .map_err(|_| FAILED)?;
    if text.len() > 1024 * 1024 {
        return Err(FAILED.into());
    }
    Ok(Some(text))
}

fn own_no_auth(doc: &DocumentMut) -> bool {
    doc.get("model_providers")
        .and_then(|providers| providers.get(PROVIDER))
        .and_then(|provider| provider.get("requires_openai_auth"))
        .and_then(|value| value.as_bool())
        == Some(false)
}

/// Keep `requires_openai_auth = true` while Codex is signed in to ChatGPT with
/// available quota so Codex retains its logged-in state, Work chats and projects.
/// When the ChatGPT account is used up or absent, omit `requires_openai_auth`
/// so Send does not grey out, while preserving a user-written `false`.
fn requires_openai_auth(config: &Path, doc: &DocumentMut, codex_used_up: bool) -> Option<bool> {
    if own_no_auth(doc) {
        return Some(false);
    }
    match chatgpt_sign_in(config, doc) {
        Some(true) => (!codex_used_up).then_some(true),
        Some(false) => None,
        None => doc
            .get("model_providers")
            .and_then(|providers| providers.get(PROVIDER))
            .and_then(|provider| provider.get("requires_openai_auth"))
            .and_then(|value| value.as_bool()),
    }
}

fn chatgpt_tokens_from_auth(auth: &Value) -> Option<(String, Option<String>)> {
    let object = auth.as_object()?;
    let mode = object.get("auth_mode").and_then(Value::as_str);
    if !matches!(mode, None | Some("chatgpt" | "chatgptAuthTokens"))
        || !object.get("OPENAI_API_KEY").is_none_or(Value::is_null)
    {
        return None;
    }
    let token = auth
        .pointer("/tokens/access_token")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|token| !token.is_empty())?
        .to_owned();
    let account_id = auth
        .pointer("/tokens/account_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    Some((token, account_id))
}

fn has_chatgpt_tokens(auth: &Value) -> bool {
    chatgpt_tokens_from_auth(auth).is_some()
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug)]
enum KeyringLookup {
    Found(Value),
    NotFound,
    Unavailable,
}

fn secret_auth_storage_enabled(doc: &DocumentMut) -> bool {
    doc.get("features")
        .and_then(|features| features.get("secret_auth_storage"))
        .and_then(|value| value.as_bool())
        .unwrap_or(cfg!(windows))
}

#[cfg(target_os = "macos")]
fn keychain_chatgpt_auth(config: &Path) -> KeyringLookup {
    const ERR_SEC_ITEM_NOT_FOUND: i32 = 44;
    let Some(home) = config.parent() else {
        return KeyringLookup::Unavailable;
    };
    let canonical = home.canonicalize().unwrap_or_else(|_| home.to_owned());
    use sha2::{Digest, Sha256};
    let digest = format!(
        "{:x}",
        Sha256::digest(canonical.to_string_lossy().as_bytes())
    );
    let account = format!("cli|{}", &digest[..16]);
    let Ok(output) = std::process::Command::new("security")
        .args([
            "find-generic-password",
            "-s",
            "Codex Auth",
            "-a",
            &account,
            "-w",
        ])
        .output()
    else {
        return KeyringLookup::Unavailable;
    };
    if !output.status.success() {
        return if output.status.code() == Some(ERR_SEC_ITEM_NOT_FOUND) {
            KeyringLookup::NotFound
        } else {
            KeyringLookup::Unavailable
        };
    }
    let Ok(text) = String::from_utf8(output.stdout) else {
        return KeyringLookup::Unavailable;
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return KeyringLookup::Unavailable;
    }
    match serde_json::from_str(trimmed) {
        Ok(auth) => KeyringLookup::Found(auth),
        Err(_) => KeyringLookup::Unavailable,
    }
}

#[cfg(not(target_os = "macos"))]
fn keychain_chatgpt_auth(_config: &Path) -> KeyringLookup {
    KeyringLookup::Unavailable
}

fn file_chatgpt_sign_in(config: &Path) -> Option<bool> {
    let path = config.parent()?.join("auth.json");
    let Some(text) = read_private_file(&path).ok()? else {
        return Some(false);
    };
    let auth: Value = serde_json::from_str(&text).ok()?;
    if !auth.is_object() {
        return None;
    }
    Some(has_chatgpt_tokens(&auth))
}

fn read_chatgpt_access_token_with_keychain(
    config: &Path,
    keychain_probe: impl FnOnce(&Path) -> KeyringLookup,
) -> Option<(String, Option<String>)> {
    use crate::codex_config::{codex_config_auth_store_mode, CodexAuthStoreMode};
    let text = read_private_file(config).ok()?.unwrap_or_default();
    let doc: DocumentMut = text.parse().ok()?;
    let secret_storage = secret_auth_storage_enabled(&doc);
    let mode = codex_config_auth_store_mode(&text);
    let file_tokens = || {
        let path = config.parent()?.join("auth.json");
        let text = read_private_file(&path).ok().flatten()?;
        let auth: Value = serde_json::from_str(&text).ok()?;
        chatgpt_tokens_from_auth(&auth)
    };
    let probe_keychain = || {
        if secret_storage {
            KeyringLookup::Unavailable
        } else {
            keychain_probe(config)
        }
    };
    match mode {
        CodexAuthStoreMode::File => file_tokens(),
        CodexAuthStoreMode::Keyring => match probe_keychain() {
            KeyringLookup::Found(auth) => chatgpt_tokens_from_auth(&auth),
            KeyringLookup::NotFound | KeyringLookup::Unavailable => None,
        },
        CodexAuthStoreMode::Auto => match probe_keychain() {
            KeyringLookup::Found(auth) => chatgpt_tokens_from_auth(&auth),
            KeyringLookup::NotFound | KeyringLookup::Unavailable => file_tokens(),
        },
        CodexAuthStoreMode::Ephemeral | CodexAuthStoreMode::Unknown => None,
    }
}

pub fn read_chatgpt_access_token(config: &Path) -> Option<(String, Option<String>)> {
    read_chatgpt_access_token_with_keychain(config, keychain_chatgpt_auth)
}

/// Unknown reads preserve the installed mode while Codex rotates its login file.
fn chatgpt_sign_in_with_keychain(
    config: &Path,
    doc: &DocumentMut,
    keychain_probe: impl FnOnce(&Path) -> KeyringLookup,
) -> Option<bool> {
    use crate::codex_config::{codex_config_auth_store_mode, CodexAuthStoreMode};
    if doc
        .get("forced_login_method")
        .and_then(|v| v.as_str())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("api"))
    {
        return Some(false);
    }
    let secret_storage = secret_auth_storage_enabled(doc);
    let probe_keychain = || {
        if secret_storage {
            KeyringLookup::Unavailable
        } else {
            keychain_probe(config)
        }
    };
    match codex_config_auth_store_mode(&doc.to_string()) {
        CodexAuthStoreMode::File => file_chatgpt_sign_in(config),
        CodexAuthStoreMode::Ephemeral => Some(false),
        CodexAuthStoreMode::Keyring => match probe_keychain() {
            KeyringLookup::Found(auth) => Some(has_chatgpt_tokens(&auth)),
            KeyringLookup::NotFound => Some(false),
            KeyringLookup::Unavailable => None,
        },
        CodexAuthStoreMode::Auto => match probe_keychain() {
            KeyringLookup::Found(auth) => Some(has_chatgpt_tokens(&auth)),
            KeyringLookup::NotFound => file_chatgpt_sign_in(config),
            KeyringLookup::Unavailable => match file_chatgpt_sign_in(config) {
                Some(true) => Some(true),
                // Keyring could not be inspected; avoid claiming logged-out while a keyring login may exist.
                Some(false) | None => None,
            },
        },
        CodexAuthStoreMode::Unknown => None,
    }
}

fn chatgpt_sign_in(config: &Path, doc: &DocumentMut) -> Option<bool> {
    chatgpt_sign_in_with_keychain(config, doc, keychain_chatgpt_auth)
}

pub fn chatgpt_sign_in_for_config(config: &Path) -> Option<bool> {
    let text = read_private_file(config).ok()?.unwrap_or_default();
    let doc: DocumentMut = text.parse().ok()?;
    chatgpt_sign_in(config, &doc)
}

fn openai_mode(doc: &toml::Value) -> bool {
    doc.get("model_provider")
        .and_then(toml::Value::as_str)
        .unwrap_or("openai")
        == "openai"
}

fn beside_sign_in(
    config: &Path,
    doc: &DocumentMut,
    old: Option<&Receipt>,
    native: bool,
    codex_used_up: bool,
) -> bool {
    if !native || codex_used_up {
        return false;
    }
    // A user's named provider remains standalone; an OpenAI mirror can join sign-in.
    let baseline = old
        .map(|r| r.original.as_deref().unwrap_or(""))
        .map(str::to_owned)
        .unwrap_or_else(|| doc.to_string());
    let Ok(baseline) = baseline.parse::<toml::Value>() else {
        return false;
    };
    let source = baseline
        .get("model_provider")
        .and_then(toml::Value::as_str)
        .unwrap_or("openai");
    let mirror = baseline
        .get("model_providers")
        .and_then(|providers| providers.get(source))
        .is_some_and(|provider| {
            provider.get("name").and_then(toml::Value::as_str) == Some("OpenAI")
                && provider
                    .get("requires_openai_auth")
                    .and_then(toml::Value::as_bool)
                    == Some(true)
                && provider.get("base_url").is_none_or(|url| {
                    url.as_str().is_some_and(|url| {
                        valid_native_url(url)
                            && Some(url) == doc.get("openai_base_url").and_then(|v| v.as_str())
                    })
                })
        });
    if !matches!(source, "openai" | PROVIDER) && !mirror {
        return false;
    }
    match chatgpt_sign_in(config, doc) {
        Some(signed_in) => signed_in,
        None => old
            .and_then(|r| r.installed.parse::<toml::Value>().ok())
            .is_some_and(|doc| openai_mode(&doc)),
    }
}

fn provider_table(
    base: &str,
    token: &str,
    keep_login: Option<bool>,
    previous: Option<&toml_edit::Item>,
) -> Result<toml_edit::Table, String> {
    let mut provider = toml_edit::Table::new();
    provider["name"] = toml_edit::value("VaryAI models and routing groups");
    provider["base_url"] = toml_edit::value(base);
    provider["wire_api"] = toml_edit::value("responses");
    if let Some(keep_login) = keep_login {
        provider["requires_openai_auth"] = toml_edit::value(keep_login);
    }
    provider["experimental_bearer_token"] = toml_edit::value(token);
    provider["supports_websockets"] = toml_edit::value(false);
    provider["supports_standalone_web_search"] = toml_edit::value(false);
    if let Some(capabilities) = previous.and_then(|table| table.get("capabilities")) {
        provider["capabilities"] = capabilities.clone();
    }
    if let Some(headers) = previous.and_then(|table| table.get("http_headers")) {
        if !headers.is_table_like() {
            return Err(CONFLICT.into());
        }
        provider["http_headers"] = headers.clone();
    } else {
        provider["http_headers"] = toml_edit::value(toml_edit::InlineTable::new());
    }
    provider["http_headers"]
        .as_table_like_mut()
        .ok_or(CONFLICT)?
        .insert("x-openai-actor-authorization", toml_edit::value(PROVIDER));
    Ok(provider)
}
/// Install through a no-clobber hard link. A concurrent editor's replacement wins.
/// Quarantined originals are retained on a conflict that prevents safe rollback.
fn replace_checked(
    path: &Path,
    expected: Option<&str>,
    replacement: Option<&str>,
) -> Result<(), String> {
    if read(path)?.as_deref() != expected {
        return Err(CONFLICT.into());
    }
    let parent = path.parent().ok_or(FAILED)?;
    fs::create_dir_all(parent).map_err(|_| FAILED)?;
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    let staged = parent.join(format!(".vary-routing-{suffix}.staged"));
    let held = parent.join(format!(".vary-routing-{suffix}.original"));
    if let Some(text) = replacement {
        crate::config::atomic_write_private(&staged, text.as_bytes()).map_err(|_| FAILED)?;
    }
    let result = (|| {
        if expected.is_some() {
            fs::rename(path, &held).map_err(|_| CONFLICT)?;
            if read(&held)?.as_deref() != expected {
                let _ = fs::hard_link(&held, path).map(|_| fs::remove_file(&held));
                return Err(CONFLICT.into());
            }
        }
        if replacement.is_some() {
            if fs::hard_link(&staged, path).is_err() {
                if expected.is_some() {
                    let _ = fs::hard_link(&held, path).map(|_| fs::remove_file(&held));
                }
                return Err(CONFLICT.into());
            }
        } else if path.exists() {
            return Err(CONFLICT.into());
        }
        if expected.is_some() {
            let _ = fs::remove_file(&held);
        }
        Ok(())
    })();
    if replacement.is_some() {
        let _ = fs::remove_file(&staged);
    }
    result
}
pub fn catalog(
    groups: &[RoutingGroup],
    efforts: &std::collections::HashMap<String, Vec<String>>,
    chosen: &str,
    images: &std::collections::HashMap<String, bool>,
) -> Result<Value, String> {
    let template: Value = serde_json::from_str(include_str!(
        "../../../../../varyai-agent-configs/src/resources/codex_native_responses_template.json"
    ))
    .map_err(|_| FAILED)?;
    let models = groups
        .iter()
        .enumerate()
        .map(|(index, group)| {
            let mut model = template.clone();
            model["slug"] = json!(group.alias());
            model["display_name"] = json!(format!("{} · routing group", group.name));
            model["description"] = model["display_name"].clone();
            model["priority"] = json!(index);
            // Never infer capability from an alias or a model-family name.
            super::context::Metadata::shared(std::iter::empty()).write(&mut model);
            model["input_modalities"] = if images.get(&group.id).copied().unwrap_or(false) {
                json!(["text", "image"])
            } else {
                json!(["text"])
            };
            model["supports_parallel_tool_calls"] = json!(false);
            super::effort::advertise(
                &mut model,
                if !group.levels.is_empty() {
                    &group.levels
                } else {
                    efforts
                        .get(&group.id)
                        .map(Vec::as_slice)
                        .unwrap_or_default()
                },
                chosen,
            );
            model
        })
        .collect::<Vec<_>>();
    Ok(json!({"models":models}))
}

pub(super) fn advertise_tool_search(model: &mut Value, session: &crate::proxy::intent::Session) {
    // Codex otherwise inlines every connected tool's full schema on every turn.
    // Converted routes implement client discovery as a callable function. Keep
    // unknown native Responses gateways conservative: they may reject that type.
    let mut targets = session.menu_targets().peekable();
    let supported = targets.peek().is_some()
        && targets.all(|target| {
            target.official
                || target.upstream.as_ref().is_some_and(|provider| {
                    crate::services::subscription_provider::binding(provider).is_none()
                        && matches!(
                            provider
                                .meta
                                .as_ref()
                                .and_then(|meta| meta.api_format.as_deref()),
                            Some(
                                "openai_chat"
                                    | "chat_completions"
                                    | "anthropic"
                                    | "anthropic_messages"
                                    | "gemini_native"
                            )
                        )
                })
        });
    model["supports_search_tool"] = json!(supported);
}

pub fn menu_catalog(menu: &crate::proxy::intent::Menu, chosen: &str) -> Result<Value, String> {
    let mut groups = menu
        .groups
        .values()
        .filter(|session| menu.models.is_empty() || menu.models.contains_key(&session.group.id))
        .map(|session| session.group.clone())
        .collect::<Vec<_>>();
    groups.sort_by_key(|group| {
        (
            menu.models
                .get(&group.id)
                .map_or(usize::MAX, |entry| entry.order),
            group.id.clone(),
        )
    });
    let efforts = menu
        .groups
        .values()
        .map(|session| (session.group.id.clone(), session.offered_levels()))
        .collect();
    let images = menu
        .groups
        .values()
        .map(|session| {
            (
                session.group.id.clone(),
                session
                    .menu_targets()
                    .any(|target| target.effort.images != Some(false)),
            )
        })
        .collect();
    let mut projection = catalog(&groups, &efforts, chosen, &images)?;
    if let Some(models) = projection["models"].as_array_mut() {
        for (model, group) in models.iter_mut().zip(&groups) {
            if let Some(session) = menu.groups.values().find(|s| s.group.id == group.id) {
                super::speed::advertise(model, &session.service_tiers());
                if chosen.is_empty() {
                    super::effort::advertise(
                        model,
                        &session.offered_levels(),
                        session.default_reasoning_level().as_deref().unwrap_or(""),
                    );
                }
                let metadata = super::context::Metadata::for_session(session);
                let typed = super::context::Metadata::session_typed_window(session);
                let vendor =
                    !session.targets.is_empty() && session.targets.iter().all(|t| t.official);
                metadata.publish(&menu.context_settings, typed, vendor, model);
                advertise_tool_search(model, session);
            }
            if let Some(entry) = menu.models.get(&group.id) {
                model["slug"] = json!(entry.alias);
                model["display_name"] = json!(entry.label);
                model["description"] = json!(entry.description);
            }
        }
    }
    Ok(projection)
}
impl Manager {
    pub fn new(config: PathBuf, receipt: PathBuf, runtime: Arc<Runtime>) -> Self {
        Self {
            config,
            receipt,
            runtime,
        }
    }
    fn load(&self) -> Result<Option<Receipt>, String> {
        let Some(text) = read(&self.receipt)? else {
            return Ok(None);
        };
        let receipt: Receipt = serde_json::from_str(&text).map_err(|_| FAILED)?;
        if !matches!(receipt.version, 1 | 2) || receipt.config != self.config {
            return Err(CONFLICT.into());
        }
        Ok(Some(receipt))
    }
    fn connection_identity(&self) -> Result<Option<ConnectionIdentity>, String> {
        let Some(text) = read(&self.receipt.with_extension("identity.json"))? else {
            return Ok(None);
        };
        let identity: ConnectionIdentity = serde_json::from_str(&text).map_err(|_| FAILED)?;
        if identity.config != self.config
            || identity
                .token
                .as_deref()
                .is_some_and(|token| !valid_local_token(token))
            || identity.model_map.len() > 16384
            || identity.catalogs.len() > 64
            || identity
                .catalogs
                .iter()
                .any(|path| !self.owns_catalog_path(path))
        {
            return Err(CONFLICT.into());
        }
        Ok(Some(identity))
    }
    fn owns_catalog_path(&self, path: &Path) -> bool {
        path.parent() == self.receipt.parent()
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.starts_with("vary-routing-catalog-") && name.ends_with(".json")
                })
    }
    fn save_identity(&self, identity: &ConnectionIdentity) -> Result<(), String> {
        crate::config::atomic_write_private(
            &self.receipt.with_extension("identity.json"),
            &serde_json::to_vec(identity).map_err(|_| FAILED)?,
        )
        .map_err(|_| FAILED.into())
    }
    fn remember_connection_identity(&self, receipt: &Receipt) -> Result<bool, String> {
        let token = receipt.local_token()?;
        if token.is_none() && !receipt.credential_revoked {
            return Ok(false);
        }
        let identity = ConnectionIdentity {
            config: self.config.clone(),
            token,
            model_map: receipt.model_map.clone(),
            catalogs: receipt
                .catalogs
                .iter()
                .filter(|path| self.owns_catalog_path(path))
                .cloned()
                .collect(),
        };
        self.save_identity(&identity)?;
        Ok(true)
    }
    pub fn status(&self) -> Result<Status, String> {
        let receipt = self.load()?;
        let live = self.runtime.menu_active();
        let current = read(&self.config)?;
        let configuration_issue = health::configuration_issue(&self.config, current.as_deref())?;
        let orphan = if receipt.is_none() {
            orphan_state(current.as_deref())?
        } else {
            (false, false)
        };
        let owned = receipt.as_ref().is_some_and(|r| {
            current
                .as_ref()
                .is_some_and(|s| projection_owned(s, &r.installed))
        });
        let enabled = live && owned && configuration_issue.is_none();
        Ok(Status {
            native_compatibility: self.runtime.native.status().into(),
            configuration_issue,
            enabled,
            configuration_owned: owned,
            provider_enabled: false,
            omitted_entries: self
                .runtime
                .menu_snapshot()?
                .map_or(0, |m| m.omitted_entries),
            recovery_pending: receipt.is_some() && !enabled
                || orphan.0
                || configuration_issue.is_some(),
            orphaned_config: orphan.0,
            orphan_cleanup_available: orphan.1 && !live,
            group_ids: receipt.map(|r| r.group_ids).unwrap_or_default(),
        })
    }
    pub fn active_or_pending(&self) -> bool {
        self.receipt.exists()
    }
    pub fn cleanup_orphan(&self, consent: bool) -> Result<(), String> {
        if !consent {
            return Err("intentRouting.invalid".into());
        }
        if self.runtime.menu_active() || self.load()?.is_some() {
            return Err(CONFLICT.into());
        }
        let current = read(&self.config)?.ok_or(CONFLICT)?;
        if !orphan_state(Some(&current))?.1 {
            return Err(CONFLICT.into());
        }
        let mut doc: DocumentMut = current.parse().map_err(|_| CONFLICT)?;
        doc.get_mut("model_providers")
            .and_then(|v| v.as_table_like_mut())
            .ok_or(CONFLICT)?
            .remove(PROVIDER);
        // With no receipt, keep a private full backup and touch only an inactive
        // recognized provider table. Never guess the original model or account.
        self.backup_orphan(&current)?;
        if self.receipt.exists() {
            return Err(CONFLICT.into());
        }
        replace_checked(&self.config, Some(&current), Some(&doc.to_string()))
    }
    fn backup_orphan(&self, current: &str) -> Result<(), String> {
        let backup = self.receipt.parent().ok_or(FAILED)?.join(format!(
            "vary-routing-orphan-backup-{}.toml",
            uuid::Uuid::new_v4().simple()
        ));
        crate::config::atomic_write_private(&backup, current.as_bytes()).map_err(|_| FAILED.into())
    }
    pub fn history_model_map(&self) -> Result<BTreeMap<String, String>, String> {
        if let Some(receipt) = self.load()? {
            return Ok(receipt.model_map);
        }
        Ok(self
            .connection_identity()?
            .map(|identity| identity.model_map)
            .unwrap_or_default())
    }

    /// Recognize saved shared selectors only through retained ownership metadata.
    pub fn profile_model(&self, wire: &str) -> Result<Option<String>, String> {
        if let Some(receipt) = self.load()? {
            if let Some(model) = receipt.model_map.get(wire) {
                return Ok(Some(model.clone()));
            }
            if receipt.model_aliases.iter().any(|model| model == wire) {
                return Ok(Some(wire.into()));
            }
        }
        let Some(identity) = self.connection_identity()? else {
            return Ok(None);
        };
        Ok(identity.model_map.get(wire).cloned().or_else(|| {
            identity
                .model_map
                .values()
                .any(|model| model == wire)
                .then(|| wire.into())
        }))
    }

    /// Local undo snapshots include ownership metadata; profiles store only selectors.
    pub fn profile_paths(&self) -> Result<Vec<PathBuf>, String> {
        let mut paths = vec![
            self.config.clone(),
            self.receipt.clone(),
            self.receipt.with_extension("identity.json"),
        ];
        if let Some(receipt) = self.load()? {
            paths.extend(
                receipt
                    .catalogs
                    .into_iter()
                    .filter(|path| self.owns_catalog_path(path)),
            );
        }
        Ok(paths)
    }

    pub fn config_path(&self) -> &Path {
        &self.config
    }
    pub fn config_snapshot(&self) -> Result<Option<String>, String> {
        read(&self.config)
    }
    pub fn selected_model(&self) -> Result<Option<String>, String> {
        let Some(text) = read(&self.config)? else {
            return Ok(None);
        };
        let doc: toml::Value = text.parse().map_err(|_| FAILED)?;
        let Some(receipt) = self.load()? else {
            return Ok(None);
        };
        Ok(doc
            .get("model")
            .and_then(toml::Value::as_str)
            .filter(|alias| {
                receipt.model_aliases.iter().any(|id| id == alias)
                    || aliases::selected(&receipt.model_aliases, &receipt.model_map, alias)
                        .is_some()
            })
            .map(|alias| {
                receipt
                    .model_map
                    .get(alias)
                    .cloned()
                    .unwrap_or_else(|| alias.to_owned())
            }))
    }
    pub fn native_owned_url(&self) -> Result<Option<String>, String> {
        let Some(receipt) = self.load()? else {
            return Ok(None);
        };
        let Some(native) = receipt.native_ownership() else {
            return Ok(None);
        };
        let Some(current) = read(&self.config)? else {
            return Ok(None);
        };
        let doc: toml::Value = current.parse().map_err(|_| FAILED)?;
        Ok(native
            .installed
            .as_ref()
            .filter(|url| {
                doc.get("openai_base_url").and_then(toml::Value::as_str) == Some(url.as_str())
            })
            .cloned())
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn activate_menu(
        &self,
        menu: Arc<crate::proxy::intent::Menu>,
        base: &str,
    ) -> Result<(), String> {
        self.activate_menu_with_native(menu, base, None, false)
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn activate_menu_with_native(
        &self,
        menu: Arc<crate::proxy::intent::Menu>,
        base: &str,
        native_url: Option<&str>,
        reconnect: bool,
    ) -> Result<(), String> {
        self.activate_menu_with_selection(menu, base, native_url, reconnect, None)
    }
    pub fn activate_menu_with_selection(
        &self,
        menu: impl Into<crate::proxy::intent::PublishedMenu>,
        base: &str,
        native_url: Option<&str>,
        reconnect: bool,
        selected: Option<&str>,
    ) -> Result<(), String> {
        self.activate_menu_with_intent(
            menu.into(),
            base,
            native_url,
            if reconnect {
                ApplyIntent::Connect
            } else {
                ApplyIntent::Refresh
            },
            selected,
        )
    }

    pub fn reapply_menu_with_selection(
        &self,
        menu: impl Into<crate::proxy::intent::PublishedMenu>,
        base: &str,
        native_url: Option<&str>,
        selected: Option<&str>,
    ) -> Result<(), String> {
        self.activate_menu_with_intent(
            menu.into(),
            base,
            native_url,
            ApplyIntent::Reapply,
            selected,
        )
    }

    fn activate_menu_with_intent(
        &self,
        mut menu: crate::proxy::intent::PublishedMenu,
        base: &str,
        native_url: Option<&str>,
        intent: ApplyIntent,
        selected: Option<&str>,
    ) -> Result<(), String> {
        if selected.is_some_and(|alias| !menu.groups.contains_key(alias)) {
            return Err("agentConnections.noModels".into());
        }
        // A saved identity authorizes nothing by itself. Only explicit activation
        // or saved connection intent can publish this credential into a fresh runtime.
        if !self.runtime.menu_active() {
            // The private write-ahead receipt survives a crash before normal shutdown.
            // Never adopt a credential from the live (potentially edited) TOML.
            let saved = match self.load()? {
                Some(receipt) => receipt.local_token()?,
                None => self
                    .connection_identity()?
                    .and_then(|identity| identity.token),
            };
            if intent == ApplyIntent::Refresh
                && self.runtime.menu_refresh_pending()
                && !saved
                    .as_deref()
                    .is_some_and(|key| self.runtime.pending_menu_matches(key))
            {
                return Err(CONFLICT.into());
            }
            if let Some(token) = saved {
                Arc::make_mut(&mut menu.menu).token = token;
            }
        }
        let mut groups = menu
            .groups
            .values()
            .map(|session| session.group.clone())
            .collect::<Vec<_>>();
        groups.sort_by_key(|group| {
            (
                menu.models
                    .get(&group.id)
                    .map_or(usize::MAX, |entry| entry.order),
                group.id.clone(),
            )
        });
        let token = menu.token.clone();
        self.publish_projection(
            &groups,
            (&token, Some(menu)),
            base,
            native_url,
            intent,
            selected,
        )
    }
    #[cfg(test)]
    pub fn write_projection(
        &self,
        groups: &[RoutingGroup],
        token: &str,
        base: &str,
    ) -> Result<(), String> {
        self.write_projection_with_native(groups, token, base, None)
    }
    #[cfg(test)]
    pub fn write_projection_with_native(
        &self,
        groups: &[RoutingGroup],
        token: &str,
        base: &str,
        native_url: Option<&str>,
    ) -> Result<(), String> {
        self.write_projection_inner(groups, token, base, native_url, false, None)
    }
    #[cfg(test)]
    fn write_projection_inner(
        &self,
        groups: &[RoutingGroup],
        token: &str,
        base: &str,
        native_url: Option<&str>,
        reconnect: bool,
        selected: Option<&str>,
    ) -> Result<(), String> {
        self.write_projection_for_intent(
            groups,
            token,
            base,
            native_url,
            if reconnect {
                ApplyIntent::Connect
            } else {
                ApplyIntent::Refresh
            },
            selected,
        )
    }

    #[cfg(test)]
    fn write_projection_for_intent(
        &self,
        groups: &[RoutingGroup],
        token: &str,
        base: &str,
        native_url: Option<&str>,
        intent: ApplyIntent,
        selected: Option<&str>,
    ) -> Result<(), String> {
        let menu = self
            .runtime
            .menu_publication()?
            .filter(|m| m.token == token);
        self.publish_projection(groups, (token, menu), base, native_url, intent, selected)
    }

    fn publish_projection(
        &self,
        groups: &[RoutingGroup],
        (token, menu): (&str, Option<crate::proxy::intent::PublishedMenu>),
        base: &str,
        native_url: Option<&str>,
        intent: ApplyIntent,
        selected: Option<&str>,
    ) -> Result<(), String> {
        if native_url.is_some_and(|url| !valid_native_url(url)) {
            return Err("intentRouting.invalid".into());
        }
        if groups.is_empty() {
            return Err("intentRouting.invalid".into());
        }
        for group in groups {
            group.validate()?;
        }
        let current = read(&self.config)?;
        let mut old = self.load()?;
        if intent == ApplyIntent::Refresh && self.runtime.menu_refresh_pending() && old.is_none() {
            return Err(CONFLICT.into());
        }
        let mut baseline = current.clone();
        let mut superseded = None;
        if let Some(receipt) = &old {
            if !current
                .as_ref()
                .is_some_and(|s| projection_owned(s, &receipt.installed))
            {
                if intent == ApplyIntent::Refresh {
                    return Err(CONFLICT.into());
                }
                // Explicit connection adopts external edits as the next baseline.
                // Archive the old recovery record; do not move busy histories as
                // a prerequisite for updating the connection's configuration.
                baseline = restore_text(current.as_deref(), receipt)?;
                superseded = old.take();
            }
        }
        let mut doc: DocumentMut = baseline
            .as_deref()
            .unwrap_or("")
            .parse()
            .map_err(|_| FAILED)?;
        let orphan = old.is_none() && orphan_state(current.as_deref())?.0;
        if orphan && intent == ApplyIntent::Refresh {
            return Err(CONFLICT.into());
        }
        let previous_native = old
            .as_ref()
            .and_then(Receipt::native_ownership)
            .filter(|native| {
                doc.get("openai_base_url").and_then(|value| value.as_str())
                    == native.installed.as_deref()
            });
        let native = if let Some(url) = native_url {
            let replaced_url = if previous_native.is_none() {
                match doc.get("openai_base_url") {
                    Some(value) if intent != ApplyIntent::Refresh => Some(
                        value
                            .as_str()
                            .ok_or("intentRouting.nativeConflict")?
                            .to_owned(),
                    ),
                    Some(_) => return Err("intentRouting.nativeConflict".into()),
                    None => None,
                }
            } else {
                previous_native.and_then(|native| native.replaced_url.clone())
            };
            let ownership = NativeOwnership {
                replaced_url,
                acquisition_baseline: Some(
                    previous_native
                        .and_then(|native| native.acquisition_baseline.clone())
                        .unwrap_or_else(|| baseline.clone().unwrap_or_default()),
                ),
                installed: Some(url.into()),
                previous_owned: previous_native.and_then(|native| native.installed.clone()),
            };
            doc["openai_base_url"] = toml_edit::value(url);
            Some(ownership)
        } else {
            // Menu-only refresh neither acquires a URL nor relinquishes a still-owned one.
            previous_native.cloned()
        };
        let chosen = doc
            .get("model_reasoning_effort")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let mut projection = if let Some(menu) = &menu {
            let mut ids = groups.iter().map(|group| &group.id).collect::<Vec<_>>();
            ids.sort();
            let mut menu_ids = menu
                .groups
                .values()
                .map(|session| &session.group.id)
                .collect::<Vec<_>>();
            menu_ids.sort();
            if ids != menu_ids {
                return Err(CONFLICT.into());
            }
            menu_catalog(menu, chosen)?
        } else {
            catalog(groups, &Default::default(), chosen, &Default::default())?
        };
        let identity = self.connection_identity()?;
        let mut model_map = old
            .as_ref()
            .or(superseded.as_ref())
            .map(|receipt| receipt.model_map.clone())
            .or_else(|| identity.as_ref().map(|identity| identity.model_map.clone()))
            .unwrap_or_default();
        let aliases = aliases::project_menu(&mut projection, &mut model_map, menu.as_deref())?;
        let first_alias = aliases.first().ok_or("agentConnections.noModels")?;
        let catalog_text = serde_json::to_string_pretty(&projection).map_err(|_| FAILED)?;
        if let Some(receipt) = &superseded {
            let backup = self.receipt.parent().ok_or(FAILED)?.join(format!(
                "codex-reapply-recovery-{}.json",
                uuid::Uuid::new_v4().simple()
            ));
            crate::config::atomic_write_private(
                &backup,
                &serde_json::to_vec(receipt).map_err(|_| FAILED)?,
            )
            .map_err(|_| FAILED)?;
        }
        if orphan {
            // Explicit reconnect replaces the reserved section, not the restored baseline.
            // Background refresh must never acquire receiptless configuration.
            self.backup_orphan(current.as_deref().ok_or(CONFLICT)?)?;
        }
        let mut catalogs = old
            .as_ref()
            .map(|r| r.catalogs.clone())
            .or_else(|| identity.map(|identity| identity.catalogs))
            .unwrap_or_default();
        // Reuse our latest catalog across changes and reconnects. Historical
        // paths remain available to older clients without imposing a usage limit.
        let reusable = catalogs
            .iter()
            .rev()
            .find(|path| self.owns_catalog_path(path));
        let new_catalog = reusable.is_none();
        let catalog_path = match reusable {
            Some(path) => path.clone(),
            None => self.receipt.parent().ok_or(FAILED)?.join(format!(
                "vary-routing-catalog-{}.json",
                uuid::Uuid::new_v4().simple()
            )),
        };
        let previous_catalog = read(&catalog_path)?;
        let catalog_changed = previous_catalog.as_deref() != Some(catalog_text.as_str());
        self.runtime.native.set_codex_config_path(&self.config);
        let codex_used_up = self.runtime.native.codex_used_up();
        let native_mode = beside_sign_in(
            &self.config,
            &doc,
            old.as_ref(),
            native.is_some(),
            codex_used_up,
        );
        let current_model = doc.get("model").and_then(|v| v.as_str()).unwrap_or("");
        let keep_native_model = native_mode
            && !current_model.is_empty()
            && !model_map.contains_key(current_model)
            && !["vary-auto/", "vary-provider/", "auto/"]
                .iter()
                .any(|prefix| current_model.starts_with(prefix));
        if let Some(selected) = selected {
            let selected = aliases::selected(&aliases, &model_map, selected)
                .ok_or("agentConnections.noModels")?;
            doc["model"] = toml_edit::value(selected);
        } else if !keep_native_model {
            let canonical = model_map
                .get(current_model)
                .map(String::as_str)
                .unwrap_or(current_model);
            let stand_in = menu.as_ref().and_then(|m| m.stand_in_direct(canonical));
            let default = aliases::selected(&aliases, &model_map, current_model)
                .or_else(|| stand_in.and_then(|id| aliases::selected(&aliases, &model_map, id)))
                .or_else(|| {
                    menu.as_ref()
                        .and_then(|m| m.default_model.as_ref())
                        .and_then(|id| aliases::selected(&aliases, &model_map, id))
                })
                .unwrap_or(first_alias);
            doc["model"] = toml_edit::value(default);
        }
        let keep_login = requires_openai_auth(&self.config, &doc, codex_used_up);
        if native_mode {
            doc.as_table_mut().remove("model_provider");
            doc.as_table_mut().remove("model_catalog_json");
            if let Some(old) = &old {
                let previous: DocumentMut = old.installed.parse().map_err(|_| FAILED)?;
                if doc.get("web_search").and_then(|value| value.as_str())
                    == previous.get("web_search").and_then(|value| value.as_str())
                {
                    let original: DocumentMut = old
                        .original
                        .as_deref()
                        .unwrap_or("")
                        .parse()
                        .map_err(|_| FAILED)?;
                    if let Some(value) = original.get("web_search") {
                        doc["web_search"] = value.clone();
                    } else {
                        doc.as_table_mut().remove("web_search");
                    }
                }
            }
        } else {
            doc["model_provider"] = toml_edit::value(PROVIDER);
            doc["model_catalog_json"] = toml_edit::value(catalog_path.to_string_lossy().as_ref());
            doc["web_search"] = toml_edit::value("disabled");
        }
        // Keep account discovery alive; the local bearer token still owns request authentication.
        let provider = provider_table(
            base,
            token,
            keep_login,
            doc.get("model_providers")
                .and_then(|providers| providers.get(PROVIDER)),
        )?;
        if doc.get("model_providers").is_none() {
            doc["model_providers"] = toml_edit::Item::Table(toml_edit::Table::new());
        }
        let table = doc["model_providers"].as_table_like_mut().ok_or(CONFLICT)?;
        table.insert(PROVIDER, toml_edit::Item::Table(provider));
        if new_catalog {
            catalogs.push(catalog_path.clone());
        }
        let mut receipt = Receipt {
            version: 2,
            config: self.config.clone(),
            original: old
                .as_ref()
                .map(|r| r.original.clone())
                .unwrap_or_else(|| baseline.clone()),
            installed: doc.to_string(),
            previous: old.as_ref().map(|r| r.installed.clone()),
            group_ids: groups
                .iter()
                .filter(|g| {
                    menu.as_ref()
                        .and_then(|m| m.models.get(&g.id))
                        .is_none_or(|entry| !entry.alias.starts_with("vary-provider/"))
                })
                .map(|g| g.id.clone())
                .collect(),
            catalogs,
            previous_group_ids: old
                .as_ref()
                .map(|r| r.group_ids.clone())
                .unwrap_or_default(),
            model_aliases: aliases,
            previous_model_aliases: old
                .as_ref()
                .map(|r| r.model_aliases.clone())
                .unwrap_or_default(),
            model_map,
            native,
            pre_write: Some(ConfigSnapshot {
                text: current.clone(),
            }),
            thread_recovery_id: old.as_ref().and_then(|r| r.thread_recovery_id.clone()),
            thread_sync_pending: false,
            thread_restore_pending: false,
            credential_revoked: false,
        };
        catalog_file::publish(
            &catalog_path,
            previous_catalog.as_deref(),
            &catalog_text,
            || {
                crate::config::atomic_write_private(
                    &self.receipt,
                    &serde_json::to_vec(&receipt).map_err(|_| FAILED)?,
                )
                .map_err(|_| FAILED)?;
                replace_checked(&self.config, current.as_deref(), Some(&receipt.installed))
            },
        )?;
        let cache_changed = intent != ApplyIntent::Refresh
            || catalog_changed
            || current
                .as_deref()
                .is_none_or(|current| !projection_owned(current, &receipt.installed));
        if cache_changed
            && matches!(
                health::configuration_issue(&self.config, Some(&receipt.installed)),
                Ok(None)
            )
        {
            model_cache::expire(&self.config);
        }
        self.reconcile_thread_receipt(&mut receipt, false)?;
        // Do not briefly expose a candidate while ownership or disk writes can still fail.
        if let Some(menu) = menu {
            self.runtime
                .native
                .publish_menu(menu.clone(), projection, receipt.model_map)
                .map_err(|_| FAILED)?;
            self.runtime.set_menu(menu)?;
        }
        Ok(())
    }
    pub fn disconnect(&self) -> Result<(), String> {
        self.runtime.clear_menu();
        if self.load()?.is_some() {
            return self.restore_inner(true);
        }
        if let Some(mut identity) = self.connection_identity()? {
            identity.token = None;
            self.save_identity(&identity)?;
        }
        if self.thread_sync_pending() {
            return Ok(());
        }
        let Some(current) = read(&self.config)? else {
            return Ok(());
        };
        let Some(disconnected) =
            disconnect_orphan_text(&current, self.receipt.parent().ok_or(FAILED)?)?
        else {
            return Ok(());
        };
        // An explicit disconnect can remove recognized routing fields without
        // inventing the lost baseline. Background recovery never takes this path.
        self.backup_orphan(&current)?;
        if self.receipt.exists() {
            return Err(CONFLICT.into());
        }
        replace_checked(&self.config, Some(&current), Some(&disconnected))?;
        model_cache::expire(&self.config);
        Ok(())
    }
    pub fn restore(&self) -> Result<(), String> {
        self.restore_inner(false)
    }
    fn restore_inner(&self, explicit_disconnect: bool) -> Result<(), String> {
        // Revoke before fallible recovery, including missing or unreadable receipts.
        self.runtime.native.reset_status();
        let Some(mut receipt) = self.load()? else {
            self.runtime.clear_menu();
            return Ok(());
        };
        let current = read(&self.config)?;
        let cache_owned = current.as_deref().is_some_and(|current| {
            projection_owned(current, &receipt.installed)
                && matches!(
                    health::configuration_issue(&self.config, Some(current)),
                    Ok(None)
                )
        });
        let restored = restore_text(current.as_deref(), &receipt)?;
        self.reconcile_thread_receipt(&mut receipt, true)?;
        let current_provider = current
            .as_deref()
            .and_then(|text| text.parse::<DocumentMut>().ok())
            .and_then(|doc| doc.get("model_providers")?.get(PROVIDER).cloned());
        let restored = if receipt.thread_sync_pending || current_provider.is_some() {
            // Keep the definition for historical chats, including deferred migrations.
            // A preexisting definition restored above remains the user's baseline.
            let mut doc: DocumentMut = restored
                .as_deref()
                .unwrap_or("")
                .parse()
                .map_err(|_| FAILED)?;
            let installed: DocumentMut = receipt.installed.parse().map_err(|_| FAILED)?;
            let provider = current_provider.or_else(|| {
                installed
                    .get("model_providers")
                    .and_then(|v| v.get(PROVIDER))
                    .cloned()
            });
            if let Some(provider) = provider {
                if doc.get("model_providers").is_none() {
                    doc["model_providers"] = toml_edit::table();
                }
                let table = doc["model_providers"].as_table_like_mut().ok_or(CONFLICT)?;
                if table.get(PROVIDER).is_none() {
                    table.insert(PROVIDER, provider);
                }
            }
            Some(doc.to_string())
        } else {
            restored
        };
        // Validate the complete explicit-disconnect result before replacing the
        // live document or deleting the receipt. A rejected baseline must not
        // turn a recoverable connection into a receiptless orphan.
        let detached =
            if explicit_disconnect && !receipt.thread_sync_pending && !self.thread_sync_pending() {
                restored
                    .as_deref()
                    .map(|text| disconnect_orphan_text(text, self.receipt.parent().ok_or(FAILED)?))
                    .transpose()?
                    .flatten()
            } else {
                None
            };
        let restored = if let Some(detached) = detached {
            if let Some(baseline) = restored.as_deref() {
                self.backup_orphan(baseline)?;
            }
            Some(detached)
        } else {
            restored
        };
        replace_checked(&self.config, current.as_deref(), restored.as_deref())?;
        if cache_owned {
            model_cache::expire(&self.config);
        }
        self.runtime.clear_menu();
        // Preserve aliases and catalog paths, but never revive a disconnected key
        // when a deferred history repair later runs the normal restore path.
        if explicit_disconnect {
            receipt.credential_revoked = true;
            self.save_thread_receipt(&receipt)?;
        }
        let retained_identity = self.remember_connection_identity(&receipt)?;
        if receipt.thread_sync_pending {
            return Ok(());
        }
        fs::remove_file(&self.receipt).map_err(|_| FAILED)?;
        for path in receipt.catalogs {
            if !retained_identity && self.owns_catalog_path(&path) {
                let _ = fs::remove_file(path);
            }
        }
        Ok(())
    }
}

fn recognized_orphan_provider(table: &toml::map::Map<String, toml::Value>) -> bool {
    menu_provider_signature(table, "/intent/v1")
}

fn menu_provider_field(key: &str) -> bool {
    matches!(
        key,
        "name"
            | "wire_api"
            | "requires_openai_auth"
            | "supports_websockets"
            | "supports_standalone_web_search"
            | "experimental_bearer_token"
            | "base_url"
            | "http_headers"
    )
}

fn disconnectable_provider(table: &toml::map::Map<String, toml::Value>) -> bool {
    // Explicit disconnect retains the entire table for historical chats. Extra
    // fields do not invalidate its known identity or authorize changing them.
    let identity = table
        .iter()
        .filter(|(key, _)| menu_provider_field(key))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    recognized_orphan_provider(&identity)
}

fn menu_provider_signature(table: &toml::map::Map<String, toml::Value>, path: &str) -> bool {
    table.keys().all(|key| menu_provider_field(key))
        && matches!(
            table.get("name").and_then(toml::Value::as_str),
            Some("VaryAI models and routing groups" | "VaryAI routing groups")
        )
        && table.get("wire_api").and_then(toml::Value::as_str) == Some("responses")
        && table
            .get("requires_openai_auth")
            .is_none_or(|value| value.as_bool().is_some())
        && ["supports_websockets", "supports_standalone_web_search"]
            .iter()
            .all(|key| {
                table
                    .get(*key)
                    .is_none_or(|value| value.as_bool() == Some(false))
            })
        && table.get("http_headers").is_none_or(|value| {
            value.as_table().is_some_and(|headers| {
                headers.len() == 1
                    && headers
                        .get("x-openai-actor-authorization")
                        .and_then(toml::Value::as_str)
                        == Some(PROVIDER)
            })
        })
        && table
            .get("experimental_bearer_token")
            .and_then(toml::Value::as_str)
            .is_some_and(|token| {
                token.len() >= 16
                    && token.len() <= 256
                    && token
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            })
        && table
            .get("base_url")
            .and_then(toml::Value::as_str)
            .and_then(|url| url::Url::parse(url).ok())
            .is_some_and(|url| {
                url.scheme() == "http"
                    && url.username().is_empty()
                    && url.password().is_none()
                    && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
                    && url.port().is_some()
                    && url.path() == path
                    && url.query().is_none()
                    && url.fragment().is_none()
            })
}

/// Another gateway can retain and redirect this provider for historical chats.
/// Matching origins alone never establish that its native route belongs to VaryAI.
fn foreign_native_projection(doc: &toml::Value) -> bool {
    if references_projection(doc) {
        return false;
    }
    let Some(providers) = doc.get("model_providers").and_then(toml::Value::as_table) else {
        return false;
    };
    let Some(retained) = providers.get(PROVIDER).and_then(toml::Value::as_table) else {
        return false;
    };
    if !menu_provider_signature(retained, "/v1") {
        return false;
    }
    let profile = match doc.get("profile") {
        Some(name) => {
            let Some(profile) = name
                .as_str()
                .and_then(|name| doc.get("profiles")?.get(name))
                .and_then(toml::Value::as_table)
            else {
                return false;
            };
            Some(profile)
        }
        None => None,
    };
    let Some(selected) = profile
        .and_then(|profile| profile.get("model_provider"))
        .or_else(|| doc.get("model_provider"))
        .and_then(toml::Value::as_str)
    else {
        return false;
    };
    if matches!(selected, PROVIDER | "openai") {
        return false;
    }
    let Some(external) = providers.get(selected).and_then(toml::Value::as_table) else {
        return false;
    };
    let local_menu = |raw: Option<&str>| -> Option<url::Url> {
        let parsed = url::Url::parse(raw?).ok()?;
        (parsed.scheme() == "http"
            && parsed.username().is_empty()
            && parsed.password().is_none()
            && matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
            && parsed.port().is_some_and(|port| port != 0)
            && parsed.path() == "/v1"
            && parsed.query().is_none()
            && parsed.fragment().is_none())
        .then_some(parsed)
    };
    let Some(retained) = local_menu(retained.get("base_url").and_then(toml::Value::as_str)) else {
        return false;
    };
    let Some(external) = local_menu(external.get("base_url").and_then(toml::Value::as_str)) else {
        return false;
    };
    let Some(native) = doc
        .get("openai_base_url")
        .and_then(toml::Value::as_str)
        .filter(|value| valid_native_url(value))
        .and_then(|value| url::Url::parse(value).ok())
    else {
        return false;
    };
    native.port().is_some_and(|port| port != 0)
        && retained.origin() == external.origin()
        && external.origin() == native.origin()
}

fn disconnect_orphan_fields(table: &mut dyn toml_edit::TableLike, catalog_root: &Path) {
    let catalog_path = table
        .get("model_catalog_json")
        .and_then(|v| v.as_str())
        .map(PathBuf::from)
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| {
                    name.strip_prefix("vary-routing-catalog-")?
                        .strip_suffix(".json")
                })
                .is_some_and(|id| id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
        });
    // Only the private generated catalog can prove ownership of a readable name
    // after the receipt is lost. External catalogs and unrelated names stay intact.
    let published_model = catalog_path
        .as_ref()
        .filter(|path| path.parent() == Some(catalog_root))
        .and_then(|path| read(path).ok().flatten())
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .is_some_and(|catalog| {
            catalog["models"].as_array().is_some_and(|models| {
                let selected = table.get("model").and_then(|v| v.as_str());
                selected.is_some()
                    && models
                        .iter()
                        .any(|model| model["slug"].as_str() == selected)
            })
        });
    if table.get("model_provider").and_then(|v| v.as_str()) == Some(PROVIDER) {
        table.remove("model_provider");
    }
    if table
        .get("model")
        .and_then(|v| v.as_str())
        .is_some_and(|model| {
            published_model
                || ["vary-auto/", "vary-provider/", "auto/"]
                    .iter()
                    .any(|prefix| model.starts_with(prefix))
        })
    {
        table.remove("model");
    }
    if catalog_path.is_some() {
        table.remove("model_catalog_json");
    }
}

fn disconnect_orphan_text(current: &str, catalog_root: &Path) -> Result<Option<String>, String> {
    let value: toml::Value = current.parse().map_err(|_| CONFLICT)?;
    if foreign_native_projection(&value) {
        return Ok(None);
    }
    let top_routed = value.get("model_provider").and_then(toml::Value::as_str) == Some(PROVIDER);
    let profile = value.get("profile").and_then(toml::Value::as_str);
    let profile_routed = profile
        .and_then(|name| value.get("profiles")?.get(name)?.get("model_provider"))
        .and_then(toml::Value::as_str)
        == Some(PROVIDER);
    let provider = value
        .get("model_providers")
        .and_then(|providers| providers.get(PROVIDER))
        .and_then(toml::Value::as_table);
    let native_routed = value
        .get("openai_base_url")
        .and_then(toml::Value::as_str)
        .filter(|url| valid_native_url(url))
        .and_then(|url| url::Url::parse(url).ok())
        .zip(
            provider
                .and_then(|provider| provider.get("base_url"))
                .and_then(toml::Value::as_str)
                .and_then(|url| url::Url::parse(url).ok()),
        )
        .is_some_and(|(native, menu)| native.origin() == menu.origin());
    if !provider.is_some_and(disconnectable_provider) {
        return if top_routed || profile_routed || native_routed {
            Err(CONFLICT.into())
        } else {
            Ok(None)
        };
    }
    let mut doc: DocumentMut = current.parse().map_err(|_| CONFLICT)?;
    if top_routed || native_routed {
        disconnect_orphan_fields(doc.as_table_mut(), catalog_root);
    }
    if profile_routed || (top_routed && profile.is_some()) {
        if let Some(table) = profile
            .and_then(|name| doc.get_mut("profiles")?.get_mut(name))
            .and_then(toml_edit::Item::as_table_like_mut)
        {
            let provider = table.get("model_provider").and_then(|v| v.as_str());
            if provider.is_none() || provider == Some(PROVIDER) {
                disconnect_orphan_fields(table, catalog_root);
            }
        }
    }
    if native_routed {
        doc.as_table_mut().remove("openai_base_url");
    }
    // Retain the provider table and inactive profiles for sessions that name them.
    let disconnected = doc.to_string();
    Ok((disconnected != current).then_some(disconnected))
}

fn orphan_state(current: Option<&str>) -> Result<(bool, bool), String> {
    let Some(current) = current else {
        return Ok((false, false));
    };
    let doc: toml::Value = current.parse().map_err(|_| FAILED)?;
    if foreign_native_projection(&doc) {
        return Ok((false, false));
    }
    let referenced = references_projection(&doc);
    let Some(provider) = doc.get("model_providers").and_then(|p| p.get(PROVIDER)) else {
        return Ok((referenced, false));
    };
    let known = provider.as_table().is_some_and(recognized_orphan_provider);
    let native_routed = doc
        .get("openai_base_url")
        .and_then(toml::Value::as_str)
        .filter(|url| valid_native_url(url))
        .and_then(|url| url::Url::parse(url).ok())
        .zip(
            provider
                .get("base_url")
                .and_then(toml::Value::as_str)
                .and_then(|url| url::Url::parse(url).ok()),
        )
        .is_some_and(|(native, menu)| native.origin() == menu.origin());
    // An inactive definition is retained for history and does not imply takeover.
    Ok((referenced || native_routed, known && !referenced))
}
fn references_projection(value: &toml::Value) -> bool {
    match value {
        toml::Value::Table(table) => {
            table
                .iter()
                .any(|(key, value)| match (key.as_str(), value.as_str()) {
                    ("model_provider", Some(PROVIDER)) => true,
                    ("model", Some(model))
                        if model.starts_with("vary-auto/")
                            || model.starts_with("vary-provider/")
                            || model.starts_with("auto/") =>
                    {
                        true
                    }
                    ("model_catalog_json", Some(path))
                        if Path::new(path)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .is_some_and(|s| s.starts_with("vary-routing-catalog-")) =>
                    {
                        true
                    }
                    _ => references_projection(value),
                })
        }
        toml::Value::Array(values) => values.iter().any(references_projection),
        _ => false,
    }
}
fn provider_table_owned(current: Option<&toml::Value>, installed: Option<&toml::Value>) -> bool {
    let (Some(toml::Value::Table(cur)), Some(toml::Value::Table(inst))) = (current, installed)
    else {
        return current == installed;
    };
    if cur == inst {
        return true;
    }
    // Preserve user-written `requires_openai_auth = false` on the owned provider table.
    if cur
        .get("requires_openai_auth")
        .and_then(toml::Value::as_bool)
        != Some(false)
    {
        return false;
    }
    let mut cur_norm = cur.clone();
    let mut inst_norm = inst.clone();
    cur_norm.remove("requires_openai_auth");
    inst_norm.remove("requires_openai_auth");
    cur_norm == inst_norm
}

fn projection_owned(current: &str, installed: &str) -> bool {
    let (Ok(current), Ok(installed)) = (
        current.parse::<toml::Value>(),
        installed.parse::<toml::Value>(),
    ) else {
        return false;
    };
    current.get("model_provider") == installed.get("model_provider")
        && (!openai_mode(&installed)
            || (installed.get("openai_base_url").is_some()
                && current.get("openai_base_url") == installed.get("openai_base_url")))
        && current.get("model_catalog_json") == installed.get("model_catalog_json")
        && provider_table_owned(
            current.get("model_providers").and_then(|v| v.get(PROVIDER)),
            installed
                .get("model_providers")
                .and_then(|v| v.get(PROVIDER)),
        )
}
fn restore_text(current: Option<&str>, receipt: &Receipt) -> Result<Option<String>, String> {
    let Some(current) = current else {
        // Recover the actual pre-write document, not the first takeover's baseline.
        if receipt.version == 2 {
            if let Some(snapshot) = &receipt.pre_write {
                return match snapshot.text.as_deref() {
                    Some(text) => restore_text(Some(text), receipt),
                    None => Ok(None),
                };
            }
        }
        // Legacy journals cannot disambiguate an unowned URL changed during refresh.
        let original: toml::Value = receipt
            .original
            .as_deref()
            .unwrap_or("")
            .parse()
            .map_err(|_| FAILED)?;
        for text in std::iter::once(&receipt.installed).chain(receipt.previous.iter()) {
            let doc: toml::Value = text.parse().map_err(|_| FAILED)?;
            if doc.get("openai_base_url") != original.get("openai_base_url") {
                return Err(CONFLICT.into());
            }
        }
        return Ok(receipt.original.clone());
    };
    // Even an exact installed/previous document can contain an unowned user URL.
    let mut doc: DocumentMut = current.parse().map_err(|_| CONFLICT)?;
    let original: DocumentMut = receipt
        .original
        .as_deref()
        .unwrap_or("")
        .parse()
        .map_err(|_| FAILED)?;
    let installed: toml::Value = receipt.installed.parse().map_err(|_| FAILED)?;
    let previous: Option<toml::Value> = receipt
        .previous
        .as_ref()
        .map(|s| s.parse())
        .transpose()
        .map_err(|_| FAILED)?;
    let current_value: toml::Value = current.parse().map_err(|_| CONFLICT)?;
    for field in FIELDS {
        let value = current_value.get(*field);
        let ours = value == installed.get(*field)
            || previous.as_ref().is_some_and(|p| value == p.get(*field))
            || (*field == "model"
                && value.and_then(|v| v.as_str()).is_some_and(|v| {
                    receipt
                        .model_aliases
                        .iter()
                        .chain(&receipt.previous_model_aliases)
                        .any(|alias| alias == v)
                        || receipt.model_map.contains_key(v)
                        || receipt.model_map.values().any(|id| id == v)
                        || receipt
                            .group_ids
                            .iter()
                            .chain(receipt.previous_group_ids.iter())
                            .any(|id| v == format!("vary-auto/{id}"))
                }));
        if ours {
            if let Some(value) = original.get(field) {
                doc[*field] = value.clone();
            } else {
                doc.as_table_mut().remove(field);
            }
        }
    }
    if let Some(native) = receipt.native_ownership() {
        let current_url = current_value
            .get("openai_base_url")
            .and_then(toml::Value::as_str);
        if current_url.is_some()
            && (current_url == native.installed.as_deref()
                || current_url == native.previous_owned.as_deref())
        {
            // Ownership begins at acquisition, which can be later than takeover.
            let baseline: DocumentMut = native
                .acquisition_baseline
                .as_deref()
                .ok_or(FAILED)?
                .parse()
                .map_err(|_| FAILED)?;
            if let Some(value) = baseline.get("openai_base_url") {
                doc["openai_base_url"] = value.clone();
            } else {
                doc.as_table_mut().remove("openai_base_url");
            }
        }
    }
    let current_provider = current_value
        .get("model_providers")
        .and_then(|v| v.get(PROVIDER));
    if current_provider
        == installed
            .get("model_providers")
            .and_then(|v| v.get(PROVIDER))
        || previous.as_ref().is_some_and(|v| {
            current_provider == v.get("model_providers").and_then(|v| v.get(PROVIDER))
        })
    {
        if let Some(table) = doc
            .get_mut("model_providers")
            .and_then(|v| v.as_table_like_mut())
        {
            if let Some(provider) = original
                .get("model_providers")
                .and_then(|v| v.get(PROVIDER))
            {
                table.insert(PROVIDER, provider.clone());
            } else {
                table.remove(PROVIDER);
            }
            if table.is_empty() && original.get("model_providers").is_none() {
                doc.as_table_mut().remove("model_providers");
            }
        }
    }
    let restored = doc.to_string();
    if receipt.original.is_none() && restored.is_empty() {
        Ok(None)
    } else {
        Ok(Some(restored))
    }
}
#[cfg(test)]
pub mod tests;
