#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::path::Path;
use std::process::Command;

fn run_progress_fixture(directory: &Path, arguments: &[&str]) -> String {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/runtime/pax_install_progress.xcx");
    let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
        .arg(fixture)
        .args(arguments)
        .current_dir(directory)
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("PAX manifest and ZIP checks passed"));
    stdout
}

#[test]
fn progress_reports_files_written_and_can_be_disabled() {
    let directory = ArtifactDirectory::new("pax_install_progress");
    let animated = run_progress_fixture(&directory, &["animate"]);
    let installs: Vec<_> = animated.split("Installed fixture in ").collect();
    assert_eq!(installs.len(), 3, "{animated}");
    for step in ["33%  1/3 files", "66%  2/3 files", "100%  3/3 files"] {
        assert!(installs[0].contains(step), "{animated}");
    }
    for step in [
        "25%  1/4 files",
        "50%  2/4 files",
        "75%  3/4 files",
        "100%  4/4 files",
    ] {
        assert!(installs[1].contains(step), "{animated}");
    }

    let plain = run_progress_fixture(&directory, &[]);
    assert!(!plain.contains("100%"), "{plain}");
    assert_eq!(plain.matches("Installed fixture in ").count(), 2);
    directory.complete();
}
