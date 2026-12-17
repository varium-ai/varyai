use super::{global_tests, Runtime};
use crate::{
    database::Database,
    proxy::{server::ProxyServer, ProxyConfig},
    services::agent_connections::{Receipt, APPS},
};
use axum::{
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use serde_json::{json, Value};
use std::{future::IntoFuture, sync::Arc, time::Duration};

const TEXT: &str = "data: {\"id\":\"fixture\",\"model\":\"exact-model\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"OK\"},\"finish_reason\":\"stop\"}]}\r\n\r\n";
const USAGE: &str = "data: {\"id\":\"fixture\",\"model\":\"exact-model\",\"choices\":[],\"usage\":{\"prompt_tokens\":11,\"completion_tokens\":5,\"total_tokens\":16}}\r\n\r\n";
const DONE: &str = "data: [DONE]\r\n\r\n";

#[tokio::test]
#[serial_test::serial]
async fn routed_chat_streams_account_for_usage_without_exposing_unrequested_frames(
) -> Result<(), Box<dyn std::error::Error>> {
    let _security = global_tests::RoutingOnlySecurity::install();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let (tx, mut received) = tokio::sync::mpsc::unbounded_channel();
    let upstream = tokio::spawn(axum::serve(listener, Router::new().route(
        "/v1/chat/completions",
        post(move |Json(body): Json<Value>| {
            let tx = tx.clone();
            async move {
                let _ = tx.send(body.clone());
                if body["user"] == "unsupported" && body["stream_options"]["include_usage"] == true {
                    return (StatusCode::BAD_REQUEST, Json(json!({"error":{"code":"unsupported_parameter","param":"stream_options.include_usage"}}))).into_response();
                }
                if body["stream"] != true {
                    return Json(json!({"id":"fixture","model":"exact-model","choices":[]})).into_response();
                }
                let mut bytes = vec![TEXT];
                if body["stream_options"]["include_usage"] == true {
                    bytes.extend([&USAGE[..19], &USAGE[19..USAGE.len() - 1], &USAGE[USAGE.len() - 1..]]);
                }
                bytes.push(DONE);
                Response::builder().header(header::CONTENT_TYPE, "text/event-stream")
                    .header("x-request-id", "synthetic-header")
                    .body(axum::body::Body::from_stream(futures::stream::iter(bytes.into_iter().map(Ok::<_, std::io::Error>))))
                    .unwrap_or_default()
            }
        }),
    )).into_future());
    let runtime = Arc::new(Runtime::default());
    let mut menu = global_tests::menu(&format!("http://{address}/v1/chat/completions"));
    let target =
        &mut Arc::make_mut(menu.groups.values_mut().next().ok_or("missing group")?).targets[0];
    let mut provider =
        crate::provider::Provider::with_id("fixture".into(), "Synthetic".into(), json!({}), None);
    provider.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("openai_chat".into()),
        ..Default::default()
    });
    target.upstream = Some(provider);
    let alias = global_tests::group().alias();
    let agents: Vec<_> = ["openclaw"]
        .into_iter()
        .chain(
            APPS.iter()
                .copied()
                .filter(|app| !matches!(*app, "codex" | "openclaw")),
        )
        .chain(["trae", "trae-intl"])
        .collect();
    for app in &agents {
        runtime.connections.install(&Receipt {
            app: (*app).into(),
            token: format!("synthetic-local-{app}"),
            model: alias.clone(),
            model_map: [(alias.clone(), alias.clone())].into(),
            visible_models: None,
            files: Vec::new(),
            suspended: false,
            applied_at_ms: None,
        })?;
    }
    runtime.set_global(menu, 0)?;
    let db = Arc::new(Database::memory()?);
    db.conn.lock().map_err(|_| "usage database locked")?.execute(
        "INSERT INTO model_pricing(model_id,display_name,input_cost_per_million,output_cost_per_million) VALUES('exact-model','Synthetic model','1','2')", [],
    )?;
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db.clone(),
        None,
    )
    .with_intent_runtime(runtime.clone());
    let endpoint = server.start().await?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()?;
    let send = |app: &str, label: &str, streaming: bool, options: Option<Value>| {
        let mut body = json!({"model":alias,"stream":streaming,"messages":[{"role":"user","content":"Synthetic prompt"}],"user":label,"temperature":0.25});
        if let Some(options) = options {
            body["stream_options"] = options;
        }
        client
            .post(format!(
                "http://127.0.0.1:{}/connections/{app}/v1/chat/completions",
                endpoint.port
            ))
            .bearer_auth(format!("synthetic-local-{app}"))
            .header("x-session-id", format!("synthetic-{app}-{label}"))
            .json(&body)
            .send()
    };
    for &app in &agents {
        let response = send(app, "missing", true, None).await?;
        assert_eq!(response.status(), StatusCode::OK, "{app}");
        assert_eq!(
            response.headers().get("x-request-id"),
            Some(&http::HeaderValue::from_static("synthetic-header")),
            "{app}"
        );
        assert_eq!(response.text().await?, format!("{TEXT}{DONE}"), "{app}");
        let body = received.recv().await.ok_or("fixture request missing")?;
        assert_eq!(body["stream_options"]["include_usage"], true, "{app}");
        assert_eq!(body["temperature"], 0.25);
        assert_eq!(body["model"], "exact-model");
    }
    for (label, streaming, options, returned_usage) in [
        ("explicit", true, Some(json!({"include_usage":true})), true),
        (
            "disabled",
            true,
            Some(json!({"include_usage":false,"other":"synthetic"})),
            false,
        ),
        (
            "malformed",
            true,
            Some(json!({"include_usage":"invalid"})),
            false,
        ),
        (
            "other-option",
            true,
            Some(json!({"other":"synthetic"})),
            false,
        ),
        ("nonstreaming", false, None, false),
        ("unsupported", true, None, false),
    ] {
        let response = send("openclaw", label, streaming, options.clone()).await?;
        assert_eq!(response.status(), StatusCode::OK, "{label}");
        if streaming {
            assert_eq!(
                response.text().await?,
                if returned_usage {
                    format!("{TEXT}{USAGE}{DONE}")
                } else {
                    format!("{TEXT}{DONE}")
                },
                "{label}"
            );
        }
        let body = received.recv().await.ok_or("fixture request missing")?;
        match label {
            "unsupported" => {
                assert_eq!(body["stream_options"]["include_usage"], true);
                let retry = received.recv().await.ok_or("fixture retry missing")?;
                assert!(retry.get("stream_options").is_none());
            }
            "other-option" => assert_eq!(
                body["stream_options"],
                json!({"include_usage":true,"other":"synthetic"})
            ),
            _ => assert_eq!(body.get("stream_options"), options.as_ref()),
        }
    }
    for &app in &agents {
        let parent = format!("synthetic-{app}-auxiliary");
        let response = client.post(format!("http://127.0.0.1:{}/connections/{app}/v1/chat/completions",endpoint.port))
            .bearer_auth(format!("synthetic-local-{app}"))
            .header("x-session-id", &parent)
            .header("x-openai-subagent", "thread_title")
            .json(&json!({"model":alias,"stream":true,"messages":[{"role":"user","content":"Synthetic auxiliary request"}]}))
            .send().await?;
        assert_eq!(response.status(), StatusCode::OK, "{app}");
        assert_eq!(response.text().await?, format!("{TEXT}{DONE}"), "{app}");
        let body = received
            .recv()
            .await
            .ok_or("fixture auxiliary request missing")?;
        assert_eq!(body["stream_options"]["include_usage"], true);
    }
    for app in ["claude", "claude-desktop"] {
        let response = client.post(format!("http://127.0.0.1:{}/connections/{app}/v1/chat/completions",endpoint.port))
            .bearer_auth(format!("synthetic-local-{app}"))
            .header("x-session-id",format!("synthetic-{app}-child"))
            .header("x-claude-code-agent-id","synthetic-child")
            .json(&json!({"model":alias,"stream":true,"messages":[{"role":"user","content":"Synthetic child request"}]}))
            .send().await?;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.text().await?, format!("{TEXT}{DONE}"));
        received.recv().await.ok_or("fixture child missing")?;
    }
    let expected = agents.len() * 2 + 4;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let count = db.conn.lock().map_err(|_| "usage database locked")?.query_row(
                "SELECT COUNT(*) FROM proxy_request_logs WHERE total_cost_usd='0.000021' AND input_tokens=11 AND output_tokens=5 AND status_code=200 AND session_id LIKE 'history v1:%'", [], |r| r.get::<_, usize>(0),
            )?;
            if count >= expected { break Ok::<_, Box<dyn std::error::Error>>(()); }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }).await??;
    {
        let conn = db.conn.lock().map_err(|_| "usage database locked")?;
        for app in &agents {
            let kind:String=conn.query_row("SELECT s.kind FROM usage_request_scopes s JOIN proxy_request_logs l ON l.request_id=s.request_id AND l.app_type=s.app_type WHERE l.app_type=?1 AND l.session_id=?2",rusqlite::params![app,format!("history v1:{}",runtime.traces.history_match_key(app,&format!("synthetic-{app}-auxiliary")))],|r|r.get(0))?;
            assert_eq!(kind, "auxiliary", "{app}");
        }
        for app in ["claude", "claude-desktop"] {
            let (kind,child):(String,String)=conn.query_row("SELECT s.kind,s.subagent_id FROM usage_request_scopes s JOIN proxy_request_logs l ON l.request_id=s.request_id AND l.app_type=s.app_type WHERE l.app_type=?1 AND l.session_id=?2",rusqlite::params![app,format!("history v1:{}",runtime.traces.history_match_key(app,&format!("synthetic-{app}-child")))],|r|Ok((r.get(0)?,r.get(1)?)))?;
            assert_eq!(
                (kind.as_str(), child.as_str()),
                ("subagent", "synthetic-child")
            );
        }
    }
    let rows = runtime.traces.history_observations()?;
    let history_key = runtime
        .traces
        .history_match_key("openclaw", "synthetic-openclaw-missing");
    assert!(rows.iter().any(|row| row.key == history_key));
    let ledger_cost: String = db
        .conn
        .lock()
        .map_err(|_| "usage database locked")?
        .query_row(
        "SELECT total_cost_usd FROM proxy_request_logs WHERE app_type='openclaw' AND session_id=?1",
        [format!("history v1:{history_key}")],
        |r| r.get(0),
    )?;
    assert_eq!(ledger_cost, "0.000021");
    server
        .apply_runtime_config(&ProxyConfig {
            enable_logging: false,
            ..Default::default()
        })
        .await;
    let response = send("openclaw", "logging-disabled", true, None).await?;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.text().await?, format!("{TEXT}{DONE}"));
    let body = received.recv().await.ok_or("fixture request missing")?;
    assert!(body.get("stream_options").is_none());
    server.stop().await?;
    upstream.abort();
    Ok(())
}

