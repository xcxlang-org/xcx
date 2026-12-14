
use crate::common;

const FATAL_WITH_CODE: &str = r#"
halt.fatal @code 42 >! "fatal with code";
"#;

#[test]
fn fatal_code_literal_exits_with_that_code() {
    let jit = common::run_jit("exit_code_42_jit", FATAL_WITH_CODE);
    let nojit = common::run_nojit("exit_code_42_nojit", FATAL_WITH_CODE);
    for run in [&jit, &nojit] {
        assert_eq!(run.code, Some(42), "exit code must be 42: {}", run.stderr);
        assert!(
            run.stderr.contains("fatal with code"),
            "fatal message must still print: {}",
            run.stderr
        );
    }
}

const FATAL_PLAIN: &str = r#"
halt.fatal >! "plain fatal";
"#;

#[test]
fn fatal_without_code_keeps_exit_1() {
    let jit = common::run_jit("exit_code_default_jit", FATAL_PLAIN);
    let nojit = common::run_nojit("exit_code_default_nojit", FATAL_PLAIN);
    for run in [&jit, &nojit] {
        assert_eq!(run.code, Some(1), "default fatal exit code must stay 1");
    }
}

const FATAL_CODE_NO_MESSAGE: &str = r#"
halt.fatal @code 7;
"#;

#[test]
fn fatal_code_without_message_exits_with_that_code() {
    let jit = common::run_jit("exit_code_7_jit", FATAL_CODE_NO_MESSAGE);
    let nojit = common::run_nojit("exit_code_7_nojit", FATAL_CODE_NO_MESSAGE);
    for run in [&jit, &nojit] {
        assert_eq!(run.code, Some(7), "exit code must be 7");
    }
}

const FATAL_CODE_TWO: &str = r#"
b: ready = false;
if (NOT ready) then
    halt.fatal @code 2 >! "not ready";
end
"#;

#[test]
fn fatal_code_inside_control_flow_exits_with_that_code() {
    let jit = common::run_jit("exit_code_2_jit", FATAL_CODE_TWO);
    let nojit = common::run_nojit("exit_code_2_nojit", FATAL_CODE_TWO);
    for run in [&jit, &nojit] {
        assert_eq!(run.code, Some(2), "exit code must be 2: {}", run.stderr);
    }
}

const FATAL_CODE_ZERO: &str = r#"
halt.fatal @code 0 >! "zero";
"#;

const FATAL_CODE_256: &str = r#"
halt.fatal @code 256 >! "big";
"#;

#[test]
fn fatal_code_256_is_compile_error_s117() {
    let jit = common::run_jit("exit_code_256_jit", FATAL_CODE_256);
    let nojit = common::run_nojit("exit_code_256_nojit", FATAL_CODE_256);
    for run in [&jit, &nojit] {
        assert!(!run.ok(), "@code 256 must fail compilation");
        let combined = format!("{}{}", common::normalize(&run.stdout), common::normalize(&run.stderr));
        assert!(
            combined.contains("S117"),
            "expected S117 for @code 256: {} / {}",
            run.stdout,
            run.stderr
        );
    }
}

const FATAL_CODE_VARIABLE: &str = r#"
i: x = 5;
halt.fatal @code x >! "dynamic code";
"#;

#[test]
fn fatal_code_accepts_a_variable() {
    let jit = common::run_jit("exit_code_var_jit", FATAL_CODE_VARIABLE);
    let nojit = common::run_nojit("exit_code_var_nojit", FATAL_CODE_VARIABLE);
    for run in [&jit, &nojit] {
        assert_eq!(run.code, Some(5), "a variable code must be honored: {}", run.stderr);
    }
}

const FATAL_CODE_EXPRESSION: &str = r#"
halt.fatal @code 40 + 2 >! "computed";
"#;

#[test]
fn fatal_code_accepts_an_expression() {
    let jit = common::run_jit("exit_code_expr_jit", FATAL_CODE_EXPRESSION);
    let nojit = common::run_nojit("exit_code_expr_nojit", FATAL_CODE_EXPRESSION);
    for run in [&jit, &nojit] {
        assert_eq!(run.code, Some(42), "a computed code must be honored: {}", run.stderr);
    }
}

const FATAL_CODE_NON_INT: &str = r#"
halt.fatal @code "oops";
"#;

