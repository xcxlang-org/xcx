use std::path::PathBuf;

pub mod common;

#[test]
fn resolved_module_calls_validate_operation_and_arity_inside_other_arguments() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mail");
    let modes: &[&[&str]] = &[&[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"]];
    for flags in modes {
        for (name, diagnostic) in [
            ("module_nested_unknown_operation.xcx", "[S110]"),
            ("module_nested_argument_count.xcx", "[S111]"),
        ] {
            let result = common::run_file(&root.join(name), flags);
            assert_eq!(result.code, Some(1), "{name} {flags:?}: {}\n{}", result.stdout, result.stderr);
            let diagnostics = format!("{}\n{}", result.stdout, result.stderr);
            assert!(diagnostics.contains(diagnostic), "{name} {flags:?}: {diagnostics}");
            assert!(!diagnostics.contains("panicked"), "{name} {flags:?}: {diagnostics}");
        }
    }
}
