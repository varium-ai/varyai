use super::codex_replay::*;
use serde_json::Value;

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod tests {
    use super::*;
        use serde_json::json;

    #[test]
    fn native_protocols_project_closed_tool_rounds_for_shared_classification() {
        use super::super::{opaque_continuation, Protocol};
        use crate::proxy::group_forward::canonical_request;
        use crate::services::intent_routing::classifier;

        let first = "Synthetic first task";
        let answer = "Synthetic completed answer";
        let follow_up = "Synthetic new question";
        let id = "synthetic-shared-call";
        let name = "synthetic_lookup";
        let result = "Synthetic tool result";
        let fixtures = [
            (
                Protocol::Chat,
                "/v1/chat/completions",
                json!({"messages":[
                    {"role":"user","content":first},
                    {"role":"assistant","tool_calls":[{"type":"function","id":id,"function":{"name":name,"arguments":"{}"}}]},
                    {"role":"tool","tool_call_id":id,"content":result},
                    {"role":"assistant","content":answer},
                    {"role":"user","content":follow_up}
                ]}),
            ),
            (
                Protocol::Anthropic,
                "/v1/messages",
                json!({"messages":[
                    {"role":"user","content":first},
                    {"role":"assistant","content":[{"type":"tool_use","id":id,"name":name,"input":{}}]},
                    {"role":"user","content":[{"type":"tool_result","tool_use_id":id,"content":result}]},
                    {"role":"assistant","content":answer},
                    {"role":"user","content":follow_up}
                ]}),
            ),
            (
                Protocol::Responses,
                "/v1/responses",
                json!({"input":[
                    {"role":"user","content":first},
                    {"type":"function_call","call_id":id,"name":name,"arguments":"{}"},
                    {"type":"function_call_output","call_id":id,"output":result},
                    {"role":"assistant","content":answer},
                    {"role":"user","content":follow_up}
                ]}),
            ),
            (
                Protocol::Gemini,
                "/v1beta/models/fixture:generateContent",
                json!({"contents":[
                    {"role":"user","parts":[{"text":first}]},
                    {"role":"model","parts":[{"functionCall":{"id":id,"name":name,"args":{}}}]},
                    {"role":"user","parts":[{"functionResponse":{"id":id,"name":name,"response":{"result":result}}}]},
                    {"role":"model","parts":[{"text":answer}]},
                    {"role":"user","parts":[{"text":follow_up}]}
                ]}),
            ),
        ];
        for (protocol, endpoint, body) in fixtures {
            assert!(!opaque_continuation(protocol, &body), "{endpoint}");
            let mut projection = canonical_request(protocol, &body, endpoint).unwrap();
            projection["input"].as_array_mut().unwrap().push(json!({
                "type":"message","role":"system","content":[{"type":"input_text","text":"Synthetic runtime context"}]
            }));
            let replay = inline_tool_history(&projection, true).unwrap();
            assert!(
                replay.closed_tool_calls && replay.new_user_turn,
                "{endpoint}"
            );
            assert_eq!(
                classifier::extract_user_text(&projection, false, true).as_deref(),
                Ok(follow_up),
                "{endpoint}"
            );
        }
    }

    fn closed() -> Value {
        json!({"input":[
            {"role":"user","content":"Synthetic opening"},
            {"type":"function_call","name":"synthetic_tool","call_id":"call-test","arguments":"{}"},
            {"type":"function_call_output","call_id":"call-test","output":"Synthetic result"},
            {"type":"reasoning","id":"rs-test","summary":[{"type":"summary_text","text":"Synthetic reasoning"}],"encrypted_content":null},
            {"role":"assistant","content":[{"type":"output_text","text":"Synthetic answer","annotations":[]}],"phase":"final_answer"},
            {"role":"user","content":"Synthetic next"}
        ]})
    }

    #[test]
    fn closed_pairs_define_a_boundary_but_not_an_active_tool_continuation() {
        let mut body = closed();
        let replay = inline_tool_history(&body, false).expect("closed history");
        assert_eq!(replay.current_turn_start, 5);
        assert!(replay.new_user_turn && !replay.follows_interruption);
        body["input"].as_array_mut().expect("fixture array").extend([
            json!({"type":"function_call","name":"synthetic_tool","call_id":"call-active","arguments":"{}"}),
            json!({"type":"function_call_output","call_id":"call-active","output":"Synthetic active result"}),
        ]);
        let active = inline_tool_history(&body, false).expect("older history is closed");
        assert_eq!(active.current_turn_start, 5);
        assert!(!active.new_user_turn);
    }

    #[test]
    fn per_turn_intent_accepts_a_new_question_after_an_interrupted_tool_reply() {
        let mut body = closed();
        body["input"].as_array_mut().unwrap().remove(4);
        assert!(inline_tool_history(&body, false).is_none());

        let replay = inline_tool_history(&body, true).unwrap();
        assert_eq!(replay.current_turn_start, 4);
        assert!(replay.new_user_turn && replay.closed_tool_calls);

        body["input"].as_array_mut().unwrap().insert(
            4,
            json!({"role":"user","content":"Synthetic earlier follow-up without a reply"}),
        );
        assert!(inline_tool_history(&body, true).unwrap().new_user_turn);
        body["input"].as_array_mut().unwrap().remove(2);
        assert!(inline_tool_history(&body, true).is_none());
    }

    #[test]
    fn compaction_accepts_complete_inline_tools_without_moving_opaque_state() {
        let mut body = closed();
        let items = body["input"].as_array_mut().expect("fixture history");
        items.truncate(4);
        assert!(portable_compaction_tools(&body));

        let mut duplicate = body.clone();
        duplicate["input"]
            .as_array_mut()
            .expect("fixture history")
            .push(body["input"][2].clone());
        assert!(!portable_compaction_tools(&duplicate));

        let mut opaque = body.clone();
        opaque["input"][3]["encrypted_content"] = json!("synthetic-seal");
        assert!(!portable_compaction_tools(&opaque));
        assert!(portable_compaction_tools_stripping_reasoning(&opaque));

        // Inline tool-output images/files carry their own payload without server file IDs.
        let mut inline_media = opaque.clone();
        inline_media["input"][2]["output"] = json!([
            {"type": "input_image", "image_url": "data:image/png;base64,c3ludGhldGlj", "detail": "original"},
            {"type": "input_text", "text": "Synthetic screenshot caption"}
        ]);
        assert!(portable_compaction_tools_stripping_reasoning(&inline_media));
        let mut server_file_media = opaque.clone();
        server_file_media["input"][2]["output"] = json!([
            {"type": "input_image", "file_id": "file-server-owned"}
        ]);
        assert!(!portable_compaction_tools_stripping_reasoning(
            &server_file_media
        ));

        let mut referenced = body.clone();
        referenced["previous_response_id"] = json!("synthetic-response");
        assert!(!portable_compaction_tools(&referenced));
        assert!(!portable_compaction_tools_stripping_reasoning(&referenced));

        body["input"]
            .as_array_mut()
            .expect("fixture history")
            .remove(2);
        assert!(!portable_compaction_tools(&body));

        let custom_closed = json!({"input": [
            {"role": "user", "content": "Patch file"},
            {"type": "custom_tool_call", "call_id": "patch-1", "name": "apply_patch", "input": "*** Begin Patch\n*** End Patch"},
            {"type": "custom_tool_call_output", "call_id": "patch-1", "output": "Done"}
        ]});
        assert!(portable_compaction_tools(&custom_closed));

        let mut custom_open = custom_closed.clone();
        custom_open["input"]
            .as_array_mut()
            .expect("fixture history")
            .pop();
        assert!(!portable_compaction_tools(&custom_open));

        let mut custom_mismatched = custom_closed.clone();
        custom_mismatched["input"][2]["type"] = json!("function_call_output");
        assert!(!portable_compaction_tools(&custom_mismatched));

        let mut custom_opaque = custom_closed;
        custom_opaque["input"][1]["encrypted_content"] = json!("synthetic-seal");
        assert!(!portable_compaction_tools(&custom_opaque));
    }

    #[test]
    fn plain_complete_messages_from_different_models_are_inline_history() {
        let body = json!({"input":[
            {"role":"user","content":"Synthetic opening"},
            {"role":"assistant","id":"provider-a-message","content":"First answer"},
            {"role":"user","content":"Synthetic second"},
            {"type":"message","role":"assistant","id":"provider-b-message","phase":"final_answer","status":"completed",
                "content":[{"type":"output_text","text":"Second answer","annotations":[],"logprobs":[]}]},
            {"role":"user","content":"Return to group"}
        ]});
        let history = inline_tool_history(&body, false).expect("inline messages");
        assert!(history.new_user_turn);
        assert_eq!(history.current_turn_start, 4);
    }

    #[test]
    fn text_before_a_tool_output_does_not_close_the_round() {
        let mut body = closed();
        let items = body["input"].as_array_mut().expect("fixture array");
        let final_reply = items.remove(4);
        items.insert(2, final_reply.clone());
        assert!(inline_tool_history(&body, false).is_none());
        body["input"]
            .as_array_mut()
            .expect("fixture array")
            .insert(5, final_reply);
        assert!(inline_tool_history(&body, false).is_some());
    }

    #[test]
    fn malformed_or_opaque_history_does_not_release_the_owner() {
        for (index, field, value) in [
            (1, "arguments", json!("{bad")),
            (1, "status", json!("in_progress")),
            (2, "call_id", json!("unmatched")),
            (
                2,
                "output",
                json!([{"type":"input_image","image_url":"synthetic"}]),
            ),
            (3, "encrypted_content", json!("synthetic-seal")),
            (4, "phase", json!("commentary")),
            (4, "type", json!("item_reference")),
            (
                4,
                "content",
                json!([{"type":"output_text","text":"Synthetic answer","logprobs":[{"token":"fixture","logprob":-1.0}]}]),
            ),
            (
                4,
                "content",
                json!([{"type":"output_text","text":"Synthetic cited answer","annotations":[{"type":"file_citation","file_id":"synthetic-file"}]}]),
            ),
        ] {
            let mut body = closed();
            body["input"][index][field] = value;
            assert!(
                inline_tool_history(&body, false).is_none(),
                "{index}: {field}"
            );
        }
        for field in ["previous_response_id", "conversation"] {
            let mut body = closed();
            body[field] = json!("synthetic-cursor");
            assert!(inline_tool_history(&body, false).is_none(), "{field}");
        }
        for invalid in [
            json!({"type":"function_call_output","call_id":"call-test","output":"Synthetic duplicate"}),
            json!({"type":"item_reference","id":"synthetic-reference"}),
            json!({"type":"compaction","encrypted_content":"synthetic-checkpoint"}),
            json!({"type":"configuration_update","reasoning":{"effort":"high","encrypted_content":"synthetic-seal"}}),
            json!({"type":"configuration_update","reasoning":{"effort":"high"},"id":"synthetic-reference"}),
        ] {
            let mut body = closed();
            body["input"]
                .as_array_mut()
                .expect("fixture array")
                .insert(5, invalid);
            assert!(inline_tool_history(&body, false).is_none());
        }
    }

    #[test]
    fn stripping_replay_allows_sealed_reasoning_media_tool_outputs_and_custom_tools_on_new_turns() {
        // 1. Plain completed turn with sealed reasoning followed by a new user message.
        let plain_sealed = json!({"input":[
            {"role":"user","content":"Synthetic first"},
            {"type":"reasoning","id":"rs_1","summary":[],"encrypted_content":"synthetic-seal"},
            {"role":"assistant","content":[{"type":"output_text","text":"Synthetic answer"}],"phase":"final_answer"},
            {"role":"user","content":"1+1=?"}
        ]});
        assert!(inline_tool_history(&plain_sealed, false).is_none());
        let plain_replay = inline_tool_history_stripping_reasoning(&plain_sealed, false)
            .expect("plain sealed turn should allow new user turn");
        assert!(plain_replay.new_user_turn);
        assert!(!plain_replay.closed_tool_calls);
        assert_eq!(plain_replay.current_turn_start, 3);

        // 2. Closed tool turn with sealed reasoning, inline input_image tool output, and custom tool calls.
        let mut tool_history = closed();
        tool_history["input"][2]["output"] = json!([
            {"type":"input_image","image_url":"data:image/png;base64,c3ludGhldGlj","detail":"original"},
            {"type":"input_text","text":"Synthetic screenshot"}
        ]);
        tool_history["input"][3]["encrypted_content"] = json!("synthetic-seal");
        tool_history["input"].as_array_mut().unwrap().splice(
            4..4,
            [
                json!({"type":"custom_tool_call","call_id":"patch-1","name":"apply_patch","input":"*** Begin Patch\n*** End Patch"}),
                json!({"type":"custom_tool_call_output","call_id":"patch-1","output":"Done"}),
            ],
        );
        assert!(inline_tool_history(&tool_history, true).is_none());
        let tool_replay = inline_tool_history_stripping_reasoning(&tool_history, true)
            .expect("closed sealed tool history should allow new turn");
        assert!(tool_replay.new_user_turn);
        assert!(tool_replay.closed_tool_calls);
        assert_eq!(tool_replay.current_turn_start, 7);

        // 3. Active mid-turn tool output after user message marks new_user_turn == false.
        let mut active_turn = tool_history.clone();
        active_turn["input"].as_array_mut().unwrap().extend([
            json!({"type":"function_call","call_id":"call-active","name":"lookup","arguments":"{}"}),
            json!({"type":"function_call_output","call_id":"call-active","output":"Active output"}),
        ]);
        let active_replay = inline_tool_history_stripping_reasoning(&active_turn, true)
            .expect("active mid-turn tool replay should still classify history");
        assert!(!active_replay.new_user_turn);

        // 4. Rejects server cursors, checkpoints, item_reference, server file_id media, and open/mismatched calls.
        for bad_cursor in ["previous_response_id", "conversation"] {
            let mut with_cursor = plain_sealed.clone();
            with_cursor[bad_cursor] = json!("synthetic-cursor");
            assert!(
                inline_tool_history_stripping_reasoning(&with_cursor, true).is_none(),
                "{bad_cursor}"
            );
        }
        for bad_item in [
            json!({"type":"compaction","encrypted_content":"synthetic-checkpoint"}),
            json!({"type":"item_reference","id":"rs_ref"}),
        ] {
            let mut body = plain_sealed.clone();
            body["input"].as_array_mut().unwrap().insert(1, bad_item);
            assert!(inline_tool_history_stripping_reasoning(&body, true).is_none());
        }
        let mut server_file = tool_history.clone();
        server_file["input"][2]["output"] = json!([
            {"type":"input_image","file_id":"file-server-owned"}
        ]);
        assert!(inline_tool_history_stripping_reasoning(&server_file, true).is_none());

        let mut open_custom = tool_history.clone();
        open_custom["input"].as_array_mut().unwrap().remove(5);
        assert!(inline_tool_history_stripping_reasoning(&open_custom, true).is_none());

        let mut mismatched_custom = tool_history;
        mismatched_custom["input"][5]["type"] = json!("function_call_output");
        assert!(inline_tool_history_stripping_reasoning(&mismatched_custom, true).is_none());
    }
}
