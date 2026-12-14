//! Lexer-level failures must come out as diagnostics through the standard
//! reporter, never as Rust panics, and silent value corruption must be gone:
//! an integer literal that does not fit i64 used to lex as 0.

use std::process::Command;

fn run_source(name: &str, source: &str) -> (i32, String, String) {
    let dir = std::env::temp_dir().join(format!("xcx_lexer_diag_{}_{}", name, std::process::id()));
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

#[test]
fn integer_literal_overflow_is_a_diagnostic_not_a_silent_zero() {
    let (code, stdout, stderr) = run_source("int_overflow", ">! 99999999999999999999;\n");
    assert_eq!(code, 1, "[int_overflow] must exit 1: {stdout}\n{stderr}");
    assert!(stdout.contains("Integer literal out of range"), "[int_overflow] diagnostic missing: {stdout}");
    assert!(!stderr.contains("panicked"), "[int_overflow] must not panic: {stderr}");
}

#[test]
fn max_i64_literal_still_lexes() {
    let (code, stdout, stderr) = run_source("int_max", ">! 9223372036854775807;\n");
    assert_eq!(code, 0, "[int_max] the boundary literal must be accepted: {stdout}\n{stderr}");
    assert!(stdout.contains("9223372036854775807"), "[int_max] wrong value: {stdout}");
}

#[test]
fn c_style_line_comment_is_a_diagnostic_not_a_panic() {
    let (code, stdout, stderr) = run_source("line_comment", "// hello\n>! \"x\";\n");
    assert_eq!(code, 1, "[line_comment] must exit 1: {stdout}\n{stderr}");
    assert!(stdout.contains("C-style comments"), "[line_comment] diagnostic missing: {stdout}");
    assert!(!stderr.contains("panicked"), "[line_comment] must not panic: {stderr}");
}

#[test]
fn c_style_block_comment_is_a_diagnostic_not_a_panic() {
    let (code, stdout, stderr) = run_source("block_comment", "/* hello */\n>! \"x\";\n");
    assert_eq!(code, 1, "[block_comment] must exit 1: {stdout}\n{stderr}");
    assert!(stdout.contains("C-style comments"), "[block_comment] diagnostic missing: {stdout}");
    assert!(!stderr.contains("panicked"), "[block_comment] must not panic: {stderr}");
}
