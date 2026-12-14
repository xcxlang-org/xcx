use std::path::Path;
use std::process::Command;

#[test]
fn random_int_handles_full_width_bounds_and_steps_in_both_execution_modes() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/runtime/random_integer_bounds.xcx");
    for mode in ["--no-jit", "--threshold=1"] {
        let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .args([mode, "--no-inline"])
            .arg(&source)
            .output()
            .unwrap();
        assert!(output.status.success(), "{mode}: {output:?}");
        assert!(output.stderr.is_empty(), "{mode}: {output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(stdout.trim(), "random.int bounds passed", "{mode}");
    }
}
