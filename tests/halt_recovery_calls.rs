use std::path::PathBuf;

pub mod common;

fn assert_recovery_completes(flags: &[&str]) {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/runtime/halt_recovery_compiled_call.xcx");
    let result = common::run_file(&fixture, flags);
    let stdout = common::normalize(&result.stdout).replace('\r', "");
    assert_eq!(result.code, Some(0), "{flags:?}: {stdout}\n{}", result.stderr);
    assert_eq!(stdout, "CAUGHT=Map key not found in .get()\nRECOVERED=7\nCOMPLETE\n", "{flags:?}");
    assert!(result.stderr.contains("Map key not found in .get()"), "{flags:?}: {}", result.stderr);
    assert!(!result.stderr.contains("Process failed"), "{flags:?}: {}", result.stderr);
}

#[test]
fn jit_calls_complete_inside_a_recovery_arm() {
    assert_recovery_completes(&[]);
}

#[test]
fn jit_calls_complete_inside_a_recovery_arm_without_inlining() {
    assert_recovery_completes(&["--no-inline"]);
}

#[test]
fn interpreter_calls_complete_inside_a_recovery_arm() {
    assert_recovery_completes(&["--no-jit"]);
}

#[test]
fn interpreter_calls_complete_inside_a_recovery_arm_without_inlining() {
    assert_recovery_completes(&["--no-jit", "--no-inline"]);
}
