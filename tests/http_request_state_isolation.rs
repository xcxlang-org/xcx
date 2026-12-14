#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Server {
    child: Child,
    port: u16,
    directory: ArtifactDirectory,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn request(port: u16, path: &str) -> std::io::Result<String> {
    let mut stream = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(250))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    write!(stream, "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    let (headers, body) = response.split_once("\r\n\r\n").expect("HTTP response boundary");
    assert_eq!(headers.split_whitespace().nth(1), Some("200"), "{response}");
    Ok(body.into())
}

fn state(server: &Server, path: &str, changed: bool) {
    let body = request(server.port, path).expect("state response");
    let mut expected = serde_json::json!({"visits":0,"array":1,"map":0,"set":1,"table":0,"json":0});
    if changed { expected = serde_json::json!({"visits":1,"array":2,"map":1,"set":2,"table":1,"json":1}); }
    if path == "/hooked" { expected["hook"] = "visible".into(); }
    assert_eq!(serde_json::from_str::<serde_json::Value>(&body).unwrap(), expected, "{path}");
}

#[test]
fn requests_isolate_mutation_and_fibers_while_hooks_share_the_request_session() {
    for flags in [
        &["--threshold=1"][..], &["--no-jit"][..],
        &["--threshold=1", "--no-inline"][..], &["--no-jit", "--no-inline"][..],
    ] {
        for workers in [1, 2] {
            let directory = ArtifactDirectory::new("http_request_state_isolation");
            let reserved = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let port = reserved.local_addr().unwrap().port();
            let identity = format!("{:032x}", rand::random::<u128>());
            let stderr_path = directory.join("stderr.log");
            let stderr = std::fs::File::create(&stderr_path).unwrap();
            drop(reserved);
            let child = Command::new(env!("CARGO_BIN_EXE_xcx"))
                .args(flags).arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/runtime/http_request_state_isolation.xcx"))
                .env("XCX_TEST_PORT", port.to_string()).env("XCX_TEST_WORKERS", workers.to_string())
                .env("XCX_TEST_INSTANCE", &identity).current_dir(&directory)
                .stdout(Stdio::null()).stderr(Stdio::from(stderr)).spawn().unwrap();
            let mut server = Server { child, port, directory };
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                if request(port, "/health").is_ok_and(|body| body == identity) { break; }
                assert!(server.child.try_wait().unwrap().is_none() && Instant::now() < deadline,
                    "server unavailable: {}", std::fs::read_to_string(&stderr_path).unwrap());
                std::thread::sleep(Duration::from_millis(20));
            }
            for _ in 0..8 {
                state(&server, "/read", false);
                state(&server, "/mutate", true);
                state(&server, "/read", false);
                state(&server, "/hooked", true);
                state(&server, "/read", false);
                let body = request(port, "/fiber").unwrap();
                assert_eq!(serde_json::from_str::<serde_json::Value>(&body).unwrap(), serde_json::json!({"value":11}));
            }
            server.child.kill().unwrap();
            server.child.wait().unwrap();
            let stderr = std::fs::read_to_string(&stderr_path).unwrap();
            assert!(stderr.is_empty(), "{flags:?}, workers={workers}: {stderr}");
            server.directory.complete();
        }
    }
}
