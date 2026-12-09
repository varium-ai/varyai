//! Native provider registry. Client configuration is not a provider source.
use crate::database::Database;
use crate::provider::Provider;
use crate::services::routing_upstreams::{
    resolve_provider, valid_identity, valid_name, RoutingUpstream, UpstreamSource,
    CREDENTIAL_REENTRY_REQUIRED, DEFAULT_CODEX_NAME, ENDPOINT_SETTINGS_REENTRY_REQUIRED, INVALID,
    INVALID_KEY_POOL, MAX_CONFIG_BYTES, MAX_UPSTREAMS,
};
use rusqlite::{params, Connection};
use std::collections::{HashMap, HashSet};
const FAILED: &str = "routingUpstreams.failed";
const CONFLICT: &str = "routingUpstreams.conflict";
const LIMIT: &str = "routingUpstreams.limit";
const NAME_EXISTS: &str = "routingUpstreams.nameExists";
const PROBES_PREFERENCE_KEY: &str = "upstream_protocol_probes";
#[path = "routing_upstreams_identity.rs"]
mod identity;

fn upstream_protocol_probe_fingerprint(
    base_url: &str,
    api_format: &str,
    auth_type: Option<&str>,
) -> String {
    use sha2::{Digest, Sha256};
    let normalized_url = base_url.trim().trim_end_matches('/');
    let auth = auth_type.unwrap_or("bearer");
    let mut hasher = Sha256::new();
    for part in [normalized_url, api_format, auth] {
        hasher.update((part.len() as u64).to_le_bytes());
        hasher.update(part.as_bytes());
    }
    format!("{:x}", hasher.finalize())
}

fn read_probe_map(conn: &Connection) -> Result<std::collections::BTreeMap<String, String>, String> {
    use rusqlite::OptionalExtension;
    let text: Option<String> = conn
        .query_row(
            "SELECT value FROM intent_routing_preferences WHERE key=?1",
            [PROBES_PREFERENCE_KEY],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| FAILED)?;
    let map: std::collections::BTreeMap<String, String> = text
        .map(|raw| {
            if raw.len() > 2 * 1024 * 1024 {
                return Err(FAILED.to_owned());
            }
            serde_json::from_str(&raw).map_err(|_| FAILED.to_owned())
        })
        .transpose()?
        .unwrap_or_default();
    Ok(map)
}

fn store_probe_map(
    conn: &Connection,
    map: &std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    let value = serde_json::to_string(map).map_err(|_| FAILED)?;
    if value.len() > 2 * 1024 * 1024 {
        return Err(INVALID.into());
    }
    conn.execute(
        "INSERT INTO intent_routing_preferences(key,value) VALUES (?1,?2)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![PROBES_PREFERENCE_KEY, value],
    )
    .map_err(|_| FAILED)?;
    Ok(())
}

fn check_provider_name(
    records: &[RoutingUpstream],
    incoming: &RoutingUpstream,
    current: Option<&RoutingUpstream>,
) -> Result<(), String> {
    let name = incoming.name.trim().to_lowercase();
    // Existing duplicate records remain usable for toggles and account refreshes.
    // New providers and name changes cannot introduce another collision.
    if current.is_some_and(|record| record.name.trim().to_lowercase() == name) {
        return Ok(());
    }
    if records.iter().any(|record| {
        Some(record.id.as_str()) != current.map(|old| old.id.as_str())
            && record.name.trim().to_lowercase() == name
    }) {
        return Err(NAME_EXISTS.into());
    }
    Ok(())
}

