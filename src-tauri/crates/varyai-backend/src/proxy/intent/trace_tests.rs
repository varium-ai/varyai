use super::trace::*;
use std::{sync::Arc, time::Instant};

#[test]
fn route_timeout_reason_is_bounded_and_keeps_the_terminal_http_status(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::proxy::ProxyError;
    let store = Arc::new(Store::default());
    for (error, expected) in [
        (
            ProxyError::Timeout("synthetic-private".into()),
            Some("upstream_timeout"),
        ),
        (ProxyError::ForwardFailed("synthetic-private".into()), None),
    ] {
        let request = store.begin("codex", "fixture", "Fixture", "ordered", Instant::now());
        request.step(Kind::Attempt, Some(0), None);
        request.finish_failure(502, FailureReason::from_dispatch(&error));
        let row = serde_json::to_value(&store.snapshot()[0])?;
        assert_eq!(row["status"], 502);
        assert_eq!(row["failureReason"].as_str(), expected);
        assert!(!row.to_string().contains("synthetic-private"));
        let _: Route = serde_json::from_value(row)?;
    }
    Ok(())
}

#[test]
fn bosagent_and_compact_live_titles_resolve_without_polluting_history_ids(
) -> Result<(), Box<dyn std::error::Error>> {
    let mut headers = http::HeaderMap::new();
    headers.insert(
        "x-session-affinity",
        http::HeaderValue::from_static("00000000-0000-4000-8000-000000000001"),
    );
    let body = serde_json::json!({});
    assert_eq!(
        super::identity::title_session("bosagent", &headers, &body, true).as_deref(),
        Some("00000000-0000-4000-8000-000000000001")
    );
    assert_eq!(
        super::identity::title_session("bosagent", &headers, &body, false),
        None
    );

    let store = Arc::new(Store::default());
    let compact = store.begin("bosagent", "fixture", "Fixture", "ordered", Instant::now());
    compact.mark_kind("compact");
    compact.native_session("00000000-0000-4000-8000-000000000001");
    let live = store.live_requests(store.snapshot(), |agent| {
        if agent == "bosagent" {
            vec![(
                "00000000-0000-4000-8000-000000000001".into(),
                "Synthetic BosAgent title".into(),
            )]
        } else {
            Vec::new()
        }
    });
    let encoded = serde_json::to_value(live)?;
    assert_eq!(encoded[0]["kind"], "compact");
    assert_eq!(encoded[0]["sessionTitle"], "Synthetic BosAgent title");

    // Compact requests must stay excluded from conversation history request matching.
    let history_ids = store.history_native_request_ids(
        crate::session_manager::access::Agent::Bosagent,
        std::iter::once("00000000-0000-4000-8000-000000000001"),
    );
    assert!(history_ids.is_empty());
    Ok(())
}

#[test]
fn zcode_live_title_requires_one_local_native_session_header() {
    let body = serde_json::json!({"metadata": {"session_id": "synthetic-session"}});
    let mut headers = http::HeaderMap::new();
    let title_session = |headers: &http::HeaderMap, local| {
        super::identity::title_session("zcode", headers, &body, local)
    };
    assert_eq!(title_session(&headers, true), None);

    headers.insert(
        "x-session-id",
        http::HeaderValue::from_static("synthetic-session"),
    );
    assert_eq!(
        title_session(&headers, true).as_deref(),
        Some("synthetic-session")
    );
    assert_eq!(title_session(&headers, false), None);

    headers.append(
        "x-session-id",
        http::HeaderValue::from_static("different-session"),
    );
    assert_eq!(title_session(&headers, true), None);
}

#[test]
fn trae_live_graph_pairs_native_session_updates_with_the_request(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::session_manager::providers::trae::TitleLogs;
    let dir = tempfile::tempdir()?;
    let store = Arc::new(Store::default());
    let mut requests = Vec::new();
    for (agent, product) in [("trae", "Trae CN"), ("trae-intl", "Trae")] {
        let window = dir.path().join(product).join("20261126T101112/window2");
        std::fs::create_dir_all(&window)?;
        let mut lines = String::new();
        let logger = if agent == "trae" {
            "ai-chat/v2"
        } else {
            "trae-chat-core"
        };
        for (id, body) in [
            (
                "session-one",
                serde_json::json!({"chat_session_id":"session-one"}),
            ),
            (
                "session-two",
                serde_json::json!({"metadata":{"session_id":"session-two", "user_id":"user_session_session-one"}}),
            ),
        ] {
            let request = store.begin(agent, "fixture", "Fixture", "ordered", Instant::now());
            let explicit =
                super::identity::title_session(agent, &http::HeaderMap::new(), &body, true)
                    .ok_or("missing session")?;
            request.native_session(&explicit);
            let title = format!("{product} {id}");
            let payload = serde_json::json!({"chat_session_id":id,"updated_at":1,"title":title});
            lines.push_str(&format!("2026-11-26T03:00:00Z [info] [{logger}] [RealtimeEventService] Session updated: {id} active {payload}\n"));
            requests.push((request, title));
            assert!(
                super::identity::title_session(agent, &http::HeaderMap::new(), &body, false)
                    .is_none()
            );
        }
        let mut headers = http::HeaderMap::new();
        headers.insert("x-session-id", "session-one".parse()?);
        for body in [
            serde_json::Value::Null,
            serde_json::json!({"session_id":"session-one"}),
        ] {
            assert_eq!(
                super::identity::title_session(agent, &headers, &body, true).as_deref(),
                Some("session-one")
            );
        }
        let conflicting = serde_json::json!({"chat_session_id":"session-two"});
        assert_eq!(
            super::identity::title_session(agent, &headers, &conflicting, true),
            None
        );
        for body in [
            serde_json::json!({"metadata":{"user_id":"user_session_session-one"}}),
            serde_json::json!({"chat_session_id":"session-one","metadata":{"session_id":"session-two"}}),
            serde_json::json!({"chat_session_id":false}),
            serde_json::json!({"previous_response_id":"session-one"}),
        ] {
            assert!(
                super::identity::title_session(agent, &http::HeaderMap::new(), &body, true)
                    .is_none()
            );
        }
        std::fs::write(window.join("renderer.1.log"), lines)?;
        std::fs::write(window.join("renderer.log"), "unrelated current log\n")?;
    }
    let live = store.live_requests(store.snapshot(), |agent| {
        let product = if agent == "trae" { "Trae CN" } else { "Trae" };
        TitleLogs::default().read(&dir.path().join(product))
    });
    let rows = serde_json::to_value(live)?;
    for (request, expected) in &requests {
        let row = rows
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == request.id))
            .ok_or("missing route")?;
        assert_eq!(row["sessionTitle"], expected.as_str());
    }
    Ok(())
}

#[test]
fn deepseek_harness_live_graph_correlates_headerless_sessions_and_forks(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::session_manager::providers::deepseek_harness::{dsh_convs, DshSessionRecord};

    let store = Arc::new(Store::default());
    let now = Instant::now();
    let opening = dsh_convs(&serde_json::json!("shared opening"))[0].clone();
    let fork_turn = dsh_convs(&serde_json::json!("fork turn"))[0].clone();
    let sessions = vec![
        DshSessionRecord {
            session_id: "session-parent".into(),
            parent_session: None,
            convs: vec![opening.clone()],
            seed_convs: Vec::new(),
            turn_convs: Vec::new(),
            response_ids: vec!["resp-parent".into()],
        },
        DshSessionRecord {
            session_id: "session-fork".into(),
            parent_session: Some("session-parent".into()),
            convs: Vec::new(),
            seed_convs: vec![opening.clone()],
            turn_convs: vec![fork_turn.clone()],
            response_ids: vec!["resp-fork".into()],
        },
    ];

    let fork_req = store.begin("deepseek-harness", "fixture", "Fixture", "ordered", now);
    fork_req.dsh_correlation(opening.clone(), vec![fork_turn]);
    let ambiguous_req = store.begin("deepseek-harness", "fixture", "Fixture", "ordered", now);
    ambiguous_req.dsh_correlation(opening, Vec::new());

    let mut snapshot = store.snapshot();
    store.attach_dsh_sessions_with(&mut snapshot, &sessions);
    let live = store.live_requests(snapshot, |agent| {
        assert_eq!(agent, "deepseek-harness");
        vec![
            ("session-parent".into(), "Parent Route Title".into()),
            ("session-fork".into(), "Fork Route Title".into()),
        ]
    });
    let rows = serde_json::to_value(live)?;
    let fork_row = rows
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["id"] == fork_req.id))
        .ok_or("missing fork row")?;
    let ambiguous_row = rows
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["id"] == ambiguous_req.id))
        .ok_or("missing ambiguous row")?;
    assert_eq!(fork_row["sessionTitle"], "Fork Route Title");
    assert!(ambiguous_row.get("sessionTitle").is_none());
    Ok(())
}

