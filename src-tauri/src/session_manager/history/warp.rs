use base64::{engine::general_purpose::STANDARD, Engine};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn config_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let dir = dirs::home_dir()?.join(".warp");
    #[cfg(windows)]
    let dir = dirs::data_dir()?.join("warp/Warp/data");
    #[cfg(target_os = "linux")]
    let dir = dirs::data_dir()?.join("warp-terminal");
    Some(dir.join("tab_configs"))
}

#[cfg(windows)]
pub(super) fn powershell_encoded(command: &str) -> String {
    STANDARD.encode(
        command
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    )
}

// Only the encoded argument enters Warp's TOML and template parser. Project
// paths can contain quotes, shell metacharacters and literal template braces.
fn tab_config(path: &Path, command: &str) -> io::Result<String> {
    let path = path.to_str().ok_or(io::ErrorKind::InvalidData)?;
    #[cfg(unix)]
    let (shell, startup) = {
        let path = crate::session_manager::terminal::shell_escape(path);
        let script = format!("/bin/rm {path} && {command}");
        let data = STANDARD.encode(script);
        (
            "bash",
            format!("/bin/sh -c \"$(printf %s {data} | base64 -d)\""),
        )
    };
    #[cfg(windows)]
    let (shell, startup) = {
        // Use .NET paths rather than interpolating the filename in a quoted
        // PowerShell literal (PowerShell also treats curly quotes as delimiters).
        let path_data = STANDARD.encode(path);
        let script = format!("$p=[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{path_data}')); Remove-Item -LiteralPath $p -ErrorAction Stop; {command}");
        (
            "powershell",
            format!(
                "powershell.exe -NoProfile -EncodedCommand {}",
                powershell_encoded(&script)
            ),
        )
    };
    // The generated startup line has no TOML single quotes on either platform.
    Ok(format!("name = 'Vary AI'\n[[panes]]\nid = 'resume'\ntype = 'terminal'\nshell = '{shell}'\ncommands = ['{startup}']\n"))
}

fn open_tab(
    dir: &Path,
    command: &str,
    dispatch: impl FnOnce(&str) -> bool,
    timeout: Duration,
) -> io::Result<bool> {
    fs::create_dir_all(dir)?;
    let mut config = tempfile::Builder::new()
        .prefix("vary_resume_")
        .suffix(".toml")
        .tempfile_in(dir)?;
    let content = tab_config(config.path(), command)?;
    config.write_all(content.as_bytes())?;
    let path = config.into_temp_path();
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or(io::ErrorKind::InvalidData)?;
    if !dispatch(&format!("warp://tab_config/{name}")) {
        return Ok(false);
    }
    // Warp loads the file asynchronously. Its startup command claims the
    // one-shot file before running the CLI. Dropping it on timeout cancels a late launch.
    let deadline = Instant::now() + timeout;
    while path.try_exists()? {
        if Instant::now() >= deadline {
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(true)
}

pub(super) fn launch(command: &str) -> bool {
    let Some(dir) = config_dir() else {
        return false;
    };
    open_tab(
        &dir,
        command,
        |url| {
            #[cfg(target_os = "macos")]
            return crate::session_manager::terminal::dispatch::status(
                std::process::Command::new("/usr/bin/open").args([
                    "-b",
                    "dev.warp.Warp-Stable",
                    url,
                ]),
            )
            .is_ok_and(|s| s.success());
            #[cfg(not(target_os = "macos"))]
            tauri_plugin_opener::open_url(url, None::<&str>).is_ok()
        },
        Duration::from_secs(30),
    )
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canceled_or_unhandled_warp_tab_leaves_no_launch_config() {
        let dir = tempfile::tempdir().unwrap();
        let unrelated = dir.path().join("personal.toml");
        fs::write(&unrelated, "personal").unwrap();
        for accepted in [false, true] {
            assert!(!open_tab(
                dir.path(),
                "unused",
                |url| {
                    let name = url.strip_prefix("warp://tab_config/").unwrap();
                    let text = fs::read_to_string(dir.path().join(format!("{name}.toml"))).unwrap();
                    let config: toml::Table = toml::from_str(&text).unwrap();
                    assert_eq!(config["panes"][0]["type"].as_str(), Some("terminal"));
                    accepted
                },
                Duration::ZERO
            )
            .unwrap());
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
            assert_eq!(fs::read_to_string(&unrelated).unwrap(), "personal");
        }
    }

    #[test]
    #[ignore = "opens a new tab in an installed Warp desktop app"]
    fn installed_warp_runs_checked_session_command() {
        use crate::session_manager::access::Agent;
        assert!(crate::session_manager::terminal::installed("warp"));
        let fixture = tempfile::tempdir().unwrap();
        let id = "018f52a3-375b-708a-981c-e001665d1234";
        let project = fixture.path().join("project's {{literal}}");
        fs::create_dir(&project).unwrap();
        for agent in [Agent::Claude, Agent::Codex] {
            let (env, arg) = match agent {
                Agent::Codex => ("CODEX_HOME", "resume"),
                Agent::Claude => ("CLAUDE_CONFIG_DIR", "--resume"),
                _ => panic!("unexpected Warp fixture"),
            };
            #[cfg(unix)]
            let exe = {
                use std::os::unix::fs::PermissionsExt;
                let exe = fixture.path().join("stub");
                fs::write(
                    &exe,
                    format!("#!/bin/sh\nprintf '%s\\n' \"$PWD\" \"${env}\" \"$@\" > receipt\n"),
                )
                .unwrap();
                fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
                exe
            };
            #[cfg(windows)]
            let exe = {
                let exe = fixture.path().join("stub.cmd");
                fs::write(
                    &exe,
                    format!("@echo off\r\n(cd & echo %{env}%& echo %1& echo %2)> receipt\r\n"),
                )
                .unwrap();
                exe
            };
            let cmd = super::super::publish::command(
                agent,
                fixture.path(),
                project.to_str().unwrap(),
                &exe,
                id,
            )
            .unwrap();
            assert!(launch(&cmd), "Warp did not start the checked command");
            let receipt = project.join("receipt");
            let expected = [
                project.to_str().unwrap(),
                fixture.path().to_str().unwrap(),
                arg,
                id,
            ];
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                if fs::read_to_string(&receipt).is_ok_and(|s| s.lines().eq(expected)) {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "Warp CLI fixture did not receive its project, home, resume argument and ID"
                );
                std::thread::sleep(Duration::from_millis(100));
            }
            fs::remove_file(receipt).unwrap();
        }
    }
}
