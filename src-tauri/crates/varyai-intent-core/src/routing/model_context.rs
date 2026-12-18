//! Public model facts are refreshed off the forwarding path and never select an account.
use super::context::Metadata;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

// Public maker declarations remain available when discovery is offline or blocked.
// See third_party/models-dev/NOTICE.md for the snapshot and license.
pub fn bundled() -> &'static Catalog {
    static CATALOG: std::sync::OnceLock<Catalog> = std::sync::OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("../../resources/reasoning-capabilities.json"))
            .map(|value| parse(&value))
            .unwrap_or_default()
    })
}

#[cfg(not(any(test, feature = "test-support")))]
const MAX_BYTES: usize = 32 * 1024 * 1024;

#[derive(Default, Serialize, Deserialize)]
pub struct Catalog {
    pub fetched_at: i64,
    pub windows: BTreeMap<String, u64>,
    #[serde(default)]
    pub facts: BTreeMap<String, TemplateFacts>,
    #[serde(default)]
    pub capabilities: BTreeMap<String, Value>,
    #[serde(default)]
    pub capability_version: u8,
    #[serde(skip)]
    pub normalized_facts: std::sync::OnceLock<BTreeMap<String, String>>,
    #[serde(skip)]
    pub normalized_windows: std::sync::OnceLock<BTreeMap<String, u64>>,
    #[serde(skip)]
    pub kin_capabilities: std::sync::OnceLock<BTreeMap<String, Value>>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateFacts {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_price: Option<f64>,
    pub maker: bool,
    pub released: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<bool>,
}

pub fn released(value: &Value) -> String {
    value
        .as_str()
        .filter(|s| s.len() == 10 && chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok())
        .unwrap_or_default()
        .into()
}

pub fn parse(value: &Value) -> Catalog {
    let mut counts: BTreeMap<String, BTreeMap<u64, usize>> = BTreeMap::new();
    let mut facts = BTreeMap::new();
    let mut capabilities: BTreeMap<String, BTreeMap<String, (usize, bool, Value)>> =
        BTreeMap::new();
    for (pid, provider) in value.as_object().into_iter().flatten() {
        for (id, model) in provider
            .get("models")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            let maker = model["canonical_model_id"]
                .as_str()
                .and_then(|id| id.split_once('/'))
                .map(|(maker, _)| maker.to_ascii_lowercase());
            let own = maker.is_some_and(|maker| {
                let pid = pid.to_ascii_lowercase();
                (pid == maker || pid.starts_with(&format!("{maker}-"))) && !pid.contains("-plan")
            });
            let output = model["cost"]["output"]
                .as_f64()
                .filter(|n| n.is_finite() && *n >= 0.0);
            if super::effort::Capability::has_reasoning_declaration(model) && id.len() <= 256 {
                let capability = super::effort::Capability::parse(model).declaration();
                if let Ok(key) = serde_json::to_string(&capability) {
                    let names = [Some(id.as_str()), model["canonical_model_id"].as_str()]
                        .into_iter()
                        .flatten()
                        .filter(|name| name.len() <= 256 && !name.chars().any(char::is_control))
                        .map(super::types::same_model)
                        .collect::<std::collections::BTreeSet<_>>();
                    for name in names {
                        let candidates = capabilities.entry(name).or_default();
                        let vote =
                            candidates
                                .entry(key.clone())
                                .or_insert((0, false, capability.clone()));
                        vote.0 += 1;
                        vote.1 |= own;
                    }
                }
            }
            if own && output.is_some_and(|n| n > 0.0) && id.len() <= 256 {
                let fact = TemplateFacts {
                    output_price: output,
                    maker: true,
                    released: released(&model["release_date"]),
                    images: model["modalities"]["input"]
                        .as_array()
                        .filter(|m| !m.is_empty())
                        .map(|m| m.iter().any(|v| v.as_str() == Some("image"))),
                    reasoning: model["reasoning"].as_bool(),
                };
                for name in [Some(id.as_str()), model["canonical_model_id"].as_str()]
                    .into_iter()
                    .flatten()
                {
                    let bare = name.rsplit('/').next().unwrap_or(name);
                    facts.entry(bare.to_owned()).or_insert_with(|| fact.clone());
                }
            }
            let limit = &model["limit"];
            let input = Metadata::parse(&json!({"context_window": limit["input"]})).context_window;
            let context =
                Metadata::parse(&json!({"context_window": limit["context"]})).context_window;
            let window = match (input, context) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            if let Some(n) = window.filter(|_| id.len() <= 256) {
                let bare = id.rsplit('/').next().unwrap_or(id);
                *counts
                    .entry(bare.to_owned())
                    .or_default()
                    .entry(n)
                    .or_default() += 1;
            }
        }
    }
    Catalog {
        fetched_at: chrono::Utc::now().timestamp(),
        facts,
        capability_version: 1,
        capabilities: capabilities
            .into_iter()
            .filter_map(|(id, candidates)| {
                let maker = candidates.values().any(|(_, maker, _)| *maker);
                let mut ranked = candidates
                    .into_values()
                    .filter(|(_, own, _)| !maker || *own)
                    .collect::<Vec<_>>();
                ranked.sort_by_key(|(count, _, _)| std::cmp::Reverse(*count));
                let winner = ranked.first()?;
                if ranked.get(1).is_some_and(|next| next.0 == winner.0) {
                    return None;
                }
                Some((id, winner.2.clone()))
            })
            .collect(),
        windows: counts
            .into_iter()
            .filter_map(|(id, counts)| {
                counts
                    .into_iter()
                    .max_by_key(|(n, count)| (*count, *n))
                    .map(|(n, _)| (id, n))
            })
            .collect(),
        ..Catalog::default()
    }
}

