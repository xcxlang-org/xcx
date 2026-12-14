use parking_lot::RwLock;
use std::sync::Arc;
use crate::mail::contract::MailError;
use crate::vm::core::{executor::Executor, vm::{OpResult, VM}};
use crate::vm::object::{JsonObj, JsonVal, StringObj};
use crate::vm::value::Value;
use super::delivery::{SubmitError, submit_receipt};
use super::dry_run;
use super::error::PreparationError;
use super::message::MessageFields;
use super::resolver::ResolverSettings;

fn receipt(accepted: usize, message_id: String, dry_run: bool) -> Value {
    let fields = vec![
        (Arc::new("accepted".to_owned()), JsonVal::Int(accepted as i64)),
        (Arc::new("dryRun".to_owned()), JsonVal::Bool(dry_run)),
        (Arc::new("messageId".to_owned()), JsonVal::String(Arc::new(StringObj::new(message_id.into_bytes())))),
    ];
    Value::from_json(Arc::new(JsonObj::new(JsonVal::Object(Arc::new(RwLock::new(fields))))))
}

fn send(vm: &VM, mailer: Value, values: &[Value], mask: u16) -> Result<Value, SubmitError> {
    if !mailer.is_mail() {
        return Err(SubmitError::Preparation(MailError::Configuration("send requires a mail handle").into()));
    }
    let fields = MessageFields::new(values, mask).map_err(SubmitError::Preparation)?;
    let mailer = mailer.as_mail();
    if mailer.config.dry_run {
        let files = vm.mail_files().map_err(|_| SubmitError::Preparation(PreparationError::Output))?;
        let result = dry_run::run(&mailer.config, &fields, files, vm.mail_resources()).map_err(SubmitError::Preparation)?;
        return Ok(receipt(result.accepted, result.message_id, result.dry_run));
    }
    let files = vm.mail_files().map_err(SubmitError::Preparation)?;
    let result = submit_receipt(vm, mailer, &fields, files, Some(vm.mail_quota()), ResolverSettings::system, None)?;
    Ok(receipt(result.accepted, result.message_id, false))
}

pub(crate) fn execute(executor: &mut Executor, mailer: Value, values: &[Value], mask: u16, ip: usize) -> Result<Value, OpResult> {
    send(&executor.vm, mailer, values, mask).map_err(|error| {
        if error.is_fatal() { executor.raise_runtime_fatal(error.to_string(), ip) }
        else { executor.raise_runtime_error(error.to_string(), ip) }
    })
}
