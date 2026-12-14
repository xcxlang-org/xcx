#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Cursor, Read};
use std::path::Path;
use std::process::{Command, Output};
use zip::ZipArchive;

const SAMPLE_ARCHIVE: &str = "pax-example-1.2.3.zip";
const EXECUTION_MODES: &[&[&str]] = &[
    &[],
    &["--no-inline"],
    &["--no-jit"],
    &["--no-jit", "--no-inline"],
];

fn pax(directory: &Path, flags: &[&str], arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xcx"))
        .args(flags)
        .args(["--threshold=1", "pax"])
        .args(arguments)
        .current_dir(directory)
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn assert_exit(output: &Output, code: i32) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(code), "{}\n{stderr}", stdout(output));
    assert!(!stderr.contains("Falling back to the interpreter"), "{stderr}");
}

fn assert_archive(directory: &Path, output: &Output, name: &str, entries: &[(&str, &[u8])]) {
    assert_exit(output, 0);
    let bytes = fs::read(directory.join(name)).unwrap();
    let receipt = stdout(output);
    assert!(receipt.contains(&format!("Created {name}")), "{receipt}");
    assert!(receipt.lines().any(|line| line == format!("Size: {} bytes", bytes.len())), "{receipt}");
    assert!(receipt.lines().any(|line| line == format!("SHA-256: {:x}", Sha256::digest(&bytes))), "{receipt}");

    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    assert_eq!(archive.file_names().collect::<Vec<_>>(), entries.iter().map(|(name, _)| *name).collect::<Vec<_>>());
    for (name, expected) in entries {
        let mut contents = Vec::new();
        archive.by_name(name).unwrap().read_to_end(&mut contents).unwrap();
        assert_eq!(&contents, expected, "{name}");
    }
}

fn write_sample(directory: &Path, fields: &str) -> String {
    let manifest = format!("[package]\nname = \"example\"\nversion = \"1.2.3\"\n{fields}\n");
    fs::write(directory.join("project.toml"), &manifest).unwrap();
    manifest
}

#[test]
fn packs_mathlib_and_prints_a_receipt_in_each_execution_mode() {
    let library = Path::new(env!("CARGO_MANIFEST_DIR")).join("lib/mathlib");
    let manifest = fs::read(library.join("project.toml")).unwrap();
    let source = fs::read(library.join("src/math.xcx")).unwrap();
    let reduction = fs::read(library.join("src/internal/trigonometry.xcx")).unwrap();
    let readme = fs::read(library.join("README.md")).unwrap();
    for flags in EXECUTION_MODES {
        let directory = ArtifactDirectory::new("pax_pack_mathlib");
        fs::create_dir_all(directory.join("src/internal")).unwrap();
        fs::write(directory.join("project.toml"), &manifest).unwrap();
        fs::write(directory.join("src/math.xcx"), &source).unwrap();
        fs::write(directory.join("src/internal/trigonometry.xcx"), &reduction).unwrap();
        fs::write(directory.join("README.md"), &readme).unwrap();
        fs::write(directory.join("unlisted.txt"), b"not selected").unwrap();
        let output = pax(&directory, flags, &["pack"]);
        assert_archive(
            &directory,
            &output,
            "pax-mathlib-5.0.0.zip",
            &[("project.toml", &manifest), ("src/math.xcx", &source),
              ("src/internal/trigonometry.xcx", &reduction), ("README.md", &readme)],
        );
        let extracted = directory.join("unpacked");
        let archive = fs::File::open(directory.join("pax-mathlib-5.0.0.zip")).unwrap();
        ZipArchive::new(archive).unwrap().extract(&extracted).unwrap();
        fs::write(extracted.join("smoke.xcx"), include_str!("fixtures/mathlib/release_smoke.xcx")).unwrap();
        let loaded = Command::new(env!("CARGO_BIN_EXE_xcx"))
            .args(*flags).arg("--threshold=1").arg(extracted.join("smoke.xcx"))
            .current_dir(&extracted).output().unwrap();
        assert_exit(&loaded, 0);
        assert_eq!(stdout(&loaded).trim(), "MATHLIB_RELEASE_OK");
        assert!(loaded.stderr.is_empty(), "{}", String::from_utf8_lossy(&loaded.stderr));
        directory.complete();
    }
}

