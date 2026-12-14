//! Phase-4 hardening: compiler-hang find from the fuzz soak.
//!
//! Contract:
//! - `const` is a declaration keyword: a statement beginning with `const`
//!   always parses as a declaration and terminates with a diagnostic on
//!   malformed forms. It must never enter expression parsing (which could
//!   not consume the token, leaving statement recovery without progress —
//!   an infinite parser loop; found by tests/fuzz_soak.rs).
//! - Statement recovery always makes progress: a statement that fails
//!   without consuming its first token is followed by a forced advance, so
//!   `parse_program` can never spin on one token.

use crate::common;

const CONST_HANG_VARIANTS: &[&str] = &[
    "const(",
    "const(1);",
    "const(MAX = 100;",
];

#[test]
fn malformed_const_terminates_with_diagnostic() {
    for (i, src) in CONST_HANG_VARIANTS.iter().enumerate() {
        let jit = common::run_jit(&format!("hard4_const_hang_jit_{i}"), src);
        let nojit = common::run_nojit(&format!("hard4_const_hang_nojit_{i}"), src);
        for run in [&jit, &nojit] {
            assert!(!run.ok(), "malformed const must fail compilation: {:?}", src);
            let combined = format!("{}{}", common::normalize(&run.stdout), common::normalize(&run.stderr));
            assert!(
                combined.contains("const") || combined.contains("statement"),
                "no diagnostic for {:?}: {} / {}",
                src,
                run.stdout,
                run.stderr
            );
        }
    }
}

const CONST_VALID: &str = "const i: m = 1;\n>! s(m);\n";

#[test]
fn valid_const_declaration_still_works() {
    let jit = common::run_jit("hard4_const_valid_jit", CONST_VALID);
    let nojit = common::run_nojit("hard4_const_valid_nojit", CONST_VALID);
    for run in [&jit, &nojit] {
        assert!(run.ok(), "valid const must compile: {} / {}", run.stdout, run.stderr);
        let out = common::normalize(&run.stdout);
        assert!(out.contains("1"), "const value wrong: {}", run.stdout);
    }
}

const CONST_INFERRED_REJECTED: &str = "const MAX = 100;\n";

#[test]
fn inferred_const_still_rejected_with_diagnostic() {
    let jit = common::run_jit("hard4_const_inferred_jit", CONST_INFERRED_REJECTED);
    let nojit = common::run_nojit("hard4_const_inferred_nojit", CONST_INFERRED_REJECTED);
    for run in [&jit, &nojit] {
        assert!(!run.ok(), "inferred const must stay rejected");
        let combined = format!("{}{}", common::normalize(&run.stdout), common::normalize(&run.stderr));
        assert!(
            combined.contains("Type required"),
            "expected the const diagnostic: {} / {}",
            run.stdout,
            run.stderr
        );
    }
}
