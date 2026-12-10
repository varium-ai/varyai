//! Cross-thread Stop request for one tool's lifecycle command.
//!
//! The installer itself runs inside `misc::wait_child_output_watched`; this module
//! only carries the flag that the row's Stop action sets and the blocked wait
//! polls. It is separate from the coordinator slot so a Stop can reach a run that
//! is already holding the lifecycle reservation.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Cross-thread cancel request for one tool's lifecycle command.
#[derive(Clone, Default)]
pub(super) struct CancelFlag(Arc<AtomicBool>);

impl CancelFlag {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub(super) fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    /// True when both handles signal the same run, so a stale guard cannot
    /// unregister a newer attempt for the same tool.
    pub(super) fn same_request(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_flag_is_observable_from_every_clone() {
        let flag = CancelFlag::new();
        let clone = flag.clone();
        assert!(!clone.is_cancelled());
        flag.cancel();
        assert!(clone.is_cancelled());
    }

    #[test]
    fn separate_runs_are_not_the_same_request() {
        let first = CancelFlag::new();
        let second = CancelFlag::new();
        assert!(first.same_request(&first.clone()));
        assert!(!first.same_request(&second));
    }
}
