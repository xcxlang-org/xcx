use std::path::PathBuf;

pub mod common;

const MODES: &[&[&str]] = &[
    &[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"],
];

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mail").join(name)
}

#[test]
fn module_resolution_preserves_lexical_binding_in_all_compilation_modes() {
    let cases = [
        ("module_forward_declaration.xcx", "ESCAPED=&lt;\nHTML=&lt;Alice&gt;\nTEXT=<Alice>\nNESTED=true\nVARIABLE=ORDINARY\n"),
        ("module_declaration_initializer.xcx", "INITIALIZER=&lt;&amp;\nVALUE=&LT;&AMP;\n"),
        ("module_lexical_functions.xcx", "FUNCTIONS=&lt;|LOCAL|PARAMETER|&amp;\nFIBER=&lt;|FIBER\nGLOBAL=GLOBAL\n"),
        ("module_block_bindings.xcx", "BRANCH=BRANCH\nAFTER_BRANCH=&lt;\nINDEX=1\nAFTER_LOOP=&amp;\n"),
        ("module_scope_include.xcx", "INCLUDED=&lt;|&amp;|LIBRARY\nCALLER=CALLER\n"),
        ("module_ordinary_function.xcx", "FUNCTION=ORDINARY\n"),
    ];
    for flags in MODES {
        for (name, expected) in cases {
            let result = common::run_file(&fixture(name), flags);
            assert_eq!(result.code, Some(0), "{name} {flags:?}: {}\n{}", result.stdout, result.stderr);
            assert_eq!(result.stdout.replace('\r', ""), expected, "{name} {flags:?}");
            assert!(result.stderr.is_empty(), "{name} {flags:?}: {}", result.stderr);
            let mut check_flags = flags.to_vec();
            check_flags.push("--check");
            let checked = common::run_file(&fixture(name), &check_flags);
            assert_eq!(checked.code, Some(0), "{name} {flags:?}: {}\n{}", checked.stdout, checked.stderr);
        }
    }
}

#[test]
fn an_ordinary_receiver_never_falls_back_to_the_mail_module() {
    for flags in MODES {
        let result = common::run_file(&fixture("module_bound_receiver_error.xcx"), flags);
        assert_eq!(result.code, Some(1), "{flags:?}: {}\n{}", result.stdout, result.stderr);
        let diagnostics = format!("{}\n{}", result.stdout, result.stderr);
        assert!(diagnostics.contains("[S110]"), "{flags:?}: {diagnostics}");
        assert!(diagnostics.contains("type str"), "{flags:?}: {diagnostics}");
        assert!(!diagnostics.contains("R308"), "{flags:?}: {diagnostics}");
    }
}
