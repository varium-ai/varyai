//! Update explicitly rooted standalone OpenClaw launchers in their own npm prefix.
use super::*;

#[derive(Clone, Copy)]
#[cfg_attr(not(test), allow(dead_code))]
enum Shell {
    Posix,
    Windows,
}

fn launcher_runtime(text: &str, shell: Shell) -> Option<String> {
    let lines = text.lines().collect::<Vec<_>>();
    let runtime = match shell {
        Shell::Posix => {
            let ["#!/bin/sh", assignment, export, exec] = lines.as_slice() else {
                return None;
            };
            if *export != "export PATH=\"$OPENCLAW_LOCAL_RUNTIME:$PATH\""
                || !exec.starts_with("exec \"$OPENCLAW_LOCAL_RUNTIME/node\" \"")
                || !exec.ends_with("\" \"$@\"")
            {
                return None;
            }
            assignment
                .strip_prefix("OPENCLAW_LOCAL_RUNTIME=\"")?
                .strip_suffix('"')?
        }
        Shell::Windows => {
            let [echo, assignment, export, exec] = lines.as_slice() else {
                return None;
            };
            if !echo.eq_ignore_ascii_case("@echo off")
                || !export.eq_ignore_ascii_case("set \"PATH=%OPENCLAW_LOCAL_RUNTIME%;%PATH%\"")
                || !exec.starts_with("\"%OPENCLAW_LOCAL_RUNTIME%\\node.exe\" \"")
                || !exec.ends_with("\" %*")
            {
                return None;
            }
            assignment
                .strip_prefix("set \"OPENCLAW_LOCAL_RUNTIME=")?
                .strip_suffix('"')?
        }
    };
    // Only literal paths are accepted; never evaluate shell substitutions.
    if runtime.is_empty()
        || runtime.chars().any(|c| {
            matches!(
                c,
                '"' | '\'' | '$' | '%' | '\n' | '\r' | '\0' | '&' | '|' | '<' | '>'
            ) || matches!(c as u32, 33 | 94 | 96)
        })
    {
        return None;
    }
    let separator = match shell {
        Shell::Posix => "/",
        Shell::Windows => "\\",
    };
    let prefix = runtime.strip_suffix(&format!(
        "{separator}node_modules{separator}node{separator}bin"
    ))?;
    let entry =
        format!("{prefix}{separator}node_modules{separator}openclaw{separator}openclaw.mjs");
    let expected = match shell {
        Shell::Posix => format!("exec \"$OPENCLAW_LOCAL_RUNTIME/node\" \"{entry}\" \"$@\""),
        Shell::Windows => format!("\"%OPENCLAW_LOCAL_RUNTIME%\\node.exe\" \"{entry}\" %*"),
    };
    (lines.last().copied() == Some(expected.as_str())).then(|| prefix.to_owned())
}

