#[path = "common/artifacts.rs"]
mod artifacts;

use artifacts::ArtifactDirectory;
use std::path::Path;
use std::process::Command;

const SOURCE: &str = include_str!("fixtures/runtime/inline_register_capacity.xcx");

fn run(source: &Path, flags: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_xcx"))
        .current_dir(source.parent().unwrap())
        .arg(source)
        .args(flags)
        .output()
        .unwrap();
    assert!(output.status.success(), "{flags:?}: {output:?}");
    assert!(output.stderr.is_empty(), "{flags:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().replace('\r', "")
}

fn ordinary_calls(dump: &str, function: &str) -> usize {
    let (_, chunk) = dump.split_once(&format!("({function}) ===")).unwrap();
    chunk.split("=== BYTECODE DUMP").next().unwrap().lines()
        .filter(|line| line.contains(": Call {"))
        .count()
}

#[test]
fn inlining_respects_frame_capacity_and_preserves_call_results() {
    let directory = ArtifactDirectory::new("hir_inline_register_capacity");
    let source = directory.join("main.xcx");
    std::fs::write(&source, SOURCE).unwrap();

    let modes: &[&[&str]] = &[
        &[],
        &["--no-inline"],
        &["--no-jit"],
        &["--threshold=1"],
    ];
    for flags in modes {
        assert_eq!(run(&source, flags), "16\n16\n61\n", "{flags:?}");
    }

    let inlined = run(&source, &["--bytecode"]);
    assert!((1..16).contains(&ordinary_calls(&inlined, "sum_calls")));
    assert_eq!(ordinary_calls(&inlined, "sum_with_scratch"), 1);

    let ordinary = run(&source, &["--no-inline", "--bytecode"]);
    assert_eq!(ordinary_calls(&ordinary, "sum_calls"), 16);
    assert_eq!(ordinary_calls(&ordinary, "sum_with_scratch"), 2);
    directory.complete();
}