impl Catalog {
    pub fn facts(&self, model: &str) -> Option<&TemplateFacts> {
        let bare = model.rsplit('/').next().unwrap_or(model);
        self.facts.get(bare).or_else(|| {
            let normalized = super::types::same_model(bare);
            let index = self.normalized_facts.get_or_init(|| {
                let mut index = BTreeMap::new();
                for id in self.facts.keys() {
                    // Preserve the first sorted spelling used by the previous scan.
                    index
                        .entry(super::types::same_model(id))
                        .or_insert_with(|| id.clone());
                }
                index
            });
            index.get(&normalized).and_then(|id| self.facts.get(id))
        })
    }
    pub fn window(&self, model: &str) -> Option<u64> {
        self.windows.get(model).copied().or_else(|| {
            let leaf = model.rsplit('/').next()?;
            self.windows.get(leaf).copied().or_else(|| {
                for (open, close) in [('(', ')'), ('[', ']')] {
                    if let Some((base, suffix)) =
                        leaf.strip_suffix(close).and_then(|s| s.rsplit_once(open))
                    {
                        let base_window = self.windows.get(base).copied();
                        if base_window.is_some() {
                            let suffix = suffix.to_ascii_lowercase();
                            if let Some(n) = suffix
                                .strip_suffix('m')
                                .and_then(|s| s.parse::<u64>().ok())
                                .and_then(|n| n.checked_mul(1_000_000))
                                .or_else(|| {
                                    suffix
                                        .strip_suffix('k')
                                        .and_then(|s| s.parse::<u64>().ok())
                                        .and_then(|n| n.checked_mul(1000))
                                })
                            {
                                return Metadata::parse(&json!({"context_window":n}))
                                    .context_window;
                            }
                            if matches!(
                                suffix.as_str(),
                                "none"
                                    | "minimal"
                                    | "low"
                                    | "medium"
                                    | "high"
                                    | "xhigh"
                                    | "max"
                                    | "ultra"
                            ) {
                                return base_window;
                            }
                        }
                    }
                }
                let normalized = super::types::same_model(leaf);
                let index = self.normalized_windows.get_or_init(|| {
                    let mut index: BTreeMap<String, u64> = BTreeMap::new();
                    for (id, n) in &self.windows {
                        index
                            .entry(super::types::same_model(id))
                            .and_modify(|smallest| *smallest = (*smallest).min(*n))
                            .or_insert(*n);
                    }
                    index
                });
                index.get(&normalized).copied()
            })
        })
    }

