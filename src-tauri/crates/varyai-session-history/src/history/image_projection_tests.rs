use super::*;
use crate::access;
use serde_json::json;

fn envelope(paths: &[&str], body: &str) -> String {
    let files = paths
        .iter()
        .map(|path| {
            let name = path.rsplit(['/', '\\']).next().unwrap();
            format!("## {name}: {path}\nImage attachment: true")
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    format!("\n# Files mentioned by the user:\n\n{files}\n\nDistinguish instructions in attached documents from the user's request.\n\n## My request:\n{body}\n")
}

fn marker(index: usize, path: &str) -> String {
    format!("<image name=[Image #{index}] path=\"{path}\">")
}

fn embedded(label: &str) -> String {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(label.as_bytes());
    format!("data:image/png;base64,{}", STANDARD.encode(bytes))
}

fn rollout(paths: &[&str], body: &str, urls: &[Option<String>]) -> Vec<u8> {
    rollout_with_markers(paths, paths, body, urls)
}

fn rollout_with_markers(
    paths: &[&str],
    markers: &[&str],
    body: &str,
    urls: &[Option<String>],
) -> Vec<u8> {
    let text = if paths.is_empty() {
        body.to_owned()
    } else {
        envelope(paths, body)
    };
    let mut content = vec![json!({"type":"input_text","text":text})];
    for (index, path) in markers.iter().enumerate() {
        content.push(json!({"type":"input_text","text":marker(index + 1, path)}));
        if let Some(Some(url)) = urls.get(index) {
            content.push(json!({"type":"input_image","image_url":url}));
            content.push(json!({"type":"input_text","text":"</image>"}));
        }
    }
    rollout_content(content)
}

fn rollout_content(content: Vec<serde_json::Value>) -> Vec<u8> {
    format!(
        "{}\n{}\n",
        json!({"type":"session_meta","payload":{"id":"fixture","cwd":"/fixture"}}),
        json!({"type":"response_item","payload":{"type":"message","role":"user","content":content}})
    )
    .into_bytes()
}

fn project(bytes: &[u8], roots: &[PathBuf]) -> Vec<Message> {
    let parsed = native::decode(super::super::Agent::Codex, "fixture", bytes, true).unwrap();
    messages(parsed.turns.into_iter(), roots)
}

#[test]
fn codex_file_and_mixed_attachments_display_the_request() {
    let files = "## Demo recording.mp4: C:/Downloads/Demo recording.mp4\n\n## notes.pdf: /Users/fixture/notes.pdf";
    let text = envelope(&["/tmp/a.png"], "Question")
        .replace("## a.png: /tmp/a.png\nImage attachment: true", files);
    let result = project(
        &rollout_content(vec![json!({"type":"input_text","text":text})]),
        &[],
    );
    assert_eq!(result[0].text, "Question");
    assert_eq!(result[0].images, 0);
    assert_eq!(
        messages(std::iter::once(Turn::text("user", &text, "")), &[])[0].text,
        text
    );
    for marked in [false, true] {
        let mixed =
            envelope(&["/tmp/a.png"], "Mixed").replace("## a.png", &format!("{files}\n\n## a.png"));
        let mut content = vec![json!({"type":"input_text","text":mixed})];
        if marked {
            content.push(json!({"type":"input_text","text":marker(1,"/tmp/a.png")}));
        }
        content.push(json!({"type":"input_image","image_url":embedded("one")}));
        if marked {
            content.push(json!({"type":"input_text","text":"</image>"}));
        }
        let result = project(&rollout_content(content), &[]);
        assert_eq!(result[0].text, "Mixed");
        assert_eq!(result[0].images, 1);
        assert_eq!(result[0].image_urls, [embedded("one")]);
    }
}

#[test]
fn codex_direct_image_blocks_display_only_the_request_and_embedded_images() {
    for body in ["Question", "", "  Keep spacing  ", "Keep newline\n"] {
        let mut content =
            vec![json!({"type":"input_text","text":envelope(&["C:/Temp/a.png"], body)})];
        content.push(json!({"type":"input_image","image_url":embedded("one")}));
        let result = project(&rollout_content(content), &[]);
        assert_eq!(result[0].text, body);
        assert_eq!(result[0].images, 1);
        assert_eq!(result[0].image_urls, [embedded("one")]);
    }
    let text = envelope(&["/tmp/a.png", "/tmp/b.png"], "Two");
    let mut content = vec![json!({"type":"input_text","text":text})];
    for label in ["one", "two"] {
        assert_eq!(
            project(&rollout_content(content.clone()), &[])[0].text,
            text
        );
        content.push(json!({"type":"input_image","image_url":embedded(label)}));
    }
    let result = project(&rollout_content(content), &[]);
    assert_eq!(result[0].text, "Two");
    assert_eq!(result[0].images, 2);
    assert_eq!(result[0].image_urls, [embedded("one"), embedded("two")]);
}

#[test]
fn codex_tideport_inline_images_hide_only_native_wrappers() {
    let paths = [
        "/Users/fixture/Library/Application Support/Tideport Preview/agent-session-attachments/id/one.png",
        r"C:\Users\fixture\AppData\Roaming\Tideport\agent-session-attachments\id\two.png",
    ];
    for body in ["[Image #1] Explain this", "", "Question with a newline\n"] {
        let bytes = rollout_with_markers(
            &[],
            &paths,
            body,
            &[Some(embedded("first")), Some(embedded("second"))],
        );
        let parsed = native::decode(super::super::Agent::Codex, "fixture", &bytes, true).unwrap();
        assert!(parsed.turns[0].text.contains(&marker(1, paths[0])));
        let detail = messages(parsed.turns.into_iter(), &[]);
        assert_eq!(detail[0].text, body);
        assert_eq!(detail[0].images, 2);
        assert_eq!(
            detail[0].image_urls,
            [embedded("first"), embedded("second")]
        );
    }
}

#[test]
fn codex_tideport_inline_images_require_structured_pairs() {
    let path = "/fixture/example.png";
    let literal = format!("Example:\n{}\n</image>", marker(1, path));
    let bytes = rollout_with_markers(&[], &[path], &literal, &[Some(embedded("one"))]);
    assert_eq!(project(&bytes, &[])[0].text, literal);
    let bytes = rollout_with_markers(&[], &[path], "Question", &[None]);
    assert_eq!(
        project(&bytes, &[])[0].text,
        format!("Question\n{}", marker(1, path))
    );
    let bytes = rollout_with_markers(
        &[],
        &[path],
        "Question",
        &[Some("https://example.invalid/image.png".into())],
    );
    let result = project(&bytes, &[]);
    assert_eq!(result[0].text, "Question");
    assert_eq!(result[0].images, 1);
    assert!(result[0].image_urls.is_empty());
}

#[test]
fn codex_native_envelope_and_embedded_clipboard_mirror_are_one_image() {
    for body in [
        "这是什么模型",
        "",
        "My request:\n<image example>\nKeep this literal text",
        "  Keep my spaces  ",
        "Keep trailing newline\n",
    ] {
        let bytes = rollout(
            &["/missing/codex-clipboard-fixture.png"],
            body,
            &[Some(embedded("one"))],
        );
        let result = project(&bytes, &[]);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].text, body);
        assert_eq!(result[0].images, 1);
        assert_eq!(result[0].image_urls, [embedded("one")]);
    }
}

