use super::*;
use crate::proxy::usage::TokenUsage;

pub(in crate::session_manager::history) fn card_usage(
    agent: Agent,
    home: &Dir,
    file: &FileEntry,
    budget: &mut usize,
) -> Option<usage::NativeUsage> {
    let path = match agent {
        Agent::ClaudeDesktop if desktop_index::is_index(&file.path) => {
            return desktop_index::card_usage(home, file, budget);
        }
        Agent::Kimi => {
            compression::find(home, &file.path.parent()?.join("agents/main/wire.jsonl")).ok()??
        }
        Agent::Claude | Agent::ClaudeDesktop | Agent::Gemini | Agent::Qwen | Agent::Qoder => {
            file.path.clone()
        }
        _ => return None,
    };
    let limit = (*budget).min(MAX_BYTES);
    if limit == 0
        || (!compression::packed(&path) && checked(home, &path).ok()?.len() > limit as u64)
    {
        return None;
    }
    let (data, complete) = bytes(home, &path, limit).ok()?;
    *budget = budget.saturating_sub(data.len());
    if !complete {
        return None;
    }
    let mut tally = Tally::default();
    if agent == Agent::Gemini {
        let rows = if compression::logical(&path).extension()? == "jsonl" {
            let mut parsed = native::Parsed::empty(true, None);
            let events = files::gemini::read_journal(&data, &file.id, &mut parsed).ok()?;
            if !parsed.countable_history {
                return None;
            }
            events.into_values().collect()
        } else {
            let mut doc: Value = serde_json::from_slice(&data).ok()?;
            if doc["sessionId"] != file.id {
                return None;
            }
            std::mem::take(doc["messages"].as_array_mut()?)
        };
        if rows.len() > MAX_RECORDS {
            return None;
        }
        for row in rows {
            if row["type"] == "gemini" && row["tokens"].is_object() {
                let counts = &row["tokens"];
                let cached = number(counts, "cached")?;
                tally.add(
                    row["model"].as_str()?,
                    row["id"].as_str(),
                    TokenUsage {
                        input_tokens: number(counts, "input")?.checked_sub(cached)?,
                        output_tokens: number(counts, "output")?
                            .checked_add(number(counts, "thoughts")?)?,
                        cache_read_tokens: cached,
                        ..Default::default()
                    },
                )?;
            }
        }
    } else {
        for (index, line) in data
            .split(|b| *b == b'\n')
            .filter(|l| !l.is_empty())
            .enumerate()
        {
            if index >= MAX_RECORDS {
                return None;
            }
            let row: Value = serde_json::from_slice(line).ok()?;
            if row["sessionId"].as_str().is_some_and(|id| id != file.id) {
                return None;
            }
            if row["isSidechain"] == true || row["isMeta"] == true {
                continue;
            }
            if agent == Agent::Qwen
                && (!row["agentId"].is_null() || !row["backgroundTurn"].is_null())
            {
                continue;
            }
            match agent {
                Agent::Claude | Agent::ClaudeDesktop | Agent::Qwen | Agent::Qoder
                    if row["type"] == "assistant" && row["message"]["usage"].is_object() =>
                {
                    let message = &row["message"];
                    let counts = &message["usage"];
                    tally.add(
                        message["model"].as_str()?,
                        Some(message["id"].as_str()?),
                        TokenUsage {
                            input_tokens: number(counts, "input_tokens")?,
                            output_tokens: number(counts, "output_tokens")?,
                            cache_read_tokens: number(counts, "cache_read_input_tokens")?,
                            cache_creation_tokens: number(counts, "cache_creation_input_tokens")?,
                            ..Default::default()
                        },
                    )?;
                }
                Agent::Qwen
                    if row["type"] == "assistant"
                        && row["usageMetadata"].is_object()
                        && row["agentId"].is_null()
                        && row["backgroundTurn"].is_null() =>
                {
                    let counts = &row["usageMetadata"];
                    let input = number(counts, "promptTokenCount")?;
                    let cached = number(counts, "cachedContentTokenCount")?;
                    tally.add(
                        row["model"].as_str()?,
                        Some(row["uuid"].as_str()?),
                        TokenUsage {
                            input_tokens: input.checked_sub(cached)?,
                            output_tokens: number(counts, "totalTokenCount")?.checked_sub(input)?,
                            cache_read_tokens: cached,
                            ..Default::default()
                        },
                    )?;
                }
                Agent::Kimi
                    if row["type"] == "usage.record"
                        && row["agentId"] == "main"
                        && row["usageScope"] == "turn" =>
                {
                    let counts = row.get("usage")?;
                    tally.add(
                        row["model"].as_str()?,
                        None,
                        TokenUsage {
                            input_tokens: number(counts, "inputOther")?,
                            output_tokens: number(counts, "output")?,
                            cache_read_tokens: number(counts, "inputCacheRead")?,
                            cache_creation_tokens: number(counts, "inputCacheCreation")?,
                            ..Default::default()
                        },
                    )?;
                }
                _ => (),
            }
        }
    }
    (!tally.totals.is_empty()).then_some(tally.totals)
}

