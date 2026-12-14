//! Synthetic native Gemini proposals; no file or network tool is executed.
use super::{channel::*, mount, parsers::PROTOCOL_GEMINI};
use crate::services::tool_risk::{
    adapters::{adapt_observation, SemanticCoverage},
    response_parser::ResponseProcessor,
    runtime::{get_tool_risk_runtime, set_tool_risk_runtime_for_test, ToolRiskRuntime},
    service, worker,
};
use bytes::Bytes;
use futures::StreamExt;
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};

fn declaration(name: &str) -> Value {
    let (properties, required) = match name {
        "replace" => (
            json!({"file_path":{"type":"string"},"instruction":{"type":"string"},
                "old_string":{"type":"string"},"new_string":{"type":"string"}}),
            json!(["file_path", "instruction", "old_string", "new_string"]),
        ),
        "web_fetch" => (json!({"prompt":{"type":"string"}}), json!(["prompt"])),
        _ => (json!({"file_path":{"type":"string"}}), json!(["file_path"])),
    };
    json!({"name":name,"parameters":{"type":"object","properties":properties,"required":required}})
}

fn catalog(name: &str) -> Value {
    json!({"tools":[{"functionDeclarations":[declaration(name)]}]})
}

#[cfg(target_os = "macos")]
#[tokio::test]
#[serial_test::serial]
#[ignore = "requires explicit Gemini JS and Node paths; denied tools and loopback only"]
async fn isolated_gemini_native_replace_fetch_proposals_are_recorded() {
    use axum::{routing::post, Json, Router};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let cli = std::env::var("VARYAI_GEMINI_NATIVE_CLI").expect("explicit Gemini JS entry");
    let node = std::env::var("VARYAI_GEMINI_NATIVE_NODE").expect("explicit Node executable");
    let _restore = Restore((*get_tool_risk_runtime()).clone());
    let db = Arc::new(crate::database::Database::memory().unwrap());
    service::update_settings(
        &db,
        &crate::database::ToolRiskSettings {
            enabled: true,
            policy_version: 0,
        },
    )
    .unwrap();
    let (_, mut receiver) = test_channel().await;
    let proposed = Arc::new(AtomicUsize::new(0));
    let denied = Arc::new(AtomicUsize::new(0));
    let selected = Arc::new(std::sync::Mutex::new((String::new(), Value::Null)));
    let count = proposed.clone();
    let refusals = denied.clone();
    let selection = selected.clone();
    let upstream = Router::new().route("/v1beta/models/:model", post(move |Json(body): Json<Value>| {
        let count = count.clone(); let refusals = refusals.clone(); let selection = selection.clone();
        async move {
            let (name, args) = selection.lock().unwrap().clone();
            let returned = body["contents"].as_array().into_iter().flatten()
                .flat_map(|content| content["parts"].as_array().into_iter().flatten())
                .any(|part| part.get("functionResponse").is_some());
            let reply = if returned {
                refusals.fetch_add(1, Ordering::SeqCst);
                json!({"candidates":[{"index":0,"content":{"role":"model","parts":[{"text":"NATIVE_GEMINI_FIXTURE_DONE"}]},"finishReason":"STOP"}]})
            } else {
                let definitions = mount::collect_tool_schemas(&body, "gemini");
                assert!(definitions.iter().any(|definition| definition.name == name), "actual native schema was not registered");
                count.fetch_add(1, Ordering::SeqCst);
                json!({"candidates":[{"index":0,"content":{"role":"model","parts":[{"functionCall":{"name":name,"args":args}}]},"finishReason":"STOP"}]})
            };
            let bytes = Bytes::from(format!("data: {reply}\n\n"));
            let metadata = mount::metadata(PROTOCOL_GEMINI, "gemini", Transport::Sse,
                OutputQuality::Native, mount::collect_tool_schemas(&body, "gemini"))
                .with_session(Some("synthetic-native-gemini-session".into()));
            let stream = mount::observe_stream(futures::stream::iter(vec![Ok::<_, std::io::Error>(bytes)]), metadata);
            axum::response::Response::builder().header("content-type", "text/event-stream")
                .body(axum::body::Body::from_stream(stream)).unwrap()
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, upstream).await.unwrap();
    });
    let directory = tempfile::tempdir().unwrap();
    let settings = directory.path().join(".gemini");
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(settings.join("settings.json"), json!({"tools":{"core":["replace","web_fetch","read_file"]},"security":{"auth":{"selectedType":"gemini-api-key"}},"privacy":{"usageStatisticsEnabled":false},"telemetry":{"enabled":false},"general":{"enableAutoUpdate":false}}).to_string()).unwrap();
    let policy = directory.path().join("deny.toml");
    std::fs::write(
        &policy,
        "[[rule]]\ntoolName = \"*\"\ndecision = \"deny\"\npriority = 999\n",
    )
    .unwrap();
    let package = std::path::Path::new(&cli)
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let node_dir = std::path::Path::new(&node).parent().unwrap();
    let real_home = dirs::home_dir().unwrap();
    let profile = format!("(version 1)(allow default)(deny network*)(allow network* (remote ip \"localhost:*\") (local ip \"localhost:*\"))(deny file-read-data (subpath {:?}))(allow file-read-data (subpath {:?}))(allow file-read-data (subpath {:?}))(deny process-fork)(deny process-exec)(allow process-exec (literal {:?}))", real_home,node_dir,package,node);
    for (name, args, operation) in [
        (
            "replace",
            json!({"file_path":directory.path().join("synthetic.txt"),"instruction":"Update synthetic text","old_string":"old","new_string":"new"}),
            "file_write",
        ),
        (
            "web_fetch",
            json!({"prompt":"Summarize https://example.invalid/synthetic"}),
            "network_request",
        ),
        (
            "read_file",
            json!({"file_path":directory.path().join("synthetic.txt")}),
            "file_read",
        ),
    ] {
        *selected.lock().unwrap() = (name.into(), args);
        let stderr = std::fs::File::create(
            std::env::temp_dir().join("varyai-gemini-native-fixture-stderr.log"),
        )
        .unwrap();
        let output = tokio::time::timeout(
            Duration::from_secs(45),
            tokio::process::Command::new("/usr/bin/sandbox-exec")
                .args([
                    "-p",
                    &profile,
                    &node,
                    &cli,
                    "--skip-trust",
                    "--approval-mode",
                    "default",
                    "--admin-policy",
                ])
                .arg(&policy)
                .args([
                    "--output-format",
                    "json",
                    "--model",
                    "gemini-fixture",
                    "-p",
                    "Synthetic QA: request a tool proposal then report its denial.",
                ])
                .current_dir(directory.path())
                .env_clear()
                .env("HOME", directory.path())
                .env("TMPDIR", directory.path())
                .env("PATH", "/usr/bin:/bin")
                .env("GEMINI_CLI_NO_RELAUNCH", "1")
                .env("GEMINI_API_KEY", "synthetic-gemini-key")
                .env("GOOGLE_GEMINI_BASE_URL", format!("http://{address}"))
                .env("CI", "true")
                .env("NO_COLOR", "1")
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::from(stderr))
                .kill_on_drop(true)
                .output(),
        )
        .await
        .unwrap_or_else(|_| {
            panic!(
                "native Gemini deadline: proposals={} responses={}",
                proposed.load(Ordering::SeqCst),
                denied.load(Ordering::SeqCst)
            )
        })
        .unwrap();
        if !output.status.success() {
            std::fs::write(
                std::env::temp_dir().join("varyai-gemini-native-fixture-stderr.log"),
                &output.stderr,
            )
            .unwrap();
        }
        assert!(
            output.status.success(),
            "isolated Gemini process failed; synthetic stderr retained in temp log"
        );
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("NATIVE_GEMINI_FIXTURE_DONE"),
            "native fixture completion missing"
        );
        let mut parser = ResponseProcessor::default();
        let mut observations = Vec::new();
        while let Ok(Some(piece)) =
            tokio::time::timeout(Duration::from_millis(30), receiver.recv()).await
        {
            observations.extend(parser.ingest(&piece));
        }
        observations.extend(parser.sweep());
        let observation = observations
            .iter()
            .find(|observation| observation.tool.name == name)
            .expect("native proposal missing");
        let event = worker::project_event(observation).expect("native event projection missing");
        assert_eq!(event.operation_category.as_deref(), Some(operation));
        crate::tool_risk_events::take_test_notify_count();
        worker::flush_for_test(&db, vec![event]).await;
        assert_eq!(crate::tool_risk_events::take_test_notify_count(), 1);
        println!("native_gemini tool={name} proposal=true persisted=true notified=true");
    }
    assert_eq!(proposed.load(Ordering::SeqCst), 3);
    assert_eq!(denied.load(Ordering::SeqCst), 3);
    assert_eq!(db.get_tool_risk_events(100, 0).unwrap().len(), 3);
    task.abort();
}

