use chrono::{Days, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::{btree_map::Entry, BTreeMap, BTreeSet};

/// First locally observed confirmation time (Unix milliseconds) per account and service day.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub(super) struct CheckinHistory(BTreeMap<String, BTreeMap<String, i64>>);

impl CheckinHistory {
    pub(super) fn remember(&mut self, account: &str, day: &str, confirmed_at: i64) -> bool {
        if let Entry::Vacant(entry) = self.0.entry(account.into()).or_default().entry(day.into()) {
            entry.insert(confirmed_at);
            true
        } else {
            false
        }
    }

    pub(super) fn recent_dates<'a>(
        &'a self,
        account: &str,
        today: &str,
        legacy: impl IntoIterator<Item = &'a str>,
    ) -> Vec<String> {
        let Ok(last) = NaiveDate::parse_from_str(today, "%Y-%m-%d") else {
            return Vec::new();
        };
        let Some(first) = last.checked_sub_days(Days::new(6)) else {
            return Vec::new();
        };
        let first = first.to_string();
        self.0
            .get(account)
            .into_iter()
            .flat_map(|days| days.keys().map(String::as_str))
            .chain(legacy)
            .filter(|date| {
                *date >= first.as_str()
                    && *date <= today
                    && date.len() == 10
                    && NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok()
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(str::to_owned)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_dates_keep_the_first_timestamp_and_merge_dated_receipts() {
        let mut history = CheckinHistory::default();
        assert!(history.remember("account-a", "2026-11-28", 1000));
        assert!(!history.remember("account-a", "2026-11-28", 2000));
        assert!(history.remember("account-a", "2026-11-25", 3000));
        assert!(history.remember("account-a", "2026-11-26", 3500));
        assert!(history.remember("account-b", "2026-11-29", 4000));
        let json = serde_json::to_value(&history).unwrap();
        assert_eq!(json["account-a"]["2026-11-28"], 1000);
        assert_eq!(
            history.recent_dates(
                "account-a",
                "2026-12-02",
                ["2026-11-28", "2026-11-30", "2026-11-31", "2026-12-03"]
            ),
            ["2026-11-26", "2026-11-28", "2026-11-30"]
        );
    }
}
