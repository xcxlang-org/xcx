use super::runtime::QuietRuntime;
use futures_util::{StreamExt, stream::{BoxStream, once}};
use hickory_resolver::{ConnectionProvider, PoolContext, config::{ConnectionConfig, ProtocolConfig, ResolverOpts}};
use hickory_resolver::net::{NetError, tcp::TcpClientStream, udp::UdpClientStream, xfer::{DnsExchange, DnsHandle, FirstAnswer}};
use hickory_resolver::proto::{ProtoError, op::{DnsRequest, DnsResponse, ResponseCode}, rr::{Record, RecordType}};
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::{Instant, timeout};

#[cfg(test)]
#[path = "../../../../../tests/mail_m3b/scoped_dns_routes.rs"]
mod scoped_dns_routes;

const COPY_ALLOWANCE: usize = 16 * 1024 * 1024;

fn capacity(limit: usize) -> NetError { NetError::Proto(ProtoError::MaxBufferSizeExceeded(limit)) }

fn validate(response: DnsResponse) -> Result<DnsResponse, NetError> {
    let addresses = response.answers.iter().filter(|record| matches!(record.record_type(), RecordType::A | RecordType::AAAA)).count();
    if addresses > super::ANSWER_LIMIT { return Err(capacity(super::ANSWER_LIMIT * std::mem::size_of::<std::net::SocketAddr>())); }
    if response.truncation || response.contains_answer() || !matches!(response.response_code, ResponseCode::NoError | ResponseCode::NXDomain) {
        return Ok(response);
    }
    let nameservers = response.authorities.iter().filter(|record| record.record_type() == RecordType::NS).count();
    let glue = response.additionals.iter().filter(|record| matches!(record.record_type(), RecordType::A | RecordType::AAAA)).count();
    let owned_record = std::mem::size_of::<Record>() + 512;
    let projected = nameservers.checked_mul(glue)
        .and_then(|copies| copies.checked_mul(3 * owned_record))
        .and_then(|bytes| nameservers.checked_mul(4 * owned_record).and_then(|metadata| bytes.checked_add(metadata)));
    if projected.is_none_or(|bytes| bytes > COPY_ALLOWANCE) { return Err(capacity(COPY_ALLOWANCE)); }
    Ok(response)
}

#[derive(Clone)]
pub struct CheckedProvider {
    runtime: QuietRuntime,
    endpoints: Arc<[SocketAddr]>,
}

impl CheckedProvider {
    pub fn new(runtime: QuietRuntime, endpoints: &[SocketAddr]) -> Self {
        Self { runtime, endpoints: Arc::from(endpoints) }
    }
}

#[derive(Clone)]
pub enum CheckedConnection {
    Open(DnsExchange<QuietRuntime>),
    Routed(Arc<ServerRoutes>),
}

pub struct ServerRoutes {
    endpoints: Vec<SocketAddr>,
    config: ConnectionConfig,
    options: ResolverOpts,
    runtime: QuietRuntime,
}

impl ServerRoutes {
    async fn open(&self, endpoint: SocketAddr, timeout: Duration) -> Result<DnsExchange<QuietRuntime>, NetError> {
        match &self.config.protocol {
            ProtocolConfig::Udp => Ok(UdpClientStream::builder(endpoint, self.runtime.clone())
                .with_timeout(Some(timeout))
                .with_os_port_selection(self.options.os_port_selection)
                .avoid_local_ports(Arc::clone(&self.options.avoid_local_udp_ports))
                .with_bind_addr(self.config.bind_addr)
                .exchange()),
            ProtocolConfig::Tcp => TcpClientStream::exchange(
                endpoint, self.config.bind_addr, timeout, Some(self.options.max_active_requests), self.runtime.clone(),
            ).await,
        }
    }

    async fn query(&self, request: DnsRequest) -> Result<DnsResponse, NetError> {
        let deadline = Instant::now() + self.options.timeout;
        let mut last_error = NetError::NoConnections;
        for (index, &endpoint) in self.endpoints.iter().enumerate() {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let route_timeout = remaining / (self.endpoints.len() - index) as u32;
            if route_timeout.is_zero() { return Err(NetError::Timeout); }
            let result = timeout(route_timeout, async {
                let connection = self.open(endpoint, route_timeout).await?;
                connection.send(request.clone()).first_answer().await.and_then(validate)
            }).await.unwrap_or(Err(NetError::Timeout));
            match result {
                Err(error @ (NetError::Io(_) | NetError::NoConnections | NetError::Timeout)) => last_error = error,
                outcome => return outcome,
            }
        }
        Err(last_error)
    }
}

impl ConnectionProvider for CheckedProvider {
    type Conn = CheckedConnection;
    type FutureConn = Pin<Box<dyn Future<Output = Result<Self::Conn, NetError>> + Send>>;
    type RuntimeProvider = QuietRuntime;

    fn new_connection(&self, address: IpAddr, config: &ConnectionConfig, context: &PoolContext) -> Result<Self::FutureConn, NetError> {
        let endpoints: Vec<_> = self.endpoints.iter().copied()
            .filter(|endpoint| endpoint.ip() == address && endpoint.port() == config.port)
            .collect();
        let routes = ServerRoutes { endpoints, config: config.clone(), options: context.options.clone(), runtime: self.runtime.clone() };
        Ok(Box::pin(async move {
            match routes.endpoints.as_slice() {
                [] => Err(NetError::NoConnections),
                &[endpoint] => routes.open(endpoint, routes.options.timeout).await.map(CheckedConnection::Open),
                _ => Ok(CheckedConnection::Routed(Arc::new(routes))),
            }
        }))
    }

    fn runtime_provider(&self) -> &Self::RuntimeProvider { &self.runtime }
}

impl DnsHandle for CheckedConnection {
    type Response = BoxStream<'static, Result<DnsResponse, NetError>>;
    type Runtime = QuietRuntime;

    fn send(&self, request: DnsRequest) -> Self::Response {
        match self {
            Self::Open(connection) => connection.send(request).map(|response| response.and_then(validate)).boxed(),
            Self::Routed(routes) => {
                let routes = Arc::clone(routes);
                once(async move { routes.query(request).await }).boxed()
            }
        }
    }
}