#[test]
fn preserves_binary_package_bytes_and_preserves_a_previous_archive() {
    let directory = ArtifactDirectory::new("pax_pack_binary");
    let manifest = write_sample(&directory, "files = [\"payload.bin\"]");
    let payload: Vec<u8> = (0..=255).cycle().take(4096).collect();
    fs::write(directory.join("payload.bin"), &payload).unwrap();

    let output = pax(&directory, &[], &["pack"]);
    assert_archive(&directory, &output, SAMPLE_ARCHIVE, &[("project.toml", manifest.as_bytes()), ("payload.bin", &payload)]);
    let previous = fs::read(directory.join(SAMPLE_ARCHIVE)).unwrap();
    fs::write(directory.join("payload.bin"), b"changed").unwrap();
    let output = pax(&directory, &[], &["pack"]);
    assert_exit(&output, 1);
    assert!(stdout(&output).contains("Archive already exists"));
    assert_eq!(fs::read(directory.join(SAMPLE_ARCHIVE)).unwrap(), previous);
    directory.complete();
}

#[test]
fn rejects_invalid_manifests_and_missing_files_without_creating_an_archive() {
    let directory = ArtifactDirectory::new("pax_pack_invalid_selection");
    for (fields, code, message) in [
        ("", 2, "files is required"),
        ("files = []", 2, "must contain at least one path"),
        ("files = [\"../outside\"]", 2, "Invalid package path"),
        ("files = [\".pax_token\"]", 2, "Invalid package path"),
        ("files = [\".ENV.local\"]", 2, "Invalid package path"),
        ("files = [\"project.pax\"]", 2, "Invalid package path"),
        ("files = [\"project.toml\"]", 2, "project.toml is added automatically"),
        ("files = [\"same\", \"same\"]", 2, "Duplicate package path"),
        ("main = \"src/app.xcx\"\nfiles = [\"other\"]", 2, "main must be listed"),
        ("main = \"project.toml\"\nfiles = [\"other\"]", 2, "main must be listed"),
        ("files = [\"missing.bin\"]", 1, "Could not create"),
    ] {
        write_sample(&directory, fields);
        let output = pax(&directory, &[], &["pack"]);
        assert_exit(&output, code);
        assert!(stdout(&output).contains(message), "{}\n{fields}", stdout(&output));
        assert!(!directory.join(SAMPLE_ARCHIVE).exists());
        assert!(fs::read_dir(&*directory).unwrap().all(|entry| {
            !entry.unwrap().file_name().to_string_lossy().starts_with(".xcx-zip-")
        }));
    }
    directory.complete();
}

#[test]
fn scaffolds_a_packable_project_and_rejects_the_legacy_entry_point() {
    let directory = ArtifactDirectory::new("pax_pack_project");
    fs::write(directory.join("project.pax"), b"legacy file").unwrap();
    let output = pax(&directory, &[], &["pack"]);
    assert_exit(&output, 6);
    assert!(stdout(&output).contains("project.toml not found"));
    let output = pax(&directory, &[], &["migrate"]);
    assert_exit(&output, 2);
    assert!(stdout(&output).contains("Unknown command 'migrate'"));
    let output = pax(&directory, &[], &["pack", "unexpected"]);
    assert_exit(&output, 2);
    assert!(stdout(&output).contains("Usage: xcx pax pack"));

    assert_exit(&pax(&directory, &[], &["new", "sample"]), 0);
    let project = directory.join("sample");
    let manifest = fs::read(project.join("project.toml")).unwrap();
    let source = fs::read(project.join("src/main.xcx")).unwrap();
    let output = pax(&project, &[], &["pack"]);
    assert_archive(&project, &output, "pax-sample-0.1.0.zip", &[("project.toml", &manifest), ("src/main.xcx", &source)]);
    directory.complete();
}
