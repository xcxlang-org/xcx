//! Contract tests for `json.delete(path)` — NOT yet wired into `main.rs`;
//! wire this module in the same commit that implements the feature.
//!
//! Contract (agreed with the maintainer):
//! - `json.delete(path)` returns `bool`: `true` when the field was removed,
//!   `false` when the path does not exist (no halt, no R404).
//! - Full path notation parity with `.get`/`.set`: dotted fields and
//!   `[index]` elements.
//! - Deletion is real: after a successful delete, `.exists` is false and
//!   `.get` returns json `false`; the field vanishes from `toStr`.
//! - Idempotent: deleting the same path twice yields `true` then `false`.
//! - Forgiving on nested missing paths (`x.y.z` with no `x` → `false`).

use crate::common;

const DELETE_BASIC: &str = r#"
json: cfg <<< {"a": 1, "b": 2} >>>;
b: removed = cfg.delete("a");
>! "removed: " + s(removed);
>! "still there: " + s(cfg.exists("a"));
>! "get now: " + s(cfg.get("a") == false);
>! "other intact: " + s(cfg.exists("b"));
"#;

#[test]
fn delete_removes_top_level_field_and_returns_true() {
    let jit = common::run_jit("json_delete_basic_jit", DELETE_BASIC);
    let nojit = common::run_nojit("json_delete_basic_nojit", DELETE_BASIC);
    for run in [&jit, &nojit] {
        assert!(run.ok(), "delete must not fail the process: {}", run.stdout);
        let out = common::normalize(&run.stdout);
        assert!(
            out.contains("removed: true")
                && out.contains("still there: false")
                && out.contains("get now: true")
                && out.contains("other intact: true"),
            "wrong delete semantics: {}",
            run.stdout
        );
    }
}

const DELETE_MISSING: &str = r#"
json: cfg <<< {"a": 1} >>>;
b: first = cfg.delete("nope");
b: second = cfg.delete("nope");
>! "first: " + s(first);
>! "second: " + s(second);
>! "survived: true";
"#;

#[test]
fn delete_missing_path_returns_false_without_halt() {
    let jit = common::run_jit("json_delete_missing_jit", DELETE_MISSING);
    let nojit = common::run_nojit("json_delete_missing_nojit", DELETE_MISSING);
    for run in [&jit, &nojit] {
        assert!(run.ok(), "missing-path delete must not halt: {}", run.stderr);
        let out = common::normalize(&run.stdout);
        assert!(
            out.contains("first: false")
                && out.contains("second: false")
                && out.contains("survived: true"),
            "idempotent false expected: {}",
            run.stdout
        );
    }
}

const DELETE_NESTED: &str = r#"
json: cfg <<< {"a": {"b": {"c": 7}}, "keep": 1} >>>;
b: removed = cfg.delete("a.b.c");
>! "removed: " + s(removed);
>! "c gone: " + s(cfg.exists("a.b.c"));
>! "b remains: " + s(cfg.exists("a.b"));
b: deepMissing = cfg.delete("x.y.z");
>! "deep missing: " + s(deepMissing);
"#;

#[test]
fn delete_supports_nested_paths_and_is_forgiving() {
    let jit = common::run_jit("json_delete_nested_jit", DELETE_NESTED);
    let nojit = common::run_nojit("json_delete_nested_nojit", DELETE_NESTED);
    for run in [&jit, &nojit] {
        assert!(run.ok(), "nested delete must not fail: {}", run.stderr);
        let out = common::normalize(&run.stdout);
        assert!(
            out.contains("removed: true")
                && out.contains("c gone: false")
                && out.contains("b remains: true")
                && out.contains("deep missing: false"),
            "nested delete semantics wrong: {}",
            run.stdout
        );
    }
}

const DELETE_SERIALIZATION: &str = r#"
json: cfg <<< {"alpha": 1, "beta": 2, "gamma": 3} >>>;
cfg.delete("beta");
>! cfg.toStr();
"#;

#[test]
fn deleted_field_disappears_from_serialization() {
    let jit = common::run_jit("json_delete_ser_jit", DELETE_SERIALIZATION);
    let nojit = common::run_nojit("json_delete_ser_nojit", DELETE_SERIALIZATION);
    for run in [&jit, &nojit] {
        let out = common::normalize(&run.stdout);
        assert!(
            out.contains("\"alpha\"") && out.contains("\"gamma\"") && !out.contains("\"beta\""),
            "deleted field must vanish from toStr: {}",
            run.stdout
        );
    }
}

const DELETE_INDEX_PATH: &str = r#"
json: cfg <<< {"items": [10, 20, 30]} >>>;
b: removed = cfg.delete("items[1]");
>! "removed: " + s(removed);
>! "first stays: " + s(cfg.get("items[0]"));
>! "twenty gone: " + s(cfg.get("items[1]") == 30);
"#;

#[test]
fn delete_supports_index_paths_like_set() {
    let jit = common::run_jit("json_delete_index_jit", DELETE_INDEX_PATH);
    let nojit = common::run_nojit("json_delete_index_nojit", DELETE_INDEX_PATH);
    for run in [&jit, &nojit] {
        assert!(run.ok(), "index-path delete must not fail: {}", run.stderr);
        let out = common::normalize(&run.stdout);
        assert!(
            out.contains("removed: true")
                && out.contains("first stays: 10")
                && out.contains("twenty gone: true"),
            "index delete semantics wrong: {}",
            run.stdout
        );
    }
}
