#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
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

fn request(port: u16, path: &str) -> std::io::Result<(u16, String)> {
    let mut stream = TcpStream::connect_timeout(
        &([127, 0, 0, 1], port).into(), Duration::from_millis(250),
    )?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    write!(stream, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    let (headers, body) = response.split_once("\r\n\r\n")
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "missing HTTP header boundary"))?;
    let status = headers.split_whitespace().nth(1).and_then(|status| status.parse().ok())
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid HTTP status"))?;
    Ok((status, body.to_owned()))
}

impl Server {
    fn start(flags: &[&str], workers: usize) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("reserve HTTP test port");
        let port = listener.local_addr().unwrap().port();
        let instance = format!("{:032x}", rand::random::<u128>());
        let directory = ArtifactDirectory::new("http_json_parse_cache");
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/runtime/http_json_parse_cache.xcx");
        let stdout = File::create(directory.join("stdout.log")).unwrap();
        let stderr = File::create(directory.join("stderr.log")).unwrap();
        drop(listener);
        let child = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .args(flags).arg(fixture)
            .env("XCX_TEST_PORT", port.to_string())
            .env("XCX_TEST_WORKERS", workers.to_string())
            .env("XCX_TEST_INSTANCE", &instance)
            .current_dir(&directory)
            .stdout(Stdio::from(stdout)).stderr(Stdio::from(stderr))
            .spawn().expect("start JSON cache HTTP fixture");
        let mut server = Self { child, port, instance, directory };
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if server.child.try_wait().expect("poll JSON cache HTTP fixture").is_some() {
                break;
            }
            if request(port, "/health").is_ok_and(|(status, body)| status == 200 && body == server.instance) {
                return server;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("JSON cache server did not become ready: {}",
            fs::read_to_string(server.directory.join("stderr.log")).unwrap());
    }

    fn assert_response(&self, path: &str, expected_status: u16, expected_body: &str) {
        let (status, body) = request(self.port, path).expect("HTTP cache request");
        assert_eq!(status, expected_status, "{path}: {body}");
        assert_eq!(body, expected_body, "{path}");
        let (health, identity) = request(self.port, "/health").expect("health after parse");
        assert_eq!(health, 200);
        assert_eq!(identity, self.instance);
    }

    fn finish(mut self, expected_errors: usize) {
        self.child.kill().expect("stop JSON cache test server");
        self.child.wait().expect("reap JSON cache test server");
        let stderr = fs::read_to_string(self.directory.join("stderr.log")).unwrap();
        assert_eq!(stderr.matches("Invalid JSON (R305):").count(), expected_errors, "{stderr}");
        assert!(!stderr.contains("Falling back to the interpreter"), "{stderr}");
        self.directory.complete();
    }
}

#[test]
fn repeated_invalid_json_fails_while_valid_cache_entries_keep_working() {
    for flags in [
        &["--threshold=1"][..], &["--no-jit"][..],
        &["--threshold=1", "--no-inline"][..], &["--no-jit", "--no-inline"][..],
    ] {
        for workers in [1, 2] {
            let server = Server::start(flags, workers);
            for _ in 0..8 {
                server.assert_response("/false", 200, "false");
                server.assert_response("/invalid-direct", 500, "Internal Server Error");
                server.assert_response("/object", 200, "{\"items\":[1,2]}");
                server.assert_response("/invalid-function", 500, "Internal Server Error");
                server.assert_response("/relaxed", 200, "[1,2]");
            }
            server.finish(16);
        }
    }
}
