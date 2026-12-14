use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

#[test]
fn outbound_request_uses_the_same_payload_and_result_in_every_execution_mode() {
    let flags: &[&[&str]] = &[&[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"]];
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/runtime/http_outbound_request_contract.xcx");
    for flags in flags {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let address = server.server_addr().to_ip().unwrap();
        let peer = thread::spawn(move || {
            let mut request = server.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
            assert_eq!(request.method(), &tiny_http::Method::Post);
            assert_eq!(request.url(), "/contract");
            for (name, expected) in [("X-Request-Contract", "owned"), ("Content-Type", "application/json")] {
                let header = request.headers().iter().find(|header| header.field.equiv(name)).unwrap();
                assert_eq!(header.value.as_str(), expected);
            }
            let mut payload = String::new();
            request.as_reader().read_to_string(&mut payload).unwrap();
            assert_eq!(serde_json::from_str::<serde_json::Value>(&payload).unwrap(), serde_json::json!({"id": 7}));
            request.respond(tiny_http::Response::from_string("accepted").with_status_code(422)).unwrap();
        });
        let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .args(*flags)
            .arg(&fixture)
            .env("XCX_HTTP_CONTRACT_URL", format!("http://{address}/contract"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{flags:?}: {}", String::from_utf8_lossy(&output.stderr));
        peer.join().unwrap();
        let output = String::from_utf8(output.stdout).unwrap().replace("\r\n", "\n");
        assert_eq!(output.trim(), "422\naccepted\n0\nfalse", "{flags:?}");
    }
}