fn provider_id_slug(value: &str) -> String {
    value
        .to_lowercase()
        .split(|c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

fn new_provider_id(record: &RoutingUpstream) -> String {
    let slug = provider_id_slug(&record.name);
    if !slug.is_empty() {
        return slug;
    }
    if let UpstreamSource::Api { base_url, .. } = &record.source {
        if let Ok(url) = url::Url::parse(base_url) {
            if let Some(url::Host::Domain(host)) = url.host() {
                let mut labels: Vec<_> = host.split('.').collect();
                if labels.len() > 1 {
                    labels.pop();
                }
                while labels.len() > 1 && matches!(labels[0], "api" | "www") {
                    labels.remove(0);
                }
                let slug = provider_id_slug(&labels.join("-"));
                if !slug.is_empty() {
                    return slug;
                }
            }
        }
    }
    "custom".into()
}

fn read_records(conn: &Connection) -> Result<Vec<RoutingUpstream>, String> {
    let mut stmt = conn
        .prepare("SELECT id,revision,config FROM routing_upstreams ORDER BY rowid LIMIT 257")
        .map_err(|_| FAILED)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, u32>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(|_| FAILED)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| FAILED)?;
    if rows.len() > MAX_UPSTREAMS {
        return Err(LIMIT.into());
    }
    let mut ids = HashSet::new();
    rows.into_iter()
        .map(|(id, revision, config)| {
            if config.len() > MAX_CONFIG_BYTES {
                return Err(INVALID.into());
            }
            let record: RoutingUpstream = serde_json::from_str(&config).map_err(|_| INVALID)?;
            record.validate()?;
            if record.id != id || record.revision != revision || revision == 0 || !ids.insert(id) {
                return Err(INVALID.into());
            }
            Ok(record)
        })
        .collect()
}

fn write_record(conn: &Connection, record: &RoutingUpstream) -> Result<(), String> {
    let config = serde_json::to_string(record).map_err(|_| FAILED)?;
    conn.execute("INSERT INTO routing_upstreams(id,revision,config) VALUES (?1,?2,?3) ON CONFLICT(id) DO UPDATE SET revision=excluded.revision,config=excluded.config",
        params![record.id, record.revision, config]).map_err(|_| FAILED)?;
    Ok(())
}

fn restore_transport(
    record: &mut RoutingUpstream,
    current: &RoutingUpstream,
) -> Result<(), String> {
    let (Some(next), Some(old)) = (&mut record.transport, &current.transport) else {
        return Ok(());
    };
    let same_destination = next.endpoints == old.endpoints
        && next.full_url == old.full_url
        && next.primary_protocol == old.primary_protocol
        && match (&record.source, &current.source) {
            (
                UpstreamSource::Api {
                    base_url: a,
                    api_format,
                    auth_type: aa,
                    ..
                },
                UpstreamSource::Api {
                    base_url: b,
                    auth_type: ba,
                    ..
                },
            ) => {
                (a == b
                    || old.primary_protocol.is_none() && old.endpoints.get(api_format) == Some(a))
                    && aa == ba
            }
            _ => false,
        };
    if next.headers.is_none() && old.headers.as_ref().is_some_and(|h| !h.is_empty()) {
        if !same_destination {
            return Err(ENDPOINT_SETTINGS_REENTRY_REQUIRED.into());
        }
        next.headers = old.headers.clone();
    }
    for key in &mut next.keys {
        if key.key.is_none() {
            let original = old
                .keys
                .iter()
                .find(|k| k.id == key.id)
                .ok_or(INVALID_KEY_POOL)?;
            if !same_destination || original.api_format != key.api_format {
                return Err(CREDENTIAL_REENTRY_REQUIRED.into());
            }
            key.key = original.key.clone();
        }
    }
    Ok(())
}

impl Database {
    pub(crate) fn routing_upstream_keys(
        &self,
        id: &str,
        revision: u32,
    ) -> Result<Vec<crate::services::routing_upstreams::KeySummary>, String> {
        let conn = self.extension_connection().lock().map_err(|_| FAILED)?;
        let record = read_records(&conn)?
            .into_iter()
            .find(|record| record.id == id && record.revision == revision)
            .ok_or(CONFLICT)?;
        let UpstreamSource::Api {
            api_key: Some(primary),
            ..
        } = record.source
        else {
            return Err(INVALID.into());
        };
        let summary = |id: String, key: &str| crate::services::routing_upstreams::KeySummary {
            id,
            label: crate::services::routing_upstreams::masked_key(key),
            running: None,
            observation: crate::services::routing_upstreams::key_observation(key),
        };
        let mut keys = vec![summary(String::new(), &primary)];
        if let Some(transport) = record.transport {
            for key in transport.keys {
                keys.push(summary(key.id, key.key.as_deref().ok_or(INVALID)?));
            }
        }
        Ok(keys)
    }
    pub(crate) fn reveal_routing_upstream_key(
        &self,
        id: &str,
        revision: u32,
        key_id: &str,
    ) -> Result<String, String> {
        let conn = self.extension_connection().lock().map_err(|_| FAILED)?;
        let record = read_records(&conn)?
            .into_iter()
            .find(|record| record.id == id && record.revision == revision)
            .ok_or(CONFLICT)?;
        if key_id.is_empty() {
            if let UpstreamSource::Api {
                api_key: Some(key), ..
            } = record.source
            {
                return Ok(key);
            }
        } else if let Some(transport) = record.transport {
            if let Some(key) = transport
                .keys
                .into_iter()
                .find(|key| key.id == key_id)
                .and_then(|key| key.key)
            {
                return Ok(key);
            }
        }
        Err(INVALID.into())
    }
    pub(crate) fn private_routing_upstreams(&self) -> Result<Vec<RoutingUpstream>, String> {
        let conn = self.extension_connection().lock().map_err(|_| FAILED)?;
        read_records(&conn)
    }
    pub(crate) fn import_native_providers(
        &self,
        selected: Vec<crate::services::provider_import::Selected>,
    ) -> Result<crate::services::provider_import::ImportResult, String> {
        use crate::services::provider_import::{
            already_added, join_keys, same_vendor, FilteredModels, ImportResult,
        };
        let mut conn = self.extension_connection().lock().map_err(|_| FAILED)?;
        let tx = conn.transaction().map_err(|_| FAILED)?;
        let mut records = read_records(&tx)?;
        let mut result = ImportResult {
            added: 0,
            skipped: 0,
            filtered_models: vec![],
        };
        for selection in selected {
            let mut incoming = selection.record;
            incoming.name = incoming.name.trim().to_owned();
            if selection.overwrite && !selection.join {
                incoming.has_api_key = false;
                incoming.validate()?;
                let current = records
                    .iter()
                    .find(|record| record.id == incoming.id)
                    .cloned();
                let legacy = records
                    .iter()
                    .filter(|record| {
                        record.id != incoming.id
                            && uuid::Uuid::parse_str(&record.id).is_ok()
                            && already_added(record, &incoming)
                    })
                    .cloned()
                    .collect::<Vec<_>>();
                if current.is_none() && records.len().saturating_sub(legacy.len()) >= MAX_UPSTREAMS
                {
                    return Err(LIMIT.into());
                }
                incoming.revision = current.as_ref().map_or(Ok(1), |record| {
                    record.revision.checked_add(1).ok_or(CONFLICT)
                })?;
                for old in &legacy {
                    identity::retire(&tx, old)?;
                    identity::migrate_references(&tx, &old.id, &incoming.id)?;
                    tx.execute("DELETE FROM routing_upstreams WHERE id=?1", [&old.id])
                        .map_err(|_| FAILED)?;
                }
                records.retain(|record| !legacy.iter().any(|old| old.id == record.id));
                check_provider_name(&records, &incoming, current.as_ref())?;
                identity::update(&tx, current.as_ref(), &incoming)?;
                write_record(&tx, &incoming)?;
                records.retain(|record| {
                    record.id != incoming.id && !legacy.iter().any(|old| old.id == record.id)
                });
                records.push(incoming);
                result.added += 1;
                continue;
            }
            if records.iter().any(|r| already_added(r, &incoming)) {
                result.skipped += 1;
                continue;
            }
            if selection.join {
                let target = records
                    .iter_mut()
                    .find(|r| same_vendor(r, &incoming))
                    .ok_or("providerImport.conflict")?;
                join_keys(target, &incoming)?;
                target.revision = target.revision.checked_add(1).ok_or(CONFLICT)?;
                target.validate()?;
                write_record(&tx, target)?;
                if !selection.filtered_models.is_empty() {
                    result.filtered_models.push(FilteredModels {
                        provider: target.name.clone(),
                        models: selection.filtered_models,
                    });
                }
            } else {
                if records.len() >= MAX_UPSTREAMS {
                    return Err(LIMIT.into());
                }
                incoming.id = uuid::Uuid::new_v4().to_string();
                let base = incoming.name.clone();
                let mut suffix = 2;
                while records
                    .iter()
                    .any(|r| r.name.trim().to_lowercase() == incoming.name.to_lowercase())
                {
                    incoming.name =
                        format!("{} ({suffix})", base.chars().take(108).collect::<String>());
                    suffix += 1;
                }
                incoming.revision = 1;
                incoming.has_api_key = false;
                incoming.validate()?;
                identity::update(&tx, None, &incoming)?;
                write_record(&tx, &incoming)?;
                if !selection.filtered_models.is_empty() {
                    result.filtered_models.push(FilteredModels {
                        provider: incoming.name.clone(),
                        models: selection.filtered_models,
                    });
                }
                records.push(incoming);
            }
            result.added += 1;
        }
        tx.commit().map_err(|_| FAILED)?;
        self.invalidate_routing_resources();
        Ok(result)
    }
    pub(crate) fn routing_upstream_editor(
        &self,
        id: &str,
        revision: u32,
    ) -> Result<RoutingUpstream, String> {
        let conn = self.extension_connection().lock().map_err(|_| FAILED)?;
        read_records(&conn)?
            .into_iter()
            .find(|r| r.id == id && r.revision == revision)
            .map(RoutingUpstream::redacted)
            .ok_or_else(|| CONFLICT.into())
    }
    pub(crate) fn list_routing_upstreams(&self) -> Result<Vec<RoutingUpstream>, String> {
        let conn = self.extension_connection().lock().map_err(|_| FAILED)?;
        Ok(read_records(&conn)?
            .into_iter()
            .map(RoutingUpstream::redacted)
            .collect())
    }
    pub(crate) fn save_routing_upstream(
        &self,
        record: RoutingUpstream,
    ) -> Result<RoutingUpstream, String> {
        self.save_routing_upstream_as(record, None)
    }
    pub(crate) fn save_routing_upstream_as(
        &self,
        mut record: RoutingUpstream,
        original_id: Option<&str>,
    ) -> Result<RoutingUpstream, String> {
        let mut conn = self.extension_connection().lock().map_err(|_| FAILED)?;
        let tx = conn.transaction().map_err(|_| FAILED)?;
        let records = read_records(&tx)?;
        record.name = record.name.trim().to_owned();
        if original_id.is_some_and(|id| !valid_identity(id)) {
            return Err(INVALID.into());
        }
        if record.id.is_empty() && original_id.is_some() {
            return Err(INVALID.into());
        }
        if record.id.is_empty() {
            let base = new_provider_id(&record);
            record.id = base.chars().take(100).collect();
            let mut suffix = 2;
            while records.iter().any(|r| r.id == record.id) {
                record.id = format!("{base}-{suffix}");
                suffix += 1;
            }
        }
        let current = records
            .iter()
            .find(|r| r.id == original_id.unwrap_or(&record.id));
        if original_id.is_some() && current.is_none() {
            return Err(CONFLICT.into());
        }
        if original_id.is_some_and(|id| id != record.id)
            && (records.iter().any(|r| r.id == record.id)
                || !current.is_some_and(|r| matches!(r.source, UpstreamSource::Api { .. })))
        {
            return Err(CONFLICT.into());
        }
        if current.map_or(0, |r| r.revision) != record.revision {
            return Err(CONFLICT.into());
        }
        check_provider_name(&records, &record, current)?;
        if let Some(current) = current {
            restore_transport(&mut record, current)?;
            if std::mem::discriminant(&current.source) != std::mem::discriminant(&record.source) {
                return Err(INVALID.into());
            }
            if let (
                UpstreamSource::Api {
                    api_key,
                    base_url,
                    api_format,
                    auth_type,
                    ..
                },
                UpstreamSource::Api {
                    api_key: old_key,
                    base_url: old_url,
                    auth_type: old_auth,
                    ..
                },
            ) = (&mut record.source, &current.source)
            {
                if api_key.as_deref().is_none_or(str::is_empty) {
                    // A saved key must not silently move to a different endpoint.
                    let known_endpoint = current.transport.as_ref().is_some_and(|t| {
                        t.primary_protocol.is_none()
                            && t.endpoints.get(api_format) == Some(base_url)
                    });
                    if (!known_endpoint && base_url != old_url) || auth_type != old_auth {
                        return Err(CREDENTIAL_REENTRY_REQUIRED.into());
                    }
                    *api_key = old_key.clone();
                }
            }
        } else if records.len() >= MAX_UPSTREAMS {
            return Err(LIMIT.into());
        }
        record.has_api_key = false;
        record.validate()?;
        record.revision = record.revision.checked_add(1).ok_or(CONFLICT)?;
        identity::update(&tx, current, &record)?;
        if let Some(current) = current.filter(|old| old.id != record.id) {
            tx.execute(
                "UPDATE routing_upstreams SET id=?1 WHERE id=?2 AND revision=?3",
                params![record.id, current.id, current.revision],
            )
            .map_err(|_| FAILED)?;
        }
        write_record(&tx, &record)?;
        tx.commit().map_err(|_| FAILED)?;
        self.invalidate_routing_resources();
        Ok(record.redacted())
    }
    pub(crate) fn save_routing_upstream_copy(
        &self,
        mut record: RoutingUpstream,
        source_id: &str,
        source_revision: u32,
    ) -> Result<RoutingUpstream, String> {
        if record.revision != 0 || record.id == source_id {
            return Err(INVALID.into());
        }
        let original = {
            let conn = self.extension_connection().lock().map_err(|_| FAILED)?;
            read_records(&conn)?
                .into_iter()
                .find(|source| source.id == source_id && source.revision == source_revision)
                .ok_or(CONFLICT)?
        };
        restore_transport(&mut record, &original)?;
        match (&mut record.source, original.source) {
            (
                UpstreamSource::Api {
                    api_key,
                    base_url,
                    api_format,
                    auth_type,
                    ..
                },
                UpstreamSource::Api {
                    api_key: key,
                    base_url: old_url,
                    api_format: old_format,
                    auth_type: old_auth,
                    ..
                },
            ) => {
                if api_key.as_deref().is_none_or(str::is_empty) {
                    if *base_url != old_url || *api_format != old_format || *auth_type != old_auth {
                        return Err(CREDENTIAL_REENTRY_REQUIRED.into());
                    }
                    *api_key = key;
                }
            }
            _ => return Err(INVALID.into()),
        }
        self.save_routing_upstream(record)
    }

    pub(crate) fn detach_codex_account(
        &self,
        account: &str,
    ) -> Result<HashMap<String, u32>, String> {
        let mut conn = self.extension_connection().lock().map_err(|_| FAILED)?;
        let tx = conn.transaction().map_err(|_| FAILED)?;
        let mut revisions = HashMap::new();
        for mut record in read_records(&tx)? {
            if !matches!(record.source, UpstreamSource::Codex) {
                continue;
            }
            let Some(settings) = record.codex_settings.as_mut() else {
                continue;
            };
            if !settings.accounts.iter().any(|id| id == account) {
                continue;
            }
            settings.accounts.retain(|id| id != account);
            record.revision = record.revision.checked_add(1).ok_or(CONFLICT)?;
            write_record(&tx, &record)?;
            revisions.insert(record.id, record.revision);
        }
        tx.commit().map_err(|_| FAILED)?;
        self.invalidate_routing_resources();
        Ok(revisions)
    }

    pub(crate) fn delete_routing_upstream(&self, id: &str, revision: u32) -> Result<(), String> {
        if !valid_identity(id) {
            return Err(INVALID.into());
        }
        let mut conn = self.extension_connection().lock().map_err(|_| FAILED)?;
        let tx = conn.transaction().map_err(|_| FAILED)?;
        let current = read_records(&tx)?
            .into_iter()
            .find(|r| r.id == id)
            .ok_or(CONFLICT)?;
        if current.revision != revision {
            return Err(CONFLICT.into());
        }
        let mut stmt = tx
            .prepare("SELECT config FROM intent_routing_groups LIMIT 33")
            .map_err(|_| FAILED)?;
        let groups = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|_| FAILED)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| FAILED)?;
        if groups.len() > 32 {
            return Err(FAILED.into());
        }
        for config in groups {
            if config.len() > 65536 {
                return Err(FAILED.into());
            }
            let group: serde_json::Value = serde_json::from_str(&config).map_err(|_| FAILED)?;
            let members = group
                .get("members")
                .and_then(serde_json::Value::as_array)
                .ok_or(FAILED)?;
            if members
                .iter()
                .any(|m| m.get("providerId").and_then(serde_json::Value::as_str) == Some(id))
                || group
                    .pointer("/classifierTarget/providerId")
                    .and_then(serde_json::Value::as_str)
                    == Some(id)
            {
                return Err("routingUpstreams.referenced".into());
            }
        }
        drop(stmt);
        identity::retire(&tx, &current)?;
        let mut probes = read_probe_map(&tx)?;
        if probes.remove(id).is_some() {
            store_probe_map(&tx, &probes)?;
        }
        tx.execute(
            "DELETE FROM routing_upstreams WHERE id=?1 AND revision=?2",
            params![id, revision],
        )
        .map_err(|_| FAILED)?;
        tx.commit().map_err(|_| FAILED)?;
        self.invalidate_routing_resources();
        Ok(())
    }

    pub(crate) fn routing_providers(&self) -> Result<Vec<Provider>, String> {
        self.routing_catalog_providers(false)
    }

    /// Resolve trace execution identities to the current configured provider IDs.
    pub(crate) fn routing_trace_supplier_ids(&self) -> Result<HashMap<String, String>, String> {
        let conn = self.extension_connection().lock().map_err(|_| FAILED)?;
        let identities = identity::read(&conn)?;
        let mut stmt = conn
            .prepare("SELECT id FROM routing_upstreams")
            .map_err(|_| FAILED)?;
        let ids = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|_| FAILED)?;
        let mut suppliers = HashMap::new();
        for id in ids {
            let id = id.map_err(|_| FAILED)?;
            if let Some(identity) = identities.get(&id).filter(|identity| *identity != &id) {
                suppliers.insert(identity.clone(), id);
            }
        }
        Ok(suppliers)
    }

    /// Usage records the execution identity. Read labels without loading credentials
    /// or requiring a provider to be enabled.
    pub(crate) fn routing_usage_names(&self) -> Result<HashMap<String, String>, String> {
        let conn = self.extension_connection().lock().map_err(|_| FAILED)?;
        let identities = identity::read(&conn)?;
        let mut stmt = conn
            .prepare(
                "SELECT id, json_extract(config, '$.name'), json_extract(config, '$.source.kind')
                 FROM routing_upstreams WHERE json_valid(config)",
            )
            .map_err(|_| FAILED)?;
        let mut rows = stmt.query([]).map_err(|_| FAILED)?;
        let mut names = HashMap::new();
        while let Some(row) = rows.next().map_err(|_| FAILED)? {
            let id: String = row.get(0).map_err(|_| FAILED)?;
            let Ok(name) = row.get::<_, String>(1) else {
                continue;
            };
            if !valid_identity(&id) || !valid_name(&name) {
                continue;
            }
            let name = match row.get::<_, String>(2).as_deref() {
                Ok("codex") if name == DEFAULT_CODEX_NAME => "Codex".to_owned(),
                Ok("api" | "subscription" | "codex") => name,
                _ => continue,
            };
            names.insert(identities.get(&id).cloned().unwrap_or(id), name);
        }
        Ok(names)
    }

    pub(crate) fn routing_catalog_providers(
        &self,
        include_disabled: bool,
    ) -> Result<Vec<Provider>, String> {
        let (records, identities) = {
            let conn = self.extension_connection().lock().map_err(|_| FAILED)?;
            (read_records(&conn)?, identity::read(&conn)?)
        };
        records
            .into_iter()
            .enumerate()
            .filter(|(_, r)| include_disabled || r.enabled && r.has_enabled_key())
            .map(|(position, record)| {
                let mut provider = resolve_provider(&record)?;
                if let Some(identity) = identities.get(&record.id) {
                    provider.settings_config
                        [crate::services::routing_upstreams::EXECUTION_IDENTITY] =
                        serde_json::json!(identity);
                }
                provider.sort_index = Some(position);
                Ok(provider)
            })
            .collect()
    }
    pub(crate) fn routing_discovery_provider(
        &self,
        id: &str,
        revision: u32,
    ) -> Result<Provider, String> {
        let conn = self.extension_connection().lock().map_err(|_| FAILED)?;
        let record = read_records(&conn)?
            .into_iter()
            .find(|r| r.id == id && r.revision == revision)
            .ok_or(CONFLICT)?;
        resolve_provider(&record)
    }
    pub(crate) fn normalize_imported_routing_upstreams(
        conn: &Connection,
    ) -> Result<(), crate::error::AppError> {
        // Portable files with the retired contract are reset, never translated.
        let incompatible: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM routing_upstreams WHERE json_valid(config)=0 OR json_extract(config,'$.schemaVersion') IS NOT 1)", [], |r| r.get(0))?;
        if incompatible {
            conn.execute_batch("DELETE FROM routing_upstreams; DELETE FROM intent_routing_groups; DELETE FROM intent_routing_preferences;")?;
        }
        read_records(conn).map_err(|_| {
            crate::error::AppError::Database("Invalid native provider snapshot".into())
        })?;
        Ok(())
    }

    pub(crate) fn sync_subscription_catalog(
        &self,
        provider: crate::services::routing_upstreams::SubscriptionProvider,
        account_id: &str,
        catalog: &[serde_json::Value],
    ) -> Result<bool, String> {
        if catalog.is_empty() || !valid_identity(account_id) {
            return Ok(false);
        }
        let mut conn = self.extension_connection().lock().map_err(|_| FAILED)?;
        let tx = conn.transaction().map_err(|_| FAILED)?;
        let records = read_records(&tx)?;
        let mut changed = false;
        for record in records {
            if let UpstreamSource::Subscription {
                provider: current_provider,
                account_id: current_account,
                catalog: existing,
                ..
            } = &record.source
            {
                if *current_provider == provider
                    && current_account == account_id
                    && existing.as_slice() != catalog
                {
                    let mut candidate = record.clone();
                    if let UpstreamSource::Subscription {
                        catalog: target_catalog,
                        ..
                    } = &mut candidate.source
                    {
                        *target_catalog = catalog.to_vec();
                    }
                    if candidate.validate().is_ok() {
                        write_record(&tx, &candidate)?;
                        changed = true;
                    }
                }
            }
        }
        if changed {
            tx.commit().map_err(|_| FAILED)?;
            drop(conn);
            self.invalidate_routing_resources();
        }
        Ok(changed)
    }

    pub(crate) fn upstream_protocol_probe_fingerprint(
        base_url: &str,
        api_format: &str,
        auth_type: Option<&str>,
    ) -> String {
        upstream_protocol_probe_fingerprint(base_url, api_format, auth_type)
    }

    pub(crate) fn list_upstream_protocol_probes(
        &self,
    ) -> Result<std::collections::BTreeMap<String, String>, String> {
        let conn = self.extension_connection().lock().map_err(|_| FAILED)?;
        read_probe_map(&conn)
    }

    pub(crate) fn record_probed_routing_upstream_endpoints(
        &self,
        id: &str,
        expected_revision: u32,
        fingerprint: &str,
        verified_endpoints: &[(&str, String)],
    ) -> Result<bool, String> {
        use crate::services::routing_upstreams::{valid_format, valid_url, ImportedTransport};
        let mut conn = self.extension_connection().lock().map_err(|_| FAILED)?;
        let tx = conn.transaction().map_err(|_| FAILED)?;
        let records = read_records(&tx)?;
        let Some(mut record) = records.iter().find(|r| r.id == id).cloned() else {
            return Ok(false);
        };
        if record.revision != expected_revision || !record.enabled || !record.has_enabled_key() {
            return Ok(false);
        }
        if record
            .transport
            .as_ref()
            .is_some_and(|t| t.full_url || t.primary_protocol.is_some())
        {
            return Ok(false);
        }
        let UpstreamSource::Api {
            base_url,
            api_format,
            ..
        } = &record.source
        else {
            return Ok(false);
        };
        let base_url = base_url.clone();
        let api_format = api_format.clone();
        let live_ids: HashSet<&str> = records.iter().map(|r| r.id.as_str()).collect();
        let mut probes = read_probe_map(&tx)?;
        probes.retain(|existing_id, _| live_ids.contains(existing_id.as_str()));
        probes.insert(id.to_owned(), fingerprint.to_owned());
        store_probe_map(&tx, &probes)?;

        let existing_endpoints = record.transport.as_ref().map(|t| &t.endpoints);
        let new_endpoints: Vec<(&str, &str)> = verified_endpoints
            .iter()
            .filter_map(|(fmt, url)| {
                (*fmt != api_format
                    && valid_format(fmt)
                    && valid_url(url)
                    && existing_endpoints.is_none_or(|map| !map.contains_key(*fmt)))
                .then_some((*fmt, url.as_str()))
            })
            .collect();
        if new_endpoints.is_empty() {
            tx.commit().map_err(|_| FAILED)?;
            return Ok(false);
        }
        let transport = record
            .transport
            .get_or_insert_with(ImportedTransport::default);
        transport.endpoints.entry(api_format).or_insert(base_url);
        for (fmt, url) in new_endpoints {
            transport
                .endpoints
                .entry(fmt.to_owned())
                .or_insert_with(|| url.to_owned());
        }
        record.validate()?;
        record.revision = record.revision.checked_add(1).ok_or(CONFLICT)?;
        write_record(&tx, &record)?;
        tx.commit().map_err(|_| FAILED)?;
        drop(conn);
        self.invalidate_routing_resources();
        Ok(true)
    }
}

