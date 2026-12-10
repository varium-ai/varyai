//! Device-local invitation eligibility and an explicit, fixed GitHub CLI action.

use chrono::{DateTime, Local, NaiveDate};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, SystemTime},
};
use tokio::process::Command;

const REQUIRED_DAYS: usize = 3;
const STAR_TIMEOUT: Duration = Duration::from_secs(15);
static USAGE: OnceLock<(Arc<UsageDays>, SyncSender<SystemTime>)> = OnceLock::new();
static STAR_IN_FLIGHT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct UsageDays {
    path: PathBuf,
    days: Mutex<BTreeSet<NaiveDate>>,
    eligible: AtomicBool,
}

impl UsageDays {
    fn new(path: PathBuf) -> Self {
        let days: BTreeSet<NaiveDate> = std::fs::read(&path)
            .ok()
            .filter(|data| data.len() <= 256)
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        Self {
            path,
            eligible: AtomicBool::new(days.len() >= REQUIRED_DAYS),
            days: Mutex::new(days),
        }
    }

    fn eligible(&self) -> bool {
        self.eligible.load(Ordering::Relaxed)
    }

    fn record(&self, day: NaiveDate) {
        let Ok(mut days) = self.days.lock() else {
            return;
        };
        if days.len() >= REQUIRED_DAYS || !days.insert(day) {
            return;
        }
        let saved = serde_json::to_vec(&*days)
            .is_ok_and(|bytes| crate::config::atomic_write_private(&self.path, &bytes).is_ok());
        if !saved {
            days.remove(&day);
            return;
        }
        self.eligible
            .store(days.len() >= REQUIRED_DAYS, Ordering::Relaxed);
    }
}

pub(crate) fn init(path: PathBuf) {
    let days = Arc::new(UsageDays::new(path));
    let (send, receive) = mpsc::sync_channel::<SystemTime>(16);
    let worker = Arc::clone(&days);
    if std::thread::Builder::new()
        .name("star-invitation-usage".into())
        .spawn(move || {
            for at in receive {
                worker.record(DateTime::<Local>::from(at).date_naive());
            }
        })
        .is_ok()
    {
        let _ = USAGE.set((days, send));
    }
}

pub(crate) fn record_completed_model_request() {
    if let Some((days, send)) = USAGE.get() {
        if !days.eligible() {
            let _ = send.try_send(SystemTime::now());
        }
    }
}

pub(crate) fn needs_usage_days() -> bool {
    USAGE.get().is_some_and(|(days, _)| !days.eligible())
}

#[tauri::command]
pub(crate) fn is_star_invitation_eligible() -> bool {
    USAGE.get().is_some_and(|(days, _)| days.eligible())
}

fn find_gh() -> Option<PathBuf> {
    #[cfg(windows)]
    let filename = "gh.exe";
    #[cfg(not(windows))]
    let filename = "gh";
    #[cfg_attr(not(any(target_os = "macos", windows)), allow(unused_mut))]
    let mut directories = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default();
    #[cfg(target_os = "macos")]
    directories.extend([
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ]);
    #[cfg(windows)]
    for key in [
        "ProgramFiles",
        "ProgramW6432",
        "ProgramFiles(x86)",
        "LOCALAPPDATA",
    ] {
        if let Some(root) = std::env::var_os(key) {
            let root = PathBuf::from(root);
            directories.push(root.join("GitHub CLI"));
            if key == "LOCALAPPDATA" {
                directories.push(root.join("Microsoft").join("WinGet").join("Links"));
            }
        }
    }
    directories
        .into_iter()
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join(filename))
        .find(|path| crate::commands::misc::is_executable_file(path))
}

fn star_command(path: &Path) -> Command {
    let mut command = Command::new(path);
    command
        .args([
            "api",
            "--hostname",
            "github.com",
            "-X",
            "PUT",
            "user/starred/varium-ai/varyai",
        ])
        .env("GH_PROMPT_DISABLED", "1")
        .env_remove("GH_TOKEN")
        .env_remove("GITHUB_TOKEN")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    command
}

async fn run(mut command: Command, timeout: Duration) -> bool {
    matches!(tokio::time::timeout(timeout, command.status()).await, Ok(Ok(status)) if status.success())
}

#[tauri::command]
pub(crate) async fn star_varyai_repository() -> bool {
    let Ok(_guard) = STAR_IN_FLIGHT.try_lock() else {
        return false;
    };
    let Ok(Some(path)) = tokio::task::spawn_blocking(find_gh).await else {
        return false;
    };
    run(star_command(&path), STAR_TIMEOUT).await
}

#[cfg(test)]
#[path = "star_invitation_tests.rs"]
mod tests;
