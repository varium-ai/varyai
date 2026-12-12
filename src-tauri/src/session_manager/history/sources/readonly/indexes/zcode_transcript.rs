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
        parsed.native_prompt_count = Some(0);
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
        parsed.native_prompt_count = Some(0);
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
        ({parent} IS NULL AND {revert} IS NULL AND {compacting} IS NULL)
        FROM session s LEFT JOIN message m ON m.session_id=s.id
        LEFT JOIN part p ON p.session_id=s.id AND p.message_id=m.id
        WHERE s.id=?1 {active} ORDER BY {message_order}m.time_created,m.id,{part_order}p.time_created,p.id LIMIT ?2");
    let mut stmt = conn.prepare(&query).map_err(|_| UNSUPPORTED)?;
    let mut rows = stmt
        .query(params![task, MAX_RECORDS + 1])
        .map_err(|_| UNSUPPORTED)?;
    let mut remaining = MAX_BYTES;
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
        let value = row.get_ref(6).map_err(|_| UNSUPPORTED)?;
        if value == rusqlite::types::ValueRef::Null {
            continue;
        }
        let text = value.as_str().map_err(|_| UNSUPPORTED)?;
        if text.trim().is_empty() {
            continue;
        }
        let continuation = parsed
            .turns
            .last_mut()
            .filter(|_| previous.as_ref() == Some(&mid));
        remaining = remaining
            .checked_sub(text.len() + usize::from(continuation.is_some()))
            .ok_or("sessionHistory.limit")?;
        if let Some(turn) = continuation {
            turn.text.push('\n');
            turn.text.push_str(text);
        } else {
            let role: String = row.get(4).map_err(|_| UNSUPPORTED)?;
            let at: String = row.get(5).map_err(|_| UNSUPPORTED)?;
            parsed.turns.push(Turn::text(&role, text, &at));
            previous = Some(mid);
        }
    }
    // Distinguish an index-only task from a deleted or unreadable native session.
    let missing = count == 0
        && !conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM session WHERE id=?1)",
                [&task],
                |r| r.get::<_, bool>(0),
            )
            .map_err(|_| UNSUPPORTED)?;
    if missing || (count > 0 && countable) {
        parsed.native_prompt_count = Some(prompt_ids.len());
    }
    if count == 0 {
        parsed.body_unavailable = Some("sessionHistory.bodySourceMissing");
    }
    for turn in &parsed.turns {
        for field in [&turn.role, &turn.at, &turn.text] {
            hash.update((field.len() as u64).to_be_bytes());
            hash.update(field.as_bytes());
        }
    }
    Ok(())
}
