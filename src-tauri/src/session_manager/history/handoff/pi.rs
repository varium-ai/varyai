//! Pi v3 JSONL and oh-my-pi's fixed-width title prefix.
use super::super::{canonical_id, shell, Result, Turn, FAILED, MAX_BYTES, UNSUPPORTED};
use crate::pi_config::PiNativeDefaults;
use cap_std::fs::{Dir, File, OpenOptions};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{json, Value};
use std::{
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};
use uuid::Uuid;

pub(super) fn timestamp(at: &str, fallback: DateTime<Utc>) -> DateTime<Utc> {
    at.parse().unwrap_or(fallback)
}

pub(super) fn command(cwd: &str, pair: &shell::Completed<'_>) -> String {
    if pair.workdir.is_empty() || pair.workdir == cwd {
        pair.command.into()
    } else {
        let dir = crate::session_manager::terminal::shell_escape(pair.workdir);
        format!("cd {dir} && {}", pair.command)
    }
}

pub(super) fn image_parts(url: &str) -> Result<(&str, &str)> {
    url.strip_prefix("data:")
        .and_then(|s| s.split_once(";base64,"))
        .filter(|(mime, data)| mime.starts_with("image/") && !data.is_empty())
        .ok_or(UNSUPPORTED)
}

pub(super) fn line(bytes: &mut Vec<u8>, value: Value) -> Result<()> {
    serde_json::to_writer(&mut *bytes, &value).map_err(|_| FAILED)?;
    bytes.push(b'\n');
    if bytes.len() > MAX_BYTES {
        return Err(UNSUPPORTED);
    }
    Ok(())
}

pub(super) fn create_directory(parent: &Dir, name: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use cap_std::fs::{DirBuilder, DirBuilderExt};
        parent.create_dir_with(name, DirBuilder::new().mode(0o700))?;
    }
    #[cfg(windows)]
    {
        use cap_std::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES, WRITE_DAC,
        };
        parent.create_dir(name)?;
        let handle = parent.open_with(
            name,
            OpenOptions::new()
                .read(true)
                .access_mode(WRITE_DAC | FILE_READ_ATTRIBUTES)
                .custom_flags(
                    FILE_FLAG_BACKUP_SEMANTICS
                        | windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT,
                ),
        )?;
        use cap_std::fs::MetadataExt;
        let meta = handle.metadata()?;
        if !meta.is_dir()
            || meta.file_attributes()
                & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
                != 0
        {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        protect(&handle)?;
    }
    Ok(())
}

#[cfg(windows)]
fn protect(file: &File) -> io::Result<()> {
    use std::{os::windows::io::AsRawHandle, ptr};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            SetKernelObjectSecurity, DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
        },
    };
    #[link(name = "advapi32")]
    extern "system" {
        fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text: *const u16,
            revision: u32,
            descriptor: *mut *mut std::ffi::c_void,
            size: *mut u32,
        ) -> i32;
    }
    // OW is OWNER RIGHTS. Protect the DACL from a shared custom session
    // directory's inherited ACEs before writing any transcript bytes.
    let sddl: Vec<u16> = "D:P(A;OICI;FA;;;OW)\0".encode_utf16().collect();
    let mut descriptor = ptr::null_mut();
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1,
            &mut descriptor,
            ptr::null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let ok = SetKernelObjectSecurity(
            file.as_raw_handle(),
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            descriptor,
        );
        let result = if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        };
        LocalFree(descriptor);
        result
    }
}

pub(super) fn new_file(dir: &Dir, name: &str) -> Result<File> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    cap_std::fs::OpenOptionsExt::mode(&mut options, 0o600);
    #[cfg(windows)]
    {
        use cap_std::fs::OpenOptionsExt;
        use windows_sys::Win32::{
            Foundation::GENERIC_WRITE,
            Storage::FileSystem::{FILE_READ_ATTRIBUTES, WRITE_DAC},
        };
        options
            .share_mode(0)
            .access_mode(GENERIC_WRITE | WRITE_DAC | FILE_READ_ATTRIBUTES);
    }
    let file = dir.open_with(name, &options).map_err(|_| FAILED)?;
    #[cfg(windows)]
    if protect(&file).is_err() {
        drop(file);
        let _ = dir.remove_file(name);
        return Err(FAILED);
    }
    Ok(file)
}

