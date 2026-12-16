//! Private immutable JSON copies with conservative, pre-build payload accounting.
//!
//! Rebuild by logical length: `Value::clone` can inherit spare IndexMap capacity.
//! Node/entry charges cover the pinned serde_json/indexmap representation, not
//! allocator bookkeeping, process RSS, physical OOM recovery or zeroization.
use super::{
    payload_budget::{PayloadBudget, Reservation},
    payload_metadata::PayloadVec,
    tokenization::TokenError,
};
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::fmt;
use std::io::{self, Write};

const MAX_DEPTH: usize = 64;
pub const NODE_BYTES: usize = 128;
// For locked indexmap 2.13: bucket storage plus rounded hash indices/control
// bytes, even for small maps. Never clone the source's potentially sparse table.
const ENTRY_BYTES: usize = 512;
const _: () = assert!(std::mem::size_of::<Value>() <= NODE_BYTES);
const _: () = assert!(4 * std::mem::size_of::<Value>() <= 512);

// No Debug/Serialize/Clone, mutable borrow or unguarded extraction.
pub struct PayloadJson {
    // Field order releases all JSON allocations before their reservation.
    value: Value,
    reservation: Reservation,
    budget: PayloadBudget,
}

// A frozen, allocation-free projection of the final enriched request.
// Missing fields are selected before sizing; both passes traverse identical borrows.
pub const CHAT_ENRICHMENT_FIELDS: [&str; 8] = [
    "name",
    "namespace",
    "arguments",
    "input",
    "status",
    "execution",
    "reasoning_content",
    "reasoning",
];
#[derive(Clone, Copy)]
pub struct ProjectedItem<'a> {
    pub value: &'a Value,
    pub cached: Option<&'a Value>,
    pub missing: u8,
}
#[derive(Clone, Copy)]
pub enum JsonProjection<'a> {
    Value(&'a Value),
    Namespace(NamespaceProjection<'a>),
    NamespaceTools(&'a NamespacePlan<'a>),
    FlatText(StackToolName),
    Text(&'a str),
    PromptCache {
        body: &'a Value,
        key: &'a str,
    },
    Body {
        body: &'a Value,
        items: &'a [ProjectedItem<'a>],
    },
    Input(&'a [ProjectedItem<'a>]),
    Item(ProjectedItem<'a>),
}
impl<'a> JsonProjection<'a> {
    fn fields(
        self,
        mut visit: impl FnMut(&'a str, Self) -> Result<(), TokenError>,
    ) -> Result<usize, TokenError> {
        if let Self::Namespace(projected) = self {
            return projected.fields(visit);
        }
        let (value, additions) = match self {
            Self::Body { body, .. } | Self::PromptCache { body, .. } => (body, None),
            Self::Item(item) => (item.value, Some(item)),
            _ => return Err(TokenError::RedactionFailed),
        };
        let fields = value.as_object().ok_or(TokenError::RedactionFailed)?;
        let mut count = 0usize;
        for (key, value) in fields {
            let projected = if let Self::PromptCache { key: text, .. } = self {
                if key == "prompt_cache_key" {
                    Self::Text(text)
                } else {
                    Self::Value(value)
                }
            } else if let Self::Body { items, .. } = self {
                if key == "input" {
                    Self::Input(items)
                } else {
                    Self::Value(value)
                }
            } else if let Some(item) = additions {
                let selected = CHAT_ENRICHMENT_FIELDS
                    .iter()
                    .position(|field| *field == key)
                    .filter(|index| item.missing & (1u8 << index) != 0);
                Self::Value(
                    selected
                        .and_then(|_| item.cached.and_then(|cached| cached.get(key)))
                        .unwrap_or(value),
                )
            } else {
                Self::Value(value)
            };
            visit(key, projected)?;
            count = count.checked_add(1).ok_or(TokenError::CapacityExceeded)?;
        }
        if let Self::PromptCache { key, .. } = self {
            if !fields.contains_key("prompt_cache_key") {
                visit("prompt_cache_key", Self::Text(key))?;
                count = count.checked_add(1).ok_or(TokenError::CapacityExceeded)?;
            }
        }
        if let Some(item) = additions {
            if let Some(cached) = item.cached.and_then(Value::as_object) {
                // Match the cache field order used by the legacy retain/extend path.
                for (key, value) in cached {
                    if !fields.contains_key(key)
                        && CHAT_ENRICHMENT_FIELDS
                            .iter()
                            .position(|field| *field == key)
                            .is_some_and(|index| item.missing & (1u8 << index) != 0)
                    {
                        visit(key, Self::Value(value))?;
                        count = count.checked_add(1).ok_or(TokenError::CapacityExceeded)?;
                    }
                }
            }
        }
        Ok(count)
    }
}

// Borrowed request-only namespace plans. Container backing is charged by PayloadVec;
// stack names contain no heap allocation or restoration authority.
use varyai_protocol_transforms::shared_types::StackToolName;
struct NamespaceTool<'a> {
    value: &'a Value,
    flat: Option<StackToolName>,
    keep: bool,
}
struct NamespaceOwner<'a> {
    namespace: &'a str,
    name: &'a str,
    flat: StackToolName,
}
pub struct NamespacePlan<'a> {
    tools: PayloadVec<NamespaceTool<'a>>,
    owners: PayloadVec<NamespaceOwner<'a>>,
}
impl<'a> NamespacePlan<'a> {
    pub fn new(body: &'a Value, budget: PayloadBudget) -> Result<Option<Self>, TokenError> {
        let Some(tools) = body.get("tools").and_then(Value::as_array) else {
            return Ok(None);
        };
        if !tools
            .iter()
            .any(|tool| tool.get("type").and_then(Value::as_str) == Some("namespace"))
        {
            return Ok(None);
        }
        let mut top = PayloadVec::new(budget.clone())?;
        let mut plan = Self {
            tools: PayloadVec::new(budget.clone())?,
            owners: PayloadVec::new(budget.clone())?,
        };
        for tool in tools {
            if matches!(
                tool.get("type").and_then(Value::as_str),
                Some("function" | "custom")
            ) {
                if let Some(name) = tool
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                {
                    top.push(name)?;
                }
            }
        }
        top.sort_unstable_by(|a, b| a.cmp(b));
        let mut indices = PayloadVec::new(budget)?;
        for tool in tools {
            if tool.get("type").and_then(Value::as_str) != Some("namespace") {
                plan.tools.push(NamespaceTool {
                    value: tool,
                    flat: None,
                    keep: true,
                })?;
                continue;
            }
            let Some(namespace) = tool.get("name").and_then(Value::as_str).map(str::trim) else {
                continue;
            };
            let Some(children) = tool
                .get("tools")
                .or_else(|| tool.get("children"))
                .and_then(Value::as_array)
            else {
                continue;
            };
            for child in children {
                if child.get("type").and_then(Value::as_str) != Some("function") {
                    continue;
                }
                let Some(name) = child
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                else {
                    continue;
                };
                let flat =
                    StackToolName::new(namespace, name).ok_or(TokenError::CapacityExceeded)?;
                if !namespace.is_empty() {
                    if top.as_slice().binary_search(&flat.as_str()).is_ok() {
                        return Err(TokenError::RedactionFailed);
                    }
                    plan.owners.push(NamespaceOwner {
                        namespace,
                        name,
                        flat,
                    })?;
                }
                indices.push(plan.tools.len())?;
                plan.tools.push(NamespaceTool {
                    value: child,
                    flat: Some(flat),
                    keep: true,
                })?;
            }
        }
        plan.owners
            .sort_unstable_by(|a, b| a.flat.as_str().cmp(b.flat.as_str()));
        for pair in plan.owners.as_slice().windows(2) {
            if pair[0].flat.as_str() == pair[1].flat.as_str()
                && (pair[0].namespace != pair[1].namespace || pair[0].name != pair[1].name)
            {
                return Err(TokenError::RedactionFailed);
            }
        }
        let key = |index: usize| {
            plan.tools.as_slice()[index]
                .flat
                .as_ref()
                .map(StackToolName::as_str)
                .unwrap_or("")
        };
        indices.sort_unstable_by(|a, b| key(*a).cmp(key(*b)).then(a.cmp(b)));
        for pair in indices.as_slice().windows(2) {
            let a = plan.tools.as_slice()[pair[0]]
                .flat
                .as_ref()
                .map(StackToolName::as_str);
            let b = plan.tools.as_slice()[pair[1]]
                .flat
                .as_ref()
                .map(StackToolName::as_str);
            if a == b {
                if let Some(tool) = plan.tools.get_mut(pair[1]) {
                    tool.keep = false;
                }
            }
        }
        Ok(Some(plan))
    }
    fn rewrite(&self, value: &Value) -> Option<StackToolName> {
        let namespace = value.get("namespace")?.as_str()?.trim();
        let name = value.get("name")?.as_str()?.trim();
        if namespace.is_empty() || name.is_empty() {
            return None;
        }
        let flat = StackToolName::new(namespace, name)?;
        let index = self
            .owners
            .as_slice()
            .binary_search_by(|owner| owner.flat.as_str().cmp(flat.as_str()))
            .ok()?;
        let owner = &self.owners.as_slice()[index];
        (owner.namespace == namespace && owner.name == name).then_some(flat)
    }
}
#[derive(Clone, Copy)]
enum NamespaceMode {
    Root,
    History,
    Call,
    Lift(StackToolName),
}
#[derive(Clone, Copy)]
pub struct NamespaceProjection<'a> {
    value: &'a Value,
    plan: &'a NamespacePlan<'a>,
    mode: NamespaceMode,
}
impl<'a> NamespaceProjection<'a> {
    fn fields(
        self,
        mut visit: impl FnMut(&'a str, JsonProjection<'a>) -> Result<(), TokenError>,
    ) -> Result<usize, TokenError> {
        let fields = self.value.as_object().ok_or(TokenError::RedactionFailed)?;
        let recursive = matches!(self.mode, NamespaceMode::History)
            && self.value.get("type").and_then(Value::as_str) != Some("function_call");
        let rewrite = match self.mode {
            NamespaceMode::Lift(flat) => Some(flat),
            NamespaceMode::Call | NamespaceMode::History if !recursive => {
                self.plan.rewrite(self.value)
            }
            _ => None,
        };
        let remove_namespace = rewrite.is_some() && !matches!(self.mode, NamespaceMode::Lift(_));
        let mut count = 0;
        // serde_json's legacy remove uses swap_remove: the last field moves
        // into the removed namespace slot. Preserve that observable byte order.
        let removed = remove_namespace
            .then(|| fields.keys().position(|key| key == "namespace"))
            .flatten();
        for (index, (key, value)) in fields.iter().enumerate() {
            let (key, value) = if let Some(removed) = removed {
                if index == fields.len() - 1 {
                    continue;
                }
                if index == removed {
                    fields
                        .iter()
                        .next_back()
                        .ok_or(TokenError::RedactionFailed)?
                } else {
                    (key, value)
                }
            } else {
                (key, value)
            };
            let projected = if key == "name" && rewrite.is_some() {
                JsonProjection::FlatText(rewrite.ok_or(TokenError::RedactionFailed)?)
            } else if matches!(self.mode, NamespaceMode::Root) && key == "tools" {
                JsonProjection::NamespaceTools(self.plan)
            } else if matches!(self.mode, NamespaceMode::Root) && key == "tool_choice" {
                if value.get("type").and_then(Value::as_str) == Some("namespace") {
                    JsonProjection::Text("auto")
                } else {
                    JsonProjection::Namespace(Self {
                        value,
                        mode: NamespaceMode::Call,
                        ..self
                    })
                }
            } else if (matches!(self.mode, NamespaceMode::Root) && key == "input") || recursive {
                JsonProjection::Namespace(Self {
                    value,
                    mode: NamespaceMode::History,
                    ..self
                })
            } else {
                JsonProjection::Value(value)
            };
            visit(key, projected)?;
            count += 1;
        }
        Ok(count)
    }
}

