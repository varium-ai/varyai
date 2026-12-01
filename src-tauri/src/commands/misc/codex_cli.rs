//! The Codex CLI lifecycle is separate from the desktop application and its bundled CLI.

use super::*;
use std::process::{Command, Output, Stdio};

const PACKAGE: &str = "@openai/codex";
const FAILED: &str = "codex_cli_operation_failed";
const UNVERIFIED: &str = "codex_cli_unverified";
const UNSUPPORTED: &str = "codex_cli_unsupported_installation";
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(600);

pub(super) fn missing_platform_package(output: &str) -> bool {
    output.lines().any(|line| {
        line.trim_start()
            .starts_with("Error: Missing optional dependency @openai/codex-")
    })
}

pub(super) fn standalone(path: &str) -> bool {
    path.replace('\\', "/")
        .to_ascii_lowercase()
        .contains("/packages/standalone/releases/")
}

fn cli_version(output: &Output) -> Option<String> {
    if !output.status.success() {
        return None;
    }
    decode_command_output(&output.stdout)
        .lines()
        .find_map(|line| line.trim().strip_prefix("codex-cli "))
        .filter(|version| valid_version(version))
        .map(str::to_owned)
}

fn valid_version(version: &str) -> bool {
    VERSION_RE
        .find(version)
        .is_some_and(|m| m.as_str() == version)
        && version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
}

fn run(mut command: Command) -> Result<Output, String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(not(target_os = "windows"))]
    isolate_child_process_group(&mut command);
    #[cfg(target_os = "windows")]
    command.creation_flags(CREATE_NO_WINDOW);
    wait_child_output(
        command.spawn().map_err(|_| FAILED.to_string())?,
        CommandDeadline::from_timeout(Some(TIMEOUT)),
    )
    .map_err(|_| FAILED.to_string())
}

#[derive(Debug, PartialEq, Eq)]
struct NpmTarget {
    prefix: PathBuf,
    version: String,
}

fn read_target(prefix: &Path, package_dir: &Path) -> Option<NpmTarget> {
    let manifest = std::fs::read(package_dir.join("package.json")).ok()?;
    let manifest: serde_json::Value = serde_json::from_slice(&manifest).ok()?;
    let version = manifest.get("version")?.as_str()?;
    (manifest.get("name")?.as_str()? == PACKAGE && valid_version(version)).then(|| NpmTarget {
        prefix: prefix.to_path_buf(),
        version: version.to_owned(),
    })
}

#[cfg(not(target_os = "windows"))]
fn posix_target(entry: &Path) -> Option<NpmTarget> {
    if entry.file_name()? != "codex" || entry.parent()?.file_name()? != "bin" {
        return None;
    }
    let prefix = entry.parent()?.parent()?;
    let package_dir = prefix.join("lib/node_modules/@openai/codex");
    let real = std::fs::canonicalize(entry).ok()?;
    if is_brew_managed_path(&real.to_string_lossy())
        || real != std::fs::canonicalize(package_dir.join("bin/codex.js")).ok()?
    {
        return None;
    }
    read_target(prefix, &package_dir)
}

#[cfg(any(target_os = "windows", test))]
fn windows_target(entry: &Path) -> Option<NpmTarget> {
    if !entry
        .file_name()?
        .to_str()?
        .eq_ignore_ascii_case("codex.cmd")
    {
        return None;
    }
    let prefix = entry.parent()?;
    let shim = std::fs::read_to_string(entry).ok()?.replace('\\', "/");
    // Do not treat arbitrary .cmd files, standalone executables or package-manager shims as npm.
    if !shim.lines().any(|line| {
        let line = line.to_ascii_lowercase();
        line.contains("%dp0%/node_modules/@openai/codex/bin/codex.js\"")
            || line.contains("%~dp0node_modules/@openai/codex/bin/codex.js\"")
    }) {
        return None;
    }
    let package_dir = prefix.join("node_modules/@openai/codex");
    if !package_dir.join("bin/codex.js").is_file() {
        return None;
    }
    #[cfg(target_os = "windows")]
    let shell_prefix = windows_shell_compatible_path(prefix);
    #[cfg(target_os = "windows")]
    let prefix = shell_prefix.as_path();
    read_target(prefix, &package_dir)
}