#[cfg(test)]
mod protocol_probe_tests {
    use super::*;
    use crate::services::codex_provider::ModelMode;
    use crate::services::routing_upstreams::{ImportedTransport, RoutingUpstream, UpstreamSource};
    use serde_json::json;

    fn sample_api_upstream(id: &str) -> RoutingUpstream {
        RoutingUpstream {
            schema_version: 1,
            id: id.into(),
            name: format!("Upstream {id}"),
            notes: None,
            icon: None,
            revision: 0,
            source: UpstreamSource::Api {
                base_url: "https://relay.example/v1".into(),
                api_key: Some("synthetic-key".into()),
                api_format: "openai_chat".into(),
                models: vec![json!({"model": "gpt-6.2-sol"})],
                catalog: vec![],
                mode: ModelMode::Picked,
                groups_only: false,
                auth_type: None,
            },
            has_api_key: false,
            enabled: true,
            preset_id: None,
            region: None,
            codex_settings: None,
            transport: None,
        }
    }

    #[test]
    fn merges_verified_endpoints_preserves_primary_and_bumps_revision() -> Result<(), String> {
        let db = Database::memory().map_err(|_| FAILED)?;
        let saved = db.save_routing_upstream(sample_api_upstream("legacy-chat"))?;
        let fp =
            upstream_protocol_probe_fingerprint("https://relay.example/v1", "openai_chat", None);
        let updated = db.record_probed_routing_upstream_endpoints(
            &saved.id,
            saved.revision,
            &fp,
            &[("openai_responses", "https://relay.example/v1".into())],
        )?;
        assert!(updated);
        let reloaded = db
            .list_routing_upstreams()?
            .into_iter()
            .find(|r| r.id == saved.id)
            .ok_or(FAILED)?;
        assert_eq!(reloaded.revision, saved.revision + 1);
        let endpoints = reloaded
            .transport
            .as_ref()
            .map(|t| &t.endpoints)
            .ok_or(FAILED)?;
        assert_eq!(
            endpoints.get("openai_chat").map(String::as_str),
            Some("https://relay.example/v1")
        );
        assert_eq!(
            endpoints.get("openai_responses").map(String::as_str),
            Some("https://relay.example/v1")
        );
        assert_eq!(
            db.list_upstream_protocol_probes()?
                .get(&saved.id)
                .map(String::as_str),
            Some(fp.as_str())
        );
        Ok(())
    }