pub(super) fn child(parent: &Dir, name: &Path) -> Result<Dir> {
    if name.file_name() != Some(name.as_os_str()) {
        return Err(FAILED);
    }
    if parent
        .symlink_metadata(name)
        .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
    {
        match create_directory(parent, name) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            Err(_) => return Err(FAILED),
        }
    }
    let dir = parent.open_dir(name).map_err(|_| FAILED)?;
    let meta = parent.symlink_metadata(name).map_err(|_| FAILED)?;
    if !meta.is_dir() {
        return Err(FAILED);
    }
    #[cfg(unix)]
    {
        use cap_std::fs::MetadataExt;
        let opened = dir.dir_metadata().map_err(|_| FAILED)?;
        if (meta.dev(), meta.ino()) != (opened.dev(), opened.ino()) {
            return Err(FAILED);
        }
    }
    #[cfg(windows)]
    {
        use cap_std::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(FAILED);
        }
    }
    Ok(dir)
}

// Location supplies the canonical local root, including any missing trailing
// directories. Pin each component before creating descendants.
pub(super) fn sessions_root(root: &Path) -> Result<Dir> {
    if !root.is_absolute() {
        return Err(FAILED);
    }
    let anchor = root.ancestors().last().ok_or(FAILED)?;
    let mut dir = super::super::store(anchor)?;
    for component in root.strip_prefix(anchor).map_err(|_| FAILED)?.components() {
        let Component::Normal(name) = component else {
            return Err(FAILED);
        };
        dir = child(&dir, Path::new(name))?;
    }
    Ok(dir)
}

fn project_slug(cwd: &str, omp: bool) -> String {
    let slug = |s: &str| s.replace(['/', '\\', ':'], "-");
    let canonical;
    let mut path = cwd;
    if omp {
        canonical = Path::new(cwd).canonicalize().unwrap_or_else(|_| cwd.into());
        let real = &canonical;
        let roots = [(Some(std::env::temp_dir()), "-tmp"), (dirs::home_dir(), "")];
        for (root, prefix) in roots {
            if let Some(base) = root.and_then(|r| r.canonicalize().ok()) {
                if let Ok(relative) = real.strip_prefix(base) {
                    if relative.as_os_str().is_empty() && !prefix.is_empty() {
                        return prefix.into();
                    }
                    return format!("{prefix}-{}", slug(&relative.to_string_lossy()));
                }
            }
        }
        if let Some(cwd) = real.to_str() {
            path = cwd;
            #[cfg(windows)]
            {
                path = path.strip_prefix(r"\\?\").unwrap_or(path);
            }
        }
    }
    format!(
        "--{}--",
        slug(path.strip_prefix(['/', '\\']).unwrap_or(path))
    )
}

fn title_slot(title: &str, stamp: &str) -> Result<Vec<u8>> {
    let mut value =
        json!({"type":"title","v":1,"title":"","source":"auto","updatedAt":stamp,"pad":""});
    // Start with at most 255 characters, then account for JSON escaping
    // and multibyte UTF-8 before filling the slot to exactly 256 bytes.
    let mut title: String = title.chars().take(255).collect();
    loop {
        value["title"] = json!(title);
        let size = value.to_string().len() + 1;
        if let Some(padding) = 256usize.checked_sub(size) {
            value["pad"] = json!(" ".repeat(padding));
            let mut bytes = Vec::new();
            line(&mut bytes, value)?;
            return Ok(bytes);
        }
        title.pop().ok_or(UNSUPPORTED)?;
    }
}

// Read only a bounded regular settings file beneath its owning directory.
pub(super) fn read_setting(root: &Path, path: &str) -> Result<Option<String>> {
    const LIMIT: u64 = 1024 * 1024;
    let dir = match Dir::open_ambient_dir(root, cap_std::ambient_authority()) {
        Ok(dir) => dir,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(FAILED),
    };
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    cap_std::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NONBLOCK);
    let file = match dir.open_with(path, &options) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(FAILED),
    };
    let meta = file.metadata().map_err(|_| FAILED)?;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err(UNSUPPORTED);
    }
    let mut text = String::new();
    file.take(LIMIT + 1)
        .read_to_string(&mut text)
        .map_err(|_| FAILED)?;
    if text.len() as u64 > LIMIT {
        return Err(UNSUPPORTED);
    }
    Ok(Some(text))
}

