use super::*;
use crate::{
    database::Database,
    proxy::{
        gateway::{KeyPolicy, Period},
        server::ProxyServer,
        ProxyConfig,
    },
    services::intent_routing::menu::direct_id,
};
use axum::{routing::post, Json, Router};

const MODEL: &str = "synthetic-model";
const FIRST: &str = "synthetic-first";
const SECOND: &str = "synthetic-second";
const THREAD: &str = "synthetic-scheduled-thread";
const SAVED_THREAD: &str = "synthetic-saved-thread";

#[tokio::test]
#[serial_test::serial]
async fn legacy_codex_recovers_the_bound_supplier_after_restart(
) -> Result<(), Box<dyn std::error::Error>> {
    let _security = global_tests::RoutingOnlySecurity::install();
    let root = tempfile::tempdir()?;
    let upstream = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = upstream.local_addr()?;
    let task = tokio::spawn(async move {
        axum::serve(upstream, Router::new().route("/:supplier/responses", post(
            |axum::extract::Path(supplier): axum::extract::Path<String>, Json(body): Json<Value>| async move {
                Json(json!({"id":"synthetic-reply","object":"response","status":"completed","model":body["model"],
                    "output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Synthetic reply"}]}],"usage":{"input_tokens":7,"output_tokens":2},"supplier":supplier,
                    "fixture_input":body["input"],"fixture_effort":body["reasoning"]}))
            },
        ))).await
    });
    let fixture = global_tests::menu(&format!("http://{address}/{FIRST}/responses"));
    let mut menu = fixture.clone();
    menu.groups.clear();
    let mut mapping = std::collections::BTreeMap::new();
    for supplier in [FIRST, SECOND] {
        let mut session = fixture
            .groups
            .values()
            .next()
            .ok_or("fixture missing")?
            .as_ref()
            .clone();
        session.group.id = direct_id(supplier, MODEL);
        session.group.enabled = false;
        session.group.levels.clear();
        session.group.default_member_id = "direct".into();
        session.group.members[0].id = "direct".into();
        session.group.members[0].provider_id = supplier.into();
        session.group.members[0].model_id = MODEL.into();
        session.targets[0].provider_id = supplier.into();
        session.targets[0].model = MODEL.into();
        session.targets[0].url = format!("http://{address}/{supplier}/responses").parse()?;
        session.bindings = Arc::default();
        let alias = format!("vary-provider/{}", session.group.id);
        mapping.insert(format!("{supplier}/{MODEL}"), alias.clone());
        menu.groups.insert(alias, Arc::new(session));
    }
    let first = format!("{FIRST}/{MODEL}");
    let second = format!("{SECOND}/{MODEL}");
    let config_path = root.path().join("config.toml");
    let mut config = toml_edit::DocumentMut::new();
    config["sqlite_home"] = toml_edit::value(root.path().to_string_lossy().as_ref());
    std::fs::write(&config_path, config.to_string())?;
    let thread_db = root
        .path()
        .join(crate::codex_state_db::CODEX_STATE_DB_FILENAME);
    {
        let db = rusqlite::Connection::open(&thread_db)?;
        db.execute(
            "CREATE TABLE threads (id TEXT PRIMARY KEY, model_provider TEXT, model TEXT)",
            [],
        )?;
        for (id, provider, selector) in [
            (SAVED_THREAD, "varyai", first.as_str()),
            ("synthetic-native-thread", "openai", first.as_str()),
            ("synthetic-bare-thread", "varyai", MODEL),
            (
                "synthetic-removed-thread",
                "varyai",
                "removed-supplier/synthetic-model",
            ),
        ] {
            db.execute(
                "INSERT INTO threads VALUES (?1, ?2, ?3)",
                [id, provider, selector],
            )?;
        }
    }
    let db = Arc::new(Database::memory()?);
    let start = || async {
        let runtime = Arc::new(Runtime::default());
        runtime.native.set_codex_config_path(&config_path);
        runtime
            .prepare_continuations(root.path().join("continuations.json"))
            .await;
        let selected = Arc::new(menu.clone());
        runtime.set_menu(selected.clone())?;
        runtime
            .native
            .publish_menu(selected, json!({"models":[]}), mapping.clone())?;
        let server = ProxyServer::new(
            ProxyConfig {
                listen_port: 0,
                ..Default::default()
            },
            db.clone(),
            None,
        )
        .with_intent_runtime(runtime);
        let info = server.start().await?;
        Ok::<_, Box<dyn std::error::Error>>((server, info.port))
    };
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()?;
    let body_for = |model: &str| json!({"model":model,"input":"Synthetic scheduled request","reasoning":{"effort":"low"}});
    let send = |port: u16, model: &str, thread: Option<&str>, policy_probe: bool| {
        let mut request = client
            .post(format!("http://127.0.0.1:{port}/intent/v1/responses"))
            .bearer_auth(&menu.token)
            .json(&body_for(model));
        if let Some(thread) = thread {
            request = request.header("thread-id", thread);
        }
        if policy_probe {
            request = request.header("x-session-id", "synthetic-conflicting-session");
        }
        request.send()
    };
    let (server, port) = start().await?;
    let initial = send(port, &first, Some(THREAD), false).await?;
    let initial_status = initial.status();
    let initial: Value = initial.json().await?;
    assert_eq!(
        initial_status,
        StatusCode::OK,
        "{}",
        initial["error"]["code"]
    );
    assert_eq!(initial["supplier"], FIRST);
    assert_eq!(
        send(port, MODEL, Some("synthetic-other-session"), false)
            .await?
            .status(),
        StatusCode::NOT_FOUND
    );
    server.stop().await?;

    let (server, port) = start().await?;
    let restored = send(port, MODEL, Some(THREAD), false).await?;
    assert_eq!(restored.status(), StatusCode::OK);
    let restored: Value = restored.json().await?;
    assert_eq!(restored["model"], MODEL);
    assert_eq!(restored["supplier"], FIRST);
    assert_eq!(restored["fixture_input"], body_for(MODEL)["input"]);
    assert_eq!(restored["fixture_effort"], body_for(MODEL)["reasoning"]);
    let compact = client
        .post(format!(
            "http://127.0.0.1:{port}/intent/v1/responses/compact"
        ))
        .bearer_auth(&menu.token)
        .header("thread-id", THREAD)
        .json(&json!({"model":MODEL,"input":[{"role":"user","content":"Synthetic history"}]}))
        .send()
        .await?;
    let status = compact.status();
    let compact: Value = compact.json().await?;
    assert_eq!(status, StatusCode::OK, "{}", compact["error"]["code"]);
    assert!(compact["output"][0]["encrypted_content"]
        .as_str()
        .is_some_and(|seal| seal.starts_with("varyai1:")));
    let saved = send(port, MODEL, Some(SAVED_THREAD), false).await?;
    assert_eq!(saved.status(), StatusCode::OK);
    assert_eq!(saved.json::<Value>().await?["supplier"], FIRST);
    for thread in [
        "synthetic-native-thread",
        "synthetic-bare-thread",
        "synthetic-removed-thread",
    ] {
        assert_eq!(
            send(port, MODEL, Some(thread), false).await?.status(),
            StatusCode::NOT_FOUND
        );
    }
    for response in [
        send(port, MODEL, None, false).await?,
        send(port, MODEL, Some(THREAD), true).await?,
    ] {
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
    let allowed = db.create_gateway_key(KeyPolicy {
        name: "Synthetic allowed".into(),
        models: vec![mapping[&first].clone()],
        all_models: false,
        token_limit: None,
        period: Period::Never,
    })?;
    db.bind_gateway_agent("codex", Some(&allowed.key.id))?;
    let restored = send(port, MODEL, Some(THREAD), false).await?;
    assert_eq!(restored.status(), StatusCode::OK);
    assert_eq!(restored.json::<Value>().await?["supplier"], FIRST);
    let forbidden = db.create_gateway_key(KeyPolicy {
        name: "Synthetic forbidden".into(),
        models: vec![mapping[&second].clone()],
        all_models: false,
        token_limit: None,
        period: Period::Never,
    })?;
    db.bind_gateway_agent("codex", Some(&forbidden.key.id))?;
    assert_eq!(
        send(port, MODEL, Some(THREAD), false).await?.status(),
        StatusCode::FORBIDDEN
    );
    let bare_only = db.create_gateway_key(KeyPolicy {
        name: "Synthetic bare selector only".into(),
        models: vec![MODEL.into()],
        all_models: false,
        token_limit: None,
        period: Period::Never,
    })?;
    db.bind_gateway_agent("codex", Some(&bare_only.key.id))?;
    assert_eq!(
        send(port, MODEL, Some(THREAD), false).await?.status(),
        StatusCode::FORBIDDEN
    );
    db.bind_gateway_agent("codex", None)?;
    let explicit = send(port, &second, Some(THREAD), false).await?;
    assert_eq!(explicit.status(), StatusCode::OK);
    assert_eq!(explicit.json::<Value>().await?["supplier"], SECOND);
    assert_eq!(
        send(port, MODEL, Some(THREAD), false).await?.status(),
        StatusCode::NOT_FOUND
    );
    server.stop().await?;
    task.abort();
    Ok(())
}
