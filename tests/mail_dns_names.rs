use hickory_resolver::proto::{op::Message, rr::{RData, Record, RecordType, rdata::{A, AAAA}}};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};
use xcx::runtime::builtin::mail::config::SecurityMode;
use xcx::runtime::builtin::mail::resolver::{RelayResolver, ResolverSettings};
use xcx::runtime::builtin::mail::transport::ConnectionTarget;

const WAIT: Duration = Duration::from_secs(4);

fn resolve(host: &str, expected_name: &str, search: &[&str], ndots: usize) {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        tokio::time::timeout(WAIT, async {
            let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let settings = ResolverSettings::new(&[socket.local_addr().unwrap()], search, b"", ndots).unwrap();
            let expected_name = expected_name.to_owned();
            let server = tokio::spawn(async move {
                let mut buffer = [0; 1232];
                for (kind, address) in [
                    (RecordType::A, RData::A(A(Ipv4Addr::LOCALHOST))),
                    (RecordType::AAAA, RData::AAAA(AAAA(Ipv6Addr::LOCALHOST))),
                ] {
                    let (length, peer) = socket.recv_from(&mut buffer).await.unwrap();
                    let mut request = Message::from_vec(&buffer[..length]).unwrap();
                    let query = request.queries.pop().unwrap();
                    assert_eq!(query.query_type(), kind);
                    assert_eq!(query.name().to_ascii(), expected_name);
                    let mut response = Message::response(request.metadata.id, request.metadata.op_code);
                    response.metadata.recursion_available = true;
                    response.add_answer(Record::from_rdata(query.name().clone(), 60, address));
                    response.add_query(query);
                    socket.send_to(&response.to_vec().unwrap(), peer).await.unwrap();
                }
            });
            let result = RelayResolver::new(settings, WAIT).unwrap()
                .resolve(host, 2525, SecurityMode::PlaintextLoopback).await.unwrap();
            assert_eq!(result.addresses(), [SocketAddr::from((Ipv4Addr::LOCALHOST, 2525)), SocketAddr::from((Ipv6Addr::LOCALHOST, 2525))]);
            server.await.unwrap();
        }).await.expect("owned DNS exchange must finish");
    });
}

#[test]
fn valid_relay_name_is_queried_when_a_search_expansion_is_too_long() {
    let host = ["a".repeat(60), "b".repeat(60), "c".repeat(60), "d".repeat(60)].join(".");
    let absolute = format!("{host}.");
    resolve(&host, &absolute, &["fixture.example.com"], 1);
    resolve(&host, &absolute, &["fixture.example.com"], 15);
    resolve(&host, &format!("{host}.example."), &["fixture.example.com", "example"], 15);
}

#[test]
fn rooted_maximum_length_name_works_as_a_dns_query_and_tls_identity() {
    let host = ["a".repeat(63), "b".repeat(63), "c".repeat(63), "d".repeat(61)].join(".") + ".";
    assert_eq!(host.len(), 254);
    resolve(&host, &host, &["fixture.example.com"], 1);
    let peer = SocketAddr::from((Ipv4Addr::LOCALHOST, 465));
    assert!(ConnectionTarget::new(peer, &host, SecurityMode::Implicit).is_ok());
}

#[test]
fn truncated_udp_answers_are_resolved_through_the_configured_tcp_endpoint() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        tokio::time::timeout(WAIT, async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let endpoint = listener.local_addr().unwrap();
            let socket = UdpSocket::bind(endpoint).await.unwrap();
            let udp = tokio::spawn(async move {
                let mut buffer = [0; 1232];
                loop {
                    let (length, peer) = socket.recv_from(&mut buffer).await.unwrap();
                    let mut request = Message::from_vec(&buffer[..length]).unwrap();
                    let mut response = Message::response(request.metadata.id, request.metadata.op_code);
                    response.metadata.truncation = true;
                    response.add_query(request.queries.pop().unwrap());
                    socket.send_to(&response.to_vec().unwrap(), peer).await.unwrap();
                }
            });
            let tcp = tokio::spawn(async move {
                let (mut stream, _) = listener.accept().await.unwrap();
                for (kind, address) in [
                    (RecordType::A, RData::A(A(Ipv4Addr::LOCALHOST))),
                    (RecordType::AAAA, RData::AAAA(AAAA(Ipv6Addr::LOCALHOST))),
                ] {
                    let length = stream.read_u16().await.unwrap();
                    let mut bytes = vec![0; length as usize];
                    stream.read_exact(&mut bytes).await.unwrap();
                    let mut request = Message::from_vec(&bytes).unwrap();
                    let query = request.queries.pop().unwrap();
                    assert_eq!(query.query_type(), kind);
                    let mut response = Message::response(request.metadata.id, request.metadata.op_code);
                    response.metadata.recursion_available = true;
                    response.add_answer(Record::from_rdata(query.name().clone(), 60, address));
                    response.add_query(query);
                    let bytes = response.to_vec().unwrap();
                    stream.write_u16(bytes.len() as u16).await.unwrap();
                    stream.write_all(&bytes).await.unwrap();
                }
            });
            let settings = ResolverSettings::new(&[endpoint], &[], b"", 1).unwrap();
            let result = RelayResolver::new(settings, WAIT).unwrap()
                .resolve("relay.fixture.example.com.", 2525, SecurityMode::PlaintextLoopback).await.unwrap();
            assert_eq!(result.addresses(), [SocketAddr::from((Ipv4Addr::LOCALHOST, 2525)), SocketAddr::from((Ipv6Addr::LOCALHOST, 2525))]);
            tcp.await.unwrap();
            udp.abort();
            assert!(udp.await.unwrap_err().is_cancelled());
        }).await.expect("owned UDP and TCP DNS exchanges must finish");
    });
}
