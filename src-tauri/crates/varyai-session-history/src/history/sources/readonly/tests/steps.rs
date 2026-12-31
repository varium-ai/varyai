use super::*;
use serde_json::json;

#[test]
#[serial_test::serial]
fn gemini_projects_saved_activity_for_json_and_journal() {
    varyai_backend::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    for journal in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let home = store(root).unwrap();
        let messages = [
            json!({"id":"u", "type":"user", "content":"Question"}),
            json!({"id":"a", "type":"gemini", "content":"Answer", "thoughts":[{"subject":"Hidden title", "description":"Hidden reasoning"}], "toolCalls":[
                {"id":"old", "name":"old_tool", "status":"scheduled"}
            ]}),
        ];
        let calls = json!([
            {"id":"r", "name":"read_file", "status":"success", "args":{"file_path":"C:\\fixture\\example.txt"}, "result":"Hidden result"},
            {"id":"e", "name":"replace", "status":"error", "args":{"file_path":"/fixture/edit.txt", "old_string":"Hidden input"}},
            {"id":"p", "name":"run_shell_command", "status":"scheduled", "args":{"command":"Hidden command"}},
            {"id":"b", "name":"run_shell_command", "status":"success", "args":{"command":"printf fixture"}, "result":[{"functionResponse":{"id":"wrong","name":"run_shell_command","response":{"output":"Hidden result"}}},{"functionResponse":{"id":"b","name":"run_shell_command","response":{"output":"fixture output"}}}]},
            {"id":"bad", "name":"invalid name", "status":"success"}
        ]);
        if journal {
            fixture(
                root,
                "tmp/project/chats/session-one.jsonl",
                [
                    json!({"sessionId":"one"}),
                    messages[0].clone(),
                    messages[1].clone(),
                    json!({"$patch":{"id":"a", "toolCalls":calls}}),
                ]
                .iter()
                .map(|row| format!("{row}\n"))
                .collect::<String>(),
            );
        } else {
            let mut messages = messages;
            messages[1]["toolCalls"] = calls;
            fixture(
                root,
                "tmp/project/chats/session-one.json",
                json!({"sessionId":"one", "messages":messages}).to_string(),
            );
        }
        let rows = entries(Agent::Gemini, root, &home).unwrap().0;
        let (parsed, _) = load(Agent::Gemini, root, &home, &rows[0], None).unwrap();
        let view = serde_json::to_value(images::messages(parsed.turns.into_iter(), &[])).unwrap();
        assert_eq!(view[1]["text"], "Answer");
        assert_eq!(
            view[1]["steps"],
            json!([
                {"kind":"thinking"},
                {"kind":"toolCall", "name":"read_file", "callIndex":0, "detail":"example.txt"},
                {"kind":"toolResult", "name":"read_file", "callIndex":0, "failed":false},
                {"kind":"toolCall", "name":"replace", "callIndex":1, "detail":"edit.txt"},
                {"kind":"toolResult", "name":"replace", "callIndex":1, "failed":true},
                {"kind":"toolCall", "name":"run_shell_command", "callIndex":2, "command":"Hidden command"},
                {"kind":"toolCall", "name":"run_shell_command", "callIndex":3, "command":"printf fixture"},
                {"kind":"toolResult", "name":"run_shell_command", "callIndex":3, "failed":false, "output":"fixture output"}
            ])
        );
        assert!(!view.to_string().contains("Hidden result"));
        assert!(!view.to_string().contains("Hidden reasoning"));
    }
}

