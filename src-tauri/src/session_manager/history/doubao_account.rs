//! Explicit account reads use the official CLI and its signed-in account.
use super::*;
use serde::Deserialize;
use std::process::Stdio;
use tokio::{io::AsyncReadExt, process::Command};

const ACCOUNT_ERROR: &str = "sessionHistory.doubaoAccountUnavailable";

async fn json_output(exe: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let mut child = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| ACCOUNT_ERROR)?;
    let pipe = child.stdout.take().ok_or(ACCOUNT_ERROR)?;
    let mut bytes = Vec::new();
    pipe.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| ACCOUNT_ERROR)?;
    if bytes.len() > MAX_BYTES {
        return Err("sessionHistory.limit");
    }
    if !child.wait().await.map_err(|_| ACCOUNT_ERROR)?.success() {
        return Err(ACCOUNT_ERROR);
    }
    Ok(bytes)
}

#[derive(Deserialize)]
struct AccountList {
    ok: bool,
    result: List,
}
#[derive(Deserialize)]
struct List {
    sessions: Vec<Session>,
}
#[derive(Deserialize)]
struct Session {
    session_id: String,
}

#[derive(Deserialize)]
struct Pair {
    query: String,
    response: String,
}

fn messages(bytes: &[u8]) -> Result<Vec<Message>> {
    let pairs: Vec<Pair> = serde_json::from_slice(bytes).map_err(|_| ACCOUNT_ERROR)?;
    if pairs.len() > 60_000 {
        return Err("sessionHistory.limit");
    }
    let mut messages = Vec::new();
    for pair in pairs {
        for (role, text) in [("user", pair.query), ("assistant", pair.response)] {
            if !text.trim().is_empty() {
                messages.push(Message {
                    role: role.into(),
                    text,
                    images: 0,
                });
            }
        }
    }
    if messages.is_empty() {
        Err("sessionHistory.noReadableMessages")
    } else {
        Ok(messages)
    }
}

async fn export(exe: &Path, id: &str) -> Result<Vec<Message>> {
    let list: AccountList =
        serde_json::from_slice(&json_output(exe, &["--list", "--all", "--json"]).await?)
            .map_err(|_| ACCOUNT_ERROR)?;
    if !list.ok || !list.result.sessions.iter().any(|s| s.session_id == id) {
        return Err(ACCOUNT_ERROR);
    }
    messages(&json_output(exe, &["--export", id]).await?)
}

pub(crate) async fn read(reference: Reference) -> Result<Vec<Message>> {
    if reference.agent != Agent::DoubaoWork {
        return Err(STALE);
    }
    let (grant, id, exe) = tauri::async_runtime::spawn_blocking(move || -> Result<_> {
        let grant = Grant::acquire(Agent::DoubaoWork)?;
        let file = locate(&store(&grant.root)?, &grant.root, &reference)?;
        if file.id.is_empty() || file.id.len() > 32 || !file.id.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(STALE);
        }
        grant.finish(|| trash::ensure_visible(&grant, &file.id))?;
        let exe = crate::commands::session_cli("doubao").map_err(|_| ACCOUNT_ERROR)?;
        Ok((grant, file.id, exe))
    })
    .await
    .map_err(|_| FAILED)??;
    let result = tokio::time::timeout(std::time::Duration::from_secs(30), export(&exe, &id))
        .await
        .map_err(|_| ACCOUNT_ERROR)??;
    grant.finish(|| {
        trash::ensure_visible(&grant, &id)?;
        Ok(result)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[tokio::test]
    async fn doubao_only_exports_ids_present_in_the_signed_in_account() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path().join("doubao");
        std::fs::write(
            &cli,
            r#"#!/bin/sh
case "$*" in
    "--list --all --json") echo '{"ok":true,"result":{"sessions":[{"session_id":"123"}]}}' ;;
    "--export 123") echo '[{"query":"Fixture","response":"Answer"}]' ;;
    "--export "*) touch "$0.unexpected"; exit 1 ;;
    *) exit 1 ;;
esac
"#,
        )
        .unwrap();
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(export(&cli, "123").await.unwrap()[1].text, "Answer");
        assert!(export(&cli, "234").await.is_err());
        assert!(!dir.path().join("doubao.unexpected").exists());
    }
    #[test]
    fn doubao_export_preserves_questions_and_visible_replies() {
        let rows=messages(br#"[{"query":"Suggested prompt","response":"First answer"},{"query":"Follow-up","response":""}]"#).unwrap();
        assert_eq!(
            rows.iter()
                .map(|m| (m.role.as_str(), m.text.as_str()))
                .collect::<Vec<_>>(),
            [
                ("user", "Suggested prompt"),
                ("assistant", "First answer"),
                ("user", "Follow-up")
            ]
        );
        assert!(messages(br#"[{"title":"Only a title"}]"#).is_err());
        assert!(messages(b"[]").is_err());
    }
}