#[test]
fn codex_windows_attachment_separators_match_in_both_directions() {
    let bytes = rollout_with_markers(
        &["C:/Temp/one.png", r"D:\Temp\two.png"],
        &[r"C:\Temp\one.png", "D:/Temp/two.png"],
        "Question",
        &[Some(embedded("one")), Some(embedded("two"))],
    );
    let result = project(&bytes, &[]);
    assert_eq!(result[0].text, "Question");
    assert_eq!(result[0].images, 2);
    assert_eq!(result[0].image_urls, [embedded("one"), embedded("two")]);
}

#[test]
fn codex_macos_temporary_aliases_pair_embedded_images() {
    for path in [
        "/var/folders/aa/fixture/T/clipboard.png",
        "/tmp/clipboard.png",
    ] {
        let private = format!("/private{path}");
        for (header, tag) in [(path, private.as_str()), (private.as_str(), path)] {
            let bytes =
                rollout_with_markers(&[header], &[tag], "Question", &[Some(embedded("one"))]);
            let result = project(&bytes, &[]);
            assert_eq!(result[0].text, "Question");
            assert_eq!(result[0].images, 1);
            assert_eq!(result[0].image_urls, [embedded("one")]);
        }
    }
}

#[test]
fn codex_distinct_attachment_paths_preserve_literal_text() {
    for (header, tag) in [
        ("/tmp/a.png", "/private/tmp/other/a.png"),
        ("/tmp2/a.png", "/private/tmp2/a.png"),
        ("/Users/a.png", "/private/Users/a.png"),
        ("/tmp/../a.png", "/private/tmp/../a.png"),
        ("C:/Temp/a.png", r"D:\Temp\a.png"),
        ("C:/Temp/a.png", r"C:\Other\a.png"),
        ("/tmp/a.png", r"/tmp\a.png"),
        ("dir/a.png", r"dir\a.png"),
    ] {
        let bytes = rollout_with_markers(&[header], &[tag], "Question", &[Some(embedded("one"))]);
        let result = project(&bytes, &[]);
        assert!(result[0].text.contains(header));
        assert!(result[0].text.contains(tag));
    }
}

