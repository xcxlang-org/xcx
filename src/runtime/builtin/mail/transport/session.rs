use std::error::Error;
use parking_lot::Mutex;
use wasm_smtp::{AuthError, IoError, MessageBody, ProtocolError, SmtpClient, SmtpError};
use wasm_smtp::message_body::SliceBody;
use super::{ConnectionTarget, FailureKind, OperationTimeouts, Phase, SocketTransport, TlsSettings, TransportError};
use super::super::config::{MailConfig, SecurityMode};
use super::super::error::{DeliveryCode, DeliveryError};
use super::super::resolver::ResolutionError;

pub const TRANSPORT_BUDGET: usize = 32 * 1024 * 1024;

pub struct Credentials { user: String, pass: String }

impl Credentials {
    pub fn new(user: String, pass: String) -> Result<Self, DeliveryError> {
        if user.len().checked_add(pass.len()).and_then(|length| length.checked_mul(8))
            .is_none_or(|bytes| bytes > TRANSPORT_BUDGET / 2) {
            return Err(failure(DeliveryCode::Capacity, Phase::Authentication));
        }
        wasm_smtp::protocol::validate_plain_username(&user).map_err(|_| failure(DeliveryCode::Configuration, Phase::Authentication))?;
        wasm_smtp::protocol::validate_plain_password(&pass).map_err(|_| failure(DeliveryCode::Configuration, Phase::Authentication))?;
        Ok(Self { user, pass })
    }

