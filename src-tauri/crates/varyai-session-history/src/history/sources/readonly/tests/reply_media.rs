use super::*;
use serde_json::json;

fn project(root: &Path, agent: Agent, path: &str, rows: &[Value]) -> Vec<Message> {
    let journal = rows.iter().map(|v| format!("{v}\n")).collect::<String>();
    fixture(root, path, &journal);
    let home = store(root).unwrap();
    let row = entries(agent, root, &home).unwrap().0.pop().unwrap();
    let parsed = load(agent, root, &home, &row, None).unwrap().0;
    assert_eq!(fs::read_to_string(root.join(path)).unwrap(), journal);
    let cwd = parsed.cwd.as_deref().map(Path::new).filter(|p| p.is_dir());
    images::messages_for_page(
        parsed.turns.into_iter(),
        0..usize::MAX,
        &[root.to_owned()],
        parsed.cwd.as_deref().map(Path::new),
        cwd,
        &images::assistant_roots(&[], cwd),
    )
}

fn stored_image(root: &Path) -> Value {
    let bytes = b"\xff\xd8\xffsmall";
    let hash = digest(bytes);
    fixture(
        root,
        &format!("attachments/v1/objects/{}/{hash}", &hash[..2]),
        bytes,
    );
    json!({"type":"image","attachment":{"attachmentId":format!("sha256:{hash}"),"mediaType":"image/jpeg","bytes":bytes.len()}})
}

#[test]
fn harness_delivery_uses_the_stored_preview_after_cleanup() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let cwd = root.join("project");
    fs::create_dir(&cwd).unwrap();
    let jpg = root.join("result.jpg");
    fs::write(&jpg, b"\xff\xd8\xfffull").unwrap();
    let call = |id, name, args: Value| json!({"type":"tool/call","data":{"turn":1,"name":name,"callId":id,"arguments":args.to_string()}});
    let result = |id, content: Value| json!({"type":"tool/result","data":{"turn":1,"meta":{"path":jpg},"message":{"role":"tool","source":{"kind":"tool","callId":id},"toolCallId":id,"content":content,"isError":false}}});
    let mut rows = vec![
        json!({"type":"session","id":"session-one","cwd":cwd}),
        json!({"type":"user/message","data":{"content":"Create"}}),
        call("r", "read_image", json!({"file_path":jpg})),
        result(
            "r",
            json!([{"type":"text","text":"omit-body"},stored_image(&root)]),
        ),
        call("p", "present", json!({"files":[{"path":jpg}]})),
        json!({"type":"deliverables/presented","data":{"turn":1,"callId":"p","files":[{"path":jpg}]}}),
        result("p", json!([{"type":"text","text":"omit-receipt"}])),
        json!({"type":"assistant/message","data":{"turn":1,"message":{"role":"assistant","content":[{"type":"text","text":"Ready"}]}}}),
        json!({"type":"user/message","data":{"content":"Next"}}),
        json!({"type":"assistant/message","data":{"message":{"role":"assistant","content":"Another reply"}}}),
    ];
    let read = |rows: &[Value]| {
        project(
            &root,
            Agent::DeepseekHarness,
            "sessions/work/session-one/session.v4.jsonl",
            rows,
        )
    };
    let view = read(&rows);
    assert_eq!(view.len(), 4);
    assert_eq!(view[1].text, "Ready");
    assert_eq!(view[1].image_urls, ["data:image/jpeg;base64,/9j/ZnVsbA=="]);
    assert_eq!(view[3].images, 0);
    assert!(!serde_json::to_string(&view).unwrap().contains("omit-"));
    let mut inline = rows.clone();
    inline[7]["data"]["message"]["content"][0]["text"] =
        json!(format!("Ready ![result](<{}>)", jpg.display()));
    let resolved = read(&inline);
    assert_eq!(resolved[1].images, 1);
    assert_eq!(resolved[1].text, "Ready ");
    for (index, field, value) in [
        (5, "/data/turn", json!(2)),
        (5, "/data/callId", json!("different")),
        (5, "/data/files/0/path", json!("../result.jpg")),
        (6, "/data/message/isError", json!(true)),
        (6, "/data/message/source/callId", json!("unrelated")),
    ] {
        let mut invalid = rows.clone();
        *invalid[index].pointer_mut(field).unwrap() = value;
        assert_eq!(read(&invalid)[1].images, 0);
    }
    fs::remove_file(jpg).unwrap();
    assert_eq!(
        read(&rows)[1].image_urls,
        ["data:image/jpeg;base64,/9j/c21hbGw="]
    );
    rows[3]["data"]["message"]["isError"] = json!(true);
    assert!(read(&rows)[1].image_urls.is_empty());
}

