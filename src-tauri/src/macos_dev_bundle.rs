//! Give `tauri dev` a real bundle identity without losing hot reload or its PID.
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    io::Write,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const STAMP_SUFFIX: &str = ".dev-stamp";

pub fn reexec_if_needed(config: &tauri::Config) -> io::Result<()> {
    if !tauri::is_dev() {
        return Ok(());
    }
    let source = std::env::current_exe()?;
    if app_for_executable(&source).is_some() {
        return Ok(());
    }
    let executable = sync_bundle(
        &source,
        config,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("icons/icon.icns"),
        codesign_bundle,
    )?;
    // exec preserves the PID watched by Tauri, inherited environment, working
    // directory, stdout/stderr and app arguments. It creates no second gateway.
    use std::os::unix::process::CommandExt;
    Err(Command::new(executable)
        .args(std::env::args_os().skip(1))
        .exec())
}

fn codesign_bundle(bundle: &Path) -> io::Result<()> {
    // A freshly compiled executable needs a fresh ad-hoc signature. No installed
    // app is changed, and no certificate or notarization credentials are needed.
    let signed = Command::new("/usr/bin/codesign")
        .args(["--force", "--sign", "-"])
        .arg(bundle)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if !signed.success() {
        return Err(io::Error::other("development app signing failed"));
    }
    Ok(())
}

fn app_for_executable(executable: &Path) -> Option<PathBuf> {
    let macos = executable.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    (macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && app.extension()? == "app")
        .then(|| app.to_path_buf())
}

fn xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\"', "&quot;")
        .replace('\'', "&apos;")
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("missing parent"))?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}

fn file_fingerprint(path: &Path) -> io::Result<String> {
    let meta = fs::metadata(path)?;
    Ok(format!(
        "{}:{}:{}:{}:{}:{}",
        meta.len(),
        meta.mtime(),
        meta.mtime_nsec(),
        meta.ctime(),
        meta.ctime_nsec(),
        meta.ino()
    ))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn render_plist(name: &str, identifier: &str, binary: &str) -> String {
    let name = xml(name);
    let identifier = xml(identifier);
    let binary = xml(binary);
    let version = xml(env!("CARGO_PKG_VERSION"));
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{identifier}</string>
<key>CFBundleName</key><string>{name}</string>
<key>CFBundleDisplayName</key><string>{name}</string>
<key>CFBundleExecutable</key><string>{binary}</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
<key>CFBundleDevelopmentRegion</key><string>en</string>
<key>CFBundleLocalizations</key><array>
<string>en</string>
<string>zh-Hans</string>
<string>zh-Hant</string>
<string>ja</string>
</array>
<key>CFBundleVersion</key><string>{version}</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
<key>CFBundleIconFile</key><string>icon.icns</string>
<key>LSMinimumSystemVersion</key><string>12.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>"#
    )
}

/// Copy `source` to a fresh non-existent path inside a temporary sibling directory so
/// macOS `std::fs::copy` can use APFS `clonefile` (zero-copy CoW), then atomically
/// replace `executable` without truncating any currently running image.
fn stage_executable_atomic(source: &Path, executable: &Path) -> io::Result<()> {
    let macos = executable
        .parent()
        .ok_or_else(|| io::Error::other("missing MacOS directory"))?;
    let binary = executable
        .file_name()
        .ok_or_else(|| io::Error::other("missing executable file name"))?;
    let stage_dir = tempfile::Builder::new()
        .prefix(".varyai-stage-")
        .tempdir_in(macos)?;
    let staged = stage_dir.path().join(binary);
    fs::copy(source, &staged)?;
    fs::rename(&staged, executable)?;
    Ok(())
}

