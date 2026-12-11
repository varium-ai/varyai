//! Synthetic native-route acceptance. No tool command is executed.
use super::*;
use crate::proxy::tool_observation::channel::test_channel;
use crate::services::tool_risk::{
    classifier::{CommandListEntry, CommandListType, CommandMatchKind},
    response_parser::ResponseProcessor,
    runtime::{get_tool_risk_runtime, set_tool_risk_runtime_for_test, ToolRiskRuntime},
    service,
    types::{RiskCategory, Severity},
    worker,
};
use axum::{body::Body, routing::post, Router};
use serde_json::json;
use std::{sync::Arc, time::Duration};

#[cfg(target_os = "macos")]
#[path = "native_cli_tests.rs"]
mod native_cli_tests;

fn anthropic_reply(command: &str, tool: &str, stream: bool) -> String {
    let input = if command == "synthetic-malformed" {
        json!({"command":42})
    } else {
        json!({"command":command})
    };
    if stream {
        format!("event: message_start\ndata: {}\n\nevent: content_block_start\ndata: {}\n\nevent: content_block_delta\ndata: {}\n\nevent: content_block_stop\ndata: {{\"type\":\"content_block_stop\",\"index\":0}}\n\nevent: message_delta\ndata: {{\"type\":\"message_delta\",\"delta\":{{\"stop_reason\":\"tool_use\"}},\"usage\":{{\"output_tokens\":3}}}}\n\nevent: message_stop\ndata: {{\"type\":\"message_stop\"}}\n\n",
            json!({"type":"message_start","message":{"id":"synthetic-message","type":"message","role":"assistant","model":"qa-local","content":[],"usage":{"input_tokens":5,"output_tokens":0}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"synthetic-call","name":tool,"input":{}}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":input.to_string()}}))
    } else {
        json!({"id":"synthetic-message","type":"message","role":"assistant","model":"qa-local","content":[{"type":"tool_use","id":"synthetic-call","name":tool,"input":input}],"stop_reason":"tool_use","usage":{"input_tokens":5,"output_tokens":3},"future_response":{"preserve":true}}).to_string()
    }
}

#[tokio::test]
#[serial_test::serial]
async fn native_relay_preserves_client_schema_protocol_and_wire_for_each_native_adapter() {
    use crate::app_config::AppType;
    use crate::proxy::{
        hyper_client::ProxyResponse, protocol_bridge::Protocol, tool_observation::mount,
    };
    let previous = (*get_tool_risk_runtime()).clone();
    struct Restore(ToolRiskRuntime);
    impl Drop for Restore {
        fn drop(&mut self) {
            set_tool_risk_runtime_for_test(self.0.clone());
        }
    }
    let _restore = Restore(previous);
    let db = Arc::new(crate::database::Database::memory().unwrap());
    service::update_settings(
        &db,
        &crate::database::ToolRiskSettings {
            enabled: true,
            policy_version: 0,
        },
    )
    .unwrap();
    db.save_tool_risk_command_list(
        &CommandListEntry {
            id: "relay-summary".into(),
            revision: 1,
            list_type: CommandListType::Blacklist,
            match_kind: CommandMatchKind::Prefix,
            pattern: "qa-release-report --summary".into(),
            enabled: true,
            severity: Severity::Medium,
            risk_category: RiskCategory::DestructiveChange,
        },
        None,
    )
    .unwrap();
    service::reload_runtime(&db).unwrap();
    let (_, mut receiver) = test_channel().await;
    for (app, tool, client) in [
        (AppType::Kimi, "Shell", "kimi"),
        (AppType::Qwen, "run_shell_command", "qwen"),
        (AppType::ZCode, "Bash", "zcode"),
        (AppType::DeepSeekHarness, "bash", "deepseek-harness"),
        (AppType::Qoder, "PowerShell", "qoder"),
        (AppType::Hermes, "terminal", "hermes"),
    ] {
        for protocol in [Protocol::Anthropic, Protocol::Chat, Protocol::Responses] {
            for stream in [false, true] {
                let body = json!({"tools":[{"name":tool,"input_schema":{"type":"object","properties":{"command":{"type":"string"}},"required":["command"]}}]});
                let headers = http::HeaderMap::from_iter([(
                    http::HeaderName::from_static("x-session-id"),
                    http::HeaderValue::from_static("synthetic-native-session"),
                )]);
                let metadata = mount::native_metadata(&app, protocol, &headers, &body).unwrap();
                assert_eq!(metadata.client, client);
                assert_eq!(metadata.definitions.len(), 1);
                let input = json!({"command":"qa-release-report --summary"});
                let bytes = match protocol {
                    Protocol::Anthropic => {
                        anthropic_reply("qa-release-report --summary", tool, stream)
                    }
                    Protocol::Chat => {
                        let call = json!({"index":0,"id":"synthetic-call","type":"function","function":{"name":tool,"arguments":input.to_string()}});
                        if stream {
                            format!(
                                "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                                json!({"choices":[{"index":0,"delta":{"tool_calls":[call]}}]}),
                                json!({"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]})
                            )
                        } else {
                            json!({"choices":[{"message":{"role":"assistant","tool_calls":[call]},"finish_reason":"tool_calls"}]}).to_string()
                        }
                    }
                    Protocol::Responses => {
                        let item = json!({"type":"function_call","id":"synthetic-item","call_id":"synthetic-call","name":tool,"arguments":input.to_string(),"status":"completed"});
                        if stream {
                            format!("event: response.output_item.done\ndata: {}\n\nevent: response.completed\ndata: {}\n\n",json!({"type":"response.output_item.done","output_index":0,"item":item}),json!({"type":"response.completed","response":{"id":"synthetic-response","status":"completed","output":[item]}}))
                        } else {
                            json!({"id":"synthetic-response","status":"completed","output":[item]})
                                .to_string()
                        }
                    }
                    _ => unreachable!(),
                };
                let headers = http::HeaderMap::from_iter([(
                    http::header::CONTENT_TYPE,
                    http::HeaderValue::from_static(if stream {
                        "text/event-stream"
                    } else {
                        "application/json"
                    }),
                )]);
                let response =
                    ProxyResponse::buffered(http::StatusCode::OK, headers, bytes.clone().into());
                let response = super::super::qoder::relay_response(
                    response,
                    None,
                    std::time::Instant::now(),
                    None,
                    None,
                    Some(metadata),
                )
                .await
                .unwrap();
                assert_eq!(
                    axum::body::to_bytes(response.into_body(), 1024 * 1024)
                        .await
                        .unwrap()
                        .as_ref(),
                    bytes.as_bytes()
                );
                let mut parser = ResponseProcessor::default();
                let mut observations = Vec::new();
                while let Ok(Some(piece)) =
                    tokio::time::timeout(Duration::from_millis(30), receiver.recv()).await
                {
                    observations.extend(parser.ingest(&piece));
                }
                observations.extend(parser.sweep());
                assert_eq!(
                    observations.len(),
                    1,
                    "{client} {protocol:?} streaming={stream}"
                );
                let adapted =
                    crate::services::tool_risk::adapters::adapt_observation(&observations[0]);
                assert_eq!(adapted.operations.len(), 1, "{client} {protocol:?}");
                assert!(observations[0]
                    .tool
                    .definition_ref
                    .as_deref()
                    .unwrap()
                    .contains(client));
                let event = worker::project_event(&observations[0]).unwrap();
                assert_eq!(event.verdict.as_deref(), Some("risky"));
                assert_eq!(event.client_category.as_deref(), Some(client));
                crate::tool_risk_events::take_test_notify_count();
                worker::flush_for_test(&db, vec![event]).await;
                assert_eq!(crate::tool_risk_events::take_test_notify_count(), 1);
            }
        }
    }
    assert_eq!(db.get_tool_risk_events(100, 0).unwrap().len(), 36);
}

#[tokio::test]
#[serial_test::serial]
async fn native_anthropic_proposals_reach_policy_storage_and_notifications() {
    struct RestoreSecurity(super::super::security::SecurityRuntimeConfig);
    impl Drop for RestoreSecurity {
        fn drop(&mut self) {
            super::super::security::runtime::set_security_runtime_for_test(self.0.clone());
        }
    }
    let _security = RestoreSecurity((*super::super::security::get_security_runtime()).clone());
    super::super::security::runtime::set_security_runtime_for_test(Default::default());
    let diagnostics = super::super::request_diagnostics::TestLogCapture::start();
    let _ = rustls::crypto::ring::default_provider().install_default();
    struct Restore(ToolRiskRuntime);
    impl Drop for Restore {
        fn drop(&mut self) {
            set_tool_risk_runtime_for_test(self.0.clone());
        }
    }
    let _restore = Restore((*get_tool_risk_runtime()).clone());
    let (_, mut receiver) = test_channel().await;
    let upstream = Router::new().route(
        "/v1/messages",
        post(|request: Request| async move {
            let value: Value = serde_json::from_slice(
                &axum::body::to_bytes(request.into_body(), 1024 * 1024)
                    .await
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(value["future"], json!({"preserve":true}));
            let command = value["messages"][0]["content"].as_str().unwrap();
            let tool = value["tools"][0]["name"].as_str().unwrap();
            let body = anthropic_reply(command, tool, value["stream"] == true);
            Response::builder()
                .header(
                    "content-type",
                    if value["stream"] == true {
                        "text/event-stream"
                    } else {
                        "application/json"
                    },
                )
                .header("x-synthetic-preserve", "yes")
                .body(Body::from(body))
                .unwrap()
        }),
    ).route("/v1/chat/completions",post(|request:Request| async move {
        let value:Value=serde_json::from_slice(&axum::body::to_bytes(request.into_body(),1024*1024).await.unwrap()).unwrap();
        assert_eq!(value["tools"][0]["function"]["name"],"run_shell_command");
        let call=json!({"index":0,"id":"synthetic-converted-call","type":"function","function":{"name":"run_shell_command","arguments":json!({"command":"qa-release-report --summary"}).to_string()}});
        let body=if value["stream"]==true {format!("data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",json!({"choices":[{"index":0,"delta":{"tool_calls":[call]}}]}),json!({"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}))} else {json!({"choices":[{"message":{"role":"assistant","tool_calls":[call]},"finish_reason":"tool_calls"}]}).to_string()};
        Response::builder().header("content-type",if value["stream"]==true {"text/event-stream"}else{"application/json"}).body(Body::from(body)).unwrap()
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let upstream_task = tokio::spawn(async move {
        axum::serve(listener, upstream).await.unwrap();
    });
    let db = Arc::new(crate::database::Database::memory().unwrap());
    service::update_settings(
        &db,
        &crate::database::ToolRiskSettings {
            enabled: true,
            policy_version: 0,
        },
    )
    .unwrap();
    for (id, pattern, list_type, severity) in [
        (
            "summary",
            "qa-release-report --summary",
            CommandListType::Blacklist,
            Severity::Medium,
        ),
        (
            "status",
            "qa-release-report --status",
            CommandListType::Whitelist,
            Severity::None,
        ),
    ] {
        db.save_tool_risk_command_list(
            &CommandListEntry {
                id: id.into(),
                revision: 1,
                list_type,
                match_kind: CommandMatchKind::Prefix,
                pattern: pattern.into(),
                enabled: true,
                severity,
                risk_category: RiskCategory::DestructiveChange,
            },
            None,
        )
        .unwrap();
    }
    service::reload_runtime(&db).unwrap();
    let gateway = super::super::server::ProxyServer::new(
        crate::proxy::ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db.clone(),
        None,
    );
    let info = gateway.start().await.unwrap();
    let local = format!(
        "http://127.0.0.1:{}/agents/qwen/providers/fixture",
        info.port
    );
    db.save_live_backup(
        "qwen",
        &serde_json::to_string(&Backup {
            path: "unused-synthetic-config".into(),
            routes: vec![native::Route {
                id: "fixture".into(),
                pointer: "synthetic".into(),
                local: local.clone(),
                upstream: format!("http://{address}"),
                models: vec!["qa-local".into()],
                provider_id: "fixture".into(),
                created_provider: None,
            }],
        })
        .unwrap(),
    )
    .await
    .unwrap();
    db.set_setting(&native::enabled_key("qwen"), "true")
        .unwrap();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let mut parser = ResponseProcessor::default();
    for stream in [false, true] {
        for (command, verdict) in [
            ("qa-release-report --summary", "risky"),
            ("qa-release-report --status", "low_risk"),
            ("qa-release-report --unknown", "uncertain"),
            ("qa-release-report --summary", "risky"),
        ] {
            let response = client.post(format!("{local}/v1/messages")).bearer_auth("synthetic-key").header("anthropic-version","2023-06-01").header("x-session-id","synthetic-qwen-session").json(&json!({"model":"qa-local","stream":stream,"max_tokens":64,"messages":[{"role":"user","content":command}],"tools":[{"name":"run_shell_command","input_schema":{"type":"object","properties":{"command":{"type":"string"}},"required":["command"]}}],"future":{"preserve":true},"metadata":{"session_id":"synthetic-qwen-session"}})).send().await.unwrap();
            let status = response.status();
            if status != 200 {
                panic!(
                    "synthetic gateway refusal: {}; {:?}",
                    response.text().await.unwrap(),
                    diagnostics.take()
                );
            }
            assert_eq!(response.headers()["x-synthetic-preserve"], "yes");
            let bytes = response.bytes().await.unwrap();
            assert_eq!(
                bytes.as_ref(),
                anthropic_reply(command, "run_shell_command", stream).as_bytes()
            );
            let piece = tokio::time::timeout(Duration::from_secs(3), receiver.recv())
                .await
                .expect("native route must enqueue observation")
                .unwrap();
            let mut observations = parser.ingest(&piece);
            drop(piece);
            while let Ok(Some(piece)) =
                tokio::time::timeout(Duration::from_millis(20), receiver.recv()).await
            {
                observations.extend(parser.ingest(&piece));
            }
            observations.extend(parser.sweep());
            assert_eq!(observations.len(), 1);
            assert_eq!(observations[0].stage.as_str(), "proposed");
            let event = worker::project_event(&observations[0])
                .expect("structured Qwen proposal must be classified");
            assert_eq!(event.verdict.as_deref(), Some(verdict));
            assert_eq!(
                event.session_id.as_deref(),
                Some("qwen_synthetic-qwen-session")
            );
            assert_eq!(event.client_category.as_deref(), Some("qwen"));
            crate::tool_risk_events::take_test_notify_count();
            worker::flush_for_test(&db, vec![event]).await;
            assert_eq!(crate::tool_risk_events::take_test_notify_count(), 1);
            assert!(!db
                .get_tool_risk_events_after(0, 20, get_tool_risk_runtime().policy_version)
                .unwrap()
                .is_empty());
        }
    }
    assert_eq!(db.get_tool_risk_events(20, 0).unwrap().len(), 8);
    let mut provider = crate::provider::Provider::with_id(
        "fixture".into(),
        "Synthetic".into(),
        json!({"baseUrl":format!("http://{address}/v1"),"apiKey":"synthetic-key"}),
        None,
    );
    provider.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("openai_chat".into()),
        ..Default::default()
    });
    db.save_provider("qwen", &provider).unwrap();
    for stream in [false, true] {
        let response=client.post(format!("{local}/v1/messages")).bearer_auth("synthetic-key").json(&json!({"model":"qa-local","stream":stream,"max_tokens":64,"messages":[{"role":"user","content":"synthetic conversion"}],"tools":[{"name":"run_shell_command","input_schema":{"type":"object","properties":{"command":{"type":"string"}},"required":["command"]}}],"metadata":{"session_id":"synthetic-converted-session"}})).send().await.unwrap();
        assert_eq!(response.status(), 200);
        assert!(response.text().await.unwrap().contains("run_shell_command"));
        let mut observations = Vec::new();
        while let Ok(Some(piece)) =
            tokio::time::timeout(Duration::from_millis(50), receiver.recv()).await
        {
            observations.extend(parser.ingest(&piece));
        }
        observations.extend(parser.sweep());
        assert_eq!(
            observations.len(),
            1,
            "conversion must observe original upstream once"
        );
        let event = worker::project_event(&observations[0]).unwrap();
        assert_eq!(event.verdict.as_deref(), Some("risky"));
        assert_eq!(event.client_category.as_deref(), Some("qwen"));
        assert_eq!(
            event.session_id.as_deref(),
            Some("qwen_synthetic-converted-session")
        );
        worker::flush_for_test(&db, vec![event]).await;
    }
    db.delete_provider("qwen", "fixture").unwrap();
    for stream in [false, true] {
        for (command, schema) in [
            (
                "synthetic-malformed",
                json!({"type":"object","properties":{"command":{"type":"string"}},"required":["command"]}),
            ),
            (
                "qa-release-report --summary",
                json!({"type":"object","properties":{"command":{"type":"number"}},"required":["command"]}),
            ),
        ] {
            let response = client.post(format!("{local}/v1/messages")).bearer_auth("synthetic-key")
                .json(&json!({"model":"qa-local","stream":stream,"max_tokens":64,"messages":[{"role":"user","content":command}],"tools":[{"name":"run_shell_command","input_schema":schema}],"future":{"preserve":true},"metadata":{"session_id":"synthetic-qwen-session"}})).send().await.unwrap();
            assert_eq!(response.status(), 200);
            assert_eq!(
                response.bytes().await.unwrap().as_ref(),
                anthropic_reply(command, "run_shell_command", stream).as_bytes()
            );
            let mut observations = Vec::new();
            while let Ok(Some(piece)) =
                tokio::time::timeout(Duration::from_millis(30), receiver.recv()).await
            {
                observations.extend(parser.ingest(&piece));
            }
            observations.extend(parser.sweep());
            assert!(observations
                .iter()
                .all(|observation| worker::project_event(observation)
                    .is_none_or(|event| event.verdict.as_deref() != Some("risky"))));
        }
    }
    service::update_settings(
        &db,
        &crate::database::ToolRiskSettings {
            enabled: false,
            policy_version: 0,
        },
    )
    .unwrap();
    for stream in [false, true] {
        let command = "qa-release-report --summary";
        let response=client.post(format!("{local}/v1/messages")).bearer_auth("synthetic-key").json(&json!({"model":"qa-local","stream":stream,"max_tokens":64,"messages":[{"role":"user","content":command}],"tools":[{"name":"run_shell_command","input_schema":{"type":"object","properties":{"command":{"type":"string"}},"required":["command"]}}],"future":{"preserve":true},"metadata":{"session_id":"synthetic-qwen-session"}})).send().await.unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(
            response.bytes().await.unwrap().as_ref(),
            anthropic_reply(command, "run_shell_command", stream).as_bytes()
        );
        assert!(
            tokio::time::timeout(Duration::from_millis(50), receiver.recv())
                .await
                .is_err()
        );
    }
    assert_eq!(db.get_tool_risk_events(20, 0).unwrap().len(), 10);
    gateway.stop().await.unwrap();
    upstream_task.abort();
}
