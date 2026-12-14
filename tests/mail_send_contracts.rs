#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const MODES: &[&[&str]] = &[&[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"]];
const IO_TIMEOUT: Duration = Duration::from_secs(10);

struct Run {
    directory: ArtifactDirectory,
    child: Child,
}

impl Run {
    fn start(directory: ArtifactDirectory, fixture: &str, flags: &[&str], environment: &[(&str, &str)]) -> Self {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mail").join(fixture);
        let child = Command::new(env!("CARGO_BIN_EXE_xcx")).arg("--threshold=1").args(flags).arg(source)
            .env_remove("XCX_MAIL_DAILY_LIMIT")
            .env_remove("XCX_M3C_ABSENT_USER")
            .env_remove("XCX_M3C_ABSENT_PASS")
            .envs(environment.iter().copied()).current_dir(&directory)
            .stdout(Stdio::from(File::create(directory.join("stdout.log")).unwrap()))
            .stderr(Stdio::from(File::create(directory.join("stderr.log")).unwrap()))
            .spawn().unwrap();
        Self { directory, child }
    }

    fn output(&self) -> (String, String) {
        (fs::read_to_string(self.directory.join("stdout.log")).unwrap(),
            fs::read_to_string(self.directory.join("stderr.log")).unwrap())
    }

    fn finish(&mut self, expected_code: i32) -> (String, String) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                let (stdout, stderr) = self.output();
                assert_eq!(status.code(), Some(expected_code), "{stdout}\n{stderr}");
                assert!(!stderr.contains("[XCX] JIT disabled"), "{stderr}");
                return (stdout, stderr);
            }
            assert!(Instant::now() < deadline, "XCX did not exit: {:?}", self.output());
            thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn directory() -> ArtifactDirectory { ArtifactDirectory::new("mail_send_contracts") }

fn receipt(source: &str, accepted: usize, dry_run: bool) -> String {
    let parsed: Value = serde_json::from_str(source).unwrap_or_else(|error| panic!("invalid receipt {source:?}: {error}"));
    let id = parsed["messageId"].as_str().unwrap().to_owned();
    assert_eq!(parsed, json!({"accepted": accepted, "dryRun": dry_run, "messageId": id}));
    let (local, domain) = id.split_once('@').unwrap();
    assert_eq!(domain, "example.com");
    assert_eq!(local.len(), 32);
    assert!(local.bytes().all(|byte| byte.is_ascii_hexdigit()));
    id
}

fn outbox(directory: &Path) -> Vec<std::path::PathBuf> {
    fs::read_dir(directory.join("mail_outbox")).unwrap().map(|entry| entry.unwrap().path()).collect()
}

#[test]
fn dry_run_preserves_order_and_receipts_across_main_include_and_fiber() {
    for flags in MODES {
        let directory = directory();
        fs::write(directory.join("report.bin"), [0x89, 0, 0xff]).unwrap();
        let mut run = Run::start(directory, "send_dry_run_contexts.xcx", flags, &[("XCX_MAIL_DAILY_LIMIT", "invalid")]);
        let (stdout, stderr) = run.finish(0);
        assert!(stderr.is_empty(), "{flags:?}: {stderr}");
        let mut lines = stdout.lines();
        assert_eq!(lines.next(), Some("RSBTX"), "{flags:?}: {stdout}");
        assert_eq!(outbox(&run.directory).len(), 3);
        let mut ids = std::collections::HashSet::new();
        for subject in ["Direct message", "Included message", "Fiber message"] {
            let id = receipt(lines.next().unwrap(), 0, true);
            assert!(ids.insert(id.clone()));
            let message = fs::read_to_string(run.directory.join("mail_outbox").join(format!("{}.eml", id.split_once('@').unwrap().0))).unwrap();
            assert!(message.contains(&format!("Message-ID: <{id}>\r\n")), "{message}");
            assert!(message.contains(&format!("Subject: {subject}\r\n")), "{message}");
            assert!(!message.contains("hidden@example.com"));
            if subject == "Direct message" {
                assert!(message.contains("multipart/alternative"));
                assert!(message.contains("report.bin"));
                assert!(message.contains("iQD/"));
            }
        }
        assert_eq!(lines.next(), None, "{stdout}");
        run.directory.complete();
    }
}

