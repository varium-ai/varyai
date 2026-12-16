#[allow(unused_imports)]
pub use varyai_proxy_core::http_client::*;

use std::time::Duration;

/// Dropping the header timer after send completes leaves the body free to stream.
pub async fn send_with_header_timeout(
    request: reqwest::RequestBuilder,
    wait: Duration,
) -> Result<reqwest::Response, super::ProxyError> {
    varyai_proxy_core::http_client::send_with_header_timeout(request, wait)
        .await
        .map_err(Into::into)
}