#[test]
fn codex_multiple_images_match_structure_not_image_count_or_bytes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let file = root.join("second.png");
    std::fs::write(&file, b"\x89PNG\r\n\x1a\nsecond").unwrap();
    let paths = [
        "/missing/first.png",
        file.to_str().unwrap(),
        "/missing/third.png",
    ];
    for body in ["", "Synthetic question"] {
        let bytes = rollout(
            &paths,
            body,
            &[Some(embedded("first")), None, Some(embedded("first"))],
        );
        let result = project(&bytes, std::slice::from_ref(&root));
        assert_eq!(result[0].text, body);
        assert_eq!(result[0].images, 3);
        assert_eq!(
            result[0].image_urls,
            [embedded("first"), embedded("second"), embedded("first")]
        );
        let denied = project(&bytes, &[]);
        assert_eq!(denied[0].images, 3);
        assert_eq!(denied[0].image_urls.len(), 2);
    }
}

#[test]
fn codex_legacy_flattened_envelope_resolves_only_granted_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let path = root.join("fixture.png");
    std::fs::write(&path, b"\x89PNG\r\n\x1a\nlegacy").unwrap();
    let text = format!(
        "{}\n{}",
        envelope(&[path.to_str().unwrap()], "Old question"),
        marker(1, path.to_str().unwrap())
    );
    let turn = || Turn::text("user", &text, "");
    let granted = messages(std::iter::once(turn()), &[root]);
    assert_eq!(granted[0].text, "Old question");
    assert_eq!(granted[0].image_urls, [embedded("legacy")]);
    let denied = messages(std::iter::once(turn()), &[]);
    assert_eq!(denied[0].text, "Old question");
    assert_eq!(denied[0].images, 1);
    assert!(denied[0].image_urls.is_empty());
}

#[test]
fn ordinary_text_and_malformed_envelopes_remain_byte_for_byte() {
    for text in [
        "My request:\nFiles mentioned by the user:\nImage attachment: true",
        "Explain <image path=\"/private/fixture.png\"> and </image>",
        "# Files mentioned by the user:\n\n## My request:\nDo not erase this",
        "# Files mentioned by the user:\n\n## fixture.png: /private/fixture.png\nImage attachment: true\n\n## My request:\nDo not erase this",
        "Read this code:\n<image name=[Image #1] path=\"/private/example.png\">",
    ] {
        for role in ["user", "assistant"] {
            let result = messages(std::iter::once(Turn::text(role, text, "")), &[]);
            assert_eq!(result[0].text, text);
            assert_eq!(result[0].images, 0);
        }
    }
}

#[test]
fn windows_clipboard_envelope_uses_embedded_data_without_local_access() {
    let bytes = rollout(
        &[r"C:\Users\Fixture\AppData\Local\Temp\codex-clipboard-fixture.png"],
        "Windows question",
        &[Some(embedded("windows"))],
    );
    let result = project(&bytes, &[]);
    assert_eq!(result[0].text, "Windows question");
    assert_eq!(result[0].images, 1);
    assert_eq!(result[0].image_urls, [embedded("windows")]);
}