    #[test]
    fn stale_revision_and_locked_transports_are_not_overwritten() -> Result<(), String> {
        let db = Database::memory().map_err(|_| FAILED)?;
        let saved = db.save_routing_upstream(sample_api_upstream("stale-check"))?;
        let fp =
            upstream_protocol_probe_fingerprint("https://relay.example/v1", "openai_chat", None);
        let stale = db.record_probed_routing_upstream_endpoints(
            &saved.id,
            saved.revision + 99,
            &fp,
            &[("openai_responses", "https://relay.example/v1".into())],
        )?;
        assert!(!stale);
        assert!(db.list_upstream_protocol_probes()?.is_empty());

        let mut locked = sample_api_upstream("locked-full-url");
        locked.transport = Some(ImportedTransport {
            full_url: true,
            ..Default::default()
        });
        let saved_locked = db.save_routing_upstream(locked)?;
        assert!(!db.record_probed_routing_upstream_endpoints(
            &saved_locked.id,
            saved_locked.revision,
            &fp,
            &[("openai_responses", "https://relay.example/v1".into())],
        )?);

        let mut locked_proto = sample_api_upstream("locked-proto");
        locked_proto.transport = Some(ImportedTransport {
            primary_protocol: Some("openai_chat".into()),
            ..Default::default()
        });
        let saved_proto = db.save_routing_upstream(locked_proto)?;
        assert!(!db.record_probed_routing_upstream_endpoints(
            &saved_proto.id,
            saved_proto.revision,
            &fp,
            &[("openai_responses", "https://relay.example/v1".into())],
        )?);
        Ok(())
    }