    pub fn load(config: &MailConfig) -> Result<Option<Self>, DeliveryError> {
        let invalid = || failure(DeliveryCode::Configuration, Phase::Authentication);
        match (&config.user, &config.pass, config.security) {
            (None, None, SecurityMode::PlaintextLoopback) => Ok(None),
            (_, _, SecurityMode::PlaintextLoopback) => Err(invalid()),
            (Some(user), Some(pass), _) => {
                let user = std::env::var(user.name()).map_err(|_| invalid())?;
                let pass = std::env::var(pass.name()).map_err(|_| invalid())?;
                Self::new(user, pass).map(Some)
            }
            _ => Err(invalid()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Confirmation {
    pub smtp_code: u16,
    pub cleanup_failed: bool,
}

pub fn failure(code: DeliveryCode, phase: Phase) -> DeliveryError { DeliveryError { code, phase, smtp_code: None } }

#[derive(Clone, Copy)]
enum SubmissionState { NotAccepted(Phase), FinalReplyPending, Confirmed(u16) }

pub struct SubmissionProgress(Mutex<SubmissionState>);

impl Default for SubmissionProgress {
    fn default() -> Self { Self(Mutex::new(SubmissionState::NotAccepted(Phase::Connect))) }
}

impl SubmissionProgress {
    pub fn enter(&self, phase: Phase) { *self.0.lock() = SubmissionState::NotAccepted(phase); }

    fn data_status(&self) -> (Phase, bool) {
        match *self.0.lock() {
            SubmissionState::NotAccepted(phase) => (phase, false),
            _ => (Phase::Data, true),
        }
    }

    pub fn interrupted(&self) -> Result<Confirmation, DeliveryError> {
        match *self.0.lock() {
            SubmissionState::FinalReplyPending => Err(failure(DeliveryCode::Unknown, Phase::Data)),
            SubmissionState::NotAccepted(phase) => Err(failure(DeliveryCode::Connection, phase)),
            SubmissionState::Confirmed(smtp_code) => Ok(Confirmation { smtp_code, cleanup_failed: true }),
        }
    }
}

impl From<TransportError> for DeliveryError {
    fn from(error: TransportError) -> Self {
        let code = match error.kind {
            FailureKind::Configuration | FailureKind::Policy | FailureKind::PeerMismatch => DeliveryCode::Configuration,
            FailureKind::Certificate => DeliveryCode::Security,
            _ => DeliveryCode::Connection,
        };
        failure(code, error.phase)
    }
}

impl From<ResolutionError> for DeliveryError {
    fn from(error: ResolutionError) -> Self {
        let code = match error {
            ResolutionError::Capacity => DeliveryCode::Capacity,
            ResolutionError::Configuration | ResolutionError::Policy => DeliveryCode::Configuration,
            ResolutionError::Dns => DeliveryCode::Connection,
        };
        failure(code, Phase::Dns)
    }
}

pub async fn transmit(target: ConnectionTarget, tls: Option<TlsSettings>, timeouts: OperationTimeouts,
    sender: &str, recipients: &[&str], bytes: &[u8], progress: &SubmissionProgress,
    credentials: impl FnOnce() -> Result<Option<Credentials>, DeliveryError>) -> Result<Confirmation, DeliveryError> {
    if bytes.len() > crate::mail::contract::MESSAGE_SIZE_LIMIT || recipients.len() > crate::mail::contract::RECIPIENT_LIMIT {
        return Err(failure(DeliveryCode::Capacity, Phase::Configuration));
    }
    let security = target.security;
    progress.enter(Phase::Connect);
    let transport = SocketTransport::connect_with(target, tls, timeouts).await?;
    progress.enter(Phase::Greeting);
    let mut client = SmtpClient::connect(transport, "xcx.local").await
        .map_err(|error| classify(&error, Phase::Greeting, false))?;
    if security == SecurityMode::StartTls {
        progress.enter(Phase::Handshake);
        client.starttls().await.map_err(|error| classify(&error, Phase::Handshake, false))?;
    }
    progress.enter(Phase::Authentication);
    let credentials = credentials()?;
    match (security, credentials) {
        (SecurityMode::PlaintextLoopback, None) => {}
        (SecurityMode::PlaintextLoopback, Some(_)) | (_, None) => return Err(failure(DeliveryCode::Configuration, Phase::Authentication)),
        (_, Some(credentials)) => {
            client.login(&credentials.user, &credentials.pass).await.map_err(|error| classify(&error, Phase::Authentication, false))?;
        }
    }
    progress.enter(Phase::Envelope);
    let mut body = ObservedBody { body: SliceBody::new(bytes), progress, started: false };
    let result = client.send_mail_stream(sender, recipients, &mut body).await
        .map_err(|error| {
            let (phase, uncertain) = progress.data_status();
            classify(&error, phase, uncertain)
        })?;
    let smtp_code = result.code;
    *progress.0.lock() = SubmissionState::Confirmed(smtp_code);
    let cleanup_failed = !quit_acknowledged(client.quit().await);
    Ok(Confirmation { smtp_code, cleanup_failed })
}

struct ObservedBody<'a> { body: SliceBody<'a>, progress: &'a SubmissionProgress, started: bool }

fn quit_acknowledged(result: Result<(), SmtpError>) -> bool {
    let Err(error) = result else { return true };
    let mut cause: Option<&(dyn Error + 'static)> = Some(&error);
    while let Some(error) = cause {
        if let Some(transport) = error.downcast_ref::<TransportError>() {
            return transport.phase == Phase::Close;
        }
        cause = error.source();
    }
    false
}

impl MessageBody for ObservedBody<'_> {
    async fn read_chunk(&mut self, bytes: &mut [u8]) -> Result<usize, IoError> {
        let count = self.body.read_chunk(bytes).await?;
        if count == 0 {
            *self.progress.0.lock() = SubmissionState::FinalReplyPending;
        } else if !self.started {
            self.progress.enter(Phase::Data);
            self.started = true;
        }
        Ok(count)
    }
}

fn classify(error: &SmtpError, phase: Phase, acceptance_uncertain: bool) -> DeliveryError {
    let smtp_code = match error {
        SmtpError::Auth(AuthError::Rejected { code, .. }) => Some(*code),
        SmtpError::Protocol(ProtocolError::UnexpectedCode { actual, .. }) => Some(*actual),
        _ => None,
    };
    if acceptance_uncertain && !smtp_code.is_some_and(|code| (400..600).contains(&code)) { return failure(DeliveryCode::Unknown, phase); }
    if smtp_code.is_some_and(|code| (400..600).contains(&code)) {
        return DeliveryError { code: DeliveryCode::Rejected, phase, smtp_code };
    }
    let mut cause: Option<&(dyn Error + 'static)> = Some(error);
    while let Some(error) = cause {
        if let Some(error) = error.downcast_ref::<TransportError>() {
            let mut delivery = DeliveryError::from(*error);
            if matches!(delivery.phase, Phase::Read | Phase::Write | Phase::Close) { delivery.phase = phase; }
            return delivery;
        }
        cause = error.source();
    }
    if matches!(error, SmtpError::InvalidInput(_)) { failure(DeliveryCode::Configuration, phase) }
    else { failure(DeliveryCode::Connection, phase) }
}
