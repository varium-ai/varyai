//! Disabled native lane; AN1 exposes request inspection without route or history authority.
pub mod history;
pub mod request;
pub mod response;

pub use request::observe_request;
