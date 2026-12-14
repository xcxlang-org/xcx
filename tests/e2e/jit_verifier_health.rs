//! Guard against silent JIT fallback: if a compiled chunk fails Cranelift's
//! verifier, the runtime prints "[XCX] JIT disabled: ..." and silently
//! degrades to the interpreter — results stay correct, so nothing else
//! catches it. Any program exercising the BoolArray element-access paths
//! (inline fast path + FFI slow path) must compile under the JIT with a
//! clean verifier; this probe asserts the fallback banner never appears.

use crate::common;

#[test]
fn bool_array_get_compiles_under_jit_without_fallback() {
    let run = common::run_source(
        "jit_verifier_bool_array",
        r#"
        array:b: flags {true, false, true}
        b: first = flags.get(0);
        b: second = flags.get(1);
        if (!first) then
            halt.error >! "flags.get(0) should be true";
        end
        if (second) then
            halt.error >! "flags.get(1) should be false";
        end
        >! "OK";
    "#,
        &[],
    );
    assert!(run.ok(), "program must succeed; stderr:\n{}", run.stderr);
    assert!(
        !run.stderr.contains("JIT disabled"),
        "silent JIT fallback detected — a chunk failed Cranelift verification; \
         stderr:\n{}",
        run.stderr
    );
    assert!(
        common::normalize(&run.stdout).contains("OK"),
        "expected OK; stdout:\n{}",
        run.stdout
    );
}