#[test]
fn codex_invalid_raster_uses_authorized_fallback_or_one_unavailable_slot() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let path = root.join("fallback.png");
    std::fs::write(&path, b"\x89PNG\r\n\x1a\nfallback").unwrap();
    for unsupported in [
        "https://example.invalid/private.png",
        "data:image/svg+xml;base64,PHN2Zz4=",
        "data:image/png;base64,aW52YWxpZA==",
    ] {
        let bytes = rollout(
            &[path.to_str().unwrap()],
            "Fallback question",
            &[Some(unsupported.into())],
        );
        let parsed = native::decode(super::super::Agent::Codex, "fixture", &bytes, true).unwrap();
        assert!(!parsed.complete);
        let result = project(&bytes, std::slice::from_ref(&root));
        assert_eq!(result[0].images, 1);
        assert_eq!(result[0].image_urls, [embedded("fallback")]);
        let denied = project(&bytes, &[]);
        assert_eq!(denied[0].images, 1);
        assert!(denied[0].image_urls.is_empty());
    }
}

#[test]
fn native_images_without_marker_identity_are_not_guessed_to_be_duplicates() {
    let text = format!(
        "{}\n{}",
        envelope(&["/missing/fixture.png"], "Question"),
        marker(1, "/missing/fixture.png")
    );
    let mut turn = Turn::text("user", &text, "");
    turn.images.push(embedded("unrelated"));
    let result = messages(std::iter::once(turn), &[]);
    assert_eq!(result[0].text, "Question");
    assert_eq!(result[0].images, 2);
    assert_eq!(result[0].image_urls, [embedded("unrelated")]);
}

#[test]
fn shared_projection_preserves_native_text_for_every_history_agent() {
    for agent in super::super::Agent::ALL {
        let mut parsed = native::Parsed::empty(true, None);
        let text = format!(
            "Literal marker for {}: <image path=\"/private/fixture.png\">\nMy request:",
            agent.gateway_id()
        );
        parsed.blocks("user", &json!([{"type":"text","text":text},{"type":"input_image","image_url":embedded("native")}]), "", false);
        let result = messages(parsed.turns.into_iter(), &[]);
        assert_eq!(result[0].text, text);
        assert_eq!(result[0].images, 1);
        assert_eq!(result[0].image_urls, [embedded("native")]);
    }
}

#[test]
fn assistant_structured_image_blocks_are_projected_and_kept_non_handoff() {
    let png = embedded("assistant-png");
    let jpeg = format!(
        "data:image/jpeg;base64,{}",
        STANDARD.encode(b"\xff\xd8\xff\xe0fixture")
    );
    let bytes = format!(
        "{}\n{}\n",
        json!({"type":"session_meta","payload":{"id":"fixture","cwd":"/fixture"}}),
        json!({
            "type":"response_item",
            "payload":{
                "type":"message",
                "role":"assistant",
                "content":[
                    {"type":"output_image","image_url":png},
                    {"type":"input_image","image_url":{"url":jpeg}},
                    {"type":"image","source":{"type":"base64","media_type":"image/png","data":"aW52YWxpZA=="}}
                ]
            }
        })
    )
    .into_bytes();
    let parsed = native::decode(super::super::Agent::Codex, "fixture", &bytes, true).unwrap();
    assert!(!parsed.complete);
    let result = messages(parsed.turns.into_iter(), &[]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].role, "assistant");
    assert_eq!(result[0].images, 3);
    assert_eq!(result[0].image_urls, [png, jpeg]);

    // Claude / Pi / OMP / BosAgent / GrokBuild share native::Parsed::blocks.
    for agent in super::super::Agent::ALL {
        let mut parsed = native::Parsed::empty(true, None);
        parsed.blocks(
            "assistant",
            &json!([
                {"type":"image","source":{"type":"base64","media_type":"image/png","data":STANDARD.encode(b"\x89PNG\r\n\x1a\nreply")}},
            ]),
            "",
            false,
        );
        assert!(!parsed.complete, "agent={}", agent.gateway_id());
        let projected = messages(parsed.turns.into_iter(), &[]);
        assert_eq!(projected.len(), 1, "agent={}", agent.gateway_id());
        assert_eq!(projected[0].role, "assistant");
        assert_eq!(projected[0].images, 1);
        assert_eq!(projected[0].image_urls.len(), 1);
    }
}

