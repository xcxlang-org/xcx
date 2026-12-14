use std::io::{self, Read};
use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use super::{ResolutionError, ANSWER_LIMIT};

pub const CONFIG_LIMIT: usize = 64 * 1024;
pub const SERVER_LIMIT: usize = 16;
pub const SEARCH_LIMIT: usize = 8;

pub struct ResolverSettings {
    pub(super) servers: Vec<SocketAddr>,
    pub(super) search: Vec<String>,
    pub(super) hosts: Vec<u8>,
    pub(super) ndots: usize,
}

impl ResolverSettings {
    pub fn new(servers: &[SocketAddr], search: &[&str], hosts: &[u8], ndots: usize) -> Result<Self, ResolutionError> {
        if servers.len() > SERVER_LIMIT || search.len() > SEARCH_LIMIT || hosts.len() > CONFIG_LIMIT { return Err(ResolutionError::Capacity); }
        if ndots > 15 || servers.iter().any(|server| server.port() == 0 || server.ip().is_unspecified() || server.ip().is_multicast()) {
            return Err(ResolutionError::Configuration);
        }
        std::str::from_utf8(hosts).map_err(|_| ResolutionError::Configuration)?;
        let mut domains = Vec::new();
        for domain in search {
            crate::mail::policy::domain(domain).map_err(|_| ResolutionError::Configuration)?;
            domains.push(domain.trim_end_matches('.').to_owned());
        }
        let mut endpoints = Vec::with_capacity(servers.len());
        for &server in servers {
            if !endpoints.contains(&server) { endpoints.push(server); }
        }
        Ok(Self { servers: endpoints, search: domains, hosts: hosts.to_vec(), ndots })
    }

    pub fn system() -> Result<Self, ResolutionError> { super::system::load() }

    pub fn parse_unix(config: &[u8], hosts: &[u8]) -> Result<Self, ResolutionError> {
        if config.len() > CONFIG_LIMIT { return Err(ResolutionError::Capacity); }
        let config = std::str::from_utf8(config).map_err(|_| ResolutionError::Configuration)?;
        let mut servers = Vec::new();
        let mut search = Vec::new();
        let mut ndots = 1;
        for line in config.lines() {
            let mut parts = line.split(['#', ';']).next().unwrap_or("").split_whitespace();
            match parts.next() {
                Some("nameserver") => {
                    if servers.len() == SERVER_LIMIT { return Err(ResolutionError::Capacity); }
                    let address = parts.next().ok_or(ResolutionError::Configuration)?.parse::<IpAddr>().map_err(|_| ResolutionError::Configuration)?;
                    servers.push(SocketAddr::new(address, 53));
                }
                Some("search" | "domain") => {
                    search.clear();
                    for domain in parts {
                        if search.len() == SEARCH_LIMIT { return Err(ResolutionError::Capacity); }
                        search.push(domain);
                    }
                }
                Some("options") => {
                    for option in parts {
                        if let Some(value) = option.strip_prefix("ndots:") {
                            ndots = value.parse().map_err(|_| ResolutionError::Configuration)?;
                        }
                    }
                }
                _ => {}
            }
        }
        Self::new(&servers, &search, hosts, ndots)
    }

    pub(super) fn hosts(&self, host: &str, port: u16) -> Result<Option<Vec<SocketAddr>>, ResolutionError> {
        let mut found = Vec::new();
        let source = std::str::from_utf8(&self.hosts).map_err(|_| ResolutionError::Configuration)?.trim_start_matches('\u{feff}');
        for line in source.lines() {
            let mut parts = line.split('#').next().unwrap_or("").split_whitespace();
            let Some(address) = parts.next() else { continue };
            if !parts.any(|name| name.trim_end_matches('.').eq_ignore_ascii_case(host.trim_end_matches('.'))) { continue; }
            let address = address.parse::<IpAddr>().map_err(|_| ResolutionError::Configuration)?;
            if found.len() == ANSWER_LIMIT { return Err(ResolutionError::Capacity); }
            found.push(SocketAddr::new(address, port));
        }
        Ok((!found.is_empty()).then_some(found))
    }
}

pub(super) fn read_config(path: &Path, missing_allowed: bool) -> Result<Vec<u8>, ResolutionError> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)] {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = match options.open(path) {
        Ok(file) => file,
        Err(error) if missing_allowed && error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(ResolutionError::Configuration),
    };
    if !file.metadata().map_err(|_| ResolutionError::Configuration)?.is_file() { return Err(ResolutionError::Configuration); }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(CONFIG_LIMIT + 1).map_err(|_| ResolutionError::Capacity)?;
    file.take((CONFIG_LIMIT + 1) as u64).read_to_end(&mut bytes).map_err(|_| ResolutionError::Configuration)?;
    if bytes.len() > CONFIG_LIMIT { return Err(ResolutionError::Capacity); }
    Ok(bytes)
}
