//! Buffered native SSE text projection. Metadata and executable carriers are never restored.
use crate::proxy::security::doubao_restoration::DoubaoTurn;
use serde_json::Value;
use std::collections::HashMap;

pub(super) const MAX_BODY: usize = 8 * 1024 * 1024;

struct Frame {
    prefix: String,
    data: Value,
    suffix: String,
}
#[derive(Default)]
struct Run {
    parts: Vec<(usize, String)>,
    text: String,
}

fn flush(run: &mut Run, frames: &mut [Frame], turn: &DoubaoTurn) -> Result<(), ()> {
    if run.parts.is_empty() {
        return Ok(());
    }
    let restored = turn.restore(&run.text)?;
    let last = run.parts.len() - 1;
    for (index, (frame, path)) in run.parts.iter().enumerate() {
        let slot = frames[*frame].data.pointer_mut(path).ok_or(())?;
        *slot = if index == last {
            Value::String(restored.clone())
        } else {
            Value::String(String::new())
        };
    }
    run.parts.clear();
    run.text.clear();
    Ok(())
}

pub(super) fn restore_sse(body: &str, turn: &DoubaoTurn) -> Result<String, ()> {
    if body.len() > MAX_BODY {
        return Err(());
    }
    // Parse whole SSE records, supporting CRLF and multiline data without altering event/id fields.
    let normalized = body.replace("\r\n", "\n");
    let mut frames = Vec::new();
    let mut events = Vec::new();
    for record in normalized.split("\n\n") {
        if record.is_empty() {
            continue;
        }
        let mut prefix = String::new();
        let mut data = Vec::new();
        let mut event = String::new();
        for line in record.lines() {
            if let Some(value) = line.strip_prefix("data:") {
                data.push(value.trim_start());
            } else {
                if let Some(value) = line.strip_prefix("event:") {
                    event = value.trim().into();
                }
                prefix.push_str(line);
                prefix.push('\n');
            }
        }
        let joined = data.join("\n");
        if joined.is_empty() || joined == "[DONE]" {
            frames.push(Frame {
                prefix: record.to_owned(),
                data: Value::Null,
                suffix: "\n\n".into(),
            });
        } else {
            frames.push(Frame {
                prefix,
                data: serde_json::from_str(&joined).map_err(|_| ())?,
                suffix: "\n\n".into(),
            });
        }
        events.push(event);
    }
    let mut runs: HashMap<(String, String), Run> = HashMap::new();
    let mut delta: Option<(String, String)> = None;
    for index in 0..frames.len() {
        let data = &frames[index].data;
        let mut sites = Vec::new();
        let mut boundaries = Vec::new();
        match events[index].as_str() {
            "CHUNK_DELTA" => {
                if let Some((message, block)) = &delta {
                    if data["text"].is_string() {
                        sites.push((message.clone(), block.clone(), 1, "/text".into()));
                    }
                }
            }
            "STREAM_CHUNK" => {
                let message = data["message_id"].as_str().ok_or(())?.to_owned();
                delta = None;
                if let Some(ops) = data["patch_op"].as_array() {
                    for (op_index, op) in ops.iter().enumerate() {
                        if op["patch_object"] != 1 {
                            continue;
                        }
                        let kind = op["patch_type"].as_u64().ok_or(())?;
                        if kind != 1 {
                            // Whole-list replacement/deletion ends every previous append run.
                            boundaries.push(message.clone());
                        }
                        if let Some(blocks) = op
                            .pointer("/patch_value/content_block")
                            .and_then(Value::as_array)
                        {
                            for (block_index, block) in blocks.iter().enumerate() {
                                if block["patch_type"] == 3 {
                                    if let Some(id) = block["block_id"].as_str() {
                                        sites.push((message.clone(), id.into(), 3, String::new()));
                                    }
                                    continue;
                                }
                                if block["block_type"] != 10000 {
                                    delta = None;
                                    continue;
                                }
                                let id = block["block_id"].as_str().ok_or(())?.to_owned();
                                if ops.len() == 1 && blocks.len() == 1 {
                                    delta = Some((message.clone(), id.clone()));
                                }
                                let kind = block["patch_type"].as_u64().unwrap_or(kind);
                                let path = format!("/patch_op/{op_index}/patch_value/content_block/{block_index}/content/text_block/text");
                                if block.pointer("/content/text_block/text").is_some() {
                                    sites.push((message.clone(), id, kind, path));
                                }
                            }
                        }
                    }
                }
            }
            "STREAM_MSG_NOTIFY" | "FULL_MSG_NOTIFY" => {
                let (message, base) = if events[index] == "FULL_MSG_NOTIFY" {
                    (&data["message"], "/message")
                } else {
                    (data, "")
                };
                let id = message["message_id"]
                    .as_str()
                    .or_else(|| message.pointer("/meta/message_id").and_then(Value::as_str))
                    .ok_or(())?
                    .to_owned();
                boundaries.push(id.clone());
                let content_path = if events[index] == "FULL_MSG_NOTIFY" {
                    format!("{base}/content_block")
                } else {
                    "/content/content_block".into()
                };
                if let Some(blocks) = data.pointer(&content_path).and_then(Value::as_array) {
                    for (bi, block) in blocks.iter().enumerate() {
                        if block["block_type"] == 10000
                            && block.pointer("/content/text_block/text").is_some()
                        {
                            sites.push((
                                id.clone(),
                                block["block_id"].as_str().ok_or(())?.into(),
                                2,
                                format!("{content_path}/{bi}/content/text_block/text"),
                            ));
                        }
                    }
                }
            }
            _ => {}
        }
        for message in boundaries {
            for ((owner, _), run) in runs.iter_mut() {
                if owner == &message {
                    flush(run, &mut frames, turn)?;
                }
            }
        }
        for (message, block, kind, path) in sites {
            let run = runs.entry((message, block)).or_default();
            if kind != 1 {
                flush(run, &mut frames, turn)?;
            }
            if kind == 3 {
                continue;
            }
            let text = frames[index]
                .data
                .pointer(&path)
                .and_then(Value::as_str)
                .ok_or(())?;
            if !matches!(kind, 1 | 2) {
                return Err(());
            }
            if run
                .text
                .len()
                .checked_add(text.len())
                .is_none_or(|n| n > MAX_BODY)
            {
                return Err(());
            }
            run.text.push_str(text);
            run.parts.push((index, path));
        }
    }
    for run in runs.values_mut() {
        flush(run, &mut frames, turn)?;
    }
    let mut output = String::new();
    for frame in frames {
        output.push_str(&frame.prefix);
        if !frame.data.is_null() {
            output.push_str("data: ");
            output.push_str(&serde_json::to_string(&frame.data).map_err(|_| ())?);
        }
        output.push_str(&frame.suffix);
        if output.len() > MAX_BODY {
            return Err(());
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::security::{types::AuditAction, SecurityRuntimeConfig};
    use serde_json::json;

    fn fixture() -> (DoubaoTurn, String) {
        let mut policy = SecurityRuntimeConfig::default();
        policy
            .builtin_action_overrides
            .insert("chinese_phone_number".into(), AuditAction::RedactRestore);
        let mut input = json!({"messages":[{"content":"13800138000"}]});
        let turn = DoubaoTurn::prepare_fixture(&mut input, &policy).unwrap();
        (
            turn,
            input["messages"][0]["content"].as_str().unwrap().to_owned(),
        )
    }
    fn chunk(text: &str, message: &str, block: &str, kind: u64) -> Value {
        json!({"message_id":message,"patch_op":[{"patch_object":1,"patch_type":1,"patch_value":{"content_block":[{"block_type":10000,"block_id":block,"patch_type":kind,"content":{"text_block":{"text":text}},"is_finish":false}]}}]})
    }
    fn frame(event: &str, data: Value) -> String {
        format!("event: {event}\nid: synthetic\ndata: {data}\n\n")
    }
    fn parsed(body: &str) -> Vec<Value> {
        body.lines()
            .filter_map(|line| line.strip_prefix("data: "))
            .map(|data| serde_json::from_str(data).unwrap())
            .collect()
    }
    const TEXT: &str = "/patch_op/0/patch_value/content_block/0/content/text_block/text";

    #[test]
    fn restores_every_token_split_and_preserves_native_metadata() {
        let (turn, token) = fixture();
        for split in 1..token.len() {
            if !token.is_char_boundary(split) {
                continue;
            }
            let a = chunk(&token[..split], "m1", "b1", 1);
            let b = chunk(&token[split..], "m1", "b1", 1);
            let restored = restore_sse(
                &(frame("STREAM_CHUNK", a.clone()) + &frame("STREAM_CHUNK", b.clone())),
                &turn,
            )
            .unwrap();
            let mut events = parsed(&restored);
            assert_eq!(events[0].pointer(TEXT).unwrap().as_str().unwrap(), "");
            assert_eq!(
                events[1].pointer(TEXT).unwrap().as_str().unwrap(),
                "13800138000"
            );
            *events[0].pointer_mut(TEXT).unwrap() = a.pointer(TEXT).unwrap().clone();
            *events[1].pointer_mut(TEXT).unwrap() = b.pointer(TEXT).unwrap().clone();
            assert_eq!(events, vec![a, b]);
            assert_eq!(restored.matches("id: synthetic").count(), 2);
        }
    }

    #[test]
    fn chunk_delta_uses_only_its_visible_text_target() {
        let (turn, token) = fixture();
        let split = token.len() / 2;
        let tool = json!({"message_id":"m1","patch_op":[{"patch_object":1,"patch_type":1,"patch_value":{"content_block":[{"block_id":"tool","block_type":10019,"content":{"file_operation_block":{"file_content":token}}}]}}]});
        let body = frame("STREAM_CHUNK", chunk(&token[..split], "m1", "b1", 1))
            + &frame("CHUNK_DELTA", json!({"text":&token[split..]}))
            + &frame("STREAM_CHUNK", tool.clone())
            + &frame("CHUNK_DELTA", json!({"text":token}));
        let events = parsed(&restore_sse(&body, &turn).unwrap());
        assert_eq!(events[1]["text"], "13800138000");
        assert_eq!(events[2], tool);
        assert_eq!(events[3]["text"], token);
    }

    #[test]
    fn snapshots_replace_isolated_blocks_and_foreign_tokens_stay_literal() {
        let (turn, token) = fixture();
        let (_, foreign) = fixture();
        let snap = json!({"message":{"message_id":"m1","content_block":[{"block_type":10000,"block_id":"b1","content":{"text_block":{"text":token}}}],"ext":{"opaque":token}}});
        let body = frame("STREAM_CHUNK", chunk(&token, "m1", "b1", 1))
            + &frame("STREAM_CHUNK", chunk("replacement", "m1", "b1", 2))
            + &frame("STREAM_CHUNK", chunk(&foreign, "m2", "b1", 1))
            + &frame("FULL_MSG_NOTIFY", snap.clone());
        let events = parsed(&restore_sse(&body, &turn).unwrap());
        assert_eq!(events[0].pointer(TEXT).unwrap(), "13800138000");
        assert_eq!(events[1].pointer(TEXT).unwrap(), "replacement");
        assert_eq!(events[2].pointer(TEXT).unwrap(), &foreign);
        assert_eq!(
            events[3]
                .pointer("/message/content_block/0/content/text_block/text")
                .unwrap(),
            "13800138000"
        );
        assert_eq!(events[3]["message"]["ext"], snap["message"]["ext"]);
    }

    #[test]
    fn deleting_a_block_breaks_token_fragment_continuity() {
        let (turn, token) = fixture();
        let split = token.len() / 2;
        let deleted = json!({"message_id":"m1","patch_op":[{"patch_object":1,"patch_type":1,"patch_value":{"content_block":[{"block_id":"b1","patch_type":3}]}}]});
        let body = frame("STREAM_CHUNK", chunk(&token[..split], "m1", "b1", 1))
            + &frame("STREAM_CHUNK", deleted.clone())
            + &frame("STREAM_CHUNK", chunk(&token[split..], "m1", "b1", 1));
        let events = parsed(&restore_sse(&body, &turn).unwrap());
        assert_eq!(events[0].pointer(TEXT).unwrap(), &token[..split]);
        assert_eq!(events[1], deleted);
        assert_eq!(events[2].pointer(TEXT).unwrap(), &token[split..]);
    }

    #[test]
    fn malformed_or_oversized_reply_cannot_partially_restore() {
        let (turn, _) = fixture();
        assert!(restore_sse("event: STREAM_CHUNK\ndata: {bad}\n\n", &turn).is_err());
        assert!(restore_sse(&"x".repeat(MAX_BODY + 1), &turn).is_err());
        assert!(restore_sse(&frame("STREAM_CHUNK", json!({"patch_op":[]})), &turn).is_err());
        let heartbeat = ": keep-alive\n\nevent: SSE_REPLY_END\ndata: {\"end_type\":3}\n\n";
        assert_eq!(restore_sse(heartbeat, &turn).unwrap(), heartbeat);
    }
}