#[test]
fn message_fields_and_yield_context_have_stable_static_diagnostics() {
    let mut run = Run::start(directory(), "../diagnostics/mail_send_fields_and_context.xcx", &["--check"], &[]);
    let (stdout, stderr) = run.finish(1);
    let diagnostic = format!("{stdout}\n{stderr}");
    for (code, count) in [("S103", 1), ("S208", 1), ("S502", 1), ("S503", 1), ("S504", 4), ("S505", 1)] {
        assert_eq!(diagnostic.matches(&format!("[{code}]")).count(), count, "{diagnostic}");
    }
    run.directory.complete();
}

#[test]
fn invalid_local_messages_do_not_publish_receipts_or_outbox_files() {
    for flags in MODES {
        for (code, to, subject, attachments) in [
            ("R601:", json!(["no-address"]), "Subject", json!([])),
            ("R602:", json!(["recipient@denied.example"]), "Subject", json!([])),
            ("R603:", json!(vec!["recipient@example.com"; 51]), "Subject", json!([])),
            ("R606:", json!(["recipient@example.com"]), "Header\r\nInjection", json!([])),
            ("R608:", json!(["recipient@example.com"]), "Subject", json!(["missing.bin"])),
            ("R612:", json!(["recipient@example.com"]), "Subject", json!([])),
            ("Security violation - mail path access denied", json!(["recipient@example.com"]), "Subject", json!(["../outside.bin"])),
        ] {
            let directory = directory();
            if code == "R612:" { fs::write(directory.join("mail_outbox"), b"owned file").unwrap(); }
            let fields = json!({"to": to, "subject": subject, "attachments": attachments}).to_string();
            let mut run = Run::start(directory, "send_local_validation.xcx", flags, &[("XCX_M3C_MESSAGE", &fields)]);
            let (stdout, stderr) = run.finish(1);
            assert!(!stdout.contains("messageId"), "{code} {flags:?}: {stdout}");
            assert!(stderr.contains(code), "{code} {flags:?}: {stdout}\n{stderr}");
            assert!(!stderr.contains("denied.example") && !stderr.contains("outside.bin"), "{stderr}");
            assert!(!run.directory.join("mail_outbox").is_dir());
            if code == "R612:" {
                assert_eq!(fs::read(run.directory.join("mail_outbox")).unwrap(), b"owned file");
            }
            run.directory.complete();
        }
    }
}

type Wire = BufReader<TcpStream>;

fn accept(listener: &TcpListener) -> Wire {
    let deadline = Instant::now() + IO_TIMEOUT;
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).unwrap();
                stream.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
                stream.set_write_timeout(Some(IO_TIMEOUT)).unwrap();
                return BufReader::new(stream);
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < deadline, "SMTP client never connected");
                thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("SMTP accept failed: {error}"),
        }
    }
}

fn reply(wire: &mut Wire, value: &str) { wire.get_mut().write_all(value.as_bytes()).unwrap(); }

fn command(wire: &mut Wire, expected: &str) {
    let mut line = String::new();
    wire.read_line(&mut line).unwrap();
    assert_eq!(line, format!("{expected}\r\n"));
}

fn envelope(wire: &mut Wire) {
    reply(wire, "220 owned peer\r\n");
    command(wire, "EHLO xcx.local");
    reply(wire, "250 owned peer\r\n");
    command(wire, "MAIL FROM:<sender@example.com>");
    reply(wire, "250 sender accepted\r\n");
    command(wire, "RCPT TO:<recipient@example.com>");
}

fn read_data(wire: &mut Wire) -> String {
    command(wire, "DATA");
    reply(wire, "354 continue\r\n");
    let mut message = String::new();
    loop {
        let offset = message.len();
        assert_ne!(wire.read_line(&mut message).unwrap(), 0);
        if &message[offset..] == ".\r\n" {
            message.truncate(offset);
            return message;
        }
    }
}

fn smtp_listener() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    (listener, port)
}

fn assert_no_more_connections(listener: &TcpListener) {
    assert!(matches!(listener.accept(), Err(error) if error.kind() == io::ErrorKind::WouldBlock));
}