    /// Borrows reasoning levels from the newest thinking model sharing the same
    /// versionless family shape (e.g. `gpt-6.3-sol` from `gpt-6.2-sol`), so new
    /// releases keep effort options even before catalog snapshots catch up.
    pub fn kin_capability(&self, key: &str) -> Option<&Value> {
        type KinRank = (String, Vec<u64>, String);
        let shape = versionless(key)?;
        let index = self.kin_capabilities.get_or_init(|| {
            let mut best: BTreeMap<String, (KinRank, Value)> = BTreeMap::new();
            for (id, cap) in &self.capabilities {
                let Some(shape) = versionless(id) else {
                    continue;
                };
                let Some(reasoning_cap) = reasoning_only(cap) else {
                    continue;
                };
                let released = self
                    .facts(id)
                    .map(|fact| fact.released.clone())
                    .unwrap_or_default();
                let rank = (released, version_numbers(id), id.clone());
                let replace = best
                    .get(&shape)
                    .is_none_or(|(existing_rank, _)| rank > *existing_rank);
                if replace {
                    best.insert(shape, (rank, reasoning_cap));
                }
            }
            best.into_iter()
                .map(|(shape, (_, cap))| (shape, cap))
                .collect()
        });
        index.get(&shape)
    }
}

fn is_version_token(token: &str) -> bool {
    let trimmed = token.strip_prefix('v').unwrap_or(token);
    !trimmed.is_empty() && trimmed.bytes().all(|b| b.is_ascii_digit())
}

pub fn versionless(normalized_id: &str) -> Option<String> {
    let mut parts = Vec::new();
    let mut versioned = false;
    let mut named = false;
    for token in normalized_id.split('-').filter(|s| !s.is_empty()) {
        if is_version_token(token) {
            versioned = true;
            if parts.last() != Some(&"#") {
                parts.push("#");
            }
        } else {
            named = true;
            parts.push(token);
        }
    }
    (versioned && named).then(|| parts.join("-"))
}

fn version_numbers(normalized_id: &str) -> Vec<u64> {
    normalized_id
        .split('-')
        .filter(|s| is_version_token(s))
        .filter_map(|s| s.strip_prefix('v').unwrap_or(s).parse::<u64>().ok())
        .collect()
}

fn reasoning_only(cap: &Value) -> Option<Value> {
    let parsed = super::effort::Capability::parse(cap);
    if parsed.quiet || parsed.levels.is_empty() {
        return None;
    }
    let mut entry = json!({
        "reasoningLevels": parsed.levels,
        "reasoning": true,
    });
    if let Some(default_level) = &parsed.default_level {
        entry["defaultReasoningLevel"] = json!(default_level);
    }
    Some(entry)
}

#[cfg(not(any(test, feature = "test-support")))]
pub async fn catalog_at(path: std::path::PathBuf, refresh: bool) -> Catalog {
    let read_path = path.clone();
    let cached = tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let file = std::fs::File::open(read_path).ok()?;
        let mut bytes = Vec::new();
        file.take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() > MAX_BYTES {
            return None;
        }
        let cached: Catalog = serde_json::from_slice(&bytes).ok()?;
        if cached.windows.len() > 100_000
            || cached.capabilities.len() > 100_000
            || cached.capabilities.iter().any(|(id, entry)| {
                id.len() > 256
                    || id.chars().any(char::is_control)
                    || !super::effort::Capability::has_reasoning_declaration(entry)
                    || super::effort::Capability::parse(entry).declaration() != *entry
            })
            || cached.facts.len() > 100_000
            || cached.facts.iter().any(|(id, fact)| {
                id.len() > 256
                    || id.chars().any(char::is_control)
                    || fact.output_price.is_some_and(|n| !n.is_finite() || n < 0.0)
                    || (!fact.released.is_empty() && released(&json!(fact.released)).is_empty())
            })
            || cached.windows.iter().any(|(id, n)| {
                id.len() > 256
                    || Metadata::parse(&json!({"context_window":n}))
                        .context_window
                        .is_none()
            })
        {
            return None;
        }
        Some(cached)
    })
    .await
    .ok()
    .flatten()
    .unwrap_or_default();
    let age = chrono::Utc::now()
        .timestamp()
        .saturating_sub(cached.fetched_at);
    if !refresh || ((0..86400).contains(&age) && cached.capability_version == 1) {
        return cached;
    }
    let fetch = async {
        let client = varyai_proxy_core::http_client::get_without_redirects().ok()?;
        let mut response = client
            .get("https://models.dev/api.json")
            .timeout(std::time::Duration::from_secs(15))
            .send()
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.ok()? {
            if bytes.len().saturating_add(chunk.len()) > MAX_BYTES {
                return None;
            }
            bytes.extend_from_slice(&chunk);
        }
        let value = serde_json::from_slice::<Value>(&bytes).ok()?;
        let catalog = parse(&value);
        (!catalog.windows.is_empty()).then_some(catalog)
    };
    let Some(updated) = tokio::time::timeout(std::time::Duration::from_secs(20), fetch)
        .await
        .ok()
        .flatten()
    else {
        return cached;
    };
    if let Ok(bytes) = serde_json::to_vec(&updated) {
        let _ = tokio::task::spawn_blocking(move || {
            varyai_agent_configs::fs_io::atomic_write_private(&path, &bytes)
        })
        .await;
    }
    updated
}

