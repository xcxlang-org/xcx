mod connection;
mod peers;
mod runtime;
mod settings;
mod system;

pub use peers::{ValidatedPeers, ANSWER_LIMIT};
pub use settings::ResolverSettings;

use hickory_resolver::Resolver;
use hickory_resolver::config::{ConnectionConfig, NameServerConfig, ResolveHosts, ResolverConfig, ResolverOpts};
use hickory_resolver::net::{DnsError, NetError};
use hickory_resolver::proto::{ProtoError, op::ResponseCode, rr::{Name, RecordType}};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tracing::{instrument::WithSubscriber, subscriber::NoSubscriber};
use crate::mail::policy::DNS_NAME_LIMIT;
use super::config::SecurityMode;
use connection::CheckedProvider;
use runtime::{QuietRuntime, TaskScope};

pub const RESOLVER_BUDGET: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolutionError { Configuration, Capacity, Dns, Policy }

pub(super) enum ResolutionPlan {
    Numeric(ValidatedPeers),
    Name(Arc<ResolverSettings>),
}

impl ResolutionPlan {
    pub fn prepare(
        host: &str,
        port: u16,
        security: SecurityMode,
        load_settings: impl FnOnce() -> Result<ResolverSettings, ResolutionError>,
    ) -> Result<Self, ResolutionError> {
        validate_host(host, port)?;
        if let Ok(address) = host.parse::<IpAddr>() {
            return ValidatedPeers::new([SocketAddr::new(address, port)], security).map(Self::Numeric);
        }
        load_settings().map(Arc::new).map(Self::Name)
    }

    pub async fn endpoint(&self, host: &str, port: u16, security: SecurityMode) -> Result<SocketAddr, ResolutionError> {
        match self {
            Self::Numeric(peers) => Ok(peers.addresses()[0]),
            Self::Name(settings) => {
                let resolver = RelayResolver::with_settings(Arc::clone(settings), Duration::from_secs(30))?;
                let peers = resolver.resolve(host, port, security).await?;
                Ok(peers.addresses()[0])
            }
        }
    }
}

fn validate_host(host: &str, port: u16) -> Result<(), ResolutionError> {
    if port == 0 { return Err(ResolutionError::Configuration); }
    crate::mail::policy::host(host, None).map_err(|_| ResolutionError::Configuration)
}

pub struct RelayResolver {
    resolver: Option<Resolver<CheckedProvider>>,
    settings: Arc<ResolverSettings>,
    tasks: TaskScope,
}

impl RelayResolver {
    pub fn new(settings: ResolverSettings, timeout: Duration) -> Result<Self, ResolutionError> {
        Self::with_settings(Arc::new(settings), timeout)
    }

    fn with_settings(settings: Arc<ResolverSettings>, timeout: Duration) -> Result<Self, ResolutionError> {
        if timeout.is_zero() || tokio::time::Instant::now().checked_add(timeout).is_none() { return Err(ResolutionError::Configuration); }
        let mut nameservers = Vec::new();
        for server in &settings.servers {
            if nameservers.iter().any(|configured: &NameServerConfig| {
                configured.ip == server.ip() && configured.connections.first().is_some_and(|connection| connection.port == server.port())
            }) {
                continue;
            }
            let mut udp = ConnectionConfig::udp();
            let mut tcp = ConnectionConfig::tcp();
            udp.port = server.port();
            tcp.port = server.port();
            nameservers.push(NameServerConfig::new(server.ip(), true, vec![udp, tcp]));
        }
        let config = ResolverConfig::from_name_servers(nameservers);
        let mut options = ResolverOpts::default();
        options.cache_size = 0;
        options.use_hosts_file = ResolveHosts::Never;
        options.num_concurrent_reqs = 1;
        options.max_active_requests = 1;
        options.attempts = 0;
        options.preserve_intermediates = false;
        options.timeout = timeout;
        options.edns_payload_len = 1232;
        let tasks = TaskScope::default();
        let resolver = if settings.servers.is_empty() { None } else {
            Some(tracing::subscriber::with_default(NoSubscriber::default(), || {
                let provider = CheckedProvider::new(QuietRuntime::new(&tasks), &settings.servers);
                Resolver::builder_with_config(config, provider).with_options(options).build()
            }).map_err(|_| ResolutionError::Dns)?)
        };
        Ok(Self { resolver, settings, tasks })
    }

    pub async fn resolve(self, host: &str, port: u16, security: SecurityMode) -> Result<ValidatedPeers, ResolutionError> {
        let result = self.resolve_once(host, port, security).await;
        self.tasks.close().await;
        result
    }

    async fn resolve_once(&self, host: &str, port: u16, security: SecurityMode) -> Result<ValidatedPeers, ResolutionError> {
        validate_host(host, port)?;
        if let Ok(address) = host.parse::<IpAddr>() { return ValidatedPeers::new([SocketAddr::new(address, port)], security); }
        if let Some(addresses) = self.settings.hosts(host, port)? { return ValidatedPeers::new(addresses, security); }
        let rooted = host.ends_with('.');
        let host = host.strip_suffix('.').unwrap_or(host);
        let absolute_first = rooted || host.bytes().filter(|byte| *byte == b'.').count() >= self.settings.ndots;
        let mut candidates = Vec::new();
        if absolute_first { candidates.push(host.to_owned()); }
        if !rooted {
            for suffix in &self.settings.search {
                if host.len() + 1 + suffix.len() <= DNS_NAME_LIMIT {
                    candidates.push(format!("{host}.{suffix}"));
                }
            }
        }
        if !absolute_first { candidates.push(host.to_owned()); }
        for candidate in candidates {
            if let Some(addresses) = self.settings.hosts(&candidate, port)? { return ValidatedPeers::new(addresses, security); }
            if let Some(addresses) = self.lookup(&candidate, port).await? { return ValidatedPeers::new(addresses, security); }
        }
        Err(ResolutionError::Dns)
    }

    async fn lookup(&self, host: &str, port: u16) -> Result<Option<Vec<SocketAddr>>, ResolutionError> {
        let resolver = self.resolver.as_ref().ok_or(ResolutionError::Configuration)?;
        let mut name = Name::from_ascii(host).map_err(|_| ResolutionError::Configuration)?;
        name.set_fqdn(true);
        let mut addresses = Vec::with_capacity(ANSWER_LIMIT);
        let mut nonexistent = false;
        for record_type in [RecordType::A, RecordType::AAAA] {
            match resolver.lookup(name.clone(), record_type).with_subscriber(NoSubscriber::default()).await {
                Ok(lookup) => {
                    if nonexistent { return Err(ResolutionError::Dns); }
                    for record in lookup.answers() {
                        let Some(address) = record.data.ip_addr() else { continue };
                        if addresses.len() == ANSWER_LIMIT { return Err(ResolutionError::Capacity); }
                        addresses.push(SocketAddr::new(address, port));
                    }
                }
                Err(NetError::Dns(DnsError::NoRecordsFound(no_records)))
                    if matches!(no_records.response_code, ResponseCode::NoError | ResponseCode::NXDomain)
                        && (no_records.query.name() == &name || no_records.soa.is_some()) => {
                    if no_records.response_code == ResponseCode::NXDomain {
                        if !addresses.is_empty() { return Err(ResolutionError::Dns); }
                        nonexistent = true;
                    }
                }
                Err(NetError::Proto(ProtoError::MaxBufferSizeExceeded(_))) => return Err(ResolutionError::Capacity),
                Err(_) => return Err(ResolutionError::Dns),
            }
        }
        Ok((!addresses.is_empty()).then_some(addresses))
    }
}
