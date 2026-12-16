use super::*;
use serde_json::{json, Value};
use std::fs;
use varyai_backend::proxy::security::SecurityRuntimeConfig;

struct Fixture {
    root: tempfile::TempDir,
    agent: Agent,
    file: FileEntry,
    path: PathBuf,
    revision: String,
}

const ID: &str = "00000000-0000-4000-8000-000000000001";
const PROJECT: &str = "/private/fixture project";

impl Fixture {
    fn new(agent: Agent, lines: &[Value]) -> Self {
        let root = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        let path = match agent {
            Agent::Codex => root.path().join(format!("sessions/rollout-{ID}.jsonl")),
            Agent::Claude => root.path().join(format!("projects/private/{ID}.jsonl")),
            _ => panic!("unexpected native fixture format"),
        };
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let bytes = lines.iter().map(|v| format!("{v}\n")).collect::<String>();
        fs::write(&path, &bytes).unwrap();
        let (files, _) = walk(&store(root.path()).unwrap(), agent, root.path()).unwrap();
        Self {
            agent,
            file: files.into_iter().next().unwrap(),
            root,
            path,
            revision: digest(bytes.as_bytes()),
        }
    }
    fn markdown(&self, tools: bool) -> Result<String> {
        export::markdown(
            self.root.path(),
            self.agent,
            &self.file,
            &self.revision,
            tools,
            &SecurityRuntimeConfig::default(),
        )
        .map(|document| document.text)
    }
}

fn meta() -> Value {
    json!({"type":"session_meta","payload":{"id":ID,"cwd":PROJECT,"model_provider":"fixture-private-provider"}})
}
fn item(payload: Value) -> Value {
    json!({"type":"response_item","payload":payload})
}
fn claude(key: &str, parent: Option<&str>, role: &str, content: Value) -> Value {
    json!({"type":role,"uuid":key,"parentUuid":parent,"cwd":PROJECT,"sessionId":ID,"message":{"role":role,"content":content}})
}

#[test]
fn exports_complete_native_qa_and_only_opted_in_tool_records() {
    let token = format!("ghp_{}", "A".repeat(36));
    let question = format!("Public question {token} API_KEY='hidden assignment'\npassword: \"hidden password\"\n13800138000 in {PROJECT}");
    let command = "echo public-command --password secret-option";
    let tool_text = "public-result TOKEN=hidden-result";
    let img = "iVBORw0KGgo=";
    let long = format!("{}final-sentinel", "x".repeat(66000));
    let mut codex = vec![
        meta(),
        item(
            json!({"type":"message","role":"user","content":[{"type":"input_text","text":question},{"type":"input_image","image_url":format!("data:image/png;base64,{img}")}]}),
        ),
        item(json!({"type":"reasoning","summary":[{"text":"private-thought"}]})),
        item(
            json!({"type":"function_call","call_id":"private-call-id","name":"exec_command","arguments":json!({"cmd":command}).to_string()}),
        ),
        item(json!({"type":"function_call_output","call_id":"private-call-id","output":tool_text})),
    ];
    let mut claude_rows = vec![
        claude(
            "q",
            None,
            "user",
            json!([{"type":"text","text":question},{"type":"image","source":{"type":"base64","media_type":"image/png","data":img}}]),
        ),
        claude(
            "side",
            Some("q"),
            "assistant",
            json!("private-other-branch"),
        ),
        claude(
            "a",
            Some("q"),
            "assistant",
            json!([{"type":"thinking","thinking":"private-thought"},{"type":"tool_use","id":"private-call-id","name":"Bash","input":{"command":command}}]),
        ),
        claude(
            "r",
            Some("a"),
            "user",
            json!([{"type":"tool_result","tool_use_id":"private-call-id","content":[{"type":"text","text":tool_text},{"type":"image","source":{"data":img}},{"type":"thinking","thinking":"private-thought"}]}]),
        ),
    ];
    let mut parent = "r".to_string();
    for i in 0..43 {
        let next = i.to_string();
        let text = if i == 42 {
            long.as_str()
        } else {
            "public answer"
        };
        codex.push(item(json!({"type":"message","role":"assistant","content":[{"type":"output_text","text":text}]})));
        claude_rows.push(claude(&next, Some(&parent), "assistant", json!(text)));
        parent = next;
    }
    for fixture in [
        Fixture::new(Agent::Codex, &codex),
        Fixture::new(Agent::Claude, &claude_rows),
    ] {
        for tools in [false, true] {
            let output = fixture.markdown(tools).unwrap();
            assert!(output.contains("Public question") && output.contains(&long));
            assert_eq!(output.contains("public-result"), tools);
            assert_eq!(output.contains("public-command"), tools);
            for secret in [
                &token[..],
                "hidden assignment",
                "hidden password",
                "secret-option",
                "hidden-result",
                "13800138000",
                PROJECT,
                ID,
                "private-thought",
                "private-other-branch",
                "private-call-id",
                "fixture-private-provider",
                img,
            ] {
                assert!(!output.contains(secret), "private fixture value survived");
            }
        }
    }
}

