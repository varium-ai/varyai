use super::*;

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(db: &Database, path: &Path) -> SyncCursor {
        let snapshot = |output: u32, read: u32| {
            serde_json::json!({"type":"assistant","sessionId":"fixture-session",
                "timestamp":"2026-12-15T00:00:00Z","message":{
                "id":"repair-fixture","model":"fixture-model","usage":{
                "input_tokens":16,"output_tokens":output,"cache_read_input_tokens":read}}})
        };
        fs::write(
            path,
            format!("{}\n{}\n", snapshot(1, 0), snapshot(18, 12800)),
        )
        .unwrap();
        sync_single_file(db, path, None).unwrap();
        db.conn.lock().unwrap().execute("UPDATE proxy_request_logs SET output_tokens=1,cache_read_tokens=0 WHERE request_id='session:repair-fixture'", []).unwrap();
        load_sync_cursors(db).unwrap()[path.to_string_lossy().as_ref()]
    }

    #[test]
    fn retained_detail_repair_preserves_cursor_and_is_idempotent() {
        let db = Database::memory().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("session.jsonl");
        let cursor = fixture(&db, &path);
        let original = fs::read(&path).unwrap();
        assert_eq!(repair_file(&db, &path, &cursor).unwrap(), (1, 0));
        assert_eq!(repair_file(&db, &path, &cursor).unwrap(), (0, 0));
        let summary = db
            .get_usage_summary(None, None, Some("claude"), None, None)
            .unwrap();
        assert_eq!(summary.total_requests, 1);
        assert_eq!(summary.total_cache_read_tokens, 12800);
        assert_eq!(summary.total_output_tokens, 18);
        assert_eq!(
            load_sync_cursors(&db).unwrap()[path.to_string_lossy().as_ref()].last_byte_offset,
            cursor.last_byte_offset
        );
        assert_eq!(fs::read(&path).unwrap(), original);
    }

    #[test]
    fn retained_attribution_repairs_previously_skipped_proxy_without_reimporting() {
        let db = Database::memory().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("session.jsonl");
        let cursor = fixture(&db, &path);
        let bytes = fs::read(&path).unwrap();
        db.conn.lock().unwrap().execute_batch("DELETE FROM proxy_request_logs;
            INSERT INTO proxy_request_logs(request_id,provider_id,app_type,model,input_tokens,output_tokens,cache_read_tokens,cache_creation_tokens,total_cost_usd,latency_ms,status_code,created_at,data_source)
            VALUES('unassigned','fixture','claude','fixture-model',16,18,12800,0,'0.5',19,200,1797292800,'proxy');").unwrap();
        assert_eq!(repair_file(&db, &path, &cursor).unwrap().0, 1);
        assert_eq!(repair_file(&db, &path, &cursor).unwrap(), (0, 0));
        let row: (u32, String, String, i64) = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*),session_id,total_cost_usd,latency_ms FROM proxy_request_logs",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(row, (1, "fixture-session".into(), "0.5".into(), 19));
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(
            load_sync_cursors(&db).unwrap()[path.to_string_lossy().as_ref()].last_byte_offset,
            cursor.last_byte_offset
        );
    }

    #[test]
    fn retained_detail_repair_never_recreates_pruned_or_unproven_rows() {
        for mutation in [
            "DELETE FROM proxy_request_logs",
            "UPDATE proxy_request_logs SET output_tokens=2",
            "UPDATE proxy_request_logs SET session_id='other'",
            "UPDATE proxy_request_logs SET model='other'",
            "UPDATE proxy_request_logs SET created_at=1",
            "UPDATE proxy_request_logs SET data_source='proxy'",
        ] {
            let db = Database::memory().unwrap();
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("session.jsonl");
            let cursor = fixture(&db, &path);
            db.conn.lock().unwrap().execute(mutation, []).unwrap();
            assert_eq!(repair_file(&db, &path, &cursor).unwrap().0, 0, "{mutation}");
            let count: u32 = db
                .conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT COUNT(*) FROM proxy_request_logs WHERE cache_read_tokens=12800",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(count, 0, "{mutation}");
        }
    }

    #[test]
    fn retained_detail_repair_rolls_back_on_failure_and_retries() {
        let db = Database::memory().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("session.jsonl");
        let cursor = fixture(&db, &path);
        db.conn.lock().unwrap().execute_batch("CREATE TRIGGER reject_repair BEFORE INSERT ON settings BEGIN SELECT RAISE(ABORT,'fixture failure'); END;").unwrap();
        assert!(repair_file(&db, &path, &cursor).is_err());
        let read: u32 = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT cache_read_tokens FROM proxy_request_logs",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(read, 0);
        db.conn
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER reject_repair")
            .unwrap();
        assert_eq!(repair_file(&db, &path, &cursor).unwrap(), (1, 0));
    }

    #[test]
    fn retained_detail_repair_skips_legacy_rewrites_and_partial_failures() {
        let db = Database::memory().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let bad = directory.path().join("bad.jsonl");
        let good = directory.path().join("good.jsonl");
        let cursor = fixture(&db, &bad);
        let mut legacy = cursor;
        legacy.last_tail_fingerprint = None;
        assert_eq!(repair_file(&db, &bad, &legacy).unwrap(), (0, 1));
        let mut changed = fs::read(&bad).unwrap();
        changed[0] = b'!';
        fs::write(&bad, changed).unwrap();
        assert_eq!(repair_file(&db, &bad, &cursor).unwrap(), (0, 1));
        let good_cursor = fixture(&db, &good);
        assert_eq!(repair_file(&db, &good, &good_cursor).unwrap(), (1, 0));
        let conn = db.conn.lock().unwrap();
        let cursor_count: u32 = conn
            .query_row("SELECT COUNT(*) FROM session_log_sync", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(cursor_count, 2);
        let rollup_count: u32 = conn
            .query_row("SELECT COUNT(*) FROM usage_daily_rollups", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(rollup_count, 0);
    }
    #[test]
    fn retained_repair_uses_updates_only_and_preserves_all_cursor_fields() {
        let db = Database::memory().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("session.jsonl");
        let cursor = fixture(&db, &path);
        let before = {
            let conn = db.conn.lock().unwrap();
            conn.execute_batch("INSERT INTO usage_daily_rollups(date,app_type,provider_id,model,request_count,cache_read_tokens,total_cost_usd) VALUES('2026-12-01','claude','_session','fixture-model',7,300,'0.75');
                CREATE TRIGGER no_rollup_update BEFORE UPDATE ON usage_daily_rollups BEGIN SELECT RAISE(ABORT,'fixture rollup'); END;
                CREATE TRIGGER no_rollup_delete BEFORE DELETE ON usage_daily_rollups BEGIN SELECT RAISE(ABORT,'fixture rollup'); END;
                CREATE TRIGGER no_rollup_insert BEFORE INSERT ON usage_daily_rollups BEGIN SELECT RAISE(ABORT,'fixture rollup'); END;
                CREATE TRIGGER no_insert BEFORE INSERT ON proxy_request_logs BEGIN SELECT RAISE(ABORT,'fixture insert'); END;
                CREATE TRIGGER no_delete BEFORE DELETE ON proxy_request_logs BEGIN SELECT RAISE(ABORT,'fixture delete'); END;").unwrap();
            conn.query_row("SELECT last_modified,last_line_offset,last_synced_at,last_byte_offset,last_tail_fingerprint FROM session_log_sync", [], |row| {
                Ok([row.get::<_,i64>(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?])
            }).unwrap()
        };
        assert_eq!(repair_file(&db, &path, &cursor).unwrap(), (1, 0));
        let after = db.conn.lock().unwrap().query_row("SELECT last_modified,last_line_offset,last_synced_at,last_byte_offset,last_tail_fingerprint FROM session_log_sync", [], |row| {
            Ok([row.get::<_,i64>(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?])
        }).unwrap();
        assert_eq!(after, before);
        let rollup: (u32, u32, String) = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT request_count,cache_read_tokens,total_cost_usd FROM usage_daily_rollups",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(rollup, (7, 300, "0.75".into()));
    }

    #[test]
    fn retained_repair_preserves_gateway_and_session_rows_without_deleting() {
        let db = Database::memory().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("session.jsonl");
        let cursor = fixture(&db, &path);
        db.conn.lock().unwrap().execute_batch("INSERT INTO proxy_request_logs(request_id,provider_id,app_type,model,input_tokens,output_tokens,cache_read_tokens,cache_creation_tokens,total_cost_usd,latency_ms,status_code,created_at,data_source) VALUES('gateway','fixture','claude','fixture-model',16,18,12800,0,'0.5',0,200,1797292800,'proxy');
            CREATE TRIGGER no_delete BEFORE DELETE ON proxy_request_logs BEGIN SELECT RAISE(ABORT,'fixture delete'); END;").unwrap();
        assert_eq!(repair_file(&db, &path, &cursor).unwrap(), (1, 1));
        let rows: (u32,u32,String) = db.conn.lock().unwrap().query_row("SELECT COUNT(*),SUM(cache_read_tokens),MAX(total_cost_usd) FROM proxy_request_logs", [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))).unwrap();
        assert_eq!(rows, (2, 12800, "0.5".into()));
    }

    #[test]
    fn retained_repair_rejects_oversized_or_changed_cursor_before_any_update() {
        let db = Database::memory().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("session.jsonl");
        let cursor = fixture(&db, &path);
        let mut oversized = cursor;
        oversized.last_byte_offset = Some(32 * 1024 * 1024 + 1);
        assert_eq!(repair_file(&db, &path, &oversized).unwrap(), (0, 1));
        db.conn
            .lock()
            .unwrap()
            .execute("UPDATE session_log_sync SET last_byte_offset=0", [])
            .unwrap();
        assert_eq!(repair_file(&db, &path, &cursor).unwrap(), (0, 1));
        let read: u32 = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT cache_read_tokens FROM proxy_request_logs",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(read, 0);
    }

    #[test]
    fn retained_repair_recomputes_costs_without_changing_request_metadata() {
        let db = Database::memory().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("session.jsonl");
        let cursor = fixture(&db, &path);
        db.conn.lock().unwrap().execute_batch("INSERT OR REPLACE INTO model_pricing(model_id,display_name,input_cost_per_million,output_cost_per_million,cache_read_cost_per_million,cache_creation_cost_per_million) VALUES('fixture-model','Fixture','1','2','0.1','1.25');
            UPDATE proxy_request_logs SET latency_ms=17,status_code=201;").unwrap();
        assert_eq!(repair_file(&db, &path, &cursor).unwrap(), (1, 0));
        let row: (String,String,i64,i64) = db.conn.lock().unwrap().query_row("SELECT output_cost_usd,total_cost_usd,latency_ms,status_code FROM proxy_request_logs", [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?))).unwrap();
        assert_eq!(row.0.parse::<Decimal>().unwrap(), Decimal::new(36, 6));
        assert_eq!(row.1.parse::<Decimal>().unwrap(), Decimal::new(1332, 6));
        assert_eq!((row.2, row.3), (17, 201));
    }

    #[test]
    fn retained_repair_rejects_malformed_or_unproven_source_records() {
        for suffix in [
            "not-json\n",
            "{\"type\":\"assistant\",\"message\":{\"usage\":{}}}\n",
            "{\"type\":\"assistant\",\"sessionId\":\"fixture-session\",\"timestamp\":\"2026-12-15T00:00:00Z\",\"message\":{\"id\":\"repair-fixture\",\"model\":\"fixture-model\",\"usage\":{\"input_tokens\":-1}}}\n",
        ] {
            let db = Database::memory().unwrap();
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("session.jsonl");
            let mut cursor = fixture(&db, &path);
            let mut data = fs::read(&path).unwrap();
            data.extend_from_slice(suffix.as_bytes());
            fs::write(&path, &data).unwrap();
            cursor.last_byte_offset = Some(data.len() as i64);
            cursor.last_tail_fingerprint = Some(claude_tail_fingerprint(&data[data.len().saturating_sub(TAIL_FINGERPRINT_BYTES as usize)..]));
            db.conn.lock().unwrap().execute("UPDATE session_log_sync SET last_byte_offset=?1,last_tail_fingerprint=?2", rusqlite::params![cursor.last_byte_offset,cursor.last_tail_fingerprint]).unwrap();
            assert_eq!(repair_file(&db, &path, &cursor).unwrap(), (0, 1));
            let read: u32 = db.conn.lock().unwrap().query_row("SELECT cache_read_tokens FROM proxy_request_logs", [], |row| row.get(0)).unwrap();
            assert_eq!(read, 0);
            assert_eq!(fs::read(&path).unwrap(), data);
        }
    }

    #[test]
    fn retained_repair_rejects_foreign_providers_apps_and_requests() {
        for mutation in [
            "UPDATE proxy_request_logs SET provider_id='other'",
            "UPDATE proxy_request_logs SET app_type='codex'",
            "UPDATE proxy_request_logs SET request_id='session:other'",
        ] {
            let db = Database::memory().unwrap();
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("session.jsonl");
            let cursor = fixture(&db, &path);
            db.conn.lock().unwrap().execute(mutation, []).unwrap();
            assert_eq!(repair_file(&db, &path, &cursor).unwrap(), (0, 1));
            let row: (u32, u32) = db
                .conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT COUNT(*),SUM(cache_read_tokens) FROM proxy_request_logs",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap();
            assert_eq!(row, (1, 0));
        }
    }

    #[test]
    fn retained_repair_does_not_delete_pruned_rollups_or_recreate_details() {
        let db = Database::memory().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("session.jsonl");
        let cursor = fixture(&db, &path);
        db.conn.lock().unwrap().execute_batch("DELETE FROM proxy_request_logs;
            INSERT INTO usage_daily_rollups(date,app_type,provider_id,model,request_count,cache_read_tokens,total_cost_usd) VALUES('2026-12-01','claude','_session','fixture-model',7,300,'0.75');").unwrap();
        assert_eq!(repair_file(&db, &path, &cursor).unwrap(), (0, 1));
        assert_eq!(repair_file(&db, &path, &cursor).unwrap(), (0, 0));
        let row: (u32,u32,u32,String) = db.conn.lock().unwrap().query_row("SELECT (SELECT COUNT(*) FROM proxy_request_logs),request_count,cache_read_tokens,total_cost_usd FROM usage_daily_rollups", [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?))).unwrap();
        assert_eq!(row, (0, 7, 300, "0.75".into()));
    }

    #[test]
    fn retained_repair_marker_failure_rolls_back_every_candidate() {
        let db = Database::memory().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("session.jsonl");
        fixture(&db, &path);
        let first = fs::read_to_string(&path).unwrap();
        fs::write(
            &path,
            format!(
                "{first}{}",
                first.replace("repair-fixture", "second-fixture")
            ),
        )
        .unwrap();
        sync_single_file(&db, &path, None).unwrap();
        db.conn.lock().unwrap().execute_batch("UPDATE proxy_request_logs SET output_tokens=1,cache_read_tokens=0;
            CREATE TRIGGER reject_repair BEFORE INSERT ON settings BEGIN SELECT RAISE(ABORT,'fixture failure'); END;").unwrap();
        let cursor = load_sync_cursors(&db).unwrap()[path.to_string_lossy().as_ref()];
        assert!(repair_file(&db, &path, &cursor).is_err());
        let reads: u32 = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT SUM(cache_read_tokens) FROM proxy_request_logs",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(reads, 0);
        db.conn
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER reject_repair")
            .unwrap();
        assert_eq!(repair_file(&db, &path, &cursor).unwrap(), (2, 0));
        assert_eq!(repair_file(&db, &path, &cursor).unwrap(), (0, 0));
    }

    #[test]
    fn retained_repair_sync_entry_isolated_preserves_forward_progress_on_repair_failure() {
        const CHILD: &str = "VARY_RETAINED_REPAIR_FIXTURE";
        let Some(home) = std::env::var_os(CHILD) else {
            let directory = tempfile::tempdir().unwrap();
            let home = directory.path().canonicalize().unwrap();
            fs::write(home.join("repair-fixture.marker"), []).unwrap();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["retained_repair_sync_entry_isolated_preserves_forward_progress_on_repair_failure", "--nocapture"])
                .env(CHILD, &home)
                .env("CC_SWITCH_TEST_HOME", &home)
                .env("HOME", &home)
                .env("USERPROFILE", &home)
                .status().unwrap();
            assert!(status.success());
            return;
        };
        let home = PathBuf::from(home);
        assert!(home.starts_with(std::env::temp_dir().canonicalize().unwrap()));
        assert!(home.join("repair-fixture.marker").is_file());
        let projects = get_claude_config_dir().join("projects/fixture-project");
        assert!(projects.starts_with(&home));
        fs::create_dir_all(&projects).unwrap();
        let path = projects.join("session.jsonl");
        let db = Database::memory().unwrap();
        fixture(&db, &path);
        let mut data = fs::read(&path).unwrap();
        let snapshot = serde_json::json!({"type":"assistant","sessionId":"fixture-session",
            "timestamp":"2026-12-15T00:01:00Z","message":{"id":"appended-fixture",
            "model":"fixture-model","usage":{"input_tokens":1,"output_tokens":2}}});
        data.extend_from_slice(format!("{snapshot}\n").as_bytes());
        fs::write(&path, &data).unwrap();
        let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.set_times(
            std::fs::FileTimes::new()
                .set_modified(SystemTime::now() + std::time::Duration::from_secs(2)),
        )
        .unwrap();
        db.conn.lock().unwrap().execute_batch("CREATE TRIGGER reject_repair BEFORE INSERT ON settings BEGIN SELECT RAISE(ABORT,'fixture failure'); END;").unwrap();
        let first = sync_claude_session_logs(&db).unwrap();
        assert_eq!(first.imported, 1);
        assert_eq!(
            first.errors,
            ["Claude retained usage repair failed; unchanged rows will be retried"]
        );
        let reads: u32 = db.conn.lock().unwrap().query_row("SELECT cache_read_tokens FROM proxy_request_logs WHERE request_id='session:repair-fixture'", [], |row| row.get(0)).unwrap();
        assert_eq!(reads, 0);
        db.conn
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER reject_repair")
            .unwrap();
        let retry = sync_claude_session_logs(&db).unwrap();
        assert_eq!(retry.imported, 1);
        assert!(retry.errors.is_empty());
        assert_eq!(sync_claude_session_logs(&db).unwrap().imported, 0);
        let summary = db
            .get_usage_summary(None, None, Some("claude"), None, None)
            .unwrap();
        assert_eq!(summary.total_requests, 2);
        assert_eq!(summary.total_cache_read_tokens, 12_800);
        assert_eq!(fs::read(&path).unwrap(), data);
    }
}

pub(super) fn repair_file(
    db: &Database,
    path: &Path,
    cursor: &SyncCursor,
) -> Result<(u32, u32), AppError> {
    let (Some(offset), Some(fingerprint)) = (cursor.last_byte_offset, cursor.last_tail_fingerprint)
    else {
        return Ok((0, 1));
    };
    if !(1..=32 * 1024 * 1024).contains(&offset) {
        return Ok((0, 1));
    }
    let marker = format!(
        "claude_usage_snapshot_repair_v3:{:x}",
        Sha256::digest(path.to_string_lossy().as_bytes())
    );
    if db.get_setting(&marker)?.is_some() {
        return Ok((0, 0));
    }
    let io_error = |_| AppError::Config("Unable to read retained Claude usage source".into());
    let mut file = fs::File::open(path).map_err(io_error)?;
    if file.metadata().map_err(io_error)?.len() < offset as u64
        || claude_tail_fingerprint(&read_tail_before(&mut file, offset)?) != fingerprint
    {
        return Ok((0, 1));
    }
    file.seek(SeekFrom::Start(0)).map_err(io_error)?;
    let mut data = Vec::with_capacity(offset as usize);
    file.take(offset as u64)
        .read_to_end(&mut data)
        .map_err(io_error)?;
    if data.len() != offset as usize
        || !data.ends_with(b"\n")
        || claude_tail_fingerprint(
            &data[data.len().saturating_sub(TAIL_FINGERPRINT_BYTES as usize)..],
        ) != fingerprint
    {
        return Ok((0, 1));
    }
    let mut snapshots: HashMap<String, Vec<ParsedAssistantUsage>> = HashMap::new();
    let mut scopes = HashMap::new();
    let nested = native_subagent_path(path);
    for (index, line) in data.split(|byte| *byte == b'\n').enumerate() {
        if index >= 50_000 {
            return Ok((0, 1));
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(line) else {
            return Ok((0, 1));
        };
        if value["type"] != "assistant" {
            continue;
        }
        let message = &value["message"];
        if !message["usage"].is_object() {
            continue;
        }
        let Some(mut parsed) = parse_snapshot(&value) else {
            return Ok((0, 1));
        };
        if let Some((parent, _)) = &nested {
            parsed.session_id = Some(parent.clone());
        }
        if let Some(scope) = varyai_backend::services::usage_scope::UsageScope::native_claude(
            &value,
            nested.as_ref().map(|(_, id)| id.as_str()),
        ) {
            scopes.insert(parsed.message_id.clone(), scope);
        }
        snapshots
            .entry(parsed.message_id.clone())
            .or_default()
            .push(parsed);
    }
    let conn = lock_conn!(db.conn);
    let tx = conn.unchecked_transaction()?;
    let unchanged_cursor: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM session_log_sync WHERE file_path=?1
         AND last_byte_offset=?2 AND last_tail_fingerprint=?3)",
        rusqlite::params![path.to_string_lossy().as_ref(), offset, fingerprint],
        |row| row.get(0),
    )?;
    if !unchanged_cursor {
        return Ok((0, 1));
    }
    let mut updated = 0;
    let mut skipped = 0;
    for (message_id, rows) in snapshots {
        // Only retained journals with verified cursors may repair skipped imports.
        // Prefer the final cumulative snapshot; never synthesize a new ledger row.
        if let Some(best) = rows.last().filter(|best| {
            rows.iter().all(|row| {
                row.model == best.model
                    && row.session_id == best.session_id
                    && counters(row)
                        .iter()
                        .zip(counters(best))
                        .all(|(old, new)| *old <= new)
            })
        }) {
            if let (Some(session), Some(timestamp)) =
                (best.session_id.as_deref(), snapshot_timestamp(best))
            {
                let key = DedupKey {
                    app_type: "claude",
                    model: &best.model,
                    input_tokens: best.input_tokens,
                    output_tokens: best.output_tokens,
                    cache_read_tokens: best.cache_read_tokens,
                    cache_creation_tokens: best.cache_creation_tokens,
                    created_at: timestamp,
                };
                updated += u32::from(reconcile_proxy_session(&tx, &key, session)?);
                if let Some(scope) = scopes.get(&message_id) {
                    varyai_backend::services::usage_stats::record_native_usage_scope(
                        &tx,
                        &format!("session:{message_id}"),
                        &key,
                        scope,
                    )?;
                }
            }
        }
        let request_id = format!(
            "{}{}",
            varyai_backend::proxy::usage::parser::SESSION_REQUEST_ID_PREFIX,
            message_id
        );
        let existing = tx.query_row(
            "SELECT model,session_id,created_at,input_tokens,output_tokens,cache_read_tokens,cache_creation_tokens
             FROM proxy_request_logs WHERE request_id=?1 AND app_type='claude'
               AND provider_id='_session' AND data_source='session_log'",
            [&request_id],
            |row| Ok((row.get::<_,String>(0)?, row.get::<_,Option<String>>(1)?, row.get::<_,i64>(2)?,
                [row.get::<_,u32>(3)?,row.get(4)?,row.get(5)?,row.get(6)?])),
        ).optional()?;
        let Some((model, Some(session), timestamp, counts)) = existing else {
            skipped += 1;
            continue;
        };
        if rows
            .iter()
            .any(|row| row.model != model || row.session_id.as_deref() != Some(&session))
        {
            skipped += 1;
            continue;
        }
        let witness = rows
            .iter()
            .position(|row| counters(row) == counts && snapshot_timestamp(row) == Some(timestamp));
        let Some(witness) = witness else {
            skipped += 1;
            continue;
        };
        let mut best = &rows[witness];
        for row in &rows[witness + 1..] {
            if snapshot_timestamp(row).is_some_and(|time| time >= timestamp)
                && counters(row)
                    .iter()
                    .zip(counters(best))
                    .all(|(next, previous)| *next >= previous)
            {
                best = row;
            }
        }
        if counters(best) != counts {
            let key = DedupKey {
                app_type: "claude",
                model: &best.model,
                input_tokens: best.input_tokens,
                output_tokens: best.output_tokens,
                cache_read_tokens: best.cache_read_tokens,
                cache_creation_tokens: best.cache_creation_tokens,
                created_at: timestamp,
            };
            if has_matching_proxy_usage_log(&tx, &key)? {
                skipped += 1;
                continue;
            }
            let usage = TokenUsage {
                input_tokens: best.input_tokens,
                output_tokens: best.output_tokens,
                cache_read_tokens: best.cache_read_tokens,
                cache_creation_tokens: best.cache_creation_tokens,
                ..Default::default()
            };
            let costs = find_model_pricing_for_session(&tx, &best.model)
                .map(|pricing| CostCalculator::calculate(&usage, &pricing, Decimal::ONE));
            let values = costs
                .map(|costs| {
                    [
                        costs.input_cost,
                        costs.output_cost,
                        costs.cache_read_cost,
                        costs.cache_creation_cost,
                        costs.total_cost,
                    ]
                })
                .unwrap_or([Decimal::ZERO; 5])
                .map(|cost| cost.to_string());
            updated += tx.execute(
                "UPDATE proxy_request_logs SET input_tokens=?1,output_tokens=?2,
                 cache_read_tokens=?3,cache_creation_tokens=?4,input_cost_usd=?5,
                 output_cost_usd=?6,cache_read_cost_usd=?7,cache_creation_cost_usd=?8,
                 total_cost_usd=?9 WHERE request_id=?10 AND app_type='claude'
                   AND provider_id='_session' AND data_source='session_log'
                   AND model=?11 AND session_id=?12 AND created_at=?13
                   AND input_tokens=?14 AND output_tokens=?15
                   AND cache_read_tokens=?16 AND cache_creation_tokens=?17",
                rusqlite::params![
                    best.input_tokens,
                    best.output_tokens,
                    best.cache_read_tokens,
                    best.cache_creation_tokens,
                    values[0],
                    values[1],
                    values[2],
                    values[3],
                    values[4],
                    request_id,
                    model,
                    session,
                    timestamp,
                    counts[0],
                    counts[1],
                    counts[2],
                    counts[3]
                ],
            )? as u32;
        }
    }
    tx.execute(
        "INSERT OR REPLACE INTO settings(key,value) VALUES(?1,'complete')",
        [&marker],
    )?;
    tx.commit()?;
    Ok((updated, skipped))
}

fn counters(row: &ParsedAssistantUsage) -> [u32; 4] {
    [
        row.input_tokens,
        row.output_tokens,
        row.cache_read_tokens,
        row.cache_creation_tokens,
    ]
}

fn snapshot_timestamp(row: &ParsedAssistantUsage) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(row.timestamp.as_deref()?)
        .ok()
        .map(|time| time.timestamp())
}

fn parse_snapshot(value: &serde_json::Value) -> Option<ParsedAssistantUsage> {
    let message = &value["message"];
    let usage = &message["usage"];
    let number = |field: &str| match usage.get(field) {
        Some(value) => u32::try_from(value.as_u64()?).ok(),
        None => Some(0),
    };
    let timestamp = value["timestamp"].as_str()?;
    chrono::DateTime::parse_from_rfc3339(timestamp).ok()?;
    Some(ParsedAssistantUsage {
        message_id: message["id"].as_str()?.to_owned(),
        model: message["model"].as_str()?.to_owned(),
        session_id: Some(value["sessionId"].as_str()?.to_owned()),
        timestamp: Some(timestamp.to_owned()),
        input_tokens: number("input_tokens")?,
        output_tokens: number("output_tokens")?,
        cache_read_tokens: number("cache_read_input_tokens")?,
        cache_creation_tokens: number("cache_creation_input_tokens")?,
        stop_reason: message["stop_reason"].as_str().map(str::to_owned),
    })
}
