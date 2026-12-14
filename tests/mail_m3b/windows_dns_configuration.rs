use super::{ADAPTER_BYTES, AF_INET6, Adapters, SOCKADDR_IN6, ResolverSettings, SocketAddrV6};

#[test]
fn windows_dns_socket_keeps_its_interface_scope_in_resolver_settings() {
    let mut adapters = Adapters(vec![0; ADAPTER_BYTES / 8]);
    let mut address = SOCKADDR_IN6::default();
    address.sin6_family = AF_INET6;
    address.sin6_addr.u.Byte = "fe80::53".parse::<std::net::Ipv6Addr>().unwrap().octets();
    address.Anonymous.sin6_scope_id = 17;
    let pointer = adapters.0.as_mut_ptr().cast::<SOCKADDR_IN6>();
    unsafe { pointer.write_unaligned(address); }

    let server = adapters.address(pointer.cast(), std::mem::size_of::<SOCKADDR_IN6>() as i32).unwrap();
    let expected = SocketAddrV6::new("fe80::53".parse().unwrap(), 53, 0, 17).into();
    assert_eq!(server, expected);
    let ipv4 = "192.0.2.53:53".parse().unwrap();
    let settings = ResolverSettings::new(&[server, ipv4], &[], b"", 1).unwrap();
    assert_eq!(settings.servers, [expected, ipv4]);
}
