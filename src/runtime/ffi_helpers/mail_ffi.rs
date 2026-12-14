use crate::runtime::builtin::mail::{evaluate, TemplateOperation};
use crate::vm::core::executor::Executor;
use crate::vm::value::Value;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_mail_init(out: *mut Value, values: *const Value, fields: u32, declaration: u32, executor: *mut Executor) {
    let values = unsafe { std::slice::from_raw_parts(values, crate::mail::contract::MAIL_FIELD_COUNT) };
    let result = u16::try_from(fields)
        .map_err(|_| crate::mail::contract::MailError::Configuration("has an invalid declaration layout"))
        .and_then(|fields| crate::runtime::builtin::mail::config::create(declaration, fields, values, unsafe { (*executor).vm.mail_resources() }));
    unsafe {
        *out = match result {
            Ok(value) => value,
            Err(error) => {
                (*executor).raise_runtime_error(error.to_string(), 0);
                Value::from_bool(false)
            }
        };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_mail_template(out: *mut Value, source_bits: u64, source_tag: u64, data_bits: u64, data_tag: u64, operation: u64, executor: *mut Executor) {
    let source = Value { bits: source_bits, tag: source_tag };
    let data = Value { bits: data_bits, tag: data_tag };
    let operation = match operation {
        0 => TemplateOperation::Escape,
        1 => TemplateOperation::Render,
        2 => TemplateOperation::RenderText,
        _ => unreachable!("invalid mail template opcode"),
    };
    let result = evaluate(operation, source, data, unsafe { (*executor).vm.mail_resources() });
    unsafe {
        *out = match result {
            Ok(value) => value,
            Err(error) => {
                (*executor).raise_runtime_error(error.to_string(), 0);
                Value::from_bool(false)
            }
        };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_mail_send(out: *mut Value, receiver: *const Value, values: *const Value, fields: u32, executor: *mut Executor) {
    let values = unsafe { std::slice::from_raw_parts(values, crate::mail::contract::MESSAGE_FIELD_COUNT) };
    let result = crate::runtime::builtin::mail::service::execute(unsafe { &mut *executor },
        unsafe { *receiver }, values, fields as u16, 0);
    unsafe { *out = result.unwrap_or_else(|_| Value::from_bool(false)); }
}
