//! Minimal Doubao Work controller trait & setting keys retained in `varyai-backend`.
//!
//! The full Chromium/CDP audit and checkin runtime lives in `varyai-ops::services::doubao_work`
//! and registers its controller factory at application startup.

use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, OnceLock},
};

pub const ENABLED_KEY: &str = "doubaowork_audit_enabled";
pub const CONSENT_KEY: &str = "doubaowork_local_connection_consent";

pub trait DoubaoWorkController: Send + Sync {
    fn active(&self) -> bool;
    fn enable(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>>;
    fn disable(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>>;
}

struct NoopController;

impl DoubaoWorkController for NoopController {
    fn active(&self) -> bool {
        false
    }

    fn enable(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async {})
    }

    fn disable(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async {})
    }
}

static CONTROLLER_FACTORY: OnceLock<fn() -> Arc<dyn DoubaoWorkController>> = OnceLock::new();

/// Register the runtime Doubao Work controller factory supplied by `varyai-ops` (idempotent).
pub fn register_controller_factory(factory: fn() -> Arc<dyn DoubaoWorkController>) {
    let _ = CONTROLLER_FACTORY.set(factory);
}

/// Construct a controller using the registered factory, falling back to a no-op
/// controller in isolated backend unit tests.
pub fn new_controller() -> Arc<dyn DoubaoWorkController> {
    CONTROLLER_FACTORY.get().map_or_else(
        || Arc::new(NoopController) as Arc<dyn DoubaoWorkController>,
        |f| f(),
    )
}
