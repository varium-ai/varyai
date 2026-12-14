//! Safe analytics labels for opaque direct-model aliases. No credentials or live discovery.
use crate::{database::Database, provider::Provider};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const CACHE_KEY: &str = "usage_model_labels_v1";
const FAILED: &str = "usage.modelLabelsUnavailable";
const MAX_HISTORY: usize = 4096;
const MAX_HISTORY_BYTES: usize = 2 * 1024 * 1024;
pub(crate) const MAX_REQUEST_IDS: usize = 512;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct UsageModelLabel {
    pub id: String,
    pub model: String,
    pub display_name: String,
    pub provider_name: String,
}

/// Normalize only the exact generated namespace; custom model names stay exact.
pub(crate) fn canonical_id(value: &str) -> Option<&str> {
    let bare = value.strip_prefix("vary-provider/").unwrap_or(value);
    digest(bare.strip_prefix("model-")?).then_some(bare)
}

/// Normalize a routing group UUID alias (bare or prefixed with `vary-auto/` / `vary-provider/`).
fn routing_group_id(value: &str) -> Option<String> {
    let bare = value
        .strip_prefix("vary-auto/")
        .or_else(|| value.strip_prefix("vary-provider/"))
        .unwrap_or(value);
    let parsed = uuid::Uuid::parse_str(bare).ok()?;
    Some(parsed.hyphenated().to_string())
}

fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

// Only strip client decorations around a recognized Vary identifier.
pub(crate) fn history_key(value: &str) -> Option<String> {
    if value.len() > 4096 || value.chars().any(char::is_control) {
        return None;
    }
    let value = value.strip_suffix("[1m]").unwrap_or(value);
    let value = value.strip_prefix("models/").unwrap_or(value);
    let value = [
        "varyai/",
        "varyai-anthropic/",
        "varyai-shared-catalog/",
        "varyai-shared-catalog-responses/",
        "varyai-shared-catalog-anthropic/",
        "varyai-shared-catalog-",
    ]
    .iter()
    .find_map(|p| value.strip_prefix(p))
    .unwrap_or(value);
    let bare = value
        .strip_prefix("vary-auto/")
        .or_else(|| value.strip_prefix("vary-provider/"))
        .or_else(|| value.strip_prefix("group/"))
        .unwrap_or(value);
    if let Some(id) = canonical_id(bare) {
        return Some(id.to_owned());
    }
    if let Some(id) = routing_group_id(bare) {
        return Some(id);
    }
    for prefix in [
        "claude-mythos-vary-",
        "claude-sonnet-4-6-vary-",
        "anthropic/vary-",
        "claude-vary-",
        "vary-",
    ] {
        if let Some(hash) = value.strip_prefix(prefix).filter(|s| digest(s)) {
            return Some(format!("vary-{hash}"));
        }
    }
    if bare.strip_prefix("auto-").is_some_and(digest) || super::intent_routing::valid_alias(value) {
        return Some(bare.to_owned());
    }
    // Older clients also saved bare opaque IDs and catalog selectors without a UUID.
    if (value.len() >= 32 && value.len() <= 128 && value.bytes().all(|c| c.is_ascii_hexdigit()))
        || (value.starts_with("vary-auto/") || value.starts_with("vary-provider/"))
            && valid_text(bare, 256)
            && bare
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
    {
        return Some(value.to_owned());
    }
    if value.starts_with("group/") && super::intent_routing::valid_id(bare) {
        return Some(format!("vary-auto/{bare}"));
    }
    if is_codex_reference(value) {
        return Some(value.to_owned());
    }
    None
}

pub(crate) fn is_codex_reference(value: &str) -> bool {
    value
        .strip_prefix("vary-provider/alias-")
        .is_some_and(digest)
        || value
            .split_once('/')
            .is_some_and(|(id, model)| uuid::Uuid::try_parse(id).is_ok() && valid_text(model, 200))
}

pub(crate) fn history_alias(value: &str) -> Option<String> {
    history_key(value).map(|_| value.to_owned())
}