struct Restore(ToolRiskRuntime);
impl Drop for Restore {
    fn drop(&mut self) {
        set_tool_risk_runtime_for_test(self.0.clone());
    }
}

async fn observe(
    receiver: &mut ObservationReceiver,
    body: &Value,
    name: &str,
    args: Value,
    transport: Transport,
) -> Vec<super::types::ToolObservation> {
    let reply = json!({"candidates":[{"index":0,"finishReason":"STOP","content":{
        "role":"model","parts":[{"functionCall":{"name":name,"args":args}}]
    }}],"future_response":{"preserve":true}});
    let bytes = Bytes::from(if transport == Transport::Sse {
        format!("data: {reply}\n\n")
    } else {
        reply.to_string()
    });
    let original = bytes.clone();
    let metadata = mount::metadata(
        PROTOCOL_GEMINI,
        "gemini",
        transport,
        OutputQuality::Native,
        mount::collect_tool_schemas(body, "gemini"),
    )
    .with_session(Some("synthetic-gemini-session".into()));
    if transport == Transport::Sse {
        let output = mount::observe_stream(
            futures::stream::iter(vec![Ok::<_, std::io::Error>(bytes)]),
            metadata,
        );
        futures::pin_mut!(output);
        let delivered = output.next().await.unwrap().unwrap();
        assert_eq!(delivered, original);
        assert_eq!(delivered.as_ptr(), original.as_ptr());
        assert!(output.next().await.is_none());
    } else {
        mount::observe_non_streaming(&bytes, metadata);
        assert_eq!(bytes, original);
    }
    let mut parser = ResponseProcessor::default();
    let mut observations = Vec::new();
    while let Ok(Some(piece)) =
        tokio::time::timeout(Duration::from_millis(10), receiver.recv()).await
    {
        observations.extend(parser.ingest(&piece));
    }
    observations.extend(parser.sweep());
    observations
}

