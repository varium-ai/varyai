//! Claude Code runtime notices are not model-authored conversation messages.
use serde_json::Value;

pub(crate) struct Event {
    pub role: &'static str,
    pub text: String,
}

fn text(content: &Value) -> Option<String> {
    if let Some(text) = content.as_str() {
        return Some(text.to_owned());
    }
    let blocks = content.as_array()?;
    if !blocks
        .iter()
        .all(|block| block["type"] == "text" && block["text"].is_string())
    {
        return None;
    }
    Some(
        blocks
            .iter()
            .filter_map(|block| block["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

pub(crate) fn event(row: &Value) -> Option<Event> {
    if row["type"] == "assistant" && row["isApiErrorMessage"] == true {
        return Some(Event {
            role: "error",
            text: text(&row["message"]["content"])
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "API request failed.".into()),
        });
    }
    if row["type"] == "system" && row["subtype"] == "api_error" {
        let error = &row["error"];
        let reason = error
            .as_str()
            .or_else(|| error["message"].as_str())
            .or_else(|| error["error"]["message"].as_str());
        return Some(Event {
            role: "error",
            text: reason
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("API request failed.")
                .to_owned(),
        });
    }
    if row["type"] == "user" {
        let text = text(&row["message"]["content"])?;
        if matches!(
            text.trim(),
            "[Request interrupted by user]" | "[Request interrupted by user for tool use]"
        ) {
            return Some(Event {
                role: "system",
                text,
            });
        }
    }
    None
}