#[test]
fn workbuddy_live_graph_accepts_only_an_explicit_conversation_for_each_edition() {
    let id = "synthetic-workbuddy-conversation";
    let mut headers = http::HeaderMap::new();
    headers.insert("x-conversation-request-id", id.parse().expect("header"));
    for agent in ["workbuddy", "workbuddy-ai"] {
        let title_session = |headers: &http::HeaderMap, body: &serde_json::Value, local| {
            super::identity::title_session(agent, headers, body, local)
        };
        assert_eq!(
            title_session(&headers, &serde_json::Value::Null, true),
            None
        );
        let body = serde_json::json!({"metadata":{"session_id":id}});
        assert_eq!(title_session(&headers, &body, true).as_deref(), Some(id));
        let mut native = headers.clone();
        native.insert("x-conversation-id", id.parse().expect("header"));
        assert_eq!(
            title_session(&native, &serde_json::Value::Null, true).as_deref(),
            Some(id)
        );
        assert_eq!(title_session(&native, &body, false), None);
        native.append(
            "x-conversation-id",
            "another-session".parse().expect("header"),
        );
        assert_eq!(title_session(&native, &body, true), None);
    }
}

#[test]
fn live_session_titles_are_exact_cached_and_excluded_from_history(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let store = Arc::new(Store::with_history(dir.path().join("history"))?);
    let now = Instant::now();
    let day = chrono::Local::now().format("%Y-%m-%d").to_string();
    let first = store.begin("codex", "fixture", "Fixture", "ordered", now);
    let second = store.begin("claude", "fixture", "Fixture", "ordered", now);
    let unrelated = store.begin("codex", "fixture", "Fixture", "ordered", now);
    for request in [&first, &second] {
        request.native_session("synthetic-native-session");
    }
    unrelated.native_session("synthetic-other-session");
    first.speed(500.0, 20);
    first.finish(200, State::Completed);
    second.speed(500.0, 10);
    let titles = |agent: &str| {
        vec![(
            "synthetic-native-session".into(),
            format!("Synthetic {agent} title"),
        )]
    };
    let live = store.live_requests(store.snapshot(), titles);
    let encoded = serde_json::to_value(live)?;
    assert!(encoded[0].get("sessionTitle").is_none());
    assert_eq!(encoded[1]["sessionTitle"], "Synthetic claude title");
    assert_eq!(encoded[1]["outputTokensPerSecond"], 20.0);
    assert_eq!(encoded[2]["sessionTitle"], "Synthetic codex title");
    assert_eq!(encoded[2]["outputTokensPerSecond"], 40.0);
    assert!(!encoded.to_string().contains("synthetic-native-session"));
    let cached = store.live_requests(store.snapshot(), |_| panic!("title cache missed"));
    assert_eq!(
        serde_json::to_value(cached)?[2]["sessionTitle"],
        encoded[2]["sessionTitle"]
    );
    store.flush_history()?;
    let history = serde_json::to_string(&store.history(Some(&day))?)?;
    assert!(!history.contains("Synthetic codex title"));
    assert!(!history.contains("synthetic-native-session"));
    Ok(())
}

#[test]
fn live_session_titles_retry_a_missing_native_title_on_the_short_interval(
) -> Result<(), Box<dyn std::error::Error>> {
    let store = Arc::new(Store::default());
    let request = store.begin("codex", "fixture", "Fixture", "ordered", Instant::now());
    request.native_session("synthetic-native-session");
    let initial = store.live_requests(store.snapshot(), |_| Vec::new());
    assert!(serde_json::to_value(initial)?[0]
        .get("sessionTitle")
        .is_none());

    // The native client may publish its title after the first snapshot.
    std::thread::sleep(std::time::Duration::from_secs(2));
    let live = store.live_requests(store.snapshot(), |_| {
        vec![("synthetic-native-session".into(), "Synthetic title".into())]
    });
    assert_eq!(
        serde_json::to_value(live)?[0]["sessionTitle"],
        "Synthetic title"
    );
    Ok(())
}

fn candidate() -> Candidate {
    Candidate {
        key_id: None,
        provider_id: "fixture".into(),
        source_provider_id: None,
        provider_name: "Synthetic".into(),
        model: "model-a".into(),
        fixed_effort: None,
        context_window: Some(128000),
        account: None,
        scheduling: Default::default(),
    }
}

#[test]
fn key_pool_running_counts_follow_attempts_completion_and_cancellation(
) -> Result<(), Box<dyn std::error::Error>> {
    let store = Arc::new(Store::default());
    let target = observed_target("synthetic-private-key")?;
    let request = store.begin("codex", "fixture", "Fixture", "ordered", Instant::now());
    let primary_id = store
        .candidate(&target)
        .key_id
        .ok_or("missing observation")?;
    let mut backup = store.candidate(&target);
    backup.key_id = Some("backup".into());
    request.plan(vec![store.candidate(&target), backup], None);
    request.step(Kind::Attempt, Some(0), None);
    assert_eq!(
        store.key_running("synthetic-provider", &primary_id),
        Some(1)
    );
    request.step(Kind::Attempt, Some(1), None);
    assert_eq!(
        store.key_running("synthetic-provider", &primary_id),
        Some(0)
    );
    assert_eq!(store.key_running("synthetic-provider", "backup"), Some(1));
    let encoded = serde_json::to_string(&store.snapshot())?;
    assert!(!encoded.contains("keyId") && !encoded.contains("backup"));
    drop(request);
    assert_eq!(store.key_running("synthetic-provider", "backup"), Some(0));
    Ok(())
}

fn observed_target(key: &str) -> Result<super::Target, Box<dyn std::error::Error>> {
    let mut headers = http::HeaderMap::new();
    headers.insert(
        http::header::AUTHORIZATION,
        format!("Bearer {key}").parse()?,
    );
    Ok(super::Target {
        provider_id: "synthetic-provider".into(),
        model: "model-a".into(),
        fixed_effort: None,
        upstream: Some(crate::provider::Provider::with_id(
            "synthetic-provider".into(),
            "Synthetic vendor".into(),
            serde_json::json!({}),
            None,
        )),
        effort: Default::default(),
        url: "http://127.0.0.1:1/responses".parse()?,
        headers,
        official: false,
        credentials: None,
        scheduling: Arc::new(super::scheduling::Scheduling::new(false)),
    })
}

