use super::*;
use serde_json::json;

#[test]
fn gemini_projects_saved_activity_for_json_and_journal() {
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
                {"kind":"toolCall", "name":"run_shell_command", "callIndex":2}
            ])
        );
        assert!(!view.to_string().contains("Hidden"));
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
