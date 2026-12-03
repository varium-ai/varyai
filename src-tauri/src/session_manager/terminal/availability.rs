#[cfg(target_os = "macos")]
pub(crate) fn installed(id: &str) -> bool {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSBundle, NSString};

    let name = match id {
        "terminal" => "Terminal",
        "iterm2" => "iTerm",
        "ghostty" => "Ghostty",
        "kitty" => "kitty",
        "warp" => "Warp",
        "wezterm" => "WezTerm",
        "kaku" => "Kaku",
        "alacritty" => "Alacritty",
        "otty" => return super::find_otty_cli().is_some(),
        _ => return false,
    };
    // Match the application name used by open -a or AppleScript, including user installations.
    #[allow(deprecated)]
    let app = NSWorkspace::sharedWorkspace().fullPathForApplication(&NSString::from_str(name));
    app.and_then(|path| NSBundle::bundleWithPath(&path))
        .and_then(|bundle| bundle.executablePath())
        .is_some_and(|exe| super::is_executable_file(std::path::Path::new(&exe.to_string())))
}

#[cfg(any(windows, target_os = "linux"))]
fn on_path(executable: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| on_search_path(executable, &paths))
}

#[cfg(any(windows, target_os = "linux"))]
fn on_search_path(executable: &str, paths: &std::ffi::OsStr) -> bool {
    std::env::split_paths(paths)
        .filter(|dir| dir.is_absolute())
        .any(|dir| {
            dir.join(executable).metadata().is_ok_and(|meta| {
                #[cfg(target_os = "linux")]
                {
                    use std::os::unix::fs::PermissionsExt;
                    meta.is_file() && meta.permissions().mode() & 0o111 != 0
                }
                #[cfg(windows)]
                {
                    meta.is_file()
                }
            })
        })
}

#[cfg(windows)]
pub(crate) fn installed(id: &str) -> bool {
    match id {
        "powershell" => on_path("powershell.exe"),
        "warp" => {
            use winreg::{enums::HKEY_CURRENT_USER, RegKey};
            RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey(r"Software\Warp.dev\Warp")
                .and_then(|key| key.get_value::<String, _>("InstallationPath"))
                .is_ok_and(|exe| std::path::Path::new(&exe).is_file())
                && on_path("powershell.exe")
        }
        "wt" => on_path("wt.exe") && on_path("powershell.exe"),
        _ => false,
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn installed(id: &str) -> bool {
    match id {
        "system" => ["x-terminal-emulator", "gnome-terminal", "konsole"]
            .into_iter()
            .any(on_path),
        "warp" => on_path("warp-terminal") && on_path("xdg-open"),
        "gnome-terminal" | "konsole" => on_path(id),
        _ => false,
    }
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::on_search_path;

    #[test]
    fn launcher_requires_an_executable_file_in_the_search_path() {
        let dir = tempfile::tempdir().unwrap();
        let paths = dir.path().as_os_str();
        let name = "fixture-terminal.exe";
        let candidate = dir.path().join(name);
        assert!(!on_search_path(name, paths));
        std::fs::create_dir(&candidate).unwrap();
        assert!(!on_search_path(name, paths));
        std::fs::remove_dir(&candidate).unwrap();
        std::fs::write(&candidate, "fixture").unwrap();
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::PermissionsExt;
            assert!(!on_search_path(name, paths));
            std::fs::set_permissions(&candidate, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        assert!(on_search_path(name, paths));
    }
}
