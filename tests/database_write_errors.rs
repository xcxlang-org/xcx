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

struct Process {
    child: Child,
    directory: ArtifactDirectory,
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn spawn(fixture: &str, flags: &[&str], environment: &[(&str, String)]) -> Process {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let directory = ArtifactDirectory::new("database_write_errors");
    let mut command = Command::new(env!("CARGO_BIN_EXE_xcx"));
    command.args(flags)
        .arg(root.join("tests/fixtures/runtime").join(fixture))
        .current_dir(&directory)
        .stdout(Stdio::from(File::create(directory.join("stdout.log")).unwrap()))
        .stderr(Stdio::from(File::create(directory.join("stderr.log")).unwrap()));
    for (name, value) in environment {
        command.env(name, value);
    }
    Process { child: command.spawn().expect("spawn SQL regression fixture"), directory }
}

fn output(process: &Process) -> (String, String) {
    (
        std::fs::read_to_string(process.directory.join("stdout.log")).unwrap(),
        std::fs::read_to_string(process.directory.join("stderr.log")).unwrap(),
    )
}

#[test]
fn database_write_errors_abort_or_recover_with_transaction_rollback() {
    for flags in MODES {
        for (fixture, code) in [
            ("database_write_abort.xcx", 1),
            ("database_write_recovery.xcx", 0),
        ] {
            let mut process = spawn(fixture, flags, &[]);
            let deadline = Instant::now() + Duration::from_secs(20);
            let status = loop {
                if let Some(status) = process.child.try_wait().expect("poll SQL fixture") {
                    break status;
                }
                assert!(Instant::now() < deadline, "SQL fixture timed out: {fixture}");
                std::thread::sleep(Duration::from_millis(10));
            };
            let (stdout, stderr) = output(&process);
            assert_eq!(status.code(), Some(code), "{fixture} {flags:?}: {stdout}\n{stderr}");
            assert!(!stdout.contains("UNREACHABLE"), "{fixture}: {stdout}");
            assert!(stderr.contains("R403:"), "missing SQL diagnostic: {stderr}");
            if code == 0 {
                for expected in ["CAUGHT=R403:", "COUNT=0", "REUSED=1", "COMPLETE"] {
                    assert!(stdout.contains(expected), "missing {expected}: {stdout}");
                }
            }
            process.directory.complete();
        }
    }
}

fn request(port: u16, path: &str) -> std::io::Result<(u16, String)> {
    let mut stream = TcpStream::connect_timeout(
        &([127, 0, 0, 1], port).into(), Duration::from_millis(250),
    )?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    write!(stream, "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    let (headers, body) = response.split_once("\r\n\r\n").ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "missing HTTP header boundary")
    })?;
    let status = headers.split_whitespace().nth(1).and_then(|value| value.parse().ok())
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid HTTP status"))?;
    Ok((status, body.to_owned()))
}

#[test]
fn http_write_errors_recover_without_false_success_or_persistent_transactions() {
    for flags in MODES {
        for workers in [1, 2] {
            let instance = format!("{:032x}", rand::random::<u128>());
            let mut server = None;
            for _ in 0..5 {
                let listener = TcpListener::bind(("127.0.0.1", 0)).expect("reserve HTTP SQL port");
                let port = listener.local_addr().unwrap().port();
                drop(listener);
                let mut process = spawn("http_database_write_recovery.xcx", flags, &[
                    ("XCX_TEST_PORT", port.to_string()),
                    ("XCX_TEST_WORKERS", workers.to_string()),
                    ("XCX_TEST_INSTANCE", instance.clone()),
                ]);
                let deadline = Instant::now() + Duration::from_secs(10);
                while Instant::now() < deadline {
                    if process.child.try_wait().expect("poll SQL HTTP server").is_some() {
                        break;
                    }
                    if request(port, "/health").is_ok_and(|(status, body)| status == 200 && body == instance) {
                        server = Some((process, port));
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                if server.is_some() { break; }
            }
            let (process, port) = server.expect("start and identify SQL HTTP server");
            for _ in 0..2 {
                for (path, status, expected) in [
                    ("/write", 500, "Internal Server Error"),
                    ("/write-caught", 409, "write:R403:"),
                    ("/transaction", 409, "rollback=1:R403:"),
                    ("/count", 200, "count=1"),
                ] {
                    let (actual, body) = request(port, path).expect("SQL HTTP request");
                    assert_eq!(actual, status, "{flags:?} workers={workers} {path}: {body}");
                    assert!(body.contains(expected), "{path}: {body}");
                    assert!(!body.contains("UNREACHABLE"), "{path}: {body}");
                    assert_eq!(request(port, "/health").unwrap(), (200, instance.clone()));
                }
            }
            let (_, diagnostic) = output(&process);
            assert!(!diagnostic.contains("JIT disabled"), "{diagnostic}");
            process.directory.complete();
        }
    }
}
