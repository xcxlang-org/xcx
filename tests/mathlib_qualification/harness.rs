use super::artifacts::ArtifactDirectory;
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

pub enum Expected {
    Float(f64),
    Integer(i64),
    Error(&'static str),
}

pub struct Case {
    pub input: Value,
    pub expected: Expected,
}

impl Case {
    pub fn float(input: Value, expected: f64) -> Self { Self { input, expected: Expected::Float(expected) } }
    pub fn integer(input: Value, expected: i64) -> Self { Self { input, expected: Expected::Integer(expected) } }
    pub fn error(input: Value, expected: &'static str) -> Self { Self { input, expected: Expected::Error(expected) } }
}

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn check(cases: &[Case]) {
    let source = std::env::var_os("XCX_MATHLIB_ROOT").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("lib/mathlib"));
    for flags in [
        &["--threshold=1"][..], &["--no-jit"][..],
        &["--threshold=1", "--no-inline"][..], &["--no-jit", "--no-inline"][..],
    ] {
        let directory = ArtifactDirectory::new("mathlib_complete");
        fs::create_dir_all(directory.join("mathlib/src/internal")).unwrap();
        for file in ["src/math.xcx", "src/internal/trigonometry.xcx"] {
            fs::copy(source.join(file), directory.join("mathlib").join(file)).unwrap();
        }
        fs::write(directory.join("matrix.xcx"), include_str!("../fixtures/mathlib/complete_numeric_matrix.xcx")).unwrap();
        let inputs = cases.iter().map(|case| &case.input).collect::<Vec<_>>();
        fs::write(directory.join("cases.json"), serde_json::to_vec(&inputs).unwrap()).unwrap();
        let mut process = Process(Command::new(env!("CARGO_BIN_EXE_xcx"))
            .args(flags).arg(directory.join("matrix.xcx"))
            .current_dir(&directory).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn().unwrap());
        let mut stdout = process.0.stdout.take().unwrap();
        let mut stderr = process.0.stderr.take().unwrap();
        let out = thread::spawn(move || { let mut bytes = String::new(); stdout.read_to_string(&mut bytes).unwrap(); bytes });
        let err = thread::spawn(move || { let mut bytes = String::new(); stderr.read_to_string(&mut bytes).unwrap(); bytes });
        let deadline = Instant::now() + Duration::from_secs(60);
        let status = loop {
            if let Some(status) = process.0.try_wait().unwrap() { break status; }
            assert!(Instant::now() < deadline, "mathlib matrix exceeded its deadline: {flags:?}");
            thread::sleep(Duration::from_millis(5));
        };
        let stdout = out.join().unwrap();
        let stderr = err.join().unwrap();
        assert!(status.success(), "{flags:?}: {stdout}\n{stderr}");
        assert!(!stderr.contains("Falling back to the interpreter"), "{flags:?}: {stderr}");
        if !cases.iter().any(|case| matches!(case.expected, Expected::Error(_))) {
            assert!(stderr.is_empty(), "{flags:?}: {stderr}");
        }
        let lines = stdout.lines().collect::<Vec<_>>();
        assert_eq!(lines.len(), cases.len(), "{flags:?}: {stdout}\n{stderr}");
        for (case, line) in cases.iter().zip(lines) {
            match case.expected {
                Expected::Integer(reference) => assert_eq!(line.parse::<i64>().unwrap(), reference, "{flags:?}: {}", case.input),
                Expected::Error(message) => assert_eq!(line, format!("ERROR:{message}"), "{flags:?}: {}", case.input),
                Expected::Float(reference) => {
                    let actual = line.parse::<f64>().unwrap();
                    if reference.is_infinite() {
                        assert_eq!(actual, reference, "{flags:?}: {}", case.input);
                    } else {
                        assert!(actual.is_finite(), "{flags:?}: {}: {line}", case.input);
                        let tolerance = (reference.abs() * 3.0e-14).max(f64::from_bits(1));
                        assert!((actual - reference).abs() <= tolerance, "{flags:?}: {}: actual={actual:.17e}, expected={reference:.17e}", case.input);
                        if reference == 0.0 {
                            assert_eq!(actual, 0.0, "{flags:?}: {}", case.input);
                            assert_eq!(actual.is_sign_negative(), reference.is_sign_negative(), "{flags:?}: {}", case.input);
                        } else {
                            assert_ne!(actual, 0.0, "{flags:?}: {}", case.input);
                        }
                    }
                }
            }
        }
        directory.complete();
    }
}
