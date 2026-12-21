//! Explicit, read-only app imports. Credentials never cross the preview boundary.
mod gateways;
mod readers;
mod reasoning;
mod subscriptions;
mod validate_models;
#[cfg(test)]
pub use subscriptions::{import_with_accounts, preview_with_accounts};
pub use subscriptions::{import_with_managers, preview_with_managers};
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};
pub use varyai_backend::services::provider_import::{
    already_added, endpoints, join_keys, keys, protocol_endpoints, same_vendor, FilteredModels,
    ImportResult, Selected,
};
use varyai_backend::{
    database::Database,
    services::routing_upstreams::{
        ImportedKey, ImportedTransport, RoutingUpstream, UpstreamSource,
    },
};

const FAILED: &str = "providerImport.failed";
const CONFLICT: &str = "providerImport.conflict";
const INVALID: &str = "providerImport.invalid";
const MAX_FILE: u64 = 8 * 1024 * 1024;
const MAX_ITEMS: usize = 512;

#[derive(Clone)]
pub struct ImportPaths {
    cc_switch: PathBuf,
    claude: PathBuf,
    codex: PathBuf,
    opencode: PathBuf,
    opencode_auth: PathBuf,
    provider_backup: PathBuf,
    home: PathBuf,
    subscription_store: PathBuf,
}
impl ImportPaths {
    pub fn local(source_path: Option<String>, cc_switch_path: Option<String>) -> Self {
        let home = varyai_backend::config::get_home_dir();
        let mut paths = Self::at(&home);
        paths.subscription_store =
            varyai_native_subscription::services::native_subscription::store_path();
        paths.claude = varyai_backend::config::get_claude_settings_path();
        paths.codex = varyai_backend::codex_config::get_codex_config_path();
        paths.opencode = varyai_backend::opencode_config::get_opencode_config_path();
        let xdg_data_set = std::env::var_os("XDG_DATA_HOME").is_some_and(|v| !v.is_empty());
        if let Some(data) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            paths.opencode_auth = PathBuf::from(data).join("opencode/auth.json");
        }
        let xdg_config_set = std::env::var_os("XDG_CONFIG_HOME").is_some_and(|v| !v.is_empty());
        if let Some(config) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            paths.provider_backup = PathBuf::from(config).join("magpie/providers.json");
        }
        let custom_magpie = source_path.is_some();
        if let Some(path) = source_path {
            paths.provider_backup = PathBuf::from(path);
            if paths
                .provider_backup
                .file_name()
                .is_some_and(|name| name == "logins.json")
            {
                paths.provider_backup.set_file_name("providers.json");
            }
        }
        let custom_cc_switch = cc_switch_path.is_some();
        if let Some(path) = cc_switch_path {
            paths.cc_switch = PathBuf::from(path);
        } else if !paths.cc_switch.exists()
            && paths.cc_switch.with_file_name("config.json").exists()
        {
            paths.cc_switch = paths.cc_switch.with_file_name("config.json");
        }
        if !paths.opencode.exists() && paths.opencode.with_extension("jsonc").exists() {
            paths.opencode = paths.opencode.with_extension("jsonc");
        }
        log::info!(
            "[ProviderImport] paths resolved custom_magpie={custom_magpie} custom_cc_switch={custom_cc_switch} xdg_config_set={xdg_config_set} xdg_data_set={xdg_data_set} cc_switch={}({}) claude={}({}) codex={}({}) opencode={}({}) opencode_auth={}({}) magpie={}({}) logins={}({})",
            paths.display(&paths.cc_switch),
            path_state(&paths.cc_switch),
            paths.display(&paths.claude),
            path_state(&paths.claude),
            paths.display(&paths.codex),
            path_state(&paths.codex),
            paths.display(&paths.opencode),
            path_state(&paths.opencode),
            paths.display(&paths.opencode_auth),
            path_state(&paths.opencode_auth),
            paths.display(&paths.provider_backup),
            path_state(&paths.provider_backup),
            paths.display(&paths.provider_backup.with_file_name("logins.json")),
            path_state(&paths.provider_backup.with_file_name("logins.json")),
        );
        paths
    }
    fn at(home: &Path) -> Self {
        Self {
            cc_switch: home.join(".cc-switch/cc-switch.db"),
            claude: home.join(".claude/settings.json"),
            codex: home.join(".codex/config.toml"),
            opencode: home.join(".config/opencode/opencode.json"),
            opencode_auth: home.join(".local/share/opencode/auth.json"),
            provider_backup: home.join(".config/magpie/providers.json"),
            home: home.into(),
            subscription_store: home.join("subscription-accounts/accounts.json"),
        }
    }
    fn display(&self, path: &Path) -> String {
        path.strip_prefix(&self.home)
            .map(|p| format!("~/{}", p.display()))
            .unwrap_or_else(|_| path.to_string_lossy().into_owned())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    pub name: String,
    pub path: String,
    pub found: bool,
    pub error: Option<String>,
    pub detected_count: usize,
    pub excluded_gateway_count: usize,
    pub items: Vec<Item>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub reference: String,
    pub fingerprint: String,
    pub name: String,
    pub from: String,
    pub host: String,
    pub model_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing_catalog_models: Option<usize>,
    pub status: String,
    pub existing: Option<String>,
    pub skip: Option<String>,
    pub enabled: bool,
    pub subscription: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImportMode {
    Add,
    Key,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Pick {
    pub source: String,
    pub reference: String,
    pub fingerprint: String,
    pub mode: ImportMode,
    pub name: Option<String>,
}
pub struct Candidate {
    reference: String,
    from: String,
    record: RoutingUpstream,
    skip: Option<String>,
    subscription: Option<subscriptions::SavedSubscription>,
    generated_gateway: bool,
}
struct PrivateSource {
    public: Source,
    candidates: Vec<Candidate>,
}

fn path_state(path: &Path) -> String {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => format!("file:{}B", meta.len()),
        Ok(meta) if meta.is_dir() => "dir".into(),
        Ok(_) => "other".into(),
        Err(err) => format!("err:{:?}", err.kind()),
    }
}

fn safe_io(err: &std::io::Error) -> String {
    format!("kind={:?} os={:?}", err.kind(), err.raw_os_error())
}

fn safe_serde_json(err: &serde_json::Error) -> String {
    format!(
        "category={:?} line={} col={}",
        err.classify(),
        err.line(),
        err.column()
    )
}

fn safe_json5(err: &json5::Error) -> String {
    match err {
        json5::Error::Message { location, .. } => match location {
            Some(loc) => format!("syntax line={} col={}", loc.line, loc.column),
            None => "syntax".into(),
        },
    }
}

fn safe_toml(err: &toml::de::Error) -> String {
    // Avoid Display because toml::de::Error embeds source snippets that may contain secrets.
    format!("message={} span={:?}", err.message(), err.span())
}

fn safe_url(raw: &str) -> String {
    varyai_backend::url_for_log(raw).to_string()
}

fn bytes(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|err| {
        log::warn!(
            "[ProviderImport] open failed path={} {}",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("?"),
            safe_io(&err)
        );
        FAILED
    })?;
    let meta = file.metadata().map_err(|err| {
        log::warn!(
            "[ProviderImport] metadata failed path={} {}",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("?"),
            safe_io(&err)
        );
        FAILED
    })?;
    if !meta.is_file() {
        log::warn!(
            "[ProviderImport] path is not a regular file path={}",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("?")
        );
        return Err(INVALID.into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| {
            log::warn!(
                "[ProviderImport] read failed path={} {}",
                path.file_name().and_then(|n| n.to_str()).unwrap_or("?"),
                safe_io(&err)
            );
            FAILED
        })?;
    if bytes.len() as u64 > MAX_FILE {
        log::warn!(
            "[ProviderImport] file exceeds max size path={} max={MAX_FILE}",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("?")
        );
        return Err(INVALID.into());
    }
    Ok(bytes)
}
fn json_file(path: &Path) -> Result<Value, String> {
    let raw = bytes(path)?;
    let text = std::str::from_utf8(&raw)
        .map_err(|err| {
            log::warn!(
                "[ProviderImport] invalid utf-8 path={} valid_up_to={}",
                path.file_name().and_then(|n| n.to_str()).unwrap_or("?"),
                err.valid_up_to()
            );
            INVALID
        })?
        .trim_start_matches('\u{feff}');
    json5::from_str(text).map_err(|err| {
        log::warn!(
            "[ProviderImport] json5 parse failed path={} size={} {}",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("?"),
            raw.len(),
            safe_json5(&err)
        );
        INVALID.into()
    })
}
fn text(value: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|k| value.get(k)?.as_str().filter(|s| !s.trim().is_empty()))
        .unwrap_or("")
        .trim()
        .into()
}
fn models(value: &Value) -> Vec<Value> {
    let rows = if let Some(rows) = value.as_array() {
        rows.iter()
            .filter_map(|row| {
                let id = row
                    .as_str()
                    .or_else(|| row["model"].as_str())
                    .or_else(|| row["id"].as_str())
                    .or_else(|| row["slug"].as_str())?;
                let mut result = if row.is_object() {
                    row.clone()
                } else {
                    json!({})
                };
                result["model"] = json!(id);
                Some(result)
            })
            .collect::<Vec<_>>()
    } else if let Some(rows) = value.as_object() {
        rows.iter()
            .map(|(id, row)| {
                let mut result = if row.is_object() {
                    row.clone()
                } else {
                    json!({})
                };
                result["model"] = json!(id);
                result
            })
            .collect()
    } else {
        vec![]
    };
    let mut normalized: Vec<Value> = vec![];
    for mut row in rows {
        reasoning::normalize(&mut row);
        let Some(id) = varyai_backend::services::routing_upstreams::model_id(&row) else {
            continue;
        };
        if let Some(previous) = normalized.iter_mut().find(|previous| {
            varyai_backend::services::routing_upstreams::model_id(previous) == Some(id)
        }) {
            if let (Some(previous), Some(row)) = (previous.as_object_mut(), row.as_object()) {
                for (key, value) in row {
                    previous.entry(key).or_insert_with(|| value.clone());
                }
            }
        } else {
            normalized.push(row);
        }
    }
    normalized
}

