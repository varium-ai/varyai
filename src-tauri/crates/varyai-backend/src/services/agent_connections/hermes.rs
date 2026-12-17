//! Local Hermes Desktop profiles share the upstream CLI provider format.
use super::{read, FAILED};
use std::path::{Path, PathBuf};

fn profile_name(value: &str) -> bool {
    value
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

fn profile_path(root: &Path, selected: &str) -> Result<PathBuf, String> {
    if selected.is_empty() || selected == "default" {
        return Ok(root.join("config.yaml"));
    }
    if !profile_name(selected) {
        return Err(FAILED.into());
    }
    let path = root.join("profiles").join(selected).join("config.yaml");
    if !config_paths_in(root)?.contains(&path) {
        return Err(FAILED.into());
    }
    Ok(path)
}

pub(super) fn config_paths_in(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut paths = vec![root.join("config.yaml")];
    let profiles = root.join("profiles");
    if profiles.is_symlink() {
        return Err(FAILED.into());
    }
    let entries = match std::fs::read_dir(&profiles) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(paths),
        Err(_) => return Err(FAILED.into()),
    };
    let mut count = 0;
    for entry in entries {
        count += 1;
        if count > 512 {
            return Err(FAILED.into());
        }
        let entry = entry.map_err(|_| FAILED)?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !profile_name(name) {
            continue;
        }
        let path = entry.path();
        let kind = entry.file_type().map_err(|_| FAILED)?;
        if !kind.is_dir() || kind.is_symlink() {
            continue;
        }
        let config = path.join("config.yaml");
        if config.is_symlink() {
            return Err(FAILED.into());
        }
        if config.is_file() {
            paths.push(config);
        }
        if paths.len() > 128 {
            return Err(FAILED.into());
        }
    }
    paths[1..].sort();
    Ok(paths)
}

pub(super) fn config_paths() -> Result<Vec<PathBuf>, String> {
    config_paths_in(&crate::hermes_config::get_hermes_dir())
}

fn selected_config_in(root: &Path, data: &[PathBuf]) -> Result<PathBuf, String> {
    let mut selected = read(&root.join("active_profile"))?
        .unwrap_or_default()
        .trim()
        .to_owned();
    for directory in data {
        if let Some(text) = read(&directory.join("active-profile.json"))? {
            let value: serde_json::Value = serde_json::from_str(&text).map_err(|_| FAILED)?;
            if let Some(profile) = value.get("profile").and_then(serde_json::Value::as_str) {
                selected = profile.trim().to_owned();
                break;
            }
        }
    }
    profile_path(root, &selected)
}

pub(super) fn selected_config() -> Result<PathBuf, String> {
    let root = crate::hermes_config::get_hermes_dir();
    // Desktop remembers its launch profile independently of the CLI preference.
    let data = if let Some(path) = std::env::var_os("HERMES_DESKTOP_USER_DATA_DIR") {
        vec![PathBuf::from(path)]
    } else {
        #[cfg(windows)]
        let base = std::env::var_os("CC_SWITCH_TEST_HOME")
            .map(|home| PathBuf::from(home).join("AppData/Roaming"))
            .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
            .unwrap_or_else(|| crate::config::get_home_dir().join("AppData/Roaming"));
        #[cfg(target_os = "macos")]
        let base = crate::config::get_home_dir().join("Library/Application Support");
        #[cfg(not(any(windows, target_os = "macos")))]
        let base = crate::config::get_home_dir().join(".config");
        vec![
            base.join("Hermes Agent"),
            base.join("HermesBundled"),
            base.join("Hermes"),
        ]
    };
    selected_config_in(&root, &data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hermes_desktop_profile_preference_wins_without_changing_cli_active_profile() {
        let root = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("profiles/work")).unwrap();
        std::fs::write(
            root.path().join("profiles/work/config.yaml"),
            "model: native",
        )
        .unwrap();
        std::fs::write(root.path().join("active_profile"), "default").unwrap();
        let preference = data.path().join("active-profile.json");
        std::fs::write(&preference, r#"{"profile":"work"}"#).unwrap();
        assert_eq!(
            selected_config_in(root.path(), &[data.path().into()]).unwrap(),
            root.path().join("profiles/work/config.yaml")
        );
        assert_eq!(
            std::fs::read_to_string(root.path().join("active_profile")).unwrap(),
            "default"
        );
        std::fs::write(&preference, r#"{"profile":"../../foreign"}"#).unwrap();
        assert!(selected_config_in(root.path(), &[data.path().into()]).is_err());
        std::fs::write(&preference, "malformed").unwrap();
        assert!(selected_config_in(root.path(), &[data.path().into()]).is_err());
    }

    #[test]
    fn hermes_desktop_profiles_are_bounded_local_files_not_arbitrary_paths() {
        let root = tempfile::tempdir().unwrap();
        let profile = root.path().join("profiles/work");
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::write(profile.join("config.yaml"), "theme: light").unwrap();
        std::fs::create_dir_all(root.path().join("profiles/.private")).unwrap();
        assert_eq!(
            config_paths_in(root.path()).unwrap(),
            vec![root.path().join("config.yaml"), profile.join("config.yaml")]
        );
        assert!(!profile_name("../foreign"));
        assert!(!profile_name("private/path"));
        assert_eq!(
            profile_path(root.path(), "work").unwrap(),
            profile.join("config.yaml")
        );
        assert!(profile_path(root.path(), "missing").is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.path(), root.path().join("profiles/linked")).unwrap();
            assert_eq!(config_paths_in(root.path()).unwrap().len(), 2);
        }
    }
}