fn probe_entry(entry: &Path) -> Result<Output, String> {
    let dir = entry.parent().ok_or_else(|| UNSUPPORTED.to_string())?;
    #[cfg(target_os = "windows")]
    let dir = windows_shell_compatible_path(dir);
    #[cfg(not(target_os = "windows"))]
    let path = prepend_search_dir_to_path(dir, &effective_path_os().unwrap_or_default());
    #[cfg(target_os = "windows")]
    let path = format!("{};{}", dir.display(), effective_path_string());
    run_probe_version_command(entry, &path).map_err(|_| UNVERIFIED.to_string())
}

fn selected_entry() -> Result<PathBuf, String> {
    locate_default_tool(
        "codex",
        CommandDeadline::from_timeout(Some(INSTALL_PROBE_TIMEOUT)),
    )
    .map_err(|_| UNSUPPORTED.to_string())
}

fn repair_native() -> Result<(), String> {
    let entry = selected_entry()?;
    let before = probe_entry(&entry)?;
    if before.status.success()
        || !(missing_platform_package(&decode_command_output(&before.stderr))
            || missing_platform_package(&decode_command_output(&before.stdout)))
    {
        return Err(UNSUPPORTED.into());
    }
    #[cfg(not(target_os = "windows"))]
    let target = posix_target(&entry);
    #[cfg(target_os = "windows")]
    let target = windows_target(&entry);
    let target = target.ok_or_else(|| UNSUPPORTED.to_string())?;
    if !run(npm_repair_command(&entry, &target)?)?.status.success() {
        return Err(FAILED.into());
    }
    verify_repaired(&target, &probe_entry(&entry)?)
}

fn verify_repaired(target: &NpmTarget, output: &Output) -> Result<(), String> {
    if cli_version(output).as_deref() != Some(target.version.as_str()) {
        return Err(UNVERIFIED.into());
    }
    Ok(())
}

fn npm_repair_command(entry: &Path, target: &NpmTarget) -> Result<Command, String> {
    let dir = entry.parent().ok_or_else(|| UNSUPPORTED.to_string())?;
    let candidates = std::iter::once(dir.to_path_buf()).chain(build_tool_search_paths("node"));
    #[cfg(not(target_os = "windows"))]
    let mut command = {
        let npm = candidates
            .map(|p| p.join("npm"))
            .find(|p| is_executable_file(p))
            .ok_or_else(|| "missing_node_npm".to_string())?;
        let mut command = Command::new(&npm);
        command.env(
            "PATH",
            prepend_search_dir_to_path(
                npm.parent().unwrap_or(dir),
                &effective_path_os().unwrap_or_default(),
            ),
        );
        command
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        // Call Node directly; no cmd quoting or interpolation of the user's global prefix.
        let (node, npm) = candidates
            .map(|p| {
                (
                    p.join("node.exe"),
                    p.join("node_modules/npm/bin/npm-cli.js"),
                )
            })
            .find(|(node, npm)| node.is_file() && npm.is_file())
            .ok_or_else(|| "missing_node_npm".to_string())?;
        let mut command = Command::new(&node);
        command.arg(npm).env(
            "PATH",
            format!(
                "{};{}",
                node.parent().unwrap_or(dir).display(),
                effective_path_string()
            ),
        );
        command
    };
    command
        .args(["install", "-g", "--include=optional", "--prefix"])
        .arg(&target.prefix)
        .arg(format!("{PACKAGE}@{}", target.version));
    Ok(command)
}

const INSTALL_POSIX: &str = r#"
set -eu
scratch=$(mktemp -d)
trap 'rm -f -- "$scratch/install.sh"; rmdir -- "$scratch"' EXIT
curl -fsSL https://chatgpt.com/codex/install.sh -o "$scratch/install.sh"
CODEX_NON_INTERACTIVE=1 sh "$scratch/install.sh"
"#;

