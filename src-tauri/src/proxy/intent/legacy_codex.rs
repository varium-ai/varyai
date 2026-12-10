//! Recover a dropped provider qualifier on the authenticated legacy Codex menu.
use super::{continuation, scopes, trace, Menu, Runtime, Session};
use http::HeaderMap;
use serde_json::Value;
use std::sync::Arc;

pub(super) const CONSUMER: &str = "local-codex";

pub(super) fn session_id<'a>(headers: &'a HeaderMap, body: &'a Value) -> Option<&'a str> {
    let id = trace::history_client_id("codex", headers, body).ok()??;
    // The continuation store uses the existing affinity key when one is present.
    if super::identity::named(headers).is_some_and(|name| name != id)
        || headers.contains_key("x-claude-code-agent-id")
    {
        return None;
    }
    Some(id)
}

impl Runtime {
    pub(in crate::proxy) async fn recover_legacy_codex_model(
        &self,
        menu: &Menu,
        model: &str,
        headers: &HeaderMap,
        body: &Value,
    ) -> Option<(String, Arc<Session>)> {
        if model.is_empty() || model.contains('/') || trace::is_side_request(headers) {
            return None;
        }
        let id = session_id(headers, body)?;
        let candidates = || {
            menu.groups.iter().filter(|(alias, session)| {
                session.group.is_direct_model()
                    && alias.starts_with("vary-provider/")
                    && matches!(session.targets.as_slice(), [target] if target.model == model)
                    && session.menu_targets().next().is_some()
            })
        };
        let mut matched = None;
        let store = self.continuations.try_read().ok()?.clone();
        if let Some(store) = store {
            let conversation = continuation::hash("conversation", id);
            let key = continuation::hash("session", id);
            for (alias, session) in candidates() {
                let scope = scopes::continuation_scope(CONSUMER, session)?;
                let Some(owner) = store.session_owner(scope, conversation.clone(), &key) else {
                    continue;
                };
                let owner = owner?;
                let target = session.targets.first()?;
                if matched.is_some()
                    || (target.continuation_destination().as_deref() != Some(owner.as_str())
                        && target.legacy_continuation_destination().as_deref()
                            != Some(owner.as_str()))
                {
                    return None;
                }
                matched = Some((alias.clone(), session.clone()));
            }
        }
        let (alias, session) = if let Some(matched) = matched {
            matched
        } else {
            // Check only for an exact published selector for the saved thread.
            // Codex may resume a conversation after the continuation record expires.
            candidates().next()?;
            let config = self.native.codex_config_path()?;
            let thread = id.to_owned();
            let selector = tokio::task::spawn_blocking(move || {
                crate::codex_state_db::saved_legacy_selector(&config, &thread)
            })
            .await
            .ok()??;
            let (_, resolved) = self.native.policy_model(&selector).ok()?;
            candidates()
                .find(|(alias, _)| alias.as_str() == resolved)
                .map(|(alias, session)| (alias.clone(), session.clone()))?
        };
        // A newer observed selection must agree with the retained owner.
        let routes = self.session_models.try_read().ok()?;
        if let Some(last) = routes.get(&(CONSUMER.to_owned(), id.to_owned())) {
            let last = menu.resolve_group_entry(last.as_deref()?)?;
            if last.1.group.id != session.group.id {
                return None;
            }
        }
        Some((alias, session))
    }
}
