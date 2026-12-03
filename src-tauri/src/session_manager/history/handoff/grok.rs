//! Grok Build stores the model transcript and the UI update stream separately.
use super::super::{canonical_id, shell, Result, Turn, FAILED, MAX_BYTES, UNSUPPORTED};
use super::pi::{
    child, command, create_directory, image_parts, line, new_file, sessions_root, timestamp,
};
use cap_std::fs::Dir;
use chrono::{DateTime, SecondsFormat, Utc};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::{json, Value};
use std::{
    io::Write,
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[cfg(unix)]
fn publish(root: &Dir, stage: &str, project: &Dir, id: &str) -> Result<()> {
    use std::{ffi::CString, os::fd::AsRawFd};
    let from = CString::new(stage).map_err(|_| FAILED)?;
    let to = CString::new(id).map_err(|_| FAILED)?;
    // Both names are generated single components relative to pinned dirs.
    // Plain renameat would overwrite an existing empty session directory.
    #[cfg(target_os = "macos")]
    let status = unsafe {
        libc::renameatx_np(
            root.as_raw_fd(),
            from.as_ptr(),
            project.as_raw_fd(),
            to.as_ptr(),
            libc::RENAME_EXCL,
        )
    };
    #[cfg(target_os = "linux")]
    let status = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            root.as_raw_fd(),
            from.as_ptr(),
            project.as_raw_fd(),
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(FAILED)
    }
}

#[cfg(windows)]
fn publish(root: &Dir, stage: &str, project: &Dir, id: &str) -> Result<()> {
    use cap_std::fs::{OpenOptions, OpenOptionsExt};
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{
            FileRenameInfo, SetFileInformationByHandle, DELETE, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_READ_ATTRIBUTES,
        },
    };
    // FILE_RENAME_INFO's trailing UTF-16 FileName has variable length.
    // Here the validated UUID always occupies exactly 36 code units.
    #[repr(C)]
    struct Rename {
        replace: u32,
        root: HANDLE,
        bytes: u32,
        name: [u16; 36],
    }
    let name: [u16; 36] = id
        .encode_utf16()
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| FAILED)?;
    let rename = Rename {
        replace: 0,
        root: project.as_raw_handle(),
        bytes: 72,
        name,
    };
    let source = root
        .open_with(
            stage,
            OpenOptions::new()
                .read(true)
                .access_mode(DELETE | FILE_READ_ATTRIBUTES)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS),
        )
        .map_err(|_| FAILED)?;
    // Resolve the target name against the pinned project handle. A zero
    // ReplaceIfExists makes a racing file or empty directory a collision.
    let result = unsafe {
        SetFileInformationByHandle(
            source.as_raw_handle(),
            FileRenameInfo,
            std::ptr::from_ref(&rename).cast(),
            std::mem::size_of_val(&rename) as u32,
        )
    };
    if result != 0 {
        Ok(())
    } else {
        Err(FAILED)
    }
}

