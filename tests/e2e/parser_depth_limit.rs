//! The parser expression-depth guard must (a) not leak: every failed
//! expression parse used to leave `depth` permanently elevated, so ~500
//! failed parses anywhere in a file tripped the limit spuriously, and
//! (b) report a diagnostic instead of panicking when the limit is hit
//! for real.

use std::process::Command;

fn run_source(name: &str, source: &str) -> (i32, String, String) {
    let dir = std::env::temp_dir().join(format!("xcx_parser_depth_{}_{}", name, std::process::id()));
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
fn failed_parses_do_not_permanently_elevate_the_depth_counter() {
    let mut source = String::new();
    for _ in 0..500 {
        source.push_str(">! );\n");
    }
    source.push_str(">! ((((((1))))));\n");

    let (code, stdout, stderr) = run_source("depth_leak", &source);
    assert!(
        !stderr.contains("recursion depth limit"),
        "[depth_leak] the leaked counter tripped the guard spuriously: {stderr}"
    );
    assert!(!stderr.contains("panicked"), "[depth_leak] must not panic: {stderr}");
    assert_eq!(code, 1, "[depth_leak] the malformed lines must be rejected: {stdout}\n{stderr}");
    assert!(stdout.contains("Invalid statement."), "[depth_leak] the catch-all must report them: {stdout}");
}

#[test]
fn exceeding_the_expression_depth_limit_is_a_diagnostic() {
    let source = format!(">! {}1{};\n", "(".repeat(150), ")".repeat(150));
    let (code, stdout, stderr) = run_source("depth_limit", &source);
    assert_eq!(code, 1, "[depth_limit] must exit 1: {stdout}\n{stderr}");
    assert!(stdout.contains("nesting exceeds"), "[depth_limit] diagnostic missing: {stdout}");
    assert!(!stderr.contains("panicked"), "[depth_limit] must not panic: {stderr}");
    assert!(!stderr.contains("overflowed its stack"), "[depth_limit] must fail cleanly, not by stack overflow: {stderr}");
}
