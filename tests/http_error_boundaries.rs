use std::fs::File;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub mod common;
use common::artifacts::ArtifactDirectory;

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

fn request(port: u16, path: &str) -> std::io::Result<(u16, String)> {
    let mut stream = TcpStream::connect_timeout(
        &([127, 0, 0, 1], port).into(),
        Duration::from_millis(250),
    )?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"
    )?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    let (headers, body) = response.split_once("\r\n\r\n").ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "missing HTTP header boundary")
    })?;
    let status = headers.split_whitespace().nth(1)
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid HTTP status")
        })?;
    Ok((status, body.to_owned()))
}

impl Server {
    fn start(flags: &[&str], workers: usize) -> Self {
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/runtime/http_error_boundaries.xcx");
        for _ in 0..5 {
            let listener = TcpListener::bind(("127.0.0.1", 0)).expect("reserve HTTP test port");
            let port = listener.local_addr().expect("read HTTP test port").port();
            let instance = format!("{:032x}", rand::random::<u128>());
            let directory = ArtifactDirectory::new("http_error_boundaries");
            let stdout = File::create(directory.join("stdout.log")).expect("create stdout log");
            let stderr = File::create(directory.join("stderr.log")).expect("create stderr log");
            drop(listener);
            let child = Command::new(env!("CARGO_BIN_EXE_xcx"))
                .args(flags)
                .arg(&source)
                .env("XCX_TEST_PORT", port.to_string())
                .env("XCX_TEST_WORKERS", workers.to_string())
                .env("XCX_TEST_INSTANCE", &instance)
                .current_dir(&directory)
                .stdout(Stdio::from(stdout))
                .stderr(Stdio::from(stderr))
                .spawn()
                .expect("spawn HTTP error-boundary server");
            let mut server = Self { child, port, instance, directory };
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline {
                if server.child.try_wait().expect("poll HTTP test server").is_some() {
                    break;
                }
                if request(port, "/health").is_ok_and(|(status, body)| {
                    status == 200 && body == server.instance
                }) {
                    return server;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            let diagnostic = std::fs::read_to_string(server.directory.join("stderr.log"))
                .expect("read HTTP startup diagnostic");
            assert!(
                diagnostic.contains("Address already in use")
                    || diagnostic.contains("Only one usage of each socket address")
                    || diagnostic.is_empty(),
                "HTTP server failed to start: {diagnostic}"
            );
        }
        panic!("could not start and identify the HTTP error-boundary server");
    }

    fn assert_response(&self, path: &str, status: u16, expected: &str) {
        let (actual, body) = request(self.port, path)
            .unwrap_or_else(|error| panic!("request {path} failed: {error}"));
        assert_eq!(actual, status, "wrong status for {path}: {body}");
        assert!(body.contains(expected), "wrong body for {path}: {body}");
        assert!(!body.contains("unreachable"), "post-error execution in {path}: {body}");
        let (health, identity) = request(self.port, "/health").expect("health after error");
        assert_eq!(health, 200);
        assert_eq!(identity, self.instance, "request state leaked after {path}");
    }

    fn assert_error_matrix(&self) {
        for path in ["/function", "/direct", "/read", "/reraise"] {
            self.assert_response(path, 500, "Internal Server Error");
        }
        self.assert_response("/function-caught", 409, "map:Map key not found");
        self.assert_response("/read-caught", 409, "read:R403:");
        self.assert_response("/explicit-caught", 409, "explicit:explicit failure");
    }
}

#[test]
fn http_errors_abort_or_recover_across_cold_and_native_function_calls() {
    for flags in [
        &[][..],
        &["--no-jit"][..],
        &["--no-inline"][..],
        &["--no-jit", "--no-inline"][..],
    ] {
        for workers in [1, 2] {
            let server = Server::start(flags, workers);
            server.assert_error_matrix();
            server.assert_response("/warm", 200, "warm=420");
            server.assert_error_matrix();
            let diagnostic = std::fs::read_to_string(server.directory.join("stderr.log"))
                .expect("read HTTP test diagnostic");
            assert!(!diagnostic.contains("JIT disabled"), "{diagnostic}");
            server.directory.complete();
        }
    }
}
