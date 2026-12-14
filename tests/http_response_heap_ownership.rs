#[path = "mail_preparation/heap_measurement.rs"]
mod heap_measurement;

#[global_allocator]
static ALLOCATOR: heap_measurement::MeasuringAllocator = heap_measurement::MeasuringAllocator;

use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use xcx::runtime::builtin::net::client;
use xcx::vm::core::vm::{ActiveVmGuard, OpResult, VM};
use xcx::vm::object::{JsonVal, StringObj};
use xcx::vm::value::Value;

struct Inputs {
    method: Value,
    locals: [Value; 3],
}

impl Inputs {
    fn new(url: String) -> Self {
        Self {
            method: Value::from_string(Arc::new(StringObj::new(b"GET".to_vec()))),
            locals: [
                Value::from_bool(false),
                Value::from_string(Arc::new(StringObj::new(url.into_bytes()))),
                Value::from_bool(false),
            ],
        }
    }

    fn request(&mut self) {
        let result = client::call(0, 0, 1, 2, &mut self.locals, &[self.method]);
        assert!(matches!(result, OpResult::Continue));
        let response = self.locals[0].as_json();
        assert_eq!(Arc::strong_count(&response), 2);
        let response_weak = Arc::downgrade(&response);
        let JsonVal::Object(fields) = &response.root else { panic!("HTTP result object"); };
        let fields = fields.read();
        let text = fields.iter().find_map(|(name, value)| {
            match (name.as_str(), value) {
                ("text", JsonVal::String(text)) => Some(Arc::downgrade(text)),
                _ => None,
            }
        }).unwrap();
        let body = fields.iter().find_map(|(name, value)| {
            match (name.as_str(), value) {
                ("body", JsonVal::Object(body)) => Some(Arc::clone(body)),
                _ => None,
            }
        }).unwrap();
        let key = {
            let members = body.read();
            assert!(members.iter().any(|(name, value)| name.as_str() == "id" && matches!(value, JsonVal::Int(7))));
            Arc::downgrade(&members.iter().find(|(name, _)| name.starts_with("key_")).unwrap().0)
        };
        drop(body);
        drop(fields);
        drop(response);
        unsafe { self.locals[0].dec_ref(); }
        self.locals[0] = Value::from_bool(false);
        assert!(response_weak.upgrade().is_none());
        assert!(text.upgrade().is_none());
        assert!(key.upgrade().is_none());
    }
}

impl Drop for Inputs {
    fn drop(&mut self) {
        unsafe {
            self.method.dec_ref();
            for value in self.locals { value.dec_ref(); }
        }
    }
}

#[test]
fn http_reply_keys_text_and_result_objects_are_released_after_each_call() {
    let peer = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = peer.server_addr().to_ip().unwrap();
    let (release, finished) = mpsc::channel();
    let worker = thread::spawn(move || {
        let suffix = "x".repeat(192 * 1024);
        for index in 0..288 {
            let request = peer.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
            let body = format!(r#"{{"id":7,"key_{index}_{suffix}":0}}"#);
            request.respond(tiny_http::Response::from_string(body)).unwrap();
        }
        finished.recv_timeout(Duration::from_secs(10)).unwrap();
    });
    let vm = VM::new();
    let _active = ActiveVmGuard::new(&vm);
    let mut inputs = Inputs::new(format!("http://{address}/"));
    for _ in 0..32 { inputs.request(); }
    let before = xcx::runtime::memory::sample_process_memory().unwrap();
    let heap = heap_measurement::measure(|| {
        for _ in 32..288 { inputs.request(); }
    });
    let after = xcx::runtime::memory::sample_process_memory().unwrap();
    println!("HTTP live heap {heap:?}; process before={before:?}, after={after:?}");
    assert!(heap.retained_bytes < 1024 * 1024, "{heap:?}");
    assert!(heap.peak_bytes < 4 * 1024 * 1024, "{heap:?}");
    release.send(()).unwrap();
    worker.join().unwrap();
}