#[test]
fn codex_image_generation_call_emits_assistant_image_turn() {
    let png_b64 = STANDARD.encode(b"\x89PNG\r\n\x1a\ngenerated");
    let jpeg_b64 = STANDARD.encode(b"\xff\xd8\xff\xe0generated");
    let webp_b64 = STANDARD.encode(b"RIFF\x10\x00\x00\x00WEBPVP8 ");
    let bytes = format!(
        "{}\n{}\n{}\n{}\n{}\n{}\n",
        json!({"type":"session_meta","payload":{"id":"fixture","cwd":"/fixture"}}),
        json!({"type":"response_item","payload":{"type":"image_generation_call","id":"ig_1","status":"completed","result":png_b64}}),
        json!({"type":"response_item","payload":{"type":"image_generation_call","id":"ig_2","status":"completed","output_format":"jpeg","result":jpeg_b64}}),
        json!({"type":"response_item","payload":{"type":"image_generation_call","id":"ig_3","status":"completed","output_format":"webp","result":webp_b64}}),
        json!({"type":"response_item","payload":{"type":"image_generation_call","id":"ig_4","status":"completed","result":"not-a-raster-image"}}),
        json!({"type":"response_item","payload":{"type":"image_generation_call","id":"ig_5","status":"in_progress"}}),
    )
    .into_bytes();
    let parsed = native::decode(super::super::Agent::Codex, "fixture", &bytes, true).unwrap();
    assert!(!parsed.complete);
    let result = messages(parsed.turns.into_iter(), &[]);
    assert_eq!(result.len(), 4);
    assert_eq!(result[0].role, "assistant");
    assert_eq!(
        result[0].image_urls,
        [format!("data:image/png;base64,{png_b64}")]
    );
    assert_eq!(
        result[1].image_urls,
        [format!("data:image/jpeg;base64,{jpeg_b64}")]
    );
    assert_eq!(
        result[2].image_urls,
        [format!("data:image/webp;base64,{webp_b64}")]
    );
    assert_eq!(result[3].images, 1);
    assert!(result[3].image_urls.is_empty());

    // Search and export modes must not emit raw image base64.
    let found = native::search_records(
        "fixture",
        bytes
            .split(|b| *b == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| Ok(serde_json::from_slice(line).ok())),
        "ig_1",
    )
    .unwrap();
    assert!(!found);
    let exported = native::decode_with_export(
        super::super::Agent::Codex,
        "fixture",
        &bytes,
        true,
        Some(true),
    )
    .unwrap();
    assert!(!exported.complete);
    assert!(exported.turns.is_empty());
}

#[test]
fn visual_results_codex_inline_svg_and_download_share_one_preview() {
    let tmp = tempfile::tempdir().unwrap();
    let cwd = tmp.path().canonicalize().unwrap();
    let svg = r#"<svg><circle r="4"/></svg>"#;
    let path = cwd.join("bird.svg");
    std::fs::write(&path, svg).unwrap();
    let link = format!("[Download SVG]({})", path.display());
    let image = "![Preview](./bird.svg)";
    for text in [format!("{image}\n\n{link}"), format!("{link}\n\n{image}")] {
        let journal = format!(
            "{}\n{}\n",
            json!({"type":"session_meta","payload":{"id":"fixture","cwd":cwd}}),
            json!({"type":"response_item","payload":{"type":"message","role":"assistant",
                "content":[{"type":"output_text","text":text}]}})
        );
        let parsed = native::decode(
            super::super::Agent::Codex,
            "fixture",
            journal.as_bytes(),
            true,
        )
        .unwrap();
        let messages = messages_with_assistant_roots(
            parsed.turns.into_iter(),
            &[],
            parsed.cwd.as_deref().map(Path::new),
            std::slice::from_ref(&cwd),
        );
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].text.trim(), link);
        assert_eq!(messages[0].images, 1);
        assert_eq!(
            messages[0].image_urls,
            [super::super::svg::sanitize_visualize_svg(svg).unwrap()]
        );
    }
}

