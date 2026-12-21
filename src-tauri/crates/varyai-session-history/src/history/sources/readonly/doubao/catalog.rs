//! The desktop sidebar caches a separate active conversation list for each profile.
use super::*;
use v8_valueserializer::{Heap, HeapValue, PropertyKey, Value as Js};

pub(super) const DATABASE: &str = "IndexedDB/chrome_doubaowork-chat_0.indexeddb.leveldb";
pub(super) const MARKER: &str = "CURRENT";

#[derive(Clone, Copy)]
struct Field<'a>(&'a Heap, &'a Js);
impl<'a> Field<'a> {
    fn object(self) -> Option<&'a HeapValue> {
        let Js::HeapReference(r) = self.1 else {
            return None;
        };
        r.try_open(self.0)
    }
    fn get(self, name: &str) -> Option<Self> {
        let HeapValue::Object(o) = self.object()? else {
            return None;
        };
        o.properties.iter().find_map(|(k, v)| match k {
            PropertyKey::String(s) if s.to_string() == name => Some(Self(self.0, v)),
            _ => None,
        })
    }
    fn items(self) -> Option<Vec<Self>> {
        match self.object()? {
            HeapValue::DenseArray(a) => Some(
                a.elements
                    .iter()
                    .flatten()
                    .map(|v| Self(self.0, v))
                    .collect(),
            ),
            HeapValue::SparseArray(a) => Some(
                a.properties
                    .iter()
                    .filter_map(|(k, v)| {
                        matches!(k, PropertyKey::U32(_) | PropertyKey::I32(_))
                            .then_some(Self(self.0, v))
                    })
                    .collect(),
            ),
            _ => None,
        }
    }
    fn text(self) -> Option<String> {
        match self.1 {
            Js::String(s) => Some(s.to_string().into_owned()),
            Js::I32(v) => Some(v.to_string()),
            Js::U32(v) => Some(v.to_string()),
            _ => None,
        }
    }
    fn string(self, name: &str) -> Option<String> {
        self.get(name)?.text().filter(|s| !s.is_empty())
    }
}

#[derive(Default)]
pub(super) struct Card {
    pub(super) name: Option<String>,
    pub(super) project: Option<String>,
    pub(super) updated: u64,
}
#[derive(Default)]
pub(super) struct Catalog {
    pub(super) active: HashMap<String, Card>,
    pub(super) archived: HashSet<String>,
    pub(super) complete: bool,
}

fn id(row: Field<'_>) -> Option<String> {
    row.string("conversation_id")
        .or_else(|| row.string("conversationId"))
        .filter(|s| decimal(s))
}
fn card(row: Field<'_>) -> Card {
    let updated = row
        .string("update_time")
        .or_else(|| row.string("updateTime"))
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    Card {
        name: label(row.string("name").as_deref()),
        project: None,
        updated: if updated >= 1_000_000_000_000 {
            updated / 1000
        } else {
            updated
        },
    }
}
fn archived(row: Field<'_>) -> bool {
    row.string("conversation_status")
        .or_else(|| row.string("conversationStatus"))
        .or_else(|| row.string("status"))
        .as_deref()
        == Some("8")
}

// History authorization needs the live store's owner, not sidebar body compatibility.
pub(super) fn owner(home: &Dir, profile: &Path, budget: &mut usize) -> Result<Option<String>> {
    let mut owner = None;
    for (_, bytes) in super::store::current(home, &profile.join(DATABASE), budget)? {
        let (root, heap) = super::store::payload(&bytes)?;
        let row = Field(&heap, &root);
        row.string("schema").ok_or(UNSUPPORTED)?;
        row.get("data").ok_or(UNSUPPORTED)?;
        let uid = row.string("uid").ok_or(UNSUPPORTED)?;
        if owner.as_ref().is_some_and(|previous| previous != &uid) {
            return Err(UNSUPPORTED);
        }
        owner = Some(uid);
    }
    Ok(owner)
}

