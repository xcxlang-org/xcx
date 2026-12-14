#[path = "common/artifacts.rs"]
mod artifacts;

use std::fs::File;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use artifacts::ArtifactDirectory;

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn probe(port: u16, path: &str) -> io::Result<String> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(1))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.write_all(format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").as_bytes())?;
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes)?;
    String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

#[test]
fn outbound_http_runs_in_main_hot_functions_fibers_includes_and_both_server_worker_modes() {
    for flags in [&[][..], &["--no-jit"][..], &["--no-inline"][..], &["--no-jit", "--no-inline"][..]] {
        for workers in [1, 2] {
            let directory = ArtifactDirectory::new("http_execution_contexts");
            let peer = tiny_http::Server::http("127.0.0.1:0").unwrap();
            let target = format!("http://{}/", peer.server_addr().to_ip().unwrap());
            let remote = thread::spawn(move || {
                for _ in 0..85 {
                    let request = peer.recv_timeout(Duration::from_secs(30)).unwrap().unwrap();
                    assert_eq!(request.method(), &tiny_http::Method::Get);
                    request.respond(tiny_http::Response::from_string(r#"{"id":7}"#)).unwrap();
                }
            });
            let reserved = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = reserved.local_addr().unwrap().port();
            drop(reserved);
            let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/runtime/http_execution_contexts.xcx");
            let mut process = Process(Command::new(env!("CARGO_BIN_EXE_xcx"))
                .args(flags).arg(fixture)
                .env("XCX_HTTP_CONTEXT_URL", target)
                .env("XCX_HTTP_CONTEXT_PORT", port.to_string())
                .env("XCX_HTTP_CONTEXT_WORKERS", workers.to_string())
                .stdout(Stdio::from(File::create(directory.join("stdout.log")).unwrap()))
                .stderr(Stdio::from(File::create(directory.join("stderr.log")).unwrap()))
                .spawn().unwrap());
            let deadline = Instant::now() + Duration::from_secs(30);
            loop {
                let health = probe(port, "/health");
                if health.as_ref().is_ok_and(|reply| reply.starts_with("HTTP/1.1 200")) { break; }
                let stderr = std::fs::read_to_string(directory.join("stderr.log")).unwrap();
                let stdout = std::fs::read_to_string(directory.join("stdout.log")).unwrap();
                assert!(process.0.try_wait().unwrap().is_none(), "{flags:?}, workers={workers}: {stdout}\n{stderr}");
                assert!(Instant::now() < deadline, "{flags:?}, workers={workers}: {stdout}\n{stderr}");
                thread::sleep(Duration::from_millis(10));
            }
            let mut probes = Vec::new();
            for _ in 0..2 { probes.push(thread::spawn(move || probe(port, "/probe").unwrap())); }
            for request in probes {
                let reply = request.join().unwrap();
                assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
                assert_eq!(serde_json::from_str::<serde_json::Value>(reply.split_once("\r\n\r\n").unwrap().1).unwrap(), serde_json::json!({"id":7}));
            }
            remote.join().unwrap();
            let summary = probe(port, "/summary").unwrap();
            assert!(summary.starts_with("HTTP/1.1 200"), "{summary}");
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(summary.split_once("\r\n\r\n").unwrap().1).unwrap(),
                serde_json::json!({"main":7,"function_total":560,"fiber":7,"included":7,"evaluated":82}),
                "{flags:?}, workers={workers}",
            );
            let stderr = std::fs::read_to_string(directory.join("stderr.log")).unwrap();
            assert!(stderr.is_empty(), "{flags:?}, workers={workers}: {stderr}");
            drop(process);
            directory.complete();
        }
    }
}
