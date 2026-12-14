#[path = "common/mod.rs"]
pub mod common;

#[test]
fn constant_power_of_two_remainders_preserve_signed_boundaries() {
    let divisors = [32768_i64, 65536, 2147483648, 4611686018427387904];
    let mut source = String::new();
    let mut expected = String::new();

    for (index, divisor) in divisors.into_iter().enumerate() {
        source.push_str(&format!(
            "func remainder_{index}(i: value -> i) {{ return value % {divisor}; }}\n"
        ));
        for value in [
            i64::MIN,
            -divisor - 1,
            -divisor,
            -divisor + 1,
            -1,
            0,
            1,
            divisor - 1,
            divisor,
            divisor + 1,
            i64::MAX,
        ] {
            let literal = if value == i64::MIN {
                "(-9223372036854775807 - 1)".to_string()
            } else {
                format!("({value})")
            };
            source.push_str(&format!(">! remainder_{index}({literal});\n"));
            expected.push_str(&format!("{}\n", value % divisor));
        }
    }

    for (suffix, flags) in [
        ("jit", vec!["--no-inline", "--threshold=1"]),
        ("interpreter", vec!["--no-inline", "--no-jit"]),
    ] {
        let result = common::run_source(&format!("signed_remainders_{suffix}"), &source, &flags);
        assert!(result.ok(), "{}\n{}", result.stdout, result.stderr);
        assert_eq!(common::normalize(&result.stdout).trim(), expected.trim());
    }
}
