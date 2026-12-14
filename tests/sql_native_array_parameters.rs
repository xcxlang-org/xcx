use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub mod common;
use common::artifacts::ArtifactDirectory;

#[test]
fn specialized_native_arrays_bind_with_the_same_values_as_json_arrays() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let modes: &[&[&str]] = &[&[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"]];
    for flags in modes {
        let directory = ArtifactDirectory::new("sql_native_array_parameters");
        let mut child = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .args(*flags).arg(root.join("tests/fixtures/runtime/sql_native_array_parameters.xcx"))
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
                panic!("native SQL array fixture timed out: {flags:?}");
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let stdout = std::fs::read_to_string(directory.join("stdout.log")).unwrap();
        let stderr = std::fs::read_to_string(directory.join("stderr.log")).unwrap();
        assert!(status.success(), "{flags:?}: {stdout}\n{stderr}");
        assert!(stderr.trim().is_empty(), "{flags:?}: {stderr}");
        for (prefix, expected) in [
            ("BOOL=", serde_json::json!({"first":1,"second":0})),
            ("INT=", serde_json::json!({"first":7,"second":9})),
            ("STRING=", serde_json::json!({"first":"O'Reilly","second":"second"})),
            ("FLOAT=", serde_json::json!({"first":1.25,"second":2.5})),
            ("STORED=", serde_json::json!({"first":1,"second":0})),
            ("EMPTY_BOOL=", serde_json::json!({"value":7})),
            ("EMPTY_JSON=", serde_json::json!({"value":7})),
        ] {
            let text = stdout.lines().find_map(|line| line.strip_prefix(prefix))
                .unwrap_or_else(|| panic!("missing {prefix}: {stdout}"));
            assert_eq!(serde_json::from_str::<serde_json::Value>(text).unwrap(), expected, "{flags:?}: {stdout}");
        }
        directory.complete();
    }
}
