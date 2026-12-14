use base64::Engine;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub mod common;
use common::artifacts::ArtifactDirectory;

const MODES: &[&[&str]] = &[
    &[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"],
];

fn run(fixture: &str, flags: &[&str], binary: Option<&str>) -> (String, ArtifactDirectory) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let directory = ArtifactDirectory::new("data_roundtrip_integrity");
    let stdout = std::fs::File::create(directory.join("stdout.log")).unwrap();
    let stderr = std::fs::File::create(directory.join("stderr.log")).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_xcx"));
    command.args(flags)
        .arg(root.join("tests/fixtures/runtime").join(fixture))
        .current_dir(&directory)
        .stdout(Stdio::from(stdout)).stderr(Stdio::from(stderr));
    if let Some(binary) = binary {
        command.env("XCX_TEST_BINARY", binary);
    }
    let mut child = command.spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() { break status; }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("fixture timed out: {fixture} {flags:?}");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let stdout = std::fs::read_to_string(directory.join("stdout.log")).unwrap();
    let stderr = std::fs::read_to_string(directory.join("stderr.log")).unwrap();
    assert!(status.success(), "{fixture} {flags:?}: {stdout}\n{stderr}");
    assert!(stderr.trim().is_empty(), "{fixture} {flags:?}: {stderr}");
    (stdout, directory)
}

fn line<'a>(stdout: &'a str, prefix: &str) -> &'a str {
    stdout.lines().find_map(|line| line.strip_prefix(prefix))
        .unwrap_or_else(|| panic!("missing {prefix}: {stdout}"))
}

#[test]
fn sql_null_survives_json_materialization_and_parameter_rebinding() {
    for flags in MODES {
        let (stdout, directory) = run("sql_null_identity.xcx", flags, None);
        for (prefix, expected) in [
            ("SQL_NULL=", "null"), ("JSON_NULL=", "null"), ("FALSE=", "bool"),
            ("BOUND=", "null"), ("EQUAL=", "true"), ("DISTINCT=", "true"),
            ("HOT=", "null"), ("NESTED=", "null"), ("FIRST=", "null"),
            ("LIST=", "[null,false]"), ("MISSING=", "bool"),
        ] {
            assert_eq!(line(&stdout, prefix), expected, "{flags:?}: {stdout}");
        }
        let rebuilt: serde_json::Value = serde_json::from_str(line(&stdout, "REBUILT=")).unwrap();
        assert!(rebuilt["value"].is_null());
        assert_eq!(rebuilt["flag"], false);
        let parameters: serde_json::Value = serde_json::from_str(line(&stdout, "PARAMETERS=")).unwrap();
        assert_eq!(parameters, serde_json::json!({
            "null_type": "null", "is_null": 1, "false_type": "integer", "false_value": 0,
        }));
        directory.complete();
    }
}

#[test]
fn dates_roundtrip_through_all_sql_write_paths_without_losing_milliseconds() {
    for flags in MODES {
        let (stdout, directory) = run("sql_date_roundtrip.xcx", flags, None);
        assert_eq!(stdout.lines().filter(|line| *line == "FETCH_TYPE=date").count(), 3, "{stdout}");
        assert_eq!(stdout.lines().filter(|line| *line == "FETCH_EQUAL=true").count(), 3, "{stdout}");
        for (prefix, expected) in [
            ("QUERY_TYPE=", "date"), ("QUERY_EQUAL=", "true"),
            ("JSON_TYPE=", "string"), ("JSON_WIDTH=", "23"), ("SAVE_EQUAL=", "true"),
        ] {
            assert_eq!(line(&stdout, prefix), expected, "{flags:?}: {stdout}");
        }
        assert_eq!(stdout.lines().filter(|line| *line == "EXTERNAL=date").count(), 3, "{stdout}");
        let raw: serde_json::Value = serde_json::from_str(line(&stdout, "RAW=")).unwrap();
        assert_eq!(raw, serde_json::json!({"storage_type": "text", "was_null": 0, "width": 23, "valid": 1}));
        let db = rusqlite::Connection::open(directory.join("date_roundtrip.sqlite")).unwrap();
        let first: String = db.query_row("SELECT moment FROM events WHERE id = 1", [], |row| row.get(0)).unwrap();
        let saved: String = db.query_row("SELECT moment FROM replacement WHERE id = 4", [], |row| row.get(0)).unwrap();
        assert_eq!(first, saved);
        directory.complete();
    }
}

#[test]
fn binary_write_and_append_preserve_every_byte_in_cold_and_hot_functions() {
    let bytes: Vec<u8> = (0..=255).chain([0, 0x89, 0, 0xff]).collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let doubled = bytes.repeat(2);
    let doubled_encoded = base64::engine::general_purpose::STANDARD.encode(&doubled);
    for flags in MODES {
        let (stdout, directory) = run("binary_file_roundtrip.xcx", flags, Some(&encoded));
        for prefix in ["WRITE=", "EQUAL=", "APPEND=", "APPEND_EQUAL=", "HOT_EQUAL=", "DISTINCT="] {
            assert_eq!(line(&stdout, prefix), "true", "{flags:?}: {stdout}");
        }
        assert_eq!(line(&stdout, "SIZE="), bytes.len().to_string());
        assert_eq!(line(&stdout, "APPEND_SIZE="), doubled.len().to_string());
        assert_eq!(line(&stdout, "ENCODED="), encoded);
        assert_eq!(line(&stdout, "APPEND_ENCODED="), doubled_encoded);
        assert_eq!(line(&stdout, "HOT_ENCODED="), encoded);
        assert_eq!(std::fs::read(directory.join("payload.bin")).unwrap(), doubled);
        assert_eq!(std::fs::read(directory.join("function.bin")).unwrap(), bytes);
        directory.complete();
    }
}