#[test]
fn candidate_labels_only_expose_masked_configured_api_keys(
) -> Result<(), Box<dyn std::error::Error>> {
    let store = Store::default();
    for (key, expected) in [
        ("sk-4-synthetic-private-766b", "sk-4…766b"),
        ("short", "••••••••"),
        ("密钥示例synthetic-private结束字符", "密钥示例…结束字符"),
    ] {
        let mut target = observed_target(key)?;
        target
            .upstream
            .as_mut()
            .ok_or("missing provider")?
            .settings_config =
            serde_json::json!({ "auth": { "OPENAI_API_KEY": key }, "routingKeyLabel": expected });
        let value = serde_json::to_value(store.candidate(&target))?;
        assert_eq!(value["account"]["label"], expected);
        assert!(!value.to_string().contains(key));
        target.official = true;
        let official = serde_json::to_value(store.candidate(&target))?;
        assert!(official["account"].get("label").is_none());
        target.official = false;
        target
            .upstream
            .as_mut()
            .ok_or("missing provider")?
            .settings_config["routingSubscription"] = serde_json::json!({"provider":"xai_oauth"});
        assert!(serde_json::to_value(store.candidate(&target))?["account"]
            .get("label")
            .is_none());
    }
    let value =
        serde_json::to_value(store.candidate(&observed_target("synthetic-private-header-token")?))?;
    assert!(value["account"].get("label").is_none());
    let account: Account = serde_json::from_value(value["account"].clone())?;
    assert!(serde_json::to_value(account)?.get("label").is_none());
    let mut single = observed_target("sk-4-synthetic-private-766b")?;
    single
        .upstream
        .as_mut()
        .ok_or("missing provider")?
        .settings_config = serde_json::json!({"auth":{"OPENAI_API_KEY":"fixture"}});
    let value = serde_json::to_value(store.candidate(&single))?;
    assert_eq!(value["account"]["kind"], "provider");
    assert!(value["account"].get("label").is_none());
    Ok(())
}

#[test]
fn candidate_names_follow_the_enabled_distinct_key_pool() -> Result<(), Box<dyn std::error::Error>>
{
    let store = Store::default();
    for (off, backup, enabled, expected) in [
        (false, "fixture-other-key", true, vec!["Personal", "Backup"]),
        (false, "fixture-other-key", false, vec!["Synthetic vendor"]),
        (true, "fixture-other-key", true, vec!["Synthetic vendor"]),
        (
            false,
            "fixture-primary-key",
            true,
            vec!["Synthetic vendor", "Synthetic vendor"],
        ),
    ] {
        let mut target = observed_target("fixture-primary-key")?;
        let provider = target.upstream.as_mut().ok_or("missing provider")?;
        provider.settings_config = serde_json::json!({
            "auth":{"OPENAI_API_KEY":"fixture-primary-key"},
            "apiFormat":"openai_chat",
            "routingImportedTransport":{"primaryName":"Personal", "primaryOff":off,
                "keys":[{"id":"backup","name":"Backup","key":backup,"enabled":enabled}]}
        });
        let variants = crate::services::routing_upstreams::variants(provider);
        assert_eq!(variants.len(), expected.len());
        for (provider, expected) in variants.into_iter().zip(expected) {
            target.upstream = Some(provider);
            let candidate = store.candidate(&target);
            let account = candidate.account.ok_or("missing account")?;
            assert_eq!(
                account.label.as_deref().unwrap_or(&candidate.provider_name),
                expected
            );
            assert!(
                account.kind
                    == if expected == "Synthetic vendor" {
                        AccountKind::Provider
                    } else {
                        AccountKind::Key
                    }
            );
        }
    }
    Ok(())
}

#[test]
fn account_observations_follow_requests_and_never_enumerate_the_model_catalog(
) -> Result<(), Box<dyn std::error::Error>> {
    let store = Arc::new(Store::default());
    assert!(store.live_accounts(&store.snapshot()).is_empty());
    let target = observed_target("synthetic-private-key")?;
    let trace = store.begin("codex", "fixture", "Fixture", "ordered", Instant::now());
    trace.plan(vec![store.candidate(&target)], None);
    assert_eq!(store.live_accounts(&store.snapshot()).len(), 1);
    let original = store.snapshot()[0].candidates[0]
        .account
        .clone()
        .ok_or("missing observation")?;
    target
        .scheduling
        .failed(&Default::default(), chrono::Utc::now().timestamp());
    let current = store.live_accounts(&store.snapshot());
    assert!(current[0].telemetry.rest_until > original.telemetry.rest_until);
    assert_eq!(
        store.snapshot()[0].candidates[0]
            .account
            .as_ref()
            .ok_or("missing recorded observation")?
            .telemetry
            .rest_until,
        original.telemetry.rest_until
    );
    for _ in 0..CAPACITY {
        drop(store.begin("codex", "fixture", "Fixture", "ordered", Instant::now()));
    }
    assert!(store.live_accounts(&store.snapshot()).is_empty());
    Ok(())
}

#[test]
fn account_observation_identity_survives_model_changes_but_not_key_rotation_or_runtime_changes(
) -> Result<(), Box<dyn std::error::Error>> {
    let store = Arc::new(Store::default());
    let mut target = observed_target("synthetic-private-key")?;
    let original = store.candidate(&target).account.ok_or("missing account")?;
    target.model = "model-b".into();
    assert_eq!(
        store
            .candidate(&target)
            .account
            .ok_or("missing model-b")?
            .id,
        original.id
    );
    let other = observed_target("synthetic-private-other-key")?;
    assert_ne!(
        store.candidate(&other).account.ok_or("missing other")?.id,
        original.id
    );
    assert_ne!(
        Store::default()
            .candidate(&target)
            .account
            .ok_or("missing other runtime")?
            .id,
        original.id
    );
    let serialized = serde_json::to_string(&store.candidate(&target))?;
    assert!(!serialized.contains("synthetic-private"));
    assert!(!serialized.contains("127.0.0.1"));
    assert!(serialized.contains("Synthetic vendor"));
    target.official = true;
    target.upstream = None;
    assert_eq!(store.candidate(&target).provider_name, "Codex");
    Ok(())
}

#[tokio::test]
async fn managed_account_observations_keep_configured_names_and_separate_sign_ins(
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::proxy::providers::codex_oauth_auth::CodexOAuthManager;
    use crate::services::intent_routing::catalog::freeze_execution;
    let dir = tempfile::tempdir()?;
    let manager = Arc::new(CodexOAuthManager::new(dir.path().to_owned()));
    manager
        .add_test_account_with_user_identity("account-a", "synthetic-private-token-a", "user-a")
        .await?;
    manager
        .add_test_account_with_user_identity("account-b", "synthetic-private-token-b", "user-b")
        .await?;
    let mut provider = crate::provider::Provider::with_id(
        "synthetic-uuid".into(),
        "Synthetic subscription".into(),
        serde_json::json!({}),
        None,
    );
    provider.meta = Some(crate::provider::ProviderMeta {
        provider_type: Some("codex_oauth".into()),
        ..Default::default()
    });
    let mut target = observed_target("synthetic-private-key")?;
    target.official = true;
    target.upstream = None;
    target.credentials = Some(Arc::new(
        freeze_execution(&provider, manager.clone())
            .await
            .ok_or("missing account-a")?,
    ));
    let store = Store::default();
    let first = store.candidate(&target);
    assert_eq!(first.provider_name, "Synthetic subscription");
    manager.set_default_account("account-b").await?;
    target.credentials = Some(Arc::new(
        freeze_execution(&provider, manager)
            .await
            .ok_or("missing account-b")?,
    ));
    let second = store.candidate(&target);
    assert_ne!(
        first.account.as_ref().map(|a| &a.id),
        second.account.as_ref().map(|a| &a.id)
    );
    assert!(!serde_json::to_string(&[first, second])?.contains("synthetic-private"));
    Ok(())
}

