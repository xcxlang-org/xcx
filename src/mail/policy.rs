use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use super::contract::MailError;

pub(crate) const DNS_NAME_LIMIT: usize = 253;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeerClass { Loopback, Private, Public, Translated }

pub fn classify(address: IpAddr) -> Option<PeerClass> {
    match address { IpAddr::V4(address) => ipv4(address), IpAddr::V6(address) => ipv6(address) }
}

fn ipv4(address: Ipv4Addr) -> Option<PeerClass> {
    let bits = u32::from(address);
    let blocked = [
        (0x0000_0000, 8), (0x6440_0000, 10), (0xa9fe_0000, 16),
        (0xc000_0000, 24), (0xc000_0200, 24), (0xc01f_c400, 24),
        (0xc034_c100, 24), (0xc058_6300, 24), (0xc0af_3000, 24),
        (0xc612_0000, 15), (0xc633_6400, 24), (0xcb00_7100, 24),
        (0xe000_0000, 4), (0xf000_0000, 4),
    ];
    if bits == 0xa83f_8110 || blocked.iter().any(|&(network, prefix)| bits >> (32 - prefix) == network >> (32 - prefix)) {
        return None;
    }
    if address.is_loopback() { Some(PeerClass::Loopback) }
    else if address.is_private() { Some(PeerClass::Private) }
    else { Some(PeerClass::Public) }
}

fn ipv6(address: Ipv6Addr) -> Option<PeerClass> {
    if address.is_loopback() { return Some(PeerClass::Loopback); }
    if address.is_unspecified() { return None; }
    if let Some(embedded) = address.to_ipv4_mapped() { return ipv4(embedded); }
    let bits = u128::from(address);
    let embedded = if bits >> 32 == 0 || bits >> 32 == 0x0064_ff9b_0000_0000_0000_0000 {
        Some(bits as u32)
    } else if bits >> 112 == 0x2002 { Some((bits >> 80) as u32) } else { None };
    if let Some(embedded) = embedded {
        ipv4(Ipv4Addr::from(embedded))?;
        return Some(PeerClass::Translated);
    }
    if bits == 0xfd00_0ec2_0000_0000_0000_0000_0000_0254 { return None; }
    if bits >> 121 == 0x7e { return Some(PeerClass::Private); }
    if bits >> 125 != 1 || bits >> 105 == 0x2001_0000u128 >> 9
        || bits >> 96 == 0x2001_0db8 || bits >> 108 == 0x3fff0 { return None; }
    Some(PeerClass::Public)
}

pub fn domain(value: &str) -> Result<&str, MailError> {
    let value = value.strip_suffix('.').unwrap_or(value);
    if value.is_empty() || value.len() > DNS_NAME_LIMIT || !value.is_ascii() || value.split('.').any(|label| {
        label.is_empty() || label.len() > 63 || label.starts_with('-') || label.ends_with('-')
            || !label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    }) {
        return Err(MailError::Configuration("requires a valid ASCII domain"));
    }
    Ok(value)
}

pub fn host(value: &str, plaintext: Option<bool>) -> Result<(), MailError> {
    if let Ok(address) = value.parse::<IpAddr>() {
        let class = classify(address).ok_or(MailError::Configuration("contains a blocked relay address"))?;
        if plaintext == Some(true) && class != PeerClass::Loopback {
            return Err(MailError::Configuration("plaintext requires a loopback relay"));
        }
    } else {
        domain(value)?;
    }
    Ok(())
}

pub fn env_name(value: &str) -> Result<(), MailError> {
    if value.is_empty() || value.bytes().any(|byte| byte == 0 || byte == b'=') {
        return Err(MailError::Configuration("requires a valid environment binding name"));
    }
    Ok(())
}

pub fn modes(plaintext: Option<bool>, dry_run: Option<bool>, tls_supplied: bool, user: bool, pass: bool) -> Result<(), MailError> {
    if user != pass { return Err(MailError::Configuration("requires both credential bindings or neither")); }
    if plaintext == Some(true) && (tls_supplied || user || pass) {
        return Err(MailError::Configuration("plaintext conflicts with TLS or credential bindings"));
    }
    if plaintext == Some(false) && dry_run == Some(false) && !user {
        return Err(MailError::Configuration("requires credential bindings for a real TLS relay"));
    }
    Ok(())
}