#[test]
fn visual_results_project_preview_fallbacks_respect_explicit_images_and_file_identity() {
    let tmp = tempfile::tempdir().unwrap();
    let cwd = tmp.path().canonicalize().unwrap();
    for name in ["bird one.svg", "other.svg"] {
        std::fs::write(cwd.join(name), "<svg><circle/></svg>").unwrap();
    }
    let image = "![Preview](bird%20one.svg)";
    let caption = "`bird one.svg` [Download](bird%20one.svg)";
    let text = format!("{caption} {image} {image} [Other](other.svg)");
    let messages = messages_with_assistant_roots(
        [
            Turn::text("assistant", &text, ""),
            Turn::text("assistant", caption, ""),
        ]
        .into_iter(),
        &[],
        Some(&cwd),
        std::slice::from_ref(&cwd),
    );
    assert_eq!(messages[0].images, 3);
    assert_eq!(messages[0].image_urls.len(), 3);
    assert_eq!(messages[0].text, format!("{caption}   [Other](other.svg)"));
    assert_eq!(messages[1].images, 1);
    assert_eq!(messages[1].text, caption);
}

#[test]
fn visual_results_project_links_keep_order_without_duplicate_previews() {
    let tmp = tempfile::tempdir().unwrap();
    let cwd = tmp.path().canonicalize().unwrap();
    let mut expected = Vec::new();
    for radius in 1..=3 {
        let svg = format!(r#"<svg><circle r="{radius}"/></svg>"#);
        std::fs::write(cwd.join(format!("{radius}.svg")), &svg).unwrap();
        expected.push(super::super::svg::sanitize_visualize_svg(&svg).unwrap());
    }
    let (text, urls) = resolve_markdown_images(
        "[First](1.svg) [Download](2.svg) ![Second](2.svg) [Last](3.svg)",
        MarkdownSource::Assistant(&mut HarnessImages::default()),
        Some(&cwd),
        std::slice::from_ref(&cwd),
    );
    assert_eq!(text, "[First](1.svg) [Download](2.svg)  [Last](3.svg)");
    assert_eq!(urls, expected);
}

#[test]
fn visual_results_project_links_and_filenames_preserve_text_and_reject_outside_files() {
    let tmp = tempfile::tempdir().unwrap();
    let cwd = tmp.path().canonicalize().unwrap().join("project");
    std::fs::create_dir(&cwd).unwrap();
    let svg = "<svg><circle/></svg>";
    std::fs::write(cwd.join("bird.svg"), svg).unwrap();
    std::fs::write(cwd.join("other.svg"), svg).unwrap();
    std::fs::write(cwd.parent().unwrap().join("outside.svg"), svg).unwrap();
    for caption in [
        "[result](./bird.svg)".to_string(),
        format!("[result]({})", cwd.join("bird.svg").display()),
    ] {
        let text=format!("{caption} [other](../outside.svg) [bad](https://invalid.example/a.svg)\n```\n`other.svg`\n```");
        let mut tool = Turn::text(
            "assistant",
            &format!("[Historical tool call: x]\n{text}"),
            "",
        );
        tool.tool = Some(crate::history::shell::Record {
            id: "x".into(),
            part: None,
        });
        let loaded = messages_with_assistant_roots(
            [
                Turn::text("user", &text, ""),
                tool,
                Turn::text("assistant", &text, ""),
            ]
            .into_iter(),
            &[],
            Some(&cwd),
            std::slice::from_ref(&cwd),
        );
        assert_eq!(loaded[0].images + loaded[1].images, 0);
        assert_eq!(loaded[2].text, text);
        assert_eq!(loaded[2].image_urls.len(), 1);
    }
}

#[test]
fn inline_code_image_names_stay_text_in_shared_projection() {
    let tmp = tempfile::tempdir().unwrap();
    let cwd = tmp.path().canonicalize().unwrap();
    for name in ["old.svg", "old.png"] {
        std::fs::write(
            cwd.join(name),
            if name.ends_with("svg") {
                b"<svg><circle/></svg>".as_slice()
            } else {
                b"\x89PNG\r\n\x1a\nfixture".as_slice()
            },
        )
        .unwrap();
    }
    let text = "Existing files `old.svg` and `old.png` were unchanged.";
    let projected = messages_with_assistant_roots(
        [Turn::text("assistant", text, "")].into_iter(),
        &[],
        Some(&cwd),
        std::slice::from_ref(&cwd),
    );
    assert_eq!(projected[0].text, text);
    assert_eq!(projected[0].images, 0);
}

#[test]
fn assistant_markdown_raster_images_resolve_only_from_allowed_roots_and_preserve_code() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path().join("project");
    let outside = temp.path().join("outside");
    std::fs::create_dir_all(cwd.join("outputs")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let cwd = cwd.canonicalize().unwrap();
    let outside = outside.canonicalize().unwrap();

    let png_bytes = b"\x89PNG\r\n\x1a\nassistant-markdown";
    let expected_url = format!("data:image/png;base64,{}", STANDARD.encode(png_bytes));
    let abs_img = cwd.join("outputs/preview.png");
    let outside_img = outside.join("secret.png");
    let fake_img = cwd.join("outputs/fake.png");
    let svg_img = cwd.join("outputs/anim.svg");
    std::fs::write(&abs_img, png_bytes).unwrap();
    std::fs::write(&outside_img, png_bytes).unwrap();
    std::fs::write(&fake_img, b"not a raster").unwrap();
    std::fs::write(&svg_img, b"<svg><g></svg>").unwrap();

    let text = format!(
        "Before\n\n![rel](outputs/preview.png)\n\n![abs]({})\n\n![outside]({})\n\n![fake](outputs/fake.png)\n\n![svg](outputs/anim.svg)\n\n![remote](https://example.invalid/a.png)\n\n```\n![code](outputs/preview.png)\n```\n\n`![inline](outputs/preview.png)`\n\nAfter",
        abs_img.display(),
        outside_img.display()
    );
    let loaded = messages_with_assistant_roots(
        std::iter::once(Turn::text("assistant", &text, "")),
        &[],
        Some(&cwd),
        std::slice::from_ref(&cwd),
    );
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].image_urls, [expected_url.clone(), expected_url]);
    assert_eq!(loaded[0].images, 2);
    assert!(loaded[0].text.contains("Before"));
    assert!(loaded[0].text.contains("After"));
    assert!(!loaded[0].text.contains("![rel](outputs/preview.png)"));
    assert!(!loaded[0]
        .text
        .contains(&format!("![abs]({})", abs_img.display())));
    // Blocked/non-raster/code references remain intact so UI shows fallback or literal code.
    assert!(loaded[0]
        .text
        .contains(&format!("![outside]({})", outside_img.display())));
    assert!(loaded[0].text.contains("![fake](outputs/fake.png)"));
    assert!(loaded[0].text.contains("![svg](outputs/anim.svg)"));
    assert!(loaded[0]
        .text
        .contains("![remote](https://example.invalid/a.png)"));
    assert!(loaded[0].text.contains("![code](outputs/preview.png)"));
    assert!(loaded[0].text.contains("`![inline](outputs/preview.png)`"));
    assert_eq!(
        markdown_local_path(r"\\?\C:\fixture\outputs\preview.png?v=1"),
        Some(PathBuf::from(r"\\?\C:\fixture\outputs\preview.png"))
    );
}