fn number(value: &Value, field: &str) -> Option<u32> {
    match value.get(field) {
        Some(value) => u32::try_from(value.as_u64()?).ok(),
        None => Some(0),
    }
}

#[derive(Default)]
pub(super) struct Tally {
    ids: HashSet<String>,
    pub(super) totals: usage::NativeUsage,
}

impl Tally {
    pub(super) fn add(&mut self, model: &str, id: Option<&str>, tokens: TokenUsage) -> Option<()> {
        if !tokens.has_billable_tokens() {
            return Some(());
        }
        if id.is_some_and(|id| !self.ids.insert(id.to_owned())) {
            return Some(());
        }
        let total = self
            .totals
            .entry(usage::recorded_model(model)?)
            .or_default();
        total.input_tokens = total.input_tokens.checked_add(tokens.input_tokens)?;
        total.output_tokens = total.output_tokens.checked_add(tokens.output_tokens)?;
        total.cache_read_tokens = total
            .cache_read_tokens
            .checked_add(tokens.cache_read_tokens)?;
        total.cache_creation_tokens = total
            .cache_creation_tokens
            .checked_add(tokens.cache_creation_tokens)?;
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn gemini_journal_counts_visible_messages_after_native_edits() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let home = store(root).unwrap();
        let path = Path::new("gemini.jsonl");
        let rows = [
            json!({"$set":{"sessionId":"fixture"}}),
            json!({"id":"reply","type":"gemini","model":"demo","tokens":{"input":1}}),
            json!({"$patch":{"updates":[{"id":"reply","tokens":{"input":10,"cached":2,"output":3}}]}}),
            json!({"id":"gone","type":"gemini","model":"demo","tokens":{"input":90}}),
            json!({"$rewindTo":"gone"}),
        ];
        std::fs::write(
            root.join(path),
            rows.iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
        let file = entry(Agent::Gemini, root, "fixture".into(), path.into(), 0);
        let mut budget = MAX_BYTES;
        let usage = card_usage(Agent::Gemini, &home, &file, &mut budget).unwrap();
        assert_eq!(
            (
                usage["demo"].input_tokens,
                usage["demo"].cache_read_tokens,
                usage["demo"].output_tokens
            ),
            (8, 2, 3)
        );
    }

    #[test]
    fn native_ledger_fallback_reads_each_format_and_normalizes_cached_input() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let home = store(root).unwrap();
        let id = "fixture";
        let model = "demo";
        let cases = [
            (
                Agent::Claude,
                "session.jsonl",
                json!({"type":"assistant","sessionId":id,"message":{"id":"message","model":model,"usage":{"input_tokens":8,"output_tokens":3,"cache_read_input_tokens":2}}}),
            ),
            (
                Agent::Qoder,
                "qoder.jsonl",
                json!({"type":"assistant","sessionId":id,"message":{"id":"message","model":model,"usage":{"input_tokens":8,"output_tokens":3,"cache_read_input_tokens":2}}}),
            ),
            (
                Agent::Qwen,
                "qwen.jsonl",
                json!({"type":"assistant","uuid":"reply","sessionId":id,"model":model,"usageMetadata":{"promptTokenCount":10,"totalTokenCount":13,"cachedContentTokenCount":2}}),
            ),
            (
                Agent::Gemini,
                "gemini.json",
                json!({"sessionId":id,"messages":[{"type":"gemini","id":"reply","model":model,"tokens":{"input":10,"output":2,"cached":2,"thoughts":1}}]}),
            ),
            (
                Agent::Kimi,
                "sessions/model/fixture/agents/main/wire.jsonl",
                json!({"type":"usage.record","agentId":"main","usageScope":"turn","model":model,"usage":{"inputOther":8,"inputCacheRead":2,"output":3}}),
            ),
        ];
        for (agent, path, record) in cases {
            let target = root.join(path);
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            let mut text = record.to_string();
            if matches!(agent, Agent::Qwen | Agent::Claude | Agent::Qoder) {
                text = format!("{text}\n{text}\n");
            }
            if agent == Agent::Kimi {
                let mut cumulative = record;
                cumulative["usageScope"] = json!("session");
                text = format!("{text}\n{cumulative}\n");
            }
            std::fs::write(target, text).unwrap();
            let entry_path = if agent == Agent::Kimi {
                "sessions/model/fixture/state.json"
            } else {
                path
            };
            let file = entry(agent, root, id.to_owned(), entry_path.into(), 0);
            let mut budget = MAX_BYTES;
            let usage = card_usage(agent, &home, &file, &mut budget).unwrap();
            let tally = &usage[model];
            assert_eq!(
                (
                    tally.input_tokens,
                    tally.output_tokens,
                    tally.cache_read_tokens
                ),
                (8, 3, 2),
                "{agent:?}"
            );
        }
    }
}
