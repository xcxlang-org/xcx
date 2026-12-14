use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub mod common;
use common::artifacts::ArtifactDirectory;

#[test]
fn json_set_returns_an_owned_alias_and_preserves_other_setter_results() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let modes: &[&[&str]] = &[&[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"]];
    for flags in modes {
        let directory = ArtifactDirectory::new("json_set_result_identity");
        let mut child = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .args(*flags).arg(root.join("tests/fixtures/runtime/json_set_result_identity.xcx"))
            .current_dir(&directory)
            .stdout(Stdio::from(std::fs::File::create(directory.join("stdout.log")).unwrap()))
            .stderr(Stdio::from(std::fs::File::create(directory.join("stderr.log")).unwrap()))
            .spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() { break status; }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("JSON set identity fixture timed out: {flags:?}");
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let stdout = std::fs::read_to_string(directory.join("stdout.log")).unwrap();
        let stderr = std::fs::read_to_string(directory.join("stderr.log")).unwrap();
        assert!(status.success(), "{flags:?}: {stdout}\n{stderr}");
        assert!(stderr.trim().is_empty(), "{flags:?}: {stderr}");
        let line = |prefix: &str| stdout.lines().find_map(|line| line.strip_prefix(prefix)).unwrap().to_owned();
        assert_eq!(line("RESULT_TYPE="), "json");
        assert_eq!(line("ARRAY="), "true");
        assert_eq!(line("MAP="), "true");
        for (prefix, value, item) in [("SOURCE=",7,"shared"), ("WARMED=",8,"hot"), ("ALIAS=",8,"hot")] {
            assert_eq!(serde_json::from_str::<serde_json::Value>(&line(prefix)).unwrap(),
                serde_json::json!({"value":value,"nested":{"item":item}}), "{flags:?}: {stdout}");
        }
        directory.complete();
    }
}
