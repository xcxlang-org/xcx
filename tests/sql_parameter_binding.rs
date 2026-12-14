use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use xcx::vm::object::JsonVal;
use xcx::vm::utils::json::json_val_to_value;
use xcx::vm::utils::table::HashableValue;

pub mod common;
use common::artifacts::ArtifactDirectory;

#[test]
fn independently_materialized_nulls_obey_the_equality_hash_contract() {
    let first = json_val_to_value(&JsonVal::Null);
    let second = json_val_to_value(&JsonVal::Null);
    let mut first_hash = std::collections::hash_map::DefaultHasher::new();
    let mut second_hash = std::collections::hash_map::DefaultHasher::new();
    HashableValue(first).hash(&mut first_hash);
    HashableValue(second).hash(&mut second_hash);
    assert_eq!(HashableValue(first) == HashableValue(second), true);
    assert_eq!(first_hash.finish(), second_hash.finish());
    unsafe { first.dec_ref(); second.dec_ref(); }
}

#[test]
fn bound_table_insert_preserves_the_native_date_and_sql_representation() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let modes: &[&[&str]] = &[&[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"]];
    for flags in modes {
        let directory = ArtifactDirectory::new("sql_parameter_binding");
        let mut child = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .args(*flags).arg(root.join("tests/fixtures/runtime/sql_bound_date_insert.xcx"))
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
                panic!("bound date fixture timed out: {flags:?}");
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let stdout = std::fs::read_to_string(directory.join("stdout.log")).unwrap();
        let stderr = std::fs::read_to_string(directory.join("stderr.log")).unwrap();
        assert!(status.success(), "{flags:?}: {stdout}\n{stderr}");
        assert!(stderr.trim().is_empty(), "{flags:?}: {stderr}");
        assert!(stdout.lines().any(|line| line == "TYPE=date"), "{stdout}");
        assert!(stdout.lines().any(|line| line == "EQUAL=true"), "{stdout}");
        let expected = stdout.lines().find_map(|line| line.strip_prefix("EXPECTED=")).unwrap();
        let actual = stdout.lines().find_map(|line| line.strip_prefix("ACTUAL=")).unwrap();
        let expected: serde_json::Value = serde_json::from_str(expected).unwrap();
        let actual: serde_json::Value = serde_json::from_str(actual).unwrap();
        assert_eq!(actual, expected, "{flags:?}");
        assert_eq!(actual["moment"].as_str().unwrap().len(), 23);
        directory.complete();
    }
}
