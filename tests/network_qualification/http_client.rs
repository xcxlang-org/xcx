use std::sync::Arc;

use xcx::runtime::builtin::net::client;
use xcx::vm::core::vm::{ActiveVmGuard, OpResult, VM};
use xcx::vm::object::{JsonObj, JsonVal};
use xcx::vm::value::Value;

struct RequestValues([Value; 2]);

impl Drop for RequestValues {
    fn drop(&mut self) {
        for value in self.0 { unsafe { value.dec_ref(); } }
    }
}

pub fn request(vm: &VM, url: &str, timeout_ms: i64) -> (i64, Option<String>, usize) {
    let _active = ActiveVmGuard::new(vm);
    let options = JsonVal::from_serde(serde_json::json!({ "url": url, "timeout": timeout_ms }));
    let mut values = RequestValues([
        Value::from_bool(false),
        Value::from_json(Arc::new(JsonObj::new(options))),
    ]);
    assert!(matches!(client::request(0, 1, &mut values.0, None), OpResult::Continue));
    let response = values.0[0].as_json();
    let JsonVal::Object(fields) = &response.root else { panic!("HTTP result object"); };
    let fields = fields.read();
    let status = fields.iter().find_map(|(key, value)| {
        match (key.as_str(), value) {
            ("status", JsonVal::Int(status)) => Some(*status),
            _ => None,
        }
    }).unwrap();
    let error = fields.iter().find_map(|(key, value)| {
        match (key.as_str(), value) {
            ("error", JsonVal::String(error)) => Some(String::from_utf8(error.data.clone()).unwrap()),
            _ => None,
        }
    });
    let bytes = fields.iter().find_map(|(key, value)| {
        match (key.as_str(), value) {
            ("text", JsonVal::String(text)) => Some(text.data.len()),
            _ => None,
        }
    }).unwrap_or(0);
    (status, error, bytes)
}
