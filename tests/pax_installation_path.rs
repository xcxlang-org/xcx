#![cfg(target_os = "linux")]

#[path = "common/artifacts.rs"]
mod artifacts;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Command;

use artifacts::ArtifactDirectory;
use walkdir::WalkDir;

#[test]
fn installed_pax_reports_the_version_through_path_and_by_absolute_path() {
    let artifacts = ArtifactDirectory::new("pax_installation_path");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("lib");
    let installation = artifacts.join("installation");
    let executable = installation.join("bin/xcx");
    fs::create_dir_all(executable.parent().unwrap()).unwrap();
    fs::copy(env!("CARGO_BIN_EXE_xcx"), &executable).unwrap();
    let pax_source = source.join("pax/src");
    for entry in WalkDir::new(&pax_source) {
        let entry = entry.unwrap();
        let destination = installation.join("lib/pax/src").join(entry.path().strip_prefix(&pax_source).unwrap());
        if entry.file_type().is_dir() {
            fs::create_dir_all(&destination).unwrap();
        } else {
            fs::copy(entry.path(), &destination).unwrap();
        }
    }
    fs::copy(source.join("VERSION"), installation.join("lib/VERSION")).unwrap();

    let user_bin = artifacts.join("user-bin");
    let project = artifacts.join("project");
    fs::create_dir(&user_bin).unwrap();
    fs::create_dir(&project).unwrap();
    symlink(&executable, user_bin.join("xcx")).unwrap();

    let expected = format!("PAX Package Manager v{}", include_str!("../lib/VERSION").trim());
    for command in [Path::new("xcx"), executable.as_path()] {
        let output = Command::new(command).args(["pax", "--help"])
            .env("PATH", &user_bin)
            .current_dir(&project)
            .output()
            .unwrap();
        assert!(output.status.success(), "{command:?}: {output:?}");
        assert!(output.stderr.is_empty(), "{command:?}: {output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(stdout.lines().next(), Some(expected.as_str()), "{command:?}");
        assert!(stdout.contains("Usage: xcx pax <command> [args]"), "{command:?}");
    }

    artifacts.complete();
}
