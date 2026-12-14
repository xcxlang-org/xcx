use hickory_resolver::proto::{op::Message, rr::{RData, Record, RecordType, rdata::{A, AAAA}}};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV6};
use std::time::Duration;
use tokio::net::UdpSocket;
use xcx::runtime::builtin::mail::config::SecurityMode;
use xcx::runtime::builtin::mail::resolver::{ANSWER_LIMIT, RelayResolver, ResolutionError, ResolverSettings, ValidatedPeers};
use xcx::runtime::builtin::mail::transport::{ConnectionTarget, FailureKind};

const WAIT: Duration = Duration::from_secs(5);

fn endpoint(address: &str) -> SocketAddr { SocketAddr::new(address.parse().unwrap(), 587) }

#[test]
fn relay_policy_covers_special_ranges_and_embedded_ipv4() {
    let blocked = [
        "0.0.0.1", "100.64.0.0", "100.100.100.200", "100.127.255.255", "168.63.129.16",
        "169.254.169.254", "192.0.0.1", "192.0.2.1", "192.31.196.1", "192.52.193.1",
        "192.88.99.1", "192.175.48.1", "198.19.0.1", "198.51.100.1", "203.0.113.1",
        "224.0.0.1", "240.0.0.1", "255.255.255.255", "::", "fd00:ec2::254", "fe80::1",
        "ff02::1", "2001::1", "2001:db8::1", "3fff::1", "::ffff:100.64.0.1",
        "::ffff:6440:1", "::169.254.169.254", "::a9fe:a9fe", "64:ff9b::100.64.0.1",
        "64:ff9b::6440:1", "2002:6440:1::", "2002:a9fe:a9fe::",
    ];
    let tls_only = [
        "8.8.8.8", "10.0.0.1", "100.63.255.255", "100.128.0.0", "172.16.0.1",
        "192.168.0.1", "fc00::1", "fd00:ec2::255", "2606:4700::1", "::127.0.0.1",
        "64:ff9b::7f00:1", "2002:7f00:1::", "::ffff:192.168.0.1",
    ];
    let loopback = ["127.0.0.1", "127.255.255.254", "::1", "::ffff:127.0.0.1"];
    for (addresses, tls_allowed, plaintext_allowed) in [
        (blocked.as_slice(), false, false), (tls_only.as_slice(), true, false), (loopback.as_slice(), true, true),
    ] {
        for address in addresses {
            for (mode, allowed) in [
                (SecurityMode::Implicit, tls_allowed), (SecurityMode::StartTls, tls_allowed),
                (SecurityMode::PlaintextLoopback, plaintext_allowed),
            ] {
                let result = ValidatedPeers::new([endpoint(address)], mode);
                if allowed { assert_eq!(result.unwrap().addresses(), [endpoint(address)]); }
                else { assert_eq!(result.err(), Some(ResolutionError::Policy), "{address}"); }
                assert_eq!(ConnectionTarget::new(endpoint(address), "relay.invalid", mode).is_ok(), allowed, "{address}");
            }
        }
    }
}

#[test]
fn numeric_pinning_requires_the_same_connected_address_and_port() {
    let mode = SecurityMode::PlaintextLoopback;
    let target = ConnectionTarget::new(endpoint("127.0.0.1"), "relay.invalid", mode).unwrap();
    assert!(target.inspect(endpoint("::ffff:127.0.0.1")).is_ok());
    for peer in [
        endpoint("127.0.0.2"), endpoint("::1"), endpoint("64:ff9b::7f00:1"), "127.0.0.1:588".parse().unwrap(),
        SocketAddrV6::new("::ffff:127.0.0.1".parse().unwrap(), 587, 0, 1).into(),
    ] {
        assert_eq!(target.inspect(peer).unwrap_err().kind, FailureKind::PeerMismatch);
    }
}

fn run(future: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        tokio::time::timeout(WAIT, future).await.expect("owned DNS exchange must finish");
    });
}

