#[path = "common/mod.rs"]
pub mod common;

use std::path::PathBuf;

fn fixture(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(relative)
}

#[test]
fn typed_fibers_return_through_branches_and_void_fibers_can_suspend() {
    let program = fixture("runtime/typed_fiber_branch_returns.xcx");
    let expected = ["7", "10", "true", "7", "12", "7", "13", "21", "31", "41", "50", "true", "false"];
    for flags in [
        &["--threshold=1"][..],
        &["--threshold=1", "--no-inline"],
        &["--no-jit"],
        &["--no-jit", "--no-inline"],
    ] {
        let run = common::run_file(&program, flags);
        assert!(run.ok(), "{flags:?}: {}\n{}", run.stdout, run.stderr);
        assert!(run.stderr.is_empty(), "{flags:?}: {}", run.stderr);
        let stdout = common::normalize(&run.stdout);
        assert_eq!(stdout.lines().collect::<Vec<_>>(), expected, "{flags:?}");
    }
}

#[test]
fn the_checker_distinguishes_fallthrough_from_a_bare_return() {
    let run = common::run_file(&fixture("diagnostics/typed_fiber_missing_return_paths.xcx"), &["--check"]);
    let diagnostics = format!("{}\n{}", run.stdout, run.stderr);
    assert_eq!(run.code, Some(1), "{diagnostics}");
    assert_eq!(diagnostics.matches("[S210]").count(), 7, "{diagnostics}");
    assert_eq!(diagnostics.matches("can reach the end of its body").count(), 6, "{diagnostics}");
    assert_eq!(diagnostics.matches("not plain 'return;'").count(), 1, "{diagnostics}");
}

#[test]
fn a_bare_yield_in_a_typed_fiber_is_rejected_before_execution() {
    let program = fixture("diagnostics/typed_fiber_bare_yield.xcx");
    for flags in [&[][..], &["--check"], &["--no-jit", "--no-inline"]] {
        let run = common::run_file(&program, flags);
        let diagnostics = format!("{}\n{}", run.stdout, run.stderr);
        assert_eq!(run.code, Some(1), "{flags:?}: {diagnostics}");
        assert_eq!(diagnostics.matches("[S209] Typed fiber requires a value in 'yield expr;'").count(), 1, "{diagnostics}");
        assert!(!diagnostics.contains("[S210]"), "{diagnostics}");
        assert!(!run.stdout.lines().any(|line| matches!(line.trim(), "false" | "7")), "{diagnostics}");
    }
}