fn candidate(
    reference: String,
    from: &str,
    name: String,
    base: String,
    key: String,
    format: &str,
    rows: Vec<Value>,
) -> Candidate {
    use varyai_backend::services::codex_provider::ModelMode;
    let mut record = RoutingUpstream {
        notes: None,
        icon: None,
        schema_version: 1,
        id: "imported".into(),
        name: if name.is_empty() {
            "Imported provider".into()
        } else {
            name
        },
        revision: 0,
        source: UpstreamSource::Api {
            base_url: base.trim_end_matches('/').into(),
            api_key: Some(key),
            api_format: format.into(),
            mode: if rows.is_empty() {
                ModelMode::Vendor
            } else {
                ModelMode::Picked
            },
            catalog: rows.clone(),
            models: rows,
            groups_only: false,
            auth_type: None,
        },
        has_api_key: false,
        enabled: true,
        preset_id: None,
        region: None,
        codex_settings: None,
        transport: None,
    };
    let skip = if let UpstreamSource::Api {
        base_url, api_key, ..
    } = &record.source
    {
        if base_url.is_empty() {
            Some("missingUrl")
        } else if api_key.as_deref().is_none_or(str::is_empty) {
            Some("missingKey")
        } else {
            None
        }
    } else {
        None
    };
    let skip = skip.map(str::to_owned);
    if record.name.chars().count() > 120 {
        record.name = record.name.chars().take(120).collect();
    }
    let generated_gateway = gateways::generated_id(reference.rsplit('/').next().unwrap_or(""))
        || gateways::generated_id(&record.name);
    Candidate {
        reference,
        from: from.into(),
        record,
        skip,
        subscription: None,
        generated_gateway,
    }
}
fn fingerprint(candidate: &Candidate) -> Result<String, String> {
    let value = serde_json::to_vec(&(&candidate.record, &candidate.skip, &candidate.subscription))
        .map_err(|_| FAILED)?;
    Ok(format!("{:x}", Sha256::digest(value)))
}
fn scan(
    db: &Database,
    paths: &ImportPaths,
    have: &[RoutingUpstream],
) -> Result<Vec<PrivateSource>, String> {
    let gateways = gateways::Gateways::load(db, paths).inspect_err(|err| {
        log::warn!("[ProviderImport] scan Gateways::load failed: {err}");
    })?;
    let definitions = [
        ("cc-switch", "CC Switch", &paths.cc_switch),
        ("claude-code", "Claude Code", &paths.claude),
        ("codex", "Codex", &paths.codex),
        ("opencode", "OpenCode", &paths.opencode),
        ("magpie", "Magpie", &paths.provider_backup),
    ];
    Ok(definitions
        .into_iter()
        .map(|(id, name, path)| {
            let main_exists = path.try_exists();
            let opencode_auth_exists =
                (id == "opencode").then(|| paths.opencode_auth.try_exists());
            let logins_exists =
                (id == "magpie").then(|| paths.provider_backup.with_file_name("logins.json").try_exists());
            let found = main_exists.as_ref().copied().unwrap_or(true)
                || opencode_auth_exists
                    .as_ref()
                    .and_then(|r| r.as_ref().copied().ok())
                    .unwrap_or(matches!(opencode_auth_exists, Some(Err(_))))
                || logins_exists
                    .as_ref()
                    .and_then(|r| r.as_ref().copied().ok())
                    .unwrap_or(matches!(logins_exists, Some(Err(_))));
            if let Err(err) = &main_exists {
                log::warn!(
                    "[ProviderImport] try_exists failed source={id} path={} {}",
                    paths.display(path),
                    safe_io(err)
                );
            }
            let result = if found {
                match id {
                    "cc-switch" => readers::cc_switch(path),
                    "claude-code" => readers::claude(path),
                    "codex" => readers::codex(path, &paths.home),
                    "opencode" => readers::opencode(paths),
                    _ => subscriptions::read(path),
                }
            } else {
                Ok(vec![])
            };
            let mut public = Source {
                id: id.into(),
                name: name.into(),
                path: paths.display(path),
                found,
                error: None,
                detected_count: 0,
                excluded_gateway_count: 0,
                items: vec![],
            };
            let mut candidates = match result {
                Ok(c) if c.len() <= MAX_ITEMS => c,
                Ok(c) => {
                    log::warn!(
                        "[ProviderImport] source exceeded item limit source={id} path={} count={} max={MAX_ITEMS}",
                        paths.display(path),
                        c.len()
                    );
                    public.error = Some(FAILED.into());
                    vec![]
                }
                Err(err) => {
                    log::warn!(
                        "[ProviderImport] source read failed source={id} path={} err={err}",
                        paths.display(path)
                    );
                    public.error = Some(FAILED.into());
                    vec![]
                }
            };
            public.detected_count = candidates.len();
            candidates.retain(|candidate| {
                let excluded = gateways.excludes(candidate);
                if excluded {
                    log::info!(
                        "[ProviderImport] excluded gateway candidate source={id} ref={} from={} generated={}",
                        candidate.reference,
                        candidate.from,
                        candidate.generated_gateway
                    );
                }
                !excluded
            });
            public.excluded_gateway_count = public.detected_count - candidates.len();
            let mut same_count = 0usize;
            let mut vendor_count = 0usize;
            let mut taken_count = 0usize;
            let mut skip_count = 0usize;
            for candidate in &mut candidates {
                if candidate.skip.is_none() {
                    if let Err(err) = candidate.record.validate() {
                        log::info!(
                            "[ProviderImport] candidate unsupported source={id} ref={} from={} validate_err={err}",
                            candidate.reference,
                            candidate.from
                        );
                        candidate.skip = Some("unsupported".into());
                    }
                }
                let same = have.iter().find(|r| already_added(r, &candidate.record));
                let vendor = have.iter().find(|r| same_vendor(r, &candidate.record));
                let collision = have.iter().find(|r| r.name == candidate.record.name);
                let (status, existing) = if let Some(r) = same {
                    same_count += 1;
                    ("same", Some(r.name.clone()))
                } else if let Some(r) = vendor {
                    vendor_count += 1;
                    ("vendor", Some(r.name.clone()))
                } else if let Some(r) = collision {
                    taken_count += 1;
                    ("taken", Some(r.name.clone()))
                } else {
                    ("new", None)
                };
                if let Some(skip) = &candidate.skip {
                    skip_count += 1;
                    log::info!(
                        "[ProviderImport] candidate skipped source={id} ref={} from={} reason={skip}",
                        candidate.reference,
                        candidate.from
                    );
                }
                let host = endpoints(&candidate.record)
                    .first()
                    .and_then(|url| url::Url::parse(url).ok())
                    .and_then(|url| url.host_str().map(str::to_owned))
                    .unwrap_or_default();
                let model_count = match &candidate.record.source {
                    UpstreamSource::Api { models, .. }
                    | UpstreamSource::Subscription { models, .. } => models.len(),
                    UpstreamSource::Codex => candidate
                        .record
                        .codex_settings
                        .as_ref()
                        .map_or(0, |s| s.models.len()),
                };
                let missing_catalog_models = if id == "cc-switch" {
                    cc_switch_catalog_misses(&candidate.record, have)
                } else {
                    None
                };
                public.items.push(Item {
                    missing_catalog_models,
                    reference: candidate.reference.clone(),
                    fingerprint: fingerprint(candidate).unwrap_or_default(),
                    name: candidate.record.name.clone(),
                    from: candidate.from.clone(),
                    host,
                    model_count,
                    status: status.into(),
                    existing,
                    skip: candidate.skip.clone(),
                    enabled: candidate.record.enabled,
                    subscription: candidate.subscription.is_some(),
                });
            }
            log::info!(
                "[ProviderImport] source scanned source={id} path={} found={found} error={:?} detected={} excluded_gateway={} items={} same={same_count} vendor={vendor_count} taken={taken_count} skipped={skip_count}",
                paths.display(path),
                public.error,
                public.detected_count,
                public.excluded_gateway_count,
                public.items.len()
            );
            PrivateSource { public, candidates }
        })
        .collect())
}

