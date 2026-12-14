//! Phase-3 hardening: the JIT method-dispatch FFI no longer swallows
//! failures into a silent `0`.
//!
//! Contract:
//! - A method-dispatch failure (`dispatch_method` → `Err`) always leaves a
//!   diagnosed halt on the executor (`R502` when no raise happened inside);
//!   the FFI writes a neutral `false` as the ABI out-value and execution
//!   stops at the next halt poll. Pinned by the unit test
//!   `src/vm/core/tests/hardening_ffi.rs`.

use crate::common;

const POP_EMPTY_PARITY: &str = r#"
array:i: a = {1};
i: x = a.pop();
>! "first: " + s(x);
i: y = a.pop();
>! "second: " + s(y);
"#;

#[test]
fn pop_on_empty_array_raises_in_both_backends() {
    let jit = common::run_jit("hard3_pop_empty_jit", POP_EMPTY_PARITY);
    let nojit = common::run_nojit("hard3_pop_empty_nojit", POP_EMPTY_PARITY);
    for run in [&jit, &nojit] {
        assert_eq!(run.code, Some(1), "empty pop must fail: {}", run.stderr);
        let out = common::normalize(&run.stdout);
        assert!(
            out.contains("first: 1") && !out.contains("second:"),
            "pop contract changed: {}",
            run.stdout
        );
        assert!(run.stderr.contains("Cannot pop an empty array"), "{}", run.stderr);
    }
}

const METHOD_DISPATCH_MIX: &str = r#"
array:s: names = {"beta", "alpha"};
names.sort();
>! "sorted: " + names.get(0);
s: up = names.get(1).upper();
>! "upper: " + up;
json: cfg <<< {"port": 8080, "name": "srv"} >>>;
>! "port: " + s(cfg.get("port"));
>! "name: " + cfg.get("name");
i: n = "a-b-c".split("-").size();
>! "parts: " + s(n);
"#;

#[test]
fn method_dispatch_chain_through_ffi_keeps_documented_results() {
    let jit = common::run_jit("hard3_dispatch_jit", METHOD_DISPATCH_MIX);
    let nojit = common::run_nojit("hard3_dispatch_nojit", METHOD_DISPATCH_MIX);
    for run in [&jit, &nojit] {
        assert!(run.ok(), "dispatch chain must run: {}", run.stderr);
        let out = common::normalize(&run.stdout);
        assert!(
            out.contains("sorted: alpha")
                && out.contains("upper: BETA")
                && out.contains("port: 8080")
                && out.contains("name: srv")
                && out.contains("parts: 3"),
            "dispatch results changed: {}",
            run.stdout
        );
    }
}