    #[test]
    fn no_new_endpoints_records_fingerprint_without_bumping_revision() -> Result<(), String> {
        let db = Database::memory().map_err(|_| FAILED)?;
        let saved = db.save_routing_upstream(sample_api_upstream("chat-only"))?;
        let fp =
            upstream_protocol_probe_fingerprint("https://relay.example/v1", "openai_chat", None);
        let changed =
            db.record_probed_routing_upstream_endpoints(&saved.id, saved.revision, &fp, &[])?;
        assert!(!changed);
        let reloaded = db
            .list_routing_upstreams()?
            .into_iter()
            .find(|r| r.id == saved.id)
            .ok_or(FAILED)?;
        assert_eq!(reloaded.revision, saved.revision);
        assert!(reloaded.transport.is_none());
        assert_eq!(
            db.list_upstream_protocol_probes()?
                .get(&saved.id)
                .map(String::as_str),
            Some(fp.as_str())
        );
        Ok(())
    }
}

#[cfg(test)]
impl Database {
    /// Register a synthetic test connection using the current native contract.
    pub(crate) fn register_routing_fixture(
        &self,
        app: &str,
        id: &str,
    ) -> Result<RoutingUpstream, String> {
        use crate::services::codex_provider::{ModelMode, Settings};
        use serde_json::json;
        let provider = self
            .get_provider_by_id(id, app)
            .map_err(|_| FAILED)?
            .ok_or(INVALID)?;
        let mut models = provider.settings_config["modelCatalog"]["models"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if let Some(model) = provider.settings_config["config"]
            .as_str()
            .and_then(|s| s.parse::<toml::Value>().ok())
            .and_then(|doc| doc.get("model")?.as_str().map(str::to_owned))
        {
            if !models
                .iter()
                .any(|row| crate::services::routing_upstreams::model_id(row) == Some(&model))
            {
                models.push(json!({"model":model}));
            }
        }
        let mut seen = HashSet::new();
        models.retain(|row| {
            crate::services::routing_upstreams::model_id(row)
                .is_some_and(|id| seen.insert(id.to_owned()))
        });
        let account = provider
            .meta
            .as_ref()
            .and_then(|m| m.managed_account_id_for("codex_oauth"));
        let official = crate::services::intent_routing::catalog::official_source(&provider);
        let source = if official {
            UpstreamSource::Codex
        } else {
            let app: crate::app_config::AppType = app.parse().map_err(|_| INVALID)?;
            let (base_url, key) = provider.resolve_usage_credentials(&app);
            let config = provider.settings_config["config"]
                .as_str()
                .and_then(|s| s.parse::<toml::Value>().ok());
            let wire = config.as_ref().and_then(|doc| {
                doc.get("model_providers")?
                    .get(doc.get("model_provider")?.as_str()?)?
                    .get("wire_api")?
                    .as_str()
            });
            UpstreamSource::Api {
                base_url,
                api_key: Some(key),
                api_format: provider.settings_config["apiFormat"]
                    .as_str()
                    .filter(|s| crate::services::routing_upstreams::valid_format(s))
                    .unwrap_or(match wire {
                        Some("chat") => "openai_chat",
                        Some("anthropic") => "anthropic",
                        _ => "openai_responses",
                    })
                    .into(),
                models: models.clone(),
                catalog: models.clone(),
                mode: ModelMode::Picked,
                groups_only: false,
                auth_type: None,
            }
        };
        let existing = self
            .list_routing_upstreams()?
            .into_iter()
            .find(|r| r.id == id);
        self.save_routing_upstream(RoutingUpstream {
            notes: None,
            icon: provider.icon,
            transport: None,
            schema_version: 1,
            id: id.into(),
            name: provider.name,
            revision: existing.map_or(0, |r| r.revision),
            source,
            has_api_key: false,
            enabled: true,
            preset_id: None,
            region: None,
            codex_settings: official.then(|| Settings {
                accounts: vec![account.unwrap_or_else(|| "native".into())],
                mode: if models.is_empty() {
                    ModelMode::Vendor
                } else {
                    ModelMode::Picked
                },
                models,
                ..Default::default()
            }),
        })
    }
}
