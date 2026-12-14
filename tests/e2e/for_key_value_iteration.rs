//! Contract tests for `for k, v in` key-value iteration (json objects and
//! maps) — NOT yet wired into `main.rs`; wire this module in the same commit
//! that implements the feature.
//!
//! Contract (agreed with the maintainer):
//! - `for k, v in <json object>` iterates fields: `k` is a string (the key),
//!   `v` is the value materialized like `.get` (json for containers,
//!   raw for scalars). Order = alphabetical by key (json objects store
//!   fields sorted — matches existing `toStr` behavior). Deterministic.
//! - `for k, v in <map>` iterates pairs: `k` string, `v` the typed value.
//!   Order = insertion order (map storage). Deterministic.
//! - Arrays keep the existing element contract: `for x in arr` is unchanged;
//!   `for k, v in` on a json ARRAY is a compile error.
//! - Iterating a non-iterable (int/string) is a compile error.
//! - `break`/`continue` work. `@step` with key-value form is a compile error.
//! - Loop bindings follow the no-shadowing rule (S102).
//! - Empty json object: zero iterations, loop body skipped, exit 0.

use crate::common;

const JSON_SORTED_ORDER: &str = r#"
json: cfg <<< {"zeta": 1, "alpha": 2, "mid": 3} >>>;
for k, v in cfg do
    >! k + "=" + s(v);
end
>! "done";
"#;

#[test]
fn json_iteration_yields_alphabetical_key_order() {
    let jit = common::run_jit("for_kv_json_order_jit", JSON_SORTED_ORDER);
    let nojit = common::run_nojit("for_kv_json_order_nojit", JSON_SORTED_ORDER);
    for run in [&jit, &nojit] {
        assert!(run.ok(), "json k,v iteration must succeed: {}", run.stderr);
        let out = common::normalize(&run.stdout);
        let alpha = out.find("alpha=2").expect("alpha pair missing");
        let mid = out.find("mid=3").expect("mid pair missing");
        let zeta = out.find("zeta=1").expect("zeta pair missing");
        assert!(
            alpha < mid && mid < zeta,
            "json keys must iterate alphabetically: {}",
            run.stdout
        );
        assert!(out.contains("done"), "loop must complete: {}", run.stdout);
    }
}

const JSON_VALUE_TYPES: &str = r#"
json: cfg <<< {"label": "hi", "count": 7, "flags": [1, 2], "nested": {"x": 1}} >>>;
for k, v in cfg do
    >! k + ":" + v.type();
end
"#;

#[test]
fn json_values_materialize_like_get() {
    let jit = common::run_jit("for_kv_json_types_jit", JSON_VALUE_TYPES);
    let nojit = common::run_nojit("for_kv_json_types_nojit", JSON_VALUE_TYPES);
    for run in [&jit, &nojit] {
        let out = common::normalize(&run.stdout);
        assert!(
            out.contains("label:string")
                && out.contains("count:int")
                && out.contains("flags:json")
                && out.contains("nested:json"),
            "value materialization wrong (scalar raw, containers json): {}",
            run.stdout
        );
    }
}

const BREAK_CONTINUE: &str = r#"
json: cfg <<< {"a": 1, "b": 2, "c": 3, "d": 4} >>>;
for k, v in cfg do
    if (k == "a") then
        continue;
    end
    >! "seen " + k;
    if (k == "c") then
        break;
    end
end
>! "after loop";
"#;

#[test]
fn break_and_continue_work_in_key_value_loops() {
    let jit = common::run_jit("for_kv_break_jit", BREAK_CONTINUE);
    let nojit = common::run_nojit("for_kv_break_nojit", BREAK_CONTINUE);
    for run in [&jit, &nojit] {
        let out = common::normalize(&run.stdout);
        assert!(
            !out.contains("seen a") && out.contains("seen b") && out.contains("seen c") && !out.contains("seen d"),
            "break/continue semantics wrong: {}",
            run.stdout
        );
        assert!(out.contains("after loop"), "loop exit must continue: {}", run.stdout);
    }
}

const EMPTY_OBJECT: &str = r#"
json: empty <<< {} >>>;
for k, v in empty do
    >! "never";
end
>! "empty ok";
"#;

#[test]
fn empty_json_object_iterates_zero_times() {
    let jit = common::run_jit("for_kv_empty_jit", EMPTY_OBJECT);
    let nojit = common::run_nojit("for_kv_empty_nojit", EMPTY_OBJECT);
    for run in [&jit, &nojit] {
        assert!(run.ok(), "empty iteration must succeed: {}", run.stderr);
        let out = common::normalize(&run.stdout);
        assert!(!out.contains("never") && out.contains("empty ok"), "empty wrong: {}", run.stdout);
    }
}

const MAP_INSERTION: &str = r#"
map: ages {
    schema = [s <-> i]
    data = ["zoe" :: 31, "adam" :: 22, "mike" :: 27]
}
for k, v in ages do
    >! k + "=" + s(v);
end
"#;

#[test]
fn map_iteration_yields_insertion_order_and_typed_values() {
    let jit = common::run_jit("for_kv_map_jit", MAP_INSERTION);
    let nojit = common::run_nojit("for_kv_map_nojit", MAP_INSERTION);
    for run in [&jit, &nojit] {
        assert!(run.ok(), "map k,v iteration must succeed: {}", run.stderr);
        let out = common::normalize(&run.stdout);
        let zoe = out.find("zoe=31").expect("zoe missing");
        let adam = out.find("adam=22").expect("adam missing");
        let mike = out.find("mike=27").expect("mike missing");
        assert!(
            zoe < adam && adam < mike,
            "map pairs must iterate in insertion order: {}",
            run.stdout
        );
    }
}

fn compile_fails(name: &str, source: &str) {
    let jit = common::run_jit(&format!("{name}_jit"), source);
    let nojit = common::run_nojit(&format!("{name}_nojit"), source);
    for run in [&jit, &nojit] {
        assert!(
            !run.ok(),
            "[{name}] key-value misuse must be a compile error, got exit 0: {}",
            run.stdout
        );
        assert!(
            !run.stderr.contains("panicked"),
            "[{name}] must be a diagnostic, not a panic: {}",
            run.stderr
        );
    }
}

#[test]
fn key_value_over_json_array_is_a_compile_error() {
    compile_fails(
        "kv_on_array",
        r#"
json: arr <<< [1, 2, 3] >>>;
for k, v in arr do
    >! k;
end
"#,
    );
}

#[test]
fn key_value_over_int_is_a_compile_error() {
    compile_fails(
        "kv_on_int",
        r#"
i: n = 5;
for k, v in n do
    >! k;
end
"#,
    );
}

#[test]
fn key_value_with_step_is_a_compile_error() {
    compile_fails(
        "kv_with_step",
        r#"
json: cfg <<< {"a": 1} >>>;
for k, v in cfg @step 2 do
    >! k;
end
"#,
    );
}

#[test]
fn key_value_bindings_follow_no_shadowing_rule() {
    compile_fails(
        "kv_shadowing",
        r#"
s: k = "outer";
json: cfg <<< {"a": 1} >>>;
for k, v in cfg do
    >! k;
end
"#,
    );
}
