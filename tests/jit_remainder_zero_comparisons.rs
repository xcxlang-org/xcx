#[path = "common/mod.rs"]
pub mod common;

fn assert_modes(name: &str, source: &str, expected: &str) {
    for (mode, flags) in [
        ("jit", vec!["--threshold=1"]),
        ("jit_noinline", vec!["--threshold=1", "--no-inline"]),
        ("interpreter", vec!["--no-jit"]),
        ("interpreter_noinline", vec!["--no-jit", "--no-inline"]),
    ] {
        let output = common::run_source(&format!("{name}_{mode}"), source, &flags);
        assert!(output.ok(), "{}\n{}", output.stdout, output.stderr);
        assert_eq!(common::normalize(&output.stdout).trim(), expected, "{mode}");
    }
}

#[test]
fn signed_power_of_two_divisibility_matches_rust_at_integer_boundaries() {
    let divisors = [1_i64, 2, 4, 8, 16, 32768, 65536, 1 << 31, 1 << 62];
    let values = [i64::MIN, i64::MIN + 1, -65537, -65536, -9, -8, -1, 0, 1, 7, 8, 65536, 65537, i64::MAX];
    let mut source = String::new();
    let mut expected = Vec::new();
    for (index, divisor) in divisors.into_iter().enumerate() {
        source.push_str(&format!(
            "func divisible_{index}(i: value -> b) {{ return value % {divisor} == 0; }}\n\
             func nondivisible_{index}(i: value -> b) {{ return 0 != value % {divisor}; }}\n"
        ));
        for value in values {
            let expression = if value == i64::MIN {
                "(-9223372036854775807 - 1)".to_string()
            } else {
                value.to_string()
            };
            source.push_str(&format!(">! divisible_{index}({expression});\n>! nondivisible_{index}({expression});\n"));
            expected.push((value % divisor == 0).to_string());
            expected.push((value % divisor != 0).to_string());
        }
    }
    assert_modes("signed_divisibility", &source, &expected.join("\n"));
}

#[test]
fn zero_comparisons_do_not_change_retained_signed_remainders() {
    assert_modes("retained_signed_remainder", r#"
func inspect(i: value) {
    i: remainder = value % 8;
    >! remainder == 0;
    >! remainder;
    >! 0 != remainder;
}
inspect(-9);
inspect(-8);
inspect(9);
"#, "false\n-1\ntrue\ntrue\n0\nfalse\nfalse\n1\ntrue");
}

#[test]
fn overwrites_and_control_flow_joins_invalidate_divisibility_proofs() {
    assert_modes("remainder_proof_invalidation", include_str!("fixtures/runtime/remainder_zero_comparisons.xcx"),
        "false\ntrue\nfalse\nfalse\ntrue\ntrue");
}

#[test]
fn negative_and_non_power_of_two_divisors_preserve_remainder_semantics() {
    assert_modes("ordinary_remainder_zero", r#"
func inspect(i: value) {
    >! value % -8 == 0;
    >! 0 != value % 3;
    >! value % -8;
}
inspect(-9);
inspect(-8);
inspect(8);
"#, "false\nfalse\n-1\ntrue\ntrue\n0\ntrue\ntrue\n0");
}

#[test]
fn divisibility_tests_preserve_division_by_zero_failure() {
    let source = r#"
func divisible(i: value, i: divisor -> b) {
    return value % divisor == 0;
}
>! divisible(7, 0);
>! "must not continue";
"#;
    for (mode, flags) in [
        ("jit", vec!["--threshold=1", "--no-inline"]),
        ("interpreter", vec!["--no-jit", "--no-inline"]),
    ] {
        let output = common::run_source(&format!("remainder_zero_failure_{mode}"), source, &flags);
        assert_eq!(output.code, Some(1), "{}\n{}", output.stdout, output.stderr);
        assert!(!output.stdout.contains("must not continue"));
        assert!(format!("{}{}", output.stdout, output.stderr).to_lowercase().contains("zero"));
    }
}