#[test]
fn fatal_code_non_int_is_type_error() {
    let jit = common::run_jit("exit_code_str_jit", FATAL_CODE_NON_INT);
    let nojit = common::run_nojit("exit_code_str_nojit", FATAL_CODE_NON_INT);
    for run in [&jit, &nojit] {
        assert!(!run.ok(), "a non-int code must fail compilation");
        let combined = format!("{}{}", common::normalize(&run.stdout), common::normalize(&run.stderr));
        assert!(
            combined.contains("S103"),
            "expected the type mismatch diagnostic: {} / {}",
            run.stdout,
            run.stderr
        );
    }
}

const FATAL_CODE_WITH_RECOVERY_ARM: &str = r#"
fiber work() {
    halt.fatal @code 42 >! "boom";
on halt.fatal as e;
    >! "cleanup: " + e;
end
}
for v in work() do
    >! s(v);
end
>! "unreachable";
"#;

#[test]
fn recovery_arm_runs_but_cannot_change_the_exit_code() {
    let jit = common::run_jit("exit_code_arm_jit", FATAL_CODE_WITH_RECOVERY_ARM);
    let nojit = common::run_nojit("exit_code_arm_nojit", FATAL_CODE_WITH_RECOVERY_ARM);
    for run in [&jit, &nojit] {
        assert_eq!(run.code, Some(42), "the arm must not change the exit code");
        let out = common::normalize(&run.stdout);
        assert!(
            out.contains("cleanup: boom") && !out.contains("unreachable"),
            "unexpected recovery flow: {}",
            run.stdout
        );
    }
}

#[test]
fn fatal_code_zero_is_compile_error_s117() {
    let jit = common::run_jit("exit_code_zero_jit", FATAL_CODE_ZERO);
    let nojit = common::run_nojit("exit_code_zero_nojit", FATAL_CODE_ZERO);
    for run in [&jit, &nojit] {
        assert!(!run.ok(), "@code 0 must fail compilation");
        let combined = format!("{}{}", common::normalize(&run.stdout), common::normalize(&run.stderr));
        assert!(
            combined.contains("S117"),
            "expected S117 for @code 0: {} / {}",
            run.stdout,
            run.stderr
        );
    }
}

const FATAL_CODE_ONE: &str = r#"
halt.fatal @code 1 >! "boundary low";
"#;

#[test]
fn fatal_code_boundary_one_exits_with_one() {
    let jit = common::run_jit("exit_code_b1_jit", FATAL_CODE_ONE);
    let nojit = common::run_nojit("exit_code_b1_nojit", FATAL_CODE_ONE);
    for run in [&jit, &nojit] {
        assert_eq!(run.code, Some(1), "boundary code 1 must be accepted");
    }
}

const FATAL_CODE_255: &str = r#"
halt.fatal @code 255 >! "boundary high";
"#;

#[test]
fn fatal_code_boundary_255_exits_with_255() {
    let jit = common::run_jit("exit_code_b255_jit", FATAL_CODE_255);
    let nojit = common::run_nojit("exit_code_b255_nojit", FATAL_CODE_255);
    for run in [&jit, &nojit] {
        assert_eq!(run.code, Some(255), "boundary code 255 must be accepted: {}", run.stderr);
    }
}

const ERROR_LEVEL_WITH_CODE: &str = r#"
halt.error @code 5 >! "no code on error";
"#;

#[test]
fn code_modifier_on_halt_error_is_rejected() {
    let jit = common::run_jit("exit_code_err_level_jit", ERROR_LEVEL_WITH_CODE);
    let nojit = common::run_nojit("exit_code_err_level_nojit", ERROR_LEVEL_WITH_CODE);
    for run in [&jit, &nojit] {
        assert!(!run.ok(), "@code on halt.error must fail compilation");
        let combined = format!("{}{}", common::normalize(&run.stdout), common::normalize(&run.stderr));
        assert!(
            combined.contains("S118"),
            "expected S118 for @code on halt.error: {} / {}",
            run.stdout,
            run.stderr
        );
    }
}

const ALERT_LEVEL_WITH_CODE: &str = r#"
halt.alert @code 5 >! "no code on alert";
"#;

#[test]
fn code_modifier_on_halt_alert_is_rejected() {
    let jit = common::run_jit("exit_code_alert_level_jit", ALERT_LEVEL_WITH_CODE);
    let nojit = common::run_nojit("exit_code_alert_level_nojit", ALERT_LEVEL_WITH_CODE);
    for run in [&jit, &nojit] {
        assert!(!run.ok(), "@code on halt.alert must fail compilation");
    }
}

