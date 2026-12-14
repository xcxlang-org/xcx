//! The installation's `lib/` directory participates in include resolution:
//! bundled packages (mathlib) resolve from a project that has no local
//! `lib/` of its own. The regression programs run with their working
//! directory set to `target/xcx_regression` (no local `lib/`), so a match
//! here can only come from the installation lib discovered next to the
//! binary.

use crate::common;

const MATH_INCLUDE: &str = r#"
include "math.xcx" as m;

func go() {
    >! m.PI;
}

go();
"#;

#[test]
fn bundled_mathlib_resolves_without_local_lib() {
    let run = common::run_jit("bundled_mathlib_jit", MATH_INCLUDE);
    assert!(run.ok(), "bundled mathlib must resolve: {}", run.stderr);
    assert!(
        run.stdout.starts_with("3.14159265358979"),
        "PI must come from the bundled mathlib: {:?}",
        run.stdout
    );
}
