//! Harness commits a presentation between the tool call and its result.
use super::*;
use images::Attachment;
use native::visible_visual_block as visible;

fn object(part: &Value) -> Option<Attachment> {
    let attachment = &part["attachment"];
    Some(Attachment::DeepSeek {
        hash: field(attachment, "attachmentId")?
            .strip_prefix("sha256:")?
            .to_owned(),
        mime: native::field(attachment, "mediaType").into(),
        size: attachment["bytes"].as_u64()?,
    })
}

pub(super) fn message(parsed: &mut native::Parsed, role: &str, content: &Value, at: Option<&str>) {
    let text = visible_text(content);
    let mut turn = Turn::text(role, &text, at.unwrap_or_default());
    for part in content
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| native::is_image_block(part) && visible(part))
    {
        if let Some(file) = object(part) {
            turn.attachments.push(file);
        } else {
            turn.images.push(native::image_data_url(part));
        }
    }
    if !turn.images.is_empty() || !turn.attachments.is_empty() {
        parsed.complete = false;
    } else if text.trim().is_empty() {
        return;
    }
    if role == "user" && parsed.title.is_none() {
        parsed.title = label(Some(&text));
    }
    parsed.turns.push(turn);
}

#[derive(Default)]
pub(super) struct Deliveries {
    pending: HashMap<String, Call>,
    previews: HashMap<PathBuf, Attachment>,
    files: Vec<PathBuf>,
    turn: Option<u64>,
    start: usize,
}

enum Call {
    Read(PathBuf),
    Present(Vec<PathBuf>),
    Confirmed(Vec<PathBuf>),
}

fn image_path(raw: &str, cwd: Option<&str>) -> Option<PathBuf> {
    let path = Path::new(raw);
    if raw.len() > 4096
        || raw.chars().any(char::is_control)
        || !images::image_path(path)
        || path.components().any(|part| part == Component::ParentDir)
    {
        return None;
    }
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        Path::new(cwd?).join(path)
    };
    if !is_local_absolute(&path) {
        return None;
    }
    Some(images::harness_path(path))
}

fn paths(body: &Value, cwd: Option<&str>) -> Vec<PathBuf> {
    body["files"]
        .as_array()
        .into_iter()
        .flatten()
        .take(16)
        .filter_map(|file| image_path(field(file, "path")?, cwd))
        .collect()
}

impl Deliveries {
    pub(super) fn record(&mut self, parsed: &mut native::Parsed, row: &Value) {
        let data = &row["data"];
        let kind = native::field(row, "type");
        let turn = data["turn"].as_u64();
        if matches!(kind, "turn/end" | "turn/start")
            || (kind == "user/message" && deepseek_harness::is_user_prompt(row))
            || (turn.is_some() && self.turn.is_some() && turn != self.turn)
        {
            self.flush(parsed);
        }
        if turn.is_none() {
            return;
        }
        self.turn = turn;
        let msg = &data["message"];
        let id = if kind == "tool/result" {
            field(msg, "toolCallId")
        } else {
            field(data, "callId")
        };
        let Some(id) = id.filter(|id| !id.trim().is_empty() && id.len() <= 256) else {
            return;
        };
        let cwd = parsed.cwd.as_deref();
        match kind {
            "tool/call" => {
                self.pending.remove(id);
                let name = native::field(data, "name");
                if !matches!(name, "read_image" | "present") {
                    return;
                }
                let Some(args) = visual_results::payload(&data["arguments"]) else {
                    return;
                };
                let call = if name == "read_image" {
                    let Some(path) =
                        field(&args, "file_path").and_then(|path| image_path(path, cwd))
                    else {
                        return;
                    };
                    Call::Read(path)
                } else {
                    Call::Present(paths(&args, cwd))
                };
                self.pending.insert(id.to_owned(), call);
            }
            "deliverables/presented" => {
                let Some(Call::Present(offered)) = self.pending.remove(id) else {
                    return;
                };
                let files = paths(data, None);
                if !files.is_empty() && files == offered {
                    self.pending.insert(id.to_owned(), Call::Confirmed(files));
                }
            }
            "tool/result" => {
                let Some(call) = self.pending.remove(id) else {
                    return;
                };
                if !visible(msg)
                    || msg["isError"] != false
                    || msg["role"] != "tool"
                    || msg["source"]["kind"] != "tool"
                    || msg["source"]["callId"] != id
                {
                    return;
                }
                match call {
                    Call::Read(path) => {
                        let recorded =
                            field(&data["meta"], "path").and_then(|raw| image_path(raw, None));
                        if recorded.as_ref() != Some(&path) {
                            return;
                        }
                        let mut images = msg["content"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|p| p["type"] == "image" && visible(p));
                        if let (Some(image), None) = (images.next().and_then(object), images.next())
                        {
                            self.previews.insert(path, image);
                        }
                    }
                    Call::Confirmed(files) => {
                        for path in files {
                            if self.files.len() < 16 && !self.files.contains(&path) {
                                self.files.push(path);
                            }
                        }
                    }
                    Call::Present(_) => (),
                }
            }
            _ => (),
        }
    }

    pub(super) fn flush(&mut self, parsed: &mut native::Parsed) {
        if !self.files.is_empty() {
            let files = self
                .files
                .drain(..)
                .map(|path| Attachment::HarnessDelivery {
                    preview: self.previews.remove(&path).map(Box::new),
                    path,
                });
            if let Some(reply) = parsed.turns[self.start..]
                .iter_mut()
                .rev()
                .find(|t| t.role == "assistant" && !t.text.is_empty())
            {
                reply.attachments.extend(files);
            } else {
                let mut turn = Turn::text("assistant", "", "");
                turn.attachments.extend(files);
                parsed.turns.push(turn);
            }
            parsed.complete = false;
        }
        self.start = parsed.turns.len();
        self.pending.clear();
        self.previews.clear();
        self.turn = None;
    }
}