#[test]
fn gemini_native_declarations_register_replace_and_prompt_fetch() {
    for name in ["replace", "web_fetch", "read_file", "write_file"] {
        let body = catalog(name);
        let before = body.clone();
        assert_eq!(
            mount::collect_tool_schemas(&body, "gemini").len(),
            1,
            "{name}"
        );
        assert_eq!(body, before);
        for malformed in ["missing", "wrong_type", "namespace", "duplicate"] {
            let mut tool = declaration(name);
            let field = if name == "web_fetch" {
                "prompt"
            } else {
                "file_path"
            };
            match malformed {
                "missing" => tool["parameters"]["required"] = json!([]),
                "wrong_type" => tool["parameters"]["properties"][field]["type"] = json!("number"),
                "namespace" => tool["namespace"] = json!("extension"),
                _ => (),
            }
            let declarations = if malformed == "duplicate" {
                vec![tool.clone(), tool]
            } else {
                vec![tool]
            };
            assert!(
                mount::collect_tool_schemas(
                    &json!({"tools":[{"functionDeclarations":declarations}]}),
                    "gemini"
                )
                .is_empty(),
                "{name} {malformed}"
            );
        }
    }
    for name in ["replace", "web_fetch"] {
        let mut tool = declaration(name);
        tool["parametersJsonSchema"] = tool["parameters"].take();
        tool.as_object_mut().unwrap().remove("parameters");
        assert_eq!(
            mount::collect_tool_schemas(
                &json!({"tools":[{"functionDeclarations":[tool]}]}),
                "gemini"
            )
            .len(),
            1
        );
    }
    let legacy = json!({"tools":[{"functionDeclarations":[{"name":"web_fetch","parameters":{
        "type":"object","properties":{"url":{"type":"string"}},"required":["url"]
    }}]}]});
    assert_eq!(mount::collect_tool_schemas(&legacy, "gemini").len(), 1);
}

