#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::fs::File;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const MODES: &[&[&str]] = &[&[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"]];

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Run {
    directory: ArtifactDirectory,
    code: i32,
    stdout: String,
    stderr: String,
}

fn run(source: &str, flags: &[&str]) -> Run {
    let directory = ArtifactDirectory::new("function_argument_evaluation");
    let input = directory.join("program.xcx");
    std::fs::write(&input, source).unwrap();
    let mut process = Process(Command::new(env!("CARGO_BIN_EXE_xcx")).args(flags).arg(input)
        .current_dir(&directory)
        .stdout(Stdio::from(File::create(directory.join("stdout.log")).unwrap()))
        .stderr(Stdio::from(File::create(directory.join("stderr.log")).unwrap()))
        .spawn().unwrap());
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = process.0.try_wait().unwrap() { break status; }
        assert!(Instant::now() < deadline, "argument evaluation timed out: {flags:?}");
        std::thread::sleep(Duration::from_millis(5));
    };
    Run {
        code: status.code().unwrap(),
        stdout: std::fs::read_to_string(directory.join("stdout.log")).unwrap().replace('\r', ""),
        stderr: std::fs::read_to_string(directory.join("stderr.log")).unwrap(),
        directory,
    }
}

fn assert_success(source: &str, expected: &str) {
    for flags in MODES {
        let result = run(source, flags);
        assert_eq!(result.code, 0, "{flags:?}: {}\n{}", result.stdout, result.stderr);
        assert_eq!(result.stdout, expected, "{flags:?}");
        assert!(result.stderr.is_empty(), "{flags:?}: {}", result.stderr);
        result.directory.complete();
    }
}

#[test]
fn an_ordinary_single_argument_is_evaluated_once_in_every_mode() {
    assert_success(include_str!("fixtures/runtime/function_argument_evaluation.xcx"), "7\n1\nCOMPLETE\n");
}

#[test]
fn nested_arguments_preserve_left_to_right_order_and_recursive_calls() {
    let source = r#"
s: trace = "";
func mark_argument(i: tag -> i) {
    trace = trace + s(tag);
    return tag;
}
func preserve_argument(i: candidate -> i) { return candidate; }
func add_arguments(i: left_arg, i: middle_arg, i: right_arg -> i) {
    return left_arg + middle_arg + right_arg;
}
func recursive_argument(i: depth -> i) {
    if (depth > 0) then
        return recursive_argument(depth - 1) + 1;
    end
    return 0;
}
func evaluate_arguments() {
    >! add_arguments(preserve_argument(mark_argument(1)), preserve_argument(mark_argument(2)), preserve_argument(mark_argument(3)));
    >! preserve_argument(preserve_argument(preserve_argument(mark_argument(4))));
    >! recursive_argument(mark_argument(5));
}
evaluate_arguments();
>! trace;
"#;
    assert_success(source, "6\n4\n5\n12345\n");
}

#[test]
fn builtin_casts_keep_their_result_types_and_evaluate_arguments_once() {
    let source = r#"
s: trace = "";
func float_argument(-> f) { trace = trace + "F"; return 4.8; }
func integer_argument(-> i) { trace = trace + "I"; return 7; }
func evaluate_casts(-> b) {
    i: value_i = i(float_argument());
    f: value_f = f(integer_argument());
    s: value_s = s(integer_argument());
    b: value_b = b(integer_argument());
    return value_i == 4 AND value_f == 7.0 AND value_s == "7" AND value_b;
}
>! evaluate_casts();
>! trace;
"#;
    assert_success(source, "true\nFIII\n");
}

#[test]
fn a_failing_argument_aborts_the_call_and_recovery_evaluates_the_next_argument_once() {
    let source = include_str!("fixtures/runtime/function_argument_recovery.xcx");
    for flags in MODES {
        let result = run(source, flags);
        assert_eq!(result.code, 0, "{flags:?}: {}\n{}", result.stdout, result.stderr);
        assert_eq!(result.stdout, "CAUGHT=argument_failed\n1\n7\n1\nCOMPLETE\n", "{flags:?}");
        assert_eq!(result.stderr.matches("argument_failed").count(), 1, "{flags:?}: {}", result.stderr);
        assert!(!result.stdout.contains("UNREACHABLE"));
        result.directory.complete();
    }
}

#[test]
fn nested_mail_configuration_arguments_are_evaluated_once() {
    assert_success(include_str!("fixtures/mail/declaration_argument_evaluation.xcx"), "mail\n1\nCOMPLETE\n");
}
