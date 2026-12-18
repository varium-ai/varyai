//! Core OS, desktop-bundle, PATH, and CLI discovery primitives shared across
//! backend services, session history, and operational commands.

use std::path::{Path, PathBuf};

pub mod desktop_apps;
#[cfg(target_os = "macos")]
pub use desktop_apps::excluded_desktop_bundle_path;
#[cfg(any(windows, test, feature = "test-support"))]
pub use desktop_apps::windows::T3CODE_WINDOWS_LAYOUTS;
pub mod tool_cancel;

#[cfg(target_os = "windows")]
pub const CREATE_NO_WINDOW: u32 = 0x08000000;
pub const CANCELLED: &str = "cancelled";

pub fn decode_command_output(bytes: &[u8]) -> String {
    #[cfg(target_os = "windows")]
    {
        decode_windows_command_output(bytes)
    }

    #[cfg(not(target_os = "windows"))]
    {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

#[cfg(target_os = "windows")]
pub fn decode_windows_command_output(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }

    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }

    use windows_sys::Win32::Globalization::{GetACP, GetOEMCP, MultiByteToWideChar};

    fn decode_codepage(bytes: &[u8], codepage: u32) -> Option<String> {
        if codepage == 0 {
            return None;
        }

        let input_len = i32::try_from(bytes.len()).ok()?;
        unsafe {
            let wide_len = MultiByteToWideChar(
                codepage,
                0,
                bytes.as_ptr(),
                input_len,
                std::ptr::null_mut(),
                0,
            );
            if wide_len <= 0 {
                return None;
            }

            let mut wide = vec![0u16; wide_len as usize];
            let written = MultiByteToWideChar(
                codepage,
                0,
                bytes.as_ptr(),
                input_len,
                wide.as_mut_ptr(),
                wide_len,
            );
            if written <= 0 {
                return None;
            }

            Some(String::from_utf16_lossy(&wide[..written as usize]))
        }
    }

    let oem_cp = unsafe { GetOEMCP() };
    if let Some(decoded) = decode_codepage(bytes, oem_cp) {
        return decoded;
    }

    let ansi_cp = unsafe { GetACP() };
    if ansi_cp != oem_cp {
        if let Some(decoded) = decode_codepage(bytes, ansi_cp) {
            return decoded;
        }
    }

    String::from_utf8_lossy(bytes).into_owned()
}

/// Validate that the given shell name is one of the allowed shells.
pub fn is_valid_shell(shell: &str) -> bool {
    matches!(
        shell.rsplit('/').next().unwrap_or(shell),
        "sh" | "bash" | "zsh" | "fish" | "dash"
    )
}

/// Validate that the given shell flag is one of the allowed flags.
#[cfg(target_os = "windows")]
pub fn is_valid_shell_flag(flag: &str) -> bool {
    matches!(flag, "-c" | "-lc" | "-lic")
}

/// Return the default invocation flag for the given shell.
pub fn default_flag_for_shell(shell: &str) -> &'static str {
    match shell.rsplit('/').next().unwrap_or(shell) {
        "dash" | "sh" => "-c",
        "fish" => "-lc",
        _ => "-lic",
    }
}

// 以下 shell 解析辅助函数仅被 macOS/Linux 的终端启动逻辑使用；Windows 非 test 编译下为死代码。
#[cfg_attr(windows, allow(dead_code))]
pub fn fallback_user_shell() -> &'static str {
    if cfg!(target_os = "macos") {
        "/bin/zsh"
    } else {
        "/bin/bash"
    }
}

#[cfg_attr(windows, allow(dead_code))]
pub fn valid_user_shell_path(shell: &str) -> bool {
    if shell.is_empty()
        || !shell.starts_with('/')
        || !is_valid_shell(shell)
        || shell.chars().any(char::is_control)
    {
        return false;
    }

    is_executable_file(std::path::Path::new(shell))
}

