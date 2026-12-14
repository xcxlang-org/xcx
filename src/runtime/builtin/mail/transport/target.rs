use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio_rustls::rustls::{ClientConfig, RootCertStore, client::Resumption, pki_types::{DnsName, ServerName}};
use super::{FailureKind, Phase, TransportError};
use super::super::config::SecurityMode;
use crate::mail::policy::{classify, PeerClass};

#[derive(Clone)]
pub struct ConnectionTarget {
    pub(super) endpoint: SocketAddr,
    pub(super) identity: ServerName<'static>,
    pub(super) security: SecurityMode,
}

impl ConnectionTarget {
    pub fn new(endpoint: SocketAddr, identity: &str, security: SecurityMode) -> Result<Self, TransportError> {
        let invalid = || TransportError::new(FailureKind::Configuration, Phase::Configuration);
        crate::mail::policy::host(identity, Some(security == SecurityMode::PlaintextLoopback)).map_err(|_| invalid())?;
        if endpoint.port() == 0 || matches!(endpoint, SocketAddr::V6(address) if address.scope_id() != 0 || address.flowinfo() != 0) {
            return Err(invalid());
        }
        let class = classify(endpoint.ip()).ok_or(TransportError::new(FailureKind::Policy, Phase::PeerInspection))?;
        if security == SecurityMode::PlaintextLoopback && class != PeerClass::Loopback {
            return Err(TransportError::new(FailureKind::Policy, Phase::PeerInspection));
        }
        let identity = match identity.parse::<IpAddr>() {
            Ok(address) => ServerName::IpAddress(address.into()),
            Err(_) => {
                let name = identity.strip_suffix('.').unwrap_or(identity);
                ServerName::DnsName(DnsName::try_from(name.to_owned()).map_err(|_| invalid())?)
            }
        };
        Ok(Self { endpoint, identity, security })
    }

    pub fn inspect(&self, actual: SocketAddr) -> Result<(), TransportError> {
        if actual.port() != self.endpoint.port() || canonical(actual.ip()) != canonical(self.endpoint.ip())
            || matches!(actual, SocketAddr::V6(address) if address.scope_id() != 0 || address.flowinfo() != 0)
        { return Err(TransportError::new(FailureKind::PeerMismatch, Phase::PeerInspection)); }
        let class = classify(actual.ip()).ok_or(TransportError::new(FailureKind::Policy, Phase::PeerInspection))?;
        if self.security == SecurityMode::PlaintextLoopback && class != PeerClass::Loopback {
            return Err(TransportError::new(FailureKind::Policy, Phase::PeerInspection));
        }
        Ok(())
    }
}

fn canonical(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V6(address) => address.to_ipv4_mapped().map_or(IpAddr::V6(address), IpAddr::V4),
        address => address,
    }
}

#[derive(Clone, Copy)]
pub struct OperationTimeouts { pub(super) duration: Duration }

impl OperationTimeouts {
    pub fn new(duration: Duration) -> Result<Self, TransportError> {
        if duration.is_zero() || tokio::time::Instant::now().checked_add(duration).is_none() {
            return Err(TransportError::new(FailureKind::Configuration, Phase::Configuration));
        }
        Ok(Self { duration })
    }
}

impl Default for OperationTimeouts {
    fn default() -> Self { Self { duration: Duration::from_secs(30) } }
}

#[derive(Clone)]
pub struct TlsSettings { pub(super) config: Arc<ClientConfig> }

impl TlsSettings {
    pub fn default_roots() -> Result<Self, TransportError> {
        let mut roots = RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        Self::from_roots(roots)
    }

    pub(super) fn from_roots(roots: RootCertStore) -> Result<Self, TransportError> {
        if roots.is_empty() { return Err(TransportError::new(FailureKind::Configuration, Phase::Configuration)); }
        let mut config = ClientConfig::builder_with_provider(Arc::new(tokio_rustls::rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions().map_err(|_| TransportError::new(FailureKind::Configuration, Phase::Configuration))?
            .with_root_certificates(roots).with_no_client_auth();
        config.resumption = Resumption::disabled();
        Ok(Self { config: Arc::new(config) })
    }
}
