#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const MODES: &[&[&str]] = &[
    &[],
    &["--no-jit"],
    &["--no-inline", "--threshold=1"],
    &["--no-jit", "--no-inline"],
];

fn run(directory: &ArtifactDirectory, fixture: &str, flags: &[&str]) -> Output {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/runtime")
        .join(fixture);
    Command::new(env!("CARGO_BIN_EXE_xcx"))
        .args(flags)
        .arg(source)
        .current_dir(directory)
        .output()
        .expect("run the store.read fixture")
}

fn assert_uncaught_error(output: &Output, position: &str, flags: &[&str]) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{flags:?}: {output:?}");
    assert!(stderr.lines().any(|line| {
        line.starts_with("store.read failed for 'input.bin': ") && line.ends_with(position)
    }), "{flags:?}: {stderr}");
}

#[test]
fn unreadable_files_abort_the_script_with_a_source_position() {
    let directory = ArtifactDirectory::new("store_read_unreadable");
    for flags in MODES {
        let output = run(&directory, "store_read_file.xcx", flags);
        assert_uncaught_error(&output, "[line: 1, col: 15]", flags);
        assert!(output.stdout.is_empty(), "{flags:?}: {output:?}");
    }

    fs::create_dir(directory.join("input.bin")).expect("create an unreadable directory entry");
    for flags in MODES {
        let output = run(&directory, "store_read_file.xcx", flags);
        assert_uncaught_error(&output, "[line: 1, col: 15]", flags);
        assert!(output.stdout.is_empty(), "{flags:?}: {output:?}");
    }
    directory.complete();
}

#[test]
fn read_failure_in_a_function_runs_the_enclosing_fiber_cleanup() {
    let directory = ArtifactDirectory::new("store_read_fatal_cleanup");
    for flags in MODES {
        let output = run(&directory, "store_read_fatal_cleanup.xcx", flags);
        assert!(output.status.success(), "{flags:?}: {output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("store.read failed for 'input.bin': ") && stderr.contains("[line: 2, col: 12]"), "{stderr}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let lines: Vec<_> = stdout.lines().collect();
        assert_eq!(lines.len(), 2, "{flags:?}: {output:?}");
        assert!(lines[0].starts_with("Cleanup: store.read failed for 'input.bin': "), "{flags:?}: {output:?}");
        assert_eq!(lines[1], "Recovery complete");
    }
    directory.complete();
}

#[test]
fn a_successful_read_preserves_binary_file_contents() {
    let directory = ArtifactDirectory::new("store_read_binary");
    fs::write(directory.join("input.bin"), [0x89, b'P', b'N', b'G', 0, 0xff, 0xfe])
        .expect("write the binary fixture");
    for flags in MODES {
        let output = run(&directory, "store_read_file.xcx", flags);
        assert!(output.status.success() && output.stderr.is_empty(), "{flags:?}: {output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim_end(), "iVBORwD//g==", "{flags:?}");
    }
    directory.complete();
}
