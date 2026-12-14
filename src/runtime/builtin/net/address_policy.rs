use std::fmt;
use std::net::IpAddr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ForbiddenAddress {
    LinkLocal,
    Private,
}

impl fmt::Display for ForbiddenAddress {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(match self {
            Self::LinkLocal => "SSRF - Link-local addresses are forbidden",
            Self::Private => "SSRF - Private IP ranges are blocked in production",
        })
    }
}

impl std::error::Error for ForbiddenAddress {}

pub(super) fn check_address(address: IpAddr) -> Result<(), ForbiddenAddress> {
    let (link_local, private) = match address.to_canonical() {
        IpAddr::V4(address) => (address.is_link_local(), address.is_private()),
        IpAddr::V6(address) => (address.is_unicast_link_local(), address.is_unique_local()),
    };
    if link_local {
        Err(ForbiddenAddress::LinkLocal)
    } else if private {
        Err(ForbiddenAddress::Private)
    } else {
        Ok(())
    }
}
