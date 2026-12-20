use std::path::PathBuf;

pub mod common;

fn fixture(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(path)
}

#[test]
fn map_iteration_preserves_declared_key_types() {
    let program = fixture("runtime/map_iteration_key_types.xcx");
    for flags in [
        &["--threshold=1"][..],
        &["--threshold=1", "--no-inline"],
        &["--no-jit"],
        &["--no-jit", "--no-inline"],
    ] {
        let run = common::run_file(&program, flags);
        assert!(run.ok(), "{flags:?}: {}\n{}", run.stdout, run.stderr);
        assert!(run.stderr.is_empty(), "{flags:?}: {}", run.stderr);
        let output = common::normalize(&run.stdout);
        assert_eq!(output.lines().collect::<Vec<_>>(), ["on", "name", "102", "102"], "{flags:?}");
    }
}

#[test]
fn integer_map_keys_cannot_be_assigned_to_strings() {
    let program = fixture("diagnostics/map_iteration_incompatible_key_type.xcx");
    let run = common::run_file(&program, &["--check"]);
    let diagnostic = format!("{}\n{}", run.stdout, run.stderr);
    assert_eq!(run.code, Some(1), "{diagnostic}");
    assert_eq!(diagnostic.matches("[S103] Type mismatch: expected str, got int").count(), 1, "{diagnostic}");
}