#[cfg(unix)]
pub fn is_executable_file(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    path.metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
pub fn is_executable_file(path: &std::path::Path) -> bool {
    path.is_file()
}

/// 获取用户默认 shell 的完整路径；异常或被污染的 SHELL 回退到平台默认值。
#[cfg_attr(windows, allow(dead_code))]
pub fn get_user_shell() -> String {
    std::env::var("SHELL")
        .ok()
        .filter(|shell| valid_user_shell_path(shell))
        .unwrap_or_else(|| fallback_user_shell().to_string())
}

pub fn push_unique_path(paths: &mut Vec<std::path::PathBuf>, path: std::path::PathBuf) {
    if path.as_os_str().is_empty() {
        return;
    }

    if !paths.iter().any(|existing| existing == &path) {
        paths.push(path);
    }
}

pub fn push_env_single_dir(paths: &mut Vec<std::path::PathBuf>, value: Option<std::ffi::OsString>) {
    if let Some(raw) = value {
        push_unique_path(paths, std::path::PathBuf::from(raw));
    }
}

pub fn extend_from_path_list(
    paths: &mut Vec<std::path::PathBuf>,
    value: Option<std::ffi::OsString>,
    suffix: Option<&str>,
) {
    if let Some(raw) = value {
        for p in std::env::split_paths(&raw) {
            let dir = match suffix {
                Some(s) => p.join(s),
                None => p,
            };
            push_unique_path(paths, dir);
        }
    }
}

pub fn extend_from_cli_path_env(
    paths: &mut Vec<std::path::PathBuf>,
    value: Option<std::ffi::OsString>,
) {
    if let Some(raw) = value {
        for p in std::env::split_paths(&raw) {
            if should_skip_cli_path_env_dir(&p) {
                continue;
            }
            push_unique_path(paths, p);
        }
    }
}

pub fn should_skip_cli_path_env_dir(path: &Path) -> bool {
    #[cfg(target_os = "windows")]
    {
        is_windows_app_execution_alias_dir(path)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        false
    }
}

#[cfg(target_os = "windows")]
pub fn is_windows_app_execution_alias_dir(path: &Path) -> bool {
    let normalized = path
        .to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase();
    normalized
        .trim_end_matches('\\')
        .ends_with("\\microsoft\\windowsapps")
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn push_env_child_dir(
    paths: &mut Vec<std::path::PathBuf>,
    value: Option<std::ffi::OsString>,
    child: &str,
) {
    if let Some(raw) = value {
        push_unique_path(paths, std::path::PathBuf::from(raw).join(child));
    }
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn extend_existing_child_search_paths(
    paths: &mut Vec<std::path::PathBuf>,
    base: &Path,
    suffix: Option<&str>,
) {
    if !base.exists() {
        return;
    }

    if let Ok(entries) = std::fs::read_dir(base) {
        for entry in entries.flatten() {
            let path = match suffix {
                Some(suffix) => entry.path().join(suffix),
                None => entry.path(),
            };
            if path.exists() {
                push_unique_path(paths, path);
            }
        }
    }
}

#[cfg(target_os = "windows")]
pub fn extend_windows_cli_manager_search_paths(paths: &mut Vec<std::path::PathBuf>, home: &Path) {
    push_env_single_dir(paths, std::env::var_os("PNPM_HOME"));
    push_env_child_dir(paths, std::env::var_os("VOLTA_HOME"), "bin");
    push_env_single_dir(paths, std::env::var_os("NVM_SYMLINK"));
    push_env_child_dir(paths, std::env::var_os("SCOOP"), "shims");
    push_env_child_dir(paths, std::env::var_os("SCOOP_GLOBAL"), "shims");

    if let Some(nvm_home) = std::env::var_os("NVM_HOME") {
        let nvm_home = std::path::PathBuf::from(nvm_home);
        push_unique_path(paths, nvm_home.clone());
        extend_existing_child_search_paths(paths, &nvm_home, None);
    }

    if let Some(appdata) = dirs::data_dir() {
        let nvm_home = appdata.join("nvm");
        push_unique_path(paths, nvm_home.clone());
        extend_existing_child_search_paths(paths, &nvm_home, None);
    }

    if !home.as_os_str().is_empty() {
        push_unique_path(paths, home.join("scoop").join("shims"));
        push_unique_path(paths, home.join(".bun").join("bin"));
    }
    push_env_child_dir(paths, std::env::var_os("BUN_INSTALL"), "bin");
    if let Some(fnm_dir) = std::env::var_os("FNM_DIR") {
        let fnm_dir = std::path::PathBuf::from(fnm_dir);
        push_unique_path(paths, fnm_dir.join("aliases").join("default"));
        extend_existing_child_search_paths(
            paths,
            &fnm_dir.join("node-versions"),
            Some("installation"),
        );
    }

    if let Some(local_data) = dirs::data_local_dir() {
        push_unique_path(paths, local_data.join("pnpm"));
        push_unique_path(paths, local_data.join("Volta").join("bin"));
        push_unique_path(paths, local_data.join("Yarn").join("bin"));
    }

    let program_data = std::env::var_os("ProgramData")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("C:\\ProgramData"));
    push_unique_path(paths, program_data.join("scoop").join("shims"));
}

/// OpenCode install.sh 路径优先级（见 https://github.com/anomalyco/opencode README）:
///   $OPENCODE_INSTALL_DIR > $XDG_BIN_DIR > $HOME/bin > $HOME/.opencode/bin
/// 额外扫描 Bun 默认全局安装路径（~/.bun/bin）
/// 和 Go 安装路径（~/go/bin、$GOPATH/*/bin）。
pub fn opencode_extra_search_paths(
    home: &Path,
    opencode_install_dir: Option<std::ffi::OsString>,
    xdg_bin_dir: Option<std::ffi::OsString>,
    gopath: Option<std::ffi::OsString>,
) -> Vec<std::path::PathBuf> {
    let mut paths = Vec::new();

    push_env_single_dir(&mut paths, opencode_install_dir);
    push_env_single_dir(&mut paths, xdg_bin_dir);

    if !home.as_os_str().is_empty() {
        push_unique_path(&mut paths, home.join("bin"));
        push_unique_path(&mut paths, home.join(".opencode").join("bin"));
        push_unique_path(&mut paths, home.join(".bun").join("bin"));
        push_unique_path(&mut paths, home.join("go").join("bin"));
    }

    extend_from_path_list(&mut paths, gopath, Some("bin"));

    paths
}

/// Grok's official installer writes the launcher to `$GROK_BIN_DIR` or, by
/// default, `~/.grok/bin`. Keep these ahead of generic npm/Node locations so
/// version probing and anchored updates can see the native distribution even
/// when the GUI process inherited a stale PATH.
pub fn grok_extra_search_paths(
    home: &Path,
    grok_bin_dir: Option<std::ffi::OsString>,
) -> Vec<std::path::PathBuf> {
    let mut paths = Vec::new();
    push_env_single_dir(&mut paths, grok_bin_dir);
    if !home.as_os_str().is_empty() {
        push_unique_path(&mut paths, home.join(".grok").join("bin"));
    }
    paths
}

pub fn qwen_extra_search_paths(
    home: &Path,
    local_data: Option<&Path>,
    bin_dir: Option<std::ffi::OsString>,
    install_root: Option<std::ffi::OsString>,
) -> Vec<std::path::PathBuf> {
    let mut paths = Vec::new();
    push_env_single_dir(&mut paths, bin_dir.filter(|v| !v.is_empty()));
    push_env_child_dir(&mut paths, install_root.filter(|v| !v.is_empty()), "bin");
    if let Some(local) = local_data {
        push_unique_path(&mut paths, local.join("qwen-code").join("bin"));
    }
    if !home.as_os_str().is_empty() {
        push_unique_path(&mut paths, home.join(".qwen/bin/qwen"));
        push_unique_path(&mut paths, home.join(".qwen/bin"));
    }
    paths
}

pub fn hermes_extra_search_paths(
    home: &Path,
    install_dir: Option<std::ffi::OsString>,
) -> Vec<PathBuf> {
    let mut paths = vec![home.join("bin")];
    let install = install_dir
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join("hermes-agent"));
    // Official source installs publish a stable launcher before exposing it on PATH.
    push_unique_path(&mut paths, install.join(".hermes/bin"));
    paths
}

pub fn tool_executable_candidates(tool: &str, dir: &Path) -> Vec<std::path::PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let extensionless = dir.join(tool);
        let mut candidates = vec![
            dir.join(format!("{tool}.cmd")),
            dir.join(format!("{tool}.exe")),
        ];
        if windows_runnable_sibling_for_extensionless_tool(&extensionless).is_none() {
            candidates.push(extensionless);
        }
        candidates
    }

    #[cfg(not(target_os = "windows"))]
    {
        vec![dir.join(tool)]
    }
}

pub fn extend_mise_node_search_paths(paths: &mut Vec<std::path::PathBuf>, home: &Path) {
    let mut bases = Vec::new();
    if let Some(mise_data_dir) = std::env::var_os("MISE_DATA_DIR").filter(|v| !v.is_empty()) {
        bases.push(std::path::PathBuf::from(mise_data_dir));
    }
    if let Some(xdg_data_home) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        bases.push(std::path::PathBuf::from(xdg_data_home).join("mise"));
    }
    #[cfg(target_os = "windows")]
    if let Some(local_data) = dirs::data_local_dir() {
        bases.push(local_data.join("mise"));
    }
    if !home.as_os_str().is_empty() {
        bases.push(home.join(".local/share/mise"));
    }

    for mise_base in bases {
        push_unique_path(paths, mise_base.join("shims"));

        let node_installs = mise_base.join("installs").join("node");
        if node_installs.exists() {
            if let Ok(entries) = std::fs::read_dir(&node_installs) {
                for entry in entries.flatten() {
                    let bin_path = entry.path().join("bin");
                    if bin_path.exists() {
                        push_unique_path(paths, bin_path);
                    }
                }
            }
        }
    }
}