const FATAL_CODE_FROM_JIT_HOT_LOOP: &str = r#"
func check(i: n) {
    if (n == 60) then
        halt.fatal @code 9 >! "fired from compiled code";
    end
}
for i in 1..100 do
    check(i);
end
"#;

#[test]
fn fatal_code_fires_from_jit_compiled_hot_loop() {
    let jit = common::run_jit("exit_code_hot_jit", FATAL_CODE_FROM_JIT_HOT_LOOP);
    assert_eq!(jit.code, Some(9), "the JIT terminator must honor @code: {}", jit.stderr);
}

const INCLUDE_MAIN: &str = r#"
include "exit_code_mod.xcx" as m;
i: exit_code = 99;
m.fail(1);
"#;

const INCLUDE_MODULE: &str = r#"
i: exit_code = 30;
func fail(i: c) {
    halt.fatal @code exit_code;
}
"#;

#[test]
fn code_expression_inside_included_module_uses_the_modules_global() {
    let main_file = common::write_source("exit_code_include_main", INCLUDE_MAIN);
    let module_file = main_file.parent().unwrap().join("exit_code_mod.xcx");
    std::fs::write(&module_file, INCLUDE_MODULE).expect("write include module");

    let jit = common::run_file(&main_file, &[]);
    let nojit = common::run_file(&main_file, &["--no-jit"]);
    for run in [&jit, &nojit] {
        assert_eq!(
            run.code, Some(30),
            "the module's own global must feed @code; 99 would mean the includer's global leaked: {} / {}",
            run.stdout, run.stderr
        );
    }
}

const FATAL_CODE_IN_INLINED_FUNCTION: &str = r#"
func die(i: c) {
    halt.fatal @code c >! "inlined fatal";
}
func runner(i: c) {
    die(c);
}
runner(77);
"#;

#[test]
fn fatal_code_survives_the_hir_inliner() {
    let jit = common::run_jit("exit_code_inline_jit", FATAL_CODE_IN_INLINED_FUNCTION);
    let nojit = common::run_nojit("exit_code_inline_nojit", FATAL_CODE_IN_INLINED_FUNCTION);
    for run in [&jit, &nojit] {
        assert_eq!(run.code, Some(77), "the inlined path must honor @code: {}", run.stderr);
    }
}

const CODE_COMPUTED_300: &str = r#"
i: base = 250;
halt.fatal @code base + 50 >! "three hundred";
"#;

#[test]
fn computed_code_300_is_rejected_at_runtime() {
    let jit = common::run_jit("exit_code_300_os_jit", CODE_COMPUTED_300);
    assert_eq!(jit.code, Some(1));
    assert!(jit.stderr.contains("Invalid halt exit code 300"));
}

const CODE_NEGATIVE: &str = r#"
halt.fatal @code 0 - 1 >! "negative";
"#;

#[test]
fn computed_negative_code_is_rejected_at_runtime() {
    let jit = common::run_jit("exit_code_neg_os_jit", CODE_NEGATIVE);
    assert_eq!(jit.code, Some(1));
    assert!(jit.stderr.contains("Invalid halt exit code -1"));
}

const CODE_BEYOND_32_BITS: &str = r#"
i: v = 4294967300;
halt.fatal @code v + 9 >! "beyond 32 bits";
"#;

#[test]
fn code_beyond_32_bits_is_rejected_before_narrowing() {
    let jit = common::run_jit("exit_code_big_os_jit", CODE_BEYOND_32_BITS);
    let nojit = common::run_nojit("exit_code_big_os_nojit", CODE_BEYOND_32_BITS);
    for run in [&jit, &nojit] {
        assert_eq!(
            run.code, Some(1),
            "invalid code must fail before narrowing: {} / {}",
            run.stdout, run.stderr
        );
        assert!(run.stderr.contains("Invalid halt exit code 4294967309"));
    }
}

const CODE_INT32_OVERFLOW: &str = r#"
i: v = 2147483647;
halt.fatal @code v + 1 >! "int32 edge";
"#;

#[test]
fn code_at_int32_edge_cannot_wrap_to_success() {
    let jit = common::run_jit("exit_code_i32edge_os_jit", CODE_INT32_OVERFLOW);
    assert_eq!(jit.code, Some(1));
    assert!(jit.stderr.contains("Invalid halt exit code 2147483648"));
}
