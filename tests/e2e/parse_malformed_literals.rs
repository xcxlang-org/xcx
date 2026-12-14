//! Malformed literal syntax must produce a syntax diagnostic and a nonzero
//! exit — never a hang and never a Rust panic. The parse loops for set /
//! array literals, table rows and .terminal arguments previously advanced
//! nothing on an unparseable element and spun forever (or tripped the
//! parser depth panic once the leaking depth counter reached 500).

use std::process::Command;

fn run_source(name: &str, source: &str) -> (i32, String, String) {
    let dir = std::env::temp_dir().join(format!("xcx_parse_malformed_{}_{}", name, std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{}.xcx", name));
    std::fs::write(&file, source).unwrap();

    let mut cmd = Command::new(env!("CARGO_BIN_EXE_xcx"));
    cmd.arg(&file);
    let out = cmd.output().expect("failed to spawn xcx");
    let _ = std::fs::remove_dir_all(&dir);
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn assert_diagnostic(name: &str, source: &str, needle: &str) {
    let (code, stdout, stderr) = run_source(name, source);
    assert_eq!(code, 1, "[{name}] malformed source must exit 1: {stdout}\n{stderr}");
    assert!(stdout.contains(needle), "[{name}] expected diagnostic containing '{needle}': {stderr}");
    assert!(!stderr.contains("panicked"), "[{name}] must not panic: {stderr}");
}

#[test]
fn stray_token_in_set_literal_is_a_diagnostic() {
    assert_diagnostic(
        "set_stray",
        "set:N: s {1, ) }\n",
        "Invalid element in set literal",
    );
}

#[test]
fn stray_token_in_typed_array_literal_is_a_diagnostic() {
    assert_diagnostic(
        "array_stray",
        "array:i: a {1, ) }\n",
        "Invalid element in array literal",
    );
}

#[test]
fn stray_token_in_table_rows_is_a_diagnostic() {
    assert_diagnostic(
        "table_stray",
        "table: t {\n    columns = [id :: i]\n    rows = [ (1), ) ]\n}\n",
        "Expected '(' around table row values",
    );
}
