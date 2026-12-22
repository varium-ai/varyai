//! Fixed-field connection diagnostics. No paths, native payloads or error text.
use super::shared::Edition;
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Ready,
    Waiting,
    Failed,
}

type Observation = (Outcome, Option<i32>, Instant);
type Observations = HashMap<(&'static str, &'static str), Observation>;

fn should_emit(
    previous: Option<&Observation>,
    outcome: Outcome,
    code: Option<i32>,
    now: Instant,
) -> bool {
    previous.is_none_or(|(old, old_code, at)| {
        *old != outcome || *old_code != code || now.duration_since(*at) >= Duration::from_secs(30)
    })
}

pub(crate) fn record(edition: Edition, stage: &'static str, outcome: Outcome, code: Option<i32>) {
    static LAST: OnceLock<Mutex<Observations>> = OnceLock::new();
    let now = Instant::now();
    let Ok(mut last) = LAST.get_or_init(Mutex::default).lock() else {
        return;
    };
    let key = (edition.app(), stage);
    if !should_emit(last.get(&key), outcome, code, now) {
        return;
    }
    last.insert(key, (outcome, code, now));
    drop(last);
    let outcome = match outcome {
        Outcome::Ready => "ready",
        Outcome::Waiting => "waiting",
        Outcome::Failed => "failed",
    };
    if outcome == "failed" {
        log::warn!(
            "[TraeBridge] app={} stage={stage} outcome={outcome} os_code={code:?}",
            edition.app()
        );
    } else {
        log::info!(
            "[TraeBridge] app={} stage={stage} outcome={outcome} os_code={code:?}",
            edition.app()
        );
    }
}

pub(super) fn edition_for_directory(path: &std::path::Path) -> Option<Edition> {
    match path.file_name()?.to_str()? {
        "trae-bridge" => Some(Edition::China),
        "trae-intl-bridge" => Some(Edition::International),
        _ => None,
    }
}

pub(super) fn native_rejection(error: &serde_json::Value) -> (&'static str, Option<i32>) {
    match error.as_str() {
        Some("sign_in_required") => ("sign_in_required", None),
        Some("foreign_model_conflict") => ("foreign_model_conflict", None),
        Some("unsupported_ide_version") => ("unsupported_ide_version", None),
        Some("model_recovery_unavailable") => ("model_recovery_unavailable", None),
        Some(message) => {
            if let Some((operation, code)) = message.split_once(':') {
                let stage = match operation {
                    "model_add_failed" => "model_add",
                    "model_update_failed" => "model_update",
                    "model_remove_failed" => "model_remove",
                    "model_restore_failed" => "model_restore",
                    _ => return ("helper_rejected", None),
                };
                return (stage, code.parse().ok());
            }
            ("helper_rejected", None)
        }
        None => ("helper_rejected", None),
    }
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
pub(super) fn helper_diagnostic(line: &str) -> Option<(&'static str, &'static str)> {
    let line = line.strip_prefix("VARYAI_TRAE_DIAG stage=")?;
    let (stage, reason) = line.split_once(" reason=")?;
    let stage = match stage {
        "startup" => "startup",
        "chat_bootstrap" => "chat_bootstrap",
        "target_discovery" => "target_discovery",
        "pipe_server" => "pipe_server",
        _ => return None,
    };
    let reason = match reason {
        "connection_refused" => "connection_refused",
        "access_denied" => "access_denied",
        "address_in_use" => "address_in_use",
        "connection_timeout" => "connection_timeout",
        "connection_failed" => "connection_failed",
        "invalid_endpoint" => "invalid_endpoint",
        "native_command_failed" => "native_command_failed",
        "native_command_timeout" => "native_command_timeout",
        "native_pipe_closed" => "native_pipe_closed",
        "unsupported_agent_version" => "unsupported_agent_version",
        "unsupported_ide_version" => "unsupported_ide_version",
        "chat_window_unavailable" => "chat_window_unavailable",
        "helper_unavailable" => "helper_unavailable",
        _ => return None,
    };
    Some((stage, reason))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn connection_diagnostics_deduplicate_repeats_but_keep_transitions() {
        let now = Instant::now();
        let old = (Outcome::Waiting, None, now);
        assert!(!should_emit(
            Some(&old),
            Outcome::Waiting,
            None,
            now + Duration::from_secs(2)
        ));
        assert!(should_emit(Some(&old), Outcome::Failed, Some(5), now));
        assert!(should_emit(Some(&old), Outcome::Ready, None, now));
        assert!(should_emit(
            Some(&old),
            Outcome::Waiting,
            None,
            now + Duration::from_secs(30)
        ));
    }
    #[test]
    fn native_rejection_never_returns_private_native_text() {
        assert_eq!(
            native_rejection(&serde_json::json!("synthetic-private-token-and-path")),
            ("helper_rejected", None)
        );
        assert_eq!(
            native_rejection(&serde_json::json!("model_add_failed:403")),
            ("model_add", Some(403))
        );
        assert_eq!(
            native_rejection(&serde_json::json!("private:403")),
            ("helper_rejected", None)
        );
        assert_eq!(
            native_rejection(&serde_json::json!({"private":true})),
            ("helper_rejected", None)
        );
        for (name, edition) in [
            ("trae-bridge", Edition::China),
            ("trae-intl-bridge", Edition::International),
        ] {
            assert_eq!(
                edition_for_directory(std::path::Path::new(name)),
                Some(edition)
            );
        }
    }
    #[test]
    fn helper_diagnostic_rejects_raw_stderr_and_unknown_fields() {
        assert_eq!(
            helper_diagnostic("VARYAI_TRAE_DIAG stage=startup reason=connection_timeout"),
            Some(("startup", "connection_timeout"))
        );
        assert_eq!(helper_diagnostic("synthetic-private-token"), None);
        assert_eq!(
            helper_diagnostic("VARYAI_TRAE_DIAG stage=startup reason=synthetic-private-token"),
            None
        );
        assert_eq!(
            helper_diagnostic("VARYAI_TRAE_DIAG stage=private reason=connection_timeout"),
            None
        );
    }
}