fn read_small(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > 512 * 1024 {
        return None;
    }
    let mut bytes = Vec::new();
    file.by_ref()
        .take(512 * 1024 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > 512 * 1024 {
        return None;
    }
    String::from_utf8(bytes).ok()
}

pub(super) fn command(launcher: &Path) -> Option<String> {
    #[cfg(windows)]
    let shell = Shell::Windows;
    #[cfg(not(windows))]
    let shell = Shell::Posix;
    let prefix = PathBuf::from(launcher_runtime(&read_small(launcher)?, shell)?);
    if !prefix.is_absolute() {
        return None;
    }
    let manifest: serde_json::Value =
        serde_json::from_str(&read_small(&prefix.join("package.json"))?).ok()?;
    manifest.get("dependencies")?.get("openclaw")?.as_str()?;
    for package in ["openclaw", "node", "npm"] {
        let installed: serde_json::Value = serde_json::from_str(&read_small(
            &prefix
                .join("node_modules")
                .join(package)
                .join("package.json"),
        )?)
        .ok()?;
        if installed["name"] != package {
            return None;
        }
    }
    let node =
        prefix
            .join("node_modules/node/bin")
            .join(if cfg!(windows) { "node.exe" } else { "node" });
    let npm = prefix.join("node_modules/npm/bin/npm-cli.js");
    let entry = prefix.join("node_modules/openclaw/openclaw.mjs");
    if !node.is_file() || !npm.is_file() || !entry.is_file() {
        return None;
    }
    #[cfg(not(windows))]
    {
        Some(format!("PATH={}:\"$PATH\" {} {} install --prefix {} --save-exact --no-audit --no-fund openclaw@latest",
            shell_single_quote(node.parent()?.to_str()?), shell_single_quote(node.to_str()?), shell_single_quote(npm.to_str()?), shell_single_quote(prefix.to_str()?)))
    }
    #[cfg(windows)]
    {
        Some(format!("set \"PATH={};%PATH%\" && {} {} install --prefix {} --save-exact --no-audit --no-fund openclaw@latest",
            node.parent()?.to_str()?, win_quote_path_for_batch(node.to_str()?), win_quote_path_for_batch(npm.to_str()?), win_quote_path_for_batch(prefix.to_str()?)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_command_targets_the_validated_local_prefix_and_runtime() {
        let temp = tempfile::tempdir().unwrap();
        let prefix = temp.path().join("standalone runtime");
        for package in ["openclaw", "node", "npm"] {
            let directory = prefix.join("node_modules").join(package);
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(
                directory.join("package.json"),
                serde_json::json!({"name":package}).to_string(),
            )
            .unwrap();
        }
        std::fs::write(
            prefix.join("package.json"),
            r#"{"dependencies":{"openclaw":"file:fixture.tgz","node":"24.22.1"}}"#,
        )
        .unwrap();
        let bin = prefix.join("node_modules").join("node").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let npm_bin = prefix.join("node_modules/npm/bin");
        std::fs::create_dir_all(&npm_bin).unwrap();
        std::fs::write(npm_bin.join("npm-cli.js"), "synthetic").unwrap();
        std::fs::write(
            prefix.join("node_modules/openclaw/openclaw.mjs"),
            "synthetic",
        )
        .unwrap();
        let launcher = temp.path().join(if cfg!(windows) {
            "openclaw.cmd"
        } else {
            "openclaw"
        });
        #[cfg(not(windows))]
        let body = {
            std::fs::write(bin.join("node"), "synthetic").unwrap();
            format!("#!/bin/sh\nOPENCLAW_LOCAL_RUNTIME=\"{}\"\nexport PATH=\"$OPENCLAW_LOCAL_RUNTIME:$PATH\"\nexec \"$OPENCLAW_LOCAL_RUNTIME/node\" \"{}\" \"$@\"\n", bin.display(), prefix.join("node_modules").join("openclaw").join("openclaw.mjs").display())
        };
        #[cfg(windows)]
        let body = {
            std::fs::write(bin.join("node.exe"), "synthetic").unwrap();
            format!("@echo off\nset \"OPENCLAW_LOCAL_RUNTIME={}\"\nset \"PATH=%OPENCLAW_LOCAL_RUNTIME%;%PATH%\"\n\"%OPENCLAW_LOCAL_RUNTIME%\\node.exe\" \"{}\" %*\n", bin.display(), prefix.join("node_modules").join("openclaw").join("openclaw.mjs").display())
        };
        std::fs::write(&launcher, &body).unwrap();
        let planned = command(&launcher).unwrap();
        assert!(planned.contains("install --prefix"));
        assert!(planned.contains("openclaw@latest"));
        assert!(!planned.contains(" -g "));
        assert!(!planned.contains("update --yes"));
        assert_eq!(std::fs::read_to_string(&launcher).unwrap(), body);
        std::fs::remove_file(npm_bin.join("npm-cli.js")).unwrap();
        assert!(command(&launcher).is_none());
    }
    #[test]
    fn accepts_only_complete_literal_launchers_on_each_platform() {
        let posix = "#!/bin/sh\nOPENCLAW_LOCAL_RUNTIME=\"/fixture/runtime/node_modules/node/bin\"\nexport PATH=\"$OPENCLAW_LOCAL_RUNTIME:$PATH\"\nexec \"$OPENCLAW_LOCAL_RUNTIME/node\" \"/fixture/runtime/node_modules/openclaw/openclaw.mjs\" \"$@\"\n";
        assert_eq!(
            launcher_runtime(posix, Shell::Posix).as_deref(),
            Some("/fixture/runtime")
        );
        assert!(launcher_runtime(
            &posix.replace(
                "/fixture/runtime/node_modules/openclaw",
                "/other/node_modules/openclaw"
            ),
            Shell::Posix
        )
        .is_none());
        assert!(launcher_runtime(&format!("{posix}touch /fixture\n"), Shell::Posix).is_none());
        assert!(launcher_runtime(
            &posix.replace("/fixture/runtime", "$(synthetic)"),
            Shell::Posix
        )
        .is_none());
        let windows = "@echo off\nset \"OPENCLAW_LOCAL_RUNTIME=C:\\fixture\\runtime\\node_modules\\node\\bin\"\nset \"PATH=%OPENCLAW_LOCAL_RUNTIME%;%PATH%\"\n\"%OPENCLAW_LOCAL_RUNTIME%\\node.exe\" \"C:\\fixture\\runtime\\node_modules\\openclaw\\openclaw.mjs\" %*\n";
        assert_eq!(
            launcher_runtime(windows, Shell::Windows).as_deref(),
            Some("C:\\fixture\\runtime")
        );
        assert!(launcher_runtime(
            &windows.replace("C:\\fixture", "%UNTRUSTED%"),
            Shell::Windows
        )
        .is_none());
    }
}
