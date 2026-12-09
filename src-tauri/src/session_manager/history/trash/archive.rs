//! Reversible native archive flags. Untagged Claude cards retain the original receipt format.
use super::*;
use serde_json::Value;
use std::io::Write;

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum Archive {
    Claude(claude_desktop::Card),
    Kimi {
        session_id: String,
        created_at: Option<u64>,
        updated_at: Option<u64>,
        was_archived: Option<bool>,
    },
}

pub(super) fn document(home: &Dir, path: &Path) -> Result<(Vec<u8>, Value)> {
    let (parent, name) = files::parent(home, path)?;
    let file = sources::pi::regular(&parent, Path::new(&name))?;
    let (bytes, whole) = compression::prefix(file, path, 8 << 20)?;
    if !whole {
        return Err("sessionHistory.limit");
    }
    let value = serde_json::from_slice(&bytes).map_err(|_| UNSUPPORTED)?;
    Ok((bytes, value))
}

pub(super) fn set_flag(
    home: &Dir,
    path: &Path,
    field: &str,
    archived: Option<bool>,
    matches: impl FnOnce(&Value) -> bool,
) -> Result<()> {
    let (original, mut value) = document(home, path)?;
    if !matches(&value) {
        return Err(STALE);
    }
    if value.get(field).is_some_and(|v| !v.is_boolean()) {
        return Err(STALE);
    }
    if value[field].as_bool() == archived {
        return Ok(());
    }
    let fields = value.as_object_mut().ok_or(STALE)?;
    if let Some(archived) = archived {
        fields.insert(field.into(), Value::Bool(archived));
    } else {
        fields.remove(field);
    }
    let (parent, name) = files::parent(home, path)?;
    let temp = format!(".vary-{}.tmp", Uuid::new_v4());
    let mut file = handoff::pi::new_file(&parent, &temp)?;
    let result = (|| {
        file.write_all(&serde_json::to_vec(&value).map_err(|_| FAILED)?)
            .and_then(|_| file.sync_all())
            .map_err(|_| FAILED)?;
        drop(file);
        if document(home, path)?.0 != original {
            return Err(STALE);
        }
        parent.rename(&temp, &parent, name).map_err(|_| FAILED)
    })();
    if result.is_err() {
        let _ = parent.remove_file(temp);
    }
    result
}

fn kimi_idle(home: &Dir, id: &str) -> Result<()> {
    if files::exists(
        home,
        &Path::new("locks/sessions").join(format!("{id}.lock")),
    )? {
        return Err("sessionHistory.nativeActive");
    }
    Ok(())
}

fn kimi_identity(value: &Value, id: &str) -> bool {
    ["id", "sessionId"]
        .iter()
        .filter_map(|k| value.get(*k))
        .all(|v| v.as_str() == Some(id))
        && (value.get("id").is_some() || value.get("sessionId").is_some())
}

impl Archive {
    pub(super) fn kimi(home: &Dir, f: &FileEntry) -> Result<(Vec<PathBuf>, Option<Self>)> {
        let session = f.path.parent().ok_or(STALE)?;
        if !sources::readonly::recycle_eligible(Agent::Kimi, &f.path)
            || session.file_name().and_then(|s| s.to_str()) != Some(&f.id)
        {
            return Err(STALE);
        }
        kimi_idle(home, &f.id)?;
        let (_, state) = document(home, &f.path)?;
        if !kimi_identity(&state, &f.id) || state.get("archived").is_some_and(|v| !v.is_boolean()) {
            return Err(STALE);
        }
        let card = Self::Kimi {
            session_id: f.id.clone(),
            created_at: state["createdAt"].as_u64(),
            updated_at: state["updatedAt"].as_u64(),
            was_archived: state["archived"].as_bool(),
        };
        Ok((
            vec![session.to_owned()],
            (!compression::packed(&f.path)).then_some(card),
        ))
    }

    pub(super) fn set_archived(&self, home: &Dir, path: &Path, trash: bool) -> Result<()> {
        match self {
            Self::Claude(card) => card.set_archived(home, path, trash),
            Self::Kimi {
                session_id,
                created_at,
                was_archived,
                ..
            } => {
                kimi_idle(home, session_id)?;
                set_flag(
                    home,
                    &path.join("state.json"),
                    "archived",
                    if trash { Some(true) } else { *was_archived },
                    |v| kimi_identity(v, session_id) && v["createdAt"].as_u64() == *created_at,
                )
            }
        }
    }

    pub(super) fn verify_purge(&self, home: &Dir, bin: &Dir, planned: &[PathBuf]) -> Result<()> {
        match self {
            Self::Claude(card) => card.verify_purge(home, bin, planned),
            Self::Kimi {
                session_id,
                created_at,
                updated_at,
                ..
            } => {
                kimi_idle(home, session_id)?;
                let [session] = planned else {
                    return Err(STALE);
                };
                let (root, folder) = if files::exists(home, session)? {
                    (home, session.as_path())
                } else {
                    (bin, Path::new("item-0"))
                };
                let (_, state) = document(root, &folder.join("state.json"))?;
                if !kimi_identity(&state, session_id)
                    || state["createdAt"].as_u64() != *created_at
                    || state["updatedAt"].as_u64() != *updated_at
                    || state["archived"] != true
                {
                    return Err(STALE);
                }
                // Archiving updates state.json and its parent. Other recently written files indicate native activity.
                let (parent, name) = files::parent(root, folder)?;
                let dir = sources::pi::child(&parent, Path::new(&name))?;
                let mut budget = 100_000;
                for entry in dir.entries().map_err(|_| FAILED)? {
                    let name = entry.map_err(|_| FAILED)?.file_name();
                    if name != "state.json" {
                        files::check_idle(&dir, Path::new(&name), &mut budget)?;
                    }
                }
                Ok(())
            }
        }
    }
}