pub(super) fn write(
    root: &Path,
    cwd: &str,
    title: &str,
    turns: &[Turn],
    id: &str,
) -> Result<PathBuf> {
    if !canonical_id(id) || turns.is_empty() || cwd.is_empty() {
        return Err(UNSUPPORTED);
    }
    let now = Utc::now();
    let mut chat = Vec::new();
    let mut updates = Vec::new();
    let mut messages = 0;
    let mut events = 0;
    let mut prompt = 0;
    let mut record = |v| {
        messages += 1;
        line(&mut chat, v)
    };
    let mut event = |at: DateTime<Utc>, update: Value| {
        events += 1;
        line(
            &mut updates,
            json!({"method":"session/update","timestamp":at.timestamp(),"params":{"sessionId":id,
            "update":update,"_meta":{"eventId":format!("{id}-{events}"),"agentTimestampMs":at.timestamp_millis()}}}),
        )
    };
    for item in shell::ordered(turns) {
        match item {
            shell::Item::Message(t) => {
                let at = timestamp(&t.at, now);
                if t.text.is_empty() && t.images.is_empty() {
                    continue;
                }
                match t.role.as_str() {
                    "user" => {
                        let mut parts = vec![
                            json!({"type":"text","text":format!("<user_query>\n{}\n</user_query>",t.text)}),
                        ];
                        let mut chunk = |content| {
                            event(
                                at,
                                json!({"sessionUpdate":"user_message_chunk","content":content,"_meta":{"promptIndex":prompt}}),
                            )
                        };
                        if !t.text.is_empty() {
                            chunk(json!({"type":"text","text":t.text}))?;
                        }
                        for url in &t.images {
                            let (mime, data) = image_parts(url)?;
                            parts.push(json!({"type":"image","url":url}));
                            chunk(json!({"type":"image","mimeType":mime,"data":data}))?;
                        }
                        record(json!({"type":"user","content":parts,"prompt_index":prompt}))?;
                        prompt += 1;
                    }
                    "assistant" if t.images.is_empty() => {
                        record(json!({"type":"assistant","content":t.text}))?;
                        event(
                            at,
                            json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":t.text}}),
                        )?;
                    }
                    _ => return Err(UNSUPPORTED),
                }
            }
            shell::Item::Shell(pair) => {
                let at = timestamp(pair.at, now);
                let call = format!("call_{}", Uuid::new_v4().simple());
                let tool = "run_terminal_command";
                let args =
                    json!({"command":command(cwd,&pair),"description":"Carried shell command"});
                record(
                    json!({"type":"assistant","content":"","tool_calls":[{"id":call,"name":tool,"arguments":args.to_string()}]}),
                )?;
                event(
                    at,
                    json!({"sessionUpdate":"tool_call","toolCallId":call,"title":tool,"rawInput":args,
                    "_meta":{"x.ai/tool":{"version":1,"name":tool,"kind":"execute","namespace":"grok_build","label":"Run Command","read_only":false}}}),
                )?;
                record(json!({"type":"tool_result","tool_call_id":call,"content":pair.text}))?;
                event(
                    timestamp(pair.finished, at),
                    json!({"sessionUpdate":"tool_call_update","toolCallId":call,
                    "status":if pair.failed {"failed"} else {"completed"},
                    "content":[{"type":"content","content":{"type":"text","text":pair.text}}]}),
                )?;
            }
        }
    }
    if messages == 0 || chat.len() + updates.len() > MAX_BYTES {
        return Err(UNSUPPORTED);
    }
    let title = title.trim();
    let title = if title.is_empty() {
        "Carried over"
    } else {
        title
    };
    let first = timestamp(&turns[0].at, now).to_rfc3339_opts(SecondsFormat::Micros, true);
    let now = now.to_rfc3339_opts(SecondsFormat::Micros, true);
    // models.default selects the Grok profile. Its model field may name a
    // different wire model. Grok Build 1.0.88 requires a real catalog ID
    // on resume, including for the built-in grok-build route.
    let config = super::pi::read_setting(root.parent().ok_or(FAILED)?, "config.toml")?
        .unwrap_or_default()
        .parse::<toml::Table>()
        .map_err(|_| UNSUPPORTED)?;
    let model = match config.get("models").and_then(|v| v.get("default")) {
        Some(v) => v
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(UNSUPPORTED)?,
        None => "grok-build",
    };
    let mut summary = Vec::new();
    line(
        &mut summary,
        json!({"info":{"id":id,"cwd":cwd},"session_summary":title,"generated_title":title,
        "created_at":first,"updated_at":now,"last_active_at":now,"num_messages":events,"num_chat_messages":messages,
        "chat_format_version":1,"current_model_id":model}),
    )?;
    const ESCAPE: &percent_encoding::AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    let slug = utf8_percent_encode(cwd, ESCAPE).to_string();
    let root = sessions_root(root)?;
    let project = child(&root, Path::new(&slug))?;
    // A staging directory directly under sessions/ is outside Grok's
    // <project>/<uuid> lookup. Publish all three files with a single rename.
    let stage = format!(".vary-{}.tmp", Uuid::new_v4());
    create_directory(&root, Path::new(&stage)).map_err(|_| FAILED)?;
    let result = (|| {
        let dir = child(&root, Path::new(&stage))?;
        for (name, data) in [
            ("chat_history.jsonl", chat),
            ("updates.jsonl", updates),
            ("summary.json", summary),
        ] {
            let mut f = new_file(&dir, name)?;
            f.write_all(&data)
                .and_then(|_| f.sync_all())
                .map_err(|_| FAILED)?;
        }
        drop(dir);
        publish(&root, &stage, &project, id)
    })();
    if result.is_err() {
        let _ = root.remove_dir_all(&stage);
    }
    result?;
    Ok(PathBuf::from(slug).join(id).join("updates.jsonl"))
}
#[cfg(test)]
mod tests {
    use super::super::{
        pi::tests::{fixture, lines, IMAGE},
        Agent,
    };
    use super::*;
    use std::fs;

