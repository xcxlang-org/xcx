#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use serde_json::{Value, json};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const MODES: &[&[&str]] = &[
    &[],
    &["--no-jit"],
    &["--no-inline"],
    &["--no-jit", "--no-inline"],
];

fn run_cases(cases: &[Value], flags: &[&str]) -> Output {
    let directory = ArtifactDirectory::new("mathlib_numerics");
    fs::write(directory.join("cases.json"), serde_json::to_vec(cases).unwrap()).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/mathlib/numeric_contract.xcx");
    let mut child = Command::new(env!("CARGO_BIN_EXE_xcx"))
        .args(flags)
        .arg("--threshold=1")
        .arg(fixture)
        .current_dir(&directory)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run numerical library fixture");
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let output_reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes).unwrap();
        bytes
    });
    let error_reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        stderr.read_to_end(&mut bytes).unwrap();
        bytes
    });
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("mathlib exceeded its execution deadline: {flags:?}");
        }
        thread::sleep(Duration::from_millis(5));
    };
    let output = Output {
        status,
        stdout: output_reader.join().unwrap(),
        stderr: error_reader.join().unwrap(),
    };
    directory.complete();
    output
}

fn assert_reference_values(cases: &[Value], expected: &[f64]) {
    assert_eq!(cases.len(), expected.len());
    for flags in MODES {
        let output = run_cases(cases, flags);
        assert!(output.status.success() && output.stderr.is_empty(), "{flags:?}: {output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        let lines: Vec<_> = stdout.lines().collect();
        assert_eq!(lines.len(), cases.len(), "{flags:?}: {stdout}");
        for ((line, reference), case) in lines.iter().zip(expected).zip(cases) {
            let actual: f64 = line.parse().expect("numeric result");
            let tolerance = (reference.abs() * 3.0e-14).max(f64::from_bits(4));
            assert!(actual.is_finite() && (actual - reference).abs() <= tolerance,
                "{flags:?}: {case}: actual={actual:.17e}, expected={reference:.17e}, tolerance={tolerance:.3e}");
            if *reference == 0.0 {
                assert_eq!(actual, 0.0, "{flags:?}: {case}");
            }
        }
    }
}

#[test]
fn logarithms_and_exponentials_match_reference_across_binary64_range() {
    let mut cases = Vec::new();
    let mut expected = Vec::new();
    let mut logarithm_inputs = vec![
        f64::from_bits(1), f64::MIN_POSITIVE, 1.0e-300, 1.0e-100,
        1.0e-20, 0.1, 0.5, std::f64::consts::FRAC_1_SQRT_2,
        f64::from_bits(1.0f64.to_bits() - 1), 1.0,
        f64::from_bits(1.0f64.to_bits() + 1), std::f64::consts::SQRT_2,
        2.0, 2.5, std::f64::consts::E, 10.0, 1.0e100, 1.0e300, f64::MAX,
    ];
    for exponent in (-1000..=1000).step_by(37) {
        for significand in [1.0, 1.25, 1.9999999999999998] {
            logarithm_inputs.push(significand * 2.0f64.powi(exponent));
        }
    }
    for value in logarithm_inputs {
        cases.push(json!({"operation": "ln", "value": value}));
        expected.push(value.ln());
    }
    let mut exponential_inputs = vec![
        -1000.0, -746.0, -745.2, -745.1332191019411, -745.0, -744.0,
        -709.0, -700.0, -50.0, -1.0, -1.0e-20, -0.0, 0.0, 1.0e-20,
        0.5, 1.0, 50.0, 700.0, 709.0, 709.782712893384,
    ];
    for numerator in (-745000..=709000).step_by(2917) {
        exponential_inputs.push(f64::from(numerator) / 1000.0);
    }
    for value in exponential_inputs {
        cases.push(json!({"operation": "exp", "value": value}));
        expected.push(value.exp());
    }
    assert_reference_values(&cases, &expected);
}

#[test]
fn inverse_trigonometry_preserves_domains_endpoints_and_small_angles() {
    let mut cases = Vec::new();
    let mut expected = Vec::new();
    let mut tangent_inputs = vec![
        -f64::MAX, -1.0e300, -100.0, -2.0, -1.0, -0.41421356237309503,
        -1.0e-300, -0.0, 0.0, 1.0e-300, 0.41421356237309503, 1.0,
        f64::from_bits(1.0f64.to_bits() + 1), 2.0, 100.0, 1.0e300, f64::MAX,
    ];
    tangent_inputs.extend((-100..=100).map(|value| f64::from(value) / 37.0));
    for value in tangent_inputs {
        cases.push(json!({"operation": "atan", "value": value}));
        expected.push(value.atan());
    }
    let mut bounded_inputs = vec![
        -1.0, -f64::from_bits(1.0f64.to_bits() - 1), -1.0e-300,
        -0.0, 0.0, 1.0e-300, f64::from_bits(1.0f64.to_bits() - 1), 1.0,
    ];
    bounded_inputs.extend((-500..=500).map(|value| f64::from(value) / 500.0));
    for value in bounded_inputs {
        cases.push(json!({"operation": "asin", "value": value}));
        expected.push(value.asin());
        cases.push(json!({"operation": "acos", "value": value}));
        expected.push(value.acos());
    }
    assert_reference_values(&cases, &expected);
}

#[test]
fn real_roots_cover_zero_negative_degrees_and_extreme_magnitudes() {
    let mut cases = Vec::new();
    let mut expected = Vec::new();
    for (value, degree, reference) in [
        (0.0, 4, 0.0), (81.0, 4, 3.0), (-8.0, 3, -2.0),
        (-8.0, -3, -0.5), (16.0, -4, 0.5), (1.0e-300, 3, 1.0e-100),
        (1.0e300, 3, 1.0e100), (f64::from_bits(1), 1, f64::from_bits(1)),
    ] {
        cases.push(json!({"operation": "nroot", "value": value, "degree": degree}));
        expected.push(reference);
    }
    for value in [0.0, 0.125, 1.0, 2.0, 81.0, 1.0e-300, 1.0e300, f64::MAX] {
        for degree in [1i64, 2, 3, 4, 5, 7, 16, 63, 1024, -1, -2, -3, -7, -1024, i64::MIN, i64::MAX] {
            if value == 0.0 && degree < 0 {
                continue;
            }
            let reference = value.powf(1.0 / degree as f64);
            if reference.is_finite() {
                cases.push(json!({"operation": "nroot", "value": value, "degree": degree}));
                expected.push(reference);
            }
        }
    }
    assert_reference_values(&cases, &expected);
}

fn choose_reference(n: i64, k: i64) -> u128 {
    if k < 0 || k > n {
        return 0;
    }
    let selection = k.min(n - k);
    let mut result = 1u128;
    for index in 0..selection {
        result = result * (n - index) as u128 / (index + 1) as u128;
    }
    result
}

#[test]
fn combinations_remain_exact_when_intermediate_products_exceed_i64() {
    let mut pairs = vec![(62, 30), (66, 33), (i64::MAX, 1), (1000, 2), (100000, 3), (-1, 0)];
    for n in 0..=66 {
        pairs.extend((-1..=n + 1).map(|k| (n, k)));
    }
    let cases: Vec<_> = pairs.iter().map(|(n, k)| json!({"operation": "combinations", "n": n, "k": k})).collect();
    for flags in MODES {
        let output = run_cases(&cases, flags);
        assert!(output.status.success() && output.stderr.is_empty(), "{flags:?}: {output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        let lines: Vec<_> = stdout.lines().collect();
        assert_eq!(lines.len(), pairs.len(), "{flags:?}: {stdout}");
        for (line, (n, k)) in lines.iter().zip(&pairs) {
            let actual: u128 = line.parse().expect("nonnegative exact integer result");
            assert_eq!(actual, choose_reference(*n, *k), "{flags:?}: combinations({n}, {k})");
        }
    }
}

#[test]
fn invalid_domains_and_unrepresentable_results_raise_descriptive_errors() {
    let cases = [
        (json!({"operation": "ln", "value": 0.0}), "ln_f: non-positive argument"),
        (json!({"operation": "ln", "value": -1.0}), "ln_f: non-positive argument"),
        (json!({"operation": "exp", "value": 710.0}), "exp_f: result exceeds float range"),
        (json!({"operation": "asin", "value": 1.001}), "asin_f: argument out of [-1, 1]"),
        (json!({"operation": "acos", "value": -1.001}), "acos_f: argument out of [-1, 1]"),
        (json!({"operation": "nroot", "value": 1.0, "degree": 0}), "nroot_f: n cannot be zero"),
        (json!({"operation": "nroot", "value": -8.0, "degree": 2}), "nroot_f: even root of negative number"),
        (json!({"operation": "nroot", "value": 0.0, "degree": -1}), "nroot_f: negative root of zero"),
        (json!({"operation": "nroot", "value": f64::from_bits(1), "degree": -1}), "nroot_f: result exceeds float range"),
        (json!({"operation": "combinations", "n": 67, "k": 33}), "combinations: result exceeds integer range"),
    ];
    for flags in MODES {
        for (case, message) in &cases {
            let output = run_cases(std::slice::from_ref(case), flags);
            let diagnostics = format!("{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
            assert_eq!(output.status.code(), Some(1), "{flags:?}: {case}: {diagnostics}");
            assert!(diagnostics.contains(message), "{flags:?}: {case}: {diagnostics}");
        }
    }
}