// Frozen tail semantics: P(merge(P(source), patch)). The first filter is
// represented by visible source membership, not by an intermediate tree.
// Arrays retain the nearest object-key context, just like the legacy filter.
#[derive(Clone, Copy)]
struct OutboundTail<'a> {
    source: &'a Value,
    patch: Option<&'a Value>,
    schema_names: bool,
    root: bool,
    preserve_native_messages: bool,
    native_messages: bool,
}

impl<'a> OutboundTail<'a> {
    fn selected(self) -> Result<Self, TokenError> {
        match self.patch {
            Some(patch) if !(self.source.is_object() && patch.is_object()) => {
                // Legacy replacement compares the already-filtered source with
                // the raw patch. Value equality preserves signed-zero bytes on
                // no-op replacements, including inside whole-array patches.
                let mut nodes = 0;
                let unchanged = self.filtered_equals(patch, 0, &mut nodes)?;
                Ok(Self {
                    source: if unchanged { self.source } else { patch },
                    patch: None,
                    ..self
                })
            }
            _ => Ok(self),
        }
    }

    fn filtered_equals(
        self,
        raw: &Value,
        depth: usize,
        nodes: &mut usize,
    ) -> Result<bool, TokenError> {
        if depth > MAX_DEPTH {
            return Err(TokenError::CapacityExceeded);
        }
        *nodes += 1;
        match (self.source, raw) {
            (Value::Object(source), Value::Object(patch)) => {
                let mut visible = 0;
                for (key, value) in source {
                    if !self.visible(key) {
                        continue;
                    }
                    visible += 1;
                    let Some(raw) = patch.get(key) else {
                        return Ok(false);
                    };
                    let child = Self {
                        source: value,
                        patch: None,
                        schema_names: matches!(
                            key.as_str(),
                            "properties" | "patternProperties" | "definitions" | "$defs"
                        ),
                        root: false,
                        ..self
                    };
                    if !child.filtered_equals(raw, depth + 1, nodes)? {
                        return Ok(false);
                    }
                }
                Ok(visible == patch.len())
            }
            (Value::Array(source), Value::Array(patch)) => {
                if source.len() != patch.len() {
                    return Ok(false);
                }
                for (source, raw) in source.iter().zip(patch) {
                    if !(Self {
                        source,
                        patch: None,
                        root: false,
                        ..self
                    })
                    .filtered_equals(raw, depth + 1, nodes)?
                    {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            // Container mismatches must not recurse via unbounded Value equality.
            (Value::Object(_) | Value::Array(_), _) | (_, Value::Object(_) | Value::Array(_)) => {
                Ok(false)
            }
            (source, raw) => Ok(source == raw),
        }
    }

    fn visible(self, key: &str) -> bool {
        !key.starts_with('_') || self.schema_names || self.native_messages
    }

    fn patch_field(self, key: &str) -> Option<&'a Value> {
        if self.root && key == "stream" {
            None
        } else {
            self.patch.and_then(|patch| patch.get(key))
        }
    }

    fn child(self, key: &str) -> Result<Self, TokenError> {
        let source = self.source.get(key).filter(|_| self.visible(key));
        let patch = self.patch_field(key);
        let (source, patch) = match (source, patch) {
            (Some(source), patch) => (source, patch),
            (None, Some(patch)) => (patch, None),
            (None, None) => return Err(TokenError::RedactionFailed),
        };
        Ok(Self {
            source,
            patch,
            schema_names: matches!(
                key,
                "properties" | "patternProperties" | "definitions" | "$defs"
            ),
            root: false,
            native_messages: self.native_messages
                || (self.preserve_native_messages && self.root && key == "messages"),
            ..self
        })
    }

    // Sorting uses a separately precharged plan of borrowed keys. No owned
    // path/key copies, uncharged sorting Vec, or arbitrary comparison limit.
    fn keys(self, budget: &PayloadBudget) -> Result<PayloadVec<&'a str>, TokenError> {
        let source = self.source.as_object().ok_or(TokenError::RedactionFailed)?;
        let patch = self.patch.and_then(Value::as_object);
        let mut keys = PayloadVec::new(budget.clone())?;
        for key in source
            .keys()
            .chain(patch.into_iter().flat_map(|map| map.keys()))
        {
            if self.visible(key) && !(self.root && key == "stream" && !source.contains_key(key)) {
                keys.push(key.as_str())?;
            }
        }
        keys.sort_unstable_by(|left, right| left.cmp(right));
        keys.dedup_by(|left, right| *left == *right);
        Ok(keys)
    }
}

/// A borrowed string-value target in one exact immutable source tree.
/// No owned text, formatting, serialization or mutable authority is exposed.
pub struct JsonStringReplacement<'a> {
    pub target: &'a Value,
    pub text: &'a str,
}