#[test]
fn preview_counts_only_masked_spans_in_the_selected_native_export() {
    let question = "Literal <redacted> and API_KEY='synthetic value'\nphone 13800138000";
    let output = "password: synthetic password";
    for fixture in [
        Fixture::new(
            Agent::Codex,
            &[
                meta(),
                item(json!({"type":"message","role":"user","content":question})),
                item(
                    json!({"type":"reasoning","summary":[{"type":"summary_text","text":"private-summary"}],"encrypted_content":"private-envelope"}),
                ),
                item(json!({"type":"function_call_output","call_id":"fixture","output":output})),
            ],
        ),
        Fixture::new(
            Agent::Claude,
            &[
                claude("q", None, "user", json!(question)),
                claude(
                    "a",
                    Some("q"),
                    "assistant",
                    json!([{"type":"thinking","thinking":"private-summary","signature":"private-envelope"}]),
                ),
                claude(
                    "r",
                    Some("a"),
                    "user",
                    json!([{"type":"tool_result","tool_use_id":"fixture","content":output}]),
                ),
            ],
        ),
    ] {
        for (full, expected) in [(false, 2), (true, 3)] {
            let document = export::markdown(
                fixture.root.path(),
                fixture.agent,
                &fixture.file,
                &fixture.revision,
                full,
                &Default::default(),
            )
            .unwrap();
            assert_eq!(document.redactions, expected);
            assert_eq!(document.text.contains("## Thinking step"), full);
            assert_eq!(document.text.contains("## Historical tool record"), full);
            if full {
                assert!(
                    document.text.find("## Thinking step")
                        < document.text.find("## Historical tool record")
                );
            }
            for private in [
                "private-summary",
                "private-envelope",
                "synthetic value",
                "synthetic password",
                "13800138000",
            ] {
                assert!(!document.text.contains(private));
            }
            let path = fixture.root.path().join("export.md");
            export::write_markdown(&path, &document.text).unwrap();
            assert_eq!(fs::read_to_string(path).unwrap(), document.text);
        }
    }
}

#[test]
fn refuses_changed_partial_or_unverified_native_history() {
    let msg = item(json!({"type":"message","role":"user","content":"hello"}));
    let f = Fixture::new(Agent::Codex, &[meta(), msg.clone()]);
    fs::write(&f.path, format!("{}\n{msg}\n{msg}\n", meta())).unwrap();
    assert_eq!(f.markdown(false), Err(STALE));
    for bytes in [
        format!("{}\n{msg}", meta()),
        format!("{}\n{msg}\ninvalid\n", meta()),
    ] {
        fs::write(&f.path, &bytes).unwrap();
        assert!(export::markdown(
            f.root.path(),
            f.agent,
            &f.file,
            &digest(bytes.as_bytes()),
            false,
            &SecurityRuntimeConfig::default()
        )
        .is_err());
    }
    let mut head = meta();
    head["payload"]["history_mode"] = json!("paginated");
    head["ordinal"] = json!(0);
    let mut page = msg;
    page["ordinal"] = json!(1);
    assert!(Fixture::new(Agent::Codex, &[head, page])
        .markdown(false)
        .is_err());
    assert!(Fixture::new(
        Agent::Claude,
        &[claude("x", Some("absent"), "user", json!("suffix"))]
    )
    .markdown(true)
    .is_err());
}