// The session root may be a flat custom directory unrelated to the agent
// settings. In that layout use Vary's configured Pi agent location.
fn model_choice(root: &Path, cwd: &str, flat: bool) -> Option<(String, String)> {
    let settings = |dir: &Path, path: &str| -> Option<PiNativeDefaults> {
        json5::from_str(&read_setting(dir, path).ok()??).ok()
    };
    let project = settings(Path::new(cwd), ".pi/settings.json").unwrap_or_default();
    let nonempty = |s: String| (!s.trim().is_empty()).then_some(s);
    let mut provider = project.default_provider.and_then(nonempty);
    let mut model = project.default_model.and_then(nonempty);
    if provider.is_none() || model.is_none() {
        let agent = if flat {
            crate::pi_config::read_pi_native_defaults().ok()
        } else {
            root.parent().and_then(|p| settings(p, "settings.json"))
        }?;
        provider = provider.or_else(|| agent.default_provider.and_then(nonempty));
        model = model.or_else(|| agent.default_model.and_then(nonempty));
    }
    Some((provider?, model?))
}

fn assistant(content: Vec<Value>, stop: &str) -> Value {
    json!({"role":"assistant","content":content,"api":"carried","provider":"carried","model":"<synthetic>",
        "usage":{"input":0,"output":0,"cacheRead":0,"cacheWrite":0,"totalTokens":0,
                 "cost":{"input":0,"output":0,"cacheRead":0,"cacheWrite":0,"total":0}},
        "stopReason":stop})
}

