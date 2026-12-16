//! Direct native Gemini adapters; authority still comes only from handler admission.
pub(in crate::proxy::security) mod history;
pub(in crate::proxy::security) mod request;
pub(in crate::proxy::security) mod response;
#[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
mod tests;
