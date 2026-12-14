use super::{CheckedConnection, CheckedProvider, ConnectionConfig, ConnectionProvider, PoolContext, QuietRuntime, ResolverOpts, SocketAddr};
use crate::runtime::builtin::mail::resolver::runtime::TaskScope;
use hickory_resolver::TlsConfig;

#[test]
fn udp_and_tcp_route_the_same_dns_address_on_each_configured_interface() {
    let first: SocketAddr = "[fe80::53%17]:53".parse().unwrap();
    let second: SocketAddr = "[fe80::53%18]:53".parse().unwrap();
    let other_port: SocketAddr = "[fe80::53%19]:5353".parse().unwrap();
    let tasks = TaskScope::default();
    let provider = CheckedProvider::new(QuietRuntime::new(&tasks), &[first, second, other_port]);
    let context = PoolContext::new(ResolverOpts::default(), TlsConfig::new().unwrap());
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        for config in [ConnectionConfig::udp(), ConnectionConfig::tcp()] {
            let connection = provider.new_connection(first.ip(), &config, &context).unwrap().await.unwrap();
            let CheckedConnection::Routed(routes) = connection else { panic!("expected separate DNS routes"); };
            assert_eq!(routes.endpoints, [first, second]);
        }
    });
}
