//! Shared DTOs and vendor-matching helpers for native provider imports.
//!
//! The full discovery, validation, and import engine lives in
//! `varyai_ops::services::provider_import`.

use crate::services::routing_upstreams::{ImportedKey, RoutingUpstream, UpstreamSource};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};

const CONFLICT: &str = "providerImport.conflict";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FilteredModels {
    pub provider: String,
    pub models: Vec<String>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub added: usize,
    pub skipped: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filtered_models: Vec<FilteredModels>,
}

pub struct Selected {
    pub record: RoutingUpstream,
    pub join: bool,
    pub overwrite: bool,
    pub filtered_models: Vec<String>,
}

pub fn endpoints(record: &RoutingUpstream) -> Vec<String> {
    let mut urls = record
        .transport
        .as_ref()
        .map(|t| t.endpoints.values().cloned().collect::<Vec<_>>())
        .unwrap_or_default();
    if let UpstreamSource::Api { base_url, .. } = &record.source {
        urls.push(base_url.clone());
    }
    urls.into_iter()
        .filter_map(|url| {
            url::Url::parse(&url)
                .ok()
                .map(|u| u.as_str().trim_end_matches('/').to_owned())
        })
        .collect()
}

pub fn keys(record: &RoutingUpstream) -> Vec<&str> {
    let mut keys = vec![];
    if let UpstreamSource::Api {
        api_key: Some(key), ..
    } = &record.source
    {
        keys.push(key.as_str());
    }
    if let Some(transport) = &record.transport {
        keys.extend(transport.keys.iter().filter_map(|k| k.key.as_deref()));
    }
    keys
}

pub fn protocol_endpoints(record: &RoutingUpstream) -> BTreeMap<String, String> {
    let mut urls = record
        .transport
        .as_ref()
        .map(|t| t.endpoints.clone())
        .unwrap_or_default();
    if let UpstreamSource::Api {
        base_url,
        api_format,
        ..
    } = &record.source
    {
        urls.insert(api_format.clone(), base_url.clone());
    }
    urls
}

pub fn same_vendor(a: &RoutingUpstream, b: &RoutingUpstream) -> bool {
    let headers = |r: &RoutingUpstream| {
        r.transport
            .as_ref()
            .and_then(|t| t.headers.clone())
            .unwrap_or_default()
    };
    matches!((&a.source, &b.source), (UpstreamSource::Api { auth_type: aa, .. }, UpstreamSource::Api { auth_type: ba, .. }) if aa == ba)
        && a.transport.as_ref().is_some_and(|t| t.full_url)
            == b.transport.as_ref().is_some_and(|t| t.full_url)
        && headers(a) == headers(b)
        && endpoints(a).iter().any(|u| endpoints(b).contains(u))
        // Sharing a URL across different protocols does not make conflicting
        // endpoints mergeable. Preview must enforce the same contract as join_keys.
        && {
            let existing = protocol_endpoints(a);
            protocol_endpoints(b).iter().all(|(protocol, url)| {
                existing.get(protocol).is_none_or(|current| {
                    current.trim_end_matches('/') == url.trim_end_matches('/')
                })
            })
        }
}

pub fn already_added(a: &RoutingUpstream, b: &RoutingUpstream) -> bool {
    if let (
        UpstreamSource::Subscription {
            provider: ap,
            account_id: ai,
            ..
        },
        UpstreamSource::Subscription {
            provider: bp,
            account_id: bi,
            ..
        },
    ) = (&a.source, &b.source)
    {
        return ap == bp && ai == bi;
    }
    if matches!(
        (&a.source, &b.source),
        (UpstreamSource::Codex, UpstreamSource::Codex)
    ) {
        return match (&a.codex_settings, &b.codex_settings) {
            (Some(a), Some(b)) => {
                !b.accounts.is_empty() && b.accounts.iter().all(|id| a.accounts.contains(id))
            }
            _ => false,
        };
    }
    same_vendor(a, b)
        && keys(b).iter().all(|key| keys(a).contains(key))
        && protocol_endpoints(b).iter().all(|(format, url)| {
            protocol_endpoints(a)
                .get(format)
                .is_some_and(|have| have.trim_end_matches('/') == url.trim_end_matches('/'))
        })
}

pub fn join_keys(target: &mut RoutingUpstream, incoming: &RoutingUpstream) -> Result<(), String> {
    if !same_vendor(target, incoming) {
        return Err(CONFLICT.into());
    }
    let mut have: HashSet<String> = keys(target).into_iter().map(str::to_owned).collect();
    let mut additions = vec![];
    if let UpstreamSource::Api {
        api_key: Some(key),
        api_format,
        ..
    } = &incoming.source
    {
        if have.insert(key.clone()) {
            additions.push(ImportedKey {
                id: uuid::Uuid::new_v4().to_string(),
                name: incoming.name.clone(),
                key: Some(key.clone()),
                enabled: incoming.enabled,
                api_format: incoming
                    .transport
                    .as_ref()
                    .map_or_else(|| Some(api_format.clone()), |t| t.primary_protocol.clone()),
                models: incoming
                    .transport
                    .as_ref()
                    .and_then(|t| t.primary_models.clone()),
            });
        }
    }
    if let Some(transport) = &incoming.transport {
        for key in &transport.keys {
            if key.key.as_ref().is_some_and(|key| have.insert(key.clone())) {
                let mut key = key.clone();
                key.id = uuid::Uuid::new_v4().to_string();
                additions.push(key);
            }
        }
    }
    let mut combined = target.transport.clone().unwrap_or_default();
    if let UpstreamSource::Api {
        base_url,
        api_format,
        ..
    } = &target.source
    {
        combined
            .endpoints
            .insert(api_format.clone(), base_url.clone());
    }
    if let UpstreamSource::Api {
        base_url,
        api_format,
        ..
    } = &incoming.source
    {
        if combined
            .endpoints
            .get(api_format)
            .is_some_and(|url| url.trim_end_matches('/') != base_url.trim_end_matches('/'))
        {
            return Err(CONFLICT.into());
        }
        combined
            .endpoints
            .insert(api_format.clone(), base_url.clone());
    }
    if let Some(transport) = &incoming.transport {
        for (format, url) in &transport.endpoints {
            if combined
                .endpoints
                .get(format)
                .is_some_and(|current| current.trim_end_matches('/') != url.trim_end_matches('/'))
            {
                return Err(CONFLICT.into());
            }
            combined.endpoints.insert(format.clone(), url.clone());
        }
    }
    combined.keys.extend(additions);
    target.transport = Some(combined);
    if let (
        UpstreamSource::Api {
            models, catalog, ..
        },
        UpstreamSource::Api {
            models: incoming_models,
            catalog: incoming_catalog,
            ..
        },
    ) = (&mut target.source, &incoming.source)
    {
        for (target, incoming) in [(models, incoming_models), (catalog, incoming_catalog)] {
            for row in incoming {
                if let Some(have) = target.iter_mut().find(|have| {
                    crate::services::routing_upstreams::model_id(have)
                        == crate::services::routing_upstreams::model_id(row)
                }) {
                    if let (Some(have), Some(row)) = (have.as_object_mut(), row.as_object()) {
                        for field in [
                            "reasoningLevels",
                            "reasoning",
                            "defaultReasoningLevel",
                            "modelPreferences",
                        ] {
                            if let Some(value) = row.get(field) {
                                have.entry(field).or_insert_with(|| value.clone());
                            }
                        }
                    }
                } else {
                    target.push(row.clone());
                }
            }
        }
    }
    Ok(())
}