#[test]
fn request_purpose_uses_explicit_markers_without_retaining_other_metadata(
) -> Result<(), Box<dyn std::error::Error>> {
    let store = Arc::new(Store::default());
    for (marker, metadata, compact, expected) in [
        (None, None, false, None),
        (
            Some("guardian"),
            Some(r#"{"thread_source":"thread_title"}"#),
            false,
            Some("guardian"),
        ),
        (
            None,
            Some(r#"{"thread_source":"thread_title","session_id":"synthetic-private-session"}"#),
            false,
            Some("thread_title"),
        ),
        (None, Some(r#"{"thread_source":"user"}"#), false, None),
        (None, Some(r#"{"thread_source":"subagent"}"#), false, None),
        (
            None,
            Some(r#"{"thread_source":"thread\u005ftitle"}"#),
            false,
            Some("thread_title"),
        ),
        (None, Some(r#"{"thread_source":42}"#), false, None),
        (None, Some("{"), false, None),
        (
            Some("synthetic-private-unknown"),
            None,
            false,
            Some("unknown"),
        ),
        (Some("thread_title"), None, true, Some("compact")),
    ] {
        let mut headers = http::HeaderMap::new();
        if let Some(marker) = marker {
            headers.insert("x-openai-subagent", marker.parse()?);
        }
        if let Some(metadata) = metadata {
            headers.insert("x-codex-turn-metadata", metadata.parse()?);
        }
        headers.insert(
            http::header::AUTHORIZATION,
            "Bearer synthetic-private-credential".parse()?,
        );
        let original = headers.clone();
        let _trace = store.begin_with_kind(
            "codex",
            "fixture",
            "Fixture",
            "ordered",
            Instant::now(),
            request_kind(&headers, compact),
        );
        assert_eq!(headers, original);
        let row = serde_json::to_value(&store.snapshot()[0])?;
        assert_eq!(
            row.get("kind").and_then(serde_json::Value::as_str),
            expected
        );
        assert!(!row.to_string().contains("synthetic-private"));
    }
    for marker in [
        "thread_title_reconsideration",
        "title_generation",
        "memgen",
        "composer_predictions",
        "ambient_suggestion_safety",
        "agent_job",
    ] {
        let mut headers = http::HeaderMap::new();
        headers.insert("x-openai-subagent", marker.parse()?);
        let _trace = store.begin_with_kind(
            "codex",
            "fixture",
            "Fixture",
            "ordered",
            Instant::now(),
            request_kind(&headers, false),
        );
        assert_eq!(serde_json::to_value(&store.snapshot()[0])?["kind"], marker);
    }
    Ok(())
}

#[test]
fn request_purpose_observation_is_bounded_and_nonblocking() -> Result<(), Box<dyn std::error::Error>>
{
    let store = Arc::new(Store::default());
    let mut headers = http::HeaderMap::new();
    headers.insert(
        "x-codex-turn-metadata",
        format!(
            r#"{{"thread_source":"thread_title","other":"{}"}}"#,
            "x".repeat(8192)
        )
        .parse()?,
    );
    assert_eq!(request_kind(&headers, false), None);
    headers.insert("x-openai-subagent", "thread_title".parse()?);
    let lock = store.rows.read().map_err(|_| "synthetic lock failed")?;
    let kind = request_kind(&headers, false);
    assert_eq!(kind, Some("thread_title"));
    let unrecorded = store.begin_with_kind(
        "codex",
        "fixture",
        "Fixture",
        "ordered",
        Instant::now(),
        kind,
    );
    drop(lock);
    drop(unrecorded);
    assert!(store.snapshot().is_empty());
    let _trace = store.begin_with_kind(
        "codex",
        "fixture",
        "Fixture",
        "ordered",
        Instant::now(),
        kind,
    );
    assert_eq!(store.snapshot()[0].kind.as_deref(), Some("thread_title"));
    Ok(())
}

#[test]
fn history_observations_show_the_connected_model_after_failover() {
    for agent in ["claude", "codex"] {
        let store = Arc::new(Store::default());
        let trace = store.begin(
            agent,
            "vary-auto/model-opaque",
            "Fixture",
            "ordered",
            Instant::now(),
        );
        trace.observe_history(
            agent,
            &http::HeaderMap::new(),
            &serde_json::json!({"metadata":{"session_id":"synthetic-session"}}),
        );
        let mut second = candidate();
        second.model = "actual-upstream · Fixture（EU）".into();
        trace.plan(vec![candidate(), second], None);
        trace.step(Kind::Rejected, Some(0), Some(502));
        let model = || {
            serde_json::to_value(store.history_observations().unwrap()).unwrap()[0]["model"].clone()
        };
        assert_eq!(model(), "");
        trace.step(Kind::Connected, Some(1), Some(200));
        assert_eq!(model(), "actual-upstream · Fixture（EU）");
    }
}

#[test]
fn trace_records_real_attempts_and_keeps_only_bounded_safe_metadata() {
    let store = Arc::new(Store::default());
    let trace = store.begin(
        "codex",
        "group/fixture",
        "Fixture",
        "ordered",
        Instant::now(),
    );
    trace.session("synthetic-private-session", "synthetic-private-consumer");
    trace.plan(vec![candidate()], Some(512));
    trace.step(Kind::Attempt, Some(0), None);
    trace.step(Kind::Rejected, Some(0), Some(429));
    trace.finish(503, State::Failed);
    let rows = store.snapshot();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].steps[1].kind, Kind::Attempt);
    assert_eq!(rows[0].steps[2].status, Some(429));
    assert_eq!(rows[0].state, State::Failed);
    let serialized = serde_json::to_string(&rows).expect("synthetic trace");
    assert!(!serialized.contains("synthetic-private"));
    assert!(!serialized.contains("headers"));
    for _ in 0..70 {
        drop(store.begin("codex", "group/fixture", "Fixture", "smart", Instant::now()));
    }
    assert_eq!(store.snapshot().len(), CAPACITY);
}

#[test]
fn cumulative_counters_survive_eviction_and_count_each_outcome_once() {
    let store = Arc::new(Store::default());
    let trace = store.begin("codex", "fixture", "Fixture", "ordered", Instant::now());
    let agent_ids = crate::session_manager::access::Agent::ALL
        .map(crate::session_manager::access::Agent::gateway_id);
    let agent_ids = agent_ids.into_iter().chain(["glm", "external"]);
    let agent_ids: Vec<_> = agent_ids.collect();
    for agent in agent_ids.iter().cycle().take(CAPACITY) {
        let request = store.begin(agent, "fixture", "Fixture", "ordered", Instant::now());
        request.step(Kind::Attempt, None, None);
    }
    assert_eq!(store.snapshot().len(), CAPACITY);
    assert!(store.snapshot().iter().all(|row| row.id != trace.id));
    trace.step(Kind::Attempt, None, None);
    trace.step(Kind::Attempt, None, None);
    trace.step(Kind::Attempt, None, None);
    trace.finish(503, State::Failed);
    trace.finish(503, State::Failed);
    drop(trace);
    let counters = store.counters();
    assert_eq!(counters.requests, CAPACITY as u64 + 1);
    assert_eq!(counters.rerouted, 1);
    assert_eq!(counters.errors, 1);
    assert_eq!(Store::default().counters().requests, 0);
}

#[test]
fn dropped_trace_is_cancelled_including_an_unpolled_stream() {
    let store = Arc::new(Store::default());
    let trace = store.begin(
        "claude",
        "group/fixture",
        "Fixture",
        "smart",
        Instant::now(),
    );
    trace.plan(vec![candidate()], None);
    trace.step(Kind::Attempt, Some(0), None);
    drop(trace);
    assert_eq!(store.snapshot()[0].state, State::Cancelled);
    assert_eq!(store.snapshot()[0].status, Some(499));
}

#[test]
fn trace_contention_never_blocks_or_panics_in_forwarding() {
    let store = Arc::new(Store::default());
    let trace = store.begin("codex", "group/fixture", "Fixture", "smart", Instant::now());
    let lock = store.rows.write().expect("test lock");
    trace.step(Kind::Attempt, Some(0), None);
    trace.finish(200, State::Completed);
    drop(trace);
    drop(lock);
}

#[test]
fn expanded_groups_keep_valid_candidate_indexes_and_terminal_trace_state() {
    let store = Arc::new(Store::default());
    let trace = store.begin(
        "codex",
        "group/fixture",
        "Fixture",
        "ordered",
        Instant::now(),
    );
    trace.plan(vec![candidate(); 256], None);
    trace.step(Kind::Attempt, Some(255), None);
    trace.step(Kind::Attempt, Some(256), None);
    for _ in 0..1200 {
        trace.step(Kind::Retry, None, None);
    }
    trace.finish(200, State::Completed);
    let rows = store.snapshot();
    assert_eq!(rows[0].candidates.len(), 256);
    assert_eq!(rows[0].steps.len(), 1024);
    assert_eq!(rows[0].steps[1].candidate, Some(255));
    assert!(rows[0]
        .steps
        .iter()
        .all(|step| step.candidate.is_none_or(|index| index < 256)));
    assert_eq!(
        rows[0].steps.last().expect("terminal").kind,
        Kind::Completed
    );
}

#[test]
fn session_digests_are_scoped_to_the_consumer_and_runtime() {
    let store = Arc::new(Store::default());
    for consumer in ["a", "a", "b"] {
        let trace = store.begin("codex", "group/fixture", "Fixture", "smart", Instant::now());
        trace.session("same-synthetic-session", consumer);
    }
    let rows = store.snapshot();
    assert_eq!(rows[1].session, rows[2].session);
    assert_ne!(rows[0].session, rows[1].session);
    let other = Arc::new(Store::default());
    let trace = other.begin("codex", "group/fixture", "Fixture", "smart", Instant::now());
    trace.session("same-synthetic-session", "a");
    assert_ne!(other.snapshot()[0].session, rows[1].session);
}

#[test]
fn first_content_timing_recognizes_each_wire_protocol_without_treating_headers_as_content() {
    use super::{Bindings, Observer};
    use serde_json::json;
    use std::time::Duration;
    let start = Instant::now();
    for content in [
        json!({"type":"response.output_text.delta","delta":"synthetic"}),
        json!({"choices":[{"delta":{"content":"synthetic"}}]}),
        json!({"type":"content_block_delta","delta":{"type":"text_delta","text":"synthetic"}}),
        json!({"candidates":[{"content":{"parts":[{"text":"synthetic"}]}}]}),
        json!({"choices":[{"delta":{"tool_calls":[{"function":{"name":"synthetic"}}]}}]}),
    ] {
        let mut observer = Observer::default();
        observer.started = Some(start);
        let mut bindings = Bindings::default();
        observer.observe_at(&json!({"type":"response.created"}), &mut bindings, 0, start);
        assert!(observer.first_content.is_none());
        observer.observe_at(
            &content,
            &mut bindings,
            0,
            start + Duration::from_millis(125),
        );
        assert_eq!(
            observer.first_content,
            Some(start + Duration::from_millis(125))
        );
    }
}

#[tokio::test]
#[serial_test::serial]
async fn manual_effort_seats_forward_distinct_levels_without_disabling_the_other_seat(
) -> Result<(), Box<dyn std::error::Error>> {
    crate::proxy::security::runtime::ensure_security_runtime_for_test();
    use super::{Runtime, Session, Target};
    use crate::{
        database::Database,
        proxy::{server::ProxyServer, ProxyConfig},
    };
    use axum::{routing::post, Json, Router};
    use serde_json::{json, Value};
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let task = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            Router::new().route(
                "/responses",
                post(move |Json(body): Json<Value>| {
                    let tx = tx.clone();
                    async move {
                        let _ = tx.send(body).await;
                        Json(json!({"id":"synthetic", "output":[], "status":"completed"}))
                    }
                }),
            ),
        )
        .await;
    });
    let runtime = Arc::new(Runtime::default());
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        Arc::new(Database::memory()?),
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    for (picked, expected, off) in [("low", "low", vec!["high"]), ("high", "high", vec!["low"])] {
        let group = serde_json::from_value(json!({
            "id":"seats", "name":"Synthetic effort seats", "revision":0, "enabled":true,
            "members":[{"id":"low","providerId":"same","modelId":"same-model","effort":"low"}, {"id":"high","providerId":"same","modelId":"same-model","effort":"max"}],
            "defaultMemberId":picked, "fallbackMemberIds":[], "intentRecognitionEnabled":false, "classifierTarget":null, "classificationBudgetMs":2000, "rules":[],
            "routing":"ordered", "off":off
        }))?;
        let mut session = Session {
            group,
            targets: Vec::new(),
            classifier: None,
            client: client.clone(),
            created: Instant::now(),
            bindings: Arc::default(),
        };
        for member in &session.group.members {
            session.targets.push(Target {
                provider_id: member.provider_id.clone(),
                model: member.model_id.clone(),
                fixed_effort: member.effort.clone(),
                upstream: None,
                effort: crate::services::intent_routing::effort::Capability::parse(
                    &json!({"reasoningLevels":["low","high"]}),
                ),
                url: format!("http://{address}/responses").parse()?,
                headers: Default::default(),
                official: false,
                credentials: None,
                scheduling: Arc::default(),
            });
        }
        assert_ne!(
            session.targets[0].continuation_destination(),
            session.targets[1].continuation_destination()
        );
        assert!(!session.targets[0].same_destination(&session.targets[1]));
        assert_eq!(
            session.offered_levels(),
            [if picked == "high" { "max" } else { "low" }]
        );
        let token = runtime.install(session, None)?;
        let response = client.post(format!("http://127.0.0.1:{}/intent/v1/responses",info.port)).bearer_auth(token).json(&json!({"model":"vary-auto/seats", "input":"synthetic", "reasoning":{"effort":"medium", "summary":"auto"}})).send().await?;
        assert_eq!(response.status(), http::StatusCode::OK);
        let _: Value = response.json().await?;
        let sent = tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv())
            .await?
            .ok_or("missing request")?;
        assert_eq!(sent["model"], "same-model");
        assert_eq!(sent["reasoning"]["effort"], expected);
        assert_eq!(sent["reasoning"]["summary"], "auto");
        assert_eq!(runtime.traces.snapshot()[0].candidates.len(), 1);
    }
    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn folder_pauses_exclude_members_on_every_request_without_exposing_the_folder(
) -> Result<(), Box<dyn std::error::Error>> {
    crate::proxy::security::runtime::ensure_security_runtime_for_test();
    use super::{Runtime, Session, Target};
    use crate::{
        database::Database,
        proxy::{server::ProxyServer, ProxyConfig},
    };
    use axum::{routing::post, Json, Router};
    use serde_json::{json, Value};
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let task = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            Router::new().route(
                "/responses",
                post(move |Json(body): Json<Value>| {
                    let tx = tx.clone();
                    async move {
                        let _ = tx.send(body).await;
                        Json(json!({"id":"synthetic-pause", "status":"completed", "output":[]}))
                    }
                }),
            ),
        )
        .await;
    });
    let runtime = Arc::new(Runtime::default());
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        Arc::new(Database::memory()?),
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    for all in [false, true] {
        let mut group: super::RoutingGroup = serde_json::from_value(json!({
            "id":"pauses", "name":"Synthetic pauses", "revision":0, "enabled":true,
            "members":[{"id":"a","providerId":"fixture","modelId":"a"},{"id":"b","providerId":"fixture","modelId":"b"}],
            "defaultMemberId":"a", "fallbackMemberIds":["b"], "routing":"ordered",
            "intentRecognitionEnabled":false, "classifierTarget":null, "classificationBudgetMs":2000,
            "rules":[{"id":"reserve","name":"Reserve", "description":"", "enabled":true,"targetMemberId":"a", "pause":true,
                "conditions":{"agents":["codex"],"exceptFolders":["/synthetic/protected"]}}]
        }))?;
        if all {
            let mut rule = group.rules[0].clone();
            rule.id = "reserve-b".into();
            rule.target_member_id = "b".into();
            group.rules.push(rule);
        }
        let targets = group
            .members
            .iter()
            .map(|member| {
                Ok(Target {
                    fixed_effort: None,
                    provider_id: member.provider_id.clone(),
                    model: member.model_id.clone(),
                    upstream: None,
                    effort: Default::default(),
                    url: format!("http://{address}/responses").parse()?,
                    headers: Default::default(),
                    official: false,
                    credentials: None,
                    scheduling: Arc::default(),
                })
            })
            .collect::<Result<Vec<_>, url::ParseError>>()?;
        let token = runtime.install(
            Session {
                group,
                targets,
                classifier: None,
                client: client.clone(),
                created: Instant::now(),
                bindings: Arc::default(),
            },
            None,
        )?;
        for folder in ["/synthetic/protected/task", "/synthetic/other", ""] {
            let input = format!("<environment_context><cwd>{folder}</cwd></environment_context>");
            let response = client
                .post(format!(
                    "http://127.0.0.1:{}/intent/v1/responses",
                    info.port
                ))
                .bearer_auth(&token)
                .json(
                    &json!({"model":"vary-auto/pauses", "input":[{"role":"user","content":input}]}),
                )
                .send()
                .await?;
            if all && !folder.starts_with("/synthetic/protected") {
                assert_eq!(response.status(), http::StatusCode::SERVICE_UNAVAILABLE);
                let body = response.text().await?;
                assert!(!body.contains("/synthetic"));
                assert!(rx.try_recv().is_err());
            } else {
                assert_eq!(response.status(), http::StatusCode::OK);
                let _: Value = response.json().await?;
                let sent = tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv())
                    .await?
                    .ok_or("missing synthetic request")?;
                assert_eq!(
                    sent["model"],
                    if folder.starts_with("/synthetic/protected") {
                        "a"
                    } else {
                        "b"
                    }
                );
            }
            let snapshot = runtime.traces.snapshot();
            assert!(!serde_json::to_string(&snapshot)?.contains("/synthetic"));
            assert_eq!(
                snapshot[0]
                    .steps
                    .iter()
                    .any(|step| step.kind == Kind::Paused),
                !folder.starts_with("/synthetic/protected")
            );
        }
    }
    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn deterministic_conditions_route_and_fail_over_in_rule_order_with_fitted_output_effort(
) -> Result<(), Box<dyn std::error::Error>> {
    crate::proxy::security::runtime::ensure_security_runtime_for_test();
    use super::{Runtime, Session, Target};
    use crate::{
        database::Database,
        proxy::{server::ProxyServer, ProxyConfig},
    };
    use axum::{response::IntoResponse, routing::post, Json, Router};
    use serde_json::{json, Value};
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let task = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            Router::new().route(
                "/responses",
                post(move |Json(body): Json<Value>| {
                    let tx = tx.clone();
                    async move {
                        let rejected = body["model"] == "b";
                        let _ = tx.send(body).await;
                        if rejected {
                            (http::StatusCode::SERVICE_UNAVAILABLE, "synthetic").into_response()
                        } else {
                            Json(json!({"id":"synthetic", "status":"completed", "output":[]}))
                                .into_response()
                        }
                    }
                }),
            ),
        )
        .await;
    });
    let group: super::RoutingGroup = serde_json::from_value(json!({
        "id":"conditions", "name":"Synthetic rules", "revision":0, "enabled":true,
        "members":[{"id":"a","providerId":"fixture","modelId":"a"},{"id":"b","providerId":"fixture","modelId":"b"},{"id":"c","providerId":"fixture","modelId":"c"}],
        "defaultMemberId":"a","fallbackMemberIds":[],"intentRecognitionEnabled":false,"classifierTarget":null,"classificationBudgetMs":2000,"patience":-1,
        "rules":[{"id":"vision","name":"Vision", "description":"", "enabled":true,"targetMemberId":"b", "fallbackMemberIds":["c"],"useEffort":"max", "conditions":{"tokens":100,"images":true,"effort":"high","agents":["codex"]}}]
    }))?;
    let targets = group
        .members
        .iter()
        .map(|member| {
            Ok(Target {
                provider_id: member.provider_id.clone(),
                model: member.model_id.clone(),
                fixed_effort: None,
                upstream: None,
                effort: crate::services::intent_routing::effort::Capability::parse(
                    &json!({"reasoningLevels":["low","high"],"input_modalities":["text","image"]}),
                ),
                url: format!("http://{address}/responses").parse()?,
                headers: Default::default(),
                official: false,
                credentials: None,
                scheduling: Arc::default(),
            })
        })
        .collect::<Result<Vec<_>, url::ParseError>>()?;
    let runtime = Arc::new(Runtime::default());
    let client = reqwest::Client::builder().no_proxy().build()?;
    let token = runtime.install(
        Session {
            group,
            targets,
            classifier: None,
            client: client.clone(),
            created: Instant::now(),
            bindings: Arc::default(),
        },
        None,
    )?;
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        Arc::new(Database::memory()?),
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = server.start().await?;
    for (asked, expected) in [("high", vec!["b", "c"]), ("low", vec!["a"])] {
        let response=client.post(format!("http://127.0.0.1:{}/intent/v1/responses",info.port)).bearer_auth(&token).header("session-id", format!("synthetic-conditions-{asked}")).json(&json!({
            "model":"vary-auto/conditions", "reasoning":{"effort":asked},"input":[{"role":"user","content":[{"type":"input_text","text":"x".repeat(800)},{"type":"input_image","image_url":"data:image/png;base64,c3ludGhldGlj"}]}]
        })).send().await?;
        assert_eq!(response.status(), http::StatusCode::OK);
        let _: Value = response.json().await?;
        for model in expected {
            let sent = tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv())
                .await?
                .ok_or("missing fixture request")?;
            assert_eq!(sent["model"], model);
            assert_eq!(
                sent["reasoning"]["effort"],
                if model == "a" { "low" } else { "high" }
            );
        }
        let trace = runtime.traces.snapshot();
        assert_eq!(
            trace[0].steps.iter().any(|step| step.kind == Kind::Rule),
            asked == "high"
        );
    }
    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn first_content_timeout_withholds_the_slow_reply_and_patience_retries_only_transient_failures(
) -> Result<(), Box<dyn std::error::Error>> {
    let _security = super::tests::synthetic_security_runtime();
    use super::{scheduling, RoutingGroup, Runtime, Session, Target};
    use crate::{
        database::Database,
        proxy::{server::ProxyServer, ProxyConfig},
    };
    use axum::{body::Body, response::IntoResponse, routing::post, Json, Router};
    use serde_json::{json, Value};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;
    let transient = Arc::new(AtomicUsize::new(0));
    let slow = Arc::new(AtomicUsize::new(0));
    let observed = transient.clone();
    let slow_observed = slow.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, Router::new().route("/responses", post(move |Json(body): Json<Value>| {
            let transient = observed.clone();
            let slow = slow_observed.clone();
            async move {
                if body["model"] == "model-a" && body["input"] == "oversized-gateway-error" {
                    return (http::StatusCode::BAD_GATEWAY, "x".repeat(64 * 1024 + 1)).into_response();
                }
                if body["input"] == "retry" && transient.fetch_add(1, Ordering::SeqCst) < 2 {
                    return (http::StatusCode::SERVICE_UNAVAILABLE, [(http::header::RETRY_AFTER, "1")], "synthetic").into_response();
                }
                if body["model"] == "model-a" {
                    slow.fetch_add(1, Ordering::SeqCst);
                    if body["input"] == "headers" {
                        tokio::time::sleep(Duration::from_secs(3)).await;
                    }
                    let stream = async_stream::stream! {
                        yield Ok::<_, std::io::Error>(bytes::Bytes::from_static(b"data: {\"type\":\"response.created\",\"response\":{\"id\":\"slow\"}}\n\n"));
                        tokio::time::sleep(Duration::from_secs(3)).await;
                        yield Ok(bytes::Bytes::from_static(b"data: {\"type\":\"response.output_text.delta\",\"delta\":\"slow\"}\n\n"));
                    };
                    return ([(http::header::CONTENT_TYPE, "text/event-stream")], Body::from_stream(stream)).into_response();
                }
                ([(http::header::CONTENT_TYPE, "text/event-stream")], "data: {\"type\":\"response.output_text.delta\",\"delta\":\"synthetic-fast\"}\n\ndata: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\"}}\n\n").into_response()
            }
        }))).await;
    });
    let runtime = Arc::new(Runtime::default());
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        Arc::new(Database::memory()?),
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    for (input, off, expected_attempts) in [
        ("timeout", vec![], 2),
        ("headers", vec![], 2),
        ("off", vec!["a"], 1),
        ("oversized-gateway-error", vec![], 2),
        ("retry", vec![], 4),
    ] {
        let group: RoutingGroup = serde_json::from_value(json!({
            "id":"controls","name":"Synthetic","revision":0,"client":"global","enabled":true,
            "members":[{"id":"a","providerId":"a","modelId":"model-a"},{"id":"b","providerId":"b","modelId":"model-b"}],
            "defaultMemberId":"a","fallbackMemberIds":["b"],"intentRecognitionEnabled":false,
            "classifierTarget":null,"classificationBudgetMs":2000,"rules":[],"routing":"ordered",
            "firstToken":1,"patience":3,"off":off
        }))?;
        let targets = group
            .members
            .iter()
            .map(|member| {
                Ok(Target {
                    fixed_effort: None,
                    provider_id: member.provider_id.clone(),
                    model: member.model_id.clone(),
                    upstream: None,
                    effort: Default::default(),
                    url: format!("http://{address}/responses").parse()?,
                    headers: Default::default(),
                    official: false,
                    credentials: None,
                    scheduling: Arc::new(scheduling::Scheduling::new(false)),
                })
            })
            .collect::<Result<Vec<_>, url::ParseError>>()?;
        let token = runtime.install(
            Session {
                group,
                targets,
                classifier: None,
                client: client.clone(),
                created: Instant::now(),
                bindings: Arc::default(),
            },
            None,
        )?;
        let response = tokio::time::timeout(
            Duration::from_secs(8),
            client
                .post(format!(
                    "http://127.0.0.1:{}/intent/v1/responses",
                    info.port
                ))
                .bearer_auth(token)
                .json(&json!({"model":"vary-auto/controls","input":input,"stream":true}))
                .send(),
        )
        .await??;
        assert_eq!(response.status(), http::StatusCode::OK, "{input}");
        let bytes = response.bytes().await?;
        let text = std::str::from_utf8(&bytes)?;
        assert!(text.contains("synthetic-fast"));
        assert!(!text.contains("slow"));
        let row = &runtime.traces.snapshot()[0];
        assert_eq!(
            row.steps
                .iter()
                .filter(|step| step.kind == Kind::Attempt)
                .count(),
            expected_attempts
        );
        assert_eq!(row.state, State::Completed);
        if input == "oversized-gateway-error" {
            assert!(row.steps.iter().any(|step| {
                step.kind == Kind::Rejected && step.candidate == Some(0) && step.status == Some(502)
            }));
        }
    }
    assert_eq!(slow.load(Ordering::SeqCst), 3);
    server.stop().await?;
    task.abort();
    Ok(())
}

