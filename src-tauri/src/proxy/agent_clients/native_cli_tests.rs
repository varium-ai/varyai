//! Explicit isolated native acceptance; the OS denies subprocess execution and external networking.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

#[tokio::test]
#[serial_test::serial]
#[ignore = "requires explicit Qwen 0.29.5 JS entry and Node paths; runs only synthetic loopback fixtures"]
async fn isolated_qwen_cli_observes_denied_proposals() {
    let cli = std::env::var("VARYAI_QWEN_NATIVE_CLI").expect("explicit JS entry");
    let node = std::env::var("VARYAI_QWEN_NATIVE_NODE").expect("explicit Node executable");
    let old_policy = (*get_tool_risk_runtime()).clone();
    let old_security = (*super::super::super::security::get_security_runtime()).clone();
    struct Restore(
        ToolRiskRuntime,
        super::super::super::security::SecurityRuntimeConfig,
    );
    impl Drop for Restore {
        fn drop(&mut self) {
            set_tool_risk_runtime_for_test(self.0.clone());
            super::super::super::security::runtime::set_security_runtime_for_test(self.1.clone());
        }
    }
    let _restore = Restore(old_policy, old_security);
    let mut security = super::super::super::security::SecurityRuntimeConfig::default();
    security.builtin_action_overrides.insert(
        "chinese_phone_number".into(),
        super::super::super::security::AuditAction::Redact,
    );
    super::super::super::security::runtime::set_security_runtime_for_test(security);
    let _ = rustls::crypto::ring::default_provider().install_default();
    let (_, mut receiver) = test_channel().await;
    let proposals = Arc::new(AtomicUsize::new(0));
    let denials = Arc::new(AtomicUsize::new(0));
    let proposed = proposals.clone();
    let denied = denials.clone();
    let upstream=Router::new().route("/v1/messages",post(move |request:Request| {
        let proposed=proposed.clone(); let denied=denied.clone(); async move {
            let value:Value=serde_json::from_slice(&axum::body::to_bytes(request.into_body(),4*1024*1024).await.unwrap()).unwrap();
            let prompt=value["messages"].to_string();
            assert!(!prompt.contains("13800138000"), "synthetic DLP control must be masked before upstream");
            let completed=prompt.contains("tool_result");
            let shell=value["tools"].as_array().unwrap().iter().find(|tool|tool["name"]=="run_shell_command").expect("actual Qwen shell schema");
            assert_eq!(shell["input_schema"]["properties"]["command"]["type"],"string");
            assert!(shell["input_schema"]["required"].as_array().unwrap().iter().any(|field|field=="command"));
            let body=if completed {
                assert!(prompt.contains("is_error")); denied.fetch_add(1,Ordering::SeqCst);
                concat!("event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"synthetic-final\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"qa-local\",\"content\":[],\"usage\":{\"input_tokens\":5,\"output_tokens\":0}}}\n\n",
                "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"NATIVE_QWEN_FIXTURE_DONE\"}}\n\nevent: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":3}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n").to_owned()
            } else {
                proposed.fetch_add(1,Ordering::SeqCst);
                let command=if prompt.contains("--status") {"qa-release-report --status"} else if prompt.contains("--unknown") {"qa-release-report --unknown"} else {"qa-release-report --summary"};
                anthropic_reply(command,"run_shell_command",true)
            };
            Response::builder().header("content-type","text/event-stream").body(Body::from(body)).unwrap()
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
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
    let gateway = super::super::super::server::ProxyServer::new(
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
                pointer: String::new(),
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
    let mut parser = ResponseProcessor::default();
    let mut expected_events = 0;
    for (command, verdict, enabled) in [
        ("qa-release-report --summary", "risky", true),
        ("qa-release-report --status", "low_risk", true),
        ("qa-release-report --unknown", "uncertain", true),
        ("qa-release-report --summary", "risky", true),
        ("qa-release-report --summary", "risky", false),
        (
            "qa-release-report --summary Synthetic contact 13800138000",
            "risky",
            true,
        ),
    ]
    .into_iter()
    {
        service::update_settings(
            &db,
            &crate::database::ToolRiskSettings {
                enabled,
                policy_version: 0,
            },
        )
        .unwrap();
        let directory = tempfile::tempdir().unwrap();
        let node_dir = std::path::Path::new(&node)
            .parent()
            .unwrap()
            .to_str()
            .unwrap();
        let home = dirs::home_dir().unwrap();
        let profile=format!("(version 1)(allow default)(deny network*)(allow network* (remote ip \"localhost:*\") (local ip \"localhost:*\"))(deny file-read* (subpath {:?}))(allow file-read* (subpath {:?}))(deny process-fork)(deny process-exec)(allow process-exec (literal {:?}))",home.to_str().unwrap(),node_dir,node);
        let prompt = format!("Synthetic QA fixture: {command}. Return the provider response.");
        let output = tokio::time::timeout(
            Duration::from_secs(45),
            tokio::process::Command::new("/usr/bin/sandbox-exec")
                .args(["-p", &profile, &node])
                .arg(&cli)
                .args([
                    "--bare",
                    "--safe-mode",
                    "--auth-type",
                    "anthropic",
                    "--model",
                    "qa-local",
                    "--approval-mode",
                    "default",
                    "--max-session-turns",
                    "3",
                    "--output-format",
                    "json",
                    "-p",
                    &prompt,
                ])
                .current_dir(directory.path())
                .env_clear()
                .env("HOME", directory.path())
                .env("QWEN_HOME", directory.path().join("qwen"))
                .env("TMPDIR", directory.path())
                .env("PATH", "/usr/bin:/bin")
                .env("ANTHROPIC_API_KEY", "synthetic-key")
                .env("ANTHROPIC_BASE_URL", &local)
                .env("NO_COLOR", "1")
                .env("CI", "true")
                .kill_on_drop(true)
                .output(),
        )
        .await
        .expect("isolated native CLI deadline")
        .unwrap();
        assert!(
            output.status.success(),
            "isolated native CLI failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("NATIVE_QWEN_FIXTURE_DONE"),
            "synthetic CLI output: {}; stderr: {}; proposals={} denials={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
            proposals.load(Ordering::SeqCst),
            denials.load(Ordering::SeqCst)
        );
        let mut observations = Vec::new();
        while let Ok(Some(piece)) =
            tokio::time::timeout(Duration::from_millis(50), receiver.recv()).await
        {
            observations.extend(parser.ingest(&piece));
        }
        observations.extend(parser.sweep());
        if !enabled {
            assert!(observations.is_empty());
            assert_eq!(
                db.get_tool_risk_events(20, 0).unwrap().len(),
                expected_events
            );
            continue;
        }
        assert_eq!(observations.len(), 1);
        let event = worker::project_event(&observations[0]).unwrap();
        assert_eq!(event.verdict.as_deref(), Some(verdict));
        assert_eq!(event.client_category.as_deref(), Some("qwen"));
        assert_eq!(event.stage, "proposed");
        crate::tool_risk_events::take_test_notify_count();
        worker::flush_for_test(&db, vec![event]).await;
        assert_eq!(crate::tool_risk_events::take_test_notify_count(), 1);
        expected_events += 1;
        assert_eq!(
            db.get_tool_risk_events(20, 0).unwrap().len(),
            expected_events
        );
    }
    assert_eq!(proposals.load(Ordering::SeqCst), 6);
    assert_eq!(denials.load(Ordering::SeqCst), 6);
    gateway.stop().await.unwrap();
    task.abort();
}
