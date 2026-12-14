#[path = "common/mod.rs"]
pub mod common;

#[test]
fn invalid_sql_date_raises_a_catchable_error_without_returning_partial_rows() {
    let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/runtime/sql_date_read_recovery.xcx");
    let modes: &[&[&str]] = &[&[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"]];
    for flags in modes {
        let result = common::run_file(&fixture, flags);
        assert!(result.ok(), "{flags:?}: {}\n{}", result.stdout, result.stderr);
        assert!(result.stdout.contains("CAUGHT=R403: invalid SQL date in column 'moment'"), "{}", result.stdout);
        assert!(result.stdout.contains("COUNT=2"), "{}", result.stdout);
        assert!(result.stdout.contains("COMPLETE"), "{}", result.stdout);
        assert!(!result.stdout.contains("UNREACHABLE"), "{}", result.stdout);
    }
}
