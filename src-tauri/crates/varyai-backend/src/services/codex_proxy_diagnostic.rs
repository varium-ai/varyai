//! Shared `Snapshot` DTO and loopback origin parser for Codex proxy diagnostics.
//!
//! Full environment/system-proxy discovery and health probing live in
//! `varyai_ops::services::codex_proxy_diagnostic`.

/// Only a verified owner can construct a snapshot; its key contains no plaintext config.
#[derive(Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub target: String,
    pub respect_system_proxy: bool,
    pub fingerprint: [u8; 32],
}

impl Snapshot {
    pub fn matches_listener(&self, address: &str, port: u16) -> bool {
        address
            .parse::<std::net::IpAddr>()
            .ok()
            .filter(|ip| ip.is_loopback())
            .is_some_and(|ip| {
                self.target == format!("http://{}", std::net::SocketAddr::new(ip, port))
            })
    }
}

pub fn proxy_url(raw: &str) -> Option<url::Url> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > 4096 {
        return None;
    }
    let url = if raw.contains("://") {
        url::Url::parse(raw)
    } else {
        url::Url::parse(&format!("http://{raw}"))
    }
    .ok()?;
    if !matches!(
        url.scheme(),
        "http" | "https" | "socks4" | "socks4a" | "socks5" | "socks5h"
    ) || url.host_str().is_none()
    {
        return None;
    }
    Some(url)
}

pub fn origin(raw: &str, loopback: bool) -> Option<String> {
    let url = proxy_url(raw)?;
    let host = url.host_str()?;
    if loopback
        && (url.scheme() != "http"
            || !host
                .trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback()))
    {
        return None;
    }
    let port = url
        .port_or_known_default()
        .or_else(|| url.scheme().starts_with("socks").then_some(1080))?;
    if port == 0 {
        return None;
    }
    Some(format!("{}://{}:{port}", url.scheme(), host))
}