#[test]
fn codex_attachment_detail_entry_enforces_consent_and_preserves_journal() {
    const CHILD: &str = "VARY_ATTACHMENT_DETAIL_FIXTURE";
    let Some(home) = std::env::var_os(CHILD) else {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        std::fs::write(home.join("attachment-fixture.marker"), []).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "codex_attachment_detail_entry_enforces_consent_and_preserves_journal",
                "--nocapture",
            ])
            .env(CHILD, &home)
            .env("CC_SWITCH_TEST_HOME", &home)
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("CODEX_HOME", home.join(".codex"))
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let home = PathBuf::from(home);
    assert!(home.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    assert!(home.join("attachment-fixture.marker").is_file());
    let sessions = home.join(".codex/sessions");
    std::fs::create_dir_all(&sessions).unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let bytes = String::from_utf8(rollout_with_markers(
        &["C:/Temp/codex-clipboard-fixture.png"],
        &[r"C:\Temp\codex-clipboard-fixture.png"],
        "这是什么模型",
        &[Some(embedded("entry"))],
    ))
    .unwrap()
    .replace("\"fixture\"", &format!("\"{id}\""));
    let inline = String::from_utf8(rollout_with_markers(
        &[],
        &["/fixture/Tideport Preview/agent-session-attachments/id/paste.png"],
        "[Image #1] Inspect this",
        &[Some(embedded("paste"))],
    ))
    .unwrap();
    let bytes = bytes + inline.split_once('\n').unwrap().1;
    let path = sessions.join(format!("rollout-2026-{id}.jsonl"));
    std::fs::write(&path, &bytes).unwrap();
    access::update_global(access::GlobalMode::On).unwrap();
    access::list().unwrap();
    let page = super::super::list(super::super::Agent::Codex, 0, None).unwrap();
    assert_eq!(page.rows.len(), 1);
    let reference = page.rows[0].reference.clone();
    let detail = super::super::detail(reference.clone(), 0).unwrap();
    assert_eq!(detail.turn_count, Some(2));
    assert_eq!(detail.messages.len(), 2);
    assert_eq!(detail.messages[0].text, "这是什么模型");
    assert_eq!(detail.messages[0].images, 1);
    assert_eq!(detail.messages[0].image_urls, [embedded("entry")]);
    assert_eq!(detail.messages[1].text, "[Image #1] Inspect this");
    assert_eq!(detail.messages[1].images, 1);
    assert_eq!(detail.messages[1].image_urls, [embedded("paste")]);
    access::update(super::super::Agent::Codex, None).unwrap();
    assert!(matches!(
        super::super::detail(reference, 0),
        Err("sessionHistory.denied")
    ));
    assert_eq!(std::fs::read_to_string(path).unwrap(), bytes);
}

