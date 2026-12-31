//! Only declared native presentations contribute images to visible history.
use super::*;
use images::Attachment;
use native::visible_visual_block as visible;

pub(super) fn clipboard(content: &Value) -> Vec<Attachment> {
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| part["type"] == "image_blob_ref" && visible(part))
        .take(16)
        .filter_map(|part| {
            Some(Attachment::Clipboard {
                hash: field(part, "blob_id")?.into(),
                mime: field(part, "mime")?.into(),
                size: part["size"].as_u64()?,
            })
        })
        .collect()
}

pub(super) fn cowork(
    parsed: &mut native::Parsed,
    row: &Value,
    journal: &Path,
    pending: &mut HashMap<String, Vec<Attachment>>,
) {
    if !journal.starts_with("local-agent-mode-sessions") {
        return;
    }
    let Some(session) = journal.ancestors().nth(4) else {
        return;
    };
    let outputs = session.join("outputs");
    for block in row["message"]["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| visible(b))
    {
        if row["type"] == "assistant"
            && block["type"] == "tool_use"
            && block["name"] == "mcp__cowork__present_files"
        {
            let Some(id) = field(block, "id").filter(|id| !id.is_empty()) else {
                continue;
            };
            let files = block["input"]["files"]
                .as_array()
                .into_iter()
                .flatten()
                .take(16)
                .filter_map(|item| {
                    let path = Path::new(field(item, "file_path")?);
                    let name = path.file_name()?.to_str()?;
                    // Cowork also presents bare filenames relative to this session's outputs.
                    if !images::image_path(path)
                        || name.contains(['\\', ':'])
                        || name.chars().any(char::is_control)
                        || path
                            .components()
                            .any(|p| p == std::path::Component::ParentDir)
                        || (path.as_os_str() != name && !path.parent()?.ends_with(&outputs))
                    {
                        return None;
                    }
                    Some(Attachment::Cowork(outputs.join(name)))
                })
                .collect();
            pending.insert(id.to_owned(), files);
        } else if row["type"] == "user" && block["type"] == "tool_result" {
            let Some(files) = field(block, "tool_use_id").and_then(|id| pending.remove(id)) else {
                continue;
            };
            if block["is_error"].is_null() || block["is_error"] == false {
                push_files(parsed, files, row);
            }
        }
    }
}

fn push_files(parsed: &mut native::Parsed, files: Vec<Attachment>, row: &Value) {
    if !files.is_empty() {
        let mut turn = Turn::text("assistant", "", field(row, "timestamp").unwrap_or_default());
        turn.attachments = files;
        parsed.turns.push(turn);
    }
}

pub(super) struct Kimi {
    media: PathBuf,
    reads: HashMap<String, (String, usize)>,
    writes: HashMap<String, KimiWrite>,
    delivered: indexmap::IndexMap<PathBuf, String>,
    turn_start: usize,
}

struct KimiWrite {
    parent: String,
    receipt: String,
    path: PathBuf,
    content: String,
    base_hash: Option<String>,
}

impl Kimi {
    pub(super) fn new(wire: &Path) -> Result<Self> {
        let main = wire
            .parent()
            .filter(|p| p.ends_with("agents/main"))
            .ok_or(STALE)?;
        let session = main.ancestors().nth(2).ok_or(STALE)?;
        Ok(Self {
            media: session.join("media"),
            reads: HashMap::new(),
            writes: HashMap::new(),
            delivered: indexmap::IndexMap::new(),
            turn_start: 0,
        })
    }

    fn record_write(&mut self, parsed: &native::Parsed, event: &Value, id: &str) {
        let (Some(cwd), Some(raw)) = (parsed.cwd.as_deref(), field(&event["args"], "path")) else {
            return;
        };
        let Some(path) = images::project_svg_path(Path::new(cwd), raw) else {
            return;
        };
        if self.writes.len() + self.delivered.len() < 16 {
            if let Some(write) = self.pending_write(event, raw, &path) {
                self.writes.insert(id.to_owned(), write);
                return;
            }
        }
        // An unsupported change breaks the sequence for this file only.
        self.delivered.shift_remove(&path);
    }

    fn pending_write(&self, event: &Value, raw: &str, path: &Path) -> Option<KimiWrite> {
        let args = &event["args"];
        let parent = field(event, "uuid").filter(|s| !s.is_empty() && s.len() <= 256)?;
        let (content, receipt, base_hash) = match field(event, "name")? {
            "Write" => {
                let content = field(args, "content").filter(|s| !s.is_empty())?;
                (
                    content.to_owned(),
                    format!("Wrote {} bytes to {raw}", content.len()),
                    None,
                )
            }
            "Edit" => {
                // Replay only a confirmed write in this prompt. A later edit must
                // still match the exact version used to prepare this replacement.
                let previous = self.delivered.get(path)?;
                let old = field(args, "old_string").filter(|s| !s.is_empty())?;
                let new = field(args, "new_string")?;
                let all = match args.get("replace_all") {
                    Some(value) => value.as_bool()?,
                    None => false,
                };
                // Kimi edits pure CRLF files through an LF view, then restores
                // CRLF on disk. Mixed endings are matched literally.
                let crlf = previous.contains("\r\n")
                    && previous
                        .split("\r\n")
                        .all(|line| !line.contains(['\r', '\n']));
                let normalized = crlf.then(|| previous.replace("\r\n", "\n"));
                let source = normalized.as_deref().unwrap_or(previous);
                let count = source.matches(old).count();
                if count == 0 || (!all && count != 1) || new == old {
                    return None;
                }
                let growth = new.len().saturating_sub(old.len()).checked_mul(count)?;
                if source.len().checked_add(growth)? > MAX_BYTES {
                    return None;
                }
                let mut content = source.replace(old, new);
                if crlf {
                    content = content.replace("\r\n", "\n").replace('\n', "\r\n");
                }
                let noun = if count == 1 {
                    "occurrence"
                } else {
                    "occurrences"
                };
                (
                    content,
                    format!("Replaced {count} {noun} in {raw}"),
                    Some(digest(previous.as_bytes())),
                )
            }
            _ => return None,
        };
        Some(KimiWrite {
            parent: parent.to_owned(),
            receipt,
            path: path.to_owned(),
            content,
            base_hash,
        })
    }

    fn flush_writes(&mut self, parsed: &mut native::Parsed) {
        // An unfinished edit makes the previous version unsuitable for replay.
        for (_, pending) in self.writes.drain() {
            self.delivered.shift_remove(&pending.path);
        }
        if self.delivered.is_empty() {
            return;
        }
        let files = self
            .delivered
            .drain(..)
            .map(|(path, content)| Attachment::KimiSvg { path, content });
        let reply = parsed
            .turns
            .get_mut(self.turn_start..)
            .into_iter()
            .flatten()
            .rev()
            .find(|turn| turn.role == "assistant" && !turn.text.trim().is_empty());
        if let Some(reply) = reply {
            reply.attachments.extend(files);
        } else {
            let mut turn = Turn::text("assistant", "", "");
            turn.attachments.extend(files);
            parsed.turns.push(turn);
        }
        parsed.complete = false;
    }

    pub(super) fn message(
        &mut self,
        parsed: &mut native::Parsed,
        role: &str,
        content: &Value,
        at: Option<&str>,
    ) {
        if role == "user" {
            self.reads.clear();
            self.flush_writes(parsed);
        }
        if let Some(parts) = content.as_array() {
            self.parts(parsed, role, parts, at, None);
        } else {
            message(parsed, Some(role), content, at);
        }
        if role == "user" {
            self.turn_start = parsed.turns.len();
        }
    }

    fn parts(
        &self,
        parsed: &mut native::Parsed,
        role: &str,
        parts: &[Value],
        at: Option<&str>,
        read_slot: Option<usize>,
    ) {
        let mut turn = Turn::text(role, "", at.unwrap_or_default());
        let mut words = Vec::new();
        for part in parts.iter().filter(|part| visible(part)) {
            if native::is_image_block(part) {
                let url = part["imageUrl"]["url"].as_str();
                if let Some(id) = url.and_then(|s| s.strip_prefix("kimi-file://")) {
                    turn.attachments.push(Attachment::Kimi {
                        media: self.media.clone(),
                        id: id.to_owned(),
                    });
                } else {
                    turn.images.push(
                        url.map(str::to_owned)
                            .unwrap_or_else(|| native::image_data_url(part)),
                    );
                }
            } else if read_slot.is_none() {
                words.extend(visible_part(part));
            }
        }
        turn.text = words.join("\n");
        if !turn.attachments.is_empty() || !turn.images.is_empty() {
            parsed.complete = false;
        } else if turn.text.trim().is_empty() {
            return;
        }
        if role == "user" && parsed.title.is_none() {
            parsed.title = label(Some(&turn.text));
        }
        if let Some(slot) = read_slot {
            turn.steps = std::mem::take(&mut parsed.turns[slot].steps);
            parsed.turns[slot] = turn;
        } else {
            parsed.turns.push(turn);
        }
    }

    pub(super) fn read_slot(&self, id: &str) -> Option<usize> {
        self.reads.get(id).map(|(_, slot)| *slot)
    }

    pub(super) fn event(&mut self, parsed: &mut native::Parsed, event: &Value, at: Option<&str>) {
        if !visible(event) {
            return;
        }
        if event["type"] == "content.part" {
            self.parts(
                parsed,
                "assistant",
                std::slice::from_ref(&event["part"]),
                at,
                None,
            );
            return;
        }
        let Some(id) = field(event, "toolCallId").filter(|id| !id.is_empty() && id.len() <= 256)
        else {
            return;
        };
        if event["type"] == "tool.call" {
            self.reads.remove(id);
            if let Some(pending) = self.writes.remove(id) {
                self.delivered.shift_remove(&pending.path);
            }
            if matches!(field(event, "name"), Some("Write" | "Edit")) {
                self.record_write(parsed, event, id);
            }
            if event["name"] == "ReadMediaFile" {
                if let Some(uuid) = field(event, "uuid").filter(|s| !s.is_empty()) {
                    // Concurrent reads can complete in reverse order. Kimi displays
                    // each preview at its call site, including between text parts.
                    let slot = parsed.turns.len();
                    parsed.turns.push(Turn::text("assistant", "", ""));
                    self.reads.insert(id.to_owned(), (uuid.to_owned(), slot));
                }
            }
        } else if event["type"] == "tool.result" {
            let result = &event["result"];
            if let Some(write) = self.writes.remove(id) {
                if event["parentUuid"] == write.parent
                    && visible(result)
                    && (result["isError"].is_null() || result["isError"] == false)
                    && field(result, "output") == Some(write.receipt.as_str())
                    && write.base_hash.is_none_or(|hash| {
                        self.delivered
                            .get(&write.path)
                            .is_some_and(|s| digest(s.as_bytes()) == hash)
                    })
                {
                    self.delivered.insert(write.path, write.content);
                } else if result["isError"] != true {
                    self.delivered.shift_remove(&write.path);
                }
                return;
            }
            let Some((parent, slot)) = self.reads.remove(id) else {
                return;
            };
            if event["parentUuid"] != parent || !visible(result) || result["isError"] != false {
                return;
            }
            if let Some(output) = result["output"].as_array() {
                self.parts(parsed, "assistant", output, at, Some(slot));
            }
        }
    }

    pub(super) fn finish(mut self, parsed: &mut native::Parsed) {
        self.flush_writes(parsed);
        // Remove unfilled slots only after all result indices have been consumed.
        parsed.turns.retain(|turn| {
            !turn.steps.is_empty()
                || !turn.text.is_empty()
                || !turn.images.is_empty()
                || !turn.attachments.is_empty()
        });
    }
}

#[derive(Default)]
pub(super) struct WorkBuddy {
    widgets: HashMap<String, usize>,
    rejected: HashSet<usize>,
    files: HashMap<String, Vec<String>>,
    delivery: Option<Turn>,
}

pub(super) fn payload(value: &Value) -> Option<Value> {
    if let Some(s) = value.as_str() {
        serde_json::from_str(s).ok()
    } else if value.is_object() {
        Some(value.clone())
    } else {
        None
    }
}

impl WorkBuddy {
    pub(super) fn new_prompt(&mut self, parsed: &mut native::Parsed) {
        self.flush_delivery(parsed);
        self.files.clear();
        self.widgets.clear();
    }

    // WorkBuddy records present_files before writing its closing reply. Keep
    // the delivery with that reply, even when the next prompt starts a new page.
    fn flush_delivery(&mut self, parsed: &mut native::Parsed) {
        let Some(delivery) = self.delivery.take() else {
            return;
        };
        if let Some(reply) = parsed
            .turns
            .last_mut()
            .filter(|turn| turn.role == "assistant" && !turn.text.is_empty())
        {
            reply.attachments.extend(delivery.attachments);
        } else {
            parsed.turns.push(delivery);
        }
    }

    pub(super) fn record(&mut self, parsed: &mut native::Parsed, v: &Value) {
        let Some(id) = field(v, "callId").filter(|s| !s.is_empty()) else {
            return;
        };
        if !visible(v) {
            return;
        }
        let Some(name) = field(v, "name") else { return };
        let widget = matches!(
            name,
            "show_widget"
                | "visualizer_show_widget"
                | "visualize:show_widget"
                | "visualizer:show_widget"
        );
        let present = matches!(
            name,
            "present_files" | "mcp__workbuddy__present_files" | "proxy__present_files"
        );
        if !widget && !present {
            return;
        }
        if v["type"] == "function_call" {
            let Some(args) = payload(&v["arguments"]) else {
                return;
            };
            if widget {
                if let Some(url) = field(&args, "widget_code")
                    .or_else(|| field(&args, "widgetCode"))
                    .and_then(svg::sanitize_visualize_svg)
                {
                    self.widgets.insert(id.to_owned(), parsed.turns.len());
                    push_media(parsed, "assistant", "", vec![url], field(v, "timestamp"));
                }
            } else if let Some(files) = args["files"].as_array() {
                self.files.insert(
                    id.to_owned(),
                    files
                        .iter()
                        .take(16)
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect(),
                );
            }
        } else if v["type"] == "function_call_result" {
            let output = &v["output"];
            let part = output
                .as_array()
                .and_then(|parts| parts.first())
                .unwrap_or(output);
            let result = payload(&part["text"]).unwrap_or_default();
            let ok =
                v["status"] == "completed" && result["success"] != false && v["isError"] != true;
            if widget {
                if let Some(index) = self.widgets.remove(id) {
                    if !ok {
                        self.rejected.insert(index);
                    }
                }
            } else if let Some(offered) = self.files.remove(id) {
                if !ok || result["type"] != "present_files_result" {
                    return;
                }
                let files = result["files"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(16)
                    .filter_map(Value::as_str)
                    .filter(|path| {
                        offered.iter().any(|s| s == path) && images::image_path(Path::new(path))
                    })
                    .map(|path| Attachment::Project(path.into()));
                for file in files {
                    let delivery = self.delivery.get_or_insert_with(|| {
                        Turn::text("assistant", "", field(v, "timestamp").unwrap_or_default())
                    });
                    delivery.attachments.push(file);
                }
            }
        }
    }

    pub(super) fn finish(mut self, parsed: &mut native::Parsed) {
        self.flush_delivery(parsed);
        if !self.rejected.is_empty() {
            let mut indices = 0..;
            parsed
                .turns
                .retain(|_| !self.rejected.contains(&indices.next().unwrap_or_default()));
        }
    }
}