pub(super) fn verify(agent: &str, parsed: native::Parsed, answer: &str, failed: bool) {
    let messages = serde_json::to_value(images::messages(parsed.turns.into_iter(), &[])).unwrap();
    assert_eq!(messages.as_array().unwrap().len(), 2, "{agent}");
    assert_eq!(messages[1]["text"], answer);
    let steps = messages[1]["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 4);
    assert!(steps.contains(&json!({"kind":"thinking"})));
    assert!(steps.contains(&json!({"kind":"progress","text":"Checking"})));
    let call = steps
        .iter()
        .find(|s| s["kind"] == "toolCall" && s["name"] == "Read")
        .unwrap();
    let result = steps
        .iter()
        .find(|s| s["kind"] == "toolResult" && s["name"] == "Read")
        .unwrap();
    assert!(call["callIndex"].is_u64());
    assert_eq!(call["callIndex"], result["callIndex"]);
    assert_eq!(result["failed"], failed);
    assert!(!messages.to_string().contains("private"));
}

#[test]
fn buddy_and_kimi_native_steps() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = store(root).unwrap();
    fixture(
        root,
        "projects/work/one.jsonl",
        r#"{"sessionId":"one","type":"message","role":"user","content":"Question"}
{"sessionId":"one","type":"reasoning","rawContent":"private"}
{"sessionId":"one","type":"message","role":"assistant","content":"Checking"}
{"sessionId":"one","type":"function_call","callId":"a","name":"Read","arguments":"private"}
{"sessionId":"one","type":"function_call_result","callId":"a","name":"Read","status":"failed","output":"private"}
{"sessionId":"one","type":"function_call","callId":"b","name":"Hidden","isSidechain":true}
{"sessionId":"one","type":"message","role":"assistant","content":"Answer"}
"#,
    );
    fixture(
        root,
        "sessions/work/one/state.json",
        r#"{"id":"one","cwd":"/fixture"}"#,
    );
    fixture(
        root,
        "sessions/work/one/agents/main/wire.jsonl",
        r#"{"type":"turn.prompt","origin":{"kind":"user"},"input":"Question"}
{"type":"context.append_loop_event","event":{"type":"content.part","part":{"type":"think","think":"private"}}}
{"type":"context.append_loop_event","event":{"type":"content.part","part":{"type":"text","text":"Checking"}}}
{"type":"context.append_loop_event","agentId":"other","event":{"type":"tool.call","toolCallId":"hidden","name":"Hidden"}}
{"type":"context.append_loop_event","event":{"type":"tool.call","toolCallId":"a","uuid":"c","name":"Read","args":"private"}}
{"type":"context.append_loop_event","event":{"type":"tool.result","parentUuid":"bad","toolCallId":"a","result":{"isError":false}}}
{"type":"context.append_loop_event","event":{"type":"tool.result","parentUuid":"c","toolCallId":"a","result":{"isError":true,"output":"private"}}}
{"type":"context.append_loop_event","event":{"type":"content.part","part":{"type":"text","text":"Answer"}}}
"#,
    );
    for agent in [Agent::Workbuddy, Agent::WorkbuddyAi, Agent::Kimi] {
        let rows = entries(agent, root, &home).unwrap().0;
        let parsed = load(agent, root, &home, &rows[0], None).unwrap().0;
        verify(&format!("{agent:?}"), parsed, "Answer", true);
    }
}

#[test]
fn t3_activity_is_bound_to_the_message_run() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let db = rusqlite::Connection::open(root.join("statev2.sqlite")).unwrap();
    db.execute_batch(r#"
      CREATE TABLE orchestration_v2_projection_threads(thread_id,title,updated_at,deleted_at,payload_json,project_id);
      CREATE TABLE projection_projects(project_id,workspace_root);
      INSERT INTO projection_projects VALUES('p','project');
      INSERT INTO orchestration_v2_projection_threads VALUES('one','Title',1,NULL,'{}','p');
      CREATE TABLE orchestration_v2_projection_messages(thread_id,message_id,created_at,role,payload_json,run_id);
      INSERT INTO orchestration_v2_projection_messages VALUES
        ('one','u',1,'user','{"text":"Question"}','r'),
        ('one','p',2,'assistant','{"text":"Checking"}','r'),
        ('one','a',3,'assistant','{"text":"Answer"}','r');
      CREATE TABLE orchestration_v2_projection_turn_items(thread_id,run_id,ordinal,type,status,payload_json,parent_item_id);
      INSERT INTO orchestration_v2_projection_turn_items VALUES
        ('one','r',1,'reasoning','completed','{"text":"private"}',NULL),
        ('one','r',2,'assistant_message','completed','{"messageId":"p"}',NULL),
        ('one','other',3,'command_execution','completed','{}',NULL),
        ('other','r',3,'command_execution','completed','{}',NULL),
        ('one','r',3,'dynamic_tool','failed','{"toolName":"Read","input":"private"}',NULL),
        ('one','r',4,'assistant_message','completed','{"messageId":"a"}',NULL);
    "#).unwrap();
    drop(db);
    let home = store(&root).unwrap();
    let agent = Agent::T3code;
    let rows = entries(agent, &root, &home).unwrap().0;
    verify(
        "t3",
        load(agent, &root, &home, &rows[0], None).unwrap().0,
        "Answer",
        true,
    );
}