/// The "effective PATH" used during detection. On Windows the inherited
/// process PATH can be incomplete — most notably after an in-app self-update,
/// where the MSI/WiX-auto-launched process inherits only the machine-level PATH
/// and drops the user-level PATH (see #6061). Any CLI installed in a user-PATH
/// location (winget Claude `%LOCALAPPDATA%\Programs\claude`, the standalone
/// Codex installer `%LOCALAPPDATA%\Programs\OpenAI\Codex\bin`, a custom npm
/// prefix `D:\npm-global`, …) then reads as "not installed".
///
/// Reconstruct the effective PATH by merging the process PATH with the machine
/// and user registry PATH values (`REG_EXPAND_SZ` expanded), so detection sees
/// the same installations a freshly logged-in shell would — regardless of how
/// the current process was launched. Process entries are kept first (a runtime
/// override wins); registry entries fill whatever the process is missing;
/// duplicates are removed.
///
/// See `env_checker::check_system_env` for the same set of registry keys; here
/// we read only the `Path` value.
#[cfg(target_os = "windows")]
pub fn effective_path_string() -> String {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    let process = std::env::var("PATH").unwrap_or_default();
    let user = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Environment")
        .and_then(|k| k.get_value::<String, &str>("Path"))
        .map(|raw| expand_env_chars(&raw))
        .unwrap_or_default();
    let machine = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey("SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment")
        .and_then(|k| k.get_value::<String, &str>("Path"))
        .map(|raw| expand_env_chars(&raw))
        .unwrap_or_default();
    merge_path_segments_win(&[&process, &user, &machine])
}

/// `extend_from_cli_path_env` consumes an `OsString` via `split_paths`. On
/// Windows this is derived from `effective_path_string`; on other platforms the
/// raw process value is returned unchanged (zero behaviour change).
#[cfg(target_os = "windows")]
pub fn effective_path_os() -> Option<std::ffi::OsString> {
    Some(std::ffi::OsString::from(effective_path_string()))
}

#[cfg(not(target_os = "windows"))]
pub fn parse_login_shell_path_output(output: &[u8]) -> Option<std::ffi::OsString> {
    use std::os::unix::ffi::OsStringExt;
    const PREFIX: &[u8] = b"__VARY_PATH__=";
    for line in output.split(|&b| b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if let Some(rest) = line.strip_prefix(PREFIX) {
            if !rest.is_empty() {
                return Some(std::ffi::OsString::from_vec(rest.to_vec()));
            }
        }
    }
    None
}

#[cfg(not(target_os = "windows"))]
pub fn merge_unix_path_lists(
    primary: Option<&std::ffi::OsStr>,
    fallback: Option<&std::ffi::OsStr>,
) -> Option<std::ffi::OsString> {
    let mut merged = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in [primary, fallback].into_iter().flatten() {
        for dir in std::env::split_paths(raw) {
            if !dir.as_os_str().is_empty() && seen.insert(dir.clone()) {
                merged.push(dir);
            }
        }
    }
    if merged.is_empty() {
        None
    } else {
        std::env::join_paths(merged).ok()
    }
}

#[cfg(not(target_os = "windows"))]
pub fn probe_login_shell_path() -> Option<std::ffi::OsString> {
    use std::io::Read;
    use std::process::{Command, Stdio};

    let shell = std::env::var_os("SHELL")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            std::ffi::OsString::from(if cfg!(target_os = "macos") {
                "/bin/zsh"
            } else {
                "/bin/sh"
            })
        });
    let mut child = Command::new(shell)
        .args(["-lic", "printf '__VARY_PATH__=%s\\n' \"$PATH\""])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut buf = Vec::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_end(&mut buf);
    }
    parse_login_shell_path_output(&buf)
}

#[cfg(not(target_os = "windows"))]
pub fn cached_login_shell_path() -> Option<&'static std::ffi::OsString> {
    if cfg!(any(test, feature = "test-support")) {
        return None;
    }
    static LOGIN_PATH: std::sync::OnceLock<Option<std::ffi::OsString>> = std::sync::OnceLock::new();
    LOGIN_PATH.get_or_init(probe_login_shell_path).as_ref()
}

#[cfg(not(target_os = "windows"))]
pub fn effective_path_os() -> Option<std::ffi::OsString> {
    let process = std::env::var_os("PATH");
    let login = cached_login_shell_path().map(std::ffi::OsString::as_os_str);
    merge_unix_path_lists(process.as_deref(), login)
}

/// Prepend a candidate directory without converting the existing PATH to
/// UTF-8. Unix permits arbitrary non-NUL bytes in environment values; keeping
/// this as an `OsString` ensures one non-Unicode segment cannot discard or
/// corrupt every other interpreter directory needed by an npm/python shim.
#[cfg(not(target_os = "windows"))]
pub fn prepend_search_dir_to_path(
    dir: &Path,
    current_path: &std::ffi::OsStr,
) -> std::ffi::OsString {
    let mut path = dir.as_os_str().to_os_string();
    if !current_path.is_empty() {
        path.push(":");
        path.push(current_path);
    }
    path
}