// Source identity selects exact targets; dynamic visitation remains budget-owned.
struct Replacements<'a, 'b> {
    edits: &'a [JsonStringReplacement<'b>],
    targets: Option<super::payload_metadata::PayloadVec<(usize, usize, bool)>>,
    inline: [(usize, usize, bool); 4],
    matched: usize,
}

impl<'a, 'b> Replacements<'a, 'b> {
    fn new(edits: &'a [JsonStringReplacement<'b>]) -> Result<Self, TokenError> {
        Self::with_budget(edits, PayloadBudget::default())
    }

    fn with_budget(
        edits: &'a [JsonStringReplacement<'b>],
        budget: PayloadBudget,
    ) -> Result<Self, TokenError> {
        if edits.iter().any(|edit| !edit.target.is_string()) {
            return Err(TokenError::RedactionFailed);
        }
        let mut owner = Self {
            edits,
            targets: None,
            inline: [(0, 0, false); 4],
            matched: 0,
        };
        if edits.len() > owner.inline.len() {
            let mut targets = super::payload_metadata::PayloadVec::new(budget)?;
            for (index, edit) in edits.iter().enumerate() {
                targets.push((std::ptr::from_ref(edit.target) as usize, index, false))?;
            }
            targets.sort_unstable_by(|a, b| a.0.cmp(&b.0));
            owner.targets = Some(targets);
        } else {
            for (index, edit) in edits.iter().enumerate() {
                owner.inline[index] = (std::ptr::from_ref(edit.target) as usize, index, false);
            }
            owner.inline[..edits.len()].sort_unstable_by_key(|entry| entry.0);
        }
        if owner
            .entries()
            .windows(2)
            .any(|pair| pair[0].0 == pair[1].0)
        {
            return Err(TokenError::RedactionFailed);
        }
        Ok(owner)
    }

    fn entries(&self) -> &[(usize, usize, bool)] {
        self.targets
            .as_ref()
            .map_or(&self.inline[..self.edits.len().min(4)], |targets| {
                targets.as_slice()
            })
    }

    fn text<'v>(&mut self, value: &'v Value, original: &'v str) -> Result<&'v str, TokenError>
    where
        'b: 'v,
    {
        let address = std::ptr::from_ref(value) as usize;
        let Ok(index) = self
            .entries()
            .binary_search_by_key(&address, |entry| entry.0)
        else {
            return Ok(original);
        };
        let entry = match self.targets.as_mut() {
            Some(targets) => targets.get_mut(index),
            None => self.inline.get_mut(index),
        };
        let (_, edit, seen) = entry.ok_or(TokenError::RedactionFailed)?;
        if *seen {
            return Err(TokenError::RedactionFailed);
        }
        *seen = true;
        self.matched += 1;
        Ok(self.edits[*edit].text)
    }

    fn complete(&self) -> Result<(), TokenError> {
        if self.matched != self.edits.len() {
            return Err(TokenError::RedactionFailed);
        }
        Ok(())
    }
}

struct Size {
    bytes: usize,
    nodes: usize,
    limit: usize,
}

impl Size {
    fn add(&mut self, bytes: usize) -> Result<(), TokenError> {
        self.bytes = self
            .bytes
            .checked_add(bytes)
            .filter(|next| *next <= self.limit && *next <= isize::MAX as usize)
            .ok_or(TokenError::CapacityExceeded)?;
        Ok(())
    }

