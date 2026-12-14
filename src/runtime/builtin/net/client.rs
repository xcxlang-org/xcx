use std::sync::Arc;

use crate::runtime::network::{NetworkProtocol, NetworkRuntimeError};
use crate::vm::core::{executor::Executor, vm::{ACTIVE_VM, OpResult}};
use crate::vm::object::{JsonObj, JsonVal};
use crate::vm::value::Value;

use super::address_policy::ForbiddenAddress;
use super::request::OutboundRequest;
use super::response::{body_limit, build_binary_response_json, build_response_json, request_failure};
use super::transport::{HttpFailure, parse_url};
use super::workspace::Workspace;

fn response_value(json: JsonVal) -> (Value, OpResult) {
    (Value::from_json(Arc::new(JsonObj::new(json))), OpResult::Continue)
}

fn halt(message: &str, fatal: bool) -> (Value, OpResult) {
    if fatal {
        Executor::raise_fatal_silent_active(message.to_owned());
    } else {
        Executor::raise_runtime_error_active(message.to_owned());
    }
    (Value::from_bool(false), OpResult::Halt)
}

fn send(prepare: impl FnOnce(Workspace) -> Result<(OutboundRequest, bool), HttpFailure>) -> (Value, OpResult) {
    let result = ACTIVE_VM.with(|active| {
        let vm = unsafe { active.get().as_ref() }.ok_or(HttpFailure::Request("HTTP requires an active VM"))?;
        let operation = vm.network_runtime().admit(NetworkProtocol::Http).map_err(runtime_failure)?;
        let transport = vm.outbound_http();
        let (request, binary) = prepare(transport.workspace())?;
        let response = operation.execute(async move {
            transport.execute(request).await
        }).map_err(runtime_failure)??;
        if binary { build_binary_response_json(response) } else { build_response_json(response) }
    });
    match result {
        Ok(json) => response_value(json),
        Err(HttpFailure::Address(reason)) => halt(&reason.to_string(), reason == ForbiddenAddress::LinkLocal),
        Err(HttpFailure::FileUrl) => halt("SSRF - file:// URLs are forbidden", true),
        Err(HttpFailure::BodyLimit) => response_value(body_limit()),
        Err(HttpFailure::Capacity) => response_value(request_failure("HTTP workspace exhausted".to_owned())),
        Err(HttpFailure::Request(message)) => response_value(request_failure(message.to_owned())),
    }
}

fn runtime_failure(error: NetworkRuntimeError) -> HttpFailure {
    HttpFailure::Request(match error {
        NetworkRuntimeError::Capacity => "HTTP operation capacity exhausted",
        NetworkRuntimeError::Startup => "HTTP runtime could not start",
        NetworkRuntimeError::Reentrant => "HTTP runtime cannot be entered recursively",
        NetworkRuntimeError::Closed | NetworkRuntimeError::Aborted => "HTTP operation was interrupted",
    })
}

fn replace(slot: &mut Value, (value, outcome): (Value, OpResult)) -> OpResult {
    unsafe { slot.dec_ref(); }
    *slot = value;
    outcome
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_net_call(out: *mut Value, method_idx_bits: u64, url_bits: u64, url_tag: u64, body_bits: u64, body_tag: u64, consts: *const Value) {
    let method = unsafe { *consts.add(method_idx_bits as u32 as usize) };
    let url = Value { bits: url_bits, tag: url_tag };
    let body = Value { bits: body_bits, tag: body_tag };
    let (value, _) = send(|workspace| OutboundRequest::from_call(workspace, method, url, body).map(|request| (request, false)));
    unsafe { *out = value; }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_net_request(out: *mut Value, arg_bits: u64, arg_tag: u64) {
    let options = Value { bits: arg_bits, tag: arg_tag };
    let value = if OutboundRequest::supports_options(options) {
        send(|workspace| OutboundRequest::from_options(workspace, options)).0
    } else {
        Value::from_bool(false)
    };
    unsafe { *out = value; }
}

pub fn call(dst: u8, method_idx: u32, url_src: u8, body_src: u8, locals: &mut [Value], constants: &[Value]) -> OpResult {
    let method = constants[method_idx as usize];
    let url = locals[url_src as usize];
    let body = locals[body_src as usize];
    let result = send(|workspace| OutboundRequest::from_call(workspace, method, url, body).map(|request| (request, false)));
    replace(&mut locals[dst as usize], result)
}

pub fn request(dst: u8, arg_src: u8, locals: &mut [Value], inbound: Option<Value>) -> OpResult {
    let options = locals[arg_src as usize];
    let result = if OutboundRequest::supports_options(options) {
        send(|workspace| OutboundRequest::from_options(workspace, options))
    } else {
        let value = inbound.unwrap_or(Value::from_bool(false));
        unsafe { value.inc_ref(); }
        (value, OpResult::Continue)
    };
    replace(&mut locals[dst as usize], result)
}

pub fn is_safe_url(url_str: &str) -> Result<(), String> {
    parse_url(url_str).map(|_| ()).map_err(|error| match error {
        HttpFailure::Address(reason) => {
            let level = if reason == ForbiddenAddress::LinkLocal { "HALT.FATAL" } else { "HALT.ERROR" };
            format!("{level}: {reason}")
        }
        HttpFailure::FileUrl => "HALT.FATAL: SSRF - file:// URLs are forbidden".to_owned(),
        HttpFailure::Request(message) => message.to_owned(),
        HttpFailure::BodyLimit => "Body too large".to_owned(),
        HttpFailure::Capacity => "HTTP workspace exhausted".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::is_safe_url;

    #[test]
    fn private_ranges_blocked() {
        assert!(is_safe_url("http://10.0.0.1/x").is_err());
        assert!(is_safe_url("http://192.168.1.1/x").is_err());
        assert!(is_safe_url("http://172.16.0.1/x").is_err());
        assert!(is_safe_url("http://172.31.255.254/x").is_err());
        assert!(is_safe_url("https://172.20.4.4/").is_err());
    }

    #[test]
    fn public_172_ranges_and_localhost_allowed() {
        assert!(is_safe_url("http://172.32.0.1/x").is_ok());
        assert!(is_safe_url("http://172.15.0.1/x").is_ok());
        assert!(is_safe_url("http://172.0.1.2/x").is_ok());
        assert!(is_safe_url("http://172.255.1.1/x").is_ok());
        assert!(is_safe_url("https://example.com/x").is_ok());
        assert!(is_safe_url("http://localhost/x").is_ok());
        assert!(is_safe_url("http://127.0.0.1/x").is_ok());
    }

    #[test]
    fn fatal_ranges_still_blocked() {
        assert!(is_safe_url("http://169.254.1.1/x").is_err());
        assert!(is_safe_url("file:///etc/passwd").is_err());
    }
}