#[test]
fn saves_only_to_the_exact_markdown_destination() {
    let tmp = tempfile::tempdir().unwrap();
    let md = tmp.path().join("fixture.md");
    fs::write(&md, "previous").unwrap();
    assert!(export::write_markdown(&tmp.path().join("fixture.jsonl"), "safe").is_err());
    assert_eq!(fs::read_to_string(&md).unwrap(), "previous");
    export::write_markdown(&md, "safe").unwrap();
    assert_eq!(fs::read_to_string(&md).unwrap(), "safe");
}

#[test]
fn adjacent_blocks_share_redaction_context_and_legacy_tool_bodies_stay_private() {
    for fixture in [
        Fixture::new(
            Agent::Codex,
            &[
                meta(),
                item(
                    json!({"type":"message","role":"user","content":[{"type":"input_text","text":"API_KEY="},{"type":"input_text","text":"split-fixture-value"}]}),
                ),
                item(
                    json!({"type":"message","role":"assistant","content":"[Historical tool result: id]\nlegacy-private-body [truncated]"}),
                ),
            ],
        ),
        Fixture::new(
            Agent::Claude,
            &[
                claude(
                    "q",
                    None,
                    "user",
                    json!([{"type":"text","text":"password:"},{"type":"text","text":"split-fixture-value"}]),
                ),
                claude(
                    "a",
                    Some("q"),
                    "assistant",
                    json!("[Historical tool result: id]\nlegacy-private-body [truncated]"),
                ),
            ],
        ),
    ] {
        let text = fixture.markdown(false).unwrap();
        assert!(!text.contains("split-fixture-value") && !text.contains("legacy-private-body"));
        assert_eq!(
            fixture.markdown(true),
            Err("sessionHistory.exportMenu.incomplete")
        );
    }
}

#[test]
fn rejects_oversize_entries_and_malformed_conversation_records() {
    let msg = |s: &str| item(json!({"type":"message","role":"user","content":s}));
    let too_long = "s".repeat(varyai_backend::services::tool_risk::sanitize::MAX_SOURCE_BYTES + 1);
    assert_eq!(
        Fixture::new(Agent::Codex, &[meta(), msg("first"), msg(&too_long)]).markdown(false),
        Err("sessionHistory.exportMenu.tooLarge")
    );
    let mut broken = claude("a", Some("q"), "assistant", json!("orphan"));
    broken.as_object_mut().unwrap().remove("uuid");
    assert_eq!(
        Fixture::new(
            Agent::Claude,
            &[claude("q", None, "user", json!("valid")), broken]
        )
        .markdown(false),
        Err("sessionHistory.exportMenu.unsupported")
    );
}

#[test]
fn codex_three_pages_export_only_the_verified_chain() {
    let mut head = meta();
    head["ordinal"] = json!(0);
    head["payload"]["history_mode"] = json!("paginated");
    let mut question = item(json!({"type":"message","role":"user","content":"Fixture question"}));
    question["ordinal"] = json!(1);
    let mut fixture = Fixture::new(Agent::Codex, &[head.clone(), question]);
    let root = fixture.root.path();
    let home = store(root).unwrap();
    let mut previous = ID.to_string();
    let mut size = fs::metadata(&fixture.path).unwrap().len();
    let mut next_ordinal = 2_usize;
    for (index, text) in ["Middle reply", "Last reply"].into_iter().enumerate() {
        head["ordinal"] = json!(next_ordinal);
        head["payload"]["history_base"] = json!({
            "thread_id": previous,
            "end_ordinal_exclusive": next_ordinal,
            "end_byte_offset": size
        });
        previous = Uuid::new_v4().to_string();
        let mut answer = item(json!({"type":"message","role":"assistant","content":text}));
        answer["ordinal"] = json!(next_ordinal + 1);
        next_ordinal += 2;
        let path = root.join(format!("sessions/rollout-{ID}_{previous}.jsonl"));
        let bytes = format!("{head}\n{answer}\n");
        size = bytes.len() as u64;
        fs::write(&path, bytes).unwrap();
        if index == 0 {
            compression::pack_fixture(&path);
        }
    }
    let state = rusqlite::Connection::open(
        root.join(varyai_backend::codex_state_db::CODEX_STATE_DB_FILENAME),
    )
    .unwrap();
    state
        .execute_batch("CREATE TABLE threads(id TEXT, history_mode TEXT, model_provider TEXT)")
        .unwrap();
    state
        .execute(
            "INSERT INTO threads VALUES (?1,'paginated','fixture')",
            [ID],
        )
        .unwrap();
    let projection = rusqlite::Connection::open(root.join("thread_history_1.sqlite")).unwrap();
    projection.execute_batch("CREATE TABLE thread_history_projection_state(thread_id TEXT, next_rollout_ordinal INTEGER, next_rollout_byte_offset INTEGER)").unwrap();
    projection
        .execute(
            "INSERT INTO thread_history_projection_state VALUES (?1,?2,?3)",
            rusqlite::params![previous, next_ordinal, size],
        )
        .unwrap();
    let read = || walk(&home, Agent::Codex, root).unwrap().0.pop().unwrap();
    fixture.file = read();
    fixture.revision = load_snapshot(Agent::Codex, root, &home, &fixture.file, None)
        .unwrap()
        .1;
    let markdown = fixture.markdown(false).unwrap();
    assert!(markdown.contains("Fixture question"));
    assert!(markdown.contains("Middle reply") && markdown.contains("Last reply"));
    let branch = root.join(format!("sessions/rollout-{ID}_{}.jsonl", Uuid::new_v4()));
    fs::write(branch, format!("{head}\n")).unwrap();
    assert!(load_snapshot(Agent::Codex, root, &home, &read(), None).is_err());
}