async fn dns_response(socket: &UdpSocket, answers: &[RData], expected: RecordType) {
    let mut request = [0; 1232];
    let (length, client) = socket.recv_from(&mut request).await.unwrap();
    let mut request = Message::from_vec(&request[..length]).unwrap();
    let query = request.queries.pop().unwrap();
    assert_eq!(query.name().to_ascii(), "relay.fixture.example.com.");
    assert_eq!(query.query_type(), expected);
    let mut response = Message::response(request.metadata.id, request.metadata.op_code);
    response.metadata.recursion_available = true;
    for answer in answers { response.add_answer(Record::from_rdata(query.name().clone(), 60, answer.clone())); }
    response.add_query(query);
    socket.send_to(&response.to_vec().unwrap(), client).await.unwrap();
}

#[test]
fn dns_search_resolves_both_families_before_allowing_any_peer() {
    run(async {
        for (ipv6, allowed) in [("::1", true), ("fd00:ec2::254", false), ("::ffff:100.64.0.1", false)] {
            let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let settings = ResolverSettings::new(&[socket.local_addr().unwrap()], &["fixture.example.com"], b"", 1).unwrap();
            let server = tokio::spawn(async move {
                dns_response(&socket, &[RData::A(A(Ipv4Addr::LOCALHOST))], RecordType::A).await;
                dns_response(&socket, &[RData::AAAA(AAAA(ipv6.parse().unwrap()))], RecordType::AAAA).await;
            });
            let result = RelayResolver::new(settings, WAIT).unwrap().resolve("relay", 587, SecurityMode::PlaintextLoopback).await;
            if allowed { assert_eq!(result.unwrap().addresses(), [endpoint("127.0.0.1"), endpoint("::1")]); }
            else { assert_eq!(result.err(), Some(ResolutionError::Policy)); }
            server.await.unwrap();
        }
    });
}

#[test]
fn oversized_dns_answers_fail_without_truncating_the_peer_set() {
    run(async {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let settings = ResolverSettings::new(&[socket.local_addr().unwrap()], &[], b"", 1).unwrap();
        let server = tokio::spawn(async move {
            let answers: Vec<_> = (0..=ANSWER_LIMIT).map(|index| RData::A(A(Ipv4Addr::new(127, 0, 0, index as u8)))).collect();
            dns_response(&socket, &answers, RecordType::A).await;
        });
        let result = RelayResolver::new(settings, WAIT).unwrap()
            .resolve("relay.fixture.example.com.", 587, SecurityMode::PlaintextLoopback).await;
        assert_eq!(result.err(), Some(ResolutionError::Capacity));
        server.await.unwrap();
    });
}

#[test]
fn hosts_aliases_keep_all_addresses_for_policy_and_capacity_checks() {
    run(async {
        let mixed = ResolverSettings::parse_unix(b"options ndots:2\nsearch fixture.invalid\n", b"127.0.0.1 relay.fixture.invalid\n100.127.255.255 relay.fixture.invalid\n").unwrap();
        let result = RelayResolver::new(mixed, WAIT).unwrap().resolve("relay", 587, SecurityMode::StartTls).await;
        assert_eq!(result.err(), Some(ResolutionError::Policy));
        let exact = ResolverSettings::new(&[], &[], b"127.0.0.1 relay.fixture.invalid\n::1 relay.fixture.invalid\n", 1).unwrap();
        let result = RelayResolver::new(exact, WAIT).unwrap().resolve("relay.fixture.invalid", 587, SecurityMode::PlaintextLoopback).await;
        assert_eq!(result.unwrap().addresses(), [endpoint("127.0.0.1"), endpoint("::1")]);
        let repeated = b"127.0.0.1 relay.fixture.invalid\n".repeat(ANSWER_LIMIT + 1);
        let settings = ResolverSettings::new(&[], &[], &repeated, 1).unwrap();
        let result = RelayResolver::new(settings, WAIT).unwrap().resolve("relay.fixture.invalid", 587, SecurityMode::PlaintextLoopback).await;
        assert_eq!(result.err(), Some(ResolutionError::Capacity));
    });
}
