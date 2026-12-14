use std::path::Path;
use std::process::Command;

fn fixture(name: &str) -> Command {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/runtime").join(name);
    let mut command = Command::new(env!("CARGO_BIN_EXE_xcx"));
    command.arg(path);
    command
}

#[test]
fn memory_table_predicates_call_string_methods_and_keep_original_rows() {
    for mode in ["--no-jit", "--threshold=1"] {
        let output = fixture("table_where_string_methods.xcx")
            .args([mode, "--no-inline"])
            .output()
            .unwrap();
        assert!(output.status.success() && output.stderr.is_empty(), "{mode}: {output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        let mut lines = stdout.lines();
        let rows: serde_json::Value = serde_json::from_str(lines.next().unwrap()).unwrap();
        assert_eq!(rows, serde_json::json!([{"id": 1, "name": "ALICE"}, {"id": 3, "name": "Alice"}]));
        assert_eq!(lines.collect::<Vec<_>>(), ["1", "2", "3"], "{mode}");
    }
}

#[test]
fn explicit_sqlite_predicates_reject_string_methods_during_compilation() {
    let output = fixture("sqlite_where_string_methods.xcx").arg("--check").output().unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let diagnostics = format!("{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    let expected = "String method '.lower()' is not supported in SQLite .where() predicates";
    assert_eq!(diagnostics.matches(expected).count(), 3, "{diagnostics}");
    assert!(!diagnostics.contains("DB-005b"), "{diagnostics}");
}

#[test]
fn bound_tables_reject_unsupported_predicates_during_execution() {
    let output = fixture("sqlite_bound_where_string_method.xcx").output().unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("R414: unsupported SQLite filter predicate"), "{stderr}");
    assert!(output.stdout.is_empty(), "{output:?}");
}
