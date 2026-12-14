#[path = "common/artifacts.rs"]
mod artifacts;
#[path = "mail_m4/smtp_peer.rs"]
mod smtp_peer;

use artifacts::ArtifactDirectory;
use mailparse::MailHeaderMap;
use smtp_peer::{Peer, TIMEOUT};
use std::fs::{self, File};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use xcx::runtime::builtin::mail::{dry_run::StagedOutput, files::MailFiles};

const MODES: &[&[&str]] = &[&[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"]];

struct Program(Child);

impl Program {
    fn spawn(directory: &ArtifactDirectory, peer: &Peer, flags: &[&str]) -> Self {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mail/send_attachment_retry.xcx");
        let child = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .arg("--threshold=1").args(flags).arg(source)
            .env("XCX_M4_SMTP_PORT", peer.address().port().to_string())
            .env("XCX_MAIL_DAILY_LIMIT", "1").current_dir(directory).stdin(Stdio::null())
            .stdout(Stdio::from(File::create(directory.join("stdout.log")).unwrap()))
            .stderr(Stdio::from(File::create(directory.join("stderr.log")).unwrap()))
            .spawn().unwrap();
        Self(child)
    }

    fn wait(&mut self, directory: &ArtifactDirectory, expected_status: i32) -> (String, String) {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                let stdout = fs::read_to_string(directory.join("stdout.log")).unwrap();
                let stderr = fs::read_to_string(directory.join("stderr.log")).unwrap();
                assert_eq!(status.code(), Some(expected_status), "{stdout}\n{stderr}");
                assert!(!stderr.contains("JIT disabled"), "{stderr}");
                return (stdout, stderr);
            }
            assert!(Instant::now() < deadline, "mail program did not exit");
            thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn replacing_the_attachment_during_retry_preserves_the_original_mime_snapshot() {
    let original = [0x89, 0x00, 0xff, 0x18];
    for flags in MODES {
        let directory = ArtifactDirectory::new("mail_attachment_retry");
        let file = directory.join("report.bin");
        fs::write(&file, original).unwrap();
        let peer = Peer::bind();
        let mut program = Program::spawn(&directory, &peer, flags);
        let mut initial = peer.accept();
        let mut first_message = Vec::new();
        initial.read_message(|line| first_message.extend_from_slice(line));
        fs::write(&file, b"replacement bytes").unwrap();
        initial.reply(b"451 PRIVATE_RELAY_DETAIL\r\n");
        initial.expect_closed();

        let mut retry = peer.accept();
        let mut second_message = Vec::new();
        retry.read_message(|line| second_message.extend_from_slice(line));
        retry.finish();
        let (stdout, stderr) = program.wait(&directory, 0);
        assert_eq!(first_message, second_message);
        let message = mailparse::parse_mail(&first_message).unwrap();
        let attachment = message.subparts.iter().find(|part| part.get_content_disposition().params
            .get("filename").is_some_and(|filename| filename == "report.bin")).unwrap();
        assert_eq!(attachment.get_body_raw().unwrap(), original);
        let receipt: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        let id = receipt["messageId"].as_str().unwrap();
        assert_eq!(message.headers.get_first_value("Message-ID").unwrap(), format!("<{id}>"));
        assert!(!stderr.contains("PRIVATE_RELAY_DETAIL"));
        assert_eq!(fs::read(file).unwrap(), b"replacement bytes");
        assert!(!directory.join("mail_outbox").exists());
        peer.assert_no_pending_connection();
        directory.complete();
    }
}

#[test]
fn malformed_greeting_fails_without_retry_or_relay_text_in_diagnostics() {
    for flags in MODES {
        let directory = ArtifactDirectory::new("mail_malformed_greeting");
        fs::write(directory.join("report.bin"), b"attachment").unwrap();
        let peer = Peer::bind();
        let mut program = Program::spawn(&directory, &peer, flags);
        let mut session = peer.accept();
        let mut greeting = b"220 PRIVATE_RELAY_DETAIL ".to_vec();
        greeting.resize(2048, b'x');
        greeting.extend_from_slice(b"\r\n");
        session.reply(&greeting);
        session.expect_closed();
        let (stdout, stderr) = program.wait(&directory, 1);
        assert!(stderr.contains("R609:"), "{stdout}\n{stderr}");
        assert!(!stdout.contains("messageId") && !stderr.contains("PRIVATE_RELAY_DETAIL"));
        peer.assert_no_pending_connection();
        directory.complete();
    }
}

#[test]
fn dropping_unpublished_dry_run_output_removes_only_owned_partial_files() {
    let directory = ArtifactDirectory::new("mail_interrupted_output");
    {
        let root = cap_std::fs::Dir::open_ambient_dir(&directory, cap_std::ambient_authority()).unwrap();
        let files = MailFiles::new(root);
        let outbox = files.open_outbox().unwrap();
        let mut output = StagedOutput::create(&outbox).unwrap();
        output.write(b"partial MIME").unwrap();
        drop(output);
        assert_eq!(outbox.entries().unwrap().count(), 0);

        let mut output = StagedOutput::create(&outbox).unwrap();
        output.write(b"partial MIME").unwrap();
        let entry = outbox.entries().unwrap().next().unwrap().unwrap();
        let stage = outbox.open_dir(entry.file_name()).unwrap();
        stage.write("foreign", b"unrelated content").unwrap();
        drop(output);
        assert!(!stage.exists("message"));
        assert_eq!(stage.read("foreign").unwrap(), b"unrelated content");
        assert_eq!(outbox.entries().unwrap().count(), 1);
    }
    directory.complete();
}
