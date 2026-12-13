//! Read only native assistant billing; never infer a price from a routing-group label.
use super::*;
use crate::proxy::usage::TokenUsage;
use rust_decimal::Decimal;

#[derive(Default)]
pub(super) struct Billing {
    ids: HashSet<String>,
    tally: standard_usage::Tally,
    cost: Decimal,
    missing_cost: bool,
    invalid_tokens: bool,
    seen: bool,
}

impl Billing {
    pub(super) fn observe(&mut self, event: &Value) {
        let message = &event["message"];
        if event["type"] != "message" || message["role"] != "assistant" {
            return;
        }
        if event["id"]
            .as_str()
            .is_some_and(|id| !self.ids.insert(id.to_owned()))
        {
            return;
        }
        self.seen = true;
        let counts = &message["usage"];
        let tokens = (|| {
            if !counts.is_object() {
                return None;
            }
            let number = |key| match counts.get(key) {
                None => Some(0),
                Some(value) => u32::try_from(value.as_u64()?).ok(),
            };
            Some(TokenUsage {
                input_tokens: number("input")?,
                output_tokens: number("output")?,
                cache_read_tokens: number("cacheRead")?,
                cache_creation_tokens: number("cacheWrite")?,
                ..Default::default()
            })
        })();
        let amount = counts
            .pointer("/cost/total")
            .filter(|value| value.is_number())
            .and_then(|value| value.to_string().parse::<Decimal>().ok())
            .filter(|amount| *amount >= Decimal::ZERO)
            // Native gateways can report zero when the selected model has no price.
            .filter(|amount| {
                !amount.is_zero() || tokens.as_ref().is_some_and(|t| !t.has_billable_tokens())
            });
        match amount.and_then(|amount| self.cost.checked_add(amount)) {
            Some(total) => self.cost = total,
            None => self.missing_cost = true,
        }
        let model = message["responseModel"]
            .as_str()
            .or_else(|| message["model"].as_str());
        if model
            .zip(tokens)
            .and_then(|(model, tokens)| self.tally.add(model, None, tokens))
            .is_none()
        {
            self.invalid_tokens = true;
        }
    }

    pub(super) fn finish(self) -> (Option<String>, usage::NativeUsage) {
        (
            (self.seen && !self.missing_cost).then(|| self.cost.normalize().to_string()),
            if self.invalid_tokens {
                Default::default()
            } else {
                self.tally.totals
            },
        )
    }
}

pub(in crate::session_manager::history) fn card(
    root: &Path,
    home: &Dir,
    file: &FileEntry,
    budget: &mut usize,
) -> Option<(Option<String>, usage::NativeUsage)> {
    if indexes::is_index(Agent::Openclaw, &file.path) {
        return indexes::openclaw_billing(root, home, file, budget).ok();
    }
    let limit = MAX_BYTES.min(*budget);
    if limit == 0
        || (!compression::packed(&file.path)
            && checked(home, &file.path).ok()?.len() > limit as u64)
    {
        return None;
    }
    let (data, complete) = bytes(home, &file.path, limit).ok()?;
    *budget = budget.saturating_sub(data.len());
    if !complete {
        return None;
    }
    let mut billing = Billing::default();
    let mut lines = data
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty());
    let header: Value = serde_json::from_slice(lines.next()?).ok()?;
    if header["type"] != "session" || header["id"] != file.id {
        return None;
    }
    for (index, line) in lines.enumerate() {
        if index >= MAX_RECORDS {
            return None;
        }
        let event: Value = serde_json::from_slice(line).ok()?;
        if event["type"] == "session" || event["sessionId"].as_str().is_some_and(|id| id != file.id)
        {
            return None;
        }
        billing.observe(&event);
    }
    Some(billing.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn zero_unpriced_and_malformed_usage_do_not_become_free_or_partial_totals() {
        for counts in [
            json!({"input":8,"output":3,"cost":{"total":0}}),
            json!({"input":8,"output":3,"cost":{"total":-1}}),
            json!({"input":"invalid","cost":{"total":0}}),
            json!({"input":8,"cost":{"total":"invalid"}}),
            json!({"input":4294967296_u64}),
        ] {
            let mut billing = Billing::default();
            billing.observe(&json!({"type":"message","id":"reply","message":{"role":"assistant","model":"fixture","usage":counts}}));
            let (cost, _) = billing.finish();
            assert!(cost.is_none());
        }
        let mut billing = Billing::default();
        billing.observe(&json!({"type":"message","id":"one","message":{"role":"assistant","model":"fixture","usage":{"input":8,"cost":{"total":0.001}}}}));
        billing.observe(&json!({"type":"message","id":"two","message":{"role":"assistant","model":"fixture","usage":{"input":8}}}));
        let (cost, tokens) = billing.finish();
        assert!(cost.is_none());
        assert_eq!(tokens["fixture"].input_tokens, 16);
    }
}
