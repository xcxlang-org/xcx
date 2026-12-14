#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::path::Path;
use std::process::Command;

fn pax_output(directory: &Path, arguments: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
        .arg("pax")
        .args(arguments)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn help_flags_and_redirected_pax_show_the_command_list() {
    let directory = ArtifactDirectory::new("pax_command_help");
    let without_terminal = pax_output(&directory, &[]);
    assert!(without_terminal.contains("Usage: xcx pax <command> [args]"));
    assert!(without_terminal.contains("Build a release ZIP from project.toml"));
    assert!(without_terminal.contains("Register a GitHub release ZIP"));
    for flag in ["-h", "--help"] {
        assert_eq!(pax_output(&directory, &[flag]), without_terminal);
    }
    directory.complete();
}
