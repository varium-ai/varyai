//! T3 Code settings path resolution.
//!
//! Projection logic and unit tests live in `varyai-agents::t3code`.

use std::path::PathBuf;

pub fn settings_path() -> PathBuf {
    let isolated = std::env::var("CC_SWITCH_TEST_HOME").is_ok_and(|home| !home.trim().is_empty());
    std::env::var_os("T3CODE_HOME")
        .filter(|path| !isolated && !path.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::config::get_home_dir().join(".t3"))
        .join("userdata/settings.json")
}
