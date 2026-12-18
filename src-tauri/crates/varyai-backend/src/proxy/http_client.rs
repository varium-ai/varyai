#[allow(unused_imports)]
pub use varyai_proxy_core::http_client::*;

use std::time::Duration;

pub(super) async fn send_routed(
    request: reqwest::RequestBuilder,
    streaming: bool,
) -> Result<reqwest::Response, super::ProxyError> {
    if streaming {
        varyai_proxy_core::http_client::send_forwarding(request, None)
            .await
            .map_err(Into::into)
    } else {
        send_with_header_timeout(request.timeout(UPSTREAM_HEADER_WAIT), UPSTREAM_HEADER_WAIT).await
    }
}

/// Dropping the header timer after send completes leaves the body free to stream.
pub async fn send_with_header_timeout(
    request: reqwest::RequestBuilder,
    wait: Duration,
) -> Result<reqwest::Response, super::ProxyError> {
    varyai_proxy_core::http_client::send_with_header_timeout(request, wait)
        .await
        .map_err(Into::into)
}
