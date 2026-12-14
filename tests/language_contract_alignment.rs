#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::path::Path;
use std::process::{Command, Output};

const MODES: &[&[&str]] = &[
    &["--threshold=1"], &["--no-jit"],
    &["--threshold=1", "--no-inline"], &["--no-jit", "--no-inline"],
];

fn fixture(directory: &ArtifactDirectory, name: &str, flags: &[&str], scenario: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xcx"))
        .args(flags)
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/runtime").join(name))
        .env("XCX_CONTRACT_SCENARIO", scenario)
        .current_dir(directory)
        .output().expect("run contract fixture")
}

#[test]
fn operational_failures_recover_without_executing_failed_callers() {
    let directory = ArtifactDirectory::new("recoverable_operation_contracts");
    for flags in MODES {
        for scenario in ["json", "file", "pop-int", "pop-bool", "pop-string", "pop-float", "pop-json",
            "choice-array", "choice-bool", "choice-set", "sql"] {
            let output = fixture(&directory, "recoverable_operation_contracts.xcx", flags, scenario);
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success(), "{flags:?} {scenario}: {output:?}");
            assert!(stdout.starts_with("RECOVERED="), "{flags:?} {scenario}: {output:?}");
            assert!(stdout.trim_end().ends_with("CONTINUED"), "{output:?}");
            assert!(!stdout.contains("UNEXPECTED"), "{output:?}");
        }
    }
    directory.complete();
}

#[test]
fn script_level_write_failure_aborts_and_rolls_back() {
    let directory = ArtifactDirectory::new("sql_script_write_failure");
    for flags in MODES {
        let output = fixture(&directory, "sql_script_write_failure.xcx", flags, "");
        assert_eq!(output.status.code(), Some(1), "{flags:?}: {output:?}");
        assert!(!String::from_utf8_lossy(&output.stdout).contains("UNEXPECTED"), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("R403"), "{output:?}");
        let connection = rusqlite::Connection::open(directory.join("script-write.db")).unwrap();
        let count: i64 = connection.query_row("SELECT COUNT(*) FROM entries", [], |row| row.get(0)).unwrap();
        assert_eq!(count, 0, "{flags:?}: failed transaction was not rolled back");
    }
    directory.complete();
}

#[test]
fn iteration_excludes_completion_without_losing_yielded_values() {
    let directory = ArtifactDirectory::new("fiber_iteration_completion");
    for flags in MODES {
        let output = fixture(&directory, "fiber_iteration_completion.xcx", flags, "");
        assert!(output.status.success(), "{flags:?}: {output:?}");
        let stdout = String::from_utf8_lossy(&output.stdout).replace('\r', "");
        assert_eq!(stdout.trim_end(), "[0,7]\ntrue\n0\n[0,7]\n0\n7\n7\ntrue\ntrue\nfalse\nfalse", "{flags:?}");
    }
    directory.complete();
}

#[test]
fn numeric_patterns_use_exact_mixed_numeric_equality() {
    let directory = ArtifactDirectory::new("match_numeric_patterns");
    for flags in MODES {
        let output = fixture(&directory, "match_numeric_patterns.xcx", flags, "");
        assert!(output.status.success(), "{flags:?}: {output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout).replace('\r', "").trim_end(),
            "exact\nmatched\nmatched\nother", "{flags:?}");
    }
    directory.complete();
}

#[test]
fn computed_fatal_codes_are_validated_before_the_os_boundary() {
    let directory = ArtifactDirectory::new("portable_halt_codes");
    let source = directory.join("fatal_code.xcx");
    std::fs::write(&source, "i: supplied = env.get(\"XCX_EXIT_CODE\").toInt();\nhalt.fatal @code supplied >! \"requested halt\";\n")
        .expect("write fatal-code program");
    for flags in MODES {
        for code in [i64::MIN, -1, 0, 1, 255, 256, 300, 2147483648, 4294967309, i64::MAX] {
            let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
                .args(*flags).arg(&source).current_dir(&directory)
                .env("XCX_EXIT_CODE", code.to_string()).output().expect("run fatal code");
            let valid = (1..=255).contains(&code);
            assert_eq!(output.status.code(), Some(if valid { code as i32 } else { 1 }), "{flags:?} {code}: {output:?}");
            assert_eq!(String::from_utf8_lossy(&output.stderr).contains("Invalid halt exit code"), !valid, "{output:?}");
        }
    }
    directory.complete();
}

#[test]
fn nonexhaustive_match_initializers_fail_but_statement_matches_remain_valid() {
    let directory = ArtifactDirectory::new("match_definite_values");
    let source = directory.join("match_value.xcx");
    for (ty, value) in [("s", "\"one\""), ("i", "1"), ("f", "1.5"), ("b", "true")] {
      for prefix in ["", "const "] {
        for guarded in [false, true] {
            let tail = if guarded { format!("when fallback if (fallback > 0) {value};") } else { String::new() };
            std::fs::write(&source, format!("{prefix}{ty}: label = match 7\nwhen 1 {value};\n{tail}\nend\n")).unwrap();
            let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
                .arg(&source).current_dir(&directory).output().unwrap();
            assert!(!output.status.success(), "{output:?}");
            let diagnostic = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
            assert!(diagnostic.contains("S113"), "{diagnostic}");
        }
      }
    }
    std::fs::write(&source, "match 7\nwhen 1 >! \"unexpected\";\nend\n>! \"continued\";\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
        .arg(&source).current_dir(&directory).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim_end(), "continued");
    directory.complete();
}