fn cc_switch_catalog_misses(record: &RoutingUpstream, have: &[RoutingUpstream]) -> Option<usize> {
    use varyai_backend::services::routing_upstreams::model_id;
    let UpstreamSource::Api { models, .. } = &record.source else {
        return None;
    };
    let ids: HashSet<_> = have
        .iter()
        .filter(|r| same_vendor(r, record))
        .filter_map(|r| match &r.source {
            UpstreamSource::Api { catalog, .. } => Some(catalog),
            _ => None,
        })
        .flatten()
        .filter_map(model_id)
        .collect();
    (!ids.is_empty()).then(|| {
        models
            .iter()
            .filter_map(model_id)
            .filter(|id| !ids.contains(id))
            .count()
    })
}

#[cfg(test)]
pub fn preview(db: &Database, paths: &ImportPaths) -> Result<Vec<Source>, String> {
    let have = db.private_routing_upstreams()?;
    Ok(scan(db, paths, &have)?
        .into_iter()
        .map(|s| s.public)
        .collect())
}
#[cfg(test)]
pub fn import(
    db: &Database,
    paths: &ImportPaths,
    picks: Vec<Pick>,
) -> Result<ImportResult, String> {
    if picks.is_empty() || picks.len() > 256 {
        return Err(INVALID.into());
    }
    let sources = scan(db, paths, &db.private_routing_upstreams()?)?;
    let mut selected = Vec::new();
    let mut seen = HashSet::new();
    for pick in picks {
        if !seen.insert((pick.source.clone(), pick.reference.clone())) {
            return Err(INVALID.into());
        }
        let candidate = sources
            .iter()
            .find(|s| s.public.id == pick.source)
            .and_then(|s| s.candidates.iter().find(|c| c.reference == pick.reference))
            .ok_or(CONFLICT)?;
        if candidate.skip.is_some() || fingerprint(candidate)? != pick.fingerprint {
            return Err(CONFLICT.into());
        }
        let mut record = candidate.record.clone();
        if pick.source != "magpie" {
            record.id.clear();
        }
        if let Some(name) = pick.name {
            if !name.trim().is_empty() {
                record.name = name.trim().into();
            }
        }
        selected.push(Selected {
            record,
            join: matches!(pick.mode, ImportMode::Key),
            overwrite: pick.source == "magpie",
            filtered_models: vec![],
        });
    }
    db.import_native_providers(selected)
}
