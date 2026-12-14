use std::path::PathBuf;

pub mod common;

#[test]
fn aliases_count_current_rows_in_empty_filtered_mutated_and_hot_table_calls() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/runtime/table_count_alias_contracts.xcx");
    let expected = concat!(
        "EMPTY=0/0/0\nCOLD=2/2/2\nHOT=1/1/1\n",
        "GROWN=3/3/3\nDELETED=2/2/2\nFILTERED=1/1/1\n",
    );
    for flags in [&[][..], &["--no-jit"][..], &["--no-inline"][..], &["--no-jit", "--no-inline"][..]] {
        let result = common::run_file(&fixture, flags);
        assert_eq!(result.code, Some(0), "{flags:?}: {}\n{}", result.stdout, result.stderr);
        assert_eq!(common::normalize(&result.stdout).replace('\r', ""), expected, "{flags:?}");
        assert!(result.stderr.is_empty(), "{flags:?}: {}", result.stderr);
    }
}

#[test]
fn strings_do_not_gain_the_table_size_alias() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/diagnostics/string_size_remains_invalid.xcx");
    for flags in [&["--check"][..], &["--no-jit", "--check"][..], &["--no-inline", "--check"][..], &["--no-jit", "--no-inline", "--check"][..]] {
        let result = common::run_file(&fixture, flags);
        assert_eq!(result.code, Some(1), "{flags:?}: {}\n{}", result.stdout, result.stderr);
        let diagnostic = format!("{}\n{}", result.stdout, result.stderr);
        assert!(diagnostic.contains("[S110]"), "{flags:?}: {diagnostic}");
        assert!(diagnostic.contains("Method 'size' not found on type str"), "{flags:?}: {diagnostic}");
    }
}
