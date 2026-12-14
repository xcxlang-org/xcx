use std::fmt;
use std::io;
use crate::mail::contract::MailError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreparationError {
    Mail(MailError),
    Address,
    RecipientDomain,
    AttachmentIo,
    PathViolation,
    Output,
}

impl PreparationError {
    pub fn is_fatal(self) -> bool { self == Self::PathViolation }
}

impl From<MailError> for PreparationError {
    fn from(error: MailError) -> Self { Self::Mail(error) }
}

impl fmt::Display for PreparationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Mail(error) => error.fmt(formatter),
            Self::Address => formatter.write_str("R601: mail requires a valid ASCII mailbox"),
            Self::RecipientDomain => formatter.write_str("R602: mail recipient domain is not allowed"),
            Self::AttachmentIo => formatter.write_str("R608: mail attachment could not be read"),
            Self::PathViolation => formatter.write_str("Security violation - mail path access denied"),
            Self::Output => formatter.write_str("R612: mail dry-run output failed"),
        }
    }
}

impl std::error::Error for PreparationError {}

pub type PreparationResult<T> = Result<T, PreparationError>;

#[derive(Clone, Copy, Debug)]
pub(super) enum OutputPhase {
    OpenOutbox,
    CreateStage,
    Write,
    Sync,
    Close,
    VerifyOwnership,
    Publish,
    Cleanup,
}

#[derive(Debug)]
pub(super) struct OutputFailure {
    phase: OutputPhase,
    kind: io::ErrorKind,
}

impl OutputPhase {
    pub(super) fn failure(self, kind: io::ErrorKind) -> OutputFailure {
        OutputFailure { phase: self, kind }
    }

    pub(super) fn io<T>(self, result: io::Result<T>) -> Result<T, OutputFailure> {
        result.map_err(|error| self.failure(error.kind()))
    }
}

impl fmt::Display for OutputFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} during {:?} ({:?})", PreparationError::Output, self.phase, self.kind)
    }
}

impl OutputFailure {
    pub(super) fn report(self) -> PreparationError {
        eprintln!("{self}");
        PreparationError::Output
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acceptance { NotAccepted, Unknown, Confirmed }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryCode { Capacity, Configuration, Rejected, Connection, Unknown, Security }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeliveryError {
    pub code: DeliveryCode,
    pub phase: super::transport::Phase,
    pub smtp_code: Option<u16>,
}

impl DeliveryError {
    pub fn acceptance(self) -> Acceptance {
        if self.code == DeliveryCode::Unknown { Acceptance::Unknown } else { Acceptance::NotAccepted }
    }

    pub fn is_fatal(self) -> bool { self.code == DeliveryCode::Security }

    pub fn retry_eligible(self) -> bool {
        self.code == DeliveryCode::Rejected && self.smtp_code.is_some_and(|code| (400..500).contains(&code))
    }

    pub fn runtime_code(self) -> &'static str {
        match self.code {
            DeliveryCode::Capacity => "R603", DeliveryCode::Configuration => "R608",
            DeliveryCode::Rejected => "R605", DeliveryCode::Connection => "R609",
            DeliveryCode::Unknown => "R610", DeliveryCode::Security => "R611",
        }
    }
}

impl fmt::Display for DeliveryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: mail {:?} during {:?}", self.runtime_code(), self.code, self.phase)?;
        if let Some(code) = self.smtp_code { write!(formatter, " (SMTP {code})")?; }
        if self.code == DeliveryCode::Unknown {
            formatter.write_str(". Verify delivery before retrying")?;
        }
        Ok(())
    }
}

impl std::error::Error for DeliveryError {}
