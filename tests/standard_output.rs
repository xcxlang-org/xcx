#[path = "common/artifacts.rs"]
mod artifacts;

use std::path::Path;
use std::process::Command;

use artifacts::ArtifactDirectory;

#[test]
fn executable_name_and_environment_do_not_suppress_output() {
    let artifacts = ArtifactDirectory::new("standard_output");
    let executable = Path::new(env!("CARGO_BIN_EXE_xcx"));
    let renamed = artifacts.join(format!("xcx-test-runner{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(executable, &renamed).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/runtime/standard_output.xcx");

    for (binary, harness_environment) in [(executable, true), (renamed.as_path(), false)] {
        let mut command = Command::new(binary);
        command.arg(&fixture).env_remove("XCX_IN_TEST_HARNESS");
        if harness_environment {
            command.env("XCX_IN_TEST_HARNESS", "1");
        }
        let output = command.output().unwrap();
        assert!(output.status.success(), "{binary:?}: {output:?}");
        assert_eq!(output.stdout, b"runtime output\n", "{binary:?}");
    }

    artifacts.complete();
}
