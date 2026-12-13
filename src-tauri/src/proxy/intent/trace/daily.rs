//! Local-day aggregate metadata. Forwarding only updates memory and signals a writer.
use super::Counters;
use chrono::{Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::Path,
    sync::{mpsc, Arc, Mutex},
    time::Duration,
};

const MAX_FILE: u64 = 2 * 1024 * 1024;
const MAX_GROUPS: usize = 4096;
#[derive(Clone, Default, Deserialize, Serialize)]
struct Day {
    totals: Counters,
    groups: BTreeMap<String, u64>,
}
#[derive(Clone, Default, Deserialize, Serialize)]
struct Data {
    days: BTreeMap<String, Day>,
}
enum Signal {
    Save,
    Flush(mpsc::Sender<bool>),
}
#[derive(Default)]
pub(super) struct Daily {
    data: Arc<Mutex<Data>>,
    sender: Option<mpsc::SyncSender<Signal>>,
}
pub(super) enum Event<'a> {
    Request,
    Retry,
    Error,
    Group(&'a str),
}
fn invalid() -> io::Error {
    io::Error::other("Daily routing counters unavailable")
}
fn today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}
fn valid_day(day: &str) -> bool {
    NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .is_ok_and(|date| date.format("%Y-%m-%d").to_string() == day)
}
impl Daily {
    pub(super) fn new(root: &Path) -> io::Result<Self> {
        super::history::private_root(root)?;
        let path = root.join("daily-counters.json");
        let data = match fs::symlink_metadata(&path) {
            Ok(meta)
                if meta.is_file() && !meta.file_type().is_symlink() && meta.len() <= MAX_FILE =>
            {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if meta.permissions().mode() & 0o077 != 0 {
                        return Err(invalid());
                    }
                }
                let data: Data = serde_json::from_reader(super::history::open(&path, false)?)
                    .map_err(|_| invalid())?;
                if data.days.len() > 2
                    || data.days.iter().any(|(day, value)| {
                        !valid_day(day)
                            || value.groups.len() > MAX_GROUPS
                            || value
                                .groups
                                .keys()
                                .any(|id| !crate::services::intent_routing::valid_id(id))
                    })
                {
                    return Err(invalid());
                }
                data
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Data::default(),
            _ => return Err(invalid()),
        };
        let data = Arc::new(Mutex::new(data));
        let shared = data.clone();
        let (sender, receiver) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("routing-daily-counters".into())
            .spawn(move || {
                while let Ok(signal) = receiver.recv() {
                    let result = save(&path, &shared);
                    if result.is_err() {
                        log::warn!("[Routing] daily_counter_persistence_unavailable");
                    }
                    if let Signal::Flush(done) = signal {
                        let _ = done.send(result.is_ok());
                    }
                }
            })?;
        Ok(Self {
            data,
            sender: Some(sender),
        })
    }
    pub(super) fn record(&self, day: &str, event: Event<'_>) {
        self.record_on(day, event, Local::now().date_naive());
    }
    fn record_on(&self, day: &str, event: Event<'_>, now: NaiveDate) {
        let Ok(mut data) = self.data.lock() else {
            return;
        };
        let date = now.format("%Y-%m-%d").to_string();
        // Retain the previous day for requests completing across midnight.
        let previous = (now - chrono::Duration::days(1))
            .format("%Y-%m-%d")
            .to_string();
        data.days.retain(|key, _| key == &date || key == &previous);
        if day != date && day != previous {
            return;
        }
        let row = data.days.entry(day.into()).or_default();
        match event {
            Event::Request => row.totals.requests = row.totals.requests.saturating_add(1),
            Event::Retry => row.totals.rerouted = row.totals.rerouted.saturating_add(1),
            Event::Error => row.totals.errors = row.totals.errors.saturating_add(1),
            Event::Group(id) => {
                if !crate::services::intent_routing::valid_id(id)
                    || (!row.groups.contains_key(id) && row.groups.len() >= MAX_GROUPS)
                {
                    return;
                }
                let count = row.groups.entry(id.into()).or_default();
                *count = count.saturating_add(1);
            }
        }
        drop(data);
        if let Some(sender) = &self.sender {
            let _ = sender.try_send(Signal::Save);
        }
    }
    pub(super) fn snapshot(&self) -> (Counters, BTreeMap<String, u64>) {
        self.snapshot_on(&today())
    }
    fn snapshot_on(&self, day: &str) -> (Counters, BTreeMap<String, u64>) {
        self.data
            .lock()
            .ok()
            .and_then(|data| data.days.get(day).cloned())
            .map(|day| (day.totals, day.groups))
            .unwrap_or_default()
    }
    pub(super) fn flush(&self) -> io::Result<()> {
        let Some(sender) = &self.sender else {
            return Ok(());
        };
        let (done, wait) = mpsc::channel();
        sender.send(Signal::Flush(done)).map_err(|_| invalid())?;
        match wait.recv_timeout(Duration::from_secs(5)) {
            Ok(true) => Ok(()),
            _ => Err(invalid()),
        }
    }
}
fn save(path: &Path, data: &Arc<Mutex<Data>>) -> io::Result<()> {
    let snapshot = data.lock().map_err(|_| invalid())?.clone();
    let bytes = serde_json::to_vec(&snapshot).map_err(|_| invalid())?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(invalid());
    }
    if fs::symlink_metadata(path).is_ok_and(|meta| !meta.is_file() || meta.file_type().is_symlink())
    {
        return Err(invalid());
    }
    crate::config::atomic_write_private(path, &bytes).map_err(|_| invalid())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_day_rollover_hides_yesterday_without_resetting_saved_totals() {
        let daily = Daily::default();
        let first = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        let next = first + chrono::Duration::days(1);
        daily.record_on("2026-12-11", Event::Request, first);
        daily.record_on("2026-12-12", Event::Request, next);
        daily.record_on("2026-12-11", Event::Retry, next);
        daily.record_on("2026-12-11", Event::Error, next);
        let yesterday = daily.snapshot_on("2026-12-11").0;
        let today = daily.snapshot_on("2026-12-12").0;
        assert_eq!(
            (yesterday.requests, yesterday.rerouted, yesterday.errors),
            (1, 1, 1)
        );
        assert_eq!((today.requests, today.rerouted, today.errors), (1, 0, 0));
        assert_eq!(daily.snapshot_on("2026-12-13").0.requests, 0);
    }
    #[test]
    fn malformed_aggregate_is_not_overwritten() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("daily-counters.json");
        fs::write(&path, b"{").unwrap();
        assert!(Daily::new(root.path()).is_err());
        assert_eq!(fs::read(path).unwrap(), b"{");
    }
}
