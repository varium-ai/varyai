//! Cross-Agent regressions for all four routing templates (`Smart`, `Capability`, `Speed`, `Expiry`).

use super::{trace, Menu, MenuModel, Runtime};
use crate::{
    database::Database,
    provider::{Provider, ProviderMeta},
    proxy::{protocol_bridge::Protocol, server::ProxyServer, types::ProxyConfig},
    services::{
        agent_connections::Receipt,
        intent_routing::{QuotaOrder, RoutingStrategy, RoutingTemplate, Target},
    },
};
use axum::{
    extract::{OriginalUri, Request},
    http::{header, StatusCode},
    response::IntoResponse,
    routing::post,
    Json, Router,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const AGENT_TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const MENU_TOKEN: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

struct RestoreSecurity(crate::proxy::security::SecurityRuntimeConfig);
impl Drop for RestoreSecurity {
    fn drop(&mut self) {
        crate::proxy::security::runtime::set_security_runtime_for_test(self.0.clone());
    }
}

fn disable_security() -> RestoreSecurity {
    let guard = RestoreSecurity((*crate::proxy::security::get_security_runtime()).clone());
    crate::proxy::security::runtime::set_security_runtime_for_test(Default::default());
    guard
}

fn all_executable_agent_protocols() -> Vec<(&'static str, Protocol)> {
    vec![
        ("claude", Protocol::Anthropic),
        ("claude-desktop", Protocol::Anthropic),
        ("codex", Protocol::Responses),
        ("t3code", Protocol::Responses),
        ("bosagent", Protocol::Chat),
        ("grokbuild", Protocol::Responses),
        ("grokbuild", Protocol::Chat),
        ("gemini", Protocol::Gemini),
        ("opencode", Protocol::Chat),
        ("openclaw", Protocol::Chat),
        ("hermes", Protocol::Chat),
        ("hermes", Protocol::Anthropic),
        ("pi", Protocol::Chat),
        ("pi", Protocol::Anthropic),
        ("pi", Protocol::Responses),
        ("workbuddy", Protocol::Chat),
        ("workbuddy-ai", Protocol::Chat),
        ("qoder", Protocol::Chat),
        ("trae", Protocol::Chat),
        ("trae", Protocol::Responses),
        ("trae-intl", Protocol::Chat),
        ("trae-intl", Protocol::Responses),
        ("kimi", Protocol::Chat),
        ("qwen", Protocol::Chat),
        ("zcode", Protocol::Chat),
        ("deepseek-harness", Protocol::Chat),
        ("deepseek-harness", Protocol::Anthropic),
        ("deepseek-harness", Protocol::Responses),
    ]
}

pub(super) fn static_provider(id: &str, base: &str, format: &str) -> Provider {
    let wire_api = if format == "openai_chat" {
        "chat"
    } else {
        "responses"
    };
    let mut provider = Provider::with_id(
        id.into(),
        format!("Synthetic {id}"),
        json!({
            "base_url": format!("{base}/v1"),
            "auth": { "OPENAI_API_KEY": "synthetic-upstream-key" },
            "apiFormat": format,
            "config": format!("model_provider = 'p'\n[model_providers.p]\nbase_url = '{base}/v1'\nwire_api = '{wire_api}'\n"),
        }),
        None,
    );
    provider.meta = Some(ProviderMeta {
        api_format: Some(format.into()),
        ..Default::default()
    });
    provider
}

fn install_all_agents(runtime: &Runtime, alias: &str) -> Result<(), String> {
    for app in crate::services::agent_connections::APPS
        .iter()
        .copied()
        .filter(|app| *app != "codex")
        .chain(["trae", "trae-intl"])
    {
        runtime.connections.install(&Receipt {
            app: app.into(),
            token: AGENT_TOKEN.into(),
            model: alias.into(),
            model_map: if app == "claude-desktop" {
                BTreeMap::from([(alias.into(), alias.into())])
            } else {
                Default::default()
            },
            visible_models: if app == "claude-desktop" {
                Some(vec![alias.into()])
            } else {
                None
            },
            files: vec![],
            suspended: false,
            applied_at_ms: None,
        })?;
    }
    Ok(())
}

fn upstream_reply(protocol: Protocol, model: &str, tool_id: Option<&str>, text: &str) -> Value {
    match (protocol, tool_id) {
        (Protocol::Chat, Some(call_id)) => json!({
            "id": format!("chat_{call_id}"),
            "object": "chat.completion",
            "model": model,
            "choices": [{
                "index": 0,
                "message": {
                    "role": "assistant",
                    "content": null,
                    "tool_calls": [{
                        "id": call_id,
                        "type": "function",
                        "function": { "name": "synthetic_tool", "arguments": "{\"step\":1}" }
                    }]
                },
                "finish_reason": "tool_calls"
            }],
            "usage": { "prompt_tokens": 8, "completion_tokens": 4 }
        }),
        (Protocol::Chat, None) => json!({
            "id": "chat_done",
            "object": "chat.completion",
            "model": model,
            "choices": [{
                "index": 0,
                "message": { "role": "assistant", "content": text },
                "finish_reason": "stop"
            }],
            "usage": { "prompt_tokens": 8, "completion_tokens": 4 }
        }),
        (Protocol::Anthropic, Some(call_id)) => json!({
            "id": format!("msg_{call_id}"),
            "type": "message",
            "role": "assistant",
            "model": model,
            "content": [{
                "type": "tool_use",
                "id": call_id,
                "name": "synthetic_tool",
                "input": { "step": 1 }
            }],
            "stop_reason": "tool_use",
            "usage": { "input_tokens": 8, "output_tokens": 4 }
        }),
        (Protocol::Anthropic, None) => json!({
            "id": "msg_done",
            "type": "message",
            "role": "assistant",
            "model": model,
            "content": [{ "type": "text", "text": text }],
            "stop_reason": "end_turn",
            "usage": { "input_tokens": 8, "output_tokens": 4 }
        }),
        (Protocol::Responses, Some(call_id)) => json!({
            "id": format!("resp_{call_id}"),
            "object": "response",
            "status": "completed",
            "model": model,
            "output": [{
                "id": format!("fc_{call_id}"),
                "type": "function_call",
                "call_id": call_id,
                "name": "synthetic_tool",
                "arguments": "{\"step\":1}",
                "status": "completed"
            }],
            "usage": { "input_tokens": 8, "output_tokens": 4 }
        }),
        (Protocol::Responses, None) => json!({
            "id": "resp_done",
            "object": "response",
            "status": "completed",
            "model": model,
            "output": [{
                "id": "msg_done",
                "type": "message",
                "role": "assistant",
                "status": "completed",
                "content": [{ "type": "output_text", "text": text }]
            }],
            "usage": { "input_tokens": 8, "output_tokens": 4 }
        }),
        (Protocol::Gemini, Some(call_id)) => json!({
            "responseId": format!("gem_{call_id}"),
            "modelVersion": model,
            "candidates": [{
                "content": {
                    "role": "model",
                    "parts": [{
                        "functionCall": {
                            "id": call_id,
                            "name": "synthetic_tool",
                            "args": { "step": 1 }
                        }
                    }]
                },
                "finishReason": "STOP"
            }],
            "usageMetadata": { "promptTokenCount": 8, "candidatesTokenCount": 4 }
        }),
        (Protocol::Gemini, None) => json!({
            "responseId": "gem_done",
            "modelVersion": model,
            "candidates": [{
                "content": { "role": "model", "parts": [{ "text": text }] },
                "finishReason": "STOP"
            }],
            "usageMetadata": { "promptTokenCount": 8, "candidatesTokenCount": 4 }
        }),
    }
}

fn two_member_menu(base: &str, template: RoutingTemplate) -> Result<(Menu, String), String> {
    let mut menu = super::global_tests::menu(&format!("{base}/v1/chat/completions"));
    menu.token = MENU_TOKEN.into();
    let alias = menu
        .groups
        .keys()
        .next()
        .ok_or("missing fixture alias")?
        .clone();
    menu.models.insert(
        "fixture".into(),
        MenuModel {
            alias: alias.clone(),
            label: "Synthetic template group".into(),
            description: "VaryAI routing group",
            order: 0,
        },
    );
    let session = Arc::make_mut(menu.groups.get_mut(&alias).ok_or("missing fixture group")?);
    session.group.levels.clear();
    session.group.template = Some(template);
    session.group.affinity = "turn".into();
    if template == RoutingTemplate::Speed {
        session.group.routing = RoutingStrategy::Fastest;
    }
    if template == RoutingTemplate::Expiry {
        session.group.quota_order = Some(QuotaOrder::EarliestExpiry);
    }
    session.group.members[0].id = "primary".into();
    session.group.members[0].provider_id = "primary-provider".into();
    session.group.members[0].model_id = "strong-model".into();
    session.group.default_member_id = "primary".into();

    let mut backup_member = session.group.members[0].clone();
    backup_member.id = "backup".into();
    backup_member.provider_id = "backup-provider".into();
    backup_member.model_id = "backup-model".into();
    session.group.members.push(backup_member);
    session.group.fallback_member_ids = vec!["backup".into()];

    let mut primary_target = session.targets[0].clone();
    primary_target.provider_id = "primary-provider".into();
    primary_target.model = "strong-model".into();
    primary_target.url = format!("{base}/v1/chat/completions")
        .parse()
        .map_err(|_| "invalid url")?;
    primary_target.upstream = Some(static_provider("primary-provider", base, "openai_chat"));
    primary_target.scheduling = Arc::default();

    let mut backup_target = primary_target.clone();
    backup_target.provider_id = "backup-provider".into();
    backup_target.model = "backup-model".into();
    backup_target.upstream = Some(static_provider("backup-provider", base, "openai_chat"));
    backup_target.scheduling = Arc::default();

    session.targets = vec![primary_target, backup_target];
    Ok((menu, alias))
}

#[tokio::test]
#[serial_test::serial]
async fn expiry_weekly_reset_is_a_fallback_across_agent_protocols() -> TestResult {
    use crate::{
        proxy::providers::codex_oauth_auth::CodexOAuthManager,
        services::{codex_provider, intent_routing::catalog::freeze_execution, quota_panel},
    };
    use std::sync::atomic::{AtomicBool, Ordering};

    let _security = disable_security();
    let dir = tempfile::tempdir()?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let cards = Arc::new(AtomicBool::new(true));
    let (events, captured) = (Arc::new(Mutex::new(Vec::new())), cards.clone());
    let upstream_events = events.clone();
    let upstream = tokio::spawn(async move {
        let app = Router::new()
            .route(
                "/usage",
                axum::routing::get(|| async {
                    Json(json!({"rate_limit":{"primary_window":{
                        "used_percent":100,"limit_window_seconds":604800,
                        "reset_at":chrono::Utc::now().timestamp()+3600
                    }}}))
                }),
            )
            .route(
                "/resets",
                axum::routing::get(move || {
                    let available = captured.load(Ordering::Relaxed);
                    async move {
                        Json(if available {
                            json!({"credits":[{"id":"fixture-card","status":"available"}]})
                        } else {
                            json!({"credits":[]})
                        })
                    }
                }),
            )
            .fallback(post(
                move |OriginalUri(uri): OriginalUri, Json(body): Json<Value>| {
                    let seen = upstream_events.clone();
                    async move {
                        if uri.path() == "/resets/consume" {
                            assert_eq!(body["credit_id"], "fixture-card");
                            assert!(body["redeem_request_id"].as_str().is_some());
                            seen.lock().unwrap().push("reset");
                            return Json(json!({"code":"reset","windows_reset":1})).into_response();
                        }
                        let is_codex = uri.path().ends_with("/responses");
                        seen.lock()
                            .unwrap()
                            .push(if is_codex { "codex" } else { "backup" });
                        let model = if is_codex {
                            "strong-model"
                        } else {
                            "backup-model"
                        };
                        assert_eq!(body["model"], model);
                        assert!(body.to_string().contains("Synthetic quota question"));
                        let protocol = if is_codex {
                            Protocol::Responses
                        } else {
                            Protocol::Chat
                        };
                        if is_codex {
                            assert_eq!(body["stream"], true);
                            assert_eq!(body["store"], false);
                        }
                        Json(upstream_reply(
                            protocol,
                            model,
                            None,
                            "Synthetic quota answer",
                        ))
                        .into_response()
                    }
                },
            ));
        let _ = axum::serve(listener, app).await;
    });

    let auth = Arc::new(CodexOAuthManager::new(dir.path().join("accounts")));
    let manager = quota_panel::Manager::new(dir.path().join("quota-controls.json"), auth.clone())
        .with_test_origin(base.clone())?;
    let runtime = Arc::new(Runtime::default());
    runtime
        .native
        .prepare_checkpoints(&dir.path().join("checkpoint.key"))?;
    let (menu, alias) = two_member_menu(&base, RoutingTemplate::Expiry)?;
    install_all_agents(&runtime, &alias)?;
    let db = Arc::new(Database::memory()?);
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db,
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = server.start().await?;
    let origin = format!("http://127.0.0.1:{}", info.port);
    let client = reqwest::Client::builder().no_proxy().build()?;
    let cases = all_executable_agent_protocols()
        .into_iter()
        .chain([("codex-native", Protocol::Responses)]);

    for (agent, protocol) in cases {
        let account = uuid::Uuid::new_v4().to_string();
        auth.add_test_account_with_user_identity(&account, "synthetic-access", &account)
            .await?;
        let mut provider = Provider::with_id(
            "primary-provider".into(),
            "Synthetic Codex".into(),
            json!({}),
            None,
        );
        codex_provider::bind(&mut provider, &account);
        let credentials = Arc::new(
            freeze_execution(&provider, auth.clone())
                .await
                .ok_or("missing credentials")?,
        );
        let (path, bearer) = match (agent, protocol) {
            ("codex", _) => ("/intent/v1/responses".into(), MENU_TOKEN),
            ("codex-native", _) => ("/backend-api/codex/responses".into(), AGENT_TOKEN),
            (_, Protocol::Gemini) => (
                format!("/connections/{agent}/v1beta/models/{alias}:generateContent"),
                AGENT_TOKEN,
            ),
            (_, Protocol::Anthropic) => (format!("/connections/{agent}/v1/messages"), AGENT_TOKEN),
            (_, Protocol::Responses) => (format!("/connections/{agent}/v1/responses"), AGENT_TOKEN),
            (_, Protocol::Chat) => (
                format!("/connections/{agent}/v1/chat/completions"),
                AGENT_TOKEN,
            ),
        };
        let body = match protocol {
            Protocol::Chat => {
                json!({"model":alias,"messages":[{"role":"user","content":"Synthetic quota question"}]})
            }
            Protocol::Anthropic => {
                json!({"model":alias,"max_tokens":128,"messages":[{"role":"user","content":"Synthetic quota question"}]})
            }
            Protocol::Responses => {
                json!({"model":alias,"stream":true,"store":false,"input":[{"role":"user","content":"Synthetic quota question"}]})
            }
            Protocol::Gemini => {
                json!({"contents":[{"role":"user","parts":[{"text":"Synthetic quota question"}]}]})
            }
        };

        for (week, backup, available_card, expected, expected_events) in [
            (false, false, true, StatusCode::TOO_MANY_REQUESTS, &[][..]),
            (true, true, true, StatusCode::OK, &["backup"][..]),
            (true, false, false, StatusCode::TOO_MANY_REQUESTS, &[][..]),
            (true, false, true, StatusCode::OK, &["reset", "codex"][..]),
        ] {
            cards.store(available_card, Ordering::Relaxed);
            manager
                .set_test_policy(
                    &account,
                    quota_panel::Policy {
                        week,
                        ..Default::default()
                    },
                )
                .await?;
            let mut menu = menu.clone();
            let group = Arc::make_mut(menu.groups.get_mut(&alias).ok_or("missing group")?);
            group.group.off = if backup {
                vec![]
            } else {
                vec!["backup".into()]
            };
            let target = &mut group.targets[0];
            target.official = true;
            target.credentials = Some(credentials.clone());
            target.upstream = None;
            target.url = format!("{base}/v1/responses").parse()?;
            target.scheduling = Arc::new(super::scheduling::Scheduling::new(true));
            let now = chrono::Utc::now().timestamp();
            target.scheduling.claim_budget_refresh(now);
            target.scheduling.observe_event(
                &json!({"type":"codex.rate_limits","rate_limits":{
                    "primary":{"used_percent":100,"window_minutes":10080,"reset_at":now+3600}
                }}),
                now,
            );
            runtime.set_global(menu.clone(), 0)?;
            runtime.set_menu(Arc::new(menu.clone()))?;
            runtime
                .native
                .publish_menu(Arc::new(menu), json!({}), BTreeMap::new())?;
            let response = client
                .post(format!("{origin}{path}"))
                .bearer_auth(bearer)
                .json(&body)
                .send()
                .await?;
            assert_eq!(
                response.status(),
                expected,
                "{agent} {protocol:?} week={week} backup={backup} card={available_card}"
            );
            let reply = response.text().await?;
            if expected.is_success() {
                assert!(
                    reply.contains("Synthetic quota answer"),
                    "{agent} {protocol:?}"
                );
            } else {
                assert!(reply.contains("routing_subscription_quota_exhausted"));
            }
            assert_eq!(
                std::mem::take(&mut *events.lock().unwrap()),
                expected_events,
                "{agent} {protocol:?}"
            );
        }
    }
    server.stop().await?;
    upstream.abort();
    Ok(())
}
#[tokio::test]
#[serial_test::serial]
async fn non_classifier_templates_reselect_each_turn_after_closed_tool_calls_across_all_agents(
) -> TestResult {
    let _security = disable_security();
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let captured = seen.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let upstream = tokio::spawn(async move {
        let app = Router::new().fallback(post(
            move |OriginalUri(uri): OriginalUri, Json(body): Json<Value>| {
                let captured = captured.clone();
                async move {
                    let model = body["model"]
                        .as_str()
                        .unwrap_or_else(|| {
                            uri.path()
                                .split("/models/")
                                .nth(1)
                                .and_then(|rest| rest.split(':').next())
                                .unwrap_or("unknown")
                        })
                        .to_owned();
                    if let Ok(mut list) = captured.lock() {
                        list.push(model.clone());
                    }
                    let want_tool = body["tools"]
                        .as_array()
                        .is_some_and(|tools| !tools.is_empty())
                        && !body.to_string().contains("Synthetic tool output");
                    let protocol = if uri.path().ends_with("/messages") {
                        Protocol::Anthropic
                    } else if uri.path().ends_with("/responses") {
                        Protocol::Responses
                    } else if uri.path().contains("/models/") {
                        Protocol::Gemini
                    } else {
                        Protocol::Chat
                    };
                    let call_id = want_tool.then_some("call_turn_1");
                    let reply = upstream_reply(protocol, &model, call_id, "Synthetic final answer");
                    if body["stream"] == true {
                        if protocol == Protocol::Responses {
                            let event = json!({"type":"response.completed","response":reply});
                            return (
                                [(header::CONTENT_TYPE, "text/event-stream")],
                                format!(
                                    "event: response.completed\ndata: {event}\n\ndata: [DONE]\n\n"
                                ),
                            )
                                .into_response();
                        }
                    }
                    Json(reply).into_response()
                }
            },
        ));
        let _ = axum::serve(listener, app).await;
    });

    for template in [
        RoutingTemplate::Capability,
        RoutingTemplate::Speed,
        RoutingTemplate::Expiry,
    ] {
        let (mut menu, alias) = two_member_menu(&base, template)?;
        let runtime = Arc::new(Runtime::default());
        let dir = tempfile::tempdir()?;
        runtime
            .prepare_continuations(dir.path().join("continuations.json"))
            .await;
        install_all_agents(&runtime, &alias)?;
        let db = Arc::new(Database::memory()?);
        let gateway_key = db.create_gateway_key(crate::proxy::gateway::KeyPolicy {
            name: format!("synthetic-{template:?}"),
            models: vec![alias.clone()],
            all_models: false,
            token_limit: None,
            period: crate::proxy::gateway::Period::Never,
        })?;
        let server = ProxyServer::new(
            ProxyConfig {
                listen_port: 0,
                ..Default::default()
            },
            db,
            None,
        )
        .with_intent_runtime(runtime.clone());
        let info = server.start().await?;
        let origin = format!("http://127.0.0.1:{}", info.port);
        let client = reqwest::Client::builder().no_proxy().build()?;

        let mut cases: Vec<(&str, Protocol, bool)> = all_executable_agent_protocols()
            .into_iter()
            .map(|(agent, protocol)| (agent, protocol, false))
            .collect();
        cases.push(("external", Protocol::Chat, true));
        cases.push(("external", Protocol::Responses, true));

        for (case_idx, (agent, protocol, is_gateway)) in cases.into_iter().enumerate() {
            let call_id = format!("call_{template:?}_{case_idx}");
            let session_id = format!("ses_{template:?}_{agent}_{protocol:?}_{case_idx}");
            let set_primary_available = |menu: &mut Menu, available: bool| -> Result<(), String> {
                let group = Arc::make_mut(menu.groups.get_mut(&alias).ok_or("missing group")?);
                group.group.enabled = true;
                if template == RoutingTemplate::Speed {
                    // Seed speed telemetry so primary is measurably faster once available.
                    group.targets[0].scheduling.served(
                        100,
                        50.0,
                        500.0,
                        100,
                        chrono::Utc::now().timestamp(),
                    );
                    group.targets[1].scheduling.served(
                        100,
                        900.0,
                        2000.0,
                        20,
                        chrono::Utc::now().timestamp(),
                    );
                }
                group.group.off = if available {
                    vec![]
                } else {
                    vec!["primary".into()]
                };
                if group.targets.len() == 2 && template == RoutingTemplate::Speed {
                    let now = chrono::Utc::now().timestamp();
                    group.targets[0].scheduling = Arc::default();
                    group.targets[0]
                        .scheduling
                        .served(100, 50.0, 500.0, 100, now);
                    group.targets[1].scheduling = Arc::default();
                    group.targets[1]
                        .scheduling
                        .served(100, 900.0, 2000.0, 20, now);
                }
                runtime.set_global(menu.clone(), 0)?;
                runtime.set_menu(Arc::new(menu.clone()))?;
                Ok(())
            };

            // Step 1: Primary unavailable -> Turn 1 lands on backup and emits a tool call.
            set_primary_available(&mut menu, false)?;
            let (url, bearer) = if is_gateway {
                let path = match protocol {
                    Protocol::Responses => "/gateway/v1/responses",
                    _ => "/gateway/v1/chat/completions",
                };
                (format!("{origin}{path}"), gateway_key.secret.as_str())
            } else if agent == "codex" {
                (format!("{origin}/intent/v1/responses"), MENU_TOKEN)
            } else {
                let path = match protocol {
                    Protocol::Anthropic => "/v1/messages".to_owned(),
                    Protocol::Responses => "/v1/responses".to_owned(),
                    Protocol::Gemini => format!("/v1beta/models/{alias}:generateContent"),
                    Protocol::Chat => "/v1/chat/completions".to_owned(),
                };
                (format!("{origin}/connections/{agent}{path}"), AGENT_TOKEN)
            };

            let build_body = |step: usize| -> Value {
                match protocol {
                    Protocol::Chat => {
                        let mut messages =
                            vec![json!({"role":"user","content":"Synthetic first question"})];
                        if step >= 2 {
                            messages.extend([
                                json!({"role":"assistant","content":null,"tool_calls":[{"id":"call_turn_1","type":"function","function":{"name":"synthetic_tool","arguments":"{\"step\":1}"}}]}),
                                json!({"role":"tool","tool_call_id":if step == 99 { "unknown_call" } else { "call_turn_1" },"content":"Synthetic tool output"}),
                            ]);
                        }
                        if step == 3 {
                            messages.extend([
                                json!({"role":"assistant","content":"Synthetic final answer"}),
                                json!({"role":"user","content":"Synthetic second turn question"}),
                            ]);
                        }
                        let mut body = json!({"model": alias, "messages": messages});
                        if step <= 2 || step == 99 {
                            body["tools"] = json!([{"type":"function","function":{"name":"synthetic_tool","parameters":{"type":"object"}}}]);
                        }
                        body
                    }
                    Protocol::Anthropic => {
                        let mut messages =
                            vec![json!({"role":"user","content":"Synthetic first question"})];
                        if step >= 2 {
                            messages.extend([
                                json!({"role":"assistant","content":[{"type":"tool_use","id":"call_turn_1","name":"synthetic_tool","input":{"step":1}}]}),
                                json!({"role":"user","content":[{"type":"tool_result","tool_use_id":if step == 99 { "unknown_call" } else { "call_turn_1" },"content":"Synthetic tool output"}]}),
                            ]);
                        }
                        if step == 3 {
                            messages.extend([
                                json!({"role":"assistant","content":[{"type":"thinking","thinking":"Unsigned visible thought","signature":""},{"type":"text","text":"Synthetic final answer"}]}),
                                json!({"role":"user","content":"Synthetic second turn question"}),
                            ]);
                        }
                        let mut body =
                            json!({"model": alias, "max_tokens": 128, "messages": messages});
                        if step <= 2 || step == 99 {
                            body["tools"] =
                                json!([{"name":"synthetic_tool","input_schema":{"type":"object"}}]);
                        }
                        body
                    }
                    Protocol::Responses => {
                        let mut input =
                            vec![json!({"role":"user","content":"Synthetic first question"})];
                        if step >= 2 {
                            input.extend([
                                json!({"type":"function_call","call_id":"call_turn_1","name":"synthetic_tool","arguments":"{\"step\":1}"}),
                                json!({"type":"function_call_output","call_id":if step == 99 { "unknown_call" } else { "call_turn_1" },"output":"Synthetic tool output"}),
                            ]);
                        }
                        if step == 3 {
                            if matches!(agent, "codex" | "t3code") {
                                input.push(json!({"type":"reasoning","id":format!("rs_{call_id}"),"summary":[],"content":null,"encrypted_content":null}));
                            }
                            input.extend([
                                json!({"role":"assistant","content":"Synthetic final answer"}),
                                json!({"role":"user","content":"Synthetic second turn question"}),
                            ]);
                        }
                        let mut body = json!({"model": alias, "input": input});
                        if step <= 2 || step == 99 {
                            body["tools"] = json!([{"type":"function","name":"synthetic_tool","parameters":{"type":"object"}}]);
                        }
                        body
                    }
                    Protocol::Gemini => {
                        let mut contents = vec![
                            json!({"role":"user","parts":[{"text":"Synthetic first question"}]}),
                        ];
                        if step >= 2 {
                            contents.extend([
                                json!({"role":"model","parts":[{"functionCall":{"id":"call_turn_1","name":"synthetic_tool","args":{"step":1}}}]}),
                                json!({"role":"user","parts":[{"functionResponse":{"id":if step == 99 { "unknown_call" } else { "call_turn_1" },"name":"synthetic_tool","response":{"result":"Synthetic tool output"}}}]}),
                            ]);
                        }
                        if step == 3 {
                            contents.extend([
                                json!({"role":"model","parts":[{"text":"Synthetic final answer"}]}),
                                json!({"role":"user","parts":[{"text":"Synthetic second turn question"}]}),
                            ]);
                        }
                        let mut body = json!({"contents": contents});
                        if step <= 2 || step == 99 {
                            body["tools"] = json!([{"functionDeclarations":[{"name":"synthetic_tool","parameters":{"type":"object"}}]}]);
                        }
                        body
                    }
                }
            };

            let send = |step: usize| {
                client
                    .post(&url)
                    .bearer_auth(bearer)
                    .header("x-session-id", &session_id)
                    .json(&build_body(step))
                    .send()
            };

            let r1 = send(1).await?;
            assert_eq!(
                r1.status(),
                StatusCode::OK,
                "{template:?} {agent} {protocol:?} step 1"
            );
            let _ = r1.bytes().await?;
            assert_eq!(
                seen.lock().map_err(|_| "lock")?.last().map(String::as_str),
                Some("backup-model"),
                "{template:?} {agent} {protocol:?} step 1 model"
            );

            // Re-enable primary BEFORE sending the active tool result: active tool output MUST stay on backup.
            set_primary_available(&mut menu, true)?;
            if !matches!(agent, "codex" | "t3code") {
                let bad = send(99).await?;
                assert_eq!(
                    bad.status(),
                    StatusCode::CONFLICT,
                    "{template:?} {agent} {protocol:?} unknown tool call must fail closed; trace={}",
                    serde_json::to_string(&runtime.traces.snapshot().first()).unwrap_or_default()
                );
            }
            let r2 = send(2).await?;
            assert_eq!(
                r2.status(),
                StatusCode::OK,
                "{template:?} {agent} {protocol:?} step 2"
            );
            let _ = r2.bytes().await?;
            assert_eq!(
                seen.lock().map_err(|_| "lock")?.last().map(String::as_str),
                Some("backup-model"),
                "{template:?} {agent} {protocol:?} active tool continuation stays on backup"
            );

            // Step 3: Next user turn after closed tool round -> MUST reselect strong-model!
            let r3 = send(3).await?;
            assert_eq!(
                r3.status(),
                StatusCode::OK,
                "{template:?} {agent} {protocol:?} step 3"
            );
            let _ = r3.bytes().await?;
            assert_eq!(
                seen.lock().map_err(|_| "lock")?.last().map(String::as_str),
                Some("strong-model"),
                "{template:?} {agent} {protocol:?} new turn after closed tool round must reselect primary"
            );
        }

        server.stop().await?;
    }

    upstream.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn smart_template_compaction_and_multimodal_classification_apply_across_all_agents(
) -> TestResult {
    let _security = disable_security();
    let seen = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
    let classifier_calls = Arc::new(Mutex::new(0usize));
    let captured = seen.clone();
    let cls_counter = classifier_calls.clone();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let upstream = tokio::spawn(async move {
        let app = Router::new()
            .route(
                "/classify/v1/chat/completions",
                post(move |Json(body): Json<Value>| {
                    let cls_counter = cls_counter.clone();
                    async move {
                        if let Ok(mut n) = cls_counter.lock() {
                            *n += 1;
                        }
                        let payload: Value = serde_json::from_str(
                            body["messages"][1]["content"].as_str().unwrap_or("{}"),
                        )
                        .unwrap_or_default();
                        let text = payload["text"].as_str().unwrap_or("");
                        let intent = if text.contains("easy") {
                            json!("easy")
                        } else {
                            json!("hard")
                        };
                        Json(json!({
                            "id": "cls_1",
                            "object": "chat.completion",
                            "choices": [{
                                "index": 0,
                                "message": {
                                    "role": "assistant",
                                    "content": json!({ "intentId": intent }).to_string()
                                },
                                "finish_reason": "stop"
                            }]
                        }))
                    }
                }),
            )
            .fallback(post(move |req: Request| {
                let captured = captured.clone();
                async move {
                    let uri = req.uri().clone();
                    let bytes = axum::body::to_bytes(req.into_body(), 4 * 1024 * 1024)
                        .await
                        .unwrap_or_default();
                    let body: Value = serde_json::from_slice(&bytes).unwrap_or_default();
                    let model = body["model"]
                        .as_str()
                        .unwrap_or_else(|| {
                            uri.path()
                                .split("/models/")
                                .nth(1)
                                .and_then(|rest| rest.split(':').next())
                                .unwrap_or("unknown")
                        })
                        .to_owned();
                    if let Ok(mut list) = captured.lock() {
                        list.push((model.clone(), body.clone()));
                    }
                    let protocol = if uri.path().ends_with("/messages") {
                        Protocol::Anthropic
                    } else if uri.path().ends_with("/responses") {
                        Protocol::Responses
                    } else if uri.path().contains("/models/") {
                        Protocol::Gemini
                    } else {
                        Protocol::Chat
                    };
                    let reply = upstream_reply(
                        protocol,
                        &model,
                        None,
                        "Synthetic continuation summary or answer",
                    );
                    if body["stream"] == true && protocol == Protocol::Responses {
                        let event = json!({"type":"response.completed","response":reply});
                        return (
                            [(header::CONTENT_TYPE, "text/event-stream")],
                            format!("event: response.completed\ndata: {event}\n\ndata: [DONE]\n\n"),
                        )
                            .into_response();
                    }
                    Json(reply).into_response()
                }
            }));
        let _ = axum::serve(listener, app).await;
    });

    let (mut menu, alias) = two_member_menu(&base, RoutingTemplate::Smart)?;
    {
        let group = Arc::make_mut(menu.groups.get_mut(&alias).ok_or("missing group")?);
        group.group.enabled = true;
        group.group.intent_recognition_enabled = true;
        group.group.classification_budget_ms = 60_000;
        group.group.classifier_target = Some(Target {
            provider_id: "classifier".into(),
            model_id: "cls-model".into(),
        });
        group.classifier = Some(static_provider(
            "classifier",
            &format!("{base}/classify"),
            "openai_chat",
        ));
        group.group.rules = serde_json::from_value(json!([
            {
                "id": "compact",
                "name": "Compaction",
                "description": "",
                "enabled": true,
                "targetMemberId": "primary",
                "conditions": { "compact": true }
            },
            {
                "id": "hard",
                "name": "Hard task",
                "description": "Complex architecture tasks",
                "enabled": true,
                "targetMemberId": "primary"
            },
            {
                "id": "easy",
                "name": "Easy task",
                "description": "Simple direct questions",
                "enabled": true,
                "targetMemberId": "backup",
                "fallbackMemberIds": ["primary"]
            }
        ]))?;
        for target in &mut group.targets {
            target.effort.images = Some(true);
        }
    }

    let runtime = Arc::new(Runtime::default());
    let dir = tempfile::tempdir()?;
    runtime
        .prepare_continuations(dir.path().join("continuations.json"))
        .await;
    runtime
        .native
        .prepare_checkpoints(&dir.path().join("checkpoint.key"))?;
    runtime.set_global(menu.clone(), 0)?;
    runtime.set_menu(Arc::new(menu.clone()))?;
    install_all_agents(&runtime, &alias)?;

    let db = Arc::new(Database::memory()?);
    let gateway_key = db.create_gateway_key(crate::proxy::gateway::KeyPolicy {
        name: "synthetic-smart-gw".into(),
        models: vec![alias.clone()],
        all_models: false,
        token_limit: None,
        period: crate::proxy::gateway::Period::Never,
    })?;
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db,
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = server.start().await?;
    let origin = format!("http://127.0.0.1:{}", info.port);
    let client = reqwest::Client::builder().no_proxy().build()?;

    let pixel = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

    // 1. Test multimodal easy turn + prompt/header compaction across every Agent & protocol.
    for (idx, (agent, protocol)) in all_executable_agent_protocols().into_iter().enumerate() {
        let session_id = format!("smart_ses_{agent}_{protocol:?}_{idx}");
        let (url, bearer) = if agent == "codex" {
            (format!("{origin}/intent/v1/responses"), MENU_TOKEN)
        } else {
            let path = match protocol {
                Protocol::Anthropic => "/v1/messages".to_owned(),
                Protocol::Responses => "/v1/responses".to_owned(),
                Protocol::Gemini => format!("/v1beta/models/{alias}:generateContent"),
                Protocol::Chat => "/v1/chat/completions".to_owned(),
            };
            (format!("{origin}/connections/{agent}{path}"), AGENT_TOKEN)
        };

        // Step A: Easy multimodal question (with inline image / unsigned thinking / empty reasoning) -> backup-model!
        let easy_body = match protocol {
            Protocol::Chat => json!({
                "model": alias,
                "messages": [{
                    "role": "user",
                    "content": [
                        { "type": "image_url", "image_url": { "url": format!("data:image/png;base64,{pixel}") } },
                        { "type": "text", "text": "Synthetic easy screenshot question" }
                    ]
                }]
            }),
            Protocol::Anthropic => json!({
                "model": alias,
                "max_tokens": 128,
                "messages": [
                    { "role": "user", "content": "Earlier question" },
                    { "role": "assistant", "content": [
                        { "type": "thinking", "thinking": "Unsigned thought", "signature": "" },
                        { "type": "text", "text": "Earlier answer" }
                    ]},
                    {
                        "role": "user",
                        "content": [
                            { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": pixel } },
                            { "type": "text", "text": "Synthetic easy screenshot question" }
                        ]
                    }
                ]
            }),
            Protocol::Responses => json!({
                "model": alias,
                "input": [
                    { "role": "user", "content": "Earlier question" },
                    if matches!(agent, "codex" | "t3code") {
                        json!({ "type": "reasoning", "id": "rs_empty", "summary": [], "content": null, "encrypted_content": null })
                    } else {
                        json!({ "type": "reasoning", "id": "rs_vis", "summary": [{ "type": "summary_text", "text": "Unsigned thought" }], "content": null, "encrypted_content": null })
                    },
                    { "role": "assistant", "content": "Earlier answer" },
                    {
                        "role": "user",
                        "content": [
                            { "type": "input_image", "image_url": format!("data:image/png;base64,{pixel}") },
                            { "type": "input_text", "text": "Synthetic easy screenshot question" }
                        ]
                    }
                ]
            }),
            Protocol::Gemini => json!({
                "contents": [{
                    "role": "user",
                    "parts": [
                        { "inlineData": { "mimeType": "image/png", "data": pixel } },
                        { "text": "Synthetic easy screenshot question" }
                    ]
                }]
            }),
        };

        let resp = client
            .post(&url)
            .bearer_auth(bearer)
            .header("x-session-id", &session_id)
            .json(&easy_body)
            .send()
            .await?;
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "{agent} {protocol:?} easy multimodal"
        );
        let _ = resp.bytes().await?;
        assert_eq!(
            seen.lock()
                .map_err(|_| "lock")?
                .last()
                .map(|(m, _)| m.as_str()),
            Some("backup-model"),
            "{agent} {protocol:?} easy multimodal must classify and select backup-model"
        );

        // Step B: Ordinary user request containing the word "summarize" + "easy" MUST NOT trigger Compaction rule!
        let normal_summary = match protocol {
            Protocol::Chat => json!({
                "model": alias,
                "messages": [{ "role": "user", "content": "Please summarize this easy note in one line" }]
            }),
            Protocol::Anthropic => json!({
                "model": alias,
                "max_tokens": 128,
                "messages": [{ "role": "user", "content": "Please summarize this easy note in one line" }]
            }),
            Protocol::Responses => json!({
                "model": alias,
                "input": [{ "role": "user", "content": "Please summarize this easy note in one line" }]
            }),
            Protocol::Gemini => json!({
                "contents": [{ "role": "user", "parts": [{ "text": "Please summarize this easy note in one line" }] }]
            }),
        };
        let resp = client
            .post(&url)
            .bearer_auth(bearer)
            .header("x-session-id", &session_id)
            .json(&normal_summary)
            .send()
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let _ = resp.bytes().await?;
        assert_eq!(
            seen.lock()
                .map_err(|_| "lock")?
                .last()
                .map(|(m, _)| m.as_str()),
            Some("backup-model"),
            "{agent} {protocol:?} ordinary user summarize text must not falsely trigger compaction"
        );

        // Step C: Agent-initiated context compaction in the same session -> MUST route to strong-model without calling classifier!
        let before_cls = *classifier_calls.lock().map_err(|_| "lock")?;
        let compact_req = match (agent, protocol) {
            ("codex" | "t3code" | "grokbuild", Protocol::Responses) => client
                .post(&url)
                .bearer_auth(bearer)
                .header("x-session-id", &session_id)
                .header("x-openai-subagent", "compact")
                .json(&json!({
                    "model": alias,
                    "instructions": "You are performing a CONTEXT CHECKPOINT COMPACTION.",
                    "input": [{ "role": "user", "content": "Synthetic easy conversation to compact" }]
                })),
            (_, Protocol::Anthropic) => client
                .post(&url)
                .bearer_auth(bearer)
                .header("x-session-id", &session_id)
                .json(&json!({
                    "model": alias,
                    "max_tokens": 256,
                    "system": "You are a helpful AI assistant tasked with summarizing conversations.",
                    "messages": [{
                        "role": "user",
                        "content": "Your task is to create a detailed summary of the conversation so far.\nCRITICAL: Respond with TEXT ONLY. Do NOT call any tools."
                    }]
                })),
            (_, Protocol::Gemini) => client
                .post(&url)
                .bearer_auth(bearer)
                .header("x-session-id", &session_id)
                .json(&json!({
                    "systemInstruction": {
                        "parts": [{ "text": "You are the component that summarizes internal chat history into a given structure." }]
                    },
                    "contents": [{
                        "role": "user",
                        "parts": [{ "text": "First, reason in your scratchpad. Then, generate the <state_snapshot>." }]
                    }]
                })),
            ("pi" | "deepseek-harness" | "openclaw", Protocol::Chat) => client
                .post(&url)
                .bearer_auth(bearer)
                .header("x-session-id", &session_id)
                .json(&json!({
                    "model": alias,
                    "messages": [
                        { "role": "system", "content": "You are a context summarization assistant. Your task is to read a conversation between a user and an AI coding assistant, then produce a structured summary." },
                        { "role": "user", "content": "<conversation>easy</conversation>\n\nThe messages above are a conversation to summarize. Create a structured context checkpoint summary." }
                    ]
                })),
            ("opencode", Protocol::Chat) => client
                .post(&url)
                .bearer_auth(bearer)
                .header("x-session-id", &session_id)
                .json(&json!({
                    "model": alias,
                    "messages": [
                        { "role": "system", "content": "You are a helpful AI assistant tasked with summarizing conversations." },
                        { "role": "user", "content": "Provide a detailed prompt for continuing our conversation above." }
                    ]
                })),
            ("hermes", Protocol::Chat) => client
                .post(&url)
                .bearer_auth(bearer)
                .header("x-session-id", &session_id)
                .json(&json!({
                    "model": alias,
                    "messages": [
                        { "role": "system", "content": "You are a context compression assistant." },
                        { "role": "user", "content": "Compress easy context" }
                    ]
                })),
            (_, Protocol::Responses) => client
                .post(&url)
                .bearer_auth(bearer)
                .header("x-session-id", &session_id)
                .json(&json!({
                    "model": alias,
                    "instructions": "You are performing a CONTEXT CHECKPOINT COMPACTION.",
                    "input": [{ "role": "user", "content": "Synthetic easy conversation" }]
                })),
            (_, Protocol::Chat) => client
                .post(&url)
                .bearer_auth(bearer)
                .header("x-session-id", &session_id)
                .json(&json!({
                    "model": alias,
                    "messages": [
                        { "role": "user", "content": "Your task is to create a detailed summary of the conversation so far.\nPending Tasks:\n- none\nCurrent Work:\n- easy\nCRITICAL: Respond with TEXT ONLY. Do NOT call any tools." }
                    ]
                })),
        };

        let resp = compact_req.send().await?;
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "{agent} {protocol:?} compaction"
        );
        let _ = resp.bytes().await?;
        let after_cls = *classifier_calls.lock().map_err(|_| "lock")?;
        assert_eq!(
            after_cls, before_cls,
            "{agent} {protocol:?} compaction rule must short-circuit paid classifier"
        );
        assert_eq!(
            seen.lock()
                .map_err(|_| "lock")?
                .last()
                .map(|(m, _)| m.as_str()),
            Some("strong-model"),
            "{agent} {protocol:?} compaction must route to strong-model even after easy session"
        );
        let traces = runtime.traces.snapshot();
        let latest = traces.first().ok_or("missing trace")?;
        assert_eq!(
            latest.kind.as_deref(),
            Some("compact"),
            "{agent} {protocol:?} trace kind must record compact"
        );
        assert!(
            latest
                .steps
                .iter()
                .any(|step| step.kind == trace::Kind::Rule),
            "{agent} {protocol:?} trace must record rule match"
        );
    }

    // 2. Test `/v1/responses/compact` endpoint & checkpoint round-trip on `/intent/v1`, `/connections/<app>`, and `/gateway`!
    for (label, compact_url, resume_url, bearer) in [
        (
            "codex-intent",
            format!("{origin}/intent/v1/responses/compact"),
            format!("{origin}/intent/v1/responses"),
            MENU_TOKEN,
        ),
        (
            "t3code-connections",
            format!("{origin}/connections/t3code/v1/responses/compact"),
            format!("{origin}/connections/t3code/v1/responses"),
            AGENT_TOKEN,
        ),
        (
            "grokbuild-connections",
            format!("{origin}/connections/grokbuild/v1/responses/compact"),
            format!("{origin}/connections/grokbuild/v1/responses"),
            AGENT_TOKEN,
        ),
        (
            "trae-connections",
            format!("{origin}/connections/trae/v1/responses/compact"),
            format!("{origin}/connections/trae/v1/responses"),
            AGENT_TOKEN,
        ),
        (
            "external-gateway",
            format!("{origin}/gateway/v1/responses/compact"),
            format!("{origin}/gateway/v1/responses"),
            gateway_key.secret.as_str(),
        ),
    ] {
        let compact_resp: Value = client
            .post(&compact_url)
            .bearer_auth(bearer)
            .json(&json!({
                "model": alias,
                "input": [{ "role": "user", "content": "Synthetic easy history for endpoint compact" }]
            }))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        assert_eq!(
            compact_resp["object"], "response.compaction",
            "{label} compact response envelope"
        );
        assert_eq!(
            seen.lock()
                .map_err(|_| "lock")?
                .last()
                .map(|(m, _)| m.as_str()),
            Some("strong-model"),
            "{label} /responses/compact must select strong-model"
        );
        let seal = compact_resp["output"][0]["encrypted_content"]
            .as_str()
            .ok_or("missing checkpoint seal")?;
        assert!(seal.starts_with("varyai1:"), "{label} seal prefix");

        // Resuming with that checkpoint unseals cleanly and preserves consumer isolation.
        let resumed = client
            .post(&resume_url)
            .bearer_auth(bearer)
            .json(&json!({
                "model": alias,
                "input": [
                    { "type": "compaction", "encrypted_content": seal },
                    { "role": "user", "content": "Synthetic easy follow-up" }
                ]
            }))
            .send()
            .await?;
        assert_eq!(
            resumed.status(),
            StatusCode::OK,
            "{label} checkpoint resume"
        );
        let _ = resumed.bytes().await?;
    }

    // 3. Disabling the Compaction rule preserves session binding and still skips classifier on compact.
    {
        let group = Arc::make_mut(menu.groups.get_mut(&alias).ok_or("missing group")?);
        group.group.rules[0].enabled = false;
        runtime.set_global(menu.clone(), 0)?;
    }
    let disabled_session = "smart_disabled_compact_session";
    let easy_resp = client
        .post(format!("{origin}/connections/claude/v1/messages"))
        .bearer_auth(AGENT_TOKEN)
        .header("x-claude-code-session-id", disabled_session)
        .json(&json!({
            "model": alias,
            "max_tokens": 128,
            "messages": [{ "role": "user", "content": "Synthetic easy question" }]
        }))
        .send()
        .await?;
    assert_eq!(easy_resp.status(), StatusCode::OK);
    let _ = easy_resp.bytes().await?;
    assert_eq!(
        seen.lock()
            .map_err(|_| "lock")?
            .last()
            .map(|(m, _)| m.as_str()),
        Some("backup-model")
    );
    let before_cls = *classifier_calls.lock().map_err(|_| "lock")?;
    let disabled_compact = client
        .post(format!("{origin}/connections/claude/v1/messages"))
        .bearer_auth(AGENT_TOKEN)
        .header("x-claude-code-session-id", disabled_session)
        .json(&json!({
            "model": alias,
            "max_tokens": 256,
            "system": "You are a helpful AI assistant tasked with summarizing conversations.",
            "messages": [{
                "role": "user",
                "content": "Your task is to create a detailed summary of the conversation so far.\nCRITICAL: Respond with TEXT ONLY. Do NOT call any tools."
            }]
        }))
        .send()
        .await?;
    assert_eq!(disabled_compact.status(), StatusCode::OK);
    let _ = disabled_compact.bytes().await?;
    assert_eq!(
        *classifier_calls.lock().map_err(|_| "lock")?,
        before_cls,
        "disabled compaction rule must still not classify summarization prompt"
    );
    assert_eq!(
        seen.lock()
            .map_err(|_| "lock")?
            .last()
            .map(|(m, _)| m.as_str()),
        Some("backup-model"),
        "disabling compaction rule preserves existing session binding"
    );

    server.stop().await?;
    upstream.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn smart_template_records_classifier_usage_stats_difficulty_and_failures_across_agents(
) -> TestResult {
    let _security = disable_security();
    let cls_mode = Arc::new(Mutex::new("normal"));
    let mode_ref = cls_mode.clone();

    let reject_easy_upstream = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reject_in_upstream = reject_easy_upstream.clone();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let upstream = tokio::spawn(async move {
        let app = Router::new()
            .route(
                "/classify/v1/chat/completions",
                post(move |Json(body): Json<Value>| {
                    let mode_ref = mode_ref.clone();
                    async move {
                        let mode = *mode_ref.lock().unwrap_or_else(|e| e.into_inner());
                        if mode == "fail_500" {
                            return (StatusCode::INTERNAL_SERVER_ERROR, "synthetic-cls-error")
                                .into_response();
                        }
                        if mode == "timeout" {
                            tokio::time::sleep(std::time::Duration::from_millis(750)).await;
                        }
                        let payload: Value = serde_json::from_str(
                            body["messages"][1]["content"].as_str().unwrap_or("{}"),
                        )
                        .unwrap_or_default();
                        let text = payload["text"].as_str().unwrap_or("");
                        let intent = if mode == "no_match" {
                            Value::Null
                        } else if mode == "invalid" {
                            json!("nonexistent-rule")
                        } else if mode == "custom" {
                            json!("translation")
                        } else if text.contains("easy") {
                            json!("easy")
                        } else {
                            json!("hard")
                        };
                        Json(json!({
                            "id": "cls_usage_1",
                            "object": "chat.completion",
                            "model": "cls-upstream-model",
                            "choices": [{
                                "index": 0,
                                "message": {
                                    "role": "assistant",
                                    "content": json!({ "intentId": intent }).to_string()
                                },
                                "finish_reason": "stop"
                            }],
                            "usage": {
                                "prompt_tokens": 120,
                                "completion_tokens": 16,
                                "prompt_tokens_details": { "cached_tokens": 30 }
                            }
                        }))
                        .into_response()
                    }
                }),
            )
            .fallback(post(move |req: Request| {
                let reject_in_upstream = reject_in_upstream.clone();
                async move {
                    let uri = req.uri().clone();
                    let bytes = axum::body::to_bytes(req.into_body(), 4 * 1024 * 1024)
                        .await
                        .unwrap_or_default();
                    let body: Value = serde_json::from_slice(&bytes).unwrap_or_default();
                    let model = body["model"]
                        .as_str()
                        .unwrap_or_else(|| {
                            uri.path()
                                .split("/models/")
                                .nth(1)
                                .and_then(|rest| rest.split(':').next())
                                .unwrap_or("unknown")
                        })
                        .to_owned();
                    if model == "backup-model"
                        && reject_in_upstream.load(std::sync::atomic::Ordering::Relaxed)
                    {
                        return (StatusCode::UNAUTHORIZED, "synthetic-private-upstream-body")
                            .into_response();
                    }
                    let protocol = if uri.path().ends_with("/messages") {
                        Protocol::Anthropic
                    } else if uri.path().ends_with("/responses") {
                        Protocol::Responses
                    } else if uri.path().contains("/models/") {
                        Protocol::Gemini
                    } else {
                        Protocol::Chat
                    };
                    Json(upstream_reply(protocol, &model, None, "Synthetic ok")).into_response()
                }
            }));
        let _ = axum::serve(listener, app).await;
    });

    let (mut menu, alias) = two_member_menu(&base, RoutingTemplate::Smart)?;
    {
        let group = Arc::make_mut(menu.groups.get_mut(&alias).ok_or("missing group")?);
        group.group.enabled = true;
        group.group.intent_recognition_enabled = true;
        group.group.classification_budget_ms = 550;
        // A default-route pass must not masquerade as a successful hard fallback.
        group.group.default_member_id = "backup".into();
        group.group.fallback_member_ids = vec!["primary".into()];
        group.group.classifier_target = Some(Target {
            provider_id: "classifier-provider".into(),
            model_id: "cls-model".into(),
        });
        group.classifier = Some(static_provider(
            "classifier-provider",
            &format!("{base}/classify"),
            "openai_chat",
        ));
        group.group.rules = serde_json::from_value(json!([
            {
                "id": "compact",
                "name": "Compaction",
                "description": "",
                "enabled": true,
                "targetMemberId": "primary",
                "conditions": { "compact": true }
            },
            {
                "id": "translation",
                "name": "Translation",
                "description": "Translate prose",
                "enabled": true,
                "targetMemberId": "backup"
            },
            {
                "id": "hard",
                "name": "Hard task",
                "description": "Complex architecture tasks",
                "enabled": true,
                "targetMemberId": "primary"
            },
            {
                "id": "easy",
                "name": "Easy task",
                "description": "Simple direct questions",
                "enabled": true,
                "targetMemberId": "backup",
                "fallbackMemberIds": ["primary"]
            }
        ]))?;
    }

    let runtime = Arc::new(Runtime::default());
    runtime.set_global(menu.clone(), 0)?;
    runtime.set_menu(Arc::new(menu.clone()))?;
    install_all_agents(&runtime, &alias)?;

    let db = Arc::new(Database::memory()?);
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db.clone(),
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = server.start().await?;
    let origin = format!("http://127.0.0.1:{}", info.port);
    let client = reqwest::Client::builder().no_proxy().build()?;

    let send_agent_prompt = |agent: &'static str, protocol: Protocol, prompt: &str| {
        let (url, bearer) = if agent == "codex" {
            (format!("{origin}/intent/v1/responses"), MENU_TOKEN)
        } else {
            let path = match protocol {
                Protocol::Anthropic => "/v1/messages".to_owned(),
                Protocol::Responses => "/v1/responses".to_owned(),
                Protocol::Gemini => format!("/v1beta/models/{alias}:generateContent"),
                Protocol::Chat => "/v1/chat/completions".to_owned(),
            };
            (format!("{origin}/connections/{agent}{path}"), AGENT_TOKEN)
        };
        let body = match protocol {
            Protocol::Chat => {
                json!({ "model": alias, "messages": [{ "role": "user", "content": prompt }] })
            }
            Protocol::Anthropic => json!({
                "model": alias,
                "max_tokens": 128,
                "messages": [{ "role": "user", "content": prompt }]
            }),
            Protocol::Responses => {
                json!({ "model": alias, "input": [{ "role": "user", "content": prompt }] })
            }
            Protocol::Gemini => {
                json!({ "contents": [{ "role": "user", "parts": [{ "text": prompt }] }] })
            }
        };
        client.post(url).bearer_auth(bearer).json(&body).send()
    };

    let wait_for_classifier_row = |trace_id: String| {
        let db = db.clone();
        async move {
            let key = format!("{trace_id}:classifier");
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                loop {
                    if let Some(row) = db.get_request_detail(&key)? {
                        return Ok::<_, crate::error::AppError>(row);
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(15)).await;
                }
            })
            .await
        }
    };

    // 1. Verify Easy & Hard classification stats + trace across cache-inclusive and fresh-input agents.
    for (agent, protocol, prompt, expected_diff, expected_input, expected_sem) in [
        (
            "codex",
            Protocol::Responses,
            "easy codex question",
            "easy",
            120u32,
            1i64,
        ),
        (
            "claude",
            Protocol::Anthropic,
            "hard claude task",
            "hard",
            90u32,
            2i64,
        ),
        (
            "gemini",
            Protocol::Gemini,
            "easy gemini question",
            "easy",
            120u32,
            1i64,
        ),
        (
            "trae",
            Protocol::Chat,
            "hard trae task",
            "hard",
            90u32,
            2i64,
        ),
        (
            "workbuddy",
            Protocol::Chat,
            "easy workbuddy task",
            "easy",
            120u32,
            2i64,
        ),
    ] {
        // Note: workbuddy has app_type="workbuddy" (not in CACHE_INCLUSIVE_APP_TYPES), so input_tokens=90 (fresh).
        let expected_input = if agent == "workbuddy" {
            90
        } else {
            expected_input
        };
        let resp = send_agent_prompt(agent, protocol, prompt).await?;
        assert_eq!(resp.status(), StatusCode::OK, "{agent}");
        let _ = resp.bytes().await?;

        let trace = runtime
            .traces
            .snapshot()
            .into_iter()
            .next()
            .ok_or("missing trace")?;
        assert_eq!(trace.classification_outcome.as_deref(), Some("matched"));
        assert_eq!(
            trace.classification_result.as_deref(),
            Some(expected_diff),
            "{agent}"
        );

        let row = wait_for_classifier_row(trace.id.clone()).await??;
        assert_eq!(row.provider_id, "classifier-provider");
        assert_eq!(row.app_type, agent);
        assert_eq!(row.model, "cls-upstream-model");
        assert_eq!(row.request_model.as_deref(), Some("cls-model"));
        assert_eq!(row.input_tokens, expected_input, "{agent} input_tokens");
        assert_eq!(row.output_tokens, 16);
        assert_eq!(row.cache_read_tokens, 30);
        assert_eq!(row.input_token_semantics, expected_sem);
        assert_eq!(row.status_code, 200);
        assert_eq!(row.error_message, None);
        let detail = serde_json::to_value(&row)?;
        assert_eq!(detail["classificationOutcome"], "matched");
        assert_eq!(detail["classificationResult"], expected_diff);
        let list = db.get_request_logs(&Default::default(), 0, 100)?;
        let listed = list
            .data
            .iter()
            .find(|log| log.request_id == row.request_id)
            .ok_or("classifier missing from Statistics")?;
        assert_eq!(serde_json::to_value(listed)?, detail);
    }

    // Cowork replays the user message followed by a separate system context message.
    for (prompt, difficulty, target) in [
        ("easy synthetic question", "easy", "backup-model"),
        ("hard synthetic question", "hard", "strong-model"),
    ] {
        let context = "easy synthetic runtime context ".repeat(300);
        let response = client
            .post(format!("{origin}/connections/claude-desktop/v1/messages"))
            .bearer_auth(AGENT_TOKEN)
            .json(&json!({
                "model": alias, "max_tokens": 8192,
                "system": [{"type":"text", "text":"Synthetic Desktop system instructions"}],
                "tools": [{"name":"synthetic_tool","input_schema":{"type":"object","properties":{}}}],
                "messages": [
                    {"role":"user","content":[{"type":"text","text":prompt,"cache_control":{"type":"ephemeral"}}]},
                    {"role":"system","content":context}
                ]
            }))
            .send().await?;
        assert_eq!(response.status(), StatusCode::OK);
        let _ = response.bytes().await?;
        let trace = runtime
            .traces
            .snapshot()
            .into_iter()
            .next()
            .ok_or("missing Desktop trace")?;
        assert_eq!(
            trace.classification_result.as_deref(),
            Some(difficulty),
            "Desktop {prompt}"
        );
        let seat = trace
            .steps
            .iter()
            .find(|s| s.kind == trace::Kind::Completed)
            .and_then(|s| s.candidate)
            .ok_or("missing completed Desktop target")?;
        assert_eq!(trace.candidates[seat].model, target);
        let row = wait_for_classifier_row(trace.id).await??;
        assert_eq!(row.app_type, "claude-desktop");
        assert_eq!(row.classification_result.as_deref(), Some(difficulty));
    }

    for (mode, outcome) in [
        ("no_match", "no_match"),
        ("invalid", "invalid_output"),
        ("custom", "matched"),
    ] {
        *cls_mode.lock().unwrap_or_else(|e| e.into_inner()) = mode;
        let resp =
            send_agent_prompt("codex", Protocol::Responses, "classify this question").await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let _ = resp.bytes().await?;
        let trace = runtime
            .traces
            .snapshot()
            .into_iter()
            .next()
            .ok_or("missing trace")?;
        let row = wait_for_classifier_row(trace.id).await??;
        assert_eq!(
            row.classification_outcome.as_deref(),
            Some(outcome),
            "{mode}"
        );
        assert!(row.classification_result.is_none(), "{mode}");
    }

    *cls_mode.lock().unwrap_or_else(|e| e.into_inner()) = "normal";
    let capture = crate::proxy::request_diagnostics::TestLogCapture::start();
    reject_easy_upstream.store(true, std::sync::atomic::Ordering::Relaxed);
    let response = client
        .post(format!("{origin}/connections/claude-desktop/v1/messages"))
        .bearer_auth(AGENT_TOKEN)
        .header("session_id", "synthetic-diagnostics-fallback")
        .json(&json!({
            "model": alias, "max_tokens": 8192,
            "tools": [{"name":"synthetic_tool","input_schema":{"type":"object","properties":{}}}],
            "messages": [
                {"role":"user","content":[{"type":"text","text":"easy synthetic-private-question"}]},
                {"role":"system","content":"Synthetic Desktop context"}
            ]
        }))
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let _ = response.bytes().await?;
    reject_easy_upstream.store(false, std::sync::atomic::Ordering::Relaxed);
    let fallback_trace = runtime
        .traces
        .snapshot()
        .into_iter()
        .next()
        .ok_or("missing failover trace")?;
    assert_eq!(
        fallback_trace.classification_result.as_deref(),
        Some("easy"),
        "classification outcome: {:?}",
        fallback_trace.classification_outcome,
    );
    let correlation = format!("trace_id={}", fallback_trace.id);
    let logs = capture.take();
    let lines = logs
        .iter()
        .filter(|line| line.contains(&correlation))
        .collect::<Vec<_>>();
    let mut ordered = lines.iter();
    for (event, expected) in [
        ("[Intent] classification", "outcome=matched difficulty=easy"),
        ("ROUTE_PLAN", "rule_model=backup-model"),
        ("ROUTE_ATTEMPT", "model=backup-model"),
        ("RETRY", "upstream_status=401"),
        ("ROUTE_ATTEMPT", "model=strong-model"),
        ("HTTP_OK", "model=strong-model"),
    ] {
        assert!(
            ordered.any(|line| line.contains(event) && line.contains(expected)),
            "missing ordered {event} / {expected} for {correlation}: {lines:?}"
        );
    }
    assert!(lines.iter().all(|line| !line.contains("synthetic-private")));

    // 2. Classifier HTTP 500 failure records error stats and trace outcome while task request succeeds.
    *cls_mode.lock().unwrap_or_else(|e| e.into_inner()) = "fail_500";
    let resp = send_agent_prompt("claude", Protocol::Anthropic, "easy fallback check").await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let _ = resp.bytes().await?;
    let fail_trace = runtime
        .traces
        .snapshot()
        .into_iter()
        .next()
        .ok_or("missing fail trace")?;
    assert_eq!(
        fail_trace.classification_outcome.as_deref(),
        Some("request_failed")
    );
    assert_eq!(fail_trace.classification_result, None);
    let fail_row = wait_for_classifier_row(fail_trace.id.clone()).await??;
    let detail = serde_json::to_value(&fail_row)?;
    assert_eq!(detail["classificationOutcome"], "request_failed");
    assert!(detail.get("classificationResult").is_none());
    assert_eq!(fail_row.status_code, 500);
    assert_eq!(
        fail_row.error_message.as_deref(),
        Some("classification_request_failed")
    );

    let correlation = format!("trace_id={}", fail_trace.id);
    let logs = capture.take();
    assert!(logs.iter().any(|line| line.contains(&correlation)
        && line.contains("[Intent] classification")
        && line.contains("outcome=request_failed")
        && line.contains("status=500")));
    assert!(logs.iter().any(|line| line.contains(&correlation)
        && line.contains("HTTP_OK")
        && line.contains("status=200")));

    // 3. Classifier timeout records 504 error stats and timeout outcome.
    // Batch by 4 (matching classifier TRIAL_SLOTS = 4) so all-Agent timeouts
    // overlap without saturating the classifier concurrency semaphore.
    *cls_mode.lock().unwrap_or_else(|e| e.into_inner()) = "timeout";
    let cases = all_executable_agent_protocols();
    for chunk in cases.chunks(4) {
        let before_ids: std::collections::HashSet<String> = runtime
            .traces
            .snapshot()
            .into_iter()
            .map(|trace| trace.id)
            .collect();
        let _ = capture.take();
        futures::future::try_join_all(chunk.iter().map(|&(agent, protocol)| {
            let req = send_agent_prompt(agent, protocol, "easy timeout check");
            async move {
                let resp = req.await?;
                assert_eq!(resp.status(), StatusCode::OK, "{agent} {protocol:?}");
                let _ = resp.bytes().await?;
                Ok::<_, Box<dyn std::error::Error>>(())
            }
        }))
        .await?;
        let timeout_traces: Vec<_> = runtime
            .traces
            .snapshot()
            .into_iter()
            .filter(|trace| !before_ids.contains(&trace.id))
            .collect();
        assert_eq!(timeout_traces.len(), chunk.len());
        let logs = capture.take();
        for timeout_trace in timeout_traces {
            assert_eq!(
                timeout_trace.classification_outcome.as_deref(),
                Some("timeout")
            );
            assert_eq!(timeout_trace.classification_result, None);
            let attempted = timeout_trace
                .steps
                .iter()
                .find(|step| step.kind == trace::Kind::Attempt)
                .and_then(|step| step.candidate)
                .ok_or("missing attempted seat")?;
            assert_eq!(
                timeout_trace.candidates[attempted].model, "strong-model",
                "trace {}",
                timeout_trace.id
            );
            let timeout_row = wait_for_classifier_row(timeout_trace.id.clone()).await??;
            let detail = serde_json::to_value(&timeout_row)?;
            assert_eq!(detail["classificationOutcome"], "timeout");
            assert!(detail.get("classificationResult").is_none());
            assert_eq!(timeout_row.status_code, 504);
            assert_eq!(
                timeout_row.error_message.as_deref(),
                Some("classification_timeout")
            );
            let correlation = format!("trace_id={}", timeout_trace.id);
            for (event, expected) in [
                ("[Intent] classification", "outcome=timeout"),
                ("ROUTE_PLAN", "rule_model=strong-model"),
                ("ROUTE_ATTEMPT", "model=strong-model"),
                ("HTTP_OK", "status=200"),
            ] {
                assert!(
                    logs.iter().any(|line| line.contains(&correlation)
                        && line.contains(event)
                        && line.contains(expected)),
                    "trace {} missing {event} / {expected}",
                    timeout_trace.id
                );
            }
        }
    }

    // 4. Compaction skips classification and writes NO classifier row.
    *cls_mode.lock().unwrap_or_else(|e| e.into_inner()) = "normal";
    let compact_resp = client
        .post(format!("{origin}/intent/v1/responses"))
        .bearer_auth(MENU_TOKEN)
        .header("x-openai-subagent", "compact")
        .json(&json!({
            "model": alias,
            "input": [{ "role": "user", "content": "Compact this easy conversation" }]
        }))
        .send()
        .await?;
    assert_eq!(compact_resp.status(), StatusCode::OK);
    let _ = compact_resp.bytes().await?;
    let compact_trace = runtime
        .traces
        .snapshot()
        .into_iter()
        .next()
        .ok_or("missing compact trace")?;
    assert_eq!(compact_trace.classification_outcome, None);
    assert_eq!(compact_trace.classification_result, None);
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    let compact_cls_count: i64 = db.conn.lock().unwrap().query_row(
        "SELECT COUNT(*) FROM proxy_request_logs WHERE request_id = ?1",
        [format!("{}:classifier", compact_trace.id)],
        |r| r.get(0),
    )?;
    assert_eq!(compact_cls_count, 0);

    server.stop().await?;
    upstream.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn compaction_routes_codex_user_prompt_custom_tools_claude_billing_and_chat_bridge(
) -> TestResult {
    let _security = disable_security();
    let seen = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
    let classifier_calls = Arc::new(Mutex::new(0usize));
    let captured = seen.clone();
    let cls_counter = classifier_calls.clone();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let upstream = tokio::spawn(async move {
        let app = Router::new()
            .route(
                "/classify/v1/chat/completions",
                post(move |Json(body): Json<Value>| {
                    let cls_counter = cls_counter.clone();
                    async move {
                        if let Ok(mut n) = cls_counter.lock() {
                            *n += 1;
                        }
                        let payload: Value = serde_json::from_str(
                            body["messages"][1]["content"].as_str().unwrap_or("{}"),
                        )
                        .unwrap_or_default();
                        let text = payload["text"].as_str().unwrap_or("");
                        let intent = if text.contains("easy") {
                            json!("easy")
                        } else {
                            json!("hard")
                        };
                        Json(json!({
                            "id": "cls_cmp",
                            "object": "chat.completion",
                            "choices": [{
                                "index": 0,
                                "message": {
                                    "role": "assistant",
                                    "content": json!({ "intentId": intent }).to_string()
                                },
                                "finish_reason": "stop"
                            }]
                        }))
                    }
                }),
            )
            .fallback(post(move |req: Request| {
                let captured = captured.clone();
                async move {
                    let uri = req.uri().clone();
                    let bytes = axum::body::to_bytes(req.into_body(), 4 * 1024 * 1024)
                        .await
                        .unwrap_or_default();
                    let body: Value = serde_json::from_slice(&bytes).unwrap_or_default();
                    let model = body["model"].as_str().unwrap_or("unknown").to_owned();
                    if let Ok(mut list) = captured.lock() {
                        list.push((model.clone(), body.clone()));
                    }
                    let protocol = if uri.path().ends_with("/messages") {
                        Protocol::Anthropic
                    } else if uri.path().ends_with("/responses") {
                        Protocol::Responses
                    } else {
                        Protocol::Chat
                    };
                    Json(upstream_reply(
                        protocol,
                        &model,
                        None,
                        "Synthetic continuation summary",
                    ))
                }
            }));
        let _ = axum::serve(listener, app).await;
    });

    let (mut menu, alias) = two_member_menu(&base, RoutingTemplate::Smart)?;
    {
        let group = Arc::make_mut(menu.groups.get_mut(&alias).ok_or("missing group")?);
        group.group.enabled = true;
        group.group.intent_recognition_enabled = true;
        group.group.classification_budget_ms = 10_000;
        group.group.classifier_target = Some(Target {
            provider_id: "classifier".into(),
            model_id: "cls-model".into(),
        });
        group.classifier = Some(static_provider(
            "classifier",
            &format!("{base}/classify"),
            "openai_chat",
        ));
        group.group.rules = serde_json::from_value(json!([
            {
                "id": "compact",
                "name": "Compaction",
                "description": "",
                "enabled": true,
                "targetMemberId": "primary",
                "conditions": { "compact": true }
            },
            {
                "id": "hard",
                "name": "Hard task",
                "description": "Complex architecture tasks",
                "enabled": true,
                "targetMemberId": "primary"
            },
            {
                "id": "easy",
                "name": "Easy task",
                "description": "Simple direct questions",
                "enabled": true,
                "targetMemberId": "backup",
                "fallbackMemberIds": ["primary"]
            }
        ]))?;
    }

    let runtime = Arc::new(Runtime::default());
    let dir = tempfile::tempdir()?;
    runtime
        .prepare_continuations(dir.path().join("continuations.json"))
        .await;
    runtime
        .native
        .prepare_checkpoints(&dir.path().join("checkpoint.key"))?;
    runtime.set_global(menu.clone(), 0)?;
    runtime.set_menu(Arc::new(menu.clone()))?;
    install_all_agents(&runtime, &alias)?;

    let db = Arc::new(Database::memory()?);
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db,
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = server.start().await?;
    let origin = format!("http://127.0.0.1:{}", info.port);
    let client = reqwest::Client::builder().no_proxy().build()?;

    // 1. Codex session starts on Easy model, runs custom_tool_call (apply_patch), then sends local user-message compaction without x-openai-subagent.
    let codex_session = "codex-local-compact-session";
    let easy_resp = client
        .post(format!("{origin}/intent/v1/responses"))
        .bearer_auth(MENU_TOKEN)
        .header("session_id", codex_session)
        .json(&json!({
            "model": alias,
            "instructions": "You are Codex, based on GPT-5.",
            "input": [{ "role": "user", "content": "Synthetic easy request" }]
        }))
        .send()
        .await?;
    assert_eq!(easy_resp.status(), StatusCode::OK);
    let _ = easy_resp.bytes().await?;
    assert_eq!(
        seen.lock()
            .map_err(|_| "lock")?
            .last()
            .map(|(m, _)| m.as_str()),
        Some("backup-model")
    );

    let before_cls = *classifier_calls.lock().map_err(|_| "lock")?;
    let codex_compact_resp = client
        .post(format!("{origin}/intent/v1/responses"))
        .bearer_auth(MENU_TOKEN)
        .header("session_id", codex_session)
        .json(&json!({
            "model": alias,
            "instructions": "You are Codex, based on GPT-5.",
            "input": [
                { "role": "user", "content": "Synthetic easy request" },
                { "type": "custom_tool_call", "call_id": "patch-call-1", "name": "apply_patch", "input": "*** Begin Patch\n*** End Patch" },
                { "type": "custom_tool_call_output", "call_id": "patch-call-1", "output": "Patched" },
                { "role": "user", "content": "You are performing a CONTEXT CHECKPOINT COMPACTION. Create a handoff summary for another LLM that will resume the task." }
            ]
        }))
        .send()
        .await?;
    assert_eq!(codex_compact_resp.status(), StatusCode::OK);
    let _ = codex_compact_resp.bytes().await?;
    assert_eq!(
        *classifier_calls.lock().map_err(|_| "lock")?,
        before_cls,
        "Codex user-prompt compaction must short-circuit classifier"
    );
    assert_eq!(
        seen.lock()
            .map_err(|_| "lock")?
            .last()
            .map(|(m, _)| m.as_str()),
        Some("strong-model"),
        "Codex user-prompt compaction with closed custom_tool_call must route to strong-model"
    );
    let traces = runtime.traces.snapshot();
    let latest = traces.first().ok_or("missing codex compact trace")?;
    assert_eq!(latest.kind.as_deref(), Some("compact"));
    assert!(latest
        .steps
        .iter()
        .any(|step| step.kind == trace::Kind::Rule));

    // Following ordinary turn in the same session keeps the session's original binding unless re-classified.
    let follow_up = client
        .post(format!("{origin}/intent/v1/responses"))
        .bearer_auth(MENU_TOKEN)
        .header("session_id", codex_session)
        .json(&json!({
            "model": alias,
            "instructions": "You are Codex, based on GPT-5.",
            "input": [
                { "role": "user", "content": "Synthetic easy follow-up after compaction" }
            ]
        }))
        .send()
        .await?;
    assert_eq!(follow_up.status(), StatusCode::OK);
    let _ = follow_up.bytes().await?;
    assert_eq!(
        seen.lock()
            .map_err(|_| "lock")?
            .last()
            .map(|(m, _)| m.as_str()),
        Some("backup-model"),
        "compaction rule must not overwrite original session binding"
    );

    // 2. `/v1/responses/compact` bridged to Chat Completions omits dangling `tool_choice` and `parallel_tool_calls`.
    let endpoint_compact: Value = client
        .post(format!("{origin}/intent/v1/responses/compact"))
        .bearer_auth(MENU_TOKEN)
        .header("session_id", codex_session)
        .json(&json!({
            "model": alias,
            "input": [{ "role": "user", "content": "Synthetic easy history for chat-bridged compact" }]
        }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert_eq!(endpoint_compact["object"], "response.compaction");
    assert!(endpoint_compact["output"][0]["encrypted_content"]
        .as_str()
        .is_some_and(|seal| seal.starts_with("varyai1:")));
    {
        let recorded = seen.lock().map_err(|_| "lock")?;
        let (model, body) = recorded.last().ok_or("missing chat bridge compact body")?;
        assert_eq!(model, "strong-model");
        assert!(body.get("tools").is_none());
        assert!(body.get("tool_choice").is_none());
        assert!(body.get("parallel_tool_calls").is_none());
    }

    // 3. Claude Code billing header + 420-byte preamble, plus DeepSeek Harness / Kimi / Qwen / OpenCode prompt templates.
    let preamble = "x".repeat(420);
    for (idx, (agent, endpoint, payload)) in [
        (
            "claude",
            "/connections/claude/v1/messages",
            json!({
                "model": alias,
                "max_tokens": 256,
                "system": [
                    { "type": "text", "text": "x-anthropic-billing-header: cc_version=2.1;" },
                    { "type": "text", "text": "You are a helpful AI assistant tasked with summarizing conversations." }
                ],
                "messages": [{
                    "role": "user",
                    "content": format!("{preamble}\nCRITICAL: Respond with TEXT ONLY. Do NOT call any tools.\nYour task is to create a detailed summary of the conversation so far.")
                }]
            }),
        ),
        (
            "deepseek-harness",
            "/connections/deepseek-harness/v1/chat/completions",
            json!({
                "model": alias,
                "messages": [{
                    "role": "user",
                    "content": "You are now acting as a compaction engine for this AI coding assistant."
                }]
            }),
        ),
        (
            "kimi",
            "/connections/kimi/v1/chat/completions",
            json!({
                "model": alias,
                "messages": [
                    { "role": "system", "content": "You are a helpful assistant that compacts conversation context." },
                    { "role": "user", "content": [
                        { "type": "text", "text": "Conversation history" },
                        { "type": "text", "text": "You are now given a task to compact this conversation context." }
                    ]}
                ]
            }),
        ),
        (
            "qwen",
            "/connections/qwen/v1/chat/completions",
            json!({
                "model": alias,
                "messages": [
                    { "role": "system", "content": "You are the component that summarizes a conversation when its context window is about to overflow." },
                    { "role": "user", "content": "easy history" }
                ]
            }),
        ),
        (
            "opencode",
            "/connections/opencode/v1/chat/completions",
            json!({
                "model": alias,
                "messages": [
                    { "role": "system", "content": "You are a context summarization agent." },
                    { "role": "user", "content": "Provide a detailed prompt for continuing our conversation above." }
                ]
            }),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let session = format!("compact_tmpl_{agent}_{idx}");
        let seed_body = if endpoint.ends_with("/messages") {
            json!({
                "model": alias,
                "max_tokens": 128,
                "messages": [{ "role": "user", "content": "Synthetic easy request" }]
            })
        } else {
            json!({
                "model": alias,
                "messages": [{ "role": "user", "content": "Synthetic easy request" }]
            })
        };
        let seed = client
            .post(format!("{origin}{endpoint}"))
            .bearer_auth(AGENT_TOKEN)
            .header("x-session-id", &session)
            .json(&seed_body)
            .send()
            .await?;
        assert_eq!(seed.status(), StatusCode::OK, "{agent} seed");
        let _ = seed.bytes().await?;
        assert_eq!(
            seen.lock()
                .map_err(|_| "lock")?
                .last()
                .map(|(m, _)| m.as_str()),
            Some("backup-model"),
            "{agent} seed should hit backup-model"
        );

        let before = *classifier_calls.lock().map_err(|_| "lock")?;
        let cmp = client
            .post(format!("{origin}{endpoint}"))
            .bearer_auth(AGENT_TOKEN)
            .header("x-session-id", &session)
            .json(&payload)
            .send()
            .await?;
        assert_eq!(cmp.status(), StatusCode::OK, "{agent} compaction");
        let _ = cmp.bytes().await?;
        assert_eq!(
            *classifier_calls.lock().map_err(|_| "lock")?,
            before,
            "{agent} compaction must skip classifier"
        );
        assert_eq!(
            seen.lock()
                .map_err(|_| "lock")?
                .last()
                .map(|(m, _)| m.as_str()),
            Some("strong-model"),
            "{agent} compaction must route to strong-model"
        );
    }

    server.stop().await?;
    upstream.abort();
    Ok(())
}
