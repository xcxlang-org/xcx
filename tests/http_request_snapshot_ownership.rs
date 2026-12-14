use std::sync::{Arc, atomic::Ordering};
use std::thread;
use std::time::Duration;

use parking_lot::RwLock;
use xcx::runtime::builtin::net::client;
use xcx::vm::core::vm::{ActiveVmGuard, OpResult, VM};
use xcx::vm::object::{JsonObj, JsonVal, StringObj};
use xcx::vm::value::Value;

struct Values([Value; 2]);

impl Drop for Values {
    fn drop(&mut self) {
        for value in self.0 { unsafe { value.dec_ref(); } }
    }
}

fn string(text: &str) -> JsonVal {
    JsonVal::String(Arc::new(StringObj::new(text.as_bytes().to_vec())))
}

#[test]
fn request_snapshots_release_collection_locks_and_keep_the_original_body() {
    let peer = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", peer.server_addr().to_ip().unwrap());
    let original = "a".repeat(2 * 1024 * 1024);
    let body = Arc::new(RwLock::new(vec![(Arc::new("payload".to_owned()), string(&original))]));
    let options = Arc::new(RwLock::new(vec![
        (Arc::new("url".to_owned()), string(&url)),
        (Arc::new("method".to_owned()), string("POST")),
        (Arc::new("body".to_owned()), JsonVal::Object(Arc::clone(&body))),
    ]));
    let vm = Arc::new(VM::new());
    let owner = Arc::clone(&vm);
    let input = Arc::clone(&options);
    let caller = thread::spawn(move || {
        let _active = ActiveVmGuard::new(owner.as_ref());
        let mut values = Values([
            Value::from_bool(false),
            Value::from_json(Arc::new(JsonObj::new(JsonVal::Object(input)))),
        ]);
        assert!(matches!(client::request(0, 1, &mut values.0, None), OpResult::Continue));
        let response = values.0[0].as_json();
        let JsonVal::Object(fields) = &response.root else { panic!("HTTP response object"); };
        assert!(fields.read().iter().any(|(name, value)| name.as_str() == "status" && matches!(value, JsonVal::Int(200))));
    });
    let mut request = peer.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    {
        let mut writable = options.try_write().expect("HTTP I/O kept the options collection locked");
        writable.retain(|(name, _)| name.as_str() != "url");
        writable.push((Arc::new("url".to_owned()), string("http://invalid.invalid/")));
    }
    {
        let mut writable = body.try_write().expect("HTTP I/O kept the body collection locked");
        writable[0].1 = string("changed after snapshot");
    }
    let mut received = Vec::new();
    request.as_reader().read_to_end(&mut received).unwrap();
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&received).unwrap(), serde_json::json!({"payload":original}));
    request.respond(tiny_http::Response::from_string("ok")).unwrap();
    caller.join().unwrap();
    assert_eq!(vm.error_count.load(Ordering::Acquire), 0);
}
