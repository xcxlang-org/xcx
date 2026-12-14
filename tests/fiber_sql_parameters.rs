use std::fs::File;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub mod common;
use common::artifacts::ArtifactDirectory;

const MODES: &[&[&str]] = &[
    &[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"],
];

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
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    write!(stream, "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
    let mut raw = String::new();
    stream.read_to_string(&mut raw)?;
    let (head, body) = raw.split_once("\r\n\r\n")
        .ok_or_else(|| std::io::Error::other("missing HTTP header boundary"))?;
    let status = head.split_whitespace().nth(1).and_then(|value| value.parse().ok())
        .ok_or_else(|| std::io::Error::other("invalid HTTP status"))?;
    Ok((status, body.to_owned()))
}

impl Server {
    fn start(flags: &[&str], workers: usize) -> Self {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        for _ in 0..5 {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let port = listener.local_addr().unwrap().port();
            let instance = format!("{:032x}", rand::random::<u128>());
            let directory = ArtifactDirectory::new("fiber_sql_parameters");
            let stdout = File::create(directory.join("stdout.log")).unwrap();
            let stderr = File::create(directory.join("stderr.log")).unwrap();
            drop(listener);
            let child = Command::new(env!("CARGO_BIN_EXE_xcx"))
                .args(flags).arg(root.join("tests/fixtures/runtime/http_sql_parameter_binding.xcx"))
                .env("XCX_TEST_PORT", port.to_string())
                .env("XCX_TEST_WORKERS", workers.to_string())
                .env("XCX_TEST_INSTANCE", &instance)
                .current_dir(&directory).stdout(Stdio::from(stdout))
                .stderr(Stdio::from(stderr)).spawn().unwrap();
            let mut server = Self { child, port, instance, directory };
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline {
                if server.child.try_wait().unwrap().is_some() { break; }
                if request(port, "/health").is_ok_and(|(status, body)| {
                    status == 200 && body == server.instance
                }) { return server; }
                std::thread::sleep(Duration::from_millis(25));
            }
            let stdout = std::fs::read_to_string(server.directory.join("stdout.log")).unwrap();
            let stderr = std::fs::read_to_string(server.directory.join("stderr.log")).unwrap();
            assert!(
                stderr.contains("Address already in use")
                    || stderr.contains("Only one usage of each socket address"),
                "parameter server failed: {flags:?}, workers={workers}: {stdout}\n{stderr}",
            );
        }
        panic!("could not reserve a port for the parameter server");
    }

    fn health(&self) {
        assert_eq!(request(self.port, "/health").unwrap(), (200, self.instance.clone()));
    }

    fn assert_rows(&self, path: &str) {
        let (status, body) = request(self.port, path).unwrap();
        assert_eq!(status, 200, "{path}: {body}");
        let rows: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(rows, serde_json::json!([{"id":1,"name":"ala"}]), "{path}");
        self.health();
    }

    fn assert_failure(&self, path: &str) {
        let (status, body) = request(self.port, path).unwrap();
        assert_eq!(status, 500, "{path}: {body}");
        assert!(!body.contains("UNREACHABLE"), "{path}: {body}");
        self.health();
    }
}

#[test]
fn void_fiber_names_matching_type_tokens_accept_json_array_parameters() {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/runtime/fiber_contextual_names.xcx");
    for flags in MODES {
        let output = common::run_file(&source, flags);
        assert!(output.ok(), "{flags:?}: {}\n{}", output.stdout, output.stderr);
        let stdout = common::normalize(&output.stdout);
        assert_eq!(stdout.trim(), "COUNT=2\nCOUNT=2\nCOUNT=2\nCOUNT=2\nFIRST=7\nLAST=9");
        assert!(output.stderr.is_empty(), "{flags:?}: {}", output.stderr);
    }
}

#[test]
fn dynamic_sql_parameters_bind_in_http_and_failures_abort_or_recover() {
    for flags in MODES {
        for workers in [1, 2] {
            let server = Server::start(flags, workers);
            server.assert_failure("/function-missing");
            for _ in 0..2 {
                for path in ["/dynamic", "/native", "/function"] {
                    server.assert_rows(path);
                }
                for path in ["/missing", "/function-missing"] {
                    server.assert_failure(path);
                }
                let (status, message) = request(server.port, "/recover").unwrap();
                assert_eq!(status, 409, "{flags:?}, workers={workers}: {message}");
                assert!(message.starts_with("R403:"), "{message}");
                assert!(message.contains("Got 0, needed 2"), "{message}");
                assert!(!message.contains("UNREACHABLE"), "{message}");
                server.health();
                server.assert_rows("/dynamic");
            }
            let stdout = std::fs::read_to_string(server.directory.join("stdout.log")).unwrap();
            assert!(!stdout.contains("UNREACHABLE"), "{flags:?}, workers={workers}: {stdout}");
            server.directory.complete();
        }
    }
}