#[cfg(target_os = "windows")]
const INSTALL_WINDOWS: &str = r#"
$ErrorActionPreference = 'Stop'
$env:CODEX_NON_INTERACTIVE = '1'
$file = Join-Path ([IO.Path]::GetTempPath()) ('varyai-codex-' + [guid]::NewGuid() + '.ps1')
try {
    Invoke-WebRequest -UseBasicParsing -Uri 'https://chatgpt.com/codex/install.ps1' -OutFile $file
    $global:LASTEXITCODE = 0
    & $file
    if (-not $? -or $LASTEXITCODE -ne 0) { exit 1 }
} finally {
    Remove-Item -LiteralPath $file -Force -ErrorAction SilentlyContinue
}
"#;

fn install_native() -> Result<(), String> {
    // Re-check on the backend: the renderer's presence snapshot may be stale or
    // refer to the desktop app. A broken CLI is not a fresh installation.
    let deadline = CommandDeadline::from_timeout(Some(INSTALL_PROBE_TIMEOUT));
    if resolve_path_default("codex", deadline)
        .map_err(|_| UNSUPPORTED.to_string())?
        .is_some()
        || build_tool_search_paths("codex").iter().any(|dir| {
            tool_executable_candidates("codex", dir)
                .iter()
                .any(|path| path.is_file())
        })
    {
        return Err(UNSUPPORTED.into());
    }
    #[cfg(not(target_os = "windows"))]
    let mut command = {
        let mut command = Command::new("bash");
        command.args(["-c", INSTALL_POSIX]);
        command
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("powershell.exe");
        command.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
            &powershell_encoded_command(INSTALL_WINDOWS),
        ]);
        command
    };
    if let Some(path) = effective_path_os() {
        command.env("PATH", path);
    }
    if !run(command)?.status.success() {
        return Err(FAILED.into());
    }
    let entry = selected_entry().map_err(|_| UNVERIFIED.to_string())?;
    let real = std::fs::canonicalize(&entry).map_err(|_| UNVERIFIED.to_string())?;
    if !standalone(&real.to_string_lossy()) || cli_version(&probe_entry(&entry)?).is_none() {
        return Err(UNVERIFIED.into());
    }
    Ok(())
}

pub(super) fn run_action(
    action: ToolLifecycleAction,
    pref: Option<&WslShellPreferenceInput>,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    if let Some(distro) = wsl_distro_for_tool("codex") {
        return run_wsl(&distro, action, pref);
    }
    let _ = pref;
    match action {
        ToolLifecycleAction::Install => install_native(),
        ToolLifecycleAction::Repair => repair_native(),
        ToolLifecycleAction::Update => Err(UNSUPPORTED.into()),
    }
}

