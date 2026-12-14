#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::fs::File;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Server {
    child: Child,
    directory: ArtifactDirectory,
    port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn request(port: u16, path: &str) -> std::io::Result<(u16, String)> {
    let mut stream = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(500))?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    write!(stream, "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    let (headers, body) = response.split_once("\r\n\r\n").ok_or_else(|| std::io::Error::other("missing HTTP boundary"))?;
    let status = headers.split_whitespace().nth(1).and_then(|value| value.parse().ok())
        .ok_or_else(|| std::io::Error::other("invalid HTTP status"))?;
    Ok((status, body.into()))
}

fn server(flags: &[&str], workers: usize) -> Server {
    for _ in 0..5 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let directory = ArtifactDirectory::new("mail_template_workers");
        let instance = format!("{:032x}", rand::random::<u128>());
        drop(listener);
        let child = Command::new(env!("CARGO_BIN_EXE_xcx")).args(flags)
            .arg(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mail/template_http.xcx"))
            .env("XCX_MAIL_TEST_PORT", port.to_string())
            .env("XCX_MAIL_TEST_WORKERS", workers.to_string())
            .env("XCX_MAIL_TEST_INSTANCE", &instance)
            .current_dir(&directory)
            .stdout(Stdio::from(File::create(directory.join("stdout.log")).unwrap()))
            .stderr(Stdio::from(File::create(directory.join("stderr.log")).unwrap()))
            .spawn().unwrap();
        let mut server = Server { child, directory, port };
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if server.child.try_wait().unwrap().is_some() { break; }
            if request(port, "/health").is_ok_and(|response| response == (200, instance.clone())) {
                return server;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let stdout = std::fs::read_to_string(server.directory.join("stdout.log")).unwrap();
        let stderr = std::fs::read_to_string(server.directory.join("stderr.log")).unwrap();
        assert!(stderr.contains("Address already in use") || stderr.contains("Only one usage of each socket address"), "server failed: {flags:?}: {stdout}\n{stderr}");
    }
    panic!("could not reserve HTTP test port");
}

#[test]
fn concurrent_handlers_render_recover_and_keep_working_in_every_mode() {
    for flags in [vec![], vec!["--no-jit"], vec!["--no-inline"], vec!["--no-jit", "--no-inline"]] {
        for workers in [1, 2] {
            let server = server(&flags, workers);
            let threads: Vec<_> = (0..4).map(|_| {
                let port = server.port;
                std::thread::spawn(move || {
                    for _ in 0..3 {
                        assert_eq!(request(port, "/render").unwrap(), (200, "&lt;Alice &amp; Bob&gt;".into()));
                        let failure = request(port, "/fail").unwrap();
                        assert_eq!(failure.0, 500);
                        assert!(!failure.1.contains("UNREACHABLE"));
                        assert_eq!(request(port, "/recover").unwrap(), (409, "<Alice & Bob>".into()));
                    }
                })
            }).collect();
            for thread in threads { thread.join().unwrap(); }
            assert_eq!(request(server.port, "/render").unwrap(), (200, "&lt;Alice &amp; Bob&gt;".into()));
            server.directory.complete();
        }
    }
}