fn sync_bundle<F>(
    source: &Path,
    config: &tauri::Config,
    icon: &Path,
    mut sign: F,
) -> io::Result<PathBuf>
where
    F: FnMut(&Path) -> io::Result<()>,
{
    let parent = source
        .parent()
        .ok_or_else(|| io::Error::other("missing executable directory"))?;
    let name = config.product_name.as_deref().unwrap_or("Vary AI");
    if name.contains('/') || name.contains('\0') {
        return Err(io::Error::other("invalid development app name"));
    }
    let binary = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| io::Error::other("invalid development executable name"))?;
    let dev_bundle_dir = parent.join("bundle/dev");
    let app_dir = dev_bundle_dir.join(format!("{name}.app"));
    let contents = app_dir.join("Contents");
    let macos = contents.join("MacOS");
    let resources = contents.join("Resources");
    let executable = macos.join(binary);
    let plist_path = contents.join("Info.plist");
    let icon_dest = resources.join("icon.icns");
    // Store the stamp outside the `.app` bundle so writing it after `codesign`
    // never adds an unsealed file inside `Contents/`.
    let stamp_path = dev_bundle_dir.join(format!(".{name}{STAMP_SUFFIX}"));

    let plist = render_plist(name, &config.identifier, binary);
    let input_stamp = format!(
        "v1|src={}|icon={}|plist={}",
        file_fingerprint(source)?,
        file_fingerprint(icon)?,
        sha256_hex(plist.as_bytes()),
    );

    if executable.is_file() && plist_path.is_file() && icon_dest.is_file() {
        if let (Ok(saved), Ok(exe_fp)) = (
            fs::read_to_string(&stamp_path),
            file_fingerprint(&executable),
        ) {
            if saved.trim() == format!("{input_stamp}|exe={exe_fp}") {
                return Ok(executable);
            }
        }
    }

    fs::create_dir_all(&macos)?;
    fs::create_dir_all(&resources)?;
    stage_executable_atomic(source, &executable)?;

    let icon_bytes = fs::read(icon)?;
    if fs::read(&icon_dest).ok().as_deref() != Some(icon_bytes.as_slice()) {
        write_atomic(&icon_dest, &icon_bytes)?;
    }
    if fs::read(&plist_path).ok().as_deref() != Some(plist.as_bytes()) {
        write_atomic(&plist_path, plist.as_bytes())?;
    }

    let bundle = app_for_executable(&executable)
        .ok_or_else(|| io::Error::other("invalid development app layout"))?;
    sign(&bundle)?;

    // Record the stamp only after signing succeeds so interrupted/failed runs re-sign.
    let final_stamp = format!("{input_stamp}|exe={}", file_fingerprint(&executable)?);
    write_atomic(&stamp_path, final_stamp.as_bytes())?;
    Ok(executable)
}

