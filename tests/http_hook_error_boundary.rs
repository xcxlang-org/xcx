#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn request(port: u16, path: &str) -> std::io::Result<(u16, String)> {
    let mut stream = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(250))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    write!(stream, "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    let (headers, body) = response.split_once("\r\n\r\n").expect("HTTP response boundary");
    let status = headers.split_whitespace().nth(1).unwrap().parse().unwrap();
    Ok((status, body.into()))
}

#[test]
fn an_uncaught_before_hook_error_aborts_the_request_before_the_handler() {
    for flags in [
        &["--threshold=1"][..], &["--no-jit"][..],
        &["--threshold=1", "--no-inline"][..], &["--no-jit", "--no-inline"][..],
    ] {
        for workers in [1, 2] {
            let directory = ArtifactDirectory::new("http_hook_error_boundary");
            let reserved = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let port = reserved.local_addr().unwrap().port();
            let identity = format!("{:032x}", rand::random::<u128>());
            let errors = directory.join("stderr.log");
            let stderr = std::fs::File::create(&errors).unwrap();
            let output = directory.join("stdout.log");
            let stdout = std::fs::File::create(&output).unwrap();
            drop(reserved);
            let child = Command::new(env!("CARGO_BIN_EXE_xcx"))
                .args(flags).arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/runtime/http_hook_error_boundary.xcx"))
                .env("XCX_TEST_PORT", port.to_string()).env("XCX_TEST_WORKERS", workers.to_string())
                .env("XCX_TEST_INSTANCE", &identity).current_dir(&directory)
                .stdout(Stdio::from(stdout)).stderr(Stdio::from(stderr)).spawn().unwrap();
            let mut server = Server(child);
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                if request(port, "/health").is_ok_and(|(status, body)| status == 200 && body == identity) { break; }
                assert!(server.0.try_wait().unwrap().is_none() && Instant::now() < deadline,
                    "server unavailable: {}\n{}", std::fs::read_to_string(&errors).unwrap(), std::fs::read_to_string(&output).unwrap());
                std::thread::sleep(Duration::from_millis(20));
            }
            for _ in 0..3 {
                for path in ["/protected", "/explicit-error", "/sql-error", "/global-failure"] {
                    let (status, body) = request(port, path).unwrap();
                    assert_eq!(status, 500, "{flags:?}, workers={workers}, {path}: {body}");
                    assert!(!body.contains("UNEXPECTED_HANDLER_EXECUTION"));
                    assert!(!directory.join("late-hook.flag").exists(), "later hook ran after {path}");
                    assert_eq!(request(port, "/health").unwrap(), (200, identity.clone()));
                }
                assert_eq!(request(port, "/recovered").unwrap(), (200, "RECOVERED".into()));
                assert_eq!(request(port, "/responded").unwrap(), (401, "BLOCKED".into()));
                assert!(!directory.join("late-hook.flag").exists());
                assert_eq!(request(port, "/pass").unwrap(), (200, identity.clone()));
            }
            let errors = std::fs::read_to_string(&errors).unwrap();
            assert!(errors.contains("R305"), "{errors}");
            assert!(errors.contains("R403") && errors.contains("HOOK_CALL_REJECTED"), "{errors}");
            server.0.kill().unwrap();
            server.0.wait().unwrap();
            directory.complete();
        }
    }
}
