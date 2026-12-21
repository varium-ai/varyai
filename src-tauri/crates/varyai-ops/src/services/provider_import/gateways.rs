//! Identify generated local gateway entries before building import candidates.
use super::*;

pub(super) struct Gateways {
    ports: HashSet<u16>,
}

impl Default for Gateways {
    fn default() -> Self {
        Self {
            ports: [
                3425,
                15721,
                varyai_backend::proxy::types::DEFAULT_PROXY_PORT,
            ]
            .into_iter()
            .collect(),
        }
    }
}

fn ports(conn: &rusqlite::Connection) -> rusqlite::Result<Vec<u16>> {
    let mut stmt = conn.prepare("SELECT DISTINCT listen_port FROM proxy_config LIMIT 512")?;
    let rows = stmt
        .query_map([], |row| row.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|port| u16::try_from(port).ok().filter(|port| *port != 0))
        .collect())
}

pub(super) fn generated_id(id: &str) -> bool {
    matches!(
        id.to_ascii_lowercase().as_str(),
        "magpie" | "cc-switch" | "cc_switch" | "ccswitch" | "varyai"
    )
}

fn loopback(url: &url::Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(host)) => {
            host.trim_end_matches('.').eq_ignore_ascii_case("localhost")
        }
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => {
            ip.is_loopback() || ip.to_ipv4_mapped().is_some_and(|ip| ip.is_loopback())
        }
        None => false,
    }
}

impl Gateways {
    pub(super) fn load(db: &Database, paths: &ImportPaths) -> Result<Self, String> {
        let mut gateways = Self::default();
        let db_ports = {
            let conn = db.conn.lock().map_err(|_| {
                log::warn!("[ProviderImport] gateways db lock poisoned");
                FAILED
            })?;
            ports(&conn).map_err(|err| {
                log::warn!("[ProviderImport] gateways query proxy_config ports failed: {err}");
                FAILED
            })?
        };
        let db_port_count = db_ports.len();
        gateways.ports.extend(db_ports);
        // Release the application database before reading external configuration.
        let mut magpie_port = None;
        if let Ok(settings) = json_file(&paths.provider_backup.with_file_name("settings.json")) {
            if let Some(port) = settings["port"]
                .as_u64()
                .and_then(|port| u16::try_from(port).ok())
                .filter(|port| *port >= 1024)
            {
                magpie_port = Some(port);
                gateways.ports.insert(port);
            }
        }
        let mut env_port = None;
        if let Ok(address) = std::env::var("MAGPIE_ADDR") {
            if let Ok(url) = url::Url::parse(&format!("http://{address}")) {
                if let Some(port) = url.port().filter(|port| *port != 0) {
                    env_port = Some(port);
                    gateways.ports.insert(port);
                }
            }
        }
        let mut cc_switch_port_count = 0usize;
        if paths.cc_switch.extension().is_some_and(|ext| ext == "db") {
            match rusqlite::Connection::open_with_flags(
                &paths.cc_switch,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                    | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
            ) {
                Ok(conn) => {
                    if let Err(err) = conn.busy_timeout(std::time::Duration::from_secs(2)) {
                        log::warn!(
                            "[ProviderImport] gateways cc-switch db busy_timeout failed: {err}"
                        );
                    } else {
                        match ports(&conn) {
                            Ok(cc_ports) => {
                                cc_switch_port_count = cc_ports.len();
                                gateways.ports.extend(cc_ports);
                            }
                            Err(err) => {
                                log::warn!(
                                    "[ProviderImport] gateways cc-switch proxy_config query failed: {err}"
                                );
                            }
                        }
                    }
                }
                Err(err) => {
                    log::warn!("[ProviderImport] gateways cc-switch db open failed: {err}");
                }
            }
        }
        log::info!(
            "[ProviderImport] gateways loaded total_ports={} db_port_count={db_port_count} magpie_port={magpie_port:?} env_port={env_port:?} cc_switch_port_count={cc_switch_port_count}",
            gateways.ports.len()
        );
        Ok(gateways)
    }

    pub(super) fn matches_url(&self, raw: &str) -> bool {
        url::Url::parse(raw).is_ok_and(|url| {
            loopback(&url)
                && (url
                    .port_or_known_default()
                    .is_some_and(|port| self.ports.contains(&port))
                    || url.path().starts_with("/connections/")
                    || url.path().starts_with("/codex-menu")
                    || url.path().starts_with("/intent/")
                    || url.path() == "/backend-api/codex")
        })
    }

    pub(super) fn excludes(&self, candidate: &Candidate) -> bool {
        if !matches!(candidate.record.source, UpstreamSource::Api { .. }) {
            return false;
        }
        let generated = candidate.generated_gateway
            || keys(&candidate.record).iter().any(|key| {
                matches!(*key, "PROXY_MANAGED" | "magpie") || key.starts_with("magpie-")
            });
        protocol_endpoints(&candidate.record).values().any(|raw| {
            let url_match = self.matches_url(raw);
            let generated_loopback =
                generated && url::Url::parse(raw).is_ok_and(|url| loopback(&url));
            if url_match || generated_loopback {
                log::info!(
                    "[ProviderImport] gateway rule matched ref={} url={} url_match={url_match} generated_loopback={generated_loopback}",
                    candidate.reference,
                    safe_url(raw)
                );
            }
            url_match || generated_loopback
        })
    }
}
