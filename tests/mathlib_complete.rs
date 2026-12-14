#[path = "common/artifacts.rs"]
mod artifacts;
#[path = "mathlib_qualification/harness.rs"]
mod harness;

use harness::{Case, check};
use serde_json::json;

#[test]
fn square_and_cube_roots_match_native_references_across_the_float_range() {
    let mut values = vec![0.0, f64::from_bits(1), f64::MIN_POSITIVE, 0.1, 0.5, 1.0, 2.0, 125.0, f64::MAX];
    for exponent in (-1074i32..=1023).step_by(23) {
        let value = 2.0f64.powf(f64::from(exponent));
        if value > 0.0 && value.is_finite() { values.push(value); }
    }
    let mut cases = Vec::new();
    for value in values {
        cases.push(Case::float(json!({"operation":"native_sqrt","value":value}), value.sqrt()));
        cases.push(Case::float(json!({"operation":"sqrt","value":value}), value.sqrt()));
        cases.push(Case::float(json!({"operation":"cbrt","value":value}), value.cbrt()));
        cases.push(Case::float(json!({"operation":"cbrt","value":-value}), (-value).cbrt()));
    }
    check(&cases);
}

#[test]
fn powers_and_norms_preserve_subnormals_and_large_representable_values() {
    let mut cases = Vec::new();
    for base in [0.5f64, 2.0, -2.0, 1.0, -1.0, 10.0, 1.0e-100, 1.0e100] {
        for exponent in [-1074i32, -1024, -100, -3, -1, 0, 1, 2, 3, 100, 1024] {
            cases.push(Case::float(json!({"operation":"pow","value":base,"exponent":exponent}), base.powf(f64::from(exponent))));
        }
    }
    for (base, exponent, reference) in [(2.0, i64::MIN, 0.0), (0.5, i64::MIN, f64::INFINITY), (-1.0, i64::MIN, 1.0), (-1.0, i64::MAX, -1.0)] {
        cases.push(Case::float(json!({"operation":"pow","value":base,"exponent":exponent}), reference));
    }
    for scale in [f64::from_bits(1), f64::MIN_POSITIVE, 1.0e-300, 1.0e-200, 1.0, 1.0e200, 1.0e300, f64::MAX / 8.0] {
        let a = 2.0 * scale;
        let b = -3.0 * scale;
        let c = 6.0 * scale;
        cases.push(Case::float(json!({"operation":"hypot","value":a,"other":b}), a.hypot(b)));
        cases.push(Case::float(json!({"operation":"hypot3","value":a,"other":b,"third":c}), a.hypot(b).hypot(c)));
    }
    check(&cases);
}

#[test]
fn trigonometry_reduces_all_float_exponents_and_near_quadrant_boundaries() {
    let mut values = vec![-0.0, 0.0, f64::from_bits(1), -f64::from_bits(1), 1.0e20, -1.0e20, 1.0e100, f64::MAX, -f64::MAX];
    for multiple in [1.0, 2.0, 3.0, 17.0, 127.0, 65535.0, 667543.0] {
        let angle = multiple * std::f64::consts::FRAC_PI_2;
        values.extend([f64::from_bits(angle.to_bits() - 1), angle, f64::from_bits(angle.to_bits() + 1), -angle]);
    }
    for index in -120..=120 { values.push(f64::from(index) / 37.0); }
    let mut state = 0xa2f9_836e_4e44_1529u64;
    for exponent in (20..=1023).step_by(11) {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let value = f64::from_bits(((exponent + 1023) as u64) << 52 | (state & ((1u64 << 52) - 1)));
        values.extend([value, -value]);
    }
    let mut cases = Vec::new();
    for value in values {
        cases.push(Case::float(json!({"operation":"sin","value":value}), value.sin()));
        cases.push(Case::float(json!({"operation":"cos","value":value}), value.cos()));
        if value.cos().abs() >= 1.0e-9 {
            cases.push(Case::float(json!({"operation":"tan","value":value}), value.tan()));
        }
    }
    check(&cases);
}

#[test]
fn hyperbolic_functions_keep_small_inputs_and_large_finite_results() {
    let mut values = vec![-710.4758600739439, -710.0, -400.0, -22.0, -1.0, -1.0e-300, -0.0, 0.0, 1.0e-300, 1.0e-20, 0.5, 1.0, 20.0, 22.0, 400.0, 710.0, 710.4758600739439];
    values.extend((-150..=150).map(|value| f64::from(value) / 11.0));
    let mut cases = Vec::new();
    for value in values {
        cases.push(Case::float(json!({"operation":"sinh","value":value}), value.sinh()));
        cases.push(Case::float(json!({"operation":"cosh","value":value}), value.cosh()));
        cases.push(Case::float(json!({"operation":"tanh","value":value}), value.tanh()));
    }
    check(&cases);
}

