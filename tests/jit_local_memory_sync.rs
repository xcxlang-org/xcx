#[path = "common/artifacts.rs"]
mod artifacts;

use std::path::Path;
use std::process::Command;

fn verify_fixture(name: &str, expected: &str) {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/runtime").join(name);
    for flags in [vec![], vec!["--no-inline"], vec!["--no-jit"], vec!["--no-jit", "--no-inline"]] {
        let directory = artifacts::ArtifactDirectory::new("jit_local_memory_sync");
        let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .arg("--threshold=1").args(&flags).arg(&fixture)
            .current_dir(&directory).output().unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap().replace('\r', "");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success(), "{name}, {flags:?}: {stdout}\n{stderr}");
        assert!(stderr.is_empty(), "{name}, {flags:?}: {stderr}");
        assert_eq!(stdout, expected, "{name}, {flags:?}");
        directory.complete();
    }
}

#[test]
fn branches_and_loop_backedges_preserve_local_values_for_memory_helpers() {
    verify_fixture("jit_branch_local_memory.xcx", "Branch-local values preserved.\n");
}

#[test]
fn pax_reads_multiline_manifest_arrays_in_both_execution_engines() {
    verify_fixture("jit_multiline_pax_manifest.xcx", "Multiline manifest preserved.\n");
}
