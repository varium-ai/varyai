use super::*;
use crate::{
    database::Database,
    proxy::{
        gateway::{KeyPolicy, Period},
        server::ProxyServer,
        ProxyConfig,
    },
};
use axum::{routing::post, Json, Router};

#[tokio::test]
#[serial_test::serial]
async fn codex_images_takeover_routes_standalone_requests() -> Result<(), Box<dyn std::error::Error>>
{
    let _security = global_tests::RoutingOnlySecurity::install();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let (tx, mut rx) = tokio::sync::mpsc::channel(32);
    let reply = json!({"created":1,"data":[{"b64_json":"YWJj"}],"usage":{"input_tokens":3,"output_tokens":4,"total_tokens":7}});
    let expected = reply.clone();
    let task = tokio::spawn(async move {
        let app = Router::new().route(
            "/*path",
            post(
                move |uri: http::Uri, headers: http::HeaderMap, Json(body): Json<Value>| {
                    let tx = tx.clone();
                    let reply = reply.clone();
                    async move {
                        if uri.path().ends_with("/responses") {
                            return Json(json!({"id":"synthetic-reply","object":"response","status":"completed","model":body["model"],"output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Synthetic reply"}]}]})).into_response();
                        }
                        let reject = body["size"] == "invalid";
                        let _ = tx.send((uri, headers, body)).await;
                        if reject {
                            (
                                StatusCode::UNPROCESSABLE_ENTITY,
                                Json(
                                    json!({"error":{"message":"synthetic-sensitive-placeholder"}}),
                                ),
                            )
                                .into_response()
                        } else {
                            Json(reply).into_response()
                        }
                    }
                },
            ),
        );
        axum::serve(listener, app).await
    });
    let _origin = native_gateway::set_test_origin(format!("http://{address}/official"));
    let db = Arc::new(Database::memory()?);
    let runtime = Arc::new(Runtime::default());
    let mut menu = global_tests::menu(&format!(
        "http://{address}/selected/v1/responses?api-version=test"
    ));
    let alias = global_tests::group().alias();
    let selected = Arc::make_mut(menu.groups.get_mut(&alias).ok_or("fixture missing")?);
    selected.targets[0].upstream = Some(template_agent_matrix_tests::static_provider(
        "fixture",
        &format!("http://{address}/selected"),
        "openai_responses",
    ));
    let mut other = selected.clone();
    other.group.id = "other".into();
    other.bindings = Arc::default();
    other.targets[0].url = format!("http://{address}/other/chat/completions").parse()?;
    other.targets[0].upstream = Some(template_agent_matrix_tests::static_provider(
        "fixture",
        &format!("http://{address}/other"),
        "openai_chat",
    ));
    let mut opaque = other.clone();
    opaque.targets[0].url = format!("http://{address}/opaque").parse()?;
    let unsupported = runtime.install(opaque, None)?;
    let temporary = runtime.install(other.clone(), None)?;
    menu.default_model = Some(other.group.alias());
    menu.groups.insert(other.group.alias(), Arc::new(other));
    let menu = Arc::new(menu);
    runtime.set_menu(menu.clone())?;
    runtime
        .native
        .publish_menu(menu.clone(), json!({"models":[]}), Default::default())?;
    let root_dir = tempfile::tempdir()?;
    runtime
        .native
        .prepare_checkpoints(&root_dir.path().join("checkpoints.json"))?;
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
    let root = format!("http://127.0.0.1:{}", info.port);
    let client = reqwest::Client::builder().no_proxy().build()?;
    for (base, token, thread, model) in [
        ("intent/v1", menu.token.as_str(), "thread-a", alias.as_str()),
        (
            "backend-api/codex",
            "synthetic-native",
            "thread-a",
            alias.as_str(),
        ),
        (
            "backend-api/codex",
            "synthetic-native",
            "thread-c",
            "native-model",
        ),
    ] {
        let chat = client
            .post(format!("{root}/{base}/responses"))
            .bearer_auth(token)
            .header("thread-id", thread)
            .json(&json!({"model":model,"input":"Synthetic request"}))
            .send()
            .await?;
        assert_eq!(chat.status(), StatusCode::OK, "{base} {thread}");
        let _ = chat.bytes().await?;
    }
    runtime.record_session_model("local-codex", Some("thread-b"), "vary-auto/other");
    let send = |base: &str, op: &str, token: &str, thread: &str| {
        client
            .post(format!("{root}/{base}/images/{op}"))
            .bearer_auth(token)
            .header("session_id", thread)
    };
    let generation = json!({"model":"gpt-image-2","prompt":"synthetic","size":"auto","output_format":"png","n":1});
    for (base, token, thread, prefix, auth) in [
        (
            "intent/v1",
            menu.token.as_str(),
            "thread-a",
            "/selected/v1",
            "Bearer synthetic-upstream",
        ),
        (
            "intent/v1",
            temporary.as_str(),
            "thread-a",
            "/other",
            "Bearer synthetic-upstream",
        ),
        (
            "backend-api/codex",
            "synthetic-native",
            "thread-a",
            "/selected/v1",
            "Bearer synthetic-upstream",
        ),
        (
            "backend-api/codex",
            "synthetic-native",
            "thread-c",
            "/official",
            "Bearer synthetic-native",
        ),
    ] {
        for op in ["generations", "edits"] {
            let mut body = generation.clone();
            if op == "edits" {
                body["images"] = json!([{"image_url":"data:image/png;base64,YWJj"}]);
            }
            let mut req = send(base, op, token, thread);
            if op == "edits" || thread == "thread-c" {
                req = req.query(&[("client_version", "0.145.0")]);
            }
            let response = req.json(&body).send().await?;
            assert_eq!(response.status(), StatusCode::OK, "{base} {op}");
            assert_eq!(response.json::<Value>().await?, expected);
            let (uri, headers, received) = rx.try_recv()?;
            assert_eq!(uri.path(), format!("{prefix}/images/{op}"));
            assert_eq!(
                uri.query(),
                (prefix == "/selected/v1").then_some("api-version=test")
            );
            assert!(headers[header::AUTHORIZATION] == auth);
            assert_eq!(received, body);
        }
    }
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let count: i64 = {
                let conn = crate::database::lock_conn!(db.conn);
                conn.query_row(
                    "SELECT COUNT(*) FROM proxy_request_logs
                     WHERE model='gpt-image-2' AND input_tokens=3 AND output_tokens=4",
                    [],
                    |r| r.get(0),
                )?
            };
            if count == 8 {
                return Ok::<_, crate::AppError>(());
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await??;
    let request = || send("intent/v1", "generations", &menu.token, "thread-a");
    let compressed = zstd::encode_all(serde_json::to_vec(&generation)?.as_slice(), 1)?;
    let response = request()
        .header(header::CONTENT_ENCODING, "zstd")
        .query(&[("client_version", "0.145.0")])
        .body(compressed)
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::OK);
    let (uri, headers, received) = rx.try_recv()?;
    assert_eq!(uri.query(), Some("api-version=test"));
    assert!(!headers.contains_key(header::CONTENT_ENCODING));
    assert_eq!(received, generation);
    let rejected = request()
        .json(&json!({"model":"gpt-image-2","prompt":"synthetic","size":"invalid"}))
        .send()
        .await?;
    assert_eq!(rejected.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(!rejected
        .text()
        .await?
        .contains("synthetic-sensitive-placeholder"));
    rx.try_recv()?;
    assert_eq!(
        request().json(&json!([])).send().await?.status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        request()
            .query(&[("unknown", "1")])
            .json(&generation)
            .send()
            .await?
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        request()
            .header("origin", "https://example.test")
            .json(&generation)
            .send()
            .await?
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        request()
            .body(r#"{"prompt":"one","prompt":"two"}"#)
            .send()
            .await?
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send("intent/v1", "variations", &menu.token, "thread-a")
            .json(&generation)
            .send()
            .await?
            .status(),
        StatusCode::NOT_FOUND
    );
    runtime.record_session_model("local-codex", Some("removed"), "vary-provider/removed");
    assert_eq!(
        send("intent/v1", "generations", &menu.token, "removed")
            .json(&generation)
            .send()
            .await?
            .status(),
        StatusCode::NOT_FOUND
    );
    assert!(rx.try_recv().is_err());
    use crate::proxy::security::{
        runtime::set_security_runtime_for_test, AuditAction, SecurityRuntimeConfig,
    };
    let mut policy = SecurityRuntimeConfig::default();
    let mut sensitive = generation.clone();
    sensitive["prompt"] = json!("Synthetic phone 13800138000");
    for (enabled, action) in [
        (true, AuditAction::Block),
        (true, AuditAction::Redact),
        (false, AuditAction::Block),
    ] {
        policy.enabled = enabled;
        policy
            .builtin_action_overrides
            .insert("chinese_phone_number".into(), action);
        set_security_runtime_for_test(policy.clone());
        let response = request().json(&sensitive).send().await?;
        if enabled && action == AuditAction::Block {
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
            assert!(rx.try_recv().is_err());
        } else {
            assert_eq!(response.status(), StatusCode::OK);
            let (_, _, payload) = rx.try_recv()?;
            assert_eq!(payload["prompt"] == sensitive["prompt"], !enabled);
            assert_eq!(payload["model"], generation["model"]);
        }
    }
    assert_eq!(
        send("intent/v1", "generations", &unsupported, "thread-a")
            .json(&generation)
            .send()
            .await?
            .status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    runtime.revoke(&temporary);
    assert_eq!(
        send("intent/v1", "edits", &temporary, "thread-a")
            .json(&generation)
            .send()
            .await?
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let key = db.create_gateway_key(KeyPolicy {
        name: "Image policy".into(),
        models: vec![],
        all_models: true,
        token_limit: None,
        period: Period::Never,
    })?;
    db.bind_gateway_agent("codex", Some(&key.key.id))?;
    for (base, token) in [
        ("intent/v1", menu.token.as_str()),
        ("backend-api/codex", "synthetic-native"),
    ] {
        for op in ["generations", "edits"] {
            assert_eq!(
                send(base, op, token, "thread-a")
                    .json(&generation)
                    .send()
                    .await?
                    .status(),
                StatusCode::FORBIDDEN
            );
        }
    }
    assert!(rx.try_recv().is_err());
    server.stop().await?;
    task.abort();
    Ok(())
}

#[test]
fn codex_images_keep_the_bound_member_without_moving_the_conversation(
) -> Result<(), Box<dyn std::error::Error>> {
    let runtime = Runtime::default();
    let menu = global_tests::menu("https://example.invalid/v1/responses");
    let mut session = menu.groups[&global_tests::group().alias()].as_ref().clone();
    let mut member = session.group.members[0].clone();
    member.id = "b".into();
    member.provider_id = "second".into();
    session.group.members.push(member);
    let mut target = session.targets[0].clone();
    target.provider_id = "second".into();
    session.targets.push(target);
    let consumer = "local-codex";
    let scoped =
        runtime
            .conversations
            .acquire(consumer, &session.bindings, Some("thread"), &json!({}))?;
    scoped.update(|b| b.bind_session("thread", 1))?;
    let select = |name| {
        images::image_target(&runtime, &session, consumer, Some(name))
            .map(|t| t.provider_id.as_str())
    };
    assert_eq!(select("thread")?, "second");
    assert_eq!(select("other")?, "fixture");
    assert_eq!(scoped.update(|b| b.session("thread"))?, Some(1));
    session.group.off.push("b".into());
    assert!(images::image_target(&runtime, &session, consumer, Some("thread")).is_err());
    Ok(())
}
