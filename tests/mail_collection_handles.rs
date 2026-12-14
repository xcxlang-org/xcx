#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::fs::File;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn collection_operations_preserve_mail_handles_across_function_returns_and_mutation() {
    let modes: &[&[&str]] = &[&[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"]];
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/mail/declaration_collection_operations.xcx");
    for flags in modes {
        let directory = ArtifactDirectory::new("mail_collection_handles");
        let mut process = Process(Command::new(env!("CARGO_BIN_EXE_xcx")).args(*flags).arg(&fixture)
            .current_dir(&directory)
            .stdout(Stdio::from(File::create(directory.join("stdout.log")).unwrap()))
            .stderr(Stdio::from(File::create(directory.join("stderr.log")).unwrap()))
            .spawn().unwrap());
        let deadline = Instant::now() + Duration::from_secs(30);
        let status = loop {
            if let Some(status) = process.0.try_wait().unwrap() { break status; }
            assert!(Instant::now() < deadline, "mail collection operations timed out: {flags:?}");
            std::thread::sleep(Duration::from_millis(5));
        };
        let stdout = std::fs::read_to_string(directory.join("stdout.log")).unwrap().replace('\r', "");
        let stderr = std::fs::read_to_string(directory.join("stderr.log")).unwrap();
        assert!(status.success(), "{flags:?}: {stdout}\n{stderr}");
        assert!(stderr.is_empty(), "{flags:?}: {stderr}");
        assert_eq!(stdout, "true\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\nCOMPLETE\n", "{flags:?}");
        directory.complete();
    }
}
