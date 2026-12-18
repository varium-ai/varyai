use std::collections::BTreeMap;
use std::fmt;

use serde::de::{MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::AgentId;

/// Flat-JSON boolean map keyed by [`AgentId`].
///
/// Serializes as a flat JSON object (`{"claude": true, "trae-intl": false, ...}`)
/// while accepting legacy key aliases (`"claudeDesktop"`, `"claude_desktop"`,
/// `"grok"`, etc.) on deserialization and ignoring unrecognized keys so old
/// configurations remain readable across upgrades.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AgentFlags {
    inner: BTreeMap<AgentId, bool>,
}

impl AgentFlags {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_pairs(pairs: impl IntoIterator<Item = (AgentId, bool)>) -> Self {
        Self {
            inner: pairs.into_iter().collect(),
        }
    }

    pub fn get(&self, id: AgentId) -> bool {
        self.inner.get(&id).copied().unwrap_or(false)
    }

    pub fn get_or(&self, id: AgentId, default: bool) -> bool {
        self.inner.get(&id).copied().unwrap_or(default)
    }

    pub fn set(&mut self, id: AgentId, enabled: bool) {
        self.inner.insert(id, enabled);
    }

    pub fn any_enabled(&self) -> bool {
        self.inner.values().any(|enabled| *enabled)
    }

    pub fn iter(&self) -> impl Iterator<Item = (AgentId, bool)> + '_ {
        self.inner.iter().map(|(&id, &enabled)| (id, enabled))
    }
}

impl Serialize for AgentFlags {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.inner.len()))?;
        for (&id, &value) in &self.inner {
            map.serialize_entry(id.as_str(), &value)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for AgentFlags {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct FlagsVisitor;

        impl<'de> Visitor<'de> for FlagsVisitor {
            type Value = AgentFlags;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object mapping Agent IDs to booleans")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Self::Value, A::Error> {
                let mut inner = BTreeMap::new();
                while let Some((key, value)) = access.next_entry::<String, serde_json::Value>()? {
                    if let (Some(id), Some(flag)) = (AgentId::parse(&key), value.as_bool()) {
                        inner.insert(id, flag);
                    }
                }
                Ok(AgentFlags { inner })
            }
        }

        deserializer.deserialize_map(FlagsVisitor)
    }
}

/// Flat-JSON map keyed by [`AgentId`] with alias-tolerant deserialization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentMap<T> {
    inner: BTreeMap<AgentId, T>,
}

impl<T> Default for AgentMap<T> {
    fn default() -> Self {
        Self {
            inner: BTreeMap::new(),
        }
    }
}

impl<T> AgentMap<T> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, id: AgentId) -> Option<&T> {
        self.inner.get(&id)
    }

    pub fn get_mut(&mut self, id: AgentId) -> Option<&mut T> {
        self.inner.get_mut(&id)
    }

    pub fn insert(&mut self, id: AgentId, value: T) -> Option<T> {
        self.inner.insert(id, value)
    }

    pub fn remove(&mut self, id: AgentId) -> Option<T> {
        self.inner.remove(&id)
    }

    pub fn contains_key(&self, id: AgentId) -> bool {
        self.inner.contains_key(&id)
    }

    pub fn len(&self) -> usize {
        self.inner.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (AgentId, &T)> {
        self.inner.iter().map(|(&id, value)| (id, value))
    }
}

impl<T: Serialize> Serialize for AgentMap<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.inner.len()))?;
        for (&id, value) in &self.inner {
            map.serialize_entry(id.as_str(), value)?;
        }
        map.end()
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for AgentMap<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct MapVisitor<T>(std::marker::PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for MapVisitor<T> {
            type Value = AgentMap<T>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object keyed by Agent IDs")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Self::Value, A::Error> {
                let mut inner = BTreeMap::new();
                while let Some(key) = access.next_key::<String>()? {
                    if let Some(id) = AgentId::parse(&key) {
                        let value = access.next_value::<T>()?;
                        inner.insert(id, value);
                    } else {
                        let _ = access.next_value::<serde::de::IgnoredAny>()?;
                    }
                }
                Ok(AgentMap { inner })
            }
        }

        deserializer.deserialize_map(MapVisitor(std::marker::PhantomData))
    }
}