#[test]
fn verified_paginated_projection_must_match_the_complete_native_file() {
    let mut head = meta();
    head["payload"]["history_mode"] = json!("paginated");
    head["ordinal"] = json!(0);
    let mut msg = item(json!({"type":"message","role":"user","content":"whole fixture"}));
    msg["ordinal"] = json!(1);
    let f = Fixture::new(Agent::Codex, &[head, msg]);
    let db = rusqlite::Connection::open(
        f.root
            .path()
            .join(varyai_backend::codex_state_db::CODEX_STATE_DB_FILENAME),
    )
    .unwrap();
    db.execute_batch("CREATE TABLE threads(id TEXT, history_mode TEXT, model_provider TEXT)")
        .unwrap();
    db.execute(
        "INSERT INTO threads VALUES (?1, 'paginated', 'fixture')",
        [ID],
    )
    .unwrap();
    let projection =
        rusqlite::Connection::open(f.root.path().join("thread_history_1.sqlite")).unwrap();
    projection.execute_batch("CREATE TABLE thread_history_projection_state(thread_id TEXT, next_rollout_ordinal INTEGER, next_rollout_byte_offset INTEGER)").unwrap();
    projection
        .execute(
            "INSERT INTO thread_history_projection_state VALUES (?1,2,?2)",
            rusqlite::params![ID, fs::metadata(&f.path).unwrap().len()],
        )
        .unwrap();
    assert!(f.markdown(false).unwrap().contains("whole fixture"));
    projection
        .execute(
            "UPDATE thread_history_projection_state SET next_rollout_ordinal=3",
            [],
        )
        .unwrap();
    assert_eq!(
        f.markdown(false),
        Err("sessionHistory.exportMenu.incomplete")
    );
}