fn assert_failed_attempt(stdout: &str, stderr: &str, failure_code: &str) {
    let mut lines = stdout.lines();
    assert!(lines.next().unwrap().starts_with("CAUGHT=R602:"), "{stdout}");
    assert!(lines.next().unwrap().starts_with(&format!("CAUGHT={failure_code}")), "{stdout}");
    assert!(lines.next().unwrap().starts_with("CAUGHT=R604: daily"), "{stdout}");
    assert_eq!(lines.next(), Some("COMPLETE"));
    assert_eq!(lines.next(), None);
    assert!(!stdout.contains("PRIVATE_RELAY_REPLY") && !stderr.contains("PRIVATE_RELAY_REPLY"));
}

#[test]
fn transient_reply_reuses_mime_identity_and_one_hourly_reservation() {
    for flags in MODES {
        let (listener, port) = smtp_listener();
        let mut run = Run::start(directory(), "send_retry_quota.xcx", flags, &[("XCX_M3C_SMTP_PORT", &port)]);
        let mut messages = Vec::new();
        for final_reply in ["451 PRIVATE_RELAY_REPLY\r\n", "250 message accepted\r\n"] {
            let mut wire = accept(&listener);
            envelope(&mut wire);
            reply(&mut wire, "250 recipient accepted\r\n");
            command(&mut wire, "RCPT TO:<hidden@example.com>");
            reply(&mut wire, "250 recipient accepted\r\n");
            messages.push(read_data(&mut wire));
            reply(&mut wire, final_reply);
            if final_reply.starts_with("250") {
                command(&mut wire, "QUIT");
                reply(&mut wire, "221 goodbye\r\n");
            }
        }
        let (stdout, stderr) = run.finish(0);
        let mut lines = stdout.lines();
        let id = receipt(lines.next().unwrap(), 2, false);
        assert!(lines.next().unwrap().starts_with("CAUGHT=R604: hourly"), "{stdout}");
        assert_eq!(lines.next(), Some("COMPLETE"));
        assert_eq!(lines.next(), None);
        assert_eq!(messages[0], messages[1]);
        assert!(messages[0].contains(&format!("Message-ID: <{id}>\r\n")));
        assert!(!messages[0].contains("hidden@example.com"));
        assert!(!stdout.contains("PRIVATE_RELAY_REPLY") && !stderr.contains("PRIVATE_RELAY_REPLY"));
        assert_no_more_connections(&listener);
        run.directory.complete();
    }
}

#[test]
fn recipient_rejection_and_unknown_acceptance_consume_daily_quota_without_retry() {
    for flags in MODES {
        for (failure_code, after_data) in [("R605:", false), ("R610:", true)] {
            let (listener, port) = smtp_listener();
            let mut run = Run::start(directory(), "send_failed_attempt_quota.xcx", flags,
                &[("XCX_M3C_SMTP_PORT", &port), ("XCX_MAIL_DAILY_LIMIT", "1")]);
            let mut wire = accept(&listener);
            envelope(&mut wire);
            if after_data {
                reply(&mut wire, "250 recipient accepted\r\n");
                assert!(read_data(&mut wire).contains("Acceptance boundary"));
            } else {
                reply(&mut wire, "550 PRIVATE_RELAY_REPLY\r\n");
                match wire.read(&mut [0]) {
                    Ok(0) => {}
                    Err(error) if error.kind() == io::ErrorKind::ConnectionReset => {}
                    result => panic!("SMTP client sent data after rejecting a recipient: {result:?}"),
                }
            }
            drop(wire);
            let (stdout, stderr) = run.finish(0);
            assert_failed_attempt(&stdout, &stderr, failure_code);
            assert_no_more_connections(&listener);
            run.directory.complete();
        }
    }
}

#[test]
fn retries_stop_at_the_configured_count_and_exclude_socket_failures() {
    for flags in MODES {
        for (code, expected_connections) in [("R605:", 4), ("R609:", 1)] {
            let (listener, port) = smtp_listener();
            let mut run = Run::start(directory(), "send_failed_attempt_quota.xcx", flags,
                &[("XCX_M3C_SMTP_PORT", &port), ("XCX_MAIL_DAILY_LIMIT", "1")]);
            for _ in 0..expected_connections {
                let mut wire = accept(&listener);
                if code == "R605:" {
                    envelope(&mut wire);
                    reply(&mut wire, "451 PRIVATE_RELAY_REPLY\r\n");
                }
            }
            let (stdout, stderr) = run.finish(0);
            assert_failed_attempt(&stdout, &stderr, code);
            assert_no_more_connections(&listener);
            run.directory.complete();
        }
    }
}