    #[test]
    fn both_sources_have_matching_grok_chat_updates_and_summary() {
        for agent in [Agent::Codex, Agent::Claude] {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path().canonicalize().unwrap().join("sessions");
            fs::write(root.parent().unwrap().join("config.toml"), "[models]\ndefault='fixture-profile'\n[model.fixture-profile]\nmodel='wire-model'\n").unwrap();
            let cwd = "/a b/界~";
            let id = Uuid::now_v7().to_string();
            let turns = fixture(agent, cwd);
            let path = write(&root, cwd, "fixture title", &turns, &id).unwrap();
            assert_eq!(
                path,
                Path::new("%2Fa%20b%2F%E7%95%8C~")
                    .join(&id)
                    .join("updates.jsonl")
            );
            let dir = root.join(path.parent().unwrap());
            let summary: Value =
                serde_json::from_slice(&fs::read(dir.join("summary.json")).unwrap()).unwrap();
            let chat = lines(&dir.join("chat_history.jsonl"));
            let events = lines(&dir.join("updates.jsonl"));
            assert_eq!(summary["info"], json!({"id":id,"cwd":cwd}));
            assert_eq!(summary["generated_title"], "fixture title");
            assert_eq!(summary["current_model_id"], "fixture-profile");
            assert_eq!(summary["num_chat_messages"], chat.len());
            assert_eq!(summary["num_messages"], events.len());
            assert_eq!(chat.len(), 4);
            assert_eq!(chat[0]["prompt_index"], 0);
            assert_eq!(
                chat[0]["content"][0]["text"],
                "<user_query>\nfixture question\n</user_query>"
            );
            assert_eq!(
                chat[0]["content"][1]["url"],
                format!("data:image/png;base64,{IMAGE}")
            );
            let call = &chat[1]["tool_calls"][0];
            assert_eq!(call["name"], "run_terminal_command");
            let args: Value = serde_json::from_str(call["arguments"].as_str().unwrap()).unwrap();
            assert_eq!(args["command"], "printf fixture");
            assert_eq!(chat[2]["type"], "tool_result");
            assert_eq!(chat[2]["tool_call_id"], call["id"]);
            assert_eq!(chat[2]["content"], "fixture output");
            assert_eq!(chat[3]["content"], "fixture answer");
            let updates: Vec<_> = events.iter().map(|r| &r["params"]["update"]).collect();
            assert_eq!(updates.len(), 5);
            assert_eq!(updates[1]["content"]["data"], IMAGE);
            assert_eq!(updates[2]["toolCallId"], call["id"]);
            assert_eq!(updates[2]["rawInput"], args);
            assert_eq!(updates[3]["toolCallId"], call["id"]);
            assert_eq!(updates[3]["status"], "failed");
            assert_eq!(
                updates[3]["content"][0]["content"]["text"],
                "fixture output"
            );
            assert_eq!(
                events[3]["params"]["_meta"]["agentTimestampMs"],
                1796042098123_i64
            );
            assert!(write(&root, cwd, "changed", &turns, &id).is_err());
            assert_eq!(lines(&dir.join("chat_history.jsonl")), chat);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                for (path, mode) in [
                    (dir.clone(), 0o700),
                    (dir.join("summary.json"), 0o600),
                    (dir.join("updates.jsonl"), 0o600),
                    (dir.join("chat_history.jsonl"), 0o600),
                ] {
                    assert_eq!(
                        fs::metadata(path).unwrap().permissions().mode() & 0o777,
                        mode
                    );
                }
            }
        }
    }

    #[test]
    fn racing_writers_publish_once_and_preserve_an_empty_collision() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap().join("sessions");
        let id = Uuid::now_v7().to_string();
        let turns = [Turn::text("user", "fixture question", "")];
        let run = || write(&root, "/fixture", "title", &turns, &id);
        let dest = root.join("%2Ffixture").join(&id);
        fs::create_dir_all(&dest).unwrap();
        assert!(run().is_err());
        assert_eq!(dest.read_dir().unwrap().count(), 0);
        fs::remove_dir(&dest).unwrap();
        let wins = std::thread::scope(|s| {
            let jobs: Vec<_> = (0..6).map(|_| s.spawn(run)).collect();
            jobs.into_iter()
                .map(|j| j.join().unwrap())
                .filter(Result::is_ok)
                .count()
        });
        assert_eq!(wins, 1);
        assert_eq!(
            lines(&dest.join("summary.json"))[0]["current_model_id"],
            "grok-build"
        );
        assert_eq!(dest.read_dir().unwrap().count(), 3);
        assert_eq!(root.read_dir().unwrap().count(), 1);
    }

    #[test]
    #[ignore = "requires installed Grok Build in VARY_TEST_GROK"]
    fn installed_grok_exports_both_sources_offline() {
        use super::super::pi::tests::isolated_cli;
        for source in [Agent::Codex, Agent::Claude] {
            let tmp = tempfile::tempdir().unwrap();
            let home = tmp.path().canonicalize().unwrap();
            let cwd = home.join("project");
            fs::create_dir(&cwd).unwrap();
            let root = home.join(".grok/sessions");
            let id = Uuid::now_v7().to_string();
            let turns = fixture(source, cwd.to_str().unwrap());
            write(&root, cwd.to_str().unwrap(), "Fixture title", &turns, &id).unwrap();
            let out = isolated_cli("VARY_TEST_GROK", &home, &cwd)
                .args(["export", &id])
                .output()
                .unwrap();
            assert!(out.status.success(), "Grok export exited {}", out.status);
            let markdown = String::from_utf8(out.stdout).unwrap();
            for text in ["fixture question", "printf fixture", "fixture answer"] {
                assert!(markdown.contains(text), "missing exported fixture message");
            }
        }
    }
}