#[test]
fn export_command_checks_consent_and_recycle_bin_in_disposable_homes() {
    const RUN: &str = "VARY_HISTORY_EXPORT_FIXTURE";
    let Some(root) = std::env::var_os(RUN) else {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        fs::write(root.join("export-test.marker"), []).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "session_manager::history::export_tests::export_command_checks_consent_and_recycle_bin_in_disposable_homes"])
            .env(RUN, &root).env("CC_SWITCH_TEST_HOME", &root)
            .env("CODEX_HOME",root.join("codex")).env("CLAUDE_CONFIG_DIR",root.join("claude"))
            .env_remove("CODEX_SQLITE_HOME").status().unwrap();
        assert!(status.success());
        return;
    };
    let root = PathBuf::from(root);
    assert!(root.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    assert!(root.join("export-test.marker").is_file());
    assert!(varyai_backend::config::get_device_config_dir().starts_with(&root));
    varyai_backend::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    for (agent, name) in [(Agent::Codex, "codex"), (Agent::Claude, "claude")] {
        let home = agent.home().unwrap();
        assert_eq!(home, root.join(name));
        let path = match agent {
            Agent::Codex => home.join(format!("sessions/rollout-{ID}.jsonl")),
            Agent::Claude => home.join(format!("projects/sample/{ID}.jsonl")),
            _ => panic!("unexpected native fixture format"),
        };
        let bytes = native::encode(
            agent,
            ID,
            PROJECT,
            "test",
            &[Turn::text(
                "user",
                "visible fixture API_KEY=synthetic-export-value",
                "",
            )],
        )
        .unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, &bytes).unwrap();
        let file = walk(&store(&home).unwrap(), agent, &home)
            .unwrap()
            .0
            .pop()
            .unwrap();
        let r = Reference {
            agent,
            key: file.key,
        };
        let export = || {
            tauri::async_runtime::block_on(export::native_history_markdown(
                r.clone(),
                digest(&bytes),
                false,
            ))
        };
        let preview = || {
            tauri::async_runtime::block_on(export::preview_native_history_markdown(
                r.clone(),
                digest(&bytes),
                false,
            ))
        };
        assert_eq!(preview(), Err("sessionHistory.denied"));
        assert_eq!(export(), Err("sessionHistory.denied"));
        let scope = digest(home.to_str().unwrap().as_bytes());
        super::super::access::update(agent, Some(&scope)).unwrap();
        assert_eq!(preview(), Ok(1));
        let copied = export().unwrap();
        assert!(copied.contains("visible fixture") && !copied.contains("synthetic-export-value"));
        if agent == Agent::Codex {
            assert_eq!(
                trash::move_sessions(agent, vec![r.clone()]),
                Err("sessionHistory.nativeActive")
            );
            assert!(trash::list(agent, |_| String::new())
                .unwrap()
                .entries
                .is_empty());
        } else {
            trash::move_sessions(agent, vec![r.clone()]).unwrap();
            let local = trash::list(agent, |_| String::new())
                .unwrap()
                .entries
                .remove(0);
            assert_eq!(local.cleanup_effect, trash::Effect::VaryOnly);
            trash::restore(local.reference).unwrap();
        }
        assert_eq!(fs::read(&path).unwrap(), bytes);
        trash_tests::idle(&path);
        trash::move_sessions(agent, vec![r.clone()]).unwrap();
        assert!(!path.exists());
        assert_eq!(preview(), Err(STALE));
        assert_eq!(export(), Err(STALE));
        let receipt = trash::list(agent, |_| String::new())
            .unwrap()
            .entries
            .remove(0)
            .reference;
        trash::restore(receipt).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(preview(), Ok(1));
        assert!(export().unwrap().contains("visible fixture"));
        super::super::access::update(agent, None).unwrap();
        assert_eq!(preview(), Err("sessionHistory.denied"));
        assert_eq!(export(), Err("sessionHistory.denied"));
    }
}

#[test]
fn redaction_count_measures_new_masks_not_literal_placeholders_or_overlapping_rules() {
    use varyai_backend::services::tool_risk::sanitize::transcript::redact_transcript_text;
    let token = format!("ghp_{}", "B".repeat(36));
    for (text, expected) in [
        (format!("API_KEY='{token}'"), 1),
        (format!("{token} and {token}"), 2),
        ("literal <redacted> and abc".into(), 0),
        ("password: '<redacted>'".into(), 0),
        ("token:".into(), 0),
        ("password: [13800138000, fixture@example.com]".into(), 1),
    ] {
        let (safe, count) = redact_transcript_text(&text, &Default::default()).unwrap();
        assert_eq!(count, expected);
        assert!(
            !safe.contains(&token)
                && !safe.contains("13800138000")
                && !safe.contains("fixture@example.com")
        );
    }
}

#[test]
fn hidden_steps_preserve_redaction_context_between_text_blocks() {
    let f = Fixture::new(
        Agent::Claude,
        &[
            claude("q", None, "user", json!("Ask")),
            claude(
                "a",
                Some("q"),
                "assistant",
                json!([
                    {"type":"text","text":"password:"},
                    {"type":"redacted_thinking","data":"opaque-fixture"},
                    {"type":"text","text":"synthetic-secret"}
                ]),
            ),
        ],
    );
    for full in [false, true] {
        let text = f.markdown(full).unwrap();
        assert!(!text.contains("synthetic-secret") && !text.contains("opaque-fixture"));
        assert_eq!(text.contains("## Thinking step"), full);
    }
}