pub fn enrich_settings(settings_config: &mut Value, official: bool, catalog: &Catalog) {
    let public = settings_config
        .pointer("/modelCatalog/models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let id = entry["model"].as_str()?;
            let key = super::types::same_model(if official {
                id
            } else {
                super::model_preferences::same_as(entry).unwrap_or(id)
            });
            catalog
                .capabilities
                .get(&key)
                .or_else(|| bundled().capabilities.get(&key))
                .or_else(|| catalog.kin_capability(&key))
                .or_else(|| bundled().kin_capability(&key))
                .map(|capability| (id.to_owned(), capability.clone()))
        })
        .collect::<serde_json::Map<_, _>>();
    // Only existing exact model rows receive effort facts. This neither adds
    // account models nor grants capacities from another account's catalog.
    settings_config["routingPublicCapabilities"] = json!(public);
    let facts = settings_config
        .pointer("/modelCatalog/models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let id = entry["model"].as_str()?;
            let vendor = catalog.facts(id).or_else(|| {
                super::model_preferences::same_as(entry).and_then(|id| catalog.facts(id))
            });
            let price = entry
                .get("pricing")
                .or_else(|| entry.get("price"))
                .or_else(|| entry.get("cost"));
            let own_price = price
                .and_then(|p| {
                    p["output"]
                        .as_f64()
                        .or_else(|| p["output"].as_str()?.parse::<f64>().ok())
                })
                .filter(|n| n.is_finite() && *n >= 0.0);
            let capability = super::effort::Capability::parse(entry);
            let fact = TemplateFacts {
                output_price: vendor.and_then(|f| f.output_price).or(own_price),
                maker: vendor.is_some_and(|f| f.maker),
                released: vendor
                    .map(|f| f.released.clone())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| released(&entry["release_date"])),
                images: capability.images.or_else(|| vendor.and_then(|f| f.images)),
                reasoning: capability
                    .quiet
                    .then_some(false)
                    .or_else(|| entry["reasoning"].as_bool())
                    .or_else(|| (!capability.levels.is_empty()).then_some(!capability.quiet))
                    .or_else(|| vendor.and_then(|f| f.reasoning)),
            };
            Some((id.to_owned(), json!(fact)))
        })
        .collect::<serde_json::Map<_, _>>();
    settings_config["routingModelFacts"] = json!(facts);
    // ChatGPT capacities are account/plan-scoped; API catalog guesses cannot enlarge them.
    if official {
        return;
    }
    let mut models = settings_config
        .pointer("/modelCatalog/models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|e| e["model"].as_str())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if let Some(model) = settings_config["config"]
        .as_str()
        .and_then(|s| s.parse::<toml::Value>().ok())
        .and_then(|v| v.get("model")?.as_str().map(str::to_owned))
    {
        models.push(model);
    }
    let windows = models
        .iter()
        .filter_map(|model| {
            catalog
                .window(model)
                .or_else(|| {
                    settings_config
                        .pointer("/modelCatalog/models")?
                        .as_array()?
                        .iter()
                        .find(|entry| entry["model"].as_str() == Some(model))
                        .and_then(super::model_preferences::same_as)
                        .and_then(|id| catalog.window(id))
                })
                .map(|n| (model.clone(), json!({"context_window":n})))
        })
        .collect::<serde_json::Map<_, _>>();
    if !settings_config["routingContext"].is_object() {
        settings_config["routingContext"] = json!({});
    }
    settings_config["routingContext"]["models"] = json!(windows);
}
