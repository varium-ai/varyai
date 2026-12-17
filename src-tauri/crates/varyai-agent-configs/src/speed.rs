//! Codex service-tier capabilities shared by discovery and client catalogs.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Tier {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
}

impl Tier {
    fn valid(&self) -> bool {
        !self.id.is_empty()
            && self.id.len() <= 64
            && self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            && !self.name.is_empty()
            && self.name.len() <= 160
            && !self.name.chars().any(char::is_control)
            && self.description.len() <= 512
            && !self.description.chars().any(char::is_control)
    }
}

fn named(id: &str) -> Tier {
    let (name, description) = match id {
        "priority" => ("Fast", "Lower latency, increased usage"),
        "ultrafast" => ("Ultrafast", "Lower latency, increased usage"),
        _ => (id, ""),
    };
    Tier {
        id: id.into(),
        name: name.into(),
        description: description.into(),
    }
}

/// Missing capabilities allow the model-family fallback; explicit empty lists do not.
pub fn parse(entry: &Value) -> Option<Vec<Tier>> {
    let raw = entry
        .get("service_tiers")
        .or_else(|| entry.get("serviceTiers"));
    let (raw, legacy) = match raw {
        Some(raw) => (raw, false),
        None => (entry.get("additional_speed_tiers")?, true),
    };
    let mut tiers = Vec::new();
    for value in raw.as_array().into_iter().flatten().take(16) {
        let tier = if let Some(id) = value.as_str() {
            let id = if legacy && id == "fast" {
                "priority"
            } else {
                id
            };
            named(id)
        } else {
            let Some(id) = value.get("id").and_then(Value::as_str) else {
                continue;
            };
            let mut tier = named(id);
            if let Some(name) = value.get("name").and_then(Value::as_str) {
                tier.name = name.into();
            }
            if let Some(description) = value.get("description").and_then(Value::as_str) {
                tier.description = description.into();
            }
            tier
        };
        if tier.valid() && !tiers.iter().any(|previous: &Tier| previous.id == tier.id) {
            tiers.push(tier);
        }
    }
    Some(tiers)
}

pub fn valid(tiers: Option<&[Tier]>) -> bool {
    tiers.is_none_or(|tiers| {
        tiers.len() <= 16
            && tiers.iter().all(Tier::valid)
            && tiers
                .iter()
                .enumerate()
                .all(|(i, tier)| !tiers[..i].iter().any(|other| other.id == tier.id))
    })
}

/// Follow Magpie's GPT fallback using the real upstream ID, never a local alias.
pub fn for_model(declared: Option<&[Tier]>, model: &str) -> Vec<Tier> {
    if let Some(tiers) = declared {
        return tiers.to_vec();
    }
    let slug = model
        .rsplit('/')
        .next()
        .unwrap_or(model)
        .to_ascii_lowercase();
    if slug.starts_with("gpt-")
        || (slug.starts_with('o') && slug.as_bytes().get(1).is_some_and(u8::is_ascii_digit))
    {
        vec![named("priority")]
    } else {
        Vec::new()
    }
}

/// Fit Codex's newer tier only when the target has a known priority fallback.
pub fn fallback_tier(declared: Option<&[Tier]>, model: &str, asked: &str) -> Option<&'static str> {
    if asked != "ultrafast" {
        return None;
    }
    let tiers = for_model(declared, model);
    (tiers.iter().any(|tier| tier.id == "priority")
        && !tiers.iter().any(|tier| tier.id == "ultrafast"))
    .then_some("priority")
}

pub fn advertise(entry: &mut Value, tiers: &[Tier]) {
    entry["service_tiers"] = json!(tiers);
    entry["additional_speed_tiers"] = json!(tiers
        .iter()
        .filter_map(|tier| match tier.id.as_str() {
            "priority" => Some("fast"),
            "ultrafast" => Some("ultrafast"),
            _ => None,
        })
        .collect::<Vec<_>>());
}

