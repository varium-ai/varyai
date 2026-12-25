use super::*;
use serde_json::json;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
const URL: &str = "data:image/png;base64,iVBORw0KGgo=";
const UUID: &str = "12345678-1234-4567-8901-123456789abc";

fn read(root: &Path, agent: Agent) -> Vec<Message> {
    let home = store(root).unwrap();
    let row = entries(agent, root, &home).unwrap().0.pop().unwrap();
    let parsed = load(agent, root, &home, &row, None).unwrap().0;
    images::messages(parsed.turns.into_iter(), &[root.to_owned()])
}

#[test]
fn qoder_image_references_are_hidden_in_prompts_and_titles() {
    for (directory, root_path, header, prefix, nl) in [
        (
            "projects/work",
            "/fixture/.qoder-cn/tmp/work",
            "附件引用：",
            "- 文件：",
            "\n",
        ),
        (
            "projects/work/transcript",
            r"C:\Fixture\.qoder\tmp\work",
            "Attachment references:",
            "- File: ",
            "\r\n",
        ),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let home = store(root).unwrap();
        let path = format!("{directory}/{UUID}.jsonl");
        let mut file = format!("{root_path}/images/{UUID}/{UUID}.png");
        if root_path.contains('\\') {
            file = file.replace('/', "\\");
        }
        let suffix = format!("{nl}{nl}{header}{nl}{prefix}{file}");
        let image = json!({"type":"image","source":{"type":"base64","media_type":"image/png","data":"iVBORw0KGgo="}});
        let write = |text: &str, mut parts: Vec<Value>| {
            parts.push(json!({"type":"text","text":text}));
            let user = json!({"type":"user","sessionId":UUID,"uuid":"u","parentUuid":null,
                "origin":{"kind":"human"},"humanInput":{"text":text},
                "message":{"role":"user","content":parts}});
            let answer = json!({"type":"assistant","sessionId":UUID,"uuid":"a","parentUuid":"u",
                "message":{"role":"assistant","content":"Answer"}});
            fixture(root, &path, format!("{user}\n{answer}\n"));
            read(root, Agent::Qoder)
        };
        let prompt = format!("Question{suffix}");
        let messages = write(&prompt, vec![image.clone()]);
        assert_eq!(messages[0].text, "Question");
        assert_eq!(messages[0].image_urls, [URL]);
        assert_eq!(messages[1].text, "Answer");
        let row = entries(Agent::Qoder, root, &home).unwrap().0.pop().unwrap();
        assert_eq!(
            files::prompt_title(Agent::Qoder, &home, &row, &mut { MAX_BYTES }).as_deref(),
            Some("Question")
        );
        let second = file.replace(
            &format!("{UUID}.png"),
            "10000000-0000-4000-8000-000000000002.png",
        );
        let multiple = format!("{prompt}{nl}{prefix}{second}");
        let both = write(&multiple, vec![image.clone(), image.clone()]);
        assert_eq!(both[0].text, "Question");
        assert_eq!(both[0].images, 2);
        let mixed = format!("{prompt}{nl}{prefix}notes.txt");
        assert_eq!(
            write(&mixed, vec![image.clone()])[0].text,
            format!("Question{nl}{nl}{header}{nl}{prefix}notes.txt")
        );
        assert_eq!(write(&prompt, vec![])[0].text, prompt);
        let mut invalid = image.clone();
        invalid["source"]["data"] = json!("invalid");
        assert_eq!(write(&prompt, vec![invalid])[0].text, prompt);
        assert_eq!(write(&multiple, vec![image.clone()])[0].text, multiple);
        assert_eq!(write(suffix.trim_start(), vec![image.clone()])[0].text, "");
        for authored in [
            prompt.replacen(UUID, "foreign", 1),
            prompt.replace(".png", ".txt"),
            format!("{prompt}{nl}More text"),
            prompt.replace("tmp", "docs"),
        ] {
            assert_eq!(write(&authored, vec![image.clone()])[0].text, authored);
        }
    }
}

#[test]
fn deepseek_object_requires_size_mime_and_digest() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let hash = digest(PNG);
    let file = format!("attachments/v1/objects/{}/{hash}", &hash[..2]);
    fixture(root, &file, PNG);
    let journal = "sessions/work/session-one/session.v4.jsonl";
    let write = |size: usize, mime: &str| {
        let record = json!({"type":"user/message","data":{"source":{"kind":"user"},"content":[{"type":"image","attachment":{"attachmentId":format!("sha256:{hash}"),"mediaType":mime,"bytes":size}}]}});
        fixture(
            root,
            journal,
            format!(
                "{}\n{record}\n",
                json!({"type":"session","id":"session-one"})
            ),
        );
    };
    write(8, "image/png");
    assert_eq!(read(root, Agent::DeepseekHarness)[0].image_urls, [URL]);
    for (size, mime) in [(9, "image/png"), (8, "image/jpeg")] {
        write(size, mime);
        assert!(read(root, Agent::DeepseekHarness)[0].image_urls.is_empty());
    }
    write(8, "image/png");
    fixture(root, &file, b"GIF89a00");
    assert!(read(root, Agent::DeepseekHarness)[0].image_urls.is_empty());
}