#[test]
fn harness_repeated_workspace_image_survives_cleanup() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let cwd = root.join("project");
    let jpg = cwd.join("sample.jpg");
    fixture(&cwd, "sample.jpg", b"\xff\xd8\xfffull");
    let mut rows = vec![
        json!({"type":"session","id":"session-one","cwd":cwd}),
        json!({"type":"user/message","data":{"content":"Create"}}),
        json!({"type":"tool/call","data":{"turn":1,"name":"read_image","callId":"r","arguments":{"file_path":jpg}}}),
        json!({"type":"tool/result","data":{"turn":1,"meta":{"path":jpg},"message":{"role":"tool","source":{"kind":"tool","callId":"r"},"toolCallId":"r","content":[stored_image(&root)],"isError":false}}}),
        json!({"type":"assistant/message","data":{"turn":1,"message":{"role":"assistant","content":[{"type":"text","text":"Download [sample.jpg](sample.jpg)"},{"type":"tool-call","id":"p","name":"present"}]}}}),
        json!({"type":"tool/call","data":{"turn":1,"name":"present","callId":"p","arguments":{"files":[{"path":"sample.jpg"}]}}}),
        json!({"type":"deliverables/presented","data":{"turn":1,"callId":"p","files":[{"path":jpg}]}}),
        json!({"type":"tool/result","data":{"turn":1,"message":{"role":"tool","toolCallId":"p","source":{"kind":"tool","callId":"p"},"isError":false}}}),
        json!({"type":"assistant/message","data":{"turn":1,"message":{"role":"assistant","content":"Ready"}}}),
        json!({"type":"turn/end","data":{"turn":1}}),
        json!({"type":"user/message","data":{"content":"Show it here"}}),
        json!({"type":"assistant/message","data":{"turn":2,"message":{"role":"assistant","content":"Here ![sample](sample.jpg)"}}}),
    ];
    let read = |rows: &[Value]| {
        project(
            &root,
            Agent::DeepseekHarness,
            "sessions/work/session-one/session.v4.jsonl",
            rows,
        )
    };
    let check = |view: &[Message], url: &str| {
        assert_eq!(view.len(), 4);
        assert_eq!(view[1].image_urls, [url]);
        assert_eq!(view[3].image_urls, [url]);
        assert_eq!(view[3].text, "Here ");
    };
    check(&read(&rows), "data:image/jpeg;base64,/9j/ZnVsbA==");
    let mut separate = rows.clone();
    separate[4]["data"]["message"]["content"]
        .as_array_mut()
        .unwrap()
        .pop();
    let view = read(&separate);
    assert_eq!(view.iter().map(|message| message.images).sum::<usize>(), 2);
    fs::remove_file(&jpg).unwrap();
    check(&read(&rows), "data:image/jpeg;base64,/9j/c21hbGw=");
    fs::remove_dir(&cwd).unwrap();
    check(&read(&rows), "data:image/jpeg;base64,/9j/c21hbGw=");

    // A page can start after the presentation. The workspace is already gone.
    let agent = Agent::DeepseekHarness;
    let home = store(&root).unwrap();
    let row = entries(agent, &root, &home).unwrap().0.pop().unwrap();
    let parsed = load(agent, &root, &home, &row, None).unwrap().0;
    let view = images::messages_for_page(
        parsed.turns.into_iter(),
        2..4,
        std::slice::from_ref(&root),
        Some(&cwd),
        None,
        &[],
    );
    assert_eq!(view.len(), 2);
    assert_eq!(view[1].image_urls, ["data:image/jpeg;base64,/9j/c21hbGw="]);
    assert_eq!(view[1].text, "Here ");

    let mut invalid = rows.clone();
    invalid[6]["data"]["callId"] = json!("other");
    assert_eq!(read(&invalid)[3].images, 0);
    let mut duplicate = rows.clone();
    duplicate[11]["data"]["message"]["content"] =
        json!("Here ![sample](sample.jpg) ![again](./sample.jpg)");
    let view = read(&duplicate);
    assert_eq!(view[3].images, 1);
    assert_eq!(view[3].text, "Here  ");
    let mut replaced = rows.clone();
    replaced.splice(10..10, rows[5..10].iter().cloned());
    assert_eq!(read(&replaced).last().unwrap().images, 0);
    let mut corrupted = rows.clone();
    corrupted[3]["data"]["message"]["content"][0]["attachment"]["bytes"] = json!(1);
    assert_eq!(read(&corrupted)[3].text, "Here ![sample](sample.jpg)");
    assert_eq!(read(&corrupted)[3].images, 0);
    for text in [
        "[sample](sample.jpg)",
        "![sample](other/sample.jpg)",
        "![sample](../sample.jpg)",
        "`![sample](sample.jpg)`",
        "~~~\n![sample](sample.jpg)\n~~~",
    ] {
        rows[11]["data"]["message"]["content"] = json!(text);
        let view = read(&rows);
        assert_eq!(view[3].images, 0);
        assert_eq!(view[3].text, text);
    }
}