pub(super) fn read(home: &Dir, profile: &Path, budget: &mut usize) -> Result<Option<Catalog>> {
    let folder = profile.join(DATABASE);
    if home
        .symlink_metadata(&folder)
        .is_err_and(|e| e.kind() == ErrorKind::NotFound)
    {
        return Ok(None);
    }
    let mut result = Catalog::default();
    let mut owner = None;
    let mut overall = None;
    let mut projects = HashMap::new();
    let mut project_ids = HashMap::new();
    let mut secondary = Vec::new();
    let mut unknown_schemas = Vec::new();
    let mut seen_schemas = Vec::new();
    for (seq, bytes) in super::store::current(home, &folder, budget).inspect_err(|&err| {
        log::warn!(
            "[DoubaoHistory] catalog store::current failed profile={profile:?}: {err}"
        );
    })? {
        let (root, heap) = super::store::payload(&bytes).inspect_err(|&err| {
            log::warn!(
                "[DoubaoHistory] catalog store::payload failed profile={profile:?} seq={seq}: {err}"
            );
        })?;
        let row = Field(&heap, &root);
        let schema = row.string("schema").ok_or_else(|| {
            log::warn!("[DoubaoHistory] catalog row missing schema profile={profile:?} seq={seq}");
            UNSUPPORTED
        })?;
        if !seen_schemas.contains(&schema) {
            seen_schemas.push(schema.clone());
        }
        let uid = row.string("uid").ok_or_else(|| {
            log::warn!(
                "[DoubaoHistory] catalog row missing uid profile={profile:?} schema={schema} seq={seq}"
            );
            UNSUPPORTED
        })?;
        if owner.as_ref().is_some_and(|old| old != &uid) {
            log::warn!(
                "[DoubaoHistory] catalog uid mismatch profile={profile:?} schema={schema} seq={seq}"
            );
            return Err(UNSUPPORTED);
        }
        owner = Some(uid);
        let data = row.get("data").ok_or_else(|| {
            log::warn!(
                "[DoubaoHistory] catalog row missing data profile={profile:?} schema={schema} seq={seq}"
            );
            UNSUPPORTED
        })?;
        if schema == "conversation-list-data-project-v4" {
            for group in data
                .get("projects")
                .and_then(Field::items)
                .ok_or(UNSUPPORTED)?
            {
                let info = group.get("project").unwrap_or(group);
                let name = info
                    .string("project_name")
                    .or_else(|| info.string("name"))
                    .and_then(|v| label(Some(&v)));
                if let (Some(pid), Some(name)) = (
                    info.string("project_id")
                        .or_else(|| info.string("projectId")),
                    &name,
                ) {
                    project_ids.insert(pid, name.clone());
                }
                for c in group
                    .get("conversations")
                    .and_then(Field::items)
                    .unwrap_or_default()
                {
                    let id = id(c).ok_or(UNSUPPORTED)?;
                    if let Some(name) = &name {
                        projects.insert(id.clone(), name.clone());
                    }
                    secondary.push((seq, id, archived(c), card(c)));
                }
            }
        } else if schema == "conversation-list-data-device-group-v1" {
            for device in data
                .get("devices")
                .and_then(Field::items)
                .ok_or(UNSUPPORTED)?
            {
                for c in device
                    .get("conversations")
                    .and_then(Field::items)
                    .ok_or(UNSUPPORTED)?
                {
                    secondary.push((seq, id(c).ok_or(UNSUPPORTED)?, archived(c), card(c)));
                }
            }
        } else if matches!(
            schema.as_str(),
            "conversation-list-data-non-device-v1" | "conversation-list-data-non-project-v2"
        ) {
            for c in data
                .get("conversations")
                .and_then(Field::items)
                .ok_or(UNSUPPORTED)?
            {
                secondary.push((seq, id(c).ok_or(UNSUPPORTED)?, archived(c), card(c)));
            }
        } else if schema == "conversation-list-data-overall-v2" {
            if overall.is_some() {
                log::warn!(
                    "[DoubaoHistory] catalog duplicate overall-v2 profile={profile:?} seq={seq}"
                );
                return Err(UNSUPPORTED);
            }
            let mut refs = HashMap::new();
            for v in data
                .get("conversations")
                .and_then(Field::items)
                .ok_or(UNSUPPORTED)?
            {
                let id = id(v).ok_or(UNSUPPORTED)?;
                if archived(v) {
                    result.archived.insert(id);
                    continue;
                }
                if let Some(pid) = v
                    .get("project_reference")
                    .or_else(|| v.get("projectReference"))
                    .and_then(|p| p.string("project_id").or_else(|| p.string("projectId")))
                    .or_else(|| v.string("project_id"))
                    .or_else(|| v.string("projectId"))
                {
                    refs.insert(id.clone(), pid);
                }
                result.active.insert(id, card(v));
            }
            result.complete = matches!(data.get("hasMore").map(|v| v.1), Some(Js::Bool(false)));
            overall = Some((seq, refs));
        } else if !unknown_schemas.contains(&schema) {
            unknown_schemas.push(schema);
        }
    }
    if !unknown_schemas.is_empty() {
        log::warn!(
            "[DoubaoHistory] catalog ignored unknown schemas profile={profile:?}: {unknown_schemas:?}"
        );
    }
    let Some((overall_seq, refs)) = overall else {
        log::warn!(
            "[DoubaoHistory] catalog missing overall-v2 profile={profile:?} seen_schemas={seen_schemas:?}"
        );
        return Ok(None);
    };
    let secondary_count = secondary.len();
    secondary.sort_by_key(|(seq, _, _, _)| *seq);
    for (seq, id, archived, card) in secondary {
        if seq < overall_seq && result.complete {
            continue;
        }
        if archived {
            result.active.remove(&id);
            result.archived.insert(id);
        } else if !result.archived.contains(&id) {
            result.active.entry(id).or_insert(card);
        }
    }
    for (id, c) in &mut result.active {
        c.project = projects
            .remove(id)
            .or_else(|| refs.get(id).and_then(|pid| project_ids.get(pid)).cloned());
    }
    log::info!(
        "[DoubaoHistory] catalog loaded profile={profile:?} schemas={seen_schemas:?} complete={} active={} archived={} secondary={secondary_count}",
        result.complete,
        result.active.len(),
        result.archived.len()
    );
    Ok(Some(result))
}
