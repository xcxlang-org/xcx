#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::fs;
use std::path::Path;
use std::process::Command;

#[test]
fn store_write_creates_parent_directories_and_overwrites_binary_contents() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/runtime/store_write_parent_directories.xcx");
    for flags in [
        &[][..],
        &["--no-jit"],
        &["--no-inline", "--threshold=1"],
        &["--no-jit", "--no-inline"],
    ] {
        let directory = ArtifactDirectory::new("store_write_parents");
        fs::write(directory.join("blocked"), b"parent is a file").unwrap();

        let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .args(flags)
            .arg(&source)
            .current_dir(&directory)
            .output()
            .expect("run the store.write fixture");

        assert!(output.status.success() && output.stderr.is_empty(), "{flags:?}: {output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(stdout.lines().eq(["true", "true", "true", "false", "true"]), "{flags:?}: {stdout}");
        assert_eq!(fs::read(directory.join("nested/top/record.bin")).unwrap(), b"original");
        assert_eq!(fs::read(directory.join("nested/function/record.bin")).unwrap(), b"\x89PNG\0\xff\xfe");
        assert_eq!(fs::read(directory.join("blocked")).unwrap(), b"parent is a file");
        assert_eq!(fs::read(directory.join("local.txt")).unwrap(), b"local");
        directory.complete();
    }
}
