//! Claude Desktop's Code and Cowork cards persist the native archive flag.
use super::*;
use serde_json::Value;
use std::io::Write;

#[derive(Serialize, Deserialize)]
pub(super) struct Card {
    local_id: String,
    native_id: String,
    created_at: Option<u64>,
    was_archived: Option<bool>,
}

fn document(home: &Dir, path: &Path) -> Result<(Vec<u8>, Value)> {
    let (parent, name) = files::parent(home, path)?;
    let file = sources::pi::regular(&parent, Path::new(&name))?;
    let (bytes, whole) = compression::prefix(file, path, 8 << 20)?;
    if !whole {
        return Err("sessionHistory.limit");
    }
    let value = serde_json::from_slice(&bytes).map_err(|_| UNSUPPORTED)?;
    Ok((bytes, value))
}

impl Card {
    fn matches(&self, value: &Value) -> bool {
        value["sessionId"].as_str() == Some(&self.local_id)
            && value["cliSessionId"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(&self.local_id)
                == self.native_id
            && value["createdAt"].as_u64() == self.created_at
    }

    pub(super) fn verify_purge(&self, home: &Dir, bin: &Dir, planned: &[PathBuf]) -> Result<()> {
        let path = planned.first().ok_or(STALE)?;
        if files::exists(home, path)? {
            let (_, value) = document(home, path)?;
            if !self.matches(&value) || value["isArchived"] != true {
                return Err(STALE);
            }
        } else if !files::exists(bin, Path::new("item-0"))? {
            return Err(STALE);
        }
        for candidate in self.owned_paths(home, path)? {
            if !planned.contains(&candidate) {
                return Err(STALE);
            }
        }
        Ok(())
    }

    fn owned_paths(&self, home: &Dir, index: &Path) -> Result<Vec<PathBuf>> {
        let logical = compression::logical(index);
        let mut paths = vec![index.to_owned()];
        for twin in compression::variants(logical) {
            if twin != index && files::exists(home, &twin)? {
                if !self.matches(&document(home, &twin)?.1) {
                    return Err(STALE);
                }
                paths.push(twin);
            }
        }
        let base = logical.parent().ok_or(STALE)?;
        if logical.starts_with("local-agent-mode-sessions") {
            let full = base.join(&self.local_id);
            if files::exists(home, &full)? {
                paths.push(full);
            }
            if let Some(id) = self
                .local_id
                .strip_prefix("local_")
                .filter(|v| canonical_id(v))
            {
                let short = &id[..8];
                let folder = base.join(short);
                if files::exists(home, &folder)? {
                    let (parent, _) = files::parent(home, index)?;
                    for (i, item) in parent.entries().map_err(|_| FAILED)?.enumerate() {
                        if i >= 100_000 {
                            return Err("sessionHistory.limit");
                        }
                        let name = item.map_err(|_| FAILED)?.file_name();
                        let name = compression::logical(Path::new(&name));
                        if let Some(other) = name.file_stem().and_then(|v| v.to_str()) {
                            if other != self.local_id
                                && name.extension().is_some_and(|ext| ext == "json")
                                && other
                                    .strip_prefix("local_")
                                    .is_some_and(|v| v.starts_with(short))
                            {
                                return Err("sessionHistory.duplicate");
                            }
                        }
                    }
                    paths.push(folder);
                }
            }
        }
        Ok(paths)
    }

    pub(super) fn set_archived(&self, home: &Dir, path: &Path, trash: bool) -> Result<()> {
        let (original, mut value) = document(home, path)?;
        if !self.matches(&value) {
            return Err(STALE);
        }
        let archived = if trash { Some(true) } else { self.was_archived };
        if value.get("isArchived").is_some_and(|v| !v.is_boolean()) {
            return Err(STALE);
        }
        if value["isArchived"].as_bool() == archived {
            return Ok(());
        }
        let fields = value.as_object_mut().ok_or(STALE)?;
        if let Some(archived) = archived {
            fields.insert("isArchived".into(), Value::Bool(archived));
        } else {
            fields.remove("isArchived");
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
}

pub(super) fn artifacts(home: &Dir, f: &FileEntry) -> Result<(Vec<PathBuf>, Option<Card>)> {
    let index = if sources::readonly::desktop_card_path(&f.path) {
        Some(f.path.clone())
    } else {
        let container = f.path.ancestors().nth(4).ok_or(STALE)?;
        compression::find(home, &container.with_extension("json"))?
    };
    let Some(index) = index else {
        return Ok((vec![f.path.clone()], None));
    };
    let (_, meta) = document(home, &index)?;
    let logical = compression::logical(&index);
    let local = logical.file_stem().and_then(|v| v.to_str()).ok_or(STALE)?;
    let card = Card {
        local_id: local.to_owned(),
        native_id: f.id.clone(),
        created_at: meta["createdAt"].as_u64(),
        was_archived: meta["isArchived"].as_bool(),
    };
    if !card.matches(&meta) || meta.get("isArchived").is_some_and(|v| !v.is_boolean()) {
        return Err(STALE);
    }
    let paths = card.owned_paths(home, &index)?;
    // Compressed backup cards are readable by VaryAI and are moved as files.
    Ok((paths, (!compression::packed(&index)).then_some(card)))
}