#[test]
fn qwen_attachment_follows_visible_parent_only() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let rows = [
        json!({"type":"user","uuid":"u","parentUuid":null,"message":{"role":"user","content":[{"type":"text","text":"@photo.png Question"}]}}),
        json!({"type":"attachment","uuid":"sibling","parentUuid":"u","attachment":{"type":"image_file","base64":"iVBORw0KGgo=","mediaType":"image/png"}}),
        json!({"type":"attachment","uuid":"a","parentUuid":"u","attachment":{"type":"image_file","base64":"iVBORw0KGgo=","mediaType":"image/png","filename":"photo.png"}}),
        json!({"type":"attachment","uuid":"b","parentUuid":"a","isMeta":true,"attachment":{"type":"image_file","base64":"iVBORw0KGgo=","mediaType":"image/png"}}),
        json!({"type":"active-leaf","leafUuid":"b"}),
    ];
    let journal = rows
        .into_iter()
        .map(|mut r| {
            r["sessionId"] = json!("one");
            format!("{r}\n")
        })
        .collect::<String>();
    fixture(root, "projects/p/one.jsonl", journal);
    let result = read(root, Agent::Qwen);
    assert_eq!(result[0].image_urls, [URL]);
    assert_eq!(result[0].images, 1);
    assert!(result[0].text.contains("Question"));
}

#[test]
fn workbuddy_cleans_paired_clipboard_metadata_in_both_editions() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let hash = digest(PNG);
    fixture(root, &format!("blobs/{}/{hash}.png", &hash[..2]), PNG);
    let parts = json!([
        {"type":"input_text","text":"<user_query>Look@image#1:Clipboard_Screenshot.png</user_query>"},
        {"type":"image_blob_ref","original_filename":"Clipboard_Screenshot.png","mime":"image/png","size":8,"blob_id":hash},
        {"type":"input_text","text":"<image_local_path>/fixture/clipboard-images/clipboard-test.png</image_local_path>"}
    ]);
    let header = json!({"sessionId":"one","type":"session-meta"});
    let row = json!({"sessionId":"one","type":"message","role":"user","content":parts});
    let literal =
        json!({"sessionId":"one","type":"message","role":"user","content":[parts[0],parts[2]]});
    fixture(
        root,
        "projects/test/one.jsonl",
        format!("{header}\n{row}\n{literal}\n"),
    );
    for agent in [Agent::Workbuddy, Agent::WorkbuddyAi] {
        let turns = read(root, agent);
        assert_eq!(turns[0].text, "Look");
        assert_eq!(turns[0].image_urls, [URL]);
        assert!(turns[1].text.contains("@image#1:"));
        assert!(turns[1].text.contains("<image_local_path>"));
    }
}

#[test]
fn doubao_short_assignment_pairs_the_leading_clipboard_read() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let folder = "Default/.doubaowork/agent_mode/workspace/.sessions/321/agents/m_test/system";
    let file = format!("ClipboardTemp/{UUID}.png");
    fixture(&root, &file, PNG);
    fixture(
        &root,
        &format!("{folder}/assignment.md"),
        "## [2026-12-08T10:01:00.123456789Z] 需求\nQuestion\n",
    );
    let save = |path: PathBuf, reply: &str| {
        let call = json!({"role":"assistant","tool_calls":[{"id":"id","type":"function","function":{"name":"Read","arguments":{"file_path":path}}}]});
        let result = json!({"role":"tool","tool_call_id":reply,"content":format!("Read media file {} (image).",path.display()),"image_link_list":["https://invalid.example"]});
        let answer = json!({"role":"assistant","content":"Answer"});
        fixture(
            &root,
            &format!("{folder}/trajectory.jsonl"),
            format!("{call}\n{result}\n{answer}\n"),
        );
        read(&root, Agent::DoubaoWork)
    };
    let turns = save(root.join(&file), "id");
    assert_eq!(turns[0].text, "Question");
    assert_eq!(turns[0].image_urls, [URL]);
    assert_eq!(turns[1].text, "Answer");
    assert_eq!(save(root.join(&file), "other")[0].images, 0);
    assert_eq!(save(root.join("other").join(&file), "id")[0].images, 0);
}