#[cfg(test)]
fn prepare_bundle(source: &Path, config: &tauri::Config, icon: &Path) -> io::Result<PathBuf> {
    sync_bundle(source, config, icon, |_| Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_only_executables_inside_an_app_and_prevents_reexec_loops() {
        assert_eq!(
            app_for_executable(Path::new("/tmp/Vary AI.app/Contents/MacOS/varyai")),
            Some(PathBuf::from("/tmp/Vary AI.app"))
        );
        assert_eq!(
            app_for_executable(Path::new("/tmp/target/debug/varyai")),
            None
        );
        assert_eq!(
            app_for_executable(Path::new("/tmp/Vary AI.app/varyai")),
            None
        );
    }

    #[test]
    fn native_dialog_languages_follow_system_preferences_in_both_bundle_types() {
        use objc2_foundation::{NSArray, NSBundle, NSString};

        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("synthetic-varyai");
        let icon = temp.path().join("synthetic.icns");
        fs::write(&source, b"synthetic executable").unwrap();
        fs::write(&icon, b"synthetic icon").unwrap();
        let config: tauri::Config = serde_json::from_str(
            r#"{"identifier":"com.example.varyai-language-test","productName":"Synthetic Vary AI"}"#,
        )
        .unwrap();
        let executable = prepare_bundle(&source, &config, &icon).unwrap();
        let development = app_for_executable(&executable).unwrap();
        let packaged = temp.path().join("Synthetic Packaged.app");
        fs::create_dir_all(packaged.join("Contents/Resources")).unwrap();
        fs::write(
            packaged.join("Contents/Info.plist"),
            include_bytes!("../Info.plist"),
        )
        .unwrap();

        for (kind, path) in [("packaged", packaged), ("development", development)] {
            let bundle = NSBundle::bundleWithPath(&NSString::from_str(path.to_str().unwrap()))
                .expect("synthetic bundle should be readable without launching an application");
            let available = bundle.localizations();
            for (preferences, expected) in [
                (vec!["zh-CN", "en-US"], "zh-Hans"),
                (vec!["zh-Hans-CN", "en-US"], "zh-Hans"),
                (vec!["zh-TW", "en-US"], "zh-Hant"),
                (vec!["zh-HK", "en-US"], "zh-Hant"),
                (vec!["en-US", "zh-CN"], "en"),
                (vec!["ja-JP", "en-US"], "ja"),
                (vec!["fr-FR", "zh-CN", "en-US"], "zh-Hans"),
            ] {
                let preferred = NSArray::from_retained_slice(
                    &preferences
                        .iter()
                        .map(|language| NSString::from_str(language))
                        .collect::<Vec<_>>(),
                );
                let resolved = NSBundle::preferredLocalizationsFromArray_forPreferences(
                    &available,
                    Some(&preferred),
                );
                assert_eq!(
                    resolved.firstObject().map(|language| language.to_string()),
                    Some(expected.to_owned()),
                    "{kind} bundle with preferences {preferences:?}"
                );
            }
        }
    }

    #[test]
    fn builds_matching_identity_and_atomically_refreshes_binary_without_touching_source() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("varyai");
        let icon = temp.path().join("icon.icns");
        std::fs::write(&source, b"old binary").unwrap();
        std::fs::write(&icon, b"icon").unwrap();
        let config: tauri::Config = serde_json::from_str(r#"{"identifier":"com.varyai.desktop","productName":"Vary AI & Dev","version":"0.2.4"}"#).unwrap();
        let executable = prepare_bundle(&source, &config, &icon).unwrap();
        let bundle = app_for_executable(&executable).unwrap();
        let plist = bundle.join("Contents/Info.plist");
        let output = std::process::Command::new("/usr/bin/plutil")
            .args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"])
            .arg(&plist)
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap().trim(),
            config.identifier
        );
        let output = std::process::Command::new("/usr/bin/plutil")
            .args(["-extract", "CFBundleName", "raw", "-o", "-"])
            .arg(&plist)
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8(output.stdout).unwrap().trim(),
            "Vary AI & Dev"
        );
        assert_eq!(
            std::fs::read(bundle.join("Contents/Resources/icon.icns")).unwrap(),
            b"icon"
        );
        // An existing running image keeps its inode while the next build is staged.
        let mut old_image = std::fs::File::open(&executable).unwrap();
        std::fs::write(&source, b"new binary").unwrap();
        assert_eq!(prepare_bundle(&source, &config, &icon).unwrap(), executable);
        assert_eq!(std::fs::read(&executable).unwrap(), b"new binary");
        assert_eq!(std::fs::read(&source).unwrap(), b"new binary");
        let mut old_bytes = Vec::new();
        std::io::Read::read_to_end(&mut old_image, &mut old_bytes).unwrap();
        assert_eq!(old_bytes, b"old binary");
    }

    #[test]
    fn skips_copy_and_codesign_when_bundle_inputs_and_executable_are_unchanged() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("varyai");
        let icon = temp.path().join("icon.icns");
        std::fs::write(&source, b"binary-v1").unwrap();
        std::fs::write(&icon, b"icon-v1").unwrap();
        let config: tauri::Config = serde_json::from_str(
            r#"{"identifier":"com.varyai.desktop","productName":"Vary AI","version":"0.5.0"}"#,
        )
        .unwrap();

        let mut sign_calls = 0usize;
        let first = sync_bundle(&source, &config, &icon, |bundle| {
            sign_calls += 1;
            // Ensure no stamp file pollutes the `.app` bundle itself.
            assert!(!bundle.join("Contents/.varyai-dev-stamp").exists());
            Ok(())
        })
        .unwrap();
        assert_eq!(sign_calls, 1);
        let first_ino = fs::metadata(&first).unwrap().ino();

        let second = sync_bundle(&source, &config, &icon, |_| {
            sign_calls += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(second, first);
        assert_eq!(
            sign_calls, 1,
            "unchanged bundle must skip re-copy and codesign"
        );
        assert_eq!(
            fs::metadata(&second).unwrap().ino(),
            first_ino,
            "unchanged bundle must keep the same executable inode"
        );
    }

    #[test]
    fn refreshes_and_resigns_after_failed_sign_or_input_and_executable_changes() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("varyai");
        let icon = temp.path().join("icon.icns");
        std::fs::write(&source, b"binary-v1").unwrap();
        std::fs::write(&icon, b"icon-v1").unwrap();
        let mut config: tauri::Config = serde_json::from_str(
            r#"{"identifier":"com.varyai.desktop","productName":"Vary AI","version":"0.5.0"}"#,
        )
        .unwrap();

        // A failed codesign must not persist a valid stamp.
        let err = sync_bundle(&source, &config, &icon, |_| {
            Err(io::Error::other("synthetic sign failure"))
        });
        assert!(err.is_err());

        let mut sign_calls = 0usize;
        let exe = sync_bundle(&source, &config, &icon, |_| {
            sign_calls += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(sign_calls, 1);

        // Changing source binary refreshes and re-signs.
        std::fs::write(&source, b"binary-v2-longer").unwrap();
        sync_bundle(&source, &config, &icon, |_| {
            sign_calls += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(sign_calls, 2);
        assert_eq!(fs::read(&exe).unwrap(), b"binary-v2-longer");

        // Changing icon refreshes and re-signs.
        std::fs::write(&icon, b"icon-v2-updated").unwrap();
        sync_bundle(&source, &config, &icon, |_| {
            sign_calls += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(sign_calls, 3);

        // Changing bundle metadata (identifier) refreshes and re-signs.
        config.identifier = "com.varyai.desktop.dev".to_string();
        sync_bundle(&source, &config, &icon, |_| {
            sign_calls += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(sign_calls, 4);

        // Modifying the bundled executable directly invalidates the stamp.
        std::fs::write(&exe, b"tampered").unwrap();
        sync_bundle(&source, &config, &icon, |_| {
            sign_calls += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(sign_calls, 5);
        assert_eq!(fs::read(&exe).unwrap(), b"binary-v2-longer");
    }
}
