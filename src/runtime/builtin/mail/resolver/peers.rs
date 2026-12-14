use std::net::SocketAddr;
use crate::mail::policy::{classify, PeerClass};
use super::super::config::SecurityMode;
use super::ResolutionError;

pub const ANSWER_LIMIT: usize = 64;

pub struct ValidatedPeers {
    addresses: [SocketAddr; ANSWER_LIMIT],
    len: usize,
}

impl ValidatedPeers {
    pub fn new(addresses: impl IntoIterator<Item = SocketAddr>, security: SecurityMode) -> Result<Self, ResolutionError> {
        let mut peers = Self { addresses: [SocketAddr::from(([0, 0, 0, 0], 0)); ANSWER_LIMIT], len: 0 };
        for address in addresses {
            if peers.len == ANSWER_LIMIT { return Err(ResolutionError::Capacity); }
            if address.port() == 0 || matches!(address, SocketAddr::V6(address) if address.scope_id() != 0 || address.flowinfo() != 0) {
                return Err(ResolutionError::Configuration);
            }
            let class = classify(address.ip()).ok_or(ResolutionError::Policy)?;
            if security == SecurityMode::PlaintextLoopback && class != PeerClass::Loopback {
                return Err(ResolutionError::Policy);
            }
            peers.addresses[peers.len] = address;
            peers.len += 1;
        }
        if peers.len == 0 { return Err(ResolutionError::Dns); }
        Ok(peers)
    }

    pub fn addresses(&self) -> &[SocketAddr] { &self.addresses[..self.len] }
}
