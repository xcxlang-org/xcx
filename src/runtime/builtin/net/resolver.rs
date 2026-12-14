use std::error::Error;
use std::fmt;
use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::Arc;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use tokio::sync::Semaphore;

use super::address_policy::check_address;

const CONCURRENT_LOOKUPS: usize = 2;
const ADDRESS_LIMIT: usize = 64;

type LookupResult = Result<Vec<SocketAddr>, Box<dyn Error + Send + Sync>>;

#[derive(Debug)]
pub(super) struct ResolveFailure(pub(super) &'static str);

impl fmt::Display for ResolveFailure {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(self.0)
    }
}

impl Error for ResolveFailure {}

pub(super) struct HttpResolver {
    queries: Arc<Semaphore>,
}

impl Default for HttpResolver {
    fn default() -> Self {
        Self { queries: Arc::new(Semaphore::new(CONCURRENT_LOOKUPS)) }
    }
}

impl HttpResolver {
    fn lookup(&self, lookup: impl FnOnce() -> LookupResult + Send + 'static) -> Resolving {
        let queries = Arc::clone(&self.queries);
        Box::pin(async move {
            let permit = queries.try_acquire_owned().map_err(|_| ResolveFailure("HTTP DNS capacity exhausted"))?;
            let addresses = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                lookup()
            }).await.map_err(|_| ResolveFailure("HTTP DNS resolution was interrupted"))??;
            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}

impl Resolve for HttpResolver {
    fn resolve(&self, name: Name) -> Resolving {
        self.lookup(move || resolve_system(name.as_str()))
    }
}

fn resolve_system(host: &str) -> LookupResult {
    let addresses = (host, 0).to_socket_addrs().map_err(|_| ResolveFailure("HTTP DNS resolution failed"))?;
    let mut checked = Vec::new();
    for address in addresses {
        check_address(address.ip())?;
        if checked.len() == ADDRESS_LIMIT {
            return Err(ResolveFailure("HTTP DNS address limit exceeded").into());
        }
        checked.push(address);
    }
    if checked.is_empty() {
        return Err(ResolveFailure("HTTP DNS resolution returned no addresses").into());
    }
    Ok(checked)
}

#[cfg(test)]
#[path = "../../../../tests/network_qualification/http_system_dns_shutdown.rs"]
mod shutdown_tests;
