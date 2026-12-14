use std::path::PathBuf;

pub mod common;

#[test]
fn documented_table_count_aliases_agree_in_every_execution_mode() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/runtime/table_count_aliases.xcx");
    for flags in [&[][..], &["--no-jit"][..], &["--no-inline"][..], &["--no-jit", "--no-inline"][..]] {
        let result = common::run_file(&fixture, flags);
        assert_eq!(result.code, Some(0), "{flags:?}: {}\n{}", result.stdout, result.stderr);
        assert_eq!(common::normalize(&result.stdout).replace('\r', ""), "2\n2\n2\n", "{flags:?}");
        assert!(result.stderr.is_empty(), "{flags:?}: {}", result.stderr);
    }
}
