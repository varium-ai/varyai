//! Fingerprint-validated cache for session list activity timestamps and Codex worker filtering.
//!
//! Stores only opaque session keys (SHA-256 digests), file size/mtime stamps, epoch seconds,
//! and boolean/enum classifications—never paths, titles, or transcript content.
use super::*;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CACHE_VERSION: u32 = 2;
const MAX_CACHE_ENTRIES: usize = 50_000;
const RACY_WINDOW: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct FileStamp {
    pub len: u64,
    pub mtime_secs: i64,
    pub mtime_nanos: u32,
}

impl FileStamp {
    pub(super) fn from_dir(home: &Dir, path: &Path) -> Option<(Self, SystemTime)> {
        let meta = home.symlink_metadata(path).ok()?;
        if !meta.is_file() {
            return None;
        }
        let modified = meta.modified().ok()?.into_std();
        let (mtime_secs, mtime_nanos) = match modified.duration_since(UNIX_EPOCH) {
            Ok(d) => (i64::try_from(d.as_secs()).ok()?, d.subsec_nanos()),
            Err(e) => {
                let d = e.duration();
                let secs = i64::try_from(d.as_secs()).ok()?;
                (-secs, d.subsec_nanos())
            }
        };
        Some((
            Self {
                len: meta.len(),
                mtime_secs,
                mtime_nanos,
            },
            modified,
        ))
    }
}

pub(super) fn is_racy(modified: SystemTime, now: SystemTime) -> bool {
    match now.duration_since(modified) {
        Ok(elapsed) => elapsed < RACY_WINDOW,
        Err(future) => future.duration() < RACY_WINDOW,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ActivityFingerprint {
    pub files: Vec<FileStamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaf_hash: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum SubagentStatus {
    Valid,
    NotSubagent,
    Invalid,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CachedActivity {
    fingerprint: ActivityFingerprint,
    activity: Activity,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Activity {
    pub updated: Option<u64>,
    pub metadata_only: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CachedSubagent {
    stamp: FileStamp,
    status: SubagentStatus,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct CacheStore {
    version: u32,
    #[serde(default)]
    activity: HashMap<String, CachedActivity>,
    #[serde(default)]
    codex_subagent: HashMap<String, CachedSubagent>,
    #[serde(skip)]
    dirty: bool,
}

impl Default for CacheStore {
    fn default() -> Self {
        Self {
            version: CACHE_VERSION,
            activity: HashMap::new(),
            codex_subagent: HashMap::new(),
            dirty: false,
        }
    }
}

impl CacheStore {
    pub(super) fn load_from(path: &Path) -> Self {
        let Ok(bytes) = std::fs::read(path) else {
            return Self::default();
        };
        let Ok(mut store) = serde_json::from_slice::<Self>(&bytes) else {
            return Self::default();
        };
        if store.version != CACHE_VERSION {
            return Self::default();
        }
        if store.activity.len() > MAX_CACHE_ENTRIES {
            store.activity.clear();
        }
        if store.codex_subagent.len() > MAX_CACHE_ENTRIES {
            store.codex_subagent.clear();
        }
        store.dirty = false;
        store
    }

    pub(super) fn save_to(&mut self, path: &Path) {
        if !self.dirty {
            return;
        }
        if let Ok(bytes) = serde_json::to_vec(self) {
            if varyai_backend::config::atomic_write_private(path, &bytes).is_ok() {
                self.dirty = false;
            }
        }
    }

    pub(super) fn get_activity(
        &self,
        key: &str,
        fingerprint: &ActivityFingerprint,
    ) -> Option<Activity> {
        self.activity
            .get(key)
            .filter(|entry| &entry.fingerprint == fingerprint)
            .map(|entry| entry.activity)
    }

    pub(super) fn put_activity(
        &mut self,
        key: String,
        fingerprint: ActivityFingerprint,
        activity: Activity,
    ) {
        if let Some(existing) = self.activity.get(&key) {
            if existing.fingerprint == fingerprint && existing.activity == activity {
                return;
            }
        }
        if self.activity.len() >= MAX_CACHE_ENTRIES && !self.activity.contains_key(&key) {
            self.activity.clear();
        }
        self.activity.insert(
            key,
            CachedActivity {
                fingerprint,
                activity,
            },
        );
        self.dirty = true;
    }

    pub(super) fn get_subagent(&self, key: &str, stamp: &FileStamp) -> Option<SubagentStatus> {
        self.codex_subagent
            .get(key)
            .filter(|entry| &entry.stamp == stamp)
            .map(|entry| entry.status)
    }

    pub(super) fn put_subagent(&mut self, key: String, stamp: FileStamp, status: SubagentStatus) {
        if let Some(existing) = self.codex_subagent.get(&key) {
            if existing.stamp == stamp && existing.status == status {
                return;
            }
        }
        if self.codex_subagent.len() >= MAX_CACHE_ENTRIES && !self.codex_subagent.contains_key(&key)
        {
            self.codex_subagent.clear();
        }
        self.codex_subagent
            .insert(key, CachedSubagent { stamp, status });
        self.dirty = true;
    }
}

#[cfg(not(test))]
fn disk_path() -> PathBuf {
    varyai_backend::config::get_device_config_dir().join("session-history-index-cache.json")
}

static CACHE: LazyLock<Mutex<CacheStore>> = LazyLock::new(|| {
    #[cfg(not(test))]
    let store = CacheStore::load_from(&disk_path());
    #[cfg(test)]
    let store = CacheStore::default();
    Mutex::new(store)
});

pub(super) fn with_cache<T>(f: impl FnOnce(&mut CacheStore) -> T) -> Option<T> {
    let mut guard = CACHE.lock().ok()?;
    Some(f(&mut guard))
}

pub(super) fn flush() {
    #[cfg(not(test))]
    if let Ok(mut guard) = CACHE.lock() {
        guard.save_to(&disk_path());
    }
}
