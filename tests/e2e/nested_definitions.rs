//! `func`/`fiber` definitions inside another function or fiber body are a
//! compile error ([S115], documented Global Scope Rule). Previously sema
//! accepted them, the HIR path silently dropped the nested definition, and
//! the registered skeleton chunk was empty — a call then panicked the VM at
//! runtime (`type_inference.rs` index out of bounds, len 0). Definitions
//! inside top-level control flow (including `match` arms) remain legal.

use std::process::Command;

fn run_source(name: &str, source: &str) -> (i32, String, String) {
    let dir = std::env::temp_dir().join(format!("xcx_nested_defs_{}_{}", name, std::process::id()));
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
fn function_defined_inside_function_body_is_rejected() {
    let (code, stdout, stderr) = run_source(
        "nested_func",
        "func outer() {\n    func inner() {\n        >! \"nope\";\n    }\n    inner();\n}\n>! \"done\";\n",
    );
    assert_eq!(code, 1, "[nested_func] must exit 1: {stdout}\n{stderr}");
    assert!(stdout.contains("S115"), "[nested_func] S115 diagnostic missing: {stdout}");
    assert!(!stderr.contains("panicked"), "[nested_func] must not panic: {stderr}");
}

#[test]
fn fiber_defined_inside_function_body_is_rejected() {
    let (code, stdout, stderr) = run_source(
        "nested_fiber",
        "func outer() {\n    fiber worker() {\n        yield 1;\n    }\n}\n>! \"done\";\n",
    );
    assert_eq!(code, 1, "[nested_fiber] must exit 1: {stdout}\n{stderr}");
    assert!(stdout.contains("S115"), "[nested_fiber] S115 diagnostic missing: {stdout}");
}

#[test]
fn function_defined_inside_top_level_match_compiles_and_runs() {
    let (code, stdout, stderr) = run_source(
        "match_nested_func",
        "match 1\n    when 1\n        func helper() {\n            >! \"helper ran\";\n        }\nend\nhelper();\n",
    );
    assert_eq!(code, 0, "[match_nested_func] must compile and run: {stdout}\n{stderr}");
    assert!(stdout.contains("helper ran"), "[match_nested_func] the nested function must be callable: {stdout}");
}
