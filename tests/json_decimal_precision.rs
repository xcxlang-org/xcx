use std::path::PathBuf;
use xcx::runtime::builtin::json::parse::handle_json_parse;

pub mod common;

#[test]
fn decimal_json_numbers_match_binary64_parsing_before_and_after_caching() {
    let mut cases = vec![
        "-0.9999999999999999".to_string(), "0.9999999999999999".to_string(),
        "1.0000000000000002".to_string(), "0.10000000000000002".to_string(),
        "5e-324".to_string(), "2.2250738585072014e-308".to_string(),
        "1.7976931348623157e308".to_string(), "-0.0".to_string(),
        "3.14159265358979323846264338327950288419716939937510".to_string(),
        "9007199254740993.0".to_string(), "1.234567890123456789e-200".to_string(),
    ];
    let mut state = 0x9e3779b97f4a7c15u64;
    for _ in 0..4096 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let number = f64::from_bits(state);
        if number.is_finite() {
            cases.push(format!("{number:e}"));
        }
    }
    for decimal in cases {
        let expected = decimal.parse::<f64>().unwrap();
        for _ in 0..2 {
            let value = handle_json_parse(&decimal);
            assert!(value.is_float(), "{decimal}");
            assert_eq!(value.as_f64().to_bits(), expected.to_bits(), "{decimal}");
        }
    }
    for integer in [i64::MIN, -9007199254740993, -1, 0, 1, 9007199254740993, i64::MAX] {
        let value = handle_json_parse(&integer.to_string());
        assert!(value.is_int(), "{integer}");
        assert_eq!(value.as_i64(), integer);
    }
}

#[test]
fn nested_literal_and_cached_json_match_numeric_literals_in_every_execution_mode() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/runtime/json_decimal_precision.xcx");
    for flags in [
        vec!["--threshold=1"], vec!["--no-jit"],
        vec!["--threshold=1", "--no-inline"], vec!["--no-jit", "--no-inline"],
    ] {
        let output = common::run_file(&fixture, &flags);
        assert_eq!(output.code, Some(0), "{flags:?}: {}\n{}", output.stdout, output.stderr);
        assert!(output.stderr.is_empty(), "{flags:?}: {}", output.stderr);
        assert_eq!(output.stdout.replace('\r', ""), "true\ntrue\ntrue\ntrue\n", "{flags:?}");
    }
}