#[test]
fn injected_options_preserve_raw_fields_and_retry_only_explicit_rejections() {
    use super::chat_usage::RequestOption;

    let payload = br#"{"stream":true,"stream_options":{"other":123456789012345678901},"temperature":0.1234567890123456789}"#;
    let (updated, option) = RequestOption::insert(payload).expect("usage option");
    let updated = std::str::from_utf8(&updated).expect("JSON bytes");
    assert!(updated.contains("123456789012345678901"));
    assert!(updated.contains("0.1234567890123456789"));
    let rejected =
        br#"{"error":{"code":"unsupported_parameter","param":"stream_options.include_usage"}}"#;
    assert_eq!(
        option.retry(updated.as_bytes(), 422, rejected).as_deref(),
        Some(payload.as_slice())
    );
    assert!(option.retry(updated.as_bytes(), 500, rejected).is_none());
    assert!(option
        .retry(updated.as_bytes(), 400, b"stream_options")
        .is_none());
    assert!(RequestOption::insert(br#"{"stream":true,"stream_options":[]}"#).is_none());
}

#[test]
fn usage_filter_preserves_non_usage_frames_and_bypasses_oversized_input() {
    use super::chat_usage::ClientStream;
    use bytes::Bytes;

    let meta = "event: fixture\nid: 42\ndata: {\"choices\":[],\"usage\":{}}\n\n";
    let mixed = "data: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}],\"usage\":{}}\n\n";
    let invalid = "data: {invalid}\n\n";
    let input = format!("{meta}{TEXT}{USAGE}{mixed}{invalid}{DONE}");
    let mut filter = ClientStream::default();
    let output: Vec<_> = input
        .as_bytes()
        .chunks(3)
        .flat_map(|chunk| filter.push(Bytes::copy_from_slice(chunk)))
        .flatten()
        .collect();
    assert_eq!(
        output,
        format!("{meta}{TEXT}{mixed}{invalid}{DONE}").into_bytes()
    );
    assert!(filter.finish().is_none());

    let large = Bytes::from(vec![b'x'; 1024 * 1024 + 1]);
    let output = filter.push(large.clone());
    assert_eq!(output.concat(), large);
    assert_eq!(
        filter.push(Bytes::from_static(USAGE.as_bytes())).concat(),
        USAGE.as_bytes()
    );
}