#[tokio::test]
#[serial_test::serial]
async fn forwarding_trace_records_fallback_and_usage_without_changing_the_reply(
) -> Result<(), Box<dyn std::error::Error>> {
    crate::proxy::security::runtime::ensure_security_runtime_for_test();
    use super::{scheduling, RoutingGroup, Runtime, Session, Target};
    use crate::{
        database::Database,
        proxy::{server::ProxyServer, ProxyConfig},
    };
    use axum::{response::IntoResponse, routing::post, Json, Router};
    use http::StatusCode;
    use serde_json::{json, Value};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let upstream = tokio::spawn(async move {
        let _ = axum::serve(listener, Router::new().route("/responses", post(|headers: http::HeaderMap, Json(body): Json<Value>| async move {
            if body["model"] == "model-a" {
                (StatusCode::TOO_MANY_REQUESTS, "synthetic-private-upstream-error").into_response()
            } else if body["stream"] == true {
                let terminal = if body["input"] == "synthetic-complete" {
                    "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\"}}\n\n"
                } else { "" };
                ([(http::header::CONTENT_TYPE, "text/event-stream")], format!("data: {{\"type\":\"response.output_text.delta\",\"delta\":\"synthetic\"}}\n\n{terminal}")).into_response()
            } else {
                // Observation must not expand the existing forwarded-header allowlist.
                assert!(headers.get("x-openai-subagent").is_none());
                assert_eq!(body["reasoning"]["effort"], "high");
                Json(json!({"model":"model-b","usage":{"input_tokens":9,"output_tokens":3},"extension":{"retained":true}})).into_response()
            }
        }))).await;
    });
    let group: RoutingGroup = serde_json::from_value(json!({
        "id":"trace-fixture","name":"Trace fixture","revision":0,"client":"global","enabled":true,
        "members":[{"id":"a","providerId":"a","modelId":"model-a"},{"id":"b","providerId":"b","modelId":"model-b"}],
        "defaultMemberId":"a","fallbackMemberIds":["b"],"intentRecognitionEnabled":false,
        "classifierTarget":null,"classificationBudgetMs":2000,"rules":[],"routing":"ordered",
        "sink":true,"levels":["low","max"]
    }))?;
    let targets = group
        .members
        .iter()
        .map(|member| {
            Ok(Target {
                fixed_effort: None,
                provider_id: member.provider_id.clone(),
                model: member.model_id.clone(),
                upstream: None,
                effort: crate::services::intent_routing::effort::Capability::parse(
                    &json!({"reasoningLevels":["low","high"]}),
                ),
                url: format!("http://{address}/responses").parse()?,
                headers: Default::default(),
                official: false,
                credentials: None,
                scheduling: Arc::new(scheduling::Scheduling::new(false)),
            })
        })
        .collect::<Result<Vec<_>, url::ParseError>>()?;
    let runtime = Arc::new(Runtime::default());
    let primary_scheduling = targets[0].scheduling.clone();
    let token = runtime.install(
        Session {
            group,
            targets,
            classifier: None,
            client: reqwest::Client::builder().no_proxy().build()?,
            created: Instant::now(),
            bindings: Arc::default(),
        },
        None,
    )?;
    let server = ProxyServer::new(
        ProxyConfig {
            listen_port: 0,
            ..Default::default()
        },
        Arc::new(Database::memory()?),
        None,
    )
    .with_intent_runtime(runtime.clone());
    let info = server.start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    let reply: Value = client
        .post(format!(
            "http://127.0.0.1:{}/intent/v1/responses",
            info.port
        ))
        .bearer_auth(&token)
        .header("x-openai-subagent", "title_generation")
        .json(&json!({"model":"vary-auto/trace-fixture","input":"synthetic-private-input","reasoning":{"effort":"max"}}))
        .send()
        .await?
        .json()
        .await?;
    assert_eq!(reply["extension"]["retained"], true);
    let rows = runtime.traces.snapshot();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].state, State::Completed);
    assert_eq!(serde_json::to_value(&rows[0])?["kind"], "title_generation");
    assert_eq!(rows[0].input_tokens, Some(9));
    assert_eq!(rows[0].output_tokens, Some(3));
    assert_eq!(
        rows[0]
            .steps
            .iter()
            .filter(|step| step.kind == Kind::Attempt)
            .count(),
        2
    );
    assert!(rows[0]
        .steps
        .iter()
        .any(|step| step.kind == Kind::Rejected && step.status == Some(429)));
    assert!(!serde_json::to_string(&rows)?.contains("synthetic-private"));
    primary_scheduling.succeeded();
    for (input, expected) in [
        ("synthetic-complete", State::Completed),
        ("synthetic-truncated", State::Failed),
    ] {
        let response = client
            .post(format!(
                "http://127.0.0.1:{}/intent/v1/responses",
                info.port
            ))
            .bearer_auth(&token)
            .json(&json!({"model":"vary-auto/trace-fixture","input":input,"stream":true}))
            .send()
            .await?;
        let _ = response.bytes().await?;
        let rows = runtime.traces.snapshot();
        assert_eq!(rows[0].state, expected);
        assert_eq!(rows[0].candidates[0].provider_id, "b");
        assert_eq!(
            rows[0]
                .steps
                .iter()
                .filter(|step| step.kind == Kind::Attempt)
                .count(),
            1
        );
    }
    server.stop().await?;
    upstream.abort();
    Ok(())
}

