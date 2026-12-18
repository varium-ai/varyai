//! Shared desktop presence and version discovery. Never launch an application.
use super::*;

#[cfg(any(windows, test, feature = "test-support"))]
pub mod windows;

pub const UPDATE_STAGE_PREFIX: &str = ".varyai-agent-update-";
pub const INSTALL_STAGE_PREFIX: &str = ".varyai-agent-install-";

pub fn excluded_desktop_bundle_path(path: &Path) -> bool {
    path.components().any(|component| {
        let name = component.as_os_str();
        name == ".Trash"
            || name == ".Trashes"
            || [UPDATE_STAGE_PREFIX, INSTALL_STAGE_PREFIX]
                .iter()
                .any(|prefix| name.as_encoded_bytes().starts_with(prefix.as_bytes()))
    })
}

fn ids(app: &str) -> &'static [&'static str] {
    match app {
        "workbuddy" => &["com.tencent.workbuddy.mac"],
        "workbuddy-ai" => &["com.workbuddy.workbuddy-ai"],
        "claude-desktop" => &["com.anthropic.claudefordesktop"],
        "codex" => &["com.openai.codex"],
        "hermes" => &["com.nousresearch.hermes-bundled", "com.nousresearch.hermes"],
        "trae" => &["cn.trae.app"],
        "trae-intl" => &["com.trae.app"],
        "qoder" => &["com.qodercn.app"],
        "doubaowork" => &["com.work.pc.doubao"],
        "qwen" => &["com.alibaba.qwen-code"],
        "deepseek-harness" => &["com.deepseek.dsh"],
        "bosagent" => varyai_agent_spec::AgentId::BosAgent
            .spec()
            .desktop
            .map_or(&[], |desktop| desktop.macos_bundle_ids),
        "t3code" => &["com.t3tools.t3code"],
        _ => &[],
    }
}

pub fn find_in(app: &str, roots: &[PathBuf]) -> Option<PathBuf> {
    if agent_desktop_bundles(app).is_empty() {
        return None;
    }
    if app == "bosagent" {
        return ids(app).iter().find_map(|id| {
            find_matching(app, roots, |path, _| {
                bosagent_bundle_id(path).as_deref() == Some(*id)
            })
        });
    }
    find_matching(app, roots, |path, named| matches(app, path, named))
}

fn find_matching(
    app: &str,
    roots: &[PathBuf],
    matches: impl Fn(&Path, bool) -> bool,
) -> Option<PathBuf> {
    for root in roots {
        for name in agent_desktop_bundles(app) {
            let path = root.join(name);
            if matches(&path, true) {
                return Some(path);
            }
        }
        let mut folders = vec![root.clone()];
        if let Ok(entries) = std::fs::read_dir(root) {
            let mut nested = entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    !excluded_desktop_bundle_path(path)
                        && path.is_dir()
                        && !path.is_symlink()
                        && path.extension().is_none_or(|ext| ext != "app")
                })
                .collect::<Vec<_>>();
            nested.sort();
            folders.extend(nested);
        }
        for folder in folders {
            let Ok(entries) = std::fs::read_dir(folder) else {
                continue;
            };
            let mut bundles = entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "app"))
                .collect::<Vec<_>>();
            bundles.sort();
            for path in bundles {
                let named = path.file_name().is_some_and(|name| {
                    agent_desktop_bundles(app)
                        .iter()
                        .any(|known| name == *known)
                });
                if matches(&path, named) {
                    return Some(path);
                }
            }
        }
    }
    None
}

pub fn bosagent_bundle_id(path: &Path) -> Option<String> {
    let resolved = path.canonicalize().ok()?;
    if path.is_symlink() || !resolved.is_dir() || excluded_desktop_bundle_path(&resolved) {
        return None;
    }
    field(path, "CFBundleIdentifier").filter(|id| ids("bosagent").contains(&id.as_str()))
}

fn matches(app: &str, path: &Path, named: bool) -> bool {
    let Ok(resolved) = path.canonicalize() else {
        return false;
    };
    if !resolved.is_dir() || excluded_desktop_bundle_path(&resolved) {
        return false;
    }
    match field(path, "CFBundleIdentifier") {
        Some(id) if !ids(app).is_empty() => ids(app).contains(&id.as_str()),
        // ChatGPT has historically named two different OpenAI applications.
        _ if app == "codex" && path.file_name().is_some_and(|name| name == "ChatGPT.app") => false,
        _ => named,
    }
}

