#[path = "common/mod.rs"]
pub mod common;

#[test]
fn reused_native_frames_preserve_branch_results_arguments_and_heap_ownership() {
    let source = include_str!("fixtures/runtime/native_fresh_frame_locals.xcx");
    for (name, flags) in [
        ("fresh_frame_jit", vec!["--threshold=1"]),
        ("fresh_frame_jit_noinline", vec!["--threshold=1", "--no-inline"]),
        ("fresh_frame_interpreter", vec!["--no-jit"]),
        ("fresh_frame_interpreter_noinline", vec!["--no-jit", "--no-inline"]),
    ] {
        let output = common::run_source(name, source, &flags);
        assert!(output.ok(), "{}\n{}", output.stdout, output.stderr);
        assert_eq!(common::normalize(&output.stdout).trim(), "92\nseed:tail\nseed\nint\n2.5");
    }
}