#[test]
fn weighted_statistics_and_remapping_are_invariant_under_scale_changes() {
    let mut cases = Vec::new();
    for scale in [1.0e-300, 1.0e-100, 1.0e-20, 1.0, 1.0e100, 1.0e300] {
        cases.push(Case::float(json!({"operation":"weighted_mean","left":[scale,3.0*scale],"right":[scale,scale]}), 2.0 * scale));
        cases.push(Case::float(json!({"operation":"weighted_mean","left":[1.0,3.0],"right":[scale,scale]}), 2.0));
        cases.push(Case::float(json!({"operation":"correlation","left":[scale,2.0*scale,3.0*scale],"right":[3.0,2.0,1.0]}), -1.0));
        cases.push(Case::float(json!({"operation":"remap","value":scale/2.0,"other":0.0,"upper":scale,"target_lower":0.0,"target_upper":10.0}), 5.0));
    }
    cases.push(Case::float(json!({"operation":"remap","value":0.0,"other":-f64::MAX,"upper":f64::MAX,"target_lower":0.0,"target_upper":10.0}), 5.0));
    cases.push(Case::float(json!({"operation":"remap","value":0.5,"other":0.0,"upper":1.0,"target_lower":-f64::MAX,"target_upper":f64::MAX}), 0.0));
    check(&cases);
}

#[test]
fn exact_integer_boundaries_and_errors_preserve_their_contracts() {
    let mut cases = Vec::new();
    let mut catalan = 1u128;
    for n in 0..=35 {
        cases.push(Case::integer(json!({"operation":"catalan","integer":n}), catalan as i64));
        catalan = catalan * 2 * (2 * n as u128 + 1) / (n as u128 + 2);
    }
    for value in [i64::MIN, i64::MIN + 1, -123456789, -1, 0, 1, 123456789, i64::MAX] {
        let digits = value.unsigned_abs().to_string();
        let reversed = digits.chars().rev().collect::<String>().parse::<u64>().unwrap();
        let signed = if value < 0 { -(reversed as i128) } else { reversed as i128 };
        cases.push(Case::integer(json!({"operation":"digits_sum","integer":value}), digits.bytes().map(|digit| i64::from(digit - b'0')).sum()));
        cases.push(Case::integer(json!({"operation":"count_digits","integer":value}), digits.len() as i64));
        if let Ok(reference) = i64::try_from(signed) {
            cases.push(Case::integer(json!({"operation":"reverse_int","integer":value}), reference));
        } else {
            cases.push(Case::error(json!({"operation":"reverse_int","integer":value}), "reverse_int: result exceeds integer range"));
        }
    }
    cases.push(Case::integer(json!({"operation":"gcd","integer":i64::MIN,"other":2}), 2));
    cases.push(Case::integer(json!({"operation":"gcd","integer":i64::MIN,"other":-1}), 1));
    cases.push(Case::error(json!({"operation":"gcd","integer":i64::MIN,"other":0}), "gcd: result exceeds integer range"));
    cases.push(Case::error(json!({"operation":"abs_i","integer":i64::MIN}), "abs_i: result exceeds integer range"));
    cases.push(Case::error(json!({"operation":"catalan","integer":36}), "catalan: result exceeds integer range"));
    cases.push(Case::error(json!({"operation":"catalan","integer":-1}), "catalan: negative argument"));
    cases.push(Case::error(json!({"operation":"pow","value":0.0,"exponent":-1}), "pow_f: division by zero"));
    check(&cases);
}

#[test]
fn nonfinite_inputs_and_checked_domains_have_explicit_results() {
    let mut cases = vec![
        Case::float(json!({"operation":"sqrt","special":"infinity"}), f64::INFINITY),
        Case::float(json!({"operation":"cbrt","special":"infinity"}), f64::INFINITY),
        Case::float(json!({"operation":"cbrt","special":"negative_infinity"}), f64::NEG_INFINITY),
        Case::float(json!({"operation":"tanh","special":"infinity"}), 1.0),
        Case::float(json!({"operation":"tanh","special":"negative_infinity"}), -1.0),
        Case::error(json!({"operation":"sqrt","special":"nan"}), "sqrt_f: argument cannot be NaN"),
        Case::error(json!({"operation":"cbrt","special":"nan"}), "cbrt_f: argument cannot be NaN"),
        Case::error(json!({"operation":"tanh","special":"nan"}), "tanh_f: argument cannot be NaN"),
        Case::error(json!({"operation":"tan","value":std::f64::consts::FRAC_PI_2}), "tan_f: undefined (cos = 0)"),
        Case::error(json!({"operation":"sinh","value":750.0}), "sinh_f: result exceeds float range"),
        Case::error(json!({"operation":"cosh","value":750.0}), "cosh_f: result exceeds float range"),
    ];
    for special in ["nan", "infinity", "negative_infinity"] {
        cases.push(Case::error(json!({"operation":"sin","special":special}), "sin_f: argument must be finite"));
        cases.push(Case::error(json!({"operation":"cos","special":special}), "cos_f: argument must be finite"));
        cases.push(Case::error(json!({"operation":"sinh","special":special}), "sinh_f: argument must be finite"));
        cases.push(Case::error(json!({"operation":"cosh","special":special}), "cosh_f: argument must be finite"));
    }
    check(&cases);
}
