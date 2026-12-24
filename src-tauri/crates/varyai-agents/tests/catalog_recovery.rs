//! Isolated process: only synthetic files, in-memory stores and ephemeral HTTP listeners.
use serde_json::{json, Value};
use std::{
    env, fs,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use varyai_backend::{
    database::Database,
    provider::Provider,
    proxy::{intent::Runtime, server::ProxyServer, ProxyConfig},
    services::{intent_routing::menu, proxy::ProxyService},
};
#[tokio::test]
async fn catalog_recovery_preserves_only_owned_admissions() -> Result<(), Box<dyn std::error::Error>>
{
    let home = tempfile::tempdir()?;
    for k in [
        "HOME",
        "USERPROFILE",
        "CC_SWITCH_TEST_HOME",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "LOCALAPPDATA",
        "T3CODE_HOME",
        "HERMES_HOME",
        "KIMI_CODE_HOME",
        "QWEN_HOME",
        "PI_CODING_AGENT_DIR",
    ] {
        env::set_var(k, home.path());
    }
    varyai_agents::ensure_installed();
    varyai_backend::settings::reload_settings()?;
    let db = Arc::new(Database::memory()?);
    let mut cfg = db.get_proxy_config().await?;
    cfg.listen_port = 0;
    db.update_proxy_config(cfg).await?;
    let service = ProxyService::new(db.clone());
    let info = service.start().await?;
    service.drain_catalog_sync().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let count = Arc::new(AtomicUsize::new(0));
    let calls = count.clone();
    let upstream = tokio::spawn(async move {
        use tokio::io::{AsyncBufReadExt, BufReader};
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut reader = BufReader::new(&mut stream);
            let mut line = String::new();
            let mut length = 0;
            loop {
                line.clear();
                if reader.read_line(&mut line).await.unwrap_or_default() == 0 || line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse::<usize>().unwrap_or_default();
                }
            }
            assert!((1..=32768).contains(&length));
            let mut body = vec![0; length];
            reader.read_exact(&mut body).await.unwrap();
            let input: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(input["input"], "hello");
            assert_eq!(input["model"], "test-model");
            calls.fetch_add(1, Ordering::SeqCst);
            let body = json!({
                "id":"resp_1", "object":"response", "status":"completed", "model":"test-model",
                "output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"ok"}]}],
                "usage":{"input_tokens":2,"output_tokens":1}
            }).to_string();
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len(),
            );
            stream.write_all(reply.as_bytes()).await.unwrap();
        }
    });
    let config = format!(
        "model='test-model'\nmodel_provider='fixture'\n[model_providers.fixture]\nbase_url='http://{addr}/v1'\nwire_api='responses'"
    );
    let provider = Provider::with_id(
        "fixture".into(),
        "Test".into(),
        json!({
            "apiFormat":"openai_responses", "auth":{"OPENAI_API_KEY":"synthetic-only"},
            "config":config, "modelCatalog":{"models":[{"model":"test-model"}]}
        }),
        None,
    );
    let menu = menu::prepare(
        service.codex_oauth_manager.clone(),
        vec![provider],
        vec![],
        None,
    )
    .await?;
    let app = "t3code";
    let origin = format!("http://127.0.0.1:{}", info.port);
    let selected = menu.default_model.as_deref().ok_or("model")?;
    let receipt = service
        .agent_connections
        .build(app, &menu, &origin, selected)?;
    assert!(receipt
        .files
        .iter()
        .all(|f| f.path.starts_with(home.path())));
    service.agent_connections.install(receipt.clone())?;
    service
        .intent_runtime
        .set_global(menu.clone(), db.routing_generation())?;
    service.intent_runtime.connections.install(&receipt)?;
    let settings = receipt
        .files
        .iter()
        .find(|x| x.path.ends_with("settings.json"))
        .ok_or("settings")?
        .path
        .clone();
    let config = receipt
        .files
        .iter()
        .find(|x| x.path.ends_with("config.toml"))
        .ok_or("config")?
        .path
        .clone();
    let original = fs::read(&config)?;
    let settings_bytes = fs::read(&settings)?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(5))
        .build()?;
    let wire = receipt
        .visible_models
        .as_ref()
        .and_then(|v| v.first())
        .ok_or("wire")?;
    let probe = |port: u16| {
        client
            .post(format!(
                "http://127.0.0.1:{port}/connections/t3code/v1/responses"
            ))
            .bearer_auth(&receipt.token)
            .json(&json!({"model":wire,"input":"hello"}))
            .send()
    };
    let unavailable = probe(info.port).await?;
    assert_eq!(unavailable.status(), 503);
    assert_eq!(
        unavailable.json::<Value>().await?["error"]["code"],
        "dlp_unavailable"
    );
    varyai_backend::proxy::security::runtime::ensure_security_runtime_for_test();
    assert_eq!(probe(info.port).await?.status(), 200);
    // An explicit proxy that always returns an empty 503 must not see the
    // local request once the driver uses the projected exception list.
    let proxy = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let proxy_url = format!("http://{}", proxy.local_addr()?);
    let intercepted = Arc::new(AtomicUsize::new(0));
    let hits = intercepted.clone();
    let trap = tokio::spawn(async move {
        while let Ok((mut stream, _)) = proxy.accept().await {
            let mut bytes = [0; 4096];
            let _ = stream.read(&mut bytes).await;
            hits.fetch_add(1, Ordering::SeqCst);
            let _ = stream.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
        }
    });
    let driver: Value = serde_json::from_slice(&settings_bytes)?;
    let rows = driver["providerInstances"]["varyai"]["environment"]
        .as_array()
        .ok_or("environment")?;
    let models = format!("{origin}/connections/t3code/v1/models");
    let via = |excluded| -> Result<_, reqwest::Error> {
        reqwest::Client::builder()
            .no_proxy()
            .proxy(reqwest::Proxy::http(&proxy_url)?.no_proxy(excluded))
            .timeout(std::time::Duration::from_secs(5))
            .build()
    };
    assert_eq!(via(None)?.get(&models).send().await?.status(), 503);
    for key in ["NO_PROXY", "no_proxy"] {
        let value = rows
            .iter()
            .find(|v| v["name"] == key)
            .and_then(|v| v["value"].as_str())
            .ok_or("missing exclusion list")?;
        let bypass = reqwest::NoProxy::from_string(value);
        assert_eq!(
            via(bypass)?
                .get(&models)
                .bearer_auth(&receipt.token)
                .send()
                .await?
                .status(),
            200
        );
    }
    assert_eq!(intercepted.load(Ordering::SeqCst), 1);
    trap.abort();
    // A client rewriting settings must not invalidate the independently stored key.
    fs::write(&settings, b"{")?;
    service.sync_shared_agent_catalog(app).await;
    assert!(
        service.intent_runtime.connections.active(app),
        "transient failure revoked T3"
    );
    assert!(service.intent_runtime.connections.catalog_pending(app));
    assert!(fs::read(&config)? == original);
    let reply = probe(info.port).await?;
    assert_eq!(reply.status(), 200);
    assert_eq!(
        reply.json::<Value>().await?["output"][0]["content"][0]["text"],
        "ok"
    );
    assert_eq!(count.load(Ordering::SeqCst), 2);
    fs::write(&settings, &settings_bytes)?;
    service.drain_catalog_sync().await;
    assert!(!service.intent_runtime.connections.catalog_pending(app));
    assert_eq!(probe(info.port).await?.status(), 200);
    assert!(service
        .agent_connections
        .load(app)?
        .is_some_and(|r| r.token == receipt.token));
    // No catalog may be used during publication failure. Distinguish this from
    // a failed gateway key lookup and from a missing security runtime.
    let runtime = Arc::new(Runtime::default());
    runtime.connections.install(&receipt)?;
    runtime.invalidate_global();
    let other = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        db.clone(),
        None,
    )
    .with_intent_runtime(runtime.clone());
    let other_info = other.start().await?;
    let stale = probe(other_info.port).await?;
    assert_eq!(stale.status(), 503);
    assert_eq!(
        stale.json::<Value>().await?["error"]["code"],
        "routing_catalog_stale"
    );
    assert_eq!(count.load(Ordering::SeqCst), 3);
    assert!(runtime.connections.active(app));
    runtime.set_global(menu.clone(), db.routing_generation())?;
    assert_eq!(probe(other_info.port).await?.status(), 200);
    other.stop().await?;
    // The same failure policy applies to the full native receipt inventory.
    let mut installed = Vec::new();
    for &id in varyai_backend::services::agent_connections::APPS {
        if id == "codex" || (id == "claude-desktop" && !cfg!(any(windows, target_os = "macos"))) {
            continue;
        }
        if id != app {
            let r = service
                .agent_connections
                .build(id, &menu, &origin, selected)?;
            assert!(
                r.files.iter().all(|f| f.path.starts_with(home.path())),
                "{id} not isolated"
            );
            service.agent_connections.install(r.clone())?;
            service.intent_runtime.connections.install(&r)?;
        }
        installed.push((
            id,
            service
                .agent_connections
                .load(id)?
                .ok_or("missing receipt")?,
        ));
    }
    for (id, receipt) in &installed {
        let scope = match *id {
            "claude" => "/env",
            "gemini" => "",
            "openclaw" => "/env/vars",
            _ => continue,
        };
        for key in ["NO_PROXY", "no_proxy"] {
            let name = format!("{scope}/{key}");
            assert!(
                receipt.files.iter().any(|f| f
                    .installed
                    .pointer(&name)
                    .and_then(Value::as_str)
                    .is_some_and(|v| {
                        ["127.0.0.1", "localhost", "::1"]
                            .iter()
                            .all(|host| v.split(',').any(|h| h == *host))
                    })),
                "{id} missing {key}"
            );
        }
    }
    // Exercise the actual format-specific receipt and delivery worker, not a
    // synthetic registration copied from another adapter. Simulate a partial
    // multibyte write, then restore the file without triggering a new edit.
    for (id, receipt) in &installed {
        let file = receipt
            .files
            .iter()
            .find(|file| file.path.is_file())
            .ok_or("no projected file")?;
        let saved = fs::read(&file.path)?;
        fs::write(&file.path, [0xf0, 0x9f])?;
        service.sync_shared_agent_catalog(id).await;
        assert!(
            service.intent_runtime.connections.active(id),
            "{id} lost admission while a client file was unreadable"
        );
        assert!(
            service.intent_runtime.connections.catalog_pending(id),
            "{id} needs a retry"
        );
        assert!(
            fs::read(&file.path)? == [0xf0, 0x9f],
            "{id} overwrote partial client content"
        );
        fs::write(&file.path, saved)?;
    }
    service.drain_catalog_sync().await;
    for (id, _) in &installed {
        assert!(
            !service.intent_runtime.connections.catalog_pending(id),
            "{id} failed to recover without a new edit"
        );
    }
    let mut empty = menu.clone();
    empty.models.clear();
    empty.groups.clear();
    empty.default_model = None;
    service
        .intent_runtime
        .set_global(empty, db.routing_generation())?;
    for (id, _) in &installed {
        service.sync_shared_agent_catalog(id).await;
        assert!(
            service.intent_runtime.connections.active(id),
            "{id} empty catalog revoked key"
        );
    }
    service
        .intent_runtime
        .set_global(menu.clone(), db.routing_generation())?;
    service.drain_catalog_sync().await;
    for (id, r) in &installed {
        assert!(
            service
                .agent_connections
                .load(id)?
                .is_some_and(|current| current.token == r.token),
            "{id} rotated key"
        );
        assert!(
            !service.intent_runtime.connections.catalog_pending(id),
            "{id} did not recover"
        );
        let url = format!("{origin}/connections/{id}/v1/models");
        assert_eq!(
            client
                .get(&url)
                .bearer_auth(&r.token)
                .send()
                .await?
                .status(),
            200,
            "{id}"
        );
        assert_eq!(
            client
                .get(&url)
                .bearer_auth("wrong-synthetic-token")
                .send()
                .await?
                .status(),
            401,
            "{id}"
        );
    }
    // Revoke while a retry is queued, even if removal of the receipt is delayed.
    fs::write(&settings, b"{")?;
    service.sync_shared_agent_catalog(app).await;
    service
        .intent_runtime
        .connections
        .revoke(app, "agent_disconnected");
    fs::write(&settings, &settings_bytes)?;
    service.drain_catalog_sync().await;
    service.sync_shared_agent_catalog(app).await;
    assert_eq!(probe(info.port).await?.status(), 401);
    for (id, _) in &installed {
        let path = service.agent_connections.path(id)?;
        let bytes = fs::read(&path)?;
        fs::write(&path, b"{")?;
        service.sync_shared_agent_catalog(id).await;
        assert!(
            !service.intent_runtime.connections.active(id),
            "{id} malformed receipt still authorized"
        );
        fs::write(&path, bytes)?;
    }
    service.stop().await?;
    upstream.abort();
    Ok(())
}