#[cfg(target_os = "macos")]
pub fn field(bundle: &Path, key: &str) -> Option<String> {
    use objc2_foundation::{
        NSData, NSDictionary, NSPropertyListMutabilityOptions, NSPropertyListSerialization,
        NSString,
    };
    let bytes = std::fs::read(bundle.join("Contents/Info.plist")).ok()?;
    if bytes.len() > 1024 * 1024 {
        return None;
    }
    let data = NSData::from_vec(bytes);
    // A null format pointer is allowed; Foundation owns the returned immutable tree.
    let value = unsafe {
        NSPropertyListSerialization::propertyListWithData_options_format_error(
            &data,
            NSPropertyListMutabilityOptions::empty(),
            std::ptr::null_mut(),
        )
    }
    .ok()?;
    let dict = value.downcast_ref::<NSDictionary>()?;
    let value = dict.objectForKey(&NSString::from_str(key))?;
    Some(value.downcast_ref::<NSString>()?.to_string())
}

#[cfg(not(target_os = "macos"))]
pub fn field(bundle: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(bundle.join("Contents/Info.plist")).ok()?;
    let pattern = regex::Regex::new(&format!(
        r"<key>{}</key>\s*<string>([^<]+)</string>",
        regex::escape(key)
    ))
    .ok()?;
    Some(pattern.captures(&text)?.get(1)?.as_str().into())
}

pub fn find(app: &str) -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let roots = [
        PathBuf::from("/Applications"),
        crate::config::get_home_dir().join("Applications"),
    ];
    find_in(app, &roots).or_else(|| spotlight(app))
}

#[cfg(all(target_os = "macos", not(any(test, feature = "test-support"))))]
fn spotlight(app: &str) -> Option<PathBuf> {
    use once_cell::sync::Lazy;
    use std::{
        collections::HashMap,
        process::{Command, Stdio},
        sync::Mutex,
        time::{Duration, Instant},
    };
    struct CachedPaths {
        checked: Instant,
        paths: Vec<PathBuf>,
    }
    static CACHE: Lazy<Mutex<HashMap<String, CachedPaths>>> =
        Lazy::new(|| Mutex::new(HashMap::new()));
    if std::env::var_os("CC_SWITCH_TEST_HOME").is_some() || ids(app).is_empty() {
        return None;
    }
    let cached = CACHE.lock().ok().and_then(|cache| {
        cache
            .get(app)
            .filter(|answer| answer.checked.elapsed() < Duration::from_secs(30))
            .map(|answer| answer.paths.clone())
    });
    let paths = cached.unwrap_or_else(|| {
        let query = ids(app)
            .iter()
            .map(|id| format!("kMDItemCFBundleIdentifier == '{id}'"))
            .collect::<Vec<_>>()
            .join(" || ");
        let mut paths = vec![];
        if let Ok(mut child) = Command::new("/usr/bin/mdfind")
            .args(["-0", &query])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            let start = Instant::now();
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => {
                        if let Ok(output) = child.wait_with_output() {
                            if output.status.success() && output.stdout.len() <= 256 * 1024 {
                                paths = output
                                    .stdout
                                    .split(|byte| *byte == 0)
                                    .filter(|bytes| !bytes.is_empty())
                                    .filter_map(|bytes| std::str::from_utf8(bytes).ok())
                                    .map(PathBuf::from)
                                    .collect();
                            }
                        }
                        break;
                    }
                    Ok(None) if start.elapsed() < Duration::from_millis(750) => {
                        std::thread::sleep(Duration::from_millis(10))
                    }
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                }
            }
        }
        if let Ok(mut cache) = CACHE.lock() {
            cache.insert(
                app.into(),
                CachedPaths {
                    checked: Instant::now(),
                    paths: paths.clone(),
                },
            );
        }
        paths
    });
    if app == "bosagent" {
        return ids(app).iter().find_map(|id| {
            paths
                .iter()
                .find(|path| bosagent_bundle_id(path).as_deref() == Some(*id))
                .cloned()
        });
    }
    paths.into_iter().find(|path| matches(app, path, false))
}

#[cfg(any(not(target_os = "macos"), test, feature = "test-support"))]
fn spotlight(_: &str) -> Option<PathBuf> {
    None
}

