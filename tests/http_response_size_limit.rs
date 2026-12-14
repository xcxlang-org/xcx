use std::io;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

const LIMIT: usize = 50 * 1024 * 1024;

fn response_output(status: u16, count: usize, byte: u8, chunked: bool, flags: &[&str]) -> String {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = server.server_addr().to_ip().unwrap();
    let peer = thread::spawn(move || {
        let request = server.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
        let length = if chunked { None } else { Some(count) };
        let body = io::Read::take(io::repeat(byte), count as u64);
        let response = tiny_http::Response::new(status.into(), Vec::new(), body, length, None);
        request.respond(response)
    });
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/runtime/http_response_size_limit.xcx");
    let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
        .args(flags)
        .arg(fixture)
        .env("XCX_HTTP_LIMIT_TEST_URL", format!("http://{address}/"))
        .output()
        .unwrap();
    let response_result = peer.join().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    if count <= LIMIT {
        response_result.unwrap();
    }
    String::from_utf8(output.stdout).unwrap().replace("\r\n", "\n")
}

#[test]
fn response_limit_covers_status_errors_chunking_and_lossy_text() {
    for flags in [&[][..], &["--no-jit"][..]] {
        assert_eq!(response_output(200, LIMIT, b'x', false, flags).trim(), "200\ntrue\n52428800");
        assert_eq!(response_output(404, 3, b'x', false, flags).trim(), "404\nfalse\n3");
        for (status, count, byte, chunked) in [
            (200, LIMIT + 1, b'x', false),
            (500, LIMIT + 1, b'x', true),
            (404, LIMIT / 3 + 1, 0xff, false),
        ] {
            assert_eq!(response_output(status, count, byte, chunked, flags).trim(), "413\nfalse\nBody too large");
        }
    }
}
