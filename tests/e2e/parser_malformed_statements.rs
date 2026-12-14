//! Keyword-led statements that fail to parse must report a syntax diagnostic
//! and exit 1. They previously returned None without an error, so the driver
//! silently skipped the keyword and re-parsed the remainder as something
//! else — e.g. `while 1 < 3 do ... end` (no parens) executed its body once
//! and continued. A top-level statement that fails to parse is now always
//! reported (`Invalid statement.`), so silent drops are impossible.

use std::process::Command;

fn run_source(name: &str, source: &str) -> (i32, String, String) {
    let dir = std::env::temp_dir().join(format!("xcx_parse_malformed_stmt_{}_{}", name, std::process::id()));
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
fn halt_without_level_is_a_diagnostic() {
    let (code, stdout, stderr) = run_source(
        "halt_no_level",
        ">! \"before\";\nhalt >! \"boom\";\n>! \"after\";\n",
    );
    assert_eq!(code, 1, "[halt_no_level] must exit 1: {stdout}\n{stderr}");
    assert!(stdout.contains("Expected '.' after 'halt'"), "[halt_no_level] diagnostic missing: {stdout}");
}

#[test]
fn halt_level_without_message_operator_is_a_diagnostic() {
    let (code, stdout, stderr) = run_source("halt_no_bang", "halt.fatal \"boom\";\n");
    assert_eq!(code, 1, "[halt_no_bang] must exit 1: {stdout}\n{stderr}");
    assert!(stdout.contains("Expected '>!' after the halt level"), "[halt_no_bang] diagnostic missing: {stdout}");
}

#[test]
fn while_without_parens_is_a_diagnostic() {
    let (code, stdout, stderr) = run_source(
        "while_no_parens",
        ">! \"before\";\nwhile 1 < 3 do\n    >! \"inside\";\nend\n>! \"after\";\n",
    );
    assert_eq!(code, 1, "[while_no_parens] must exit 1: {stdout}\n{stderr}");
    assert!(stdout.contains("Expected '(' after 'while'"), "[while_no_parens] diagnostic missing: {stdout}");
}

#[test]
fn for_without_in_is_a_diagnostic() {
    let (code, stdout, stderr) = run_source("for_no_in", "for i 1 to 3 do\n    >! i;\nend\n");
    assert_eq!(code, 1, "[for_no_in] must exit 1: {stdout}\n{stderr}");
    assert!(stdout.contains("Expected 'in' after the loop variable"), "[for_no_in] diagnostic missing: {stdout}");
}

#[test]
fn include_without_string_path_is_a_diagnostic() {
    let (code, stdout, stderr) = run_source("include_bad", "include 5;\n");
    assert_eq!(code, 1, "[include_bad] must exit 1: {stdout}\n{stderr}");
    assert!(stdout.contains("Expected a string literal path after 'include'"), "[include_bad] diagnostic missing: {stdout}");
}

#[test]
fn unparseable_top_level_statement_is_a_diagnostic() {
    let (code, stdout, stderr) = run_source("stray_end", ">! \"x\";\nend\n");
    assert_eq!(code, 1, "[stray_end] must exit 1: {stdout}\n{stderr}");
    assert!(stdout.contains("Invalid statement."), "[stray_end] catch-all diagnostic missing: {stdout}");
    assert!(!stderr.contains("panicked"), "[stray_end] must not panic: {stderr}");
}