#[test]
fn t3_context_marker_and_thread_file_share_a_single_slot() {
    let tmp = tempfile::tempdir().unwrap();
    let root = &tmp.path().canonicalize().unwrap();
    let db = rusqlite::Connection::open(root.join("statev2.sqlite")).unwrap();
    db.execute_batch("CREATE TABLE orchestration_v2_projection_threads(thread_id,title,updated_at,deleted_at,payload_json);
        CREATE TABLE orchestration_v2_projection_messages(thread_id,message_id,created_at,role,payload_json);
        CREATE TABLE projection_projects(project_id,workspace_root);
        ALTER TABLE orchestration_v2_projection_threads ADD COLUMN project_id DEFAULT 'p';
        INSERT INTO projection_projects VALUES('p','project');").unwrap();
    db.execute(
        "INSERT INTO orchestration_v2_projection_threads VALUES(?1,'Thread',1,NULL,'{}','p')",
        [UUID],
    )
    .unwrap();
    let payload = json!({"text":format!("Question ![image.png](t3-context://v1/image/image_{UUID})"),"attachments":[{"type":"image","id":format!("{UUID}-{UUID}"),"mimeType":"image/png","sizeBytes":8,"name":"image.png"}]});
    db.execute(
        "INSERT INTO orchestration_v2_projection_messages VALUES(?1,'m',1,'user',?2)",
        [UUID, &payload.to_string()],
    )
    .unwrap();
    drop(db);
    let file = format!("attachments/{UUID}-{UUID}.png");
    fixture(root, &file, PNG);
    let turns = read(root, Agent::T3code);
    assert_eq!(turns[0].text, "Question");
    assert_eq!(turns[0].image_urls, [URL]);
    fs::remove_file(root.join(file)).unwrap();
    let turns = read(root, Agent::T3code);
    assert_eq!(turns[0].images, 1);
    assert!(turns[0].image_urls.is_empty());
}

#[test]
fn zcode_only_opens_the_current_tasks_upload_artifact() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let root = base.join("v2");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(base.join("cli/db")).unwrap();
    let index = rusqlite::Connection::open(root.join("tasks-index.sqlite")).unwrap();
    index.execute_batch("CREATE TABLE hosts(host_id,kind); INSERT INTO hosts VALUES(1,'local'); CREATE TABLE tasks(task_id,title,host_id,deleted,cli_deleted);
        INSERT INTO tasks VALUES('sess_one','Fixture',1,0,0);").unwrap();
    let db = rusqlite::Connection::open(base.join("cli/db/db.sqlite")).unwrap();
    db.execute_batch(
        r#"CREATE TABLE session(id TEXT PRIMARY KEY);
        CREATE TABLE message(id,session_id,time_created,data);
        CREATE TABLE part(id,message_id,session_id,time_created,data);
        INSERT INTO session VALUES('sess_one');
        INSERT INTO message VALUES('u','sess_one',1,'{"role":"user"}');"#,
    )
    .unwrap();
    let uri = format!("zcode-artifact://sess_one/tool-result-{UUID}");
    let data = json!({"type":"file","mime":"image/png","url":uri,"metadata":{"storageKind":"artifact","artifactUri":uri,"sizeBytes":URL.len()}});
    db.execute(
        "INSERT INTO part VALUES('p','u','sess_one',1,?1)",
        [data.to_string()],
    )
    .unwrap();
    let file = format!("prompt-attachment-upload-abc-def-tool-result-{UUID}.txt");
    fixture(&base, &format!("cli/artifacts/sess_other/{file}"), URL);
    assert!(read(&root, Agent::Zcode)[0].image_urls.is_empty());
    fixture(&base, &format!("cli/artifacts/sess_one/{file}"), URL);
    assert_eq!(read(&root, Agent::Zcode)[0].image_urls, [URL]);
    fixture(
        &base,
        &format!("cli/artifacts/sess_one/prompt-attachment-upload-other-tool-result-{UUID}.txt"),
        URL,
    );
    assert!(read(&root, Agent::Zcode)[0].image_urls.is_empty());
}

#[test]
fn trae_paste_files_are_local_to_the_selected_edition() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let root = base.join("logs");
    fs::create_dir(&root).unwrap();
    let name = format!("{UUID}_image.png");
    let paste = format!("123/{name}");
    let id = "683cf837cfaa001122334455";
    for agent in [Agent::Trae, Agent::TraeIntl] {
        let list =
            json!({"partial":false,"sessions":[{"id":id,"title":"Question","time":1,"model":""}]});
        let messages = json!({"complete":true,"messages":[{"role":"user","text":"Question","time":1,"pasteFiles":[paste,format!("../{name}")]},{"role":"assistant","text":"Answer","time":2,"pasteFiles":[paste]}]});
        fixture(
            &base,
            &format!("User/workspaceStorage/123/paste-files/{name}"),
            PNG,
        );
        trae_native::fixtures::with(agent, list, vec![(id.into(), messages)], || {
            let turns = read(&root, agent);
            assert_eq!(turns[0].image_urls, [URL]);
            assert_eq!(turns[1].images, 0);
        });
    }
}