pub(super) fn write(
    root: &Path,
    cwd: &str,
    title: &str,
    turns: &[Turn],
    id: &str,
    omp: bool,
    flat: bool,
) -> Result<PathBuf> {
    if !canonical_id(id) || turns.is_empty() || cwd.is_empty() {
        return Err(UNSUPPORTED);
    }
    let now = Utc::now();
    let stamp = now.to_rfc3339_opts(SecondsFormat::Millis, true);
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut bytes = if omp {
        title_slot(&title, &stamp)?
    } else {
        Vec::new()
    };
    let mut header = json!({"type":"session","version":3,"id":id,"timestamp":stamp,"cwd":cwd});
    if omp && !title.is_empty() {
        header["title"] = json!(title);
        header["titleSource"] = json!("auto");
    }
    line(&mut bytes, header)?;
    let mut count = 0u32;
    let mut entry = |mut row: Value, at: DateTime<Utc>| {
        let parent = (count > 0).then(|| format!("{count:08x}"));
        count += 1;
        row["id"] = json!(format!("{count:08x}"));
        row["parentId"] = json!(parent);
        row["timestamp"] = json!(at.to_rfc3339_opts(SecondsFormat::Millis, true));
        if row["type"] == "message" {
            row["message"]["timestamp"] = json!(at.timestamp_millis());
        }
        line(&mut bytes, row)
    };
    for item in shell::ordered(turns) {
        match item {
            shell::Item::Message(turn) => {
                let mut content = Vec::new();
                if !turn.text.is_empty() {
                    content.push(json!({"type":"text","text":turn.text}));
                }
                for image in &turn.images {
                    let (mime, data) = image_parts(image)?;
                    content.push(json!({"type":"image","mimeType":mime,"data":data}));
                }
                if content.is_empty() {
                    continue;
                }
                let message = match turn.role.as_str() {
                    "user" => json!({"role":"user","content":content}),
                    "assistant" if turn.images.is_empty() => assistant(content, "stop"),
                    _ => return Err(UNSUPPORTED),
                };
                entry(
                    json!({"type":"message","message":message}),
                    timestamp(&turn.at, now),
                )?;
            }
            shell::Item::Shell(pair) => {
                let at = timestamp(pair.at, now);
                let call = format!("call_{}", Uuid::new_v4().simple());
                let command = command(cwd, &pair);
                let mut args = json!({"command":command});
                if omp {
                    args["description"] = json!("Carried shell command");
                }
                let block = json!({"type":"toolCall","id":call,"name":"bash","arguments":args});
                entry(
                    json!({"type":"message","message":assistant(vec![block],"toolUse")}),
                    at,
                )?;
                entry(
                    json!({"type":"message","message":{"role":"toolResult","toolCallId":call,"toolName":"bash","isError":pair.failed,
                    "content":[{"type":"text","text":pair.text}]}}),
                    timestamp(pair.finished, at),
                )?;
            }
        }
    }
    if !turns
        .iter()
        .any(|t| !t.text.is_empty() || !t.images.is_empty() || t.tool.is_some())
    {
        return Err(UNSUPPORTED);
    }
    if !omp {
        if !title.is_empty() {
            entry(json!({"type":"session_info","name":title}), now)?;
        }
        if let Some((provider, model)) = model_choice(root, cwd, flat) {
            entry(
                json!({"type":"model_change","provider":provider,"modelId":model}),
                now,
            )?;
        }
    }
    let root = sessions_root(root)?;
    let folder = if flat {
        PathBuf::new()
    } else {
        project_slug(cwd, omp).into()
    };
    let dir = if flat { root } else { child(&root, &folder)? };
    // The time component is stable for an ID, so even delayed concurrent
    // retries collide on the same file. Production supplies a UUIDv7.
    let file_time = Uuid::parse_str(id)
        .ok()
        .and_then(|u| u.get_timestamp())
        .and_then(|t| {
            let (secs, ns) = t.to_unix();
            DateTime::from_timestamp(i64::try_from(secs).ok()?, ns)
        })
        .unwrap_or(DateTime::UNIX_EPOCH);
    let name = format!("{}_{id}.jsonl", file_time.format("%Y-%m-%dT%H-%M-%S-%3fZ"));
    let tmp = format!(".vary-{}.tmp", Uuid::new_v4());
    let mut file = new_file(&dir, &tmp)?;
    let result = file.write_all(&bytes).and_then(|_| file.sync_all());
    drop(file);
    let result = result.and_then(|_| dir.hard_link(&tmp, &dir, &name));
    let _ = dir.remove_file(&tmp);
    result.map_err(|_| FAILED)?;
    Ok(folder.join(name))
}
#[cfg(test)]
pub(super) mod tests {
    use super::super::super::{native, Agent};
    use super::*;
    use std::fs;

    pub(in super::super) const IMAGE: &str = "iVBORw0KGgoAAAANSUhEUgAAAIAAAACACAIAAABMXPacAAAAxElEQVR42u3RMQ0AAAjAsPk3DTLgaDIFa1M6zAIAAAQAgAAAEAAAAgBAAAAIAAABACAAAAQAgAAAEAAAAgBAAAAIAAABACAAAAQAgAAAEAAAAgBAAAAIAAABACAAAAQAgAAAEAAAAgBAAAAIAAABAADAAgAABACAAAAQAAACAEAAAAgAAAEAIAAABACAAAAQAAACAEAAAAgAAAEAIAAABACAAAAQAAACAEAAAAgAAAEAIAAABACAAAAQAAACAEAAAAjAixYgaMOy89oM6gAAAABJRU5ErkJggg==";
    pub(in super::super) const AT: &str = "2026-11-30T12:34:56.789Z";
    pub(in super::super) const END: &str = "2026-11-30T12:34:58.123Z";