    fn value(
        &mut self,
        value: &Value,
        depth: usize,
        replacements: &mut Replacements<'_, '_>,
    ) -> Result<(), TokenError> {
        if depth > MAX_DEPTH {
            return Err(TokenError::CapacityExceeded);
        }
        self.nodes += 1;
        self.add(NODE_BYTES)?;
        match value {
            Value::String(text) => self.add(replacements.text(value, text)?.len())?,
            // Count the encoded length without allocating, including if a future
            // feature-unified Number stores its representation in a String.
            Value::Number(number) => {
                serde_json::to_writer(self, number).map_err(|_| TokenError::CapacityExceeded)?
            }
            Value::Array(values) => {
                for value in values {
                    self.value(value, depth + 1, replacements)?;
                }
            }
            Value::Object(fields) => {
                self.add(
                    fields
                        .len()
                        .checked_mul(ENTRY_BYTES)
                        .ok_or(TokenError::CapacityExceeded)?,
                )?;
                for (key, value) in fields {
                    self.add(key.len())?;
                    self.value(value, depth + 1, replacements)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl Write for Size {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.add(bytes.len())
            .map_err(|_| io::Error::other("JSON payload capacity exceeded"))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl PayloadJson {
    /// Build the filtered, canonical, overridden final tree directly. Invalid
    /// non-object override roots are ignored, matching the legacy entry point.
    pub fn try_outbound_tail(
        source: &Value,
        patch: Option<&Value>,
        budget: PayloadBudget,
        local_limit: usize,
    ) -> Result<Self, TokenError> {
        Self::try_outbound_tail_with_native_messages(source, patch, budget, local_limit, false)
    }

    pub fn try_anthropic_outbound_tail(
        source: &Value,
        patch: Option<&Value>,
        budget: PayloadBudget,
        local_limit: usize,
    ) -> Result<Self, TokenError> {
        Self::try_outbound_tail_with_native_messages(source, patch, budget, local_limit, true)
    }

    fn try_outbound_tail_with_native_messages(
        source: &Value,
        patch: Option<&Value>,
        budget: PayloadBudget,
        local_limit: usize,
        preserve_native_messages: bool,
    ) -> Result<Self, TokenError> {
        fn size(
            tail: OutboundTail<'_>,
            state: &mut Size,
            depth: usize,
            budget: &PayloadBudget,
        ) -> Result<(), TokenError> {
            let tail = tail.selected()?;
            if tail.native_messages && tail.patch.is_none() {
                return state.value(tail.source, depth, &mut Replacements::new(&[])?);
            }
            if depth > MAX_DEPTH {
                return Err(TokenError::CapacityExceeded);
            }
            match tail.source {
                Value::Object(_) => {
                    state.nodes += 1;
                    state.add(NODE_BYTES)?;
                    let keys = tail.keys(budget)?;
                    for &key in keys.as_slice() {
                        state.add(ENTRY_BYTES)?;
                        state.add(key.len())?;
                        size(tail.child(key)?, state, depth + 1, budget)?;
                    }
                }
                Value::Array(values) => {
                    state.nodes += 1;
                    state.add(NODE_BYTES)?;
                    for value in values {
                        size(
                            OutboundTail {
                                source: value,
                                patch: None,
                                root: false,
                                ..tail
                            },
                            state,
                            depth + 1,
                            budget,
                        )?;
                    }
                }
                value => state.value(value, depth, &mut Replacements::new(&[])?)?,
            }
            Ok(())
        }
        let tail = OutboundTail {
            source,
            patch: patch.filter(|patch| patch.is_object()),
            schema_names: false,
            root: true,
            preserve_native_messages,
            native_messages: false,
        };
        let mut sizing = Size {
            bytes: 0,
            nodes: 0,
            limit: local_limit,
        };
        size(tail, &mut sizing, 0, &budget)?;
        let mut owner = Self {
            value: Value::Null,
            reservation: budget.reserve(sizing.bytes)?,
            budget,
        };
        #[cfg(any(test, feature = "test-support"))]
        owner.observe(test_support::Phase::BeforeBuild)?;
        owner.value = owner.rebuild_outbound_tail(tail)?;
        #[cfg(any(test, feature = "test-support"))]
        owner.observe(test_support::Phase::AfterBuild)?;
        Ok(owner)
    }

    fn rebuild_outbound_tail(&self, tail: OutboundTail<'_>) -> Result<Value, TokenError> {
        let tail = tail.selected()?;
        if tail.native_messages && tail.patch.is_none() {
            // Keep provider-native fields and signed block order without a second tree.
            return self.rebuild(tail.source, &mut Replacements::new(&[])?);
        }
        match tail.source {
            Value::Object(_) => {
                let keys = tail.keys(&self.budget)?;
                #[cfg(any(test, feature = "test-support"))]
                self.observe(test_support::Phase::BeforeAllocation)?;
                let mut fields = Map::with_capacity(keys.len());
                for &key in keys.as_slice() {
                    fields.insert(
                        self.text(key)?,
                        self.rebuild_outbound_tail(tail.child(key)?)?,
                    );
                }
                Ok(Value::Object(fields))
            }
            Value::Array(values) => {
                #[cfg(any(test, feature = "test-support"))]
                self.observe(test_support::Phase::BeforeAllocation)?;
                let mut output = Vec::new();
                output
                    .try_reserve_exact(values.len())
                    .map_err(|_| TokenError::Unavailable)?;
                if output.capacity() > values.len() {
                    return Err(TokenError::CapacityExceeded);
                }
                for value in values {
                    output.push(self.rebuild_outbound_tail(OutboundTail {
                        source: value,
                        patch: None,
                        root: false,
                        ..tail
                    })?);
                }
                Ok(Value::Array(output))
            }
            value => self.rebuild(value, &mut Replacements::new(&[])?),
        }
    }

    /// Rebuild only existing string values selected by source-node identity.
    /// Edits are frozen borrows; their metadata/owner accounting belongs to caller.
    pub fn try_with_replacements(
        value: &Value,
        edits: &[JsonStringReplacement<'_>],
        budget: PayloadBudget,
        local_limit: usize,
    ) -> Result<Self, TokenError> {
        let mut replacements = Replacements::with_budget(edits, budget.clone())?;
        let mut size = Size {
            bytes: 0,
            nodes: 0,
            limit: local_limit,
        };
        size.value(value, 0, &mut replacements)?;
        replacements.complete()?;
        for entry in &mut replacements.inline {
            entry.2 = false;
        }
        if let Some(targets) = &mut replacements.targets {
            for index in 0..targets.len() {
                if let Some(entry) = targets.get_mut(index) {
                    entry.2 = false;
                }
            }
        }
        replacements.matched = 0;
        // Preflight validated every target and the complete final-tree charge.
        // The validated lookup remains charged while the candidate is built.
        let mut owner = Self {
            value: Value::Null,
            reservation: budget.reserve(size.bytes)?,
            budget,
        };
        #[cfg(any(test, feature = "test-support"))]
        owner.observe(test_support::Phase::BeforeBuild)?;
        owner.value = owner.rebuild(value, &mut replacements)?;
        replacements.complete()?;
        #[cfg(any(test, feature = "test-support"))]
        owner.observe(test_support::Phase::AfterBuild)?;
        Ok(owner)
    }

    /// Freeze the final key and reserve the whole independent candidate before building.
    /// Preserve source field order on replacement and append a missing field last.
    pub fn try_with_prompt_cache_key(
        body: &Value,
        key: &str,
        budget: PayloadBudget,
        local_limit: usize,
    ) -> Result<Self, TokenError> {
        Self::try_from_projection(
            JsonProjection::PromptCache { body, key },
            budget,
            local_limit,
        )
    }

    pub fn try_namespace_body(
        body: &Value,
        budget: PayloadBudget,
        local_limit: usize,
    ) -> Result<Option<Self>, TokenError> {
        let Some(plan) = NamespacePlan::new(body, budget.clone())? else {
            return Ok(None);
        };
        Self::try_from_projection(
            JsonProjection::Namespace(NamespaceProjection {
                value: body,
                plan: &plan,
                mode: NamespaceMode::Root,
            }),
            budget,
            local_limit,
        )
        .map(Some)
    }

    pub fn try_from_projection(
        projection: JsonProjection<'_>,
        budget: PayloadBudget,
        local_limit: usize,
    ) -> Result<Self, TokenError> {
        fn size(
            projection: JsonProjection<'_>,
            state: &mut Size,
            depth: usize,
        ) -> Result<(), TokenError> {
            if let JsonProjection::Value(value) = projection {
                return state.value(value, depth, &mut Replacements::new(&[])?);
            }
            if let JsonProjection::Namespace(projected) = projection {
                if !projected.value.is_object()
                    && (!projected.value.is_array()
                        || !matches!(projected.mode, NamespaceMode::History))
                {
                    return state.value(projected.value, depth, &mut Replacements::new(&[])?);
                }
            }
            if let JsonProjection::Item(item) = projection {
                if item.cached.is_none() {
                    return state.value(item.value, depth, &mut Replacements::new(&[])?);
                }
            }
            if depth > MAX_DEPTH {
                return Err(TokenError::CapacityExceeded);
            }
            state.nodes += 1;
            state.add(NODE_BYTES)?;
            if let JsonProjection::Text(text) = projection {
                return state.add(text.len());
            }
            if let JsonProjection::FlatText(text) = projection {
                return state.add(text.as_str().len());
            }
            if let JsonProjection::NamespaceTools(plan) = projection {
                for tool in plan.tools.as_slice().iter().filter(|tool| tool.keep) {
                    let item = match tool.flat {
                        Some(flat) => JsonProjection::Namespace(NamespaceProjection {
                            value: tool.value,
                            plan,
                            mode: NamespaceMode::Lift(flat),
                        }),
                        None => JsonProjection::Value(tool.value),
                    };
                    size(item, state, depth + 1)?;
                }
            } else if let JsonProjection::Namespace(projected) = projection {
                if let Some(items) = projected.value.as_array() {
                    for value in items {
                        size(
                            JsonProjection::Namespace(NamespaceProjection { value, ..projected }),
                            state,
                            depth + 1,
                        )?;
                    }
                } else {
                    projection.fields(|key, value| {
                        state.add(ENTRY_BYTES)?;
                        state.add(key.len())?;
                        size(value, state, depth + 1)
                    })?;
                }
            } else if let JsonProjection::Input(items) = projection {
                for item in items {
                    size(JsonProjection::Item(*item), state, depth + 1)?;
                }
            } else {
                projection.fields(|key, value| {
                    state.add(ENTRY_BYTES)?;
                    state.add(key.len())?;
                    size(value, state, depth + 1)
                })?;
            }
            Ok(())
        }
        let mut sizing = Size {
            bytes: 0,
            nodes: 0,
            limit: local_limit,
        };
        size(projection, &mut sizing, 0)?;
        let mut owner = Self {
            value: Value::Null,
            reservation: budget.reserve(sizing.bytes)?,
            budget,
        };
        #[cfg(any(test, feature = "test-support"))]
        owner.observe(test_support::Phase::BeforeBuild)?;
        owner.value = owner.rebuild_projection(projection)?;
        #[cfg(any(test, feature = "test-support"))]
        owner.observe(test_support::Phase::AfterBuild)?;
        Ok(owner)
    }

    fn rebuild_projection(&self, projection: JsonProjection<'_>) -> Result<Value, TokenError> {
        if let JsonProjection::Value(value) = projection {
            return self.rebuild(value, &mut Replacements::new(&[])?);
        }
        if let JsonProjection::Text(text) = projection {
            return Ok(Value::String(self.text(text)?));
        }
        if let JsonProjection::FlatText(text) = projection {
            return Ok(Value::String(self.text(text.as_str())?));
        }
        if let JsonProjection::Namespace(projected) = projection {
            if !projected.value.is_object()
                && (!projected.value.is_array()
                    || !matches!(projected.mode, NamespaceMode::History))
            {
                return self.rebuild(projected.value, &mut Replacements::new(&[])?);
            }
        }
        if let JsonProjection::Item(item) = projection {
            if item.cached.is_none() {
                return self.rebuild(item.value, &mut Replacements::new(&[])?);
            }
        }
        #[cfg(any(test, feature = "test-support"))]
        self.observe(test_support::Phase::BeforeAllocation)?;
        if let JsonProjection::NamespaceTools(plan) = projection {
            let count = plan
                .tools
                .as_slice()
                .iter()
                .filter(|tool| tool.keep)
                .count();
            let mut values = Vec::new();
            values
                .try_reserve_exact(count)
                .map_err(|_| TokenError::Unavailable)?;
            if values.capacity() > count {
                return Err(TokenError::CapacityExceeded);
            }
            for tool in plan.tools.as_slice().iter().filter(|tool| tool.keep) {
                let item = match tool.flat {
                    Some(flat) => JsonProjection::Namespace(NamespaceProjection {
                        value: tool.value,
                        plan,
                        mode: NamespaceMode::Lift(flat),
                    }),
                    None => JsonProjection::Value(tool.value),
                };
                values.push(self.rebuild_projection(item)?);
            }
            return Ok(Value::Array(values));
        }
        if let JsonProjection::Namespace(projected) = projection {
            if let Some(items) = projected.value.as_array() {
                let mut values = Vec::new();
                values
                    .try_reserve_exact(items.len())
                    .map_err(|_| TokenError::Unavailable)?;
                if values.capacity() > items.len() {
                    return Err(TokenError::CapacityExceeded);
                }
                for value in items {
                    values.push(self.rebuild_projection(JsonProjection::Namespace(
                        NamespaceProjection { value, ..projected },
                    ))?);
                }
                return Ok(Value::Array(values));
            }
        }
        if let JsonProjection::Input(items) = projection {
            let mut values = Vec::new();
            values
                .try_reserve_exact(items.len())
                .map_err(|_| TokenError::Unavailable)?;
            if values.capacity() > items.len() {
                return Err(TokenError::CapacityExceeded);
            }
            for item in items {
                values.push(self.rebuild_projection(JsonProjection::Item(*item))?);
            }
            Ok(Value::Array(values))
        } else {
            let count = projection.fields(|_, _| Ok(()))?;
            let mut fields = Map::with_capacity(count);
            projection.fields(|key, value| {
                fields.insert(self.text(key)?, self.rebuild_projection(value)?);
                Ok(())
            })?;
            Ok(Value::Object(fields))
        }
    }

    pub fn try_from_value(
        value: &Value,
        budget: PayloadBudget,
        local_limit: usize,
    ) -> Result<Self, TokenError> {
        Self::try_with_replacements(value, &[], budget, local_limit)
    }

    pub fn try_from_str(
        encoded: &str,
        budget: PayloadBudget,
        local_limit: usize,
    ) -> Result<Self, TokenError> {
        let (retained, scratch_bytes) = decoded_charges(encoded, local_limit)?;
        let mut owner = Self {
            value: Value::Null,
            reservation: budget.reserve(retained)?,
            budget,
        };
        // Declared after owner: parser locals and scratch are destroyed before
        // owner on error. Completed JSON is retained under its own reservation.
        let scratch = owner.budget.reserve(scratch_bytes)?;
        #[cfg(any(test, feature = "test-support"))]
        owner.observe(test_support::Phase::BeforeParse)?;
        {
            // Reject duplicate keys before Value's decoder can overwrite them.
            let mut parser = serde_json::Deserializer::from_str(encoded);
            UniqueJson::deserialize(&mut parser)
                .and_then(|_| parser.end())
                .map_err(|_| TokenError::RedactionFailed)?;
        }
        owner.value = serde_json::from_str::<PlainJson>(encoded)
            .map_err(|_| TokenError::RedactionFailed)?
            .0;
        #[cfg(any(test, feature = "test-support"))]
        owner.observe(test_support::Phase::AfterParse)?;
        drop(scratch);
        Ok(owner)
    }

    /// Transfer the tree and its charge together to a private lifetime owner.
    /// The caller must release the tree before dropping the reservation.
    pub fn into_parts(self) -> (Value, Reservation) {
        let Self {
            value, reservation, ..
        } = self;
        (value, reservation)
    }

    pub fn as_value(&self) -> &Value {
        &self.value
    }

    fn text(&self, text: &str) -> Result<String, TokenError> {
        #[cfg(any(test, feature = "test-support"))]
        self.observe(test_support::Phase::BeforeAllocation)?;
        let mut copy = String::new();
        copy.try_reserve_exact(text.len())
            .map_err(|_| TokenError::Unavailable)?;
        if copy.capacity() > text.len() {
            return Err(TokenError::CapacityExceeded);
        }
        copy.push_str(text);
        Ok(copy)
    }

    fn rebuild(
        &self,
        value: &Value,
        replacements: &mut Replacements<'_, '_>,
    ) -> Result<Value, TokenError> {
        Ok(match value {
            Value::Null => Value::Null,
            Value::Bool(value) => Value::Bool(*value),
            Value::Number(value) => {
                #[cfg(any(test, feature = "test-support"))]
                self.observe(test_support::Phase::BeforeAllocation)?;
                Value::Number(value.clone())
            }
            Value::String(text) => Value::String(self.text(replacements.text(value, text)?)?),
            Value::Array(values) => {
                #[cfg(any(test, feature = "test-support"))]
                self.observe(test_support::Phase::BeforeAllocation)?;
                let mut copy = Vec::new();
                copy.try_reserve_exact(values.len())
                    .map_err(|_| TokenError::Unavailable)?;
                if copy.capacity() > values.len() {
                    return Err(TokenError::CapacityExceeded);
                }
                for value in values {
                    copy.push(self.rebuild(value, replacements)?);
                }
                Value::Array(copy)
            }
            Value::Object(fields) => {
                #[cfg(any(test, feature = "test-support"))]
                self.observe(test_support::Phase::BeforeAllocation)?;
                // serde_json exposes no fallible map reservation. Its allocation
                // remains bounded and fully precharged, but OOM may still abort.
                let mut copy = Map::with_capacity(fields.len());
                for (key, value) in fields {
                    copy.insert(self.text(key)?, self.rebuild(value, replacements)?);
                }
                Value::Object(copy)
            }
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    fn observe(&self, phase: test_support::Phase) -> Result<(), TokenError> {
        test_support::emit(test_support::Observation {
            phase,
            charged: self.reservation.bytes(),
            used: self.budget.used(),
        })
    }
}

#[cfg(any(test, feature = "test-support"))]
pub mod test_support {
    use std::{cell::RefCell, marker::PhantomData, rc::Rc};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Phase {
        BeforeBuild,
        BeforeAllocation,
        AfterBuild,
        BeforeParse,
        AfterParse,
    }

    #[derive(Clone, Copy, Debug)]
    pub struct Observation {
        pub phase: Phase,
        pub charged: usize,
        pub used: usize,
    }

    pub enum Action {
        Continue,
        Fail,
    }

    type Hook = Box<dyn FnMut(Observation) -> Action>;
    thread_local! {
        static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
    }

    pub struct HookGuard {
        previous: Option<Hook>,
        _thread_bound: PhantomData<Rc<()>>,
    }

    impl Drop for HookGuard {
        fn drop(&mut self) {
            HOOK.with(|slot| slot.replace(self.previous.take()));
        }
    }

    pub fn install(hook: impl FnMut(Observation) -> Action + 'static) -> HookGuard {
        HookGuard {
            previous: HOOK.with(|slot| slot.replace(Some(Box::new(hook)))),
            _thread_bound: PhantomData,
        }
    }
    pub fn emit(observation: Observation) -> Result<(), super::TokenError> {
        HOOK.with(
            |slot| match slot.borrow_mut().as_mut().map(|hook| hook(observation)) {
                Some(Action::Fail) => Err(super::TokenError::Unavailable),
                _ => Ok(()),
            },
        )
    }
}

// Conservative charge for pinned serde_json parsing, not a JSON grammar parser.
// Keys count as lexical nodes too. 512/node covers Vec's minimum four Value
// slots and geometric growth; 1024/entry covers indexmap bucket/hash growth.
// The scratch charge covers one live parser, escaped-string scratch, duplicate
// key strings/HashSet tables, and realloc old/new peaks. No parser is concurrent.
fn decoded_charges(encoded: &str, local_limit: usize) -> Result<(usize, usize), TokenError> {
    // Keep the single-document ceiling in step with the capture-side entity
    // limit: the peak check below (retained + scratch against `local_limit`)
    // is the real memory bound, so the document ceiling only rejects documents
    // no capture buffer could have delivered anyway.
    let (mut nodes, mut entries, mut depth) = (0usize, 0usize, 0usize);
    let (mut quoted, mut escaped, mut primitive) = (false, false, false);
    for byte in encoded.bytes() {
        if quoted {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
            continue;
        }
        match byte {
            b'"' => {
                nodes += 1;
                quoted = true;
                primitive = false;
            }
            b'[' | b'{' => {
                nodes += 1;
                depth += 1;
                if depth > MAX_DEPTH {
                    return Err(TokenError::CapacityExceeded);
                }
                primitive = false;
            }
            b']' | b'}' => {
                depth = depth.saturating_sub(1);
                primitive = false;
            }
            b':' => {
                entries += 1;
                primitive = false;
            }
            b',' | b' ' | b'\t' | b'\r' | b'\n' => {
                primitive = false;
            }
            _ if !primitive => {
                nodes += 1;
                primitive = true;
            }
            _ => {}
        }
        if nodes > isize::MAX as usize || entries > isize::MAX as usize {
            return Err(TokenError::CapacityExceeded);
        }
    }
    let retained = nodes
        .checked_mul(node_charge(encoded.len()))
        .and_then(|n| {
            entries
                .checked_mul(entry_charge(encoded.len()))
                .and_then(|entries| n.checked_add(entries))
        })
        .and_then(|n| n.checked_add(encoded.len()))
        .ok_or(TokenError::CapacityExceeded)?;
    let scratch = encoded
        .len()
        .checked_mul(4)
        .and_then(|n| {
            entries
                .checked_mul(scratch_entry_charge(encoded.len()))
                .and_then(|entries| n.checked_add(entries))
        })
        .and_then(|n| n.checked_add(1024))
        .ok_or(TokenError::CapacityExceeded)?;
    retained
        .checked_add(scratch)
        .filter(|peak| *peak <= local_limit && *peak <= isize::MAX as usize)
        .ok_or(TokenError::CapacityExceeded)?;
    Ok((retained, scratch))
}

/// Per-node charge bounds one `serde_json::Value` node plus its string data with
/// a safety margin. The wide-document margin assumes large payloads where the
/// fixed overhead per node is negligible; a streamed answer is thousands of tiny
/// frames, for which that margin inflated the charge ~100x over real memory and
/// exhausted the pool on legitimately long replies. The small-document tier
/// still covers the measured worst case per node (a nested singleton array
/// reserves `capacity * size_of::<Value>()` bytes, measured at 288B here), with
/// headroom for Vec growth, but no longer multiplies it by the wide margin.
const SMALL_DOCUMENT_BYTES: usize = 8 * 1024;
const WIDE_NODE_CHARGE: usize = 512;
const WIDE_ENTRY_CHARGE: usize = 1024;
const WIDE_SCRATCH_ENTRY_CHARGE: usize = 512;
const SMALL_NODE_CHARGE: usize = 384;
const SMALL_ENTRY_CHARGE: usize = 256;
const SMALL_SCRATCH_ENTRY_CHARGE: usize = 128;

fn node_charge(encoded_len: usize) -> usize {
    if encoded_len <= SMALL_DOCUMENT_BYTES {
        SMALL_NODE_CHARGE
    } else {
        WIDE_NODE_CHARGE
    }
}

fn entry_charge(encoded_len: usize) -> usize {
    if encoded_len <= SMALL_DOCUMENT_BYTES {
        SMALL_ENTRY_CHARGE
    } else {
        WIDE_ENTRY_CHARGE
    }
}

fn scratch_entry_charge(encoded_len: usize) -> usize {
    if encoded_len <= SMALL_DOCUMENT_BYTES {
        SMALL_SCRATCH_ENTRY_CHARGE
    } else {
        WIDE_SCRATCH_ENTRY_CHARGE
    }
}

// Decode only ordinary JSON: Value::deserialize recognizes private serde sentinel
// map keys under raw_value and can invisibly reparse a string outside preflight.
// Recurse through this visitor instead, keeping all keys and string values literal.
struct PlainJson(Value);

impl<'de> Deserialize<'de> for PlainJson {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct PlainVisitor;
        impl<'de> Visitor<'de> for PlainVisitor {
            type Value = PlainJson;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("ordinary JSON")
            }

            fn visit_bool<E: de::Error>(self, value: bool) -> Result<PlainJson, E> {
                Ok(PlainJson(Value::Bool(value)))
            }
            fn visit_i64<E: de::Error>(self, value: i64) -> Result<PlainJson, E> {
                Ok(PlainJson(Value::Number(value.into())))
            }
            fn visit_u64<E: de::Error>(self, value: u64) -> Result<PlainJson, E> {
                Ok(PlainJson(Value::Number(value.into())))
            }
            fn visit_f64<E: de::Error>(self, value: f64) -> Result<PlainJson, E> {
                serde_json::Number::from_f64(value)
                    .map(|number| PlainJson(Value::Number(number)))
                    .ok_or_else(|| de::Error::custom("invalid JSON number"))
            }
            fn visit_str<E: de::Error>(self, value: &str) -> Result<PlainJson, E> {
                Ok(PlainJson(Value::String(value.to_owned())))
            }
            fn visit_string<E: de::Error>(self, value: String) -> Result<PlainJson, E> {
                Ok(PlainJson(Value::String(value)))
            }
            fn visit_unit<E: de::Error>(self) -> Result<PlainJson, E> {
                Ok(PlainJson(Value::Null))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<PlainJson, A::Error> {
                let mut values = Vec::new();
                while let Some(value) = sequence.next_element::<PlainJson>()? {
                    values.push(value.0);
                }
                Ok(PlainJson(Value::Array(values)))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut object: A) -> Result<PlainJson, A::Error> {
                let mut fields = Map::new();
                while let Some(key) = object.next_key::<String>()? {
                    fields.insert(key, object.next_value::<PlainJson>()?.0);
                }
                Ok(PlainJson(Value::Object(fields)))
            }
        }
        deserializer.deserialize_any(PlainVisitor)
    }
}

// Validate uniqueness without materializing numeric values. Rewrites preserve
// original numeric lexemes rather than serializing decoded Value numbers.
struct UniqueJson;

impl<'de> Deserialize<'de> for UniqueJson {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct UniqueVisitor;
        impl<'de> Visitor<'de> for UniqueVisitor {
            type Value = UniqueJson;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("JSON without duplicate object keys")
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> Result<UniqueJson, E> {
                Ok(UniqueJson)
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<UniqueJson, E> {
                Ok(UniqueJson)
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> Result<UniqueJson, E> {
                Ok(UniqueJson)
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<UniqueJson, E> {
                Ok(UniqueJson)
            }
            fn visit_str<E: de::Error>(self, _: &str) -> Result<UniqueJson, E> {
                Ok(UniqueJson)
            }
            fn visit_unit<E: de::Error>(self) -> Result<UniqueJson, E> {
                Ok(UniqueJson)
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<UniqueJson, A::Error> {
                while sequence.next_element::<UniqueJson>()?.is_some() {}
                Ok(UniqueJson)
            }

            fn visit_map<A: MapAccess<'de>>(self, mut object: A) -> Result<UniqueJson, A::Error> {
                let mut keys = std::collections::HashSet::new();
                while let Some(key) = object.next_key::<String>()? {
                    if !keys.insert(key) {
                        return Err(de::Error::custom("duplicate JSON key"));
                    }
                    object.next_value::<UniqueJson>()?;
                }
                Ok(UniqueJson)
            }
        }
        deserializer.deserialize_any(UniqueVisitor)
    }
}

#[cfg(test)]
mod prompt_cache_tests {
    use super::*;
    use serde_json::json;
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn guarded_prompt_cache_projection_matches_legacy_exact_bytes_and_order() {
        for source in [
            json!({"model":"synthetic", "nested":[{"z":-0.0,"a":"quoted\ntext"}]}),
            json!({"first":1,"prompt_cache_key":"old","last":2}),
            json!({"prompt_cache_key":{"replaced":[1,2]},"last":-0.0}),
        ] {
            for key in ["", "synthetic-key", "Unicode-缓存-\"\\\n"] {
                let before = serde_json::to_vec(&source).expect("synthetic source");
                let mut legacy = source.clone();
                legacy["prompt_cache_key"] = json!(key);
                let budget = PayloadBudget::with_limit(1024 * 1024);
                let output = PayloadJson::try_with_prompt_cache_key(
                    &source,
                    key,
                    budget.clone(),
                    budget.limit(),
                )
                .expect("synthetic candidate");
                assert_eq!(
                    serde_json::to_vec(output.as_value()).expect("output"),
                    serde_json::to_vec(&legacy).expect("legacy")
                );
                assert_eq!(serde_json::to_vec(&source).expect("unchanged"), before);
                drop(output);
                assert_eq!(budget.used(), 0);
            }
        }
    }

    #[test]
    fn guarded_prompt_cache_exact_capacity_overlap_and_preconstruction_refusal() {
        let source = json!({"nested":[{"text":"p".repeat(1024)}],"prompt_cache_key":"old"});
        let key = "synthetic-key".repeat(64);
        let measure = PayloadBudget::with_limit(1024 * 1024);
        let output =
            PayloadJson::try_with_prompt_cache_key(&source, &key, measure.clone(), measure.limit())
                .expect("measure");
        let charge = measure.used();
        drop(output);
        let mut expected = source.clone();
        expected["prompt_cache_key"] = json!(key);
        let copy = PayloadJson::try_from_value(&expected, measure.clone(), measure.limit())
            .expect("independent measure");
        assert_eq!(
            measure.used(),
            charge,
            "same full-tree accounting, not a string-only charge"
        );
        drop(copy);
        for (limit, local_limit, success) in [
            (charge, charge, true),
            (charge - 1, charge, false),
            (charge, charge - 1, false),
        ] {
            let budget = PayloadBudget::with_limit(limit);
            let builds = Rc::new(Cell::new(0));
            let seen = builds.clone();
            let hook = test_support::install(move |event| {
                if event.phase == test_support::Phase::BeforeBuild {
                    seen.set(seen.get() + 1);
                }
                test_support::Action::Continue
            });
            let result =
                PayloadJson::try_with_prompt_cache_key(&source, &key, budget.clone(), local_limit);
            assert_eq!(result.is_ok(), success);
            assert_eq!(
                builds.get(),
                usize::from(success),
                "refuse before candidate construction"
            );
            drop(result);
            drop(hook);
            assert_eq!(budget.used(), 0);
        }
        let source_owner = PayloadJson::try_from_value(&source, measure.clone(), measure.limit())
            .expect("source owner");
        let source_charge = measure.used();
        let output = PayloadJson::try_with_prompt_cache_key(
            source_owner.as_value(),
            &key,
            measure.clone(),
            measure.limit(),
        )
        .expect("overlap");
        assert_eq!(measure.used(), source_charge + charge);
        drop(output);
        assert_eq!(measure.used(), source_charge);
        drop(source_owner);
        assert_eq!(measure.used(), 0);
        for invalid in [json!(null), json!("not an object"), json!([])] {
            assert!(matches!(
                PayloadJson::try_with_prompt_cache_key(
                    &invalid,
                    &key,
                    measure.clone(),
                    measure.limit()
                ),
                Err(TokenError::RedactionFailed)
            ));
            assert_eq!(measure.used(), 0);
        }
    }

    #[test]
    fn guarded_prompt_cache_every_candidate_allocation_failure_rolls_back() {
        use test_support::{Action, Phase};
        let source = json!({"a":["text",{"b":"nested"}],"prompt_cache_key":"old", "last":true});
        let before = source.to_string();
        let budget = PayloadBudget::with_limit(1024 * 1024);
        let calls = Rc::new(Cell::new(0));
        let seen = calls.clone();
        let hook = test_support::install(move |event| {
            if event.phase == Phase::BeforeAllocation {
                seen.set(seen.get() + 1);
            }
            Action::Continue
        });
        let output = PayloadJson::try_with_prompt_cache_key(
            &source,
            "new-key",
            budget.clone(),
            budget.limit(),
        )
        .expect("count");
        let charge = budget.used();
        drop(output);
        drop(hook);
        assert!(calls.get() > 5);
        for fail_at in 0..=calls.get() + 1 {
            let calls_count = calls.get();
            let seen = Rc::new(Cell::new(0));
            let observed = seen.clone();
            let hook = test_support::install(move |event| {
                assert_eq!(event.charged, charge);
                assert_eq!(event.used, charge);
                if event.phase == Phase::BeforeBuild && fail_at == 0 {
                    return Action::Fail;
                }
                if event.phase == Phase::AfterBuild && fail_at == calls_count + 1 {
                    return Action::Fail;
                }
                if event.phase == Phase::BeforeAllocation {
                    observed.set(observed.get() + 1);
                    if observed.get() == fail_at {
                        return Action::Fail;
                    }
                }
                Action::Continue
            });
            assert!(matches!(
                PayloadJson::try_with_prompt_cache_key(
                    &source,
                    "new-key",
                    budget.clone(),
                    budget.limit()
                ),
                Err(TokenError::Unavailable)
            ));
            drop(hook);
            assert_eq!(budget.used(), 0);
            assert_eq!(source.to_string(), before);
        }
    }
}
