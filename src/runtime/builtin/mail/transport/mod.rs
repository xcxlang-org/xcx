mod failure;
mod socket;
mod target;
pub(super) mod session;

#[cfg(test)]
#[path = "../../../../../tests/mail_m3b/tls_sessions.rs"]
mod tls_sessions;

#[cfg(test)]
#[path = "../../../../../tests/mail_m3b/secure_delivery_heap.rs"]
mod secure_delivery_heap;

pub use failure::{FailureKind, Phase, TransportError};
pub use session::Confirmation;
pub use target::{ConnectionTarget, OperationTimeouts, TlsSettings};

use std::{mem, net::SocketAddr};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use wasm_smtp::{IoError, StartTlsCapable, Transport};
use super::config::SecurityMode;
use failure::operation;
use socket::Socket;

pub struct SocketTransport {
    state: Socket,
    target: ConnectionTarget,
    tls: Option<TlsSettings>,
    timeouts: OperationTimeouts,
}

impl SocketTransport {
    pub async fn connect(target: ConnectionTarget, tls: TlsSettings, timeouts: OperationTimeouts) -> Result<Self, TransportError> {
        Self::connect_with(target, Some(tls), timeouts).await
    }

    async fn connect_with(target: ConnectionTarget, tls: Option<TlsSettings>, timeouts: OperationTimeouts) -> Result<Self, TransportError> {
        let stream = operation(Phase::Connect, timeouts.duration, TcpStream::connect(target.endpoint)).await?;
        Self::attach(stream, target, tls, timeouts).await
    }

    pub async fn from_connected(stream: TcpStream, target: ConnectionTarget, tls: TlsSettings, timeouts: OperationTimeouts) -> Result<Self, TransportError> {
        Self::attach(stream, target, Some(tls), timeouts).await
    }

    async fn attach(stream: TcpStream, target: ConnectionTarget, tls: Option<TlsSettings>, timeouts: OperationTimeouts) -> Result<Self, TransportError> {
        target.inspect(stream.peer_addr().map_err(|_| TransportError::new(FailureKind::Io, Phase::PeerInspection))?)?;
        let implicit = target.security == SecurityMode::Implicit;
        let mut transport = Self { state: Socket::Plain(stream), target, tls, timeouts };
        if implicit { transport.handshake().await?; }
        Ok(transport)
    }

    pub fn peer_addr(&self) -> Result<SocketAddr, TransportError> {
        self.state.peer_addr().map_err(|_| TransportError::new(FailureKind::Closed, Phase::PeerInspection))
    }

    pub fn is_closed(&self) -> bool { matches!(self.state, Socket::Closed) }

    fn take(&mut self, phase: Phase) -> Result<Socket, TransportError> {
        match mem::replace(&mut self.state, Socket::Closed) {
            Socket::Closed => Err(TransportError::new(FailureKind::Closed, phase)),
            state => Ok(state),
        }
    }

    async fn handshake(&mut self) -> Result<(), TransportError> {
        let Socket::Plain(stream) = self.take(Phase::Handshake)? else {
            return Err(TransportError::new(FailureKind::Configuration, Phase::Handshake));
        };
        self.target.inspect(stream.peer_addr().map_err(|_| TransportError::new(FailureKind::Io, Phase::PeerInspection))?)?;
        let tls = self.tls.take().map_or_else(TlsSettings::default_roots, Ok)?;
        let connector = TlsConnector::from(tls.config);
        let mut tls = operation(Phase::Handshake, self.timeouts.duration, connector.connect(self.target.identity.clone(), stream)).await?;
        self.target.inspect(tls.get_ref().0.peer_addr().map_err(|_| TransportError::new(FailureKind::Io, Phase::PeerInspection))?)?;
        tls.get_mut().1.set_buffer_limit(Some(64 * 1024));
        self.state = Socket::Tls(Box::new(tls));
        Ok(())
    }
}

impl Transport for SocketTransport {
    async fn read(&mut self, bytes: &mut [u8]) -> Result<usize, IoError> {
        if bytes.is_empty() { return Err(TransportError::new(FailureKind::Configuration, Phase::Read).into()); }
        let mut state = self.take(Phase::Read)?;
        let count = operation(Phase::Read, self.timeouts.duration, state.read(bytes)).await?;
        if count > 0 { self.state = state; }
        Ok(count)
    }

    async fn write_all(&mut self, bytes: &[u8]) -> Result<(), IoError> {
        let mut state = self.take(Phase::Write)?;
        operation(Phase::Write, self.timeouts.duration, state.write(bytes)).await?;
        self.state = state;
        Ok(())
    }

    async fn flush(&mut self) -> Result<(), IoError> {
        let mut state = self.take(Phase::Write)?;
        operation(Phase::Write, self.timeouts.duration, state.flush()).await?;
        self.state = state;
        Ok(())
    }

    async fn close(&mut self) -> Result<(), IoError> {
        let mut state = mem::replace(&mut self.state, Socket::Closed);
        operation(Phase::Close, self.timeouts.duration, state.shutdown()).await?;
        Ok(())
    }
}

impl StartTlsCapable for SocketTransport {
    async fn upgrade_to_tls(&mut self) -> Result<(), IoError> {
        if self.target.security != SecurityMode::StartTls {
            self.state = Socket::Closed;
            return Err(TransportError::new(FailureKind::Configuration, Phase::Handshake).into());
        }
        self.handshake().await.map_err(Into::into)
    }
}
