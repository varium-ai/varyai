//! Recover completed assistant events without replaying their protocol mirrors.
use super::{native::field, native::Parsed};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Messages {
    segment: usize,
    response_ids: HashSet<String>,
    response_text: HashMap<(usize, String), usize>,
    events: Vec<Event>,
}

struct Event {
    start: usize,
    end: usize,
    id: String,
    segment: usize,
    text: String,
}

impl Messages {
    pub fn response(&mut self, payload: &Value) {
        if field(payload, "type") != "message" {
            return;
        }
        if field(payload, "role") == "user" {
            self.segment += 1;
        } else if field(payload, "role") == "assistant" {
            let id = field(payload, "id");
            if !id.is_empty() {
                self.response_ids.insert(id.into());
            }
            let text = if let Some(text) = payload["content"].as_str() {
                text.to_owned()
            } else {
                payload["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|block| matches!(field(block, "type"), "output_text" | "text"))
                    .map(|block| field(block, "text"))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            *self.response_text.entry((self.segment, text)).or_default() += 1;
        }
    }

    pub fn event(&mut self, payload: &Value, at: &str, parsed: &mut Parsed) {
        let (id, content) = match field(payload, "type") {
            "agent_message" => (
                "",
                payload["message"]
                    .as_str()
                    .map(|text| Value::String(text.into())),
            ),
            "item_completed" if field(&payload["item"], "type") == "AgentMessage" => {
                let item = &payload["item"];
                let content = item["content"].as_array().map(|blocks| {
                    Value::Array(
                        blocks
                            .iter()
                            .map(|block| {
                                if field(block, "type") == "Text" && block["text"].is_string() {
                                    serde_json::json!({"type":"output_text","text":block["text"]})
                                } else {
                                    // Unknown blocks must not become conversation text.
                                    Value::Null
                                }
                            })
                            .collect(),
                    )
                });
                (field(item, "id"), content)
            }
            _ => return,
        };
        let Some(content) = content else {
            parsed.complete = false;
            return;
        };
        let start = parsed.turns.len();
        parsed.blocks("assistant", &content, at, false);
        let end = parsed.turns.len();
        if start != end {
            self.events.push(Event {
                start,
                end,
                id: id.into(),
                segment: self.segment,
                text: parsed.turns[start..end]
                    .iter()
                    .map(|turn| turn.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
            });
        }
    }

    pub fn finish(mut self, parsed: &mut Parsed) {
        let mut remove = HashSet::new();
        let mut seen_ids = HashSet::new();
        for event in self.events {
            let mirrored = if event.id.is_empty() {
                self.response_text
                    .get_mut(&(event.segment, event.text))
                    .is_some_and(|count| {
                        if *count == 0 {
                            return false;
                        }
                        *count -= 1;
                        true
                    })
            } else {
                self.response_ids.contains(&event.id) || !seen_ids.insert(event.id)
            };
            if mirrored {
                remove.extend(event.start..event.end);
            } else {
                // Display recovery does not prove protocol history safe for handoff/export.
                parsed.complete = false;
            }
        }
        let mut index = 0;
        parsed.turns.retain(|_| {
            let keep = !remove.contains(&index);
            index += 1;
            keep
        });
    }
}
