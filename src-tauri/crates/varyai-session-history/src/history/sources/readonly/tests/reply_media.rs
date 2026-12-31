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

#[test]
fn kimi_confirms_edits_to_the_written_svg_before_previewing_the_final_version() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let cwd = root.join("project");
    let svg = "<svg><circle/><circle/></svg>";
    let edited = "<svg><rect/><rect/></svg>";
    fixture(&cwd, "bird.svg", edited);
    fixture(
        &root,
        "sessions/w/s/state.json",
        json!({"sessionId":"s","workDir":cwd}).to_string(),
    );
    let event = |event| json!({"type":"context.append_loop_event","agentId":"main","event":event});
    let rows = [
        json!({"type":"turn.prompt","origin":{"kind":"user"},"input":"Create"}),
        event(
            json!({"type":"tool.call","name":"Write","uuid":"w","toolCallId":"write","args":{"path":"bird.svg","content":svg}}),
        ),
        event(
            json!({"type":"tool.result","parentUuid":"w","toolCallId":"write","result":{"output":format!("Wrote {} bytes to bird.svg",svg.len())}}),
        ),
        event(
            json!({"type":"tool.call","name":"Edit","uuid":"e","toolCallId":"edit","args":{"path":"./bird.svg","old_string":"circle","new_string":"rect","replace_all":true}}),
        ),
        event(
            json!({"type":"tool.result","parentUuid":"e","toolCallId":"edit","result":{"output":"Replaced 2 occurrences in ./bird.svg"}}),
        ),
        event(json!({"type":"content.part","part":{"type":"text","text":"Ready"}})),
    ];
    let read = |rows: &[Value]| {
        project(
            &root,
            Agent::Kimi,
            "sessions/w/s/agents/main/wire.jsonl",
            rows,
        )
    };
    let view = read(&rows);
    assert_eq!(view[1].text, "Ready");
    assert_eq!(
        view[1].image_urls,
        [svg::sanitize_visualize_svg(edited).unwrap()]
    );
    assert_eq!(view[1].images, 1);
    for (index, pointer, value) in [
        (3, "/event/args/replace_all", json!(false)),
        (3, "/event/args/path", json!("../bird.svg")),
        (4, "/event/parentUuid", json!("other")),
        (
            4,
            "/event/result/output",
            json!("Replaced 1 occurrence in ./bird.svg"),
        ),
    ] {
        let mut invalid = rows.clone();
        *invalid[index].pointer_mut(pointer).unwrap() = value;
        assert!(read(&invalid)[1].image_urls.is_empty());
    }
    fixture(&cwd, "bird.svg", "<svg><path/><path/></svg>");
    assert!(read(&rows)[1].image_urls.is_empty());

    fs::remove_file(cwd.join("bird.svg")).unwrap();
    let replay = read(&rows);
    assert_eq!(replay[1].text, "Ready");
    assert_eq!(
        replay[1].image_urls,
        [svg::sanitize_visualize_svg(edited).unwrap()]
    );
    for (index, pointer, value) in [
        (3, "/event/args/replace_all", json!(false)),
        (4, "/event/parentUuid", json!("other")),
        (4, "/event/result/output", json!("Unexpected edit receipt")),
    ] {
        let mut invalid = rows.clone();
        *invalid[index].pointer_mut(pointer).unwrap() = value;
        assert!(read(&invalid)[1].image_urls.is_empty());
    }
    let mut unfinished = rows.to_vec();
    unfinished.remove(4);
    assert!(read(&unfinished)[1].image_urls.is_empty());
    unfinished.insert(
        4,
        event(json!({"type":"tool.call","name":"Read","uuid":"b","toolCallId":"edit"})),
    );
    assert!(read(&unfinished)[1].image_urls.is_empty());

    // Kimi's Edit view uses LF even when the project file uses CRLF.
    let mut windows = rows;
    let original = "<svg>\r\n<circle/>\r\n</svg>";
    let final_svg = "<svg>\r\n<rect/>\r\n</svg>";
    windows[1]["event"]["args"]["content"] = json!(original);
    windows[2]["event"]["result"]["output"] =
        json!(format!("Wrote {} bytes to bird.svg", original.len()));
    windows[3]["event"]["args"] =
        json!({"path":"bird.svg","old_string":"<circle/>\n","new_string":"<rect/>\n"});
    windows[4]["event"]["result"]["output"] = json!("Replaced 1 occurrence in bird.svg");
    fixture(&cwd, "bird.svg", final_svg);
    assert_eq!(
        read(&windows)[1].image_urls,
        [svg::sanitize_visualize_svg(final_svg).unwrap()]
    );
    fs::remove_dir_all(&cwd).unwrap();
    assert_eq!(
        read(&windows)[1].image_urls,
        [svg::sanitize_visualize_svg(final_svg).unwrap()]
    );
}

