//! End-to-end expiry weekly-reset fallback matrix across all executable Agent protocols.
//!
//! Exercises the real `varyai_ops::services::quota_panel` runtime hooked into
//! `varyai_backend::services::quota_panel` and `varyai_backend::proxy::intent`.

use super::{register, Manager, Policy};
use axum::{
    extract::OriginalUri,
    http::{header, StatusCode},
    response::IntoResponse,
    routing::post,
    Json, Router,
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Instant,
};
use varyai_backend::{
    database::Database,
    provider::{Provider, ProviderMeta},
    proxy::{
        intent::{scheduling, Menu, MenuModel, Runtime, Session, Target},
        protocol_bridge::Protocol,
        providers::codex_oauth_auth::CodexOAuthManager,
        server::ProxyServer,
        types::ProxyConfig,
    },
    services::{
        agent_connections::Receipt,
        codex_provider,
        intent_routing::{
            catalog::freeze_execution, QuotaOrder, RoutingGroup, RoutingStrategy, RoutingTemplate,
        },
    },
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const AGENT_TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const MENU_TOKEN: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

struct RestoreSecurity(varyai_backend::proxy::security::SecurityRuntimeConfig);
impl Drop for RestoreSecurity {
    fn drop(&mut self) {
        varyai_backend::proxy::security::runtime::set_security_runtime_for_test(self.0.clone());
    }
}

fn disable_security() -> RestoreSecurity {
    let guard = RestoreSecurity((*varyai_backend::proxy::security::get_security_runtime()).clone());
    varyai_backend::proxy::security::runtime::set_security_runtime_for_test(Default::default());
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

fn static_provider(id: &str, base: &str, format: &str) -> Provider {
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
    for app in varyai_backend::services::agent_connections::APPS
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

fn upstream_reply(protocol: Protocol, model: &str, text: &str) -> Value {
    match protocol {
        Protocol::Chat => json!({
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
        Protocol::Anthropic => json!({
            "id": "msg_done",
            "type": "message",
            "role": "assistant",
            "model": model,
            "content": [{ "type": "text", "text": text }],
            "stop_reason": "end_turn",
            "usage": { "input_tokens": 8, "output_tokens": 4 }
        }),
        Protocol::Responses => json!({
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
        Protocol::Gemini => json!({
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

fn two_member_expiry_menu(base: &str) -> Result<(Menu, String), String> {
    let group: RoutingGroup = serde_json::from_value(json!({
        "id": "global-fixture",
        "name": "Synthetic global",
        "revision": 0,
        "client": "codex",
        "enabled": true,
        "members": [{"id": "a", "providerId": "fixture", "modelId": "exact-model"}],
        "defaultMemberId": "a",
        "fallbackMemberIds": [],
        "intentRecognitionEnabled": false,
        "classifierTarget": null,
        "classificationBudgetMs": 2000,
        "rules": [],
        "levels": ["low", "max"]
    }))
    .map_err(|e| e.to_string())?;
    let alias = group.alias();
    let url: reqwest::Url = format!("{base}/v1/chat/completions")
        .parse()
        .map_err(|_| "invalid url")?;
    let mut menu = Menu {
        token: MENU_TOKEN.into(),
        models: HashMap::from([(
            "fixture".into(),
            MenuModel {
                alias: alias.clone(),
                label: "Synthetic template group".into(),
                description: "VaryAI routing group",
                order: 0,
            },
        )]),
        default_model: None,
        omitted_entries: 0,
        context_settings: Default::default(),
        groups: HashMap::from([(
            alias.clone(),
            Arc::new(Session {
                group,
                targets: vec![Target {
                    fixed_effort: None,
                    provider_id: "fixture".into(),
                    model: "exact-model".into(),
                    upstream: None,
                    effort: Default::default(),
                    url,
                    headers: http::HeaderMap::from_iter([(
                        header::AUTHORIZATION,
                        http::HeaderValue::from_static("Bearer synthetic-upstream"),
                    )]),
                    official: false,
                    credentials: None,
                    scheduling: Arc::default(),
                }],
                classifier: None,
                client: reqwest::Client::builder()
                    .no_proxy()
                    .build()
                    .map_err(|e| e.to_string())?,
                created: Instant::now(),
                bindings: Arc::default(),
            }),
        )]),
    };

    let session = Arc::make_mut(menu.groups.get_mut(&alias).ok_or("missing fixture group")?);
    session.group.levels.clear();
    session.group.template = Some(RoutingTemplate::Expiry);
    session.group.routing = RoutingStrategy::Ordered;
    session.group.quota_order = Some(QuotaOrder::EarliestExpiry);
    session.group.affinity = "turn".into();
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
    register();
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
                        Json(upstream_reply(protocol, model, "Synthetic quota answer"))
                            .into_response()
                    }
                },
            ));
        let _ = axum::serve(listener, app).await;
    });

    let auth = Arc::new(CodexOAuthManager::new(dir.path().join("accounts")));
    let manager = Manager::new(dir.path().join("quota-controls.json"), auth.clone())
        .with_test_origin(base.clone())?;
    let runtime = Arc::new(Runtime::default());
    runtime
        .native
        .prepare_checkpoints(&dir.path().join("checkpoint.key"))?;
    let (menu, alias) = two_member_expiry_menu(&base)?;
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
                    Policy {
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
            target.scheduling = Arc::new(scheduling::Scheduling::new(true));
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
