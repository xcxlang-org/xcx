//! Contract tests for `>!` output when stdout is redirected.
//!
//! Contract: piped output is plain text — lines end with `\n` and carry no
//! terminal escape sequences. The erase-to-end-of-line suffix stays a
//! terminal-only affordance for in-place line redraws.

use crate::common;

const PRINT_TWO_LINES: &str = r#"
>! "line one";
>! "line two";
"#;

const PRINT_HOT_LOOP: &str = r#"
i: k = 0;
while (k < 200) do
    >! "iter";
    k = k + 1;
end
"#;

#[test]
fn piped_print_is_plain_text() {
    let jit = common::run_jit("print_piped_jit", PRINT_TWO_LINES);
    let nojit = common::run_nojit("print_piped_nojit", PRINT_TWO_LINES);
    for run in [&jit, &nojit] {
        assert!(run.ok(), "print program must succeed: {}", run.stderr);
        assert!(
            !run.stdout.contains('\u{1b}'),
            "redirected stdout must contain no escape sequences: {:?}",
            run.stdout
        );
        assert_eq!(run.stdout, "line one\nline two\n");
    }
}

#[test]
fn piped_print_hot_loop_is_plain_text_in_both_engines() {
    let jit = common::run_jit("print_piped_hot_jit", PRINT_HOT_LOOP);
    let nojit = common::run_nojit("print_piped_hot_nojit", PRINT_HOT_LOOP);
    let expected = "iter\n".repeat(200);
    for run in [&jit, &nojit] {
        assert!(run.ok(), "hot loop must succeed: {}", run.stderr);
        assert!(
            !run.stdout.contains('\u{1b}'),
            "redirected stdout must contain no escape sequences: {:?}",
            run.stdout
        );
        assert_eq!(run.stdout, expected);
    }
}