#[test]
fn completed_gateway_history_survives_a_new_store_with_decisions_and_safe_metadata(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let store = Arc::new(Store::with_history(dir.path().join("history"))?);
    let day = chrono::Local::now().format("%Y-%m-%d").to_string();
    let target = observed_target("synthetic-private-key")?;
    let request = store.begin_with_kind(
        "codex",
        "group/research",
        "Research",
        "ordered",
        Instant::now(),
        Some("compact"),
    );
    request.session("synthetic-private-session", "codex");
    request.plan(vec![store.candidate(&target)], Some(100));
    request.step(Kind::Attempt, Some(0), None);
    assert!(store.history(Some(&day))?.requests.is_empty());
    request.finish(200, State::Completed);
    request.finish(502, State::Failed);
    store.flush_history()?;
    let reopened = Store::with_history(dir.path().join("history"))?;
    assert_eq!(reopened.history_days()?, vec![day.clone()]);
    let history = reopened.history(Some(&day))?;
    assert!(!history.cut);
    assert_eq!(history.requests.len(), 1);
    let row = &history.requests[0];
    assert_eq!(row.state, State::Completed);
    assert_eq!(row.kind.as_deref(), Some("compact"));
    assert_eq!(row.steps.last().map(|s| s.kind), Some(Kind::Completed));
    assert_eq!(row.candidates[0].model, "model-a");
    let json = serde_json::to_string(&history)?;
    for private in [
        "synthetic-private-key",
        "synthetic-private-session",
        "127.0.0.1",
        "authorization",
    ] {
        assert!(!json.contains(private));
    }
    assert!(row.candidates[0].scheduling.upgrade().is_none());
    assert!(reopened.history(Some("../private")).is_err());
    assert!(reopened.history(Some("2026-02-30")).is_err());
    Ok(())
}

