//! Lock-free host hook for verifying published history policy revisions inside
//! `varyai-backend::proxy::security::runtime`.
//!
//! Fails closed (`None`) when no runtime policy gate has registered a hook.

use std::sync::OnceLock;

type HistoryPolicyHook = fn(u64, &mut dyn FnMut()) -> bool;

static HISTORY_POLICY_HOOK: OnceLock<HistoryPolicyHook> = OnceLock::new();

/// Register the runtime policy-gate revision check once (idempotent).
pub fn register_history_policy_hook(hook: HistoryPolicyHook) {
    let _ = HISTORY_POLICY_HOOK.set(hook);
}

/// Run `operation` while holding the runtime policy gate at `revision`.
/// Returns `None` (fail closed) if no hook is registered or the revision does not match.
pub fn with_history_policy_revision<T>(revision: u64, operation: impl FnOnce() -> T) -> Option<T> {
    let hook = HISTORY_POLICY_HOOK.get()?;
    let mut op = Some(operation);
    let mut result = None;
    let ran = hook(revision, &mut || {
        if let Some(f) = op.take() {
            result = Some(f());
        }
    });
    ran.then_some(result).flatten()
}