pub fn update_channel_matches(app: &str, bundle: &Path) -> bool {
    if app == "deepseek-harness" {
        let Ok(bytes) = std::fs::read(bundle.join("Contents/Resources/app-update.yml")) else {
            return false;
        };
        if bytes.len() > 64 * 1024 {
            return false;
        }
        let Ok(feed) = serde_yaml::from_slice::<serde_json::Value>(&bytes) else {
            return false;
        };
        return feed["provider"] == "generic"
            && feed["channel"] == "nightly"
            && feed["url"].as_str().is_some_and(|url| {
                url.trim_end_matches('/')
                    == "https://download.deepseek.com/dsh-desk/feeds/mac-arm64"
            });
    }
    app != "workbuddy"
        || (field(bundle, "CFBundleIdentifier").as_deref() != Some("com.workbuddy.workbuddy-ai")
            && bundle
                .file_name()
                .is_none_or(|name| name != "WorkBuddy AI.app"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hermes_desktop_uses_official_identity_without_cli_or_config_evidence() {
        let root = tempfile::tempdir().unwrap();
        for (name, id) in [
            ("Hermes Agent.app", "com.nousresearch.hermes-bundled"),
            ("Renamed.app", "com.nousresearch.hermes"),
        ] {
            let path = bundle(root.path(), name, id);
            assert_eq!(find_in("hermes", &[root.path().into()]), Some(path.clone()));
            std::fs::remove_dir_all(path).unwrap();
        }
        for id in [
            "com.nousresearch.hermes-light",
            "com.nousresearch.hermes-bundled-canary",
            "synthetic.other",
        ] {
            let path = bundle(root.path(), "Hermes.app", id);
            assert!(find_in("hermes", &[root.path().into()]).is_none());
            std::fs::remove_dir_all(path).unwrap();
        }
    }

    #[test]
    fn deepseek_updates_require_the_installed_public_channel() {
        let root = tempfile::tempdir().unwrap();
        let resources = root.path().join("Contents/Resources");
        std::fs::create_dir_all(&resources).unwrap();
        let feed = "provider: generic\nchannel: nightly\nurl: https://download.deepseek.com/dsh-desk/feeds/mac-arm64/\n";
        std::fs::write(resources.join("app-update.yml"), feed).unwrap();
        assert!(update_channel_matches("deepseek-harness", root.path()));
        for changed in [
            feed.replace("nightly", "stable"),
            feed.replace("download.deepseek.com", "example.invalid"),
        ] {
            std::fs::write(resources.join("app-update.yml"), changed).unwrap();
            assert!(!update_channel_matches("deepseek-harness", root.path()));
        }
    }

    fn bundle(root: &Path, name: &str, id: &str) -> PathBuf {
        let path = root.join(name);
        std::fs::create_dir_all(path.join("Contents")).unwrap();
        std::fs::write(path.join("Contents/Info.plist"), format!(r#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{id}</string><key>CFBundleShortVersionString</key><string>5.6.2</string></dict></plist>"#)).unwrap();
        path
    }

    #[test]
    fn bosagent_discovers_domestic_international_and_legacy_bundle_identities() {
        for (name, id) in [
            ("BosAgent-AI智能助手.app", "dev.bosagent.app.cn"),
            ("BosAgent.app", "dev.bosagent.app.global"),
            ("Renamed BosAgent.app", "dev.bosagent.app"),
        ] {
            let root = tempfile::tempdir().unwrap();
            let path = bundle(root.path(), name, id);
            assert_eq!(find_in("bosagent", &[root.path().into()]), Some(path));
        }
        let root = tempfile::tempdir().unwrap();
        bundle(root.path(), "BosAgent.app", "dev.bosagent.app.cn.test");
        assert!(find_in("bosagent", &[root.path().into()]).is_none());
        let global = tempfile::tempdir().unwrap();
        bundle(global.path(), "BosAgent.app", "dev.bosagent.app.global");
        let domestic = bundle(root.path(), "Renamed.app", "dev.bosagent.app.cn");
        assert_eq!(
            find_in("bosagent", &[global.path().into(), root.path().into()]),
            Some(domestic)
        );
    }

    #[test]
    fn every_supported_desktop_is_found_in_an_application_subfolder() {
        for (app, name) in [
            ("claude-desktop", "Claude.app"),
            ("codex", "Codex.app"),
            ("workbuddy", "WorkBuddy.app"),
            ("workbuddy-ai", "WorkBuddy AI.app"),
            ("qoder", "Qoder CN.app"),
            ("doubaowork", "DoubaoWork.app"),
            ("trae", "Trae CN.app"),
            ("kimi", "Kimi Code.app"),
            ("qwen", "Qwen Code Desktop.app"),
            ("zcode", "ZCode.app"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let nested = dir.path().join("AI Tools");
            std::fs::create_dir(&nested).unwrap();
            let path = bundle(
                &nested,
                name,
                ids(app).first().copied().unwrap_or("test.synthetic"),
            );
            assert_eq!(find_in(app, &[dir.path().into()]), Some(path), "{app}");
        }
    }

    #[test]
    fn discovery_skips_update_backups_with_a_matching_name_or_identity() {
        let dir = tempfile::tempdir().unwrap();
        let stage = dir.path().join(".varyai-agent-update-fixture");
        for (app, name) in [
            ("claude-desktop", "Claude.app"),
            ("codex", "Codex.app"),
            ("workbuddy", "WorkBuddy.app"),
            ("workbuddy-ai", "WorkBuddy AI.app"),
            ("doubaowork", "DoubaoWork.app"),
            ("qoder", "Qoder CN.app"),
            ("trae", "Trae CN.app"),
            ("trae-intl", "Trae.app"),
            ("kimi", "Kimi Code.app"),
            ("zcode", "ZCode.app"),
            ("qwen", "Qwen Code Desktop.app"),
            ("deepseek-harness", "DeepSeek Harness.app"),
            ("t3code", "T3 Code.app"),
        ] {
            let id = ids(app).first().copied().unwrap_or("test.synthetic");
            let backup = bundle(&stage, name, id);
            assert!(!matches(app, &backup, true), "{app}");
            assert!(find_in(app, &[dir.path().into()]).is_none(), "{app}");
            let installed = bundle(&dir.path().join("Tools"), name, id);
            assert_eq!(find_in(app, &[dir.path().into()]), Some(installed), "{app}");
        }
    }

    #[test]
    fn trashed_desktop_bundles_do_not_count_as_installed() {
        let dir = tempfile::tempdir().unwrap();
        for trash in [".Trash", ".Trashes/501"] {
            let root = dir.path().join(trash);
            let path = bundle(&root, "DoubaoWork.app", "com.work.pc.doubao");
            assert!(!matches("doubaowork", &path, false));
            assert!(find_in("doubaowork", &[root]).is_none());
        }
    }

    #[cfg(unix)]
    #[test]
    fn application_symlinks_to_trashed_bundles_do_not_count_as_installed() {
        let dir = tempfile::tempdir().unwrap();
        let path = bundle(
            &dir.path().join(".Trash"),
            "DoubaoWork.app",
            "com.work.pc.doubao",
        );
        let apps = dir.path().join("Applications");
        std::fs::create_dir(&apps).unwrap();
        let alias = apps.join("DoubaoWork.app");
        std::os::unix::fs::symlink(&path, &alias).unwrap();
        assert!(!matches("doubaowork", &alias, false));
        assert!(find_in("doubaowork", &[apps]).is_none());
    }

    #[test]
    fn workbuddy_builds_and_renamed_bundles_are_detected_by_identity() {
        for (name, id) in [
            ("WorkBuddy.app", "com.tencent.workbuddy.mac"),
            ("Renamed.app", "com.tencent.workbuddy.mac"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = bundle(dir.path(), name, id);
            assert_eq!(find_in("workbuddy", &[dir.path().into()]), Some(path));
        }
    }

    #[test]
    fn workbuddy_international_bundles_do_not_count_as_china_installations() {
        for name in ["WorkBuddy AI.app", "WorkBuddy.app", "Renamed.app"] {
            let dir = tempfile::tempdir().unwrap();
            let path = bundle(dir.path(), name, "com.workbuddy.workbuddy-ai");
            assert_eq!(
                find_in("workbuddy-ai", &[dir.path().into()]),
                Some(path.clone())
            );
            assert!(!matches("workbuddy", &path, false));
            assert!(find_in("workbuddy", &[dir.path().into()]).is_none());
        }
    }

    #[test]
    fn workbuddy_china_removal_is_not_masked_by_an_international_installation() {
        let dir = tempfile::tempdir().unwrap();
        let apps = dir.path().join("Applications");
        let domestic = bundle(&apps, "WorkBuddy.app", "com.tencent.workbuddy.mac");
        let international = bundle(&apps, "WorkBuddy AI.app", "com.workbuddy.workbuddy-ai");
        assert_eq!(
            find_in("workbuddy", std::slice::from_ref(&apps)),
            Some(domestic.clone())
        );
        let trash = dir.path().join(".Trash");
        std::fs::create_dir(&trash).unwrap();
        std::fs::rename(&domestic, trash.join("WorkBuddy.app")).unwrap();
        assert_eq!(
            find_in("workbuddy-ai", std::slice::from_ref(&apps)),
            Some(international)
        );
        assert!(find_in("workbuddy", &[apps, trash]).is_none());
    }

    #[test]
    fn workbuddy_international_name_without_metadata_is_not_a_china_installation() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("WorkBuddy AI.app")).unwrap();
        assert!(find_in("workbuddy", &[dir.path().into()]).is_none());
    }

    #[test]
    fn workbuddy_update_channels_keep_the_international_build_separate() {
        let dir = tempfile::tempdir().unwrap();
        let international = bundle(dir.path(), "Renamed.app", "com.workbuddy.workbuddy-ai");
        assert!(!update_channel_matches("workbuddy", &international));
        let domestic = bundle(dir.path(), "WorkBuddy.app", "com.tencent.workbuddy.mac");
        assert!(update_channel_matches("workbuddy", &domestic));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn binary_metadata_and_external_renames_remain_readable() {
        let dir = tempfile::tempdir().unwrap();
        let path = bundle(dir.path(), "Renamed.app", "com.tencent.workbuddy.mac");
        assert!(std::process::Command::new("/usr/bin/plutil")
            .args(["-convert", "binary1"])
            .arg(path.join("Contents/Info.plist"))
            .status()
            .unwrap()
            .success());
        assert_eq!(
            find_in("workbuddy", &[dir.path().into()]),
            Some(path.clone())
        );
        assert_eq!(
            field(&path, "CFBundleShortVersionString").as_deref(),
            Some("5.6.2")
        );
        assert!(field(&path, "MissingKey").is_none());
    }

    #[test]
    fn misleading_names_chatgpt_and_leftover_configuration_do_not_count() {
        let dir = tempfile::tempdir().unwrap();
        bundle(dir.path(), "WorkBuddy.app", "test.other");
        bundle(dir.path(), "ChatGPT.app", "com.openai.chat");
        std::fs::create_dir(dir.path().join(".workbuddy-ai")).unwrap();
        assert!(find_in("workbuddy", &[dir.path().into()]).is_none());
        assert!(find_in("codex", &[dir.path().into()]).is_none());
        let path = bundle(dir.path(), "ChatGPT.app", "com.openai.codex");
        assert_eq!(find_in("codex", &[dir.path().into()]), Some(path));
    }

    #[test]
    fn arbitrary_config_directories_and_bundles_are_not_traversed() {
        let dir = tempfile::tempdir().unwrap();
        let outer = dir.path().join("Other.app");
        bundle(&outer, "WorkBuddy.app", "com.tencent.workbuddy.mac");
        assert!(find_in("workbuddy", &[dir.path().into()]).is_none());
        let missing = dir.path().join("missing");
        assert!(find_in("workbuddy", std::slice::from_ref(&missing)).is_none());
        assert!(!missing.exists());
    }

    #[test]
    fn qwen_code_desktop_matches_bundle_and_rejects_consumer_qwen_app() {
        let dir = tempfile::tempdir().unwrap();
        let consumer = bundle(dir.path(), "Qwen.app", "com.alibaba.qwen");
        assert!(find_in("qwen", &[dir.path().into()]).is_none());
        assert!(!matches("qwen", &consumer, false));

        let desktop = bundle(dir.path(), "Qwen Code Desktop.app", "com.alibaba.qwen-code");
        assert_eq!(find_in("qwen", &[dir.path().into()]), Some(desktop));

        let renamed_dir = tempfile::tempdir().unwrap();
        let renamed = bundle(renamed_dir.path(), "Renamed.app", "com.alibaba.qwen-code");
        assert_eq!(find_in("qwen", &[renamed_dir.path().into()]), Some(renamed));
    }
}
