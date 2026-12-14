#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Barrier, mpsc};
use std::time::{Duration, Instant};

struct Server {
    child: Child,
    port: u16,
    instance: String,
    directory: ArtifactDirectory,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Response {
    status: u16,
    retry_after: Option<String>,
    body: String,
}

fn connect(port: u16) -> TcpStream {
    let stream = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(2)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    stream.set_write_timeout(Some(Duration::from_secs(30))).unwrap();
    stream
}

fn response(stream: TcpStream) -> Response {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let status = line.split_whitespace().nth(1).expect("HTTP status line").parse().unwrap();
    let mut length = None;
    let mut retry_after = None;
    loop {
        line.clear();
        assert_ne!(reader.read_line(&mut line).unwrap(), 0, "truncated HTTP headers");
        if line == "\r\n" { break; }
        let (name, value) = line.split_once(':').expect("HTTP header");
        if name.eq_ignore_ascii_case("content-length") {
            length = Some(value.trim().parse::<usize>().unwrap());
        }
        if name.eq_ignore_ascii_case("retry-after") {
            retry_after = Some(value.trim().to_owned());
        }
    }
    let length = length.expect("sized test response");
    assert!(length <= 4096);
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    Response { status, retry_after, body: String::from_utf8(body).unwrap() }
}

fn request(port: u16, bytes: &[u8]) -> Response {
    let mut stream = connect(port);
    stream.write_all(bytes).unwrap();
    response(stream)
}

fn start(flags: &[&str], workers: usize) -> Server {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let instance = format!("{:032x}", rand::random::<u128>());
    let directory = ArtifactDirectory::new("http_admission_barrier");
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/runtime/http_admission_barrier.xcx");
    drop(listener);
    let child = Command::new(env!("CARGO_BIN_EXE_xcx"))
        .args(flags).arg(source).current_dir(&directory)
        .env("XCX_TEST_PORT", port.to_string()).env("XCX_TEST_WORKERS", workers.to_string())
        .env("XCX_TEST_INSTANCE", &instance)
        .stdout(Stdio::from(File::create(directory.join("stdout.log")).unwrap()))
        .stderr(Stdio::from(File::create(directory.join("stderr.log")).unwrap()))
        .spawn().unwrap();
    let mut server = Server { child, port, instance, directory };
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(server.child.try_wait().unwrap().is_none(), "server exited:\n{}\n{}",
            std::fs::read_to_string(server.directory.join("stdout.log")).unwrap(),
            std::fs::read_to_string(server.directory.join("stderr.log")).unwrap());
        assert!(Instant::now() < deadline, "server did not become ready");
        if let Ok(mut stream) = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(100)) {
            stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            stream.set_write_timeout(Some(Duration::from_secs(2))).unwrap();
            stream.write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
            let reply = response(stream);
            assert_eq!(reply.status, 200);
            assert_eq!(reply.body, server.instance);
            return server;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn saturation_rejects_excess_requests_and_keeps_body_limit_priority() {
    let server = start(&["--threshold=1", "--no-inline"], 8);
    let barrier = Arc::new(Barrier::new(301));
    let (sender, receiver) = mpsc::channel();
    let mut threads = Vec::new();
    for _ in 0..300 {
        let mut stream = connect(server.port);
        let barrier = Arc::clone(&barrier);
        let sender = sender.clone();
        threads.push(std::thread::spawn(move || {
            barrier.wait();
            stream.write_all(b"GET /hold HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            let reply = response(stream);
            sender.send(reply).unwrap();
        }));
    }
    drop(sender);
    barrier.wait();
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut rejected = 0;
    while rejected < 36 {
        let reply = receiver.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .expect("all excess requests must be rejected before any handler is released");
        assert_eq!(reply.status, 503);
        assert_eq!(reply.retry_after.as_deref(), Some("1"));
        assert!(reply.body.contains("server busy"));
        rejected += 1;
    }
    let oversized = request(server.port, b"POST /hold HTTP/1.1\r\nHost: localhost\r\nContent-Length: 17\r\nConnection: close\r\n\r\nxxxxxxxxxxxxxxxxx");
    assert_eq!(oversized.status, 413);
    assert!(oversized.body.contains("payload too large"));
    std::fs::write(server.directory.join("release.flag"), b"release").unwrap();
    let mut accepted = 0;
    let already_received = rejected;
    for _ in already_received..300 {
        let reply = receiver.recv_timeout(Duration::from_secs(20)).unwrap();
        match reply.status {
            200 => {
                assert!(reply.body.contains("\"released\":true"));
                accepted += 1;
            }
            503 => {
                assert_eq!(reply.retry_after.as_deref(), Some("1"));
                assert!(reply.body.contains("server busy"));
                rejected += 1;
            }
            status => panic!("unexpected admission status {status}: {}", reply.body),
        }
    }
    for thread in threads { thread.join().unwrap(); }
    assert!(accepted >= 1);
    assert!(rejected >= 36, "eight workers and 256 queue slots admit at most 264 requests while handlers are held");
    assert_eq!(accepted + rejected, 300);
    server.directory.complete();
}

#[test]
fn real_chunked_bodies_enforce_the_exact_limit_and_leave_the_server_available() {
    for workers in [1, 8] {
        let server = start(&["--threshold=1", "--no-inline"], workers);
        std::fs::write(server.directory.join("release.flag"), b"release").unwrap();
        let exact = request(server.port, b"POST /hold HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n10\r\nxxxxxxxxxxxxxxxx\r\n0\r\n\r\n");
        assert_eq!(exact.status, 200);
        let oversized = request(server.port, b"POST /hold HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n10\r\nxxxxxxxxxxxxxxxx\r\n1\r\nx\r\n0\r\n\r\n");
        assert_eq!(oversized.status, 413);
        assert!(oversized.body.contains("payload too large"));
        let health = request(server.port, b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        assert_eq!(health.status, 200);
        assert_eq!(health.body, server.instance);
        server.directory.complete();
    }
}
