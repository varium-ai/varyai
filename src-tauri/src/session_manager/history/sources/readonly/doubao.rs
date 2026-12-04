//! Doubao Work agent-mode task journals. Browser storage and SDK databases stay outside discovery.
use super::*;

const LAYOUT: &[&str] = &[
    ".doubaowork",
    "agent_mode",
    "workspace",
    ".sessions",
    "*",
    "agents",
    "m_*",
    "system",
    "trajectory.jsonl",
];

fn profile(name: &str) -> bool {
    name == "Default" || name.strip_prefix("Profile ").is_some_and(decimal)
}
fn decimal(s: &str) -> bool {
    !s.is_empty() && s.len() <= 32 && s.bytes().all(|b| b.is_ascii_digit())
}

fn task_dir(path: &Path) -> Option<&Path> {
    let mut parts = path.components();
    let Component::Normal(name) = parts.next()? else {
        return None;
    };
    let dir = path.ancestors().nth(4)?;
    (profile(name.to_str()?)
        && pattern_matches(LAYOUT, parts.as_path())
        && decimal(dir.file_name()?.to_str()?))
    .then_some(dir)
}

fn dialogue(buf: &[u8], whole: bool, preview: bool) -> Result<native::Parsed> {
    let mut parsed = native::Parsed::empty(false, None);
    let mut first_reply = None;
    for (index, line) in buf.split_inclusive(|b| *b == b'\n').enumerate() {
        if index >= MAX_RECORDS {
            return Err("sessionHistory.limit");
        }
        if (!whole && !line.ends_with(b"\n")) || line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let value: Value = match serde_json::from_slice(line) {
            Ok(v) => v,
            Err(e) if e.is_eof() && !line.ends_with(b"\n") => break,
            Err(_) => return Err(UNSUPPORTED),
        };
        let Some(role @ ("user" | "assistant")) = value["role"].as_str() else {
            continue;
        };
        let Some(text) = value["content"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if role == "user" && parsed.title.is_none() {
            parsed.title = label(Some(text));
            if preview {
                break;
            }
        }
        if role == "assistant" && first_reply.is_none() {
            first_reply = label(Some(text));
        }
        if !preview {
            parsed.turns.push(Turn::text(role, text, ""));
        }
    }
    parsed.title = parsed.title.or(first_reply);
    Ok(parsed)
}

pub(super) fn entries(root: &Path, home: &Dir, scan: &mut Scan) -> Result<Vec<FileEntry>> {
    for entry in home.entries().map_err(|_| FAILED)? {
        scan.visited += 1;
        if scan.visited > MAX_VISITS {
            return Err("sessionHistory.limit");
        }
        let entry = entry.map_err(|_| FAILED)?;
        let name = entry.file_name();
        if name.to_str().is_some_and(profile) && entry.file_type().map_err(|_| FAILED)?.is_dir() {
            scan.walk(home, Path::new(&name), LAYOUT)?;
        }
    }
    // A task can have several agent runs. Display its latest journal without stitching branches.
    let mut latest = HashMap::<PathBuf, (u64, PathBuf)>::new();
    for (path, time) in std::mem::take(&mut scan.paths) {
        if let Some(dir) = task_dir(&path) {
            let run = latest.entry(dir.to_owned()).or_default();
            if (time, &path) > (run.0, &run.1) {
                *run = (time, path);
            }
        }
    }
    let mut rows = Vec::new();
    for (dir, (time, path)) in latest {
        let id = dir.file_name().and_then(|n| n.to_str()).ok_or(STALE)?;
        let preview = scan.prefix(home, &path, HEAD).and_then(|(buf, whole)| {
            let parsed = dialogue(&buf, whole, true)?;
            let model = files::journal_model(Agent::DoubaoWork, id, home, &path, &buf, whole, scan);
            Ok((parsed, model))
        });
        let mut row = entry(Agent::DoubaoWork, root, id.to_owned(), path, time);
        match preview {
            Ok((p, model)) => {
                row.summary = Some((p.title, None));
                row.model = model;
            }
            Err(_) => {
                scan.partial = true;
                row.summary = Some((None, None));
            }
        }
        rows.push(row);
    }
    Ok(rows)
}

pub(super) fn load(home: &Dir, file: &FileEntry) -> Result<(native::Parsed, String)> {
    if task_dir(&file.path)
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        != Some(&file.id)
    {
        return Err(STALE);
    }
    let (buf, whole) = bytes(home, &file.path, MAX_BYTES)?;
    Ok((dialogue(&buf, whole, false)?, digest(&buf)))
}
