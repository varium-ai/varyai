//! Codex Desktop addresses local, indexed threads by UUID in its own profile.
use super::*;

fn indexed_thread(agent: Agent, root: &Path, id: &str, desktop_home: &Path) -> bool {
    agent == Agent::Codex
        && canonical_id(id)
        && desktop_home.canonicalize().is_ok_and(|p| p == root)
        && matches!(publish::thread_state(root, id), Ok(Some(_)))
}

pub(super) fn available(agent: Agent, root: &Path, id: &str) -> bool {
    dirs::home_dir().is_some_and(|home| indexed_thread(agent, root, id, &home.join(".codex")))
        && registered()
}

#[cfg(target_os = "macos")]
fn registered() -> bool {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::NSString;
    NSWorkspace::sharedWorkspace()
        .URLForApplicationWithBundleIdentifier(&NSString::from_str("com.openai.codex"))
        .is_some()
}

#[cfg(windows)]
fn registered() -> bool {
    use windows_sys::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_IS_PROTOCOL, ASSOCSTR_PROGID};
    let mut length = 0;
    // A registered protocol returns the required output buffer size, including for MSIX apps.
    unsafe {
        AssocQueryStringW(
            ASSOCF_IS_PROTOCOL,
            ASSOCSTR_PROGID,
            windows_sys::w!("codex"),
            std::ptr::null(),
            std::ptr::null_mut(),
            &mut length,
        );
    }
    length > 1
}

#[cfg(target_os = "linux")]
fn registered() -> bool {
    std::process::Command::new("xdg-mime")
        .args(["query", "default", "x-scheme-handler/codex"])
        .output()
        .is_ok_and(|out| out.status.success() && !out.stdout.trim_ascii().is_empty())
}

pub(super) fn open(id: &str) -> Result<()> {
    if !canonical_id(id) {
        return Err(STALE);
    }
    let url = format!("codex://threads/{id}");
    #[cfg(target_os = "macos")]
    let opened = varyai_backend::session_manager::terminal::dispatch::status(
        std::process::Command::new("/usr/bin/open").args(["-b", "com.openai.codex", &url]),
    )
    .is_ok_and(|s| s.success());
    #[cfg(not(target_os = "macos"))]
    let opened = tauri_plugin_opener::open_url(&url, None::<&str>).is_ok();
    opened
        .then_some(())
        .ok_or("sessionHistory.originalUnavailable")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_requires_the_indexed_id_in_the_desktop_home() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().canonicalize().unwrap();
        let other = tempfile::tempdir().unwrap();
        let id = Uuid::new_v4().to_string();
        let db = rusqlite::Connection::open(
            root.join(varyai_backend::codex_state_db::CODEX_STATE_DB_FILENAME),
        )
        .unwrap();
        db.execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY, model_provider TEXT)")
            .unwrap();
        assert!(!indexed_thread(Agent::Codex, &root, &id, &root));
        db.execute("INSERT INTO threads VALUES (?1,'fixture')", [&id])
            .unwrap();
        assert!(indexed_thread(Agent::Codex, &root, &id, &root));
        assert!(!indexed_thread(Agent::Codex, &root, &id, other.path()));
        assert!(!indexed_thread(Agent::Claude, &root, &id, &root));
        assert!(open("invalid/path").is_err());
    }
}
