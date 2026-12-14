use std::{fmt, io};
use std::future::Future;
use std::time::Duration;
use tokio_rustls::rustls;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase { Configuration, Dns, Connect, PeerInspection, Handshake, Greeting, Authentication, Envelope, Data, Read, Write, Close }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind { Configuration, Policy, PeerMismatch, Closed, Io, Timeout, Certificate }

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TransportError {
    pub kind: FailureKind,
    pub phase: Phase,
}

impl TransportError {
    pub(crate) fn new(kind: FailureKind, phase: Phase) -> Self { Self { kind, phase } }

    fn io(phase: Phase, error: io::Error) -> Self {
        let certificate = matches!(error.get_ref().and_then(|inner| inner.downcast_ref::<rustls::Error>()),
            Some(rustls::Error::InvalidCertificate(_) | rustls::Error::NoCertificatesPresented));
        Self { kind: if certificate { FailureKind::Certificate } else { FailureKind::Io }, phase }
    }
}

impl fmt::Display for TransportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "mail transport {:?} during {:?}", self.kind, self.phase)
    }
}

impl fmt::Debug for TransportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result { fmt::Display::fmt(self, formatter) }
}

impl std::error::Error for TransportError {}

impl From<TransportError> for wasm_smtp::IoError {
    fn from(error: TransportError) -> Self { Self::with_source("mail transport failed", error) }
}

pub(super) async fn operation<T>(phase: Phase, duration: Duration, future: impl Future<Output = io::Result<T>>) -> Result<T, TransportError> {
    tokio::time::timeout(duration, future).await
        .map_err(|_| TransportError::new(FailureKind::Timeout, phase))?
        .map_err(|error| TransportError::io(phase, error))
}
