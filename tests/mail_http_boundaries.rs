#[path = "common/artifacts.rs"]
mod artifacts;
#[path = "mail_m4/smtp_peer.rs"]
mod smtp_peer;

use artifacts::ArtifactDirectory;
use smtp_peer::{Peer, TIMEOUT};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const MODES: &[&[&str]] = &[&[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"]];

struct Server {
    child: Child,
    directory: ArtifactDirectory,
    address: SocketAddr,
    instance: String,
}

impl Server {
    fn start(peer: &Peer, flags: &[&str]) -> Self {
        let port_guard = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = port_guard.local_addr().unwrap();
        let directory = ArtifactDirectory::new("mail_http_boundaries");
        let instance = format!("{:032x}", rand::random::<u128>());
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mail/send_worker_limits.xcx");
        let stdout = File::create(directory.join("stdout.log")).unwrap();
        let stderr = File::create(directory.join("stderr.log")).unwrap();
        drop(port_guard);
        let child = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .arg("--threshold=1").args(flags).arg(source)
            .env("XCX_M4_HTTP_PORT", address.port().to_string())
            .env("XCX_M4_SMTP_PORT", peer.address().port().to_string())
            .env("XCX_M4_INSTANCE", &instance)
            .env("XCX_MAIL_DAILY_LIMIT", "3")
            .current_dir(&directory).stdin(Stdio::null())
            .stdout(Stdio::from(stdout)).stderr(Stdio::from(stderr)).spawn().unwrap();
        let mut server = Self { child, directory, address, instance };
        let deadline = Instant::now() + TIMEOUT;
        while !request(address, "/health").is_ok_and(|reply| reply == (200, server.instance.clone())) {
            assert!(server.child.try_wait().unwrap().is_none(), "{}", server.diagnostics());
            assert!(Instant::now() < deadline, "HTTP server did not start: {}", server.diagnostics());
            thread::sleep(Duration::from_millis(5));
        }
        server
    }

    fn diagnostics(&self) -> String {
        fs::read_to_string(self.directory.join("stderr.log")).unwrap()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn connect(address: SocketAddr, path: &str) -> io::Result<TcpStream> {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_millis(250))?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    write!(stream, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")?;
    Ok(stream)
}

fn response(mut stream: TcpStream) -> io::Result<(u16, String)> {
    let mut wire = String::new();
    stream.read_to_string(&mut wire)?;
    let (headers, body) = wire.split_once("\r\n\r\n").ok_or_else(|| io::Error::other("missing HTTP headers"))?;
    let status = headers.split_whitespace().nth(1).and_then(|status| status.parse().ok())
        .ok_or_else(|| io::Error::other("missing HTTP status"))?;
    Ok((status, body.to_owned()))
}

fn request(address: SocketAddr, path: &str) -> io::Result<(u16, String)> {
    response(connect(address, path)?)
}

fn assert_error(reply: (u16, String), prefix: &str) {
    assert_eq!(reply.0, 422, "{reply:?}");
    assert!(reply.1.starts_with(prefix), "{reply:?}");
}

fn assert_receipt(reply: (u16, String)) {
    assert_eq!(reply.0, 200, "{reply:?}");
    let receipt: serde_json::Value = serde_json::from_str(&reply.1).unwrap();
    assert_eq!(receipt["accepted"], 1);
    assert_eq!(receipt["dryRun"], false);
    assert!(receipt["messageId"].as_str().unwrap().ends_with("@example.com"));
}

#[test]
fn mail_workers_share_admission_and_both_rolling_quotas() {
    for flags in MODES {
        let peer = Peer::bind();
        let server = Server::start(&peer, flags);
        let first_request = connect(server.address, "/primary").unwrap();
        let mut first = peer.accept();
        first.read_message(|_| {});
        let second_request = connect(server.address, "/copy").unwrap();
        let mut second = peer.accept();
        second.read_message(|_| {});

        assert_eq!(request(server.address, "/health").unwrap(), (200, server.instance.clone()));
        assert_error(request(server.address, "/secondary").unwrap(), "R603:");
        peer.assert_no_pending_connection();

        first.finish();
        drop(second);
        assert_receipt(response(first_request).unwrap());
        assert_error(response(second_request).unwrap(), "R610:");
        assert_error(request(server.address, "/copy").unwrap(), "R604: hourly");
        peer.assert_no_pending_connection();

        let (finished, replies) = mpsc::channel();
        let mut callers = Vec::new();
        for _ in 0..2 {
            let stream = connect(server.address, "/secondary").unwrap();
            let finished = finished.clone();
            callers.push(thread::spawn(move || finished.send(response(stream)).unwrap()));
        }
        let mut admitted = peer.accept();
        admitted.read_message(|_| {});
        assert_error(replies.recv_timeout(TIMEOUT).unwrap().unwrap(), "R604: daily");
        peer.assert_no_pending_connection();
        admitted.finish();
        assert_receipt(replies.recv_timeout(TIMEOUT).unwrap().unwrap());
        for caller in callers { caller.join().unwrap(); }

        let (status, body) = request(server.address, "/unhandled").unwrap();
        assert_eq!(status, 500, "{body}");
        assert!(body.contains("Internal Server Error") && !body.contains("denied.example"), "{body}");
        assert_eq!(request(server.address, "/health").unwrap(), (200, server.instance.clone()));
        peer.assert_no_pending_connection();
        assert!(!server.diagnostics().contains("JIT disabled"));
        server.directory.complete();
    }
}
