use std::io::{self, Cursor, Read};
use std::net::TcpListener;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

const PEER_DEADLINE: Duration = Duration::from_secs(10);

fn run(fixture: &str, url: &str, source: Option<&str>, flags: &[&str]) -> String {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/runtime").join(fixture);
    let mut command = Command::new(env!("CARGO_BIN_EXE_xcx"));
    command.args(flags).arg(file).env("XCX_HTTP_WORKSPACE_URL", url);
    if let Some(source) = source { command.env("XCX_HTTP_SOURCE_URL", source); }
    let output = command.output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap().replace("\r\n", "\n")
}

struct ZeroPairs {
    offset: usize,
    length: usize,
}

impl Read for ZeroPairs {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = buffer.len().min(self.length - self.offset);
        for (index, byte) in buffer[..count].iter_mut().enumerate() {
            *byte = b"0,"[(self.offset + index) % 2];
        }
        self.offset += count;
        Ok(count)
    }
}

#[test]
fn dense_json_cannot_escape_the_workspace_and_the_vm_can_parse_again() {
    for flags in [&[][..], &["--no-jit"][..]] {
        let peer = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}", peer.server_addr().to_ip().unwrap());
        let worker = thread::spawn(move || {
            let request = peer.recv_timeout(PEER_DEADLINE).unwrap().unwrap();
            assert_eq!(request.url(), "/dense");
            let pairs = ZeroPairs { offset: 0, length: 20 * 1024 * 1024 };
            let length = pairs.length + 3;
            let body = Cursor::new(b"[").chain(pairs).chain(Cursor::new(b"0]"));
            request.respond(tiny_http::Response::new(200.into(), Vec::new(), body, Some(length), None)).unwrap();
            let request = peer.recv_timeout(PEER_DEADLINE).unwrap().unwrap();
            assert_eq!(request.url(), "/next");
            request.respond(tiny_http::Response::from_string(r#"{"id":1,"id":2,"kind":"a\u0062"}"#)).unwrap();
        });
        let result = run("http_workspace_response_recovery.xcx", &url, None, flags);
        worker.join().unwrap();
        assert_eq!(result.trim(), "0\nfalse\nHTTP workspace exhausted\n200\n2\nab");
    }
}

#[test]
fn expanding_request_is_rejected_before_connecting() {
    let destination = TcpListener::bind("127.0.0.1:0").unwrap();
    destination.set_nonblocking(true).unwrap();
    let target = format!("http://{}/", destination.local_addr().unwrap());
    let source = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let source_url = format!("http://{}/", source.server_addr().to_ip().unwrap());
    let peer = thread::spawn(move || {
        let request = source.recv_timeout(PEER_DEADLINE).unwrap().unwrap();
        let bytes = 9 * 1024 * 1024;
        let body = io::repeat(1).take(bytes as u64);
        request.respond(tiny_http::Response::new(200.into(), Vec::new(), body, Some(bytes), None)).unwrap();
    });
    let result = run("http_workspace_request_encoding.xcx", &target, Some(&source_url), &[]);
    peer.join().unwrap();
    assert_eq!(result.trim(), "0\nfalse\nHTTP request body too large");
    let error = destination.accept().unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
}
