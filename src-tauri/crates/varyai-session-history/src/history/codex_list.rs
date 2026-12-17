//! Exclude valid native Codex workers without converting them into list errors.
use super::index_cache::{self, FileStamp, SubagentStatus};
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

pub(super) fn filter(home: &Dir, files: &mut Vec<FileEntry>, partial: &mut bool) {
    if files.is_empty() {
        return;
    }
    let now = SystemTime::now();
    let stamps: Vec<Option<FileStamp>> = files
        .iter()
        .map(|file| {
            let (stamp, modified) = FileStamp::from_dir(home, &file.path)?;
            (!index_cache::is_racy(modified, now)).then_some(stamp)
        })
        .collect();

    let mut statuses: Vec<Option<SubagentStatus>> = vec![None; files.len()];
    let mut misses: Vec<usize> = Vec::new();
    let _ = index_cache::with_cache(|cache| {
        for (idx, file) in files.iter().enumerate() {
            if let Some(stamp) = &stamps[idx] {
                if let Some(status) = cache.get_subagent(&file.key, stamp) {
                    statuses[idx] = Some(status);
                    continue;
                }
            }
            misses.push(idx);
        }
    });

    if !misses.is_empty() {
        let classify = |file: &FileEntry| match is_valid_subagent(home, file) {
            Ok(true) => SubagentStatus::Valid,
            Ok(false) => SubagentStatus::NotSubagent,
            Err(_) => SubagentStatus::Invalid,
        };
        let workers = activity::worker_count(misses.len());
        let computed: Vec<(usize, SubagentStatus)> = if workers <= 1 {
            misses
                .iter()
                .map(|&idx| (idx, classify(&files[idx])))
                .collect()
        } else {
            let next = AtomicUsize::new(0);
            let files_ref: &[FileEntry] = files;
            let misses_ref: &[usize] = &misses;
            let batches: Vec<Vec<(usize, SubagentStatus)>> = std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(workers);
                for _ in 0..workers {
                    let next = &next;
                    handles.push(scope.spawn(move || {
                        let mut local = Vec::new();
                        loop {
                            let pos = next.fetch_add(1, Ordering::Relaxed);
                            let Some(&idx) = misses_ref.get(pos) else {
                                break;
                            };
                            local.push((idx, classify(&files_ref[idx])));
                        }
                        local
                    }));
                }
                handles
                    .into_iter()
                    .filter_map(|h| h.join().ok())
                    .collect()
            });
            batches.into_iter().flatten().collect()
        };

        let mut inserted_any = false;
        let _ = index_cache::with_cache(|cache| {
            for &(idx, status) in &computed {
                statuses[idx] = Some(status);
                if let Some(stamp) = &stamps[idx] {
                    cache.put_subagent(files[idx].key.clone(), stamp.clone(), status);
                    inserted_any = true;
                }
            }
        });
        if inserted_any {
            index_cache::flush();
        }
    }

    let mut index = 0;
    files.retain(|_| {
        let status = statuses[index].unwrap_or(SubagentStatus::Invalid);
        index += 1;
        match status {
            SubagentStatus::Valid => false,
            SubagentStatus::NotSubagent => true,
            SubagentStatus::Invalid => {
                *partial = true;
                true
            }
        }
    });
}

pub(super) fn is_valid_subagent(home: &Dir, file: &FileEntry) -> Result<bool> {
    let mut reader =
        journal::Journal::open_unhashed(home.open(&file.path).map_err(|_| STALE)?, &file.path)?;
    let Some(first) = reader.next() else {
        return Ok(false);
    };
    let Some(mut first) = first? else {
        return Ok(false);
    };
    if first["type"] != "session_meta"
        || first["payload"]["id"] != file.id
        || first["payload"]["source"].get("subagent").is_none()
    {
        return Ok(false);
    }
    // The normal decoder deliberately rejects worker sessions for continuation.
    // Validate their remaining identity and body with the same reader before hiding
    // them, so a worker marker cannot suppress a real corrupt-file warning.
    if let Some(source) = first["payload"]["source"].as_object_mut() {
        source.remove("subagent");
    }
    let records = std::iter::once(Ok(Some(first))).chain(reader.by_ref());
    let parsed = native::decode_records(Agent::Codex, &file.id, records, true, None)?;
    let (_, _, whole, _) = reader.finish()?;
    Ok(parsed.complete && whole)
}
