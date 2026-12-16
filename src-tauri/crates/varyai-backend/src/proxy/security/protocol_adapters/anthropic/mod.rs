//! Disabled native lane; AN1 exposes request inspection without route or history authority.
pub(in crate::proxy::security) mod history;
mod request;
pub(in crate::proxy::security) mod response;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod tests;

#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
pub(in crate::proxy::security) use request::observe_request;