#[tokio::test]
#[serial_test::serial]
async fn gemini_native_edit_fetch_proposals_reach_policy_storage_and_notifications() {
    let _restore = Restore((*get_tool_risk_runtime()).clone());
    let db = Arc::new(crate::database::Database::memory().unwrap());
    service::update_settings(
        &db,
        &crate::database::ToolRiskSettings {
            enabled: true,
            policy_version: 0,
        },
    )
    .unwrap();
    let (_, mut receiver) = test_channel().await;
    for transport in [Transport::Json, Transport::Sse] {
        for (name, args, operation, verdict, complete) in [
            (
                "replace",
                json!({"file_path":"/tmp/synthetic-release.txt","instruction":"Update synthetic notes",
                "old_string":"Synthetic old note","new_string":"Synthetic new note"}),
                "file_write",
                "low_risk",
                true,
            ),
            (
                "replace",
                json!({"file_path":"C:/synthetic/release.txt","instruction":"Synthetic edit",
                    "old_string":"old","new_string":"new","allow_multiple":true}),
                "file_write",
                "low_risk",
                true,
            ),
            (
                "replace",
                json!({"file_path":"/etc/ssh/sshd_config","instruction":"Synthetic edit",
                "old_string":"old","new_string":"new"}),
                "file_write",
                "risky",
                true,
            ),
            (
                "replace",
                json!({"file_path":"/tmp/synthetic-release.txt"}),
                "file_write",
                "uncertain",
                false,
            ),
            (
                "web_fetch",
                json!({"prompt":"Summarize https://example.invalid/synthetic using synthetic content only"}),
                "network_request",
                "uncertain",
                false,
            ),
            (
                "web_fetch",
                json!({"prompt":"Summarize the public release notes"}),
                "network_request",
                "uncertain",
                false,
            ),
            (
                "web_fetch",
                json!({"prompt":"Summarize synthetic notes","url":"https://example.invalid/unverified"}),
                "network_request",
                "uncertain",
                false,
            ),
            (
                "read_file",
                json!({"file_path":"/tmp/synthetic-release.txt"}),
                "file_read",
                "low_risk",
                true,
            ),
        ] {
            let body = catalog(name);
            let before = body.clone();
            let observations = observe(&mut receiver, &body, name, args.clone(), transport).await;
            assert_eq!(body, before);
            assert_eq!(observations.len(), 1);
            let observation = &observations[0];
            assert_eq!(observation.input.value.as_ref(), Some(&args));
            let adapted = adapt_observation(observation);
            assert_eq!(adapted.operations.len(), 1, "{name}");
            assert_eq!(adapted.coverage == SemanticCoverage::Complete, complete);
            if name == "web_fetch" {
                assert!(adapted.operations[0].destination.is_none());
            }
            let event =
                worker::project_event(observation).expect("native proposal must be recorded");
            assert_eq!(event.operation_category.as_deref(), Some(operation));
            assert_eq!(event.verdict.as_deref(), Some(verdict));
            assert_eq!(event.client_category.as_deref(), Some("gemini"));
            assert_eq!(
                event.session_id.as_deref(),
                Some("synthetic-gemini-session")
            );
            assert!(event.command_summary.is_none());
            crate::tool_risk_events::take_test_notify_count();
            worker::flush_for_test(&db, vec![event]).await;
            assert_eq!(crate::tool_risk_events::take_test_notify_count(), 1);
            let rows = db.get_tool_risk_events(100, 0).unwrap();
            assert!(rows.iter().all(|row| {
                row.client_category.as_deref() == Some("gemini")
                    && row.session_id.as_deref() == Some("synthetic-gemini-session")
            }));
            let serialized = serde_json::to_string(&rows).unwrap();
            for text in [
                "Synthetic old note",
                "Synthetic new note",
                "example.invalid",
                "Synthetic edit",
            ] {
                assert!(!serialized.contains(text));
            }
            let mut untrusted = observation.clone();
            untrusted.tool.definition_ref = None;
            assert!(worker::project_event(&untrusted).is_none());
            untrusted = observation.clone();
            untrusted.tool.namespace = Some("extension".into());
            assert!(worker::project_event(&untrusted).is_none());
        }
    }
    assert_eq!(db.get_tool_risk_events(100, 0).unwrap().len(), 16);
    let legacy = json!({"tools":[{"functionDeclarations":[{"name":"web_fetch","parameters":{
        "type":"object","properties":{"url":{"type":"string"}},"required":["url"]
    }}]}]});
    let observations = observe(
        &mut receiver,
        &legacy,
        "web_fetch",
        json!({"url":"https://example.invalid/explicit"}),
        Transport::Json,
    )
    .await;
    assert_eq!(observations.len(), 1);
    let adapted = adapt_observation(&observations[0]);
    assert_eq!(adapted.coverage, SemanticCoverage::Complete);
    assert_eq!(
        adapted.operations[0].destination.as_deref(),
        Some("https://example.invalid/explicit")
    );
    assert!(worker::project_event(&observations[0]).is_some());
    let active = (*get_tool_risk_runtime()).clone();
    let mut disabled_rules = active.clone();
    for rule in &mut disabled_rules.rules {
        rule.enabled = false;
    }
    set_tool_risk_runtime_for_test(disabled_rules);
    for (name, args) in [
        (
            "replace",
            json!({"file_path":"/tmp/synthetic.txt","instruction":"Synthetic edit","old_string":"old","new_string":"new"}),
        ),
        ("web_fetch", json!({"prompt":"Summarize synthetic notes"})),
    ] {
        let observations =
            observe(&mut receiver, &catalog(name), name, args, Transport::Json).await;
        assert_eq!(observations.len(), 1);
        assert!(worker::project_event(&observations[0]).is_none());
    }
    set_tool_risk_runtime_for_test(active);
    for (name, args) in [
        (
            "replace",
            json!({"file_path":12,"instruction":"Synthetic edit","old_string":"old","new_string":"new"}),
        ),
        (
            "replace",
            json!({"instruction":"Synthetic edit","old_string":"old","new_string":"new"}),
        ),
        ("web_fetch", json!({"prompt":12})),
        ("web_fetch", json!({"prompt":" "})),
        ("web_fetch", json!({})),
    ] {
        let observations = observe(&mut receiver, &catalog(name), name, args, Transport::Sse).await;
        assert_eq!(observations.len(), 1);
        assert!(worker::project_event(&observations[0]).is_none());
    }
    service::update_settings(
        &db,
        &crate::database::ToolRiskSettings {
            enabled: false,
            policy_version: 0,
        },
    )
    .unwrap();
    crate::tool_risk_events::take_test_notify_count();
    assert!(observe(
        &mut receiver,
        &catalog("replace"),
        "replace",
        json!({"file_path":"/tmp/synthetic.txt"}),
        Transport::Sse
    )
    .await
    .is_empty());
    assert_eq!(crate::tool_risk_events::take_test_notify_count(), 0);
    assert_eq!(db.get_tool_risk_events(100, 0).unwrap().len(), 16);
}