#[test]
fn invalid_tls_identity_raises_fatal_without_authentication_or_retry() {
    let identity = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_owned()]).unwrap();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(identity.signing_key.serialize_der());
    let tls = rustls::ServerConfig::builder_with_provider(std::sync::Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions().unwrap().with_no_client_auth()
        .with_single_cert(vec![identity.cert.der().clone()], key.into()).unwrap();
    let tls = std::sync::Arc::new(tls);
    for flags in MODES {
        let (listener, port) = smtp_listener();
        let mut run = Run::start(directory(), "send_fatal_security.xcx", flags, &[
            ("XCX_M3C_SMTP_PORT", &port), ("XCX_M3C_ABSENT_USER", "PRIVATE_USER"),
            ("XCX_M3C_ABSENT_PASS", "PRIVATE_PASSWORD"),
        ]);
        let mut wire = accept(&listener);
        let mut server = rustls::ServerConnection::new(tls.clone()).unwrap();
        assert!(server.complete_io(wire.get_mut()).is_err());
        assert!(server.is_handshaking());
        drop(wire);
        let (stdout, stderr) = run.finish(1);
        assert!(stdout.lines().any(|line| line.starts_with("FATAL=R611:")), "{stdout}\n{stderr}");
        assert!(!stdout.contains("RECOVERED=") && !stdout.contains("UNREACHABLE"), "{stdout}");
        assert!(!stdout.contains("PRIVATE_") && !stderr.contains("PRIVATE_"));
        assert_no_more_connections(&listener);
        run.directory.complete();
    }
}

fn request(port: u16, path: &str) -> io::Result<(u16, String)> {
    let mut connection = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(250))?;
    connection.set_read_timeout(Some(IO_TIMEOUT))?;
    connection.set_write_timeout(Some(IO_TIMEOUT))?;
    write!(connection, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")?;
    let mut response = String::new();
    connection.read_to_string(&mut response)?;
    let (headers, body) = response.split_once("\r\n\r\n").ok_or_else(|| io::Error::other("missing HTTP headers"))?;
    let status = headers.split_whitespace().nth(1).and_then(|value| value.parse().ok())
        .ok_or_else(|| io::Error::other("invalid HTTP status"))?;
    Ok((status, body.to_owned()))
}

#[test]
fn http_handlers_can_return_receipts_and_recover_rejected_messages() {
    for flags in MODES {
        let (listener, port) = smtp_listener();
        drop(listener);
        let instance = format!("{:032x}", rand::random::<u128>());
        let mut run = Run::start(directory(), "send_http_handler.xcx", flags, &[
            ("XCX_M3C_HTTP_PORT", &port), ("XCX_M3C_INSTANCE", &instance),
            ("XCX_M3C_REJECTED_ADDRESS", "recipient@denied.example"),
        ]);
        let port = port.parse().unwrap();
        let deadline = Instant::now() + IO_TIMEOUT;
        while !request(port, "/health").is_ok_and(|(status, body)| status == 200 && body == instance) {
            assert!(run.child.try_wait().unwrap().is_none(), "HTTP server exited: {:?}", run.output());
            assert!(Instant::now() < deadline, "HTTP server not ready: {:?}", run.output());
            thread::sleep(Duration::from_millis(10));
        }
        let (status, body) = request(port, "/send").unwrap();
        assert_eq!(status, 200, "{body}");
        receipt(&body, 0, true);
        let (status, body) = request(port, "/recover").unwrap();
        assert_eq!(status, 422, "{body}");
        assert!(body.starts_with("R602:"), "{body}");
        let (status, body) = request(port, "/path").unwrap();
        assert_eq!(status, 500, "{body}");
        assert!(body.contains("Internal Server Error") && !body.contains("outside.bin"), "{body}");
        assert_eq!(request(port, "/health").unwrap(), (200, instance));
        assert_eq!(outbox(&run.directory).len(), 1);
        assert!(!run.output().1.contains("[XCX] JIT disabled"));
        run.directory.complete();
    }
}
