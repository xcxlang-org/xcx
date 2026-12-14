use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub mod common;
use common::artifacts::ArtifactDirectory;

const MODES: &[&[&str]] = &[
    &[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"],
];

fn run(fixture: &str, flags: &[&str], check: bool) -> (bool, String, ArtifactDirectory) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let directory = ArtifactDirectory::new("database_language_contracts");
    let mut command = Command::new(env!("CARGO_BIN_EXE_xcx"));
    command.args(flags).arg(root.join("tests/fixtures").join(fixture));
    if check { command.arg("--check"); }
    let mut child = command.current_dir(&directory)
        .stdout(Stdio::from(std::fs::File::create(directory.join("stdout.log")).unwrap()))
        .stderr(Stdio::from(std::fs::File::create(directory.join("stderr.log")).unwrap()))
        .spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() { break status; }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("fixture timed out: {fixture} {flags:?}");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let stdout = std::fs::read_to_string(directory.join("stdout.log")).unwrap();
    let stderr = std::fs::read_to_string(directory.join("stderr.log")).unwrap();
    (status.success(), format!("{stdout}\n{stderr}"), directory)
}

fn field<'a>(output: &'a str, prefix: &str) -> &'a str {
    output.lines().find_map(|line| line.strip_prefix(prefix))
        .unwrap_or_else(|| panic!("missing {prefix}: {output}"))
}

#[test]
fn database_yield_is_rejected_in_every_function_expression_position() {
    for flags in MODES {
        let (ok, output, directory) = run("diagnostics/function_yield_database_forms.xcx", flags, true);
        assert!(!ok, "function yield was accepted: {output}");
        assert_eq!(output.matches("[S208]").count(), 4, "{flags:?}: {output}");
        directory.complete();
    }
}

#[test]
fn sql_parameter_collections_work_in_queries_writes_and_array_json_fibers() {
    let expected = serde_json::json!({"id":7,"label":"O'Reilly","empty":null,"enabled":0,"ratio":1.25});
    for flags in MODES {
        let (ok, output, directory) = run("runtime/sql_parameter_collections.xcx", flags, false);
        assert!(ok, "{flags:?}: {output}");
        for prefix in ["JSON=", "NATIVE="] {
            let actual: serde_json::Value = serde_json::from_str(field(&output, prefix)).unwrap();
            assert_eq!(actual, expected, "{flags:?}: {output}");
        }
        let fibers: Vec<_> = output.lines().filter_map(|line| line.strip_prefix("FIBER=")).collect();
        assert_eq!(fibers.len(), 2, "{output}");
        for fiber in fibers {
            assert_eq!(serde_json::from_str::<serde_json::Value>(fiber).unwrap(), expected);
        }
        assert_eq!(field(&output, "TYPED="), "7:O'Reilly");
        directory.complete();
    }
}

#[test]
fn empty_sql_parameter_lists_consume_their_closing_bracket() {
    for flags in MODES {
        let (ok, output, directory) = run("runtime/sql_empty_parameter_lists.xcx", flags, false);
        assert!(ok, "{flags:?}: {output}");
        for (prefix, expected) in [("BEFORE=", "1"), ("AFTER=", "0"),
            ("INTEGER_SIZE=", "0"), ("BOOLEAN_SIZE=", "0"), ("ARGUMENT=", "7")] {
            assert_eq!(field(&output, prefix), expected, "{output}");
        }
        directory.complete();
    }
}

#[test]
fn json_query_results_can_replace_global_local_and_contextual_name_variables() {
    for flags in MODES {
        let (ok, output, directory) = run("runtime/json_query_reassignment.xcx", flags, false);
        assert!(ok, "{flags:?}: {output}");
        for (prefix, expected) in [("GLOBAL=",2), ("ORIGINAL=",1), ("DATA=",3), ("HOT=",61), ("LOCAL=",5)] {
            assert_eq!(serde_json::from_str::<serde_json::Value>(field(&output, prefix)).unwrap(),
                serde_json::json!({"value":expected}), "{output}");
        }
        directory.complete();
    }
}

#[test]
fn unannotated_map_results_infer_both_types_in_cold_and_hot_calls() {
    for flags in MODES {
        let (ok, output, directory) = run("runtime/map_result_inference.xcx", flags, false);
        assert!(ok, "{flags:?}: {output}");
        for prefix in ["HEADER=", "COPY=", "HOT="] {
            assert_eq!(field(&output, prefix), "application/json", "{output}");
        }
        assert_eq!(field(&output, "INDEXED="), "seven");
        directory.complete();
    }
}

#[test]
fn invalid_dynamic_parameter_lists_raise_recoverable_errors() {
    for flags in MODES {
        let (ok, output, directory) = run("runtime/sql_parameter_error_recovery.xcx", flags, false);
        assert!(ok, "{flags:?}: {output}");
        for prefix in ["OBJECT=", "NESTED=", "WRITE="] {
            assert!(field(&output, prefix).starts_with("R403:"), "{output}");
        }
        assert!(!output.contains("UNREACHABLE"), "{output}");
        assert_eq!(field(&output, "REUSED="), "7");
        directory.complete();
    }
}

#[test]
fn constants_explicit_map_types_and_scalar_parameter_rejections_remain_enforced() {
    for (fixture, diagnostic) in [
        ("json_query_constant_assignment.xcx", "[S105]"),
        ("map_explicit_result_mismatch.xcx", "[S103]"),
        ("sql_scalar_parameter_list.xcx", "[S103]"),
    ] {
        let (ok, output, directory) = run(&format!("diagnostics/{fixture}"), &[], true);
        assert!(!ok && output.contains(diagnostic), "{fixture}: {output}");
        directory.complete();
    }
}