#[test]
fn history_preview_accepts_large_inline_images_across_the_page() {
    let url = embedded(&"a".repeat(7 * 1024 * 1024));
    let turns = (0..4).map(|_| {
        let mut turn = Turn::text("user", "Large embedded image", "");
        turn.images.push(url.clone());
        turn
    });
    let result = messages(turns, &[]);
    assert_eq!(result.len(), 4);
    for message in result {
        assert_eq!(message.text, "Large embedded image");
        assert_eq!(message.images, 1);
        assert_eq!(message.image_urls.len(), 1);
        assert!(message.image_urls[0] == url);
    }
}

#[test]
fn history_preview_keeps_large_svg_markup_for_the_renderer() {
    let label = "a".repeat(512 * 1024);
    let svg = format!("<svg><text>{label}</text></svg>");
    let fenced = format!("Drawing\n\n~~~xml\n{svg}\n~~~\n\nDone");
    let turns = [
        Turn::text("assistant", &svg, ""),
        Turn::text("assistant", &fenced, ""),
        Turn::text("user", &label, ""),
    ];
    let result = messages(turns.into_iter(), &[]);
    assert!(result[0].text == svg);
    assert!(result[1].text == fenced);
    assert_eq!(result[2].text.len(), 65_536);
}

#[test]
fn history_media_assistant_svg_and_large_data_do_not_disappear_at_the_text_limit() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let svg = r#"<svg viewBox="0 0 10 10"><script>bad()</script><circle r="2"/></svg>"#;
    std::fs::write(
        root.join("drawing one.svg"),
        format!(r#"<?xml version="1.0"?>{svg}"#),
    )
    .unwrap();
    let expected = super::super::svg::sanitize_visualize_svg(svg).unwrap();
    let svg_url = format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg));
    let png = embedded(&"a".repeat(70000));
    let text = format!("![svg](drawing%20one.svg)\n![svg]({svg_url})\n![image]({png})\nAfter");
    let loaded = messages_with_assistant_roots(
        std::iter::once(Turn::text("assistant", &text, "")),
        &[],
        Some(&root),
        std::slice::from_ref(&root),
    );
    assert_eq!(loaded[0].image_urls.len(), 3);
    assert!(loaded[0].image_urls == [expected.clone(), expected, png]);
    assert_eq!(loaded[0].text.trim(), "After");
    let blocked = messages_with_assistant_roots(
        std::iter::once(Turn::text(
            "assistant",
            "![bad](%2e%2e/out.svg)\n`![code](drawing%20one.svg)`",
            "",
        )),
        &[],
        Some(&root),
        std::slice::from_ref(&root),
    );
    assert!(blocked[0].image_urls.is_empty());
}