#[test]
fn history_failure_never_changes_a_forwarding_observation() -> Result<(), Box<dyn std::error::Error>>
{
    let dir = tempfile::tempdir()?;
    let blocked = dir.path().join("file");
    std::fs::write(&blocked, "synthetic")?;
    let store = Arc::new(Store::with_history(blocked.join("history"))?);
    let request = store.begin("codex", "fixture", "Fixture", "ordered", Instant::now());
    request.finish(200, State::Completed);
    store.flush_history()?;
    assert_eq!(store.snapshot()[0].state, State::Completed);
    assert!(store.history(None).is_err());
    Ok(())
}

#[test]
fn trace_keeps_execution_identity_and_records_the_configured_supplier_id(
) -> Result<(), Box<dyn std::error::Error>> {
    let store = Store::default();
    let mut target = observed_target("synthetic-only")?;
    let public_id = target
        .upstream
        .as_ref()
        .ok_or("synthetic upstream")?
        .id
        .clone();
    target.provider_id = "immutable-owner".into();
    let candidate = store.candidate(&target);
    assert_eq!(candidate.provider_id, "immutable-owner");
    assert_eq!(
        candidate.source_provider_id.as_deref(),
        Some(public_id.as_str())
    );
    let wire = serde_json::to_value(candidate)?;
    assert_eq!(wire["sourceProviderId"], public_id);
    Ok(())
}