    pub(in super::super) fn fixture(agent: Agent, cwd: &str) -> Vec<Turn> {
        let id = Uuid::now_v7().to_string();
        let rows = match agent {
            Agent::Codex => vec![
                json!({"type":"session_meta","payload":{"id":id,"cwd":cwd}}),
                json!({"type":"response_item","timestamp":AT,"payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"fixture question"},{"type":"input_image","image_url":format!("data:image/png;base64,{IMAGE}")}]}}),
                json!({"type":"response_item","timestamp":AT,"payload":{"type":"function_call","call_id":"source","name":"exec_command","arguments":r#"{"cmd":"printf fixture"}"#}}),
                json!({"type":"response_item","timestamp":END,"payload":{"type":"function_call_output","call_id":"source","output":{"output":"fixture output","exit_code":1}}}),
                json!({"type":"response_item","timestamp":END,"payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"fixture answer"}]}}),
            ],
            Agent::Claude => {
                let blocks = [
                    (
                        "user",
                        json!([{"type":"text","text":"fixture question"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":IMAGE}}]),
                        AT,
                    ),
                    (
                        "assistant",
                        json!([{"type":"tool_use","id":"source","name":"Bash","input":{"command":"printf fixture"}}]),
                        AT,
                    ),
                    (
                        "user",
                        json!([{"type":"tool_result","tool_use_id":"source","content":"fixture output","is_error":true}]),
                        END,
                    ),
                    (
                        "assistant",
                        json!([{"type":"text","text":"fixture answer"}]),
                        END,
                    ),
                ];
                let mut parent = None;
                blocks.into_iter().map(|(role, content, at)| {
                    let key = Uuid::new_v4().to_string();
                    json!({"uuid":key,"parentUuid":parent.replace(key.clone()),"cwd":cwd,"sessionId":id,"timestamp":at,"type":role,"message":{"role":role,"content":content}})
                }).collect()
            }
            _ => panic!("unexpected source fixture"),
        };
        let bytes = rows
            .into_iter()
            .map(|r| format!("{r}\n"))
            .collect::<String>();
        let parsed = native::decode(agent, &id, bytes.as_bytes(), true).unwrap();
        assert!(parsed.complete);
        parsed.turns
    }

    pub(in super::super) fn lines(path: &Path) -> Vec<Value> {
        fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect()
    }

    #[test]
    fn both_sources_form_a_native_pi_and_omp_branch() {
        for agent in [Agent::Codex, Agent::Claude] {
            for (omp, flat) in [(false, false), (false, true), (true, false)] {
                let dir = tempfile::tempdir().unwrap();
                let root = dir.path().canonicalize().unwrap().join("sessions");
                let cwd = dir.path().join("project");
                fs::create_dir(&cwd).unwrap();
                let cwd = cwd.to_str().unwrap();
                let id = Uuid::now_v7().to_string();
                let title = "界🌱".repeat(80);
                fs::create_dir(Path::new(cwd).join(".pi")).unwrap();
                fs::write(
                    Path::new(cwd).join(".pi/settings.json"),
                    r#"{"defaultProvider":"project","defaultModel":"model"}"#,
                )
                .unwrap();
                let turns = fixture(agent, cwd);
                let rel = write(&root, cwd, &title, &turns, &id, omp, flat).unwrap();
                assert_eq!(rel.components().count(), if flat { 1 } else { 2 });
                assert!(rel.to_str().unwrap().ends_with(&format!("_{id}.jsonl")));
                let path = root.join(&rel);
                let raw = fs::read(&path).unwrap();
                assert!(raw.ends_with(b"\n"));
                let rows = lines(&path);
                if omp {
                    assert_eq!(raw.iter().position(|b| *b == b'\n'), Some(255));
                    assert_eq!(rows[0]["type"], "title");
                    assert!(title.starts_with(rows[0]["title"].as_str().unwrap()));
                    assert_eq!(rows[1]["title"], title);
                }
                let header = &rows[usize::from(omp)];
                assert_eq!(
                    (&header["id"], &header["cwd"], &header["version"]),
                    (&json!(id), &json!(cwd), &json!(3))
                );
                let mut parent = Value::Null;
                let mut ids = std::collections::HashSet::new();
                for row in &rows[usize::from(omp) + 1..] {
                    assert_eq!(row["parentId"], parent);
                    parent = row["id"].clone();
                    assert!(ids.insert(parent.as_str().unwrap().to_owned()));
                }
                if !omp {
                    let model = rows.last().unwrap();
                    assert_eq!(model["type"], "model_change");
                    assert_eq!(model["provider"], "project");
                    assert_eq!(model["modelId"], "model");
                }
                let messages: Vec<_> = rows.iter().filter_map(|r| r.get("message")).collect();
                assert_eq!(messages.len(), 4);
                assert_eq!(
                    messages[0]["content"],
                    json!([{"type":"text","text":"fixture question"},{"type":"image","mimeType":"image/png","data":IMAGE}])
                );
                let call = &messages[1]["content"][0];
                assert_eq!(call["type"], "toolCall");
                assert_eq!(call["name"], "bash");
                assert_eq!(call["arguments"]["command"], "printf fixture");
                assert_eq!(messages[1]["stopReason"], "toolUse");
                assert_eq!(messages[1]["model"], "<synthetic>");
                assert_eq!(messages[1]["usage"]["totalTokens"], 0);
                assert_eq!(messages[2]["role"], "toolResult");
                assert_eq!(messages[2]["toolCallId"], call["id"]);
                assert_eq!(messages[2]["content"][0]["text"], "fixture output");
                assert_eq!(messages[2]["isError"], true);
                assert_eq!(messages[2]["timestamp"], 1796042098123_i64);
                assert_eq!(messages[3]["content"][0]["text"], "fixture answer");
                assert!(write(&root, cwd, "changed", &turns, &id, omp, flat).is_err());
                assert_eq!(fs::read(&path).unwrap(), raw);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    assert_eq!(
                        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                        0o600
                    );
                    assert_eq!(
                        fs::metadata(path.parent().unwrap())
                            .unwrap()
                            .permissions()
                            .mode()
                            & 0o777,
                        0o700
                    );
                }
            }
        }
    }

    #[test]
    fn project_model_defaults_override_individual_agent_fields() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().canonicalize().unwrap();
        let cwd = home.join("project");
        fs::create_dir_all(cwd.join(".pi")).unwrap();
        let root = home.join("sessions");
        let settings = cwd.join(".pi/settings.json");
        fs::write(
            home.join("settings.json"),
            r#"{"defaultProvider":"global","defaultModel":"global-model"}"#,
        )
        .unwrap();
        fs::write(
            &settings,
            "{ /* project override */ defaultModel: 'local-model', }",
        )
        .unwrap();
        let choice = || model_choice(&root, cwd.to_str().unwrap(), false);
        assert_eq!(choice(), Some(("global".into(), "local-model".into())));
        fs::write(&settings, r#"{"defaultProvider":"project"}"#).unwrap();
        assert_eq!(choice(), Some(("project".into(), "global-model".into())));
        fs::write(&settings, "{").unwrap();
        assert_eq!(choice(), Some(("global".into(), "global-model".into())));
        fs::remove_file(home.join("settings.json")).unwrap();
        assert_eq!(choice(), None);
    }

    #[test]
    fn empty_or_malformed_history_is_never_published() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap().join("sessions");
        let id = Uuid::now_v7().to_string();
        let empty = Turn::text("user", "", "");
        let mut invalid = empty.clone();
        invalid.images.push("not an image".into());
        for turns in [vec![], vec![empty], vec![invalid]] {
            for omp in [false, true] {
                assert!(write(&root, "/fixture", "title", &turns, &id, omp, false).is_err());
            }
            assert!(super::super::grok::write(&root, "/fixture", "title", &turns, &id).is_err());
            assert!(!root.exists());
        }
        let turns = [Turn::text("user", "fixture question", "")];
        assert!(write(&root, "/fixture", "", &turns, "../id", false, false).is_err());
        assert!(super::super::grok::write(&root, "/fixture", "", &turns, "../id").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn redirected_session_roots_and_project_directories_are_rejected() {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let outside = base.join("outside");
        fs::create_dir(&outside).unwrap();
        let root = base.join("sessions");
        symlink(&outside, &root).unwrap();
        let id = Uuid::now_v7().to_string();
        let turns = [Turn::text("user", "fixture question", "")];
        fs::create_dir_all(base.join("project/.pi")).unwrap();
        fs::write(
            base.join("project/.pi/settings.json"),
            r#"{"defaultProvider":"fixture","defaultModel":"fixture-model"}"#,
        )
        .unwrap();
        let cwd = base.join("project");
        for flat in [true, false] {
            assert!(write(&root, cwd.to_str().unwrap(), "", &turns, &id, false, flat).is_err());
        }
        assert!(super::super::grok::write(&root, "/project", "", &turns, &id).is_err());
        fs::remove_file(&root).unwrap();
        fs::create_dir(&root).unwrap();
        for slug in ["--project--", "%2Fproject"] {
            symlink(&outside, root.join(slug)).unwrap();
        }
        assert!(write(&root, "/project", "", &turns, &id, false, false).is_err());
        assert!(super::super::grok::write(&root, "/project", "", &turns, &id).is_err());
        assert_eq!(outside.read_dir().unwrap().count(), 0);
    }

    pub(in super::super) fn isolated_cli(
        variable: &str,
        home: &Path,
        cwd: &Path,
    ) -> std::process::Command {
        let executable =
            std::env::var_os(variable).expect("pass the installed executable's absolute path");
        assert!(Path::new(&executable).is_absolute());
        let mut cmd = std::process::Command::new(executable);
        cmd.current_dir(cwd)
            .env_clear()
            .env("HOME", home)
            .env("USERPROFILE", home)
            .env("XDG_DATA_HOME", home.join("data"))
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_CACHE_HOME", home.join("cache"))
            .env("XDG_STATE_HOME", home.join("state"))
            .env("PI_CODING_AGENT_DIR", home.join("agent"))
            .env("PI_OFFLINE", "1")
            .env("GROK_HOME", home.join(".grok"))
            .stdin(std::process::Stdio::null());
        for key in ["PATH", "SystemRoot"] {
            if let Some(value) = std::env::var_os(key) {
                cmd.env(key, value);
            }
        }
        cmd
    }

    #[test]
    #[ignore = "requires installed Pi in VARY_TEST_PI"]
    fn installed_pi_exports_both_sources_offline() {
        check_native_export("VARY_TEST_PI", false);
    }

    #[test]
    #[ignore = "requires oh-my-pi in VARY_TEST_OMP"]
    fn installed_omp_exports_both_sources_offline() {
        check_native_export("VARY_TEST_OMP", true);
    }

    fn check_native_export(executable: &str, omp: bool) {
        use base64::{engine::general_purpose::STANDARD, Engine};
        for source in [Agent::Codex, Agent::Claude] {
            let tmp = tempfile::tempdir().unwrap();
            let home = tmp.path().canonicalize().unwrap();
            let cwd = home.join("project");
            fs::create_dir(&cwd).unwrap();
            let root = home.join("agent/sessions");
            let id = Uuid::now_v7().to_string();
            let path = write(
                &root,
                cwd.to_str().unwrap(),
                "Fixture title",
                &fixture(source, cwd.to_str().unwrap()),
                &id,
                omp,
                false,
            )
            .unwrap();
            let html = home.join("out.html");
            let result = isolated_cli(executable, &home, &cwd)
                .args(["--offline", "--export"])
                .arg(root.join(path))
                .arg(&html)
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "Pi export exited {}",
                result.status
            );
            let document = fs::read_to_string(html).unwrap();
            let data = document
                .split_once(r#"<script id="session-data" type="application/json">"#)
                .unwrap()
                .1
                .split_once("</script>")
                .unwrap()
                .0;
            let session: Value =
                serde_json::from_slice(&STANDARD.decode(data.trim()).unwrap()).unwrap();
            assert_eq!(session["header"]["id"], id);
            let entries = session["entries"].as_array().unwrap();
            assert_eq!(entries.last().unwrap()["id"], session["leafId"]);
            let messages: Vec<_> = entries.iter().filter_map(|e| e.get("message")).collect();
            assert_eq!(messages[0]["content"][1]["data"], IMAGE);
            assert_eq!(
                messages[1]["content"][0]["arguments"]["command"],
                "printf fixture"
            );
            assert_eq!(messages[2]["toolCallId"], messages[1]["content"][0]["id"]);
            assert_eq!(messages[2]["content"][0]["text"], "fixture output");
            assert_eq!(messages[3]["content"][0]["text"], "fixture answer");
        }
    }
}
