#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use zip::ZipArchive;

const EXECUTION_MODES: &[&[&str]] = &[
    &[],
    &["--no-inline"],
    &["--no-jit"],
    &["--no-jit", "--no-inline"],
];

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/runtime/store_zip_files.xcx")
}

fn zip_files(root: &Path, flags: &[&str], target: &str, paths: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xcx"))
        .args(flags)
        .arg("--threshold=1")
        .arg(fixture())
        .arg(target)
        .args(paths)
        .current_dir(root)
        .output()
        .unwrap()
}

fn diagnostics(output: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn assert_result(output: &Output, expected: bool) {
    assert!(output.status.success(), "{}", diagnostics(output));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), expected.to_string());
    assert!(!diagnostics(output).contains("Falling back to the interpreter"));
}

fn assert_invalid_path(output: &Output) {
    assert_eq!(output.status.code(), Some(1), "{}", diagnostics(output));
    assert!(diagnostics(output).contains("Security violation - invalid path in store.zipFiles"));
    assert!(!String::from_utf8_lossy(&output.stdout).lines().any(|line| matches!(line, "true" | "false")));
    assert!(!diagnostics(output).contains("Falling back to the interpreter"));
}

fn assert_no_staging(directory: &Path) {
    assert!(fs::read_dir(directory).unwrap().all(|entry| {
        !entry.unwrap().file_name().to_string_lossy().starts_with(".xcx-zip-")
    }));
}

#[test]
fn archives_only_selected_files_and_preserves_binary_payloads_in_every_mode() {
    let payload: Vec<u8> = (0..=255).cycle().take(16384).collect();
    for flags in EXECUTION_MODES {
        let root = ArtifactDirectory::new("store_zip_files_content");
        fs::create_dir(root.join("src")).unwrap();
        fs::create_dir(root.join("dist")).unwrap();
        fs::write(root.join("project.toml"), b"[package]\nname = \"example\"\n").unwrap();
        fs::write(root.join("src/payload.bin"), &payload).unwrap();
        fs::write(root.join("excluded.txt"), b"excluded").unwrap();

        let output = zip_files(&root, flags, "dist/release.zip", &["project.toml", "src/payload.bin"]);
        assert_result(&output, true);
        let mut zip = ZipArchive::new(File::open(root.join("dist/release.zip")).unwrap()).unwrap();
        assert_eq!(zip.file_names().collect::<Vec<_>>(), ["project.toml", "src/payload.bin"]);
        let mut contents = Vec::new();
        zip.by_name("src/payload.bin").unwrap().read_to_end(&mut contents).unwrap();
        assert_eq!(contents, payload);
        assert_no_staging(&root.join("dist"));
        drop(zip);
        root.complete();
    }
}

#[test]
fn unsuccessful_archives_preserve_the_target_and_clean_up_staging() {
    let root = ArtifactDirectory::new("store_zip_files_failure");
    fs::write(root.join("payload.bin"), b"payload").unwrap();
    fs::write(root.join("existing.zip"), b"existing").unwrap();
    fs::create_dir(root.join("directory")).unwrap();

    for flags in EXECUTION_MODES {
        assert_result(&zip_files(&root, flags, "existing.zip", &["payload.bin"]), false);
        assert_eq!(fs::read(root.join("existing.zip")).unwrap(), b"existing");
        for paths in [
            &[][..],
            &["payload.bin", "missing.bin"][..],
            &["payload.bin", "directory"][..],
            &["payload.bin", "payload.bin"][..],
            &["payload.bin", "PAYLOAD.BIN"][..],
            &["payload.bin", "absent.zip"][..],
        ] {
            assert_result(&zip_files(&root, flags, "absent.zip", paths), false);
            assert!(!root.join("absent.zip").exists());
            assert_no_staging(&root);
        }
    }
    root.complete();
}

#[cfg(unix)]
fn create_directory_alias(alias: &Path, directory: &Path) {
    std::os::unix::fs::symlink(directory, alias).unwrap();
}

#[cfg(windows)]
fn create_directory_alias(alias: &Path, directory: &Path) {
    let output = Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/j"])
        .arg(alias.components().collect::<PathBuf>())
        .arg(directory.components().collect::<PathBuf>())
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", diagnostics(&output));
}

#[cfg(any(unix, windows))]
#[test]
fn rejects_invalid_paths_and_links_on_both_sides_of_the_archive() {
    let root = ArtifactDirectory::new("store_zip_files_paths");
    fs::create_dir(root.join("real")).unwrap();
    fs::write(root.join("real/data.bin"), b"sample").unwrap();
    create_directory_alias(&root.join("alias"), &root.join("real"));
    #[cfg(unix)]
    std::os::unix::fs::symlink("real/data.bin", root.join("linked.bin")).unwrap();

    for flags in EXECUTION_MODES {
        for input in ["../data.bin", "/data.bin", "real\\data.bin", "real/./data.bin", "NUL.bin", "alias/data.bin"] {
            assert_invalid_path(&zip_files(&root, flags, "release.zip", &["real/data.bin", input]));
            assert!(!root.join("release.zip").exists());
            assert_no_staging(&root);
        }
        #[cfg(unix)]
        assert_invalid_path(&zip_files(&root, flags, "release.zip", &["linked.bin"]));
        assert_invalid_path(&zip_files(&root, flags, "alias/release.zip", &["real/data.bin"]));
        assert!(!root.join("real/release.zip").exists());
        assert_no_staging(&root.join("real"));
    }
    root.complete();
}

#[test]
fn requires_an_array_of_strings_and_a_string_target() {
    let root = ArtifactDirectory::new("store_zip_files_types");
    let script = root.join("invalid.xcx");
    for (source, message) in [
        ("store.zipFiles(\"input.txt\", \"output.zip\");", "[S103]"),
        ("array:i: numbers {1}\nstore.zipFiles(numbers, \"output.zip\");", "[S103]"),
        ("array:s: selected {\"input.txt\"}\nstore.zipFiles(selected, 1);", "[S103]"),
        ("array:s: selected {\"input.txt\"}\nstore.zipFiles(selected);", "[S111]"),
        ("array:s: selected {\"input.txt\"}\nstore.zipFiles(selected, \"output.zip\", 1);", "[S111]"),
        ("array:s: selected {\"input.txt\"}\nstore.zipFiles(paths = selected, \"output.zip\");", "[S101]"),
    ] {
        fs::write(&script, source).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_xcx")).arg(&script).current_dir(&*root).output().unwrap();
        assert!(!output.status.success(), "{}", diagnostics(&output));
        assert!(diagnostics(&output).contains(message), "{}", diagnostics(&output));
    }
    assert!(!root.join("output.zip").exists());
    root.complete();
}