#[test]
fn trace_persists_classification_result_and_reads_legacy_history_without_it(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let store = Arc::new(Store::with_history(dir.path().to_path_buf())?);
    let trace = store.begin(
        "codex",
        "vary-auto/smart",
        "Smart",
        "ordered",
        Instant::now(),
    );
    trace.classification("matched", Some("easy"));
    trace.finish(200, State::Completed);
    store.flush_history()?;

    let snapshot = store.snapshot();
    assert_eq!(
        snapshot[0].classification_outcome.as_deref(),
        Some("matched")
    );
    assert_eq!(snapshot[0].classification_result.as_deref(), Some("easy"));

    let day = chrono::Local::now().date_naive().to_string();
    let page = store.history(Some(&day))?;
    assert_eq!(page.requests.len(), 1);
    assert_eq!(
        page.requests[0].classification_outcome.as_deref(),
        Some("matched")
    );
    assert_eq!(
        page.requests[0].classification_result.as_deref(),
        Some("easy")
    );

    let legacy_json = r#"{"id":"legacy","startedAt":1700000000000,"agent":"codex","session":null,"model":"vary-auto/smart","groupName":"Smart","strategy":"ordered","classificationOutcome":"matched","candidates":[],"steps":[],"state":"completed","status":200,"durationMs":10,"firstTokenMs":null,"outputTokensPerSecond":null,"inputTokens":null,"outputTokens":null,"cacheReadTokens":null,"estimatedTokens":null}"#;
    let legacy: Route = serde_json::from_str(legacy_json)?;
    assert_eq!(legacy.classification_outcome.as_deref(), Some("matched"));
    assert_eq!(legacy.classification_result, None);
    Ok(())
}

#[test]
fn daily_counter_metadata_survives_restart_without_live_rows(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("history");
    let store = Arc::new(Store::with_history(root.clone())?);
    for agent in crate::session_manager::access::Agent::ALL {
        let request = store.begin(
            agent.gateway_id(),
            "fixture",
            "Fixture",
            "ordered",
            Instant::now(),
        );
        request.count_group("synthetic-group");
        request.count_group("synthetic-group");
        request.step(Kind::Attempt, None, None);
        request.step(Kind::Attempt, None, None);
        request.step(Kind::Attempt, None, None);
        request.finish(503, State::Failed);
        request.finish(503, State::Failed);
    }
    store.flush_daily_counters()?;
    let saved = store.counters();
    let reopened = Store::with_history(root)?;
    assert!(reopened.snapshot().is_empty());
    assert_eq!(reopened.counters().requests, saved.requests);
    assert_eq!(reopened.counters().rerouted, saved.rerouted);
    assert_eq!(reopened.counters().errors, saved.errors);
    assert_eq!(
        reopened.daily_group_counts().get("synthetic-group"),
        Some(&saved.requests)
    );
    Ok(())
}

#[test]
fn retry_and_rejection_leave_streaming_state_and_clear_active_keys() {
    let store = Arc::new(Store::default());
    let mut first = candidate();
    let provider_id = first.provider_id.clone();
    first.key_id = Some("key-a".into());
    let mut second = candidate();
    second.key_id = Some("key-b".into());
    let request = store.begin("codex", "auto/fixture", "Fixture", "pace", Instant::now());
    request.plan(vec![first, second], None);

    request.step(Kind::Attempt, Some(0), None);
    request.step(Kind::Connected, Some(0), Some(200));
    assert_eq!(store.snapshot()[0].state, State::Streaming);
    assert_eq!(store.key_running(&provider_id, "key-a"), Some(1));

    request.step(Kind::Rejected, Some(0), Some(429));
    assert_eq!(store.snapshot()[0].state, State::Routing);
    assert_eq!(store.key_running(&provider_id, "key-a"), Some(0));

    request.step(Kind::Attempt, Some(1), None);
    assert_eq!(store.snapshot()[0].state, State::Routing);
    assert_eq!(store.key_running(&provider_id, "key-b"), Some(1));

    request.step(Kind::Connected, Some(1), Some(200));
    assert_eq!(store.snapshot()[0].state, State::Streaming);
    request.step(Kind::FirstTokenTimeout, Some(1), None);
    assert_eq!(store.snapshot()[0].state, State::Routing);
    assert_eq!(store.key_running(&provider_id, "key-b"), Some(0));

    request.step(Kind::Connected, Some(1), Some(200));
    assert_eq!(store.snapshot()[0].state, State::Streaming);
    request.step(Kind::Retry, None, None);
    assert_eq!(store.snapshot()[0].state, State::Routing);
}
