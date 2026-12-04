use super::*;

// DeepSeek stores fresh input and both cache dimensions separately for each step.
pub(in crate::session_manager::history) fn deepseek_usage(
    home: &Dir,
    file: &FileEntry,
    budget: &mut usize,
) -> Option<usage::NativeUsage> {
    if *budget == 0 {
        return None;
    }
    let (buf, whole) = bytes(home, &file.path, MAX_BYTES.min(*budget)).ok()?;
    *budget = budget.saturating_sub(buf.len());
    if !whole {
        return None;
    }
    let mut lines = buf
        .split(|b| *b == b'\n')
        .filter(|line| !line.iter().all(u8::is_ascii_whitespace));
    let header: Value = serde_json::from_slice(lines.next()?).ok()?;
    if header["type"] != "session" || header["id"].as_str()? != file.id {
        return None;
    }
    let mut totals = usage::NativeUsage::new();
    let mut steps = HashSet::new();
    for (index, line) in lines.enumerate() {
        if index >= MAX_RECORDS {
            return None;
        }
        let row: Value = serde_json::from_slice(line).ok()?;
        if row["type"] == "session" {
            return None;
        }
        if row["type"] != "assistant/message" {
            continue;
        }
        let data = &row["data"];
        let step = (data["turn"].as_u64()?, data["step"].as_u64()?);
        if !steps.insert(step) {
            return None;
        }
        let source = &data["message"]["source"];
        let response = &source["replayState"]["response"];
        let name = response["responseModel"]
            .as_str()
            .or(response["model"].as_str())
            .or(source["model"].as_str())?;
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
    }
    Some(totals)
}
