use super::*;

pub(super) fn load(
    root: &Path,
    index: &Connection,
    id: &str,
    parsed: &mut native::Parsed,
    hash: &mut Sha256,
) -> Result<()> {
    let Some((base, path)) = zcode::transcript_store(root) else {
        return Ok(());
    };
    let home = store(base)?;
    if home
        .symlink_metadata(path)
        .is_err_and(|e| e.kind() == ErrorKind::NotFound)
    {
        parsed.body_unavailable = Some("sessionHistory.bodySourceMissing");
        return Ok(());
    }
    let snapshot = db(base, &home, path)?;
    let conn = &snapshot.conn;
    // The gateway normalizes sess_ away. The CLI database uses the original desktop task ID.
    let local = zcode::local_tasks(index).map_err(|_| UNSUPPORTED)?;
    let task: String = index
        .query_row(
            &format!("SELECT task_id FROM ({local}) WHERE session_id=?1"),
            [id],
            |r| r.get(0),
        )
        .map_err(|_| STALE)?;
    let message_order = if schema(conn, "message")?.contains("sequence") {
        "m.sequence,"
    } else {
        ""
    };
    let part_order = if schema(conn, "part")?.contains("sequence") {
        "p.sequence,"
    } else {
        ""
    };
    let session = schema(conn, "session")?;
    let active = if session.contains("time_deleted") {
        "AND s.time_deleted IS NULL"
    } else {
        ""
    };
    let exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM session s WHERE s.id=?1)",
            [&task],
            |row| row.get(0),
        )
        .map_err(|_| UNSUPPORTED)?;
    if !exists {
        parsed.body_unavailable = Some("sessionHistory.bodySourceMissing");
        return Ok(());
    }
    let revert = if session.contains("revert") {
        "s.revert"
    } else {
        "NULL"
    };
    let visible = "COALESCE(json_extract(m.data,'$.semantics.transcriptVisibility'),'visible')='visible'
          AND COALESCE(json_extract(m.data,'$.semantics.uiVisibility'),'visible')='visible'
          AND json_extract(m.data,'$.visibility') IS NOT 'model-only'
          AND json_extract(m.data,'$.synthetic') IS NOT 1 AND json_extract(m.data,'$.ignored') IS NOT 1
          AND json_extract(p.data,'$.synthetic') IS NOT 1 AND json_extract(p.data,'$.ignored') IS NOT 1
          AND json_extract(p.data,'$.visibility') IS NOT 'model-only'";
    let parent = if session.contains("parent_id") {
        "s.parent_id"
    } else {
        "NULL"
    };
    let compacting = if session.contains("time_compacting") {
        "s.time_compacting"
    } else {
        "NULL"
    };
    let query = format!("SELECT m.id, p.id, json_extract({revert},'$.messageID'), json_extract({revert},'$.partID'),
        json_extract(m.data,'$.role'), CAST(m.time_created AS TEXT),
        CASE WHEN {visible} AND json_extract(m.data,'$.role') IN ('user','assistant')
          AND json_extract(p.data,'$.type')='text' AND json_type(p.data,'$.text')='text'
        THEN json_extract(p.data,'$.text') END,
        CASE WHEN {visible} AND json_extract(m.data,'$.role')='user' THEN COALESCE(json_extract(p.data,'$.type'),'unknown') END,
        ({parent} IS NULL AND {revert} IS NULL AND {compacting} IS NULL),
        CASE WHEN {visible} AND json_extract(m.data,'$.role') IN ('user','assistant')
            AND json_extract(p.data,'$.type')='file' AND json_extract(p.data,'$.mime') LIKE 'image/%'
            THEN CASE WHEN json_type(p.data,'$.url')='text' THEN json_extract(p.data,'$.url') ELSE '' END END,
        json_extract(p.data,'$.mime'),json_extract(p.data,'$.metadata.sizeBytes'),
        CASE WHEN {visible} AND json_extract(m.data,'$.role')='assistant' THEN json_extract(p.data,'$.type') END,
        json_extract(p.data,'$.tool'), json_extract(p.data,'$.state.status'), json_extract(m.data,'$.finish'),
        CASE WHEN {visible} AND json_extract(p.data,'$.type')='tool' THEN
            json_object('description',substr(json_extract(p.data,'$.state.input.description'),1,181),
                'filePath',substr(json_extract(p.data,'$.state.input.filePath'),1,4096),
                'file_path',substr(json_extract(p.data,'$.state.input.file_path'),1,4096),
                'path',substr(json_extract(p.data,'$.state.input.path'),1,4096),
                'name',substr(json_extract(p.data,'$.state.input.name'),1,101),
                'pattern',substr(json_extract(p.data,'$.state.input.pattern'),1,181)) END,
        CASE WHEN {visible} AND json_extract(p.data,'$.type')='tool'
            AND json_type(p.data,'$.state.input.command')='text'
            AND length(CAST(json_extract(p.data,'$.state.input.command') AS BLOB))<=?3
            THEN json_extract(p.data,'$.state.input.command') END,
        CASE WHEN {visible} AND json_extract(p.data,'$.type')='tool'
            AND json_type(p.data,'$.state.output')='text'
            AND length(CAST(json_extract(p.data,'$.state.output') AS BLOB))<=?3
            THEN json_extract(p.data,'$.state.output') END
        FROM session s LEFT JOIN message m ON m.session_id=s.id
        LEFT JOIN part p ON p.session_id=s.id AND p.message_id=m.id
        WHERE s.id=?1 {active} ORDER BY {message_order}m.time_created,m.id,{part_order}p.time_created,p.id LIMIT ?2");
    let mut stmt = conn.prepare(&query).map_err(|_| UNSUPPORTED)?;
    let mut rows = stmt
        .query(params![
            task,
            MAX_RECORDS + 1,
            varyai_backend::services::tool_risk::sanitize::MAX_SOURCE_BYTES
        ])
        .map_err(|_| UNSUPPORTED)?;
    let mut remaining = MAX_BYTES;
    let mut preview_budget = MAX_BYTES;
    let mut steps = steps::Steps::default();
    let mut previous = None;
    let mut at_revert = false;
    let mut count = 0;
    let mut prompt_ids = HashSet::new();
    let mut countable = true;
    while let Some(row) = rows.next().map_err(|_| UNSUPPORTED)? {
        count += 1;
        if count > MAX_RECORDS {
            return Err("sessionHistory.limit");
        }
        countable &= row.get::<_, bool>(8).map_err(|_| UNSUPPORTED)?;
        let Some(mid) = row.get::<_, Option<String>>(0).map_err(|_| UNSUPPORTED)? else {
            continue;
        };
        match row
            .get::<_, Option<String>>(7)
            .map_err(|_| UNSUPPORTED)?
            .as_deref()
        {
            Some("text")
                if row
                    .get_ref(6)
                    .map_err(|_| UNSUPPORTED)?
                    .as_str()
                    .is_ok_and(|s| !s.trim().is_empty()) =>
            {
                prompt_ids.insert(mid.clone());
            }
            Some("file") => {
                prompt_ids.insert(mid.clone());
            }
            Some("text") | None => (),
            Some(_) => countable = false,
        }
        let cutoff: Option<String> = row.get(2).map_err(|_| UNSUPPORTED)?;
        if cutoff.as_ref() == Some(&mid) {
            let part: Option<String> = row.get(1).map_err(|_| UNSUPPORTED)?;
            let stop: Option<String> = row.get(3).map_err(|_| UNSUPPORTED)?;
            if stop.is_none() || stop == part {
                break;
            }
            at_revert = true;
        } else if at_revert {
            break;
        }
        let text: Option<String> = row.get(6).map_err(|_| UNSUPPORTED)?;
        let image: Option<String> = row.get(9).map_err(|_| UNSUPPORTED)?;
        let text = text.as_deref().unwrap_or_default();
        let field = |i: usize| row.get::<_, String>(i).unwrap_or_default();
        match field(12).as_str() {
            "reasoning" => steps.thinking(),
            "tool" => {
                let name = field(13);
                let input = serde_json::from_str(&field(16)).unwrap_or_default();
                let mut text = |i| {
                    let text = row.get_ref(i).ok()?.as_str().ok()?;
                    preview_budget = preview_budget.checked_sub(text.len())?;
                    Some(text)
                };
                let (command, output) = if steps::is_shell(&name) {
                    (
                        text(17).and_then(crate::history::command_preview::command),
                        text(18).and_then(crate::history::command_preview::output),
                    )
                } else {
                    (None, None)
                };
                steps.tool_status_with_preview(&name, &field(14), &input, command, output);
            }
            "text" if field(15) == "tool-calls" && steps.progress(text) => {
                remaining = remaining
                    .checked_sub(text.len())
                    .ok_or("sessionHistory.limit")?;
                continue;
            }
            _ => (),
        }
        if text.trim().is_empty() && image.is_none() {
            continue;
        }
        if previous.as_ref() != Some(&mid) {
            let role: String = row.get(4).map_err(|_| UNSUPPORTED)?;
            let at: String = row.get(5).map_err(|_| UNSUPPORTED)?;
            if role == "user" {
                steps.finish(parsed);
            }
            parsed.turns.push(Turn::text(&role, "", &at));
            previous = Some(mid);
        }
        let turn = parsed.turns.last_mut().ok_or(UNSUPPORTED)?;
        steps.attach(Some(turn));
        if let Some(url) = image {
            remaining = remaining
                .checked_sub(url.len())
                .ok_or("sessionHistory.limit")?;
            let artifact = url
                .strip_prefix("zcode-artifact://")
                .and_then(|path| path.split_once('/'))
                .filter(|(owner, key)| {
                    *owner == task
                        && task.starts_with("sess_")
                        && task
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                        && key.strip_prefix("tool-result-").is_some_and(canonical_id)
                });
            if let Some((_, key)) = artifact.filter(|_| turn.role == "user") {
                hash.update(url.as_bytes());
                turn.attachments.push(images::Attachment::ZCode {
                    task: task.clone(),
                    artifact: key.to_owned(),
                    mime: row.get(10).map_err(|_| UNSUPPORTED)?,
                    size: row.get(11).unwrap_or_default(),
                });
            } else {
                turn.images.push(url);
            }
        } else {
            remaining = remaining
                .checked_sub(text.len() + usize::from(!turn.text.is_empty()))
                .ok_or("sessionHistory.limit")?;
            if !turn.text.is_empty() {
                turn.text.push('\n');
            }
            turn.text.push_str(text);
        }
    }
    steps.finish(parsed);
    if count > 0 && countable {
        parsed.native_prompt_count = Some(prompt_ids.len());
    }
    if count == 0 {
        parsed.body_unavailable = Some("sessionHistory.bodySourceMissing");
    }
    for turn in &parsed.turns {
        if !turn.steps.is_empty() {
            hash.update(serde_json::to_vec(&turn.steps).map_err(|_| UNSUPPORTED)?);
        }
        for field in [&turn.role, &turn.at, &turn.text]
            .into_iter()
            .chain(&turn.images)
        {
            hash.update((field.len() as u64).to_be_bytes());
            hash.update(field.as_bytes());
        }
    }
    Ok(())
}
