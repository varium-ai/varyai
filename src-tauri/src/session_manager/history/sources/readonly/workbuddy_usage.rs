use super::*;
use crate::proxy::usage::TokenUsage;
use rust_decimal::Decimal;

pub(in crate::session_manager::history) fn journal_cost(
    home: &Dir,
    file: &FileEntry,
    budget: &mut usize,
    usage: &mut usage::NativeUsage,
) -> Option<(Option<String>, Option<String>)> {
    if compression::logical(&file.path).extension()?.to_str()? != "jsonl" || *budget == 0 {
        return None;
    }
    let (buf, whole) = bytes(home, &file.path, MAX_BYTES.min(*budget)).ok()?;
    *budget = budget.saturating_sub(buf.len());
    if !whole {
        return None;
    }
    let mut steps = std::collections::HashMap::new();
    let mut tally = standard_usage::Tally::default();
    for (index, line) in buf
        .split(|b| *b == b'\n')
        .filter(|l| !l.iter().all(u8::is_ascii_whitespace))
        .enumerate()
    {
        if index >= MAX_RECORDS {
            return None;
        }
        let row: Value = serde_json::from_slice(line).ok()?;
        if row
            .get("sessionId")
            .and_then(Value::as_str)
            .is_some_and(|id| id != file.id)
        {
            return None;
        }
        let assistant = row["type"] == "message" && row["role"] == "assistant";
        if !assistant && row["type"] != "function_call" {
            continue;
        }
        let data = &row["providerData"];
        let raw = &data["rawUsage"];
        if !raw.is_object() {
            continue;
        }
        if row["sessionId"] != file.id {
            return None;
        }
        if let (Some(model), Some(input), Some(output), Some(request), Some(step)) = (
            data["model"].as_str(),
            raw["prompt_tokens"].as_u64(),
            raw["completion_tokens"].as_u64(),
            data["conversationRequestId"].as_str(),
            data["stepSeq"].as_u64(),
        ) {
            let cached = raw
                .pointer("/prompt_tokens_details/cached_tokens")
                .map_or(Some(0), Value::as_u64)?;
            let tokens = TokenUsage {
                input_tokens: u32::try_from(input.checked_sub(cached)?).ok()?,
                output_tokens: u32::try_from(output).ok()?,
                cache_read_tokens: u32::try_from(cached).ok()?,
                ..Default::default()
            };
            tally.add(model, Some(&format!("{request}:{step}")), tokens)?;
        }
        if raw.get("cost_in_usd_ticks").is_none() && raw.get("credit").is_none() {
            continue;
        }
        let id = (
            data["conversationRequestId"].as_str()?.to_owned(),
            data["stepSeq"].as_u64()?,
        );
        let usd = raw["cost_in_usd_ticks"]
            .as_u64()
            .map(|n| Decimal::from_i128_with_scale(n.into(), 10));
        let credit = raw
            .get("credit")
            .and_then(Value::as_number)
            .and_then(|n| n.to_string().parse::<Decimal>().ok())
            .filter(|n| *n >= Decimal::ZERO);
        if (raw.get("cost_in_usd_ticks").is_some() && usd.is_none())
            || (raw.get("credit").is_some() && credit.is_none())
        {
            return None;
        }
        if steps
            .insert(id, (usd, credit))
            .is_some_and(|old| old != (usd, credit))
        {
            return None;
        }
    }
    let (mut dollars, mut credits) = (None, None);
    for (usd, credit) in steps.into_values() {
        for (total, amount) in [(&mut dollars, usd), (&mut credits, credit)] {
            if let Some(n) = amount {
                *total = Some(total.unwrap_or(Decimal::ZERO).checked_add(n)?);
            }
        }
    }
    *usage = tally.totals;
    let label = |value: Decimal| value.normalize().to_string();
    Some((dollars.map(label), credits.map(label)))
}
