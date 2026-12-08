use super::*;

pub(in crate::session_manager::history) struct DeepseekCard {
    pub title: Option<String>,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub provider_alias: Option<String>,
    pub response_id: Option<String>,
    pub gateway: Option<&'static str>,
    pub usage: usage::NativeUsage,
}

pub(in crate::session_manager::history) fn deepseek_card(
    home: &Dir,
    file: &FileEntry,
    usage_budget: &mut usize,
) -> Option<DeepseekCard> {
    // Reserve a title prefix per visible card even when earlier cards exhausted the usage budget.
    let usage_limit = MAX_BYTES.min(*usage_budget);
    let (buf, whole) = bytes(home, &file.path, usage_limit.max(256 * 1024)).ok()?;
    *usage_budget = usage_budget.saturating_sub(buf.len());
    let mut lines = buf
        .split_inclusive(|b| *b == b'\n')
        .take_while(|line| whole || line.ends_with(b"\n"))
        .filter(|line| !line.iter().all(u8::is_ascii_whitespace));
    let header: Value = serde_json::from_slice(lines.next()?).ok()?;
    if header["type"] != "session" || header["id"].as_str()? != file.id {
        return None;
    }
    let mut title = header["title"]
        .as_str()
        .and_then(|s| titles::label(s, &file.id));
    let mut model = None;
    let mut response_id = None;
    let mut selection = None;
    let mut totals = usage::NativeUsage::new();
    let mut steps = HashSet::new();
    let mut priced = whole && buf.len() <= usage_limit;
    for (index, line) in lines.enumerate() {
        if index >= MAX_RECORDS {
            priced = false;
            break;
        }
        let Ok(row) = serde_json::from_slice::<Value>(line) else {
            priced = false;
            break;
        };
        if row["type"] == "session" {
            return None;
        }
        files::update_deepseek_title(&mut title, &file.id, &row);
        if row["type"] == "model/selection" {
            let data = &row["data"];
            if let Some(name) = data["model"].as_str().and_then(usage::recorded_model) {
                let recorded = data["provider"].as_str();
                selection = Some((
                    name.clone(),
                    native_provider(&name, recorded),
                    None,
                    recorded.and_then(usage::provider_gateway),
                ));
            }
        } else if row["type"] == "assistant/message" {
            if let Some(name) = reply_models(&row).find_map(usage::recorded_model) {
                let source = &row["data"]["message"]["source"];
                let response = reply_response(&row);
                response_id = response["responseId"]
                    .as_str()
                    .filter(|id| {
                        !id.is_empty() && id.len() <= 256 && !id.chars().any(char::is_control)
                    })
                    .map(str::to_owned);
                // The served ID may be bare while the request ID identifies the supplier.
                let recorded = response["provider"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| source["provider"].as_str().filter(|s| !s.trim().is_empty()));
                let requested = response["model"]
                    .as_str()
                    .or_else(|| source["model"].as_str());
                // An unnamed reply can inherit the provider or gateway of its exact request model.
                let selected = selection.as_ref().filter(|(name, _, _, _)| {
                    recorded.is_none() && requested == Some(name.as_str())
                });
                let provider = recorded
                    .and_then(usage::provider_name)
                    .or_else(|| reply_models(&row).find_map(|m| native_provider(m, None)))
                    .or_else(|| selected.and_then(|(_, p, _, _)| p.clone()));
                let gateway = recorded
                    .and_then(usage::provider_gateway)
                    .or_else(|| selected.and_then(|(_, _, _, g)| *g));
                let alias =
                    reply_models(&row).find_map(crate::services::usage_model_labels::history_alias);
                model = Some((name, provider, alias, gateway));
            }
            if priced {
                priced = add_step(&row, &mut steps, &mut totals).is_some();
            }
        }
    }
    if !priced {
        totals.clear();
    }
    let (model, provider, provider_alias, gateway) = model
        .or(selection)
        .map(|(name, p, a, g)| (Some(name), p, a, g))
        .unwrap_or_default();
    Some(DeepseekCard {
        title,
        model,
        provider,
        provider_alias,
        response_id,
        gateway,
        usage: totals,
    })
}

fn native_provider(model: &str, provider: Option<&str>) -> Option<String> {
    let direct = provider.and_then(usage::provider_name);
    direct.or_else(|| {
        model
            .split_once(" · ")
            .and_then(|(_, name)| usage::provider_name(name))
    })
}

fn reply_response(row: &Value) -> &Value {
    row.pointer("/data/message/source/replayState/response")
        .unwrap_or(&row["data"]["replayState"]["response"])
}

fn reply_models(row: &Value) -> impl Iterator<Item = &str> {
    let source = &row["data"]["message"]["source"];
    let response = reply_response(row);
    [
        &response["responseModel"],
        &response["model"],
        &source["model"],
    ]
    .into_iter()
    .filter_map(Value::as_str)
}

// DeepSeek stores fresh input and both cache dimensions separately for each step.
fn add_step(
    row: &Value,
    steps: &mut HashSet<(u64, u64)>,
    totals: &mut usage::NativeUsage,
) -> Option<()> {
    let data = &row["data"];
    let step = (data["turn"].as_u64()?, data["step"].as_u64()?);
    if !steps.insert(step) {
        return None;
    }
    let name = reply_models(row).next()?;
    if name.is_empty() || name.len() > 256 {
        return None;
    }
    let usage = &data["usage"];
    let input = u32::try_from(usage["inputTokens"].as_u64()?).ok()?;
    let output = u32::try_from(usage["outputTokens"].as_u64()?).ok()?;
    let cache = |key: &str| match usage.get(key) {
        None => Some(0),
        Some(value) => u32::try_from(value.as_u64()?).ok(),
    };
    let read = cache("cacheReadTokens")?;
    let write = cache("cacheWriteTokens")?;
    let sum: u64 = [input, output, read, write]
        .into_iter()
        .map(u64::from)
        .sum();
    if usage["totalTokens"].as_u64()? != sum {
        return None;
    }
    let total = totals.entry(name.to_owned()).or_default();
    total.input_tokens = total.input_tokens.checked_add(input)?;
    total.output_tokens = total.output_tokens.checked_add(output)?;
    total.cache_read_tokens = total.cache_read_tokens.checked_add(read)?;
    total.cache_creation_tokens = total.cache_creation_tokens.checked_add(write)?;
    Some(())
}
