//! CLI contract regressions: exit codes, halt semantics and the semantic
//! error registry (errors_halt.md). These run the real binary — in-process
//! harnesses cannot observe process exit codes.

use crate::common;

#[test]
fn halt_error_propagates_through_callers_and_reports() {
    let src = r#"
func risky() {
    halt.error >! "boom";
    >! "unreachable";
}
>! "before";
risky();
>! "after";
"#;
    let jit = common::run_jit("cli_halt_error_jit", src);
    let nojit = common::run_nojit("cli_halt_error_nojit", src);

    assert_eq!(jit.code, Some(1), "an unhandled halt must fail the process: {}", jit.stderr);
    assert_eq!(nojit.code, Some(1), "an unhandled halt must fail the process: {}", nojit.stderr);
    assert!(
        common::normalize(&jit.stderr).contains("XCX Error: boom"),
        "expected the halt.error diagnostic on stderr (JIT), got: {}",
        jit.stderr
    );
    assert!(
        common::normalize(&nojit.stderr).contains("XCX Error: boom"),
        "expected the halt.error diagnostic on stderr (interpreter), got: {}",
        nojit.stderr
    );
    for run in [&jit, &nojit] {
        assert!(
            run.stdout.contains("before"),
            "statements before the failing frame must have run"
        );
        assert!(
            !run.stdout.contains("unreachable"),
            "halt.error must abort the current frame"
        );
        assert!(
            !run.stdout.contains("after"),
            "the caller must stop after an unhandled callee halt"
        );
        assert!(run.stderr.contains("Process failed with 1 errors."), "{}", run.stderr);
    }
}

/// errors_halt.md: `halt.fatal` immediately terminates the VM with an error
/// code — nothing after it may execute.
#[test]
fn halt_fatal_terminates_immediately() {
    let src = r#"
>! "before";
halt.fatal >! "critical failure";
>! "after";
"#;
    let run = common::run_nojit("cli_halt_fatal", src);

    assert_eq!(run.code, Some(1), "halt.fatal must set exit code 1");
    assert!(
        run.stderr.contains("XCX Fatal: critical failure"),
        "expected the halt.fatal diagnostic on stderr, got: {}",
        run.stderr
    );
    assert!(run.stdout.contains("before"));
    assert!(
        !run.stdout.contains("after"),
        "halt.fatal must terminate immediately"
    );
}

/// errors_halt.md: S106 — `break` outside a loop blocks compilation. The
/// error reporter prints the diagnostic to **stdout** (with ANSI coloring),
/// and the program must never execute.
#[test]
fn break_outside_loop_is_semantic_error_s106() {
    let run = common::run_nojit("cli_s106_break", ">! \"start\";\nbreak;");
    assert!(!run.ok(), "S106 must block compilation (exit code must be nonzero)");
    assert!(
        common::normalize(&run.stdout).contains("S106"),
        "expected the S106 diagnostic, got stdout: {} stderr: {}",
        run.stdout,
        run.stderr
    );
    assert!(
        !common::normalize(&run.stdout).contains("start"),
        "a program that fails compilation must not run"
    );
}

#[test]
fn uncaught_invalid_json_fails_with_r305() {
    let src = r#"
>! "before";
s: bad = "definitely not json";
json: p = json.parse(bad);
>! "after";
"#;
    let run = common::run_nojit("cli_r305_json", src);
    assert_eq!(run.code, Some(1), "uncaught R305 must fail (exit code 1)");
    assert!(
        !run.stderr.contains("XCX Fatal:"),
        "R305 must remain recoverable, got: {}",
        run.stderr
    );
    assert!(
        run.stderr.contains("R305"),
        "expected the R305 code on stderr, got: {}",
        run.stderr
    );
    assert!(!run.stdout.contains("after"));
}