fn valid_text(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= max && !text.chars().any(char::is_control)
}

fn valid_label(label: &UsageModelLabel) -> bool {
    canonical_id(&label.id) == Some(label.id.as_str())
        && valid_text(&label.model, 200)
        && valid_text(&label.display_name, 200)
        && valid_text(&label.provider_name, 120)
}

/// Project a prepared or local provider catalog without serializing its settings.
pub(crate) fn labels_for_providers(providers: &[Provider]) -> Vec<UsageModelLabel> {
    let mut labels = BTreeMap::new();
    for provider in providers {
        let entries = provider.settings_config["modelCatalog"]["models"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mut models = entries
            .iter()
            .filter_map(|entry| {
                let model = entry["model"].as_str()?;
                let display =
                    super::intent_routing::model_preferences::name(entry).unwrap_or(model);
                Some((model.to_owned(), display.to_owned()))
            })
            .collect::<BTreeMap<_, _>>();
        if let Some(model) = provider.settings_config["config"]
            .as_str()
            .and_then(|text| text.parse::<toml::Value>().ok())
            .and_then(|config| config.get("model")?.as_str().map(str::to_owned))
        {
            models.entry(model.clone()).or_insert(model);
        }
        for (model, display_name) in models {
            let label = UsageModelLabel {
                id: super::intent_routing::menu::direct_id(
                    super::routing_upstreams::execution_identity(provider),
                    &model,
                ),
                model,
                display_name,
                provider_name: provider.name.clone(),
            };
            if valid_label(&label) {
                labels.insert(label.id.clone(), label);
            }
        }
    }
    labels.into_values().collect()
}

fn read_history(conn: &Connection) -> Result<Vec<UsageModelLabel>, String> {
    let text: Option<String> = conn
        .query_row(
            "SELECT value FROM intent_routing_preferences WHERE key=?1",
            [CACHE_KEY],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| FAILED)?;
    let Some(text) = text else {
        return Ok(Vec::new());
    };
    if text.len() > MAX_HISTORY_BYTES {
        return Err(FAILED.into());
    }
    let labels: Vec<UsageModelLabel> = serde_json::from_str(&text).map_err(|_| FAILED)?;
    if labels.len() > MAX_HISTORY || labels.iter().any(|label| !valid_label(label)) {
        return Err(FAILED.into());
    }
    Ok(labels)
}

impl Database {
    /// Called only during control-plane catalog preparation, on a blocking worker.
    /// Failure is auxiliary and must never prevent routing publication.
    pub(crate) fn remember_usage_model_labels(
        &self,
        labels: &[UsageModelLabel],
    ) -> Result<(), String> {
        if labels.iter().any(|label| !valid_label(label)) {
            return Err(FAILED.into());
        }
        let conn = self.extension_connection().lock().map_err(|_| FAILED)?;
        let mut history = read_history(&conn)?;
        if labels.is_empty() {
            return Ok(());
        }
        let incoming = labels
            .iter()
            .map(|label| &label.id)
            .collect::<BTreeSet<_>>();
        history.retain(|label| !incoming.contains(&label.id));
        history.extend_from_slice(labels);
        if history.len() > MAX_HISTORY {
            history.drain(..history.len() - MAX_HISTORY);
        }
        let encoded = loop {
            let encoded = serde_json::to_string(&history).map_err(|_| FAILED)?;
            if encoded.len() <= MAX_HISTORY_BYTES {
                break encoded;
            }
            history.drain(..(history.len() / 4).max(1));
        };
        conn.execute(
            "INSERT INTO intent_routing_preferences(key,value) VALUES (?1,?2)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value WHERE value<>excluded.value",
            [CACHE_KEY, &encoded],
        )
        .map_err(|_| FAILED)?;
        Ok(())
    }

    /// Resolve labels from local data only, independently of date/provider filters.
    pub(crate) fn get_usage_model_labels(
        &self,
        ids: &[String],
    ) -> Result<Vec<UsageModelLabel>, String> {
        self.resolve_usage_models(ids, false)
    }

    pub(crate) fn history_price_models(
        &self,
        ids: &[String],
    ) -> Result<Vec<(String, String)>, String> {
        Ok(self
            .resolve_usage_models(ids, true)?
            .into_iter()
            .map(|label| (label.id, label.model))
            .collect())
    }

    fn resolve_usage_models(
        &self,
        ids: &[String],
        for_pricing: bool,
    ) -> Result<Vec<UsageModelLabel>, String> {
        if ids.len() > MAX_REQUEST_IDS {
            return Err(FAILED.into());
        }
        let requested = ids
            .iter()
            .filter_map(|id| history_key(id))
            .collect::<BTreeSet<_>>();
        let hashed = requested
            .iter()
            .any(|id| id.strip_prefix("vary-").is_some_and(digest));
        let direct = requested.iter().any(|id| canonical_id(id).is_some());
        let groups = requested.iter().any(|id| {
            routing_group_id(id).is_some()
                || id.starts_with("auto/")
                || id.starts_with("auto-")
                || id.starts_with("vary-auto/")
        });
        let mut resolved = Vec::new();
        let mut include = |label: UsageModelLabel, selector: &str| {
            if hashed {
                let wire = super::agent_connections::wire_id(selector);
                if requested.contains(&wire) {
                    resolved.push(UsageModelLabel {
                        id: wire,
                        ..label.clone()
                    });
                }
            }
            if requested.contains(selector) && selector != label.id {
                resolved.push(UsageModelLabel {
                    id: selector.into(),
                    ..label.clone()
                });
            }
            if requested.contains(&label.id) {
                resolved.push(label);
            }
        };
        if direct || hashed {
            let history = {
                let conn = self.extension_connection().lock().map_err(|_| FAILED)?;
                read_history(&conn).unwrap_or_default()
            };
            let mut labels = history
                .into_iter()
                .map(|label| (label.id.clone(), label))
                .collect::<BTreeMap<_, _>>();
            // Local names take precedence over retained names after a provider rename.
            // Disabled/deleted models can still occur in historical usage records.
            if let Ok(providers) = self.routing_catalog_providers(true) {
                for label in labels_for_providers(&providers) {
                    labels.insert(label.id.clone(), label);
                }
            }
            for label in labels.into_values() {
                let selector = format!("vary-provider/{}", label.id);
                include(label, &selector);
            }
        }
        if groups || hashed {
            let catalog = self.intent_routing_catalog_with_providers(None);
            let available = match catalog {
                Ok(catalog) => {
                    for removed in catalog.removed_groups {
                        if !for_pricing
                            && valid_text(&removed.name, 200)
                            && removed.name != removed.id
                        {
                            let selector = format!("vary-auto/{}", removed.id);
                            include(
                                UsageModelLabel {
                                    id: removed.id,
                                    model: removed.name.clone(),
                                    display_name: removed.name,
                                    provider_name: String::new(),
                                },
                                &selector,
                            );
                        }
                    }
                    catalog
                        .groups
                        .into_iter()
                        .chain(catalog.stand_ins)
                        .collect()
                }
                Err(_) => self.list_intent_routing_groups().unwrap_or_default(),
            };
            for group in available {
                if valid_text(&group.name, 200) {
                    let selector = group.alias();
                    let model = if for_pricing {
                        if !group.enabled {
                            continue;
                        }
                        let Some(member) = group
                            .preview(None)
                            .ok()
                            .and_then(|plan| plan.candidates.into_iter().next())
                        else {
                            continue;
                        };
                        member.model_id
                    } else {
                        group.name.clone()
                    };
                    include(
                        UsageModelLabel {
                            id: group.id.to_ascii_lowercase(),
                            model,
                            display_name: group.name,
                            provider_name: String::new(),
                        },
                        &selector,
                    );
                }
            }
        }
        Ok(resolved)
    }
}

#[cfg(test)]
mod tests;