/// Expand `%VAR%` environment-variable references. The registry `Path` value is
/// `REG_EXPAND_SZ`, and the `String` returned by `winreg` is not auto-expanded.
/// Variables such as `%LOCALAPPDATA%` / `%USERPROFILE%` / `%SystemRoot%` are
/// still defined in a process that lost its user PATH (Winlogon injects them
/// from the user profile), so expanding each via `std::env::var` is safe.
/// Undefined variables are preserved verbatim (no characters dropped).
#[cfg(target_os = "windows")]
pub fn expand_env_chars(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(open) = rest.find('%') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('%') {
            None => {
                out.push('%');
                out.push_str(after);
                rest = "";
                break;
            }
            Some(close) => {
                let name = &after[..close];
                let is_ident =
                    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
                if is_ident {
                    match std::env::var(name) {
                        Ok(val) => out.push_str(&val),
                        Err(_) => {
                            out.push('%');
                            out.push_str(name);
                            out.push('%');
                        }
                    }
                } else {
                    out.push('%');
                    out.push_str(name);
                    out.push('%');
                }
                rest = &after[close + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Merge several Windows PATH strings (`;`-separated) in order, keeping only
/// the first occurrence of each segment (case-insensitive). Process segments
/// come first to respect runtime overrides, followed by user- and
/// machine-level registry segments.
#[cfg(target_os = "windows")]
pub fn merge_path_segments_win(parts: &[&str]) -> String {
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut merged: Vec<&str> = Vec::new();
    for part in parts {
        for seg in part.split(';') {
            let s = seg.trim();
            if s.is_empty() || !seen.insert(s.to_ascii_lowercase()) {
                continue;
            }
            merged.push(s);
        }
    }
    merged.join(";")
}

/// 构建某工具的候选搜索目录（原生安装优先，PATH 兜底）。
/// 单探兜底 (`scan_cli_version`) 与全量枚举 (`enumerate_tool_installations`) 共用，
/// 确保两条路径看到的是同一组安装位置。
pub fn build_tool_search_paths(tool: &str) -> Vec<std::path::PathBuf> {
    let home = dirs::home_dir().unwrap_or_default();

    // 常见的安装路径（原生安装优先）
    let mut search_paths: Vec<std::path::PathBuf> = Vec::new();
    if tool == "hermes" {
        for path in hermes_extra_search_paths(
            &crate::hermes_config::get_hermes_dir(),
            std::env::var_os("HERMES_INSTALL_DIR"),
        ) {
            push_unique_path(&mut search_paths, path);
        }
    }
    if tool == "codex" {
        push_env_single_dir(&mut search_paths, std::env::var_os("CODEX_INSTALL_DIR"));
    }
    if tool == "grok" {
        let extra_paths = grok_extra_search_paths(&home, std::env::var_os("GROK_BIN_DIR"));
        for path in extra_paths {
            push_unique_path(&mut search_paths, path);
        }
    }
    if tool == "qwen" {
        #[cfg(target_os = "windows")]
        let qwen_local_data = dirs::data_local_dir();
        #[cfg(not(target_os = "windows"))]
        let qwen_local_data: Option<std::path::PathBuf> = None;
        for path in qwen_extra_search_paths(
            &home,
            qwen_local_data.as_deref(),
            std::env::var_os("QWEN_INSTALL_BIN_DIR"),
            std::env::var_os("QWEN_INSTALL_ROOT"),
        ) {
            push_unique_path(&mut search_paths, path);
        }
    }
    if !home.as_os_str().is_empty() {
        if tool == "t3" {
            push_unique_path(&mut search_paths, home.join(".t3/bin"));
        }
        if tool == "kimi" {
            push_unique_path(&mut search_paths, home.join(".kimi-code/bin"));
        }
        if tool == "qoderclicn" {
            push_unique_path(&mut search_paths, home.join(".qoder-cn/.bin"));
        }
        push_unique_path(&mut search_paths, home.join(".local/bin"));
        push_unique_path(&mut search_paths, home.join(".npm-global/bin"));
        push_unique_path(&mut search_paths, home.join("n/bin"));
        push_unique_path(&mut search_paths, home.join(".volta/bin"));
        push_unique_path(&mut search_paths, home.join(".bun/bin"));
        push_unique_path(&mut search_paths, home.join(".asdf/shims"));
        push_unique_path(&mut search_paths, home.join(".cargo/bin"));
        extend_mise_node_search_paths(&mut search_paths, &home);
    }
    push_env_child_dir(&mut search_paths, std::env::var_os("BUN_INSTALL"), "bin");
    push_env_child_dir(
        &mut search_paths,
        std::env::var_os("ASDF_DATA_DIR"),
        "shims",
    );
    if let Some(nvm_dir) = std::env::var_os("NVM_DIR").filter(|v| !v.is_empty()) {
        let nvm_nodes = std::path::PathBuf::from(nvm_dir).join("versions/node");
        extend_existing_child_search_paths(&mut search_paths, &nvm_nodes, Some("bin"));
    }
    if let Some(fnm_dir) = std::env::var_os("FNM_DIR").filter(|v| !v.is_empty()) {
        let fnm_dir = std::path::PathBuf::from(fnm_dir);
        push_unique_path(&mut search_paths, fnm_dir.join("aliases/default/bin"));
        let versions = fnm_dir.join("node-versions");
        if versions.exists() {
            if let Ok(entries) = std::fs::read_dir(&versions) {
                for entry in entries.flatten() {
                    let bin_path = entry.path().join("installation/bin");
                    if bin_path.exists() {
                        push_unique_path(&mut search_paths, bin_path);
                    }
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        push_unique_path(
            &mut search_paths,
            std::path::PathBuf::from("/opt/homebrew/bin"),
        );
        push_unique_path(
            &mut search_paths,
            std::path::PathBuf::from("/usr/local/bin"),
        );
        if matches!(tool, "hermes" | "kimi") {
            let python_base = home.join("Library").join("Python");
            if python_base.exists() {
                if let Ok(entries) = std::fs::read_dir(&python_base) {
                    for entry in entries.flatten() {
                        let bin_path = entry.path().join("bin");
                        if bin_path.exists() {
                            push_unique_path(&mut search_paths, bin_path);
                        }
                    }
                }
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        push_unique_path(
            &mut search_paths,
            std::path::PathBuf::from("/usr/local/bin"),
        );
        push_unique_path(&mut search_paths, std::path::PathBuf::from("/usr/bin"));
    }

    #[cfg(target_os = "windows")]
    {
        // Official standalone (non-npm) installer locations — belt-and-suspenders
        // alongside the registry-PATH merge in `effective_path_os`. These
        // installers normally register themselves on the user PATH, but some
        // per-user MSI/MSIX installs do not, and an in-app-update relaunch can
        // drop the user PATH (#6061), so add them explicitly here. Placed ahead
        // of the npm directory so a native install wins over a stale npm shim
        // (#4701).
        if let Some(local_data) = dirs::data_local_dir() {
            if tool == "codex" {
                // OpenAI Codex Installer.exe / .msi standalone install location
                // (#6061, #6047).
                push_unique_path(
                    &mut search_paths,
                    local_data
                        .join("Programs")
                        .join("OpenAI")
                        .join("Codex")
                        .join("bin"),
                );
            }
            if tool == "claude" {
                // `winget install Anthropic.ClaudeCode` / official native
                // installer location (#6278).
                push_unique_path(
                    &mut search_paths,
                    local_data.join("Programs").join("claude"),
                );
            }
            if tool == "qoderclicn" {
                push_unique_path(&mut search_paths, local_data.join("qoderclicn"));
            }
        }
        if let Some(appdata) = dirs::data_dir() {
            push_unique_path(&mut search_paths, appdata.join("npm"));
            if matches!(tool, "hermes" | "kimi") {
                let python_base = appdata.join("Python");
                if python_base.exists() {
                    if let Ok(entries) = std::fs::read_dir(&python_base) {
                        for entry in entries.flatten() {
                            let scripts_path = entry.path().join("Scripts");
                            if scripts_path.exists() {
                                push_unique_path(&mut search_paths, scripts_path);
                            }
                        }
                    }
                }
            }
        }
        if matches!(tool, "hermes" | "kimi") {
            if let Some(local_data) = dirs::data_local_dir() {
                let programs_python = local_data.join("Programs").join("Python");
                if programs_python.exists() {
                    if let Ok(entries) = std::fs::read_dir(&programs_python) {
                        for entry in entries.flatten() {
                            let scripts_path = entry.path().join("Scripts");
                            if scripts_path.exists() {
                                push_unique_path(&mut search_paths, scripts_path);
                            }
                        }
                    }
                }
            }
        }
        push_unique_path(
            &mut search_paths,
            std::path::PathBuf::from("C:\\Program Files\\nodejs"),
        );
        extend_windows_cli_manager_search_paths(&mut search_paths, &home);
    }

    let fnm_base = home.join(".local/state/fnm_multishells");
    if fnm_base.exists() {
        if let Ok(entries) = std::fs::read_dir(&fnm_base) {
            for entry in entries.flatten() {
                let bin_path = entry.path().join("bin");
                if bin_path.exists() {
                    push_unique_path(&mut search_paths, bin_path);
                }
            }
        }
    }

    let nvm_base = home.join(".nvm/versions/node");
    if nvm_base.exists() {
        if let Ok(entries) = std::fs::read_dir(&nvm_base) {
            for entry in entries.flatten() {
                let bin_path = entry.path().join("bin");
                if bin_path.exists() {
                    push_unique_path(&mut search_paths, bin_path);
                }
            }
        }
    }

    if tool == "opencode" {
        let extra_paths = opencode_extra_search_paths(
            &home,
            std::env::var_os("OPENCODE_INSTALL_DIR"),
            std::env::var_os("XDG_BIN_DIR"),
            std::env::var_os("GOPATH"),
        );

        for path in extra_paths {
            push_unique_path(&mut search_paths, path);
        }
    }

    let path_env = effective_path_os();
    extend_from_cli_path_env(&mut search_paths, path_env);
    search_paths
}

/// Locate the installed Node runtime without opening a shell or starting an Agent.
pub fn reward_node_runtime() -> Option<std::path::PathBuf> {
    build_tool_search_paths("node")
        .into_iter()
        .map(|directory| directory.join(if cfg!(windows) { "node.exe" } else { "node" }))
        .find(|path| path.is_file())
}

#[cfg(target_os = "windows")]
pub fn is_windows_command_script(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"))
        .unwrap_or(false)
}

/// Convert a canonicalized Windows path back to the form accepted by shell
/// commands. `std::fs::canonicalize` prefixes local paths with `\\?\` (and UNC
/// paths with `\\?\UNC\`), but `cmd.exe` cannot `call` a batch file through
/// those verbatim paths and reports "The system cannot find the path
/// specified." Direct Win32 executable launches accept the prefix; batch
/// scripts do not.
#[cfg(target_os = "windows")]
pub fn windows_shell_compatible_path(path: &Path) -> std::path::PathBuf {
    let raw = path.to_string_lossy();
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        std::path::PathBuf::from(format!(r"\\{unc}"))
    } else if let Some(local) = raw.strip_prefix(r"\\?\") {
        std::path::PathBuf::from(local)
    } else {
        path.to_path_buf()
    }
}

#[cfg(target_os = "windows")]
pub fn windows_runnable_sibling_for_extensionless_tool(path: &Path) -> Option<std::path::PathBuf> {
    if path.extension().is_some() {
        return None;
    }

    ["cmd", "exe"]
        .iter()
        .map(|ext| path.with_extension(ext))
        .find(|candidate| candidate.is_file())
}

/// 从 shell 输出里挑出第一个绝对路径行（trim 后以 `/` 开头），跳过交互式登录 shell
/// （`-lic`）里 .zshrc 打印的欢迎语/提示符等噪音。canonicalize 由调用方做（碰 FS）。
#[cfg(not(target_os = "windows"))]
pub fn first_abs_path_line(raw: &str) -> Option<&str> {
    raw.lines().map(str::trim).find(|l| l.starts_with('/'))
}

/// 从 `env` 输出里取 `PATH=` 那行的值。要求值以 `/` 开头——PATH 首段必是绝对路径，
/// 这条约束顺带跳过"某个多行值的环境变量恰好有一行以 `PATH=` 开头"的污染，
/// 与 `first_abs_path_line` 对交互式 shell 噪音的容错同理。
#[cfg(not(target_os = "windows"))]
pub fn path_line_from_env_output(raw: &str) -> Option<&str> {
    raw.lines()
        .filter_map(|line| line.strip_prefix("PATH="))
        .find(|value| value.starts_with('/'))
}

/// 合并两段 PATH：`primary` 全部保留在前，`extra` 中未出现过的段按序追加。
/// 空段直接丢弃（`a::b` 里的空段在 POSIX 下语义是"当前目录"，注入时不该带上）。
#[cfg(not(target_os = "windows"))]
pub fn merge_path_segments(primary: &str, extra: &str) -> String {
    let mut seen = std::collections::HashSet::new();
    let mut merged: Vec<&str> = Vec::new();
    for segment in primary.split(':').chain(extra.split(':')) {
        if segment.is_empty() || !seen.insert(segment) {
            continue;
        }
        merged.push(segment);
    }
    merged.join(":")
}

/// 用与 `resolve_path_default` 相同的登录 shell 解析用户的真实 PATH，
/// 供 `run_tool_lifecycle_silently` 注入给安装/升级脚本。
///
/// **要解决的不对称**：探测阶段（`try_get_version` / `resolve_path_default`）跑的是
/// `$SHELL -lic`，会读 `.zshrc`/`.zprofile`，看得到 nvm / homebrew / volta；而执行阶段
/// 是非登录 `bash -c`，继承的是 launchd 给 GUI App 的 PATH，通常只有
/// `/usr/bin:/bin:/usr/sbin:/sbin`。锚定命令自己用绝对路径调用执行体，本不受这条影响
/// ——但有两类漏网：
/// 1. **执行体在内部再 spawn 第三方 CLI**：`grok update` 靠 `npm view` 查最新版本
///    （见 `grok_native_update_command`），npm 又是 `#!/usr/bin/env node` 脚本；
///    未来任何 self-update 内部调 node/git/python 同理。
/// 2. **install 分支的 `<官方 installer> || npm i -g <pkg>@latest`**：`||` 右侧是裸命令，
///    窄 PATH 下必然 exit 127，等于没有兜底。
///
/// 把执行阶段的 PATH 拉平到探测阶段的水平，一次消除这两类。
///
/// **用 `/usr/bin/env` 而不是 `echo $PATH`**：`$PATH` 在 fish 里是 list 类型，
/// `"$PATH"` 展开成空格分隔而非冒号分隔；`env` 打印的则是子进程的真实环境，
/// 任何 shell 下格式都正确。写绝对路径又绕过了 alias / function / PATH 三重不确定性
/// （交互式 shell 会加载用户 alias）。
///
/// 解析不到时返回 `None`，调用方保持原有行为（不注入），不引入新的失败模式。
#[cfg(not(target_os = "windows"))]
pub fn login_shell_path() -> Option<String> {
    use std::process::Command;
    let shell = std::env::var("SHELL")
        .ok()
        .filter(|s| is_valid_shell(s))
        .unwrap_or_else(|| "sh".to_string());
    let flag = default_flag_for_shell(&shell);
    let out = Command::new(shell)
        .arg(flag)
        .arg("/usr/bin/env")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let raw = decode_command_output(&out.stdout);
    Some(path_line_from_env_output(&raw)?.to_string())
}

/// 用与 `try_get_version` 相同的登录 shell 解析 PATH 默认命中的可执行文件路径，
/// canonicalize 后作为"命令行默认 / 升级目标"的锚点（与升级会作用的那处对齐）。
#[cfg(not(target_os = "windows"))]
pub fn resolve_path_default(
    tool: &str,
    deadline: Option<CommandDeadline>,
) -> Result<Option<std::path::PathBuf>, String> {
    use std::process::{Command, Stdio};

    let shell = std::env::var("SHELL")
        .ok()
        .filter(|s| is_valid_shell(s))
        .unwrap_or_else(|| "sh".to_string());
    let flag = default_flag_for_shell(&shell);
    let mut cmd = Command::new(shell);
    cmd.arg(flag)
        .arg(format!("command -v {tool}"))
        // 改 spawn 后 stdin 不再像 output() 那样默认置 null，须显式关闭：
        // 继承来的 stdin 可能是终端/管道，交互式 rc 里的读操作会永久阻塞。
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    isolate_child_process_group(&mut cmd);
    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed to locate {tool}: {e}"))?;
    let out = wait_child_output(child, deadline)?;
    if !out.status.success() {
        return Ok(None);
    }
    let raw = decode_command_output(&out.stdout);
    // 不能死取第一行：交互式 .zshrc 可能先打印欢迎语（如 "🚀 Welcome back"），
    // command -v 的真实路径在其后；取第一个 `/` 开头的行才稳。
    let Some(first) = first_abs_path_line(&raw) else {
        return Ok(None);
    };
    Ok(std::fs::canonicalize(first).ok())
}

#[cfg(target_os = "windows")]
pub fn windows_path_lookup_command(
    tool: &str,
    effective_path: &std::ffi::OsStr,
) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    // Use the system copy explicitly so a project-local `where.exe` cannot
    // hijack the passive lookup before the PATH-only pattern is evaluated.
    let where_exe = PathBuf::from(
        std::env::var_os("SystemRoot").unwrap_or_else(|| std::ffi::OsString::from(r"C:\Windows")),
    )
    .join("System32")
    .join("where.exe");
    let mut command = Command::new(where_exe);
    command
        // `$PATH:pattern` is where.exe's documented environment-variable
        // search form. Unlike a bare pattern, it does not search the current
        // directory before PATH.
        .arg(format!("$PATH:{tool}"))
        .env("PATH", effective_path)
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

#[cfg(target_os = "windows")]
pub fn resolve_path_default(
    tool: &str,
    deadline: Option<CommandDeadline>,
) -> Result<Option<std::path::PathBuf>, String> {
    // Restrict `where` to the merged effective PATH. A bare `where {tool}` also
    // searches the current directory first, which would let a project-local
    // `codex.cmd` be executed by a passive version check. The `$PATH:pattern`
    // form searches only the supplied environment variable while still seeing
    // registry PATH entries lost by an in-app-update relaunch (#6061).
    let current_path = effective_path_os().unwrap_or_default();
    let child = windows_path_lookup_command(tool, &current_path)
        .spawn()
        .map_err(|e| format!("Failed to locate {tool}: {e}"))?;
    let out = wait_child_output(child, deadline)?;
    if !out.status.success() {
        return Ok(None);
    }
    let raw = decode_command_output(&out.stdout);
    // `where` lists every match on PATH in order; the first is what the user
    // actually runs. Skip App Execution Aliases (reparse points under
    // `Microsoft\WindowsApps`) — they launch the Store / a protocol handler,
    // are not CLIs we can `--version`-probe, and must not be treated as the
    // PATH default. Take the first remaining real entry.
    let resolved = raw.lines().map(str::trim).find(|line| {
        !line.is_empty()
            && !is_windows_app_execution_alias_dir(
                Path::new(line).parent().unwrap_or(Path::new("")),
            )
    });
    let Some(first) = resolved else {
        return Ok(None);
    };
    let path = Path::new(first);
    let preferred =
        windows_runnable_sibling_for_extensionless_tool(path).unwrap_or_else(|| path.to_path_buf());
    Ok(std::fs::canonicalize(preferred).ok())
}

pub fn session_cli(tool: &'static str) -> Result<PathBuf, &'static str> {
    locate_default_tool(
        tool,
        CommandDeadline::from_timeout(Some(std::time::Duration::from_secs(3))),
    )
    .ok()
    .filter(|p| p.is_absolute() && p.is_file())
    .ok_or("sessionHistory.cliMissing")
}

pub fn locate_default_tool(
    tool: &str,
    deadline: Option<CommandDeadline>,
) -> Result<std::path::PathBuf, String> {
    let path_default = resolve_path_default(tool, deadline)?;

    let mut seen = std::collections::HashSet::new();
    let mut candidates = Vec::new();
    for dir in build_tool_search_paths(tool) {
        for candidate in tool_executable_candidates(tool, &dir) {
            if !candidate.exists() {
                continue;
            }
            let real = std::fs::canonicalize(&candidate).unwrap_or_else(|_| candidate.clone());
            if path_default.as_ref() == Some(&real) {
                return Ok(candidate);
            }
            if seen.insert(real) {
                candidates.push(candidate);
            }
        }
    }

    if let Some(path) = path_default {
        return Ok(path);
    }

    match candidates.as_slice() {
        [only] => Ok(only.clone()),
        [] => Err(format!("{tool} is not installed")),
        _ => Err(format!(
            "{tool} is installed but its default installation is ambiguous"
        )),
    }
}

#[derive(Clone, Copy)]
pub struct CommandDeadline {
    expires_at: std::time::Instant,
    limit: std::time::Duration,
}

impl CommandDeadline {
    pub fn new(limit: std::time::Duration) -> Self {
        Self {
            expires_at: std::time::Instant::now() + limit,
            limit,
        }
    }

    pub fn from_timeout(timeout: Option<std::time::Duration>) -> Option<Self> {
        timeout.map(Self::new)
    }

    pub fn remaining(self) -> Result<std::time::Duration, String> {
        self.expires_at
            .checked_duration_since(std::time::Instant::now())
            .filter(|remaining| !remaining.is_zero())
            .ok_or_else(|| self.timeout_error())
    }

    pub fn timeout_error(self) -> String {
        format!("Command timed out after {}s", self.limit.as_secs())
    }
}

#[cfg(target_os = "windows")]
pub fn terminate_child_tree(child: &mut std::process::Child) -> bool {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    let status = Command::new("taskkill")
        .args(["/PID", &child.id().to_string(), "/T", "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    matches!(status, Ok(status) if status.success()) || child.kill().is_ok()
}

#[cfg(not(target_os = "windows"))]
pub fn terminate_child_tree(child: &mut std::process::Child) -> bool {
    let process_group = -(child.id() as libc::pid_t);
    // SAFETY: runtime commands are placed in a dedicated process group before spawn.
    (unsafe { libc::kill(process_group, libc::SIGKILL) == 0 }) || child.kill().is_ok()
}

#[cfg(not(target_os = "windows"))]
pub fn isolate_child_process_group(cmd: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;

    // setsid 而非 process_group(0)：新会话自带新进程组（组长=自身，
    // terminate_child_tree 的 kill(-pid) 整组击杀语义不变），并额外**脱离控制终端**。
    // 只隔离进程组时，探测用的交互式 shell（zsh -lic）若还持有控制终端（如 dev 模式
    // 从终端启动），其作业控制会因处于背景进程组被 SIGTTIN/SIGTTOU 停住，`wait()`
    // 永远等不到退出；脱离终端后 shell 拿不到 /dev/tty，作业控制自动关闭。
    // SAFETY: setsid 是 async-signal-safe；fork 出的子进程继承父进程组、必不是组长，
    // 调用不会因 EPERM 失败。
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

/// How long a watched wait may still run, or why it must stop now. A Stop wins
/// over the deadline: the user's intent is the more specific answer.
pub fn stop_reason(
    deadline: Option<CommandDeadline>,
    cancel: Option<&tool_cancel::CancelFlag>,
) -> Result<std::time::Duration, String> {
    if cancel.is_some_and(|flag| flag.is_cancelled()) {
        return Err(CANCELLED.to_string());
    }
    match deadline {
        Some(deadline) => deadline.remaining(),
        None => Ok(LIFECYCLE_POLL_INTERVAL),
    }
}

pub fn wait_child_output(
    child: std::process::Child,
    deadline: Option<CommandDeadline>,
) -> Result<std::process::Output, String> {
    wait_child_output_watched(child, deadline, None)
}

pub const LIFECYCLE_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);

/// Same contract as `wait_child_output`, plus a user Stop request. The flag is
/// polled next to the deadline, so a blocked installer now fails in under a
/// second instead of holding the caller forever.
pub fn wait_child_output_watched(
    mut child: std::process::Child,
    deadline: Option<CommandDeadline>,
    cancel: Option<&tool_cancel::CancelFlag>,
) -> Result<std::process::Output, String> {
    use std::io::Read;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let stdout_handle = stdout_pipe.map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });
    let stderr_handle = stderr_pipe.map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });

    let status = if deadline.is_none() && cancel.is_none() {
        child
            .wait()
            .map_err(|e| format!("Failed to wait for command: {e}"))?
    } else {
        loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {
                    let remaining = match stop_reason(deadline, cancel) {
                        Ok(remaining) => remaining,
                        Err(reason) => {
                            if terminate_child_tree(&mut child) {
                                let _ = child.wait();
                            }
                            // Do not join pipe readers when the run is killed. If tree
                            // termination fails, a descendant may still own the write
                            // handle and never produce EOF.
                            drop(stdout_handle);
                            drop(stderr_handle);
                            return Err(reason);
                        }
                    };
                    std::thread::sleep(std::cmp::min(LIFECYCLE_POLL_INTERVAL, remaining));
                }
                Err(e) => {
                    if terminate_child_tree(&mut child) {
                        let _ = child.wait();
                    }
                    return Err(format!("Failed to wait for command: {e}"));
                }
            }
        }
    };

    // A descendant can outlive the tracked child while still holding the write end
    // of the pipes; the same deadline and Stop rules apply while draining them.
    if deadline.is_some() || cancel.is_some() {
        while stdout_handle
            .as_ref()
            .is_some_and(|handle| !handle.is_finished())
            || stderr_handle
                .as_ref()
                .is_some_and(|handle| !handle.is_finished())
        {
            let remaining = match stop_reason(deadline, cancel) {
                Ok(remaining) => remaining,
                Err(reason) => {
                    let _ = terminate_child_tree(&mut child);
                    drop(stdout_handle);
                    drop(stderr_handle);
                    return Err(reason);
                }
            };
            std::thread::sleep(std::cmp::min(LIFECYCLE_POLL_INTERVAL, remaining));
        }
    }

    let stdout = stdout_handle
        .map(|handle| handle.join().unwrap_or_default())
        .unwrap_or_default();
    let stderr = stderr_handle
        .map(|handle| handle.join().unwrap_or_default())
        .unwrap_or_default();

    Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

pub fn agent_desktop_bundles(app: &str) -> &'static [&'static str] {
    match app {
        "claude-desktop" => &["Claude.app"],
        "codex" => &["Codex.app", "ChatGPT.app"],
        "hermes" => &["Hermes Agent.app", "Hermes.app", "HermesBundled.app"],
        "workbuddy" => &["WorkBuddy.app"],
        "workbuddy-ai" => &["WorkBuddy AI.app"],
        "qoder" => &["Qoder CN.app"],
        "trae" => &["Trae CN.app"],
        "trae-intl" => &["Trae.app"],
        "doubaowork" => &["DoubaoWork.app"],
        "zcode" => &["ZCode.app"],
        "kimi" => &["Kimi Code.app"],
        "qwen" => &["Qwen Code Desktop.app"],
        "deepseek-harness" => &["DeepSeek Harness.app"],
        "bosagent" => &["BosAgent-AI智能助手.app", "BosAgent.app"],
        "t3code" => &[
            "T3 Code.app",
            "T3 Code (Alpha).app",
            "T3 Code (Beta).app",
            "T3 Code (Nightly).app",
        ],
        _ => &[],
    }
}

pub fn agent_cli_tool(app: &str) -> Option<&str> {
    match app {
        "claude" | "gemini" | "workbuddy" | "kimi" | "qwen" | "opencode" | "pi" | "openclaw"
        | "hermes" | "omp" => Some(app),
        "grokbuild" => Some("grok"),
        "deepseek-harness" => Some("dsh"),
        "t3code" => Some("t3"),
        "qoder" => Some("qoderclicn"),
        _ => None,
    }
}

/// Conversation History still probes the standalone `codex` CLI executable even
/// though the Tools/Agent directory and startup checks require Codex Desktop.
pub fn history_cli_tool(app: &str) -> Option<&str> {
    if app == "codex" {
        Some("codex")
    } else {
        agent_cli_tool(app)
    }
}

pub fn agent_installed_in(app: &str, desktop_roots: &[PathBuf], cli_dirs: &[PathBuf]) -> bool {
    if desktop_apps::find_in(app, desktop_roots).is_some() {
        return true;
    }
    let Some(tool) = agent_cli_tool(app) else {
        return false;
    };
    cli_dirs.iter().any(|dir| {
        tool_executable_candidates(tool, dir)
            .iter()
            .any(|path| path.is_file())
    })
}

#[cfg(target_os = "macos")]
pub fn find_agent_desktop_bundle(app: &str) -> Option<PathBuf> {
    desktop_apps::find(app)
}

#[cfg(target_os = "macos")]
pub fn installed_hermes_desktop_identity() -> Option<String> {
    let bundle = desktop_apps::find("hermes")?;
    desktop_apps::field(&bundle, "CFBundleIdentifier")
}

#[cfg(target_os = "macos")]
pub fn installed_bosagent_identity() -> Option<String> {
    desktop_apps::bosagent_bundle_id(&desktop_apps::find("bosagent")?)
}

#[cfg(windows)]
pub fn installed_bosagent_identity() -> Option<String> {
    installed_bosagent_executable()?
        .file_name()?
        .to_str()
        .map(str::to_owned)
}

#[cfg(windows)]
pub fn installed_bosagent_executable() -> Option<PathBuf> {
    desktop_apps::windows::bosagent_executable(&desktop_apps::windows::snapshot())
}

#[cfg(target_os = "windows")]
pub fn windows_zcode_version() -> Option<String> {
    desktop_apps::windows::detect("zcode", &desktop_apps::windows::snapshot())?.version
}

#[cfg(target_os = "windows")]
pub fn is_windows_desktop_installed(app: &str) -> bool {
    desktop_apps::windows::detect(app, &desktop_apps::windows::snapshot()).is_some()
}

#[cfg(target_os = "windows")]
pub fn registered_windows_desktop_executables(app: &str) -> Vec<String> {
    desktop_apps::windows::registered_executables(app, &desktop_apps::windows::snapshot())
        .into_iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect()
}

pub fn qoder_config_dir_installed(dir: &Path) -> bool {
    if [
        ".qoder-app-status.json",
        ".qoder-app-canary-status.json",
        ".qoder-app-dev-status.json",
    ]
    .iter()
    .any(|name| dir.join(name).is_file())
    {
        return true;
    }
    let Ok(bytes) = std::fs::read(dir.join("settings.json")) else {
        return false;
    };
    let Ok(serde_json::Value::Object(map)) = serde_json::from_slice(&bytes) else {
        return false;
    };
    !map.is_empty() && map.keys().any(|key| key != "enabledPlugins")
}

pub fn zcode_config_installed(
    home: &Path,
    env: &dyn Fn(&str) -> Option<std::ffi::OsString>,
) -> bool {
    if env("CC_SWITCH_TEST_HOME").is_none() {
        if let Some(file) = env("ZCODE_PERSONAL_PROVIDER_CONFIG_FILE")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
        {
            if file.is_file() {
                return true;
            }
        }
    }

    let mut home_candidates = vec![home.to_path_buf()];
    let allow_home_env = cfg!(windows)
        || env("USERPROFILE")
            .filter(|v| !v.is_empty())
            .is_some_and(|up| Path::new(&up) == home);
    if allow_home_env {
        if let Some(env_home) = env("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
        {
            if !home_candidates.contains(&env_home) {
                home_candidates.push(env_home);
            }
        }
    }

    for zh in home_candidates {
        let mut data_roots = vec![zh.clone()];
        if let Ok(bytes) = std::fs::read(zh.join(".zcode/v2/setting.json")) {
            if let Ok(serde_json::Value::Object(map)) = serde_json::from_slice(&bytes) {
                if let Some(custom) = map
                    .get("dataBaseDir")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
                    .filter(|path| path.is_absolute())
                {
                    if !data_roots.contains(&custom) {
                        data_roots.push(custom);
                    }
                }
            }
        }
        for root in data_roots {
            if root.join(".zcode/v2/provider_config.json").is_file()
                || root.join(".zcode/v2/config.json").is_file()
            {
                return true;
            }
        }
    }

    false
}

/// Sign-in files are not installation evidence: an agent can leave a login behind
/// after its CLI or desktop app is removed. Only configuration files count.
pub fn cli_config_installed_with_env(
    app: &str,
    home: &Path,
    env: &dyn Fn(&str) -> Option<std::ffi::OsString>,
) -> bool {
    let env_dir = |var: &str| env(var).filter(|v| !v.is_empty()).map(PathBuf::from);
    let candidates: Vec<PathBuf> = match app {
        "claude" => {
            let mut paths = vec![
                home.join(".claude/settings.json"),
                home.join(".claude.json"),
            ];
            if let Some(dir) = env_dir("CLAUDE_CONFIG_DIR") {
                paths.insert(0, dir.join("settings.json"));
            }
            paths
        }
        "gemini" => vec![
            home.join(".gemini/settings.json"),
            home.join(".gemini/.env"),
        ],
        "opencode" => {
            let mut paths = vec![
                home.join(".config/opencode/opencode.json"),
                home.join(".config/opencode/opencode.jsonc"),
            ];
            if let Some(dir) = env_dir("OPENCODE_CONFIG_DIR") {
                paths.insert(0, dir.join("opencode.jsonc"));
                paths.insert(0, dir.join("opencode.json"));
            }
            paths
        }
        "pi" => {
            let mut paths = vec![home.join(".pi/agent/settings.json")];
            if let Some(dir) = env_dir("PI_CODING_AGENT_DIR") {
                paths.insert(0, dir.join("settings.json"));
            }
            paths
        }
        "openclaw" => vec![home.join(".openclaw/openclaw.json")],
        // Hermes Desktop preserves its CLI-compatible data when uninstalled.
        // Presence must come from the Desktop or a remaining standalone CLI.
        "hermes" => return false,
        "kimi" => {
            let mut paths = Vec::new();
            if let Some(dir) = env_dir("KIMI_CODE_HOME") {
                paths.push(dir.join("config.toml"));
            }
            paths.push(home.join(".kimi-code/config.toml"));
            if let Some(dir) = env_dir("KIMI_SHARE_DIR") {
                paths.push(dir.join("config.toml"));
            }
            paths.push(home.join(".kimi/config.toml"));
            paths
        }
        "qwen" => {
            let mut paths = Vec::new();
            if let Some(dir) = env_dir("QWEN_HOME") {
                paths.push(dir.join("settings.json"));
            }
            paths.push(home.join(".qwen/settings.json"));
            paths
        }
        "qoder" => {
            let mut dirs = Vec::new();
            if let Some(dir) = env_dir("QODERCN_CONFIG_DIR") {
                dirs.push(dir);
            }
            dirs.push(home.join(".qoder-cn"));
            return dirs.into_iter().any(|dir| qoder_config_dir_installed(&dir));
        }
        "zcode" => return zcode_config_installed(home, env),
        "grokbuild" => {
            let mut paths = vec![home.join(".grok/config.toml")];
            if let Some(dir) = env_dir("GROK_HOME") {
                paths.insert(0, dir.join("config.toml"));
            }
            paths
        }
        _ => return false,
    };
    candidates.into_iter().any(|path| path.is_file())
}

pub fn cli_config_installed_in(app: &str, home: &Path) -> bool {
    cli_config_installed_with_env(app, home, &|var| std::env::var_os(var))
}

pub fn is_agent_installed(app: &str) -> bool {
    #[cfg(target_os = "windows")]
    if desktop_apps::windows::supported(app)
        && desktop_apps::windows::detect(app, &desktop_apps::windows::snapshot()).is_some()
    {
        return true;
    }
    desktop_apps::find(app).is_some()
        || agent_cli_tool(app)
            .is_some_and(|tool| agent_installed_in(app, &[], &build_tool_search_paths(tool)))
        || dirs::home_dir().is_some_and(|home| cli_config_installed_in(app, &home))
}

pub fn history_cli_installed(tool: &str, dirs: &[PathBuf]) -> bool {
    dirs.iter()
        .flat_map(|dir| tool_executable_candidates(tool, dir))
        .any(|candidate| is_executable_file(&candidate))
}
