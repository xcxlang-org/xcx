use std::fs::File;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub mod common;
use common::artifacts::ArtifactDirectory;

struct Server { child: Child, port: u16, directory: ArtifactDirectory }

impl Drop for Server {
    fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); }
}

struct Response { status: u16, headers: Vec<(String, String)>, body: String }

fn request(port: u16, method: &str, path: &str, origin: &str) -> std::io::Result<Response> {
    let mut stream = TcpStream::connect_timeout(&([127,0,0,1], port).into(), Duration::from_millis(250))?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    write!(stream, "{method} {path} HTTP/1.1\r\nHost: localhost\r\nOrigin: {origin}\r\nAccess-Control-Request-Method: GET\r\nAccess-Control-Request-Headers: X-Client\r\nConnection: close\r\n\r\n")?;
    let mut raw = String::new();
    stream.read_to_string(&mut raw)?;
    let (head, body) = raw.split_once("\r\n\r\n").ok_or_else(|| std::io::Error::other("missing header boundary"))?;
    let status = head.split_whitespace().nth(1).and_then(|value| value.parse().ok())
        .ok_or_else(|| std::io::Error::other("invalid HTTP status"))?;
    let headers = head.lines().skip(1).filter_map(|line| line.split_once(':'))
        .map(|(name,value)| (name.to_ascii_lowercase(), value.trim().to_owned())).collect();
    Ok(Response { status, headers, body: body.to_owned() })
}

fn start(flags: &[&str], workers: usize) -> Server {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for _ in 0..5 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let instance = format!("{:032x}", rand::random::<u128>());
        let directory = ArtifactDirectory::new("http_json_response_contract");
        drop(listener);
        let child = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .args(flags).arg(root.join("tests/fixtures/runtime/http_json_response_contract.xcx"))
            .env("XCX_TEST_PORT", port.to_string()).env("XCX_TEST_WORKERS", workers.to_string())
            .env("XCX_TEST_INSTANCE", &instance).current_dir(&directory)
            .stdout(Stdio::from(File::create(directory.join("stdout.log")).unwrap()))
            .stderr(Stdio::from(File::create(directory.join("stderr.log")).unwrap()))
            .spawn().unwrap();
        let mut server = Server { child, port, directory };
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if server.child.try_wait().unwrap().is_some() { break; }
            if request(port, "GET", "/health", "https://client.example")
                .is_ok_and(|response| response.status == 200 && response.body == instance) { return server; }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
    panic!("HTTP contract server failed to start: {flags:?}, workers={workers}");
}

fn header<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
    response.headers.iter().find(|(key,_)| key == name).map(|(_,value)| value.as_str())
}

#[test]
fn cors_requires_explicit_headers_and_json_set_returns_the_mutated_object() {
    let modes: &[&[&str]] = &[&[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"]];
    for flags in modes {
        for workers in [1,2] {
            let server = start(flags, workers);
            for origin in ["https://client.example", "https://untrusted.example"] {
                for (path, status) in [("/health",200), ("/result",200), ("/fail",500), ("/absent",404)] {
                    let response = request(server.port, "GET", path, origin).unwrap();
                    assert_eq!(response.status, status, "{flags:?} workers={workers} {path}: {}", response.body);
                    assert!(!response.headers.iter().any(|(name,_)| name.starts_with("access-control-")), "{}: {:?}", path, response.headers);
                    if path == "/result" {
                        let body: serde_json::Value = serde_json::from_str(&response.body).unwrap();
                        assert_eq!(body, serde_json::json!({"value":60,"nested":{"item":"ok"},"ready":true}));
                    }
                }
                let response = request(server.port, "GET", "/explicit", origin).unwrap();
                assert_eq!(response.status, 200);
                assert_eq!(header(&response, "access-control-allow-origin"), Some("https://client.example"));
                assert_eq!(header(&response, "access-control-allow-methods"), None);
                assert_eq!(header(&response, "access-control-allow-headers"), None);
            }
            let response = request(server.port, "OPTIONS", "/explicit", "https://client.example").unwrap();
            assert_eq!(response.status, 204);
            assert_eq!(header(&response, "access-control-allow-origin"), Some("https://client.example"));
            assert_eq!(header(&response, "access-control-allow-methods"), Some("GET, OPTIONS"));
            assert_eq!(header(&response, "access-control-allow-headers"), Some("X-Client"));
            assert_eq!(header(&response, "vary"), Some("Origin"));
            server.directory.complete();
        }
    }
}