#[cfg(any(target_os = "windows", all(test, unix)))]
const WSL_NPM_TARGET: &str = r#"
set -eu
entry=$(type -P codex) || exit 2
[[ $entry = /*/bin/codex ]] || exit 2
prefix=${entry%/bin/codex}
case $prefix in ''|*/Cellar/*|*/Caskroom/*) exit 2;; esac
pkg=$prefix/lib/node_modules/@openai/codex
[[ -f $pkg/bin/codex.js && $(readlink -f -- "$entry") = $(readlink -f -- "$pkg/bin/codex.js") ]] || exit 2
export PATH="${entry%/*}:$PATH"
npm_bin=$(type -P npm) || exit 3
[[ $(node -p process.platform) = linux ]] || exit 3
case $(readlink -f -- "$npm_bin") in /mnt/[a-z]/*) exit 3;; esac
"#;

#[cfg(any(target_os = "windows", all(test, unix)))]
const WSL_REPAIR: &str = r#"
if result=$("$entry" --version 2>&1); then exit 2; fi
printf '%s\n' "$result" | grep -qE '^ *Error: Missing optional dependency @openai/codex-' || exit 2
version=$(node -e 'const p = require(process.argv[1]); if (p.name !== "@openai/codex" || !/^\d+\.\d+\.\d+(-[A-Za-z0-9.-]+)?$/.test(p.version)) process.exit(1); console.log(p.version)' "$pkg/package.json") || exit 2
"$npm_bin" install -g --include=optional --prefix "$prefix" "@openai/codex@$version" || exit 1
[[ $("$entry" --version) = "codex-cli $version" ]] || exit 4
"#;

#[cfg(target_os = "windows")]
fn run_wsl(
    distro: &str,
    action: ToolLifecycleAction,
    pref: Option<&WslShellPreferenceInput>,
) -> Result<(), String> {
    if !is_valid_wsl_distro_name(distro) {
        return Err(UNSUPPORTED.into());
    }
    let script = match action {
        ToolLifecycleAction::Install => format!(
            r#"
entry=${{CODEX_INSTALL_DIR:-$HOME/.local/bin}}/codex
if type -P codex >/dev/null || [ -e "$entry" ] || [ -L "$entry" ]; then exit 2; fi
{INSTALL_POSIX}
result=$("$entry" --version) || exit 4
printf '%s\n' "$result" | grep -qE '^codex-cli [0-9]+\.[0-9]+\.[0-9]+(-[A-Za-z0-9.-]+)?$' || exit 4
"#
        ),
        ToolLifecycleAction::Repair => format!("{WSL_NPM_TARGET}\n{WSL_REPAIR}"),
        ToolLifecycleAction::Update => format!(
            r#"
set -eu
entry=$(type -P codex) || entry=${{CODEX_INSTALL_DIR:-$HOME/.local/bin}}/codex
real=$(readlink -f -- "$entry") || exit 2
case $real in
    */packages/standalone/releases/*) "$entry" update || exit 1 ;;
    *)
{WSL_NPM_TARGET}
    "$npm_bin" install -g --include=optional --prefix "$prefix" @openai/codex@latest || exit 1 ;;
esac
result=$("$entry" --version) || exit 4
printf '%s\n' "$result" | grep -qE '^codex-cli [0-9]+\.[0-9]+\.[0-9]+(-[A-Za-z0-9.-]+)?$' || exit 4
"#
        ),
    };
    let shell = pref.and_then(|p| p.wsl_shell.as_deref());
    let flag = pref.and_then(|p| p.wsl_shell_flag.as_deref());
    if flag.is_some_and(|flag| !is_valid_shell_flag(flag)) {
        return Err(UNSUPPORTED.into());
    }
    let launch = format!(
        "timeout --kill-after=2s 590s bash -c {}",
        shell_single_quote(&script)
    );
    let mut command = Command::new("wsl.exe");
    command.args(["-d", distro, "--"]);
    if let Some(shell) = shell {
        if !is_valid_shell(shell) {
            return Err(UNSUPPORTED.into());
        }
        let shell = shell.rsplit('/').next().unwrap_or(shell);
        command.args([
            shell,
            flag.unwrap_or_else(|| default_flag_for_shell(shell)),
            &launch,
        ]);
    } else {
        // Match the version probe's choice of the distro's configured shell.
        command.args([
            "sh",
            "-c",
            &format!(
                "shell=${{SHELL:-sh}}; flag={} ; case ${{shell##*/}} in fish|sh|dash) [ -n \"$flag\" ] || flag=-lc;; *) [ -n \"$flag\" ] || flag=-lic;; esac; exec \"$shell\" \"$flag\" {}",
                shell_single_quote(flag.unwrap_or("")),
                shell_single_quote(&launch)
            ),
        ]);
    }
    match run(command)?.status.code() {
        Some(0) => Ok(()),
        Some(2) => Err(UNSUPPORTED.into()),
        Some(3) => Err("missing_node_npm".into()),
        Some(4) => Err(UNVERIFIED.into()),
        _ => Err(FAILED.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(path: &Path, version: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(path.join("bin"))?;
        std::fs::write(path.join("bin/codex.js"), "synthetic launcher")?;
        std::fs::write(
            path.join("package.json"),
            serde_json::json!({"name": PACKAGE, "version": version}).to_string(),
        )
    }

    #[test]
    fn identifies_missing_platform_package_before_stack_truncation() {
        let output = format!(
            "Error: Missing optional dependency @openai/codex-win32-x64.\n{}",
            "    at synthetic frame\n".repeat(10)
        );
        assert!(missing_platform_package(&output));
        assert!(!missing_platform_package(&last_lines(&output, 4)));
        assert!(!missing_platform_package(
            "Error: Missing optional dependency something-else"
        ));
        assert!(standalone(
            r"C:\fixture\.codex\packages\standalone\releases\0.172.0\bin\codex.exe"
        ));
        assert!(!standalone("/tmp/bin/codex"));
    }

    #[test]
    fn windows_npm_global_prefix_requires_matching_shim_and_manifest() -> std::io::Result<()> {
        let home = tempfile::tempdir()?;
        let prefix = home.path().join("synthetic user/npm");
        let pkg = prefix.join("node_modules/@openai/codex");
        package(&pkg, "0.172.0")?;
        let entry = prefix.join("codex.cmd");
        std::fs::write(
            &entry,
            r#"endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & "%_prog%" "%dp0%\node_modules\@openai\codex\bin\codex.js" %*"#,
        )?;
        assert_eq!(
            windows_target(&entry),
            Some(NpmTarget {
                prefix: prefix.clone(),
                version: "0.172.0".into()
            })
        );
        package(&pkg, "0.172.0; invalid")?;
        assert_eq!(windows_target(&entry), None);
        package(&pkg, "0.172.0")?;
        std::fs::write(&entry, "@echo unrelated launcher")?;
        assert_eq!(windows_target(&entry), None);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn posix_repairs_only_the_npm_target_and_checks_the_pinned_version() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let prefix = tmp.path().join("synthetic npm prefix");
        let pkg = prefix.join("lib/node_modules/@openai/codex");
        package(&pkg, "0.172.0")?;
        std::fs::create_dir_all(prefix.join("bin"))?;
        let entry = prefix.join("bin/codex");
        std::os::unix::fs::symlink(pkg.join("bin/codex.js"), &entry)?;
        let target = posix_target(&entry).unwrap();
        assert_eq!(target.prefix, prefix);
        for (reply, accepted) in [
            ("echo 'codex-cli 0.172.0'", true),
            ("echo 'codex-cli 0.172.1'", false),
            ("echo 'codex-cli 0.172.0'; exit 1", false),
            ("echo 'Node.js v26.13.1'", false),
        ] {
            let output = Command::new("sh").args(["-c", reply]).output()?;
            assert_eq!(verify_repaired(&target, &output).is_ok(), accepted);
        }
        std::fs::remove_file(&entry)?;
        std::fs::write(&entry, "unrelated executable")?;
        assert_eq!(posix_target(&entry), None);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn wsl_repair_script_pins_prefix_and_rechecks_same_entry() -> std::io::Result<()> {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let tmp = tempfile::tempdir()?;
        let prefix = tmp.path().join("prefix with spaces");
        let bin = prefix.join("bin");
        let pkg = prefix.join("lib/node_modules/@openai/codex");
        std::fs::create_dir_all(&bin)?;
        package(&pkg, "0.172.0")?;
        let launcher = pkg.join("bin/codex.js");
        symlink(&launcher, bin.join("codex"))?;
        let write = |path: &Path, body: &str| -> std::io::Result<()> {
            std::fs::write(path, format!("#!/bin/sh\n{body}\n"))?;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        };
        write(
            &launcher,
            r#"if [ -f "$REPAIRED" ]; then echo 'codex-cli 0.172.0'; else echo 'Error: Missing optional dependency @openai/codex-linux-x64' >&2; exit 1; fi"#,
        )?;
        write(
            &bin.join("node"),
            "if [ \"$1\" = -p ]; then echo linux; else echo 0.172.0; fi",
        )?;
        write(
            &bin.join("npm"),
            r#"[ "$*" = "install -g --include=optional --prefix $PREFIX @openai/codex@0.172.0" ] || exit 1; if [ "$FIX" = yes ]; then touch "$REPAIRED"; fi"#,
        )?;
        let run = |fix: &str| {
            Command::new("bash")
                .args(["-c", &format!("{WSL_NPM_TARGET}\n{WSL_REPAIR}")])
                .env(
                    "PATH",
                    prepend_search_dir_to_path(&bin, std::ffi::OsStr::new("/usr/bin:/bin")),
                )
                .env("PREFIX", &prefix)
                .env("REPAIRED", tmp.path().join("repaired"))
                .env("FIX", fix)
                .output()
        };
        assert_eq!(run("no")?.status.code(), Some(4));
        assert_eq!(run("yes")?.status.code(), Some(0));
        assert_eq!(run("yes")?.status.code(), Some(2));
        Ok(())
    }
}