#[test]
#[cfg(target_os = "macos")]
fn harness_macos_short_link_only_matches_a_confirmed_temporary_delivery() {
    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let root = temp.path().canonicalize().unwrap();
    let file = root.join("output.jpg");
    let short = file.strip_prefix("/private/").unwrap();
    let path = Path::new("/").join(short);
    fs::write(&file, b"\xff\xd8\xfffull").unwrap();
    let rows = [
        json!({"type":"session","id":"session-one","cwd":root}),
        json!({"type":"tool/call","data":{"turn":1,"name":"present","callId":"p","arguments":{"files":[{"path":path}]}}}),
        json!({"type":"deliverables/presented","data":{"turn":1,"callId":"p","files":[{"path":file}]}}),
        json!({"type":"tool/result","data":{"turn":1,"message":{"role":"tool","toolCallId":"p","source":{"kind":"tool","callId":"p"},"isError":false}}}),
        json!({"type":"assistant/message","data":{"turn":1,"message":{"role":"assistant","content":format!("Ready ![result]({}) ![other](other/output.jpg)",short.display())}}}),
        json!({"type":"turn/end","data":{"turn":1}}),
    ];
    let view = project(
        &root,
        Agent::DeepseekHarness,
        "sessions/work/session-one/session.v4.jsonl",
        &rows,
    );
    assert_eq!(view[0].images, 1);
    assert_eq!(view[0].text, "Ready  ![other](other/output.jpg)");

    let mut repeated = rows.to_vec();
    repeated[0]["cwd"] = json!(path.parent().unwrap());
    repeated.splice(1..1, [
        json!({"type":"tool/call","data":{"turn":1,"name":"read_image","callId":"r","arguments":{"file_path":path}}}),
        json!({"type":"tool/result","data":{"turn":1,"meta":{"path":file},"message":{"role":"tool","source":{"kind":"tool","callId":"r"},"toolCallId":"r","content":[stored_image(&root)],"isError":false}}}),
    ]);
    repeated.push(json!({"type":"user/message","data":{"content":"Again"}}));
    repeated.push(json!({"type":"assistant/message","data":{"turn":2,"message":{"role":"assistant","content":"Here ![result](./output.jpg)"}}}));
    fs::remove_file(file).unwrap();
    let view = project(
        &root,
        Agent::DeepseekHarness,
        "sessions/work/session-one/session.v4.jsonl",
        &repeated,
    );
    assert_eq!(
        view.last().unwrap().image_urls,
        ["data:image/jpeg;base64,/9j/c21hbGw="]
    );
}

#[test]
fn harness_visible_reply_attachment_uses_the_session_object_store() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let image = stored_image(root);
    let mut hidden = image.clone();
    hidden["isMeta"] = json!(true);
    let rows = [
        json!({"type":"session","id":"session-one"}),
        json!({"type":"assistant/message","data":{"message":{"role":"assistant","content":[hidden,image,{"type":"text","text":"Answer"}]}}}),
    ];
    let view = project(
        root,
        Agent::DeepseekHarness,
        "sessions/work/session-one/session.jsonl",
        &rows,
    );
    assert_eq!(view[0].text, "Answer");
    assert_eq!(view[0].images, 1);
    assert_eq!(view[0].image_urls, ["data:image/jpeg;base64,/9j/c21hbGw="]);
}
