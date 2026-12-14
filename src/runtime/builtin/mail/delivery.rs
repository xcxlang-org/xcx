use std::sync::Arc;

use crate::runtime::network::{NetworkProtocol, NetworkRuntimeError};
use crate::vm::core::vm::VM;
use crate::vm::object::MailObj;

use super::error::{DeliveryCode, DeliveryError, PreparationError};
use super::files::MailFiles;
use super::message::{MessageFields, prepare};
use super::rate::{MailQuota, QuotaError};
use super::resolver::{RESOLVER_BUDGET, ResolutionError, ResolutionPlan, ResolverSettings};
use super::transport::{Confirmation, ConnectionTarget, OperationTimeouts, Phase, TlsSettings};
use super::transport::session::{Credentials, SubmissionProgress, TRANSPORT_BUDGET, failure, transmit};

#[derive(Debug)]
pub enum SubmitError {
    Preparation(PreparationError),
    Delivery(DeliveryError),
    Quota(QuotaError),
}

impl From<DeliveryError> for SubmitError {
    fn from(error: DeliveryError) -> Self { Self::Delivery(error) }
}

impl std::fmt::Display for SubmitError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Preparation(error) => error.fmt(formatter),
            Self::Delivery(error) => error.fmt(formatter),
            Self::Quota(error) => error.fmt(formatter),
        }
    }
}

impl SubmitError {
    pub(crate) fn is_fatal(&self) -> bool {
        match self {
            Self::Preparation(error) => error.is_fatal(),
            Self::Delivery(error) => error.is_fatal(),
            Self::Quota(_) => false,
        }
    }
}

pub(super) struct Receipt {
    pub confirmation: Confirmation,
    pub message_id: String,
    pub accepted: usize,
}

pub fn submit(vm: &VM, mailer: Arc<MailObj>, fields: &MessageFields<'_>, files: &MailFiles) -> Result<Confirmation, SubmitError> {
    Ok(submit_receipt(vm, mailer, fields, files, None, ResolverSettings::system, None)?.confirmation)
}

#[cfg(test)]
pub(super) fn submit_with(
    vm: &VM,
    mailer: Arc<MailObj>,
    fields: &MessageFields<'_>,
    files: &MailFiles,
    load_resolver: impl FnOnce() -> Result<ResolverSettings, ResolutionError>,
    tls: Option<TlsSettings>,
) -> Result<Confirmation, SubmitError> {
    Ok(submit_receipt(vm, mailer, fields, files, None, load_resolver, tls)?.confirmation)
}

pub(super) fn submit_receipt(
    vm: &VM,
    mailer: Arc<MailObj>,
    fields: &MessageFields<'_>,
    files: &MailFiles,
    quota: Option<&MailQuota>,
    load_resolver: impl FnOnce() -> Result<ResolverSettings, ResolutionError>,
    tls: Option<TlsSettings>,
) -> Result<Receipt, SubmitError> {
    let config = &mailer.config;
    if config.dry_run {
        return Err(failure(DeliveryCode::Configuration, Phase::Configuration).into());
    }
    let host = std::str::from_utf8(&config.host.data)
        .map_err(|_| failure(DeliveryCode::Configuration, Phase::Configuration))?;
    let operation = vm.network_runtime().admit(NetworkProtocol::Smtp).map_err(runtime_error)?;
    let mut message = prepare(config, fields, files, vm.mail_resources()).map_err(SubmitError::Preparation)?;
    message.workspace().reserve(RESOLVER_BUDGET.max(TRANSPORT_BUDGET))
        .map_err(|_| failure(DeliveryCode::Capacity, Phase::Configuration))?;
    if let Some(quota) = quota {
        quota.reserve(mailer.declaration, config.rate).map_err(SubmitError::Quota)?;
    }
    let plan = ResolutionPlan::prepare(host, config.port, config.security, load_resolver)
        .map_err(DeliveryError::from)?;
    let message_id = message.message_id().to_owned();
    let accepted = message.recipients().len();
    let progress = Arc::new(SubmissionProgress::default());
    let submitted = Arc::clone(&progress);
    let result = operation.execute(async move {
        let config = &mailer.config;
        let host = std::str::from_utf8(&config.host.data)
            .map_err(|_| failure(DeliveryCode::Configuration, Phase::Configuration))?;
        let recipients: Vec<_> = message.recipients().collect();
        let mut retries_remaining = config.retries;
        loop {
            submitted.enter(Phase::Dns);
            let peer = plan.endpoint(host, config.port, config.security).await?;
            let target = ConnectionTarget::new(peer, host, config.security)?;
            let result = transmit(target, tls.clone(), OperationTimeouts::default(), message.sender(),
                &recipients, message.bytes(), &submitted, || Credentials::load(config)).await;
            if !result.as_ref().is_err_and(|error| error.retry_eligible() && retries_remaining != 0) {
                return result;
            }
            retries_remaining -= 1;
        }
    });
    let confirmation = match result {
        Ok(outcome) => outcome?,
        Err(NetworkRuntimeError::Aborted) => progress.interrupted()?,
        Err(error) => return Err(runtime_error(error).into()),
    };
    Ok(Receipt { confirmation, message_id, accepted })
}

fn runtime_error(error: NetworkRuntimeError) -> DeliveryError {
    let code = if error == NetworkRuntimeError::Capacity { DeliveryCode::Capacity } else { DeliveryCode::Connection };
    failure(code, Phase::Connect)
}