#[test]
fn kimi_export_restores_only_the_confirmed_animated_answer() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let cwd = root.join("unavailable");
    let file = cwd.join("drawing.svg");
    let original = r#"<svg viewBox="0 0 20 10"><circle r="4"/><script>hidden()</script></svg>"#;
    let animation = r#"<animateMotion dur="3s" path="M0 0L5 5"/>"#;
    let edited = original.replace("<circle r=\"4\"/>", animation);
    fixture(
        &root,
        "sessions/w/s/state.json",
        json!({"id":"s","version":2,"cwd":cwd}).to_string(),
    );
    let event = |event| json!({"type":"context.append_loop_event","agentId":"main","event":event});
    let reply = "Created `drawing.svg`.";
    let rows = [
        json!({"type":"turn.prompt","origin":{"kind":"user"},"input":"Draw"}),
        event(
            json!({"type":"tool.call","name":"Write","uuid":"w","toolCallId":"write","args":{"path":file,"content":original}}),
        ),
        event(
            json!({"type":"tool.result","parentUuid":"w","toolCallId":"write","result":{"output":format!("Wrote {} bytes to {}",original.len(),file.display())}}),
        ),
        event(
            json!({"type":"tool.call","name":"Edit","uuid":"e","toolCallId":"edit","args":{"path":file,"old_string":"<circle r=\"4\"/>","new_string":animation}}),
        ),
        event(
            json!({"type":"tool.result","parentUuid":"e","toolCallId":"edit","result":{"output":format!("Replaced 1 occurrence in {}",file.display())}}),
        ),
        event(
            json!({"type":"tool.call","name":"mcp__desktop_browser__run","uuid":"b","toolCallId":"check"}),
        ),
        event(
            json!({"type":"tool.result","parentUuid":"b","toolCallId":"check","result":{"output":[{"type":"image_url","imageUrl":{"url":"data:image/png;base64,iVBORw0KGgo="}}]}}),
        ),
        event(json!({"type":"content.part","part":{"type":"text","text":reply}})),
        json!({"type":"turn.prompt","origin":{"kind":"user"},"input":"Next"}),
        event(json!({"type":"content.part","part":{"type":"text","text":"Another reply"}})),
    ];
    let read = |rows: &[Value]| {
        project(
            &root,
            Agent::Kimi,
            "sessions/w/s/agents/main/wire.jsonl",
            rows,
        )
    };
    let view = read(&rows);
    assert_eq!(view[1].text, reply);
    assert_eq!(
        view[1].image_urls,
        [svg::sanitize_visualize_svg(&edited).unwrap()]
    );
    assert_eq!(view.iter().map(|m| m.images).sum::<usize>(), 1);
    assert!(!serde_json::to_string(&view).unwrap().contains("hidden()"));
    for (index, key, value) in [
        (2, "parentUuid", json!("unrelated")),
        (2, "result", json!({"isError":true})),
        (1, "isMeta", json!(true)),
        (
            1,
            "args",
            json!({"path":"../drawing.svg","content":original}),
        ),
    ] {
        let mut bad = rows.clone();
        bad[index]["event"][key] = value;
        assert!(read(&bad).iter().all(|m| m.image_urls.is_empty()));
    }
}
