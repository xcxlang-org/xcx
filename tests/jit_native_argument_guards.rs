#[path = "common/mod.rs"]
pub mod common;

#[test]
fn native_boundaries_preserve_exact_and_compatible_representations() {
    let source = include_str!("fixtures/runtime/native_argument_guards.xcx");
    let expected = "int\nfloat\nint\nfloat\nint\nstring\nbool\njson\njson\nheld\ntrue\n42";
    for (name, flags) in [
        ("argument_guards_jit", vec!["--threshold=1"]),
        ("argument_guards_jit_noinline", vec!["--threshold=1", "--no-inline"]),
        ("argument_guards_interpreter", vec!["--no-jit"]),
        ("argument_guards_interpreter_noinline", vec!["--no-jit", "--no-inline"]),
    ] {
        let output = common::run_source(name, source, &flags);
        assert!(output.ok(), "{}\n{}", output.stdout, output.stderr);
        assert!(output.stderr.trim().is_empty(), "{}", output.stderr);
        assert_eq!(common::normalize(&output.stdout).trim(), expected);
    }
}