#[test]
#[serial_test::serial]
fn t3_projects_saved_command_and_output_with_redaction() {
    use varyai_backend::proxy::security::runtime::set_security_runtime_for_test;

    set_security_runtime_for_test(Default::default());
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let db = rusqlite::Connection::open(root.join("statev2.sqlite")).unwrap();
    db.execute_batch(r#"
      CREATE TABLE orchestration_v2_projection_threads(thread_id,title,updated_at,deleted_at,payload_json,project_id);
      CREATE TABLE projection_projects(project_id,workspace_root);
      INSERT INTO projection_projects VALUES('p','project');
      INSERT INTO orchestration_v2_projection_threads VALUES('one','Title',1,NULL,'{}','p');
      CREATE TABLE orchestration_v2_projection_messages(thread_id,message_id,created_at,role,payload_json,run_id);
      INSERT INTO orchestration_v2_projection_messages VALUES
        ('one','u',1,'user','{"text":"Question"}','run'),
        ('one','a',2,'assistant','{"text":"Answer"}','run');
      CREATE TABLE orchestration_v2_projection_turn_items(thread_id,run_id,ordinal,type,status,payload_json,parent_item_id);
      INSERT INTO orchestration_v2_projection_turn_items VALUES
        ('one','run',1,'command_execution','completed','{"title":null,"input":"printf fixture","output":"fixture result\nTOKEN=fixture-hidden-one"}',NULL),
        ('one','run',2,'command_execution','failed','{"input":"API_KEY=fixture-hidden-two","output":{"unsupported":"omit-object"}}',NULL),
        ('other','run',3,'command_execution','completed','{"input":"other-thread","output":"omit-other-thread"}',NULL),
        ('one','other',3,'command_execution','completed','{"input":"other-run","output":"omit-other-run"}',NULL),
        ('one','run',4,'assistant_message','completed','{"messageId":"a"}',NULL);
    "#).unwrap();
    drop(db);
    let home = store(&root).unwrap();
    let agent = Agent::T3code;
    let rows = entries(agent, &root, &home).unwrap().0;
    let parsed = load(agent, &root, &home, &rows[0], None).unwrap().0;
    let view = serde_json::to_value(images::messages(parsed.turns.into_iter(), &[])).unwrap();
    assert_eq!(view[1]["text"], "Answer");
    let steps = view[1]["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 4);
    assert_eq!(steps[0]["command"], "printf fixture");
    assert_eq!(steps[1]["output"], "fixture result\nTOKEN=<redacted>");
    assert_eq!(steps[2]["command"], "API_KEY=<redacted>");
    assert_eq!(steps[3]["failed"], true);
    assert!(steps[3].get("output").is_none());
    assert!(!view.to_string().contains("fixture-hidden"));
    assert!(!view.to_string().contains("omit-"));
}

#[test]
#[serial_test::serial]
fn kimi_projects_saved_shell_commands_and_only_their_matched_results() {
    use varyai_backend::proxy::security::runtime::set_security_runtime_for_test;

    set_security_runtime_for_test(Default::default());
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fixture(root, "sessions/work/one/state.json", r#"{"id":"one"}"#);
    fixture(
        root,
        "sessions/work/one/agents/main/wire.jsonl",
        r#"{"type":"turn.prompt","origin":{"kind":"user"},"input":"Question"}
{"type":"context.append_loop_event","event":{"type":"tool.call","uuid":"u1","toolCallId":"a","name":"Bash","args":{"command":"printf fixture"}}}
{"type":"context.append_loop_event","event":{"type":"tool.call","uuid":"u2","toolCallId":"b","name":"Shell","args":"{\"command\":\"TOKEN=fixture-hidden-one\"}"}}
{"type":"context.append_loop_event","event":{"type":"tool.result","parentUuid":"wrong","toolCallId":"a","result":{"output":"omit-wrong-parent"}}}
{"type":"context.append_loop_event","agentId":"child","event":{"type":"tool.result","parentUuid":"u1","toolCallId":"a","result":{"output":"omit-child-result"}}}
{"type":"context.append_loop_event","event":{"type":"tool.result","parentUuid":"u2","toolCallId":"b","result":{"isError":true,"output":[{"type":"text","text":"failed fixture"},{"type":"text","text":"PASSWORD=fixture-hidden-two"},{"type":"image","text":"omit-nontext"}]}}}
{"type":"context.append_loop_event","event":{"type":"tool.result","parentUuid":"u1","toolCallId":"a","result":{"isError":false,"output":"first fixture"}}}
{"type":"context.append_loop_event","event":{"type":"content.part","part":{"type":"text","text":"Answer"}}}
"#,
    );
    let home = store(root).unwrap();
    let rows = entries(Agent::Kimi, root, &home).unwrap().0;
    let parsed = load(Agent::Kimi, root, &home, &rows[0], None).unwrap().0;
    let view = serde_json::to_value(images::messages(parsed.turns.into_iter(), &[])).unwrap();
    assert_eq!(view[1]["text"], "Answer");
    let steps = view[1]["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 4);
    assert_eq!(steps[0]["command"], "printf fixture");
    assert_eq!(steps[1]["command"], "TOKEN=<redacted>");
    assert_eq!(steps[2]["callIndex"], steps[1]["callIndex"]);
    assert_eq!(steps[2]["output"], "failed fixture\nPASSWORD=<redacted>");
    assert_eq!(steps[2]["failed"], true);
    assert_eq!(steps[3]["callIndex"], steps[0]["callIndex"]);
    assert_eq!(steps[3]["output"], "first fixture");
    assert!(!view.to_string().contains("fixture-hidden"));
    assert!(!view.to_string().contains("omit-"));
}

#[test]
#[serial_test::serial]
fn regional_workbuddy_and_harness_project_shell_results() {
    use varyai_backend::proxy::security::runtime::set_security_runtime_for_test;

    set_security_runtime_for_test(Default::default());
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fixture(
        root,
        "projects/work/one.jsonl",
        r#"{"sessionId":"one","type":"message","role":"user","content":"Question"}
{"sessionId":"one","type":"function_call","callId":"a","name":"Bash","arguments":"{\"command\":\"printf fixture\"}"}
{"sessionId":"one","type":"function_call_result","callId":"a","status":"failed","output":{"type":"text","text":"fixture error"}}
{"sessionId":"one","type":"message","role":"assistant","content":"Answer"}
"#,
    );
    fixture(
        root,
        "sessions/work/session-two/session.v4.jsonl",
        r#"{"type":"session","id":"session-two"}
{"type":"user/message","data":{"source":{"kind":"user"},"content":[{"type":"text","text":"Question"}]}}
{"type":"tool/call","data":{"callId":"a","name":"bash","arguments":"{\"command\":\"printf fixture\"}"}}
{"type":"tool/result","data":{"message":{"role":"tool","toolCallId":"a","isError":true,"content":[{"type":"text","text":"fixture error"}]}}}
{"type":"assistant/message","data":{"message":{"role":"assistant","content":[{"type":"text","text":"Answer"}]}}}
"#,
    );
    let home = store(root).unwrap();
    for agent in [Agent::Workbuddy, Agent::WorkbuddyAi, Agent::DeepseekHarness] {
        let rows = entries(agent, root, &home).unwrap().0;
        assert_eq!(rows.len(), 1, "{agent:?}");
        let parsed = load(agent, root, &home, &rows[0], None).unwrap().0;
        let view = serde_json::to_value(images::messages(parsed.turns.into_iter(), &[])).unwrap();
        assert_eq!(view[1]["text"], "Answer", "{agent:?}");
        let steps = view[1]["steps"].as_array().unwrap();
        assert_eq!(steps[0]["command"], "printf fixture", "{agent:?}");
        assert_eq!(steps[1]["output"], "fixture error", "{agent:?}");
        assert_eq!(steps[1]["failed"], true, "{agent:?}");
    }
}

#[test]
#[serial_test::serial]
fn doubao_projects_local_command_results() {
    varyai_backend::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fixture(root,"Default/.doubaowork/agent_mode/workspace/.sessions/123/agents/m_first/system/trajectory.jsonl",r#"{"role":"user","content":"Question"}
{"role":"assistant","tool_calls":[{"type":"function","id":"call-1","function":{"name":"Bash","arguments":{"command":"printf fixture"}}}]}
{"role":"tool","tool_call_id":"other","content":"unmatched fixture"}
{"role":"tool","tool_call_id":"call-1","content":"fixture output"}
{"role":"assistant","content":"Answer"}
"#);
    let home = store(root).unwrap();
    let agent = Agent::DoubaoWork;
    let rows = entries(agent, root, &home).unwrap().0;
    let parsed = load(agent, root, &home, &rows[0], None).unwrap().0;
    let view = serde_json::to_value(images::messages(parsed.turns.into_iter(), &[])).unwrap();
    let steps = view[1]["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0]["command"], "printf fixture");
    assert_eq!(steps[1]["output"], "fixture output");
    assert!(!view.to_string().contains("unmatched fixture"));
}

fn desktop_parallel_journal() -> Vec<Value> {
    vec![
        json!({"type":"user","uuid":"u","message":{"role":"user","content":"Question"}}),
        json!({"type":"assistant","uuid":"a","parentUuid":"u","message":{"id":"batch","role":"assistant","content":[{"type":"tool_use","name":"mcp__visualize__read_me","id":"first"}]}}),
        json!({"type":"assistant","uuid":"b","parentUuid":"a","message":{"id":"batch","role":"assistant","content":[{"type":"tool_use","name":"mcp__workspace__bash","id":"second"}]}}),
        json!({"type":"user","uuid":"ra","parentUuid":"a","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"first","content":"omit-result"},{"type":"text","text":"omit-prompt"}]}}),
        json!({"type":"user","uuid":"rb","parentUuid":"b","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"second","content":"omit-result"}]}}),
        json!({"type":"assistant","uuid":"answer","parentUuid":"rb","message":{"role":"assistant","content":"Answer"}}),
    ]
}

fn desktop_parallel_steps(rows: Vec<Value>) -> Vec<Value> {
    let mut journal = String::new();
    for mut row in rows {
        row["sessionId"] = json!("session");
        journal.push_str(&row.to_string());
        journal.push('\n');
    }
    let mut parsed = native::Parsed::empty(false, None);
    files::project_branch(
        Agent::ClaudeDesktop,
        &mut parsed,
        journal.as_bytes(),
        true,
        "session",
        None,
    )
    .unwrap();
    assert_eq!(parsed.native_prompt_count, Some(1));
    let view = serde_json::to_value(images::messages(parsed.turns.into_iter(), &[])).unwrap();
    assert!(!view.to_string().contains("omit-"));
    assert_eq!(view[1]["text"], "Answer");
    view[1]["steps"].as_array().unwrap().clone()
}

#[test]
#[serial_test::serial]
fn cowork_discovery_and_failed_parallel_web_searches_survive_the_linked_journal() {
    varyai_backend::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = store(root).unwrap();
    let local = "45e50000-0000-4000-8000-000000000001";
    let cli = "10000000-0000-4000-8000-000000000002";
    let base = "local-agent-mode-sessions/acct/org";
    fixture(
        root,
        &format!("{base}/local_{local}.json"),
        json!({"sessionId":format!("local_{local}"),"cliSessionId":cli}).to_string(),
    );
    let mut rows = desktop_parallel_journal();
    for row in &mut rows[1..3] {
        let call = &mut row["message"]["content"][0];
        call["name"] = json!("WebSearch");
        call["input"] = json!({"query":"omit-query"});
    }
    for row in &mut rows[3..5] {
        row["message"]["content"][0]["is_error"] = json!(true);
    }
    rows[1]["parentUuid"] = json!("loaded");
    rows.splice(1..1,[
        json!({"type":"assistant","uuid":"load","parentUuid":"u","message":{"role":"assistant","content":[{"type":"tool_use","id":"search","name":"ToolSearch","input":{"query":"select:WebSearch"}}]}}),
        json!({"type":"user","uuid":"loaded","parentUuid":"load","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"search","content":"omit-result"}]}}),
    ]);
    rows.last_mut().unwrap()["parentUuid"] = json!("retry-error");
    rows.splice(rows.len()-1..rows.len()-1,[
        json!({"type":"assistant","uuid":"retry","parentUuid":"rb","message":{"role":"assistant","content":[{"type":"tool_use","id":"third","name":"WebSearch","input":{"query":"omit-retry"}}]}}),
        json!({"type":"user","uuid":"retry-error","parentUuid":"retry","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"third","is_error":true,"content":"omit-error"}]}}),
    ]);
    let journal = rows
        .into_iter()
        .map(|mut row| {
            row["sessionId"] = json!(cli);
            format!("{row}\n")
        })
        .collect::<String>();
    fixture(
        root,
        &format!("{base}/45e50000/.claude/projects/project/{cli}.jsonl"),
        journal,
    );
    let row = entries(Agent::ClaudeDesktop, root, &home)
        .unwrap()
        .0
        .pop()
        .unwrap();
    let parsed = load(Agent::ClaudeDesktop, root, &home, &row, None)
        .unwrap()
        .0;
    let view = serde_json::to_value(images::messages(parsed.turns.into_iter(), &[])).unwrap();
    assert!(!view.to_string().contains("omit-"));
    assert_eq!(view[1]["text"], "Answer");
    let steps = view[1]["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 8);
    assert_eq!(steps[0]["detail"], "WebSearch");
    assert_eq!(
        steps
            .iter()
            .filter(|s| s["name"] == "WebSearch" && s["failed"] == true)
            .count(),
        3
    );
}

#[test]
fn claude_server_web_search_steps_require_visible_correlated_blocks() {
    let rows = [
        json!({"type":"user","uuid":"u","message":{"role":"user","content":"Mention WebSearch"}}),
        json!({"type":"assistant","uuid":"a","parentUuid":"u","message":{"role":"assistant","content":[
            {"type":"server_tool_use","id":"first","name":"web_search","input":{"query":"omit-query"}},
            {"type":"server_tool_use","id":"second","name":"web_search","input":{"query":"omit-query"}},
            {"type":"server_tool_use","id":"hidden","name":"web_search","isMeta":true,"input":{}},
            {"type":"server_tool_use","id":"","name":"web_search","input":{}},
            {"type":"server_tool_use","id":"other","name":"unsupported","input":{}}
        ]}}),
        json!({"type":"assistant","uuid":"b","parentUuid":"a","message":{"role":"assistant","content":[
            {"type":"web_search_tool_result","tool_use_id":"second","content":{"type":"web_search_tool_result_error","error_code":"omit-error"}},
            {"type":"web_search_tool_result","tool_use_id":"first","content":"omit-invalid"},
            {"type":"web_search_tool_result","tool_use_id":"first","content":[{"type":"web_search_result","title":"omit-title"}]},
            {"type":"web_search_tool_result","tool_use_id":"unmatched","content":[]},
            {"type":"text","text":"Answer"}
        ]}}),
    ];
    let mut journal = String::new();
    for mut row in rows {
        row["sessionId"] = json!("session");
        journal.push_str(&row.to_string());
        journal.push('\n');
    }
    let mut desktop = native::Parsed::empty(false, None);
    files::project_branch(
        Agent::ClaudeDesktop,
        &mut desktop,
        journal.as_bytes(),
        true,
        "session",
        None,
    )
    .unwrap();
    let cli = native::decode(Agent::Claude, "session", journal.as_bytes(), true).unwrap();
    for parsed in [desktop, cli] {
        let messages = images::messages(parsed.turns.into_iter(), &[]);
        assert_eq!(messages.last().unwrap().text, "Answer");
        assert!(!serde_json::to_string(&messages).unwrap().contains("omit-"));
        let steps = messages.iter().flat_map(|m| &m.steps).collect::<Vec<_>>();
        assert_eq!(
            serde_json::to_value(steps).unwrap(),
            json!([
                {"kind":"toolCall","name":"web_search","callIndex":0},
                {"kind":"toolCall","name":"web_search","callIndex":1},
                {"kind":"toolResult","name":"web_search","callIndex":1,"failed":true},
                {"kind":"toolResult","name":"web_search","callIndex":0,"failed":false}
            ])
        );
    }
}

#[test]
fn desktop_parallel_results_match_split_calls_in_either_completion_order() {
    for reverse in [false, true] {
        let mut rows = desktop_parallel_journal();
        if reverse {
            rows[3]["message"]["content"][0]["is_error"] = json!(true);
            rows[3]["message"]["content"]
                .as_array_mut()
                .unwrap()
                .truncate(1);
            rows.swap(3, 4);
            rows[5]["parentUuid"] = json!("ra");
        }
        let steps = desktop_parallel_steps(rows);
        assert_eq!(steps.len(), 4);
        for (index, name) in ["mcp__visualize__read_me", "mcp__workspace__bash"]
            .iter()
            .enumerate()
        {
            let result = &steps[if reverse { 3 - index } else { 2 + index }];
            assert_eq!(steps[index]["name"], *name);
            assert_eq!(result["name"], *name);
            assert_eq!(result["callIndex"], steps[index]["callIndex"]);
            assert_eq!(result["failed"], reverse && index == 0);
        }
    }
}

#[test]
fn desktop_parallel_results_require_a_visible_unambiguous_match() {
    for change in [
        "missing",
        "sidechain",
        "meta",
        "other-parent",
        "hidden",
        "different-id",
        "duplicate-call",
    ] {
        let mut rows = desktop_parallel_journal();
        match change {
            "missing" => {
                rows.remove(3);
            }
            "sidechain" => rows[3]["isSidechain"] = json!(true),
            "meta" => rows[3]["isMeta"] = json!(true),
            "other-parent" => rows[3]["parentUuid"] = json!("u"),
            "hidden" => rows[3]["message"]["content"][0]["ignored"] = json!(true),
            "different-id" => rows[3]["message"]["content"][0]["tool_use_id"] = json!("unknown"),
            "duplicate-call" => {
                let call = rows[1]["message"]["content"][0].clone();
                rows[2]["message"]["content"]
                    .as_array_mut()
                    .unwrap()
                    .push(call);
            }
            _ => unreachable!(),
        }
        let steps = desktop_parallel_steps(rows);
        assert_eq!(steps.len(), 3, "{change}");
        assert_eq!(steps[2]["name"], "mcp__workspace__bash");
    }
}

#[test]
fn desktop_branch_steps() {
    let mut parsed = native::Parsed::empty(false, None);
    let lines = [
        ("user", json!("Question")),
        (
            "assistant",
            json!([
                {"type":"thinking","thinking":"private"}, {"type":"text","text":"Checking"},
                {"type":"tool_use","name":"Read","id":"a","input":"private"}
            ]),
        ),
        (
            "user",
            json!([{"type":"tool_result","tool_use_id":"a","content":"private"}]),
        ),
        ("assistant", json!("Answer")),
    ];
    let journal=lines.iter().enumerate().map(|(i,(role,content))|json!({"type":role,"sessionId":"session","uuid":i.to_string(),"parentUuid":i.checked_sub(1).map(|id|id.to_string()),"message":{"role":role,"content":content}}).to_string()).collect::<Vec<_>>().join("\n");
    files::project_branch(
        Agent::ClaudeDesktop,
        &mut parsed,
        journal.as_bytes(),
        true,
        "session",
        None,
    )
    .unwrap();
    verify("claudedesktop", parsed, "Answer", false);
}

#[test]
#[serial_test::serial]
fn desktop_branch_uses_the_correlated_native_shell_result() {
    varyai_backend::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    let mut parsed = native::Parsed::empty(false, None);
    let journal = r#"{"type":"user","sessionId":"session","uuid":"u","parentUuid":null,"message":{"role":"user","content":"Question"}}
{"type":"assistant","sessionId":"session","uuid":"a","parentUuid":"u","message":{"role":"assistant","content":[{"type":"tool_use","name":"Bash","id":"shell","input":{"command":"printf fixture"}}]}}
{"type":"user","sessionId":"session","uuid":"t","parentUuid":"a","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"unrelated","content":"omit-unrelated"},{"type":"tool_result","tool_use_id":"shell","content":"fixture result"}]}}
{"type":"assistant","sessionId":"session","uuid":"b","parentUuid":"t","message":{"role":"assistant","content":"Answer"}}
"#;
    files::project_branch(
        Agent::ClaudeDesktop,
        &mut parsed,
        journal.as_bytes(),
        true,
        "session",
        None,
    )
    .unwrap();
    let view = serde_json::to_value(images::messages(parsed.turns.into_iter(), &[])).unwrap();
    let steps = view[1]["steps"].as_array().unwrap();
    assert_eq!(steps[0]["command"], "printf fixture");
    assert_eq!(steps[1]["output"], "fixture result");
    assert!(!view.to_string().contains("omit-unrelated"));
}

#[test]
#[serial_test::serial]
fn qwen_projects_the_shell_call_on_the_active_branch() {
    varyai_backend::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fixture(
        root,
        "projects/work/chats/one.jsonl",
        r#"{"type":"user","sessionId":"one","uuid":"u","parentUuid":null,"message":{"parts":[{"text":"Question"}]}}
{"type":"assistant","sessionId":"one","uuid":"old","parentUuid":"u","message":{"parts":[{"functionCall":{"id":"old","name":"run_shell_command","args":{"command":"omit-branch"}}}]}}
{"type":"assistant","sessionId":"one","uuid":"a","parentUuid":"u","message":{"parts":[{"functionCall":{"id":"shell","name":"run_shell_command","args":{"command":"printf fixture"}}}]}}
{"type":"tool_result","provenance":"tool_result","sessionId":"one","uuid":"r","parentUuid":"a","message":{"parts":[{"functionResponse":{"id":"shell","name":"run_shell_command","response":{"error":"fixture error"}}}]}}
{"type":"assistant","sessionId":"one","uuid":"b","parentUuid":"r","message":{"parts":[{"text":"Answer"}]}}
"#,
    );
    let home = store(root).unwrap();
    let agent = Agent::Qwen;
    let rows = entries(agent, root, &home).unwrap().0;
    let parsed = load(agent, root, &home, &rows[0], None).unwrap().0;
    let view = serde_json::to_value(images::messages(parsed.turns.into_iter(), &[])).unwrap();
    let steps = view[1]["steps"].as_array().unwrap();
    assert_eq!(steps[0]["command"], "printf fixture");
    assert_eq!(steps[1]["output"], "fixture error");
    assert_eq!(steps[1]["failed"], true);
    assert!(!view.to_string().contains("omit-branch"));
}

#[test]
#[serial_test::serial]
fn openclaw_and_hermes_project_only_matched_terminal_results() {
    varyai_backend::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fixture(
        root,
        "agents/main/sessions/one.jsonl",
        r#"{"type":"session","id":"one","cwd":"/fixture"}
{"type":"message","message":{"role":"user","content":"Question"}}
{"type":"message","message":{"role":"assistant","content":[{"type":"toolCall","id":"c","name":"exec","arguments":{"command":"printf fixture"}}]}}
{"type":"message","message":{"role":"toolResult","toolCallId":"unmatched","toolName":"exec","content":[{"type":"text","text":"omit-unmatched"}]}}
{"type":"message","message":{"role":"toolResult","toolCallId":"c","toolName":"exec","content":[{"type":"text","text":"fixture output"}],"isError":false}}
{"type":"message","message":{"role":"assistant","content":"Answer"}}
"#,
    );
    fixture(
        root,
        "sessions/one.jsonl",
        r#"{"type":"session","id":"one"}
{"role":"user","content":"Question"}
{"role":"assistant","content":"","tool_calls":[{"type":"function","id":"c","function":{"name":"terminal","arguments":"{\"command\":\"printf fixture\"}"}}]}
{"role":"tool","tool_call_id":"unmatched","tool_name":"terminal","content":"omit-unmatched"}
{"role":"tool","tool_call_id":"c","tool_name":"terminal","content":"fixture output"}
{"role":"assistant","content":"Answer"}
"#,
    );
    let home = store(root).unwrap();
    for agent in [Agent::Openclaw, Agent::Hermes] {
        let rows = entries(agent, root, &home).unwrap().0;
        let parsed = load(agent, root, &home, &rows[0], None).unwrap().0;
        verify_terminal_preview(parsed);
    }
}

fn verify_terminal_preview(parsed: native::Parsed) {
    let view = serde_json::to_value(images::messages(parsed.turns.into_iter(), &[])).unwrap();
    let activity: Vec<_> = view
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|message| message["steps"].as_array().into_iter().flatten())
        .collect();
    assert_eq!(activity.len(), 2);
    assert_eq!(activity[0]["command"], "printf fixture");
    assert_eq!(activity[1]["output"], "fixture output");
    assert_eq!(activity[0]["callIndex"], activity[1]["callIndex"]);
    assert!(!view.to_string().contains("omit-unmatched"));
}

#[test]
#[serial_test::serial]
fn qoder_projects_terminal_details_in_desktop_and_cli_transcripts() {
    varyai_backend::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    for path in [
        "projects/work/one.jsonl",
        "projects/work/transcript/one.jsonl",
    ] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fixture(
            root,
            path,
            r#"{"type":"session_meta","sessionId":"one"}
{"type":"user","sessionId":"one","uuid":"u","parentUuid":null,"message":{"role":"user","content":"Question"}}
{"type":"assistant","sessionId":"one","uuid":"a","parentUuid":"u","message":{"role":"assistant","content":[{"type":"tool_use","id":"c","name":"Bash","input":{"command":"printf fixture"}}]}}
{"type":"user","sessionId":"one","uuid":"r","parentUuid":"a","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"wrong","content":"omit-unmatched"},{"type":"tool_result","tool_use_id":"c","content":"fixture output"}]}}
{"type":"assistant","sessionId":"one","uuid":"b","parentUuid":"r","message":{"role":"assistant","content":"Answer"}}
"#,
        );
        let home = store(root).unwrap();
        let rows = entries(Agent::Qoder, root, &home).unwrap().0;
        assert_eq!(rows.len(), 1, "{path}");
        verify_terminal_preview(load(Agent::Qoder, root, &home, &rows[0], None).unwrap().0);
    }
}

#[test]
#[serial_test::serial]
fn hermes_sqlite_projects_active_terminal_receipts() {
    varyai_backend::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let db = rusqlite::Connection::open(root.join("state.db")).unwrap();
    db.execute_batch(r#"
        CREATE TABLE sessions(id,title,cwd);
        INSERT INTO sessions VALUES ('one','Fixture','/fixture');
        CREATE TABLE messages(session_id,role,content,created_at,active,tool_calls,tool_name,tool_call_id);
        INSERT INTO messages VALUES
          ('one','user','Question',1,1,NULL,NULL,NULL),
          ('one','assistant','',2,1,'[{"type":"function","id":"c","function":{"name":"terminal","arguments":"{\"command\":\"printf fixture\"}"}}]',NULL,NULL),
          ('one','tool','omit-unmatched',3,0,NULL,'terminal','c'),
          ('other','tool','omit-unmatched',3,1,NULL,'terminal','c'),
          ('one','tool','{"output":"fixture output","exit_code":0}',4,1,NULL,'terminal','c'),
          ('one','assistant','Answer',5,1,NULL,NULL,NULL);
    "#).unwrap();
    let home = store(&root).unwrap();
    let rows = entries(Agent::Hermes, &root, &home).unwrap().0;
    verify_terminal_preview(load(Agent::Hermes, &root, &home, &rows[0], None).unwrap().0);
}

#[test]
fn regional_tool_search_and_deferred_calls_show_only_saved_tool_names() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fixture(
        root,
        "projects/work/one.jsonl",
        r#"{"sessionId":"one","type":"message","role":"user","content":"Question"}
{"sessionId":"one","type":"function_call","callId":"a","name":"ToolSearch","arguments":{"tool_names":["ImageGen","invalid label"]}}
{"sessionId":"one","type":"function_call_result","callId":"a","status":"completed","output":{"type":"text","text":"omit-raw-result"}}
{"sessionId":"one","type":"function_call","callId":"b","name":"DeferExecuteTool","arguments":{"toolName":"ImageGen","params":{"prompt":"omit-raw-parameters"}}}
{"sessionId":"one","type":"function_call_result","callId":"b","status":"completed"}
{"sessionId":"one","type":"message","role":"assistant","content":"Answer"}
"#,
    );
    let home = store(root).unwrap();
    for agent in [Agent::Workbuddy, Agent::WorkbuddyAi] {
        let rows = entries(agent, root, &home).unwrap().0;
        let parsed = load(agent, root, &home, &rows[0], None).unwrap().0;
        let view = serde_json::to_value(images::messages(parsed.turns.into_iter(), &[])).unwrap();
        let steps = view[1]["steps"].as_array().unwrap();
        assert_eq!(steps[0]["detail"], "ImageGen");
        assert_eq!(steps[2]["detail"], "ImageGen");
        assert!(!view.to_string().contains("omit-raw"));
    }
}

#[test]
fn native_journal_steps() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let home = store(root).unwrap();
    fixture(
        root,
        "sessions/work/session-one/session.v4.jsonl",
        r#"{"type":"session","id":"session-one"}
{"type":"user/message","data":{"source":{"kind":"user"},"content":"Question"}}
{"type":"assistant/message","data":{"message":{"role":"assistant","content":[{"type":"reasoning","text":"private"},{"type":"text","text":"Checking"},{"type":"tool-call","name":"Read","id":"a","arguments":"private"}]}}}
{"type":"tool/call","data":{"callId":"a","name":"Read","arguments":"{\"file_path\":\"/private/scene.svg\",\"content\":\"private\"}"}}
{"type":"tool/result","data":{"message":{"toolCallId":"a","content":"private","isError":true}}}
{"type":"assistant/message","data":{"message":{"role":"assistant","content":"Answer"}}}
"#,
    );
    fixture(root,"Default/.doubaowork/agent_mode/workspace/.sessions/123/agents/m_first/system/trajectory.jsonl",r#"{"role":"user","content":"Question"}
{"role":"assistant","reasoning_content":"private","content":"Checking","tool_calls":[{"type":"function","id":"a","function":{"name":"Read","arguments":"private"}}]}
{"role":"tool","tool_call_id":"a","content":"private"}
{"role":"assistant","content":"Answer"}
"#);
    for (agent, name, failed) in [
        (Agent::DeepseekHarness, "deepseekharness", true),
        (Agent::DoubaoWork, "doubaowork", false),
    ] {
        let (rows, _) = entries(agent, root, &home).unwrap();
        let (parsed, _) = load(agent, root, &home, &rows[0], None).unwrap();
        if agent == Agent::DeepseekHarness {
            let steps = serde_json::to_value(&parsed.turns[1].steps).unwrap();
            let call = steps
                .as_array()
                .unwrap()
                .iter()
                .find(|step| step["kind"] == "toolCall")
                .unwrap();
            assert_eq!(call["detail"], "scene.svg");
            assert_eq!(
                steps
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|step| step["kind"] == "toolCall")
                    .count(),
                1
            );
        }
        verify(name, parsed, "Answer", failed);
    }
}
