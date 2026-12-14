//! Phase-1 hardening: panic sites reachable from user programs became
//! total operations.
//!
//! Contract:
//! - `Date + i64::MAX` / `Date - i64::MAX` saturate at the calendar bounds
//!   instead of panicking inside chrono (`date_add_days` is total).
//! - `store.zip` on a source path with no file name returns `false`
//!   (io::Error) instead of panicking on `file_name().unwrap()`.
//! - Table `.where()` (including nested `.where()` on the same table)
//!   keeps working when the row cache is missing, stale, or resized —
//!   the scan never unwraps or indexes out of the cache vector.

use crate::common;

const DATE_OVERFLOW: &str = r#"
date: d = date.now();
date: e = d + 9223372036854775807;
>! "survived max";
date: f = d - 9223372036854775807;
>! "survived min";
"#;

#[test]
fn date_add_days_overflow_saturates_instead_of_panicking() {
    let jit = common::run_jit("hardening_date_overflow_jit", DATE_OVERFLOW);
    let nojit = common::run_nojit("hardening_date_overflow_nojit", DATE_OVERFLOW);
    for run in [&jit, &nojit] {
        assert!(run.ok(), "date overflow must be total: {}", run.stderr);
        let out = common::normalize(&run.stdout);
        assert!(
            out.contains("survived max") && out.contains("survived min"),
            "date overflow did not complete: {}",
            run.stdout
        );
    }
}

const ZIP_INVALID_SOURCE: &str = r#"
b: ok = store.zip("", "hardening_probe.zip");
>! "zip empty: " + s(ok);
"#;

#[test]
fn zip_invalid_source_path_returns_false_instead_of_panicking() {
    let jit = common::run_jit("hardening_zip_invalid_jit", ZIP_INVALID_SOURCE);
    let nojit = common::run_nojit("hardening_zip_invalid_nojit", ZIP_INVALID_SOURCE);
    for run in [&jit, &nojit] {
        assert!(run.ok(), "zip invalid path must not crash: {}", run.stderr);
        let out = common::normalize(&run.stdout);
        assert!(
            out.contains("zip empty: false"),
            "zip invalid path must yield false: {}",
            run.stdout
        );
    }
}

const TABLE_WHERE_CACHE: &str = r#"
table: users {
    columns = [
        id :: i @auto,
        name :: s,
        age :: i
    ]
    rows = [
        ("Alice", 30),
        ("Bob", 25)
    ]
}
table: over = users.where(age >= 30);
>! "over: " + s(over.count());
table: nested = users.where(users.where(age >= 25).count() > 0 AND age < 40);
>! "nested: " + s(nested.count());
"#;

#[test]
fn table_where_survives_missing_stale_and_nested_cache_states() {
    let jit = common::run_jit("hardening_where_cache_jit", TABLE_WHERE_CACHE);
    let nojit = common::run_nojit("hardening_where_cache_nojit", TABLE_WHERE_CACHE);
    for run in [&jit, &nojit] {
        assert!(run.ok(), "where must not crash: {}", run.stderr);
        let out = common::normalize(&run.stdout);
        assert!(
            out.contains("over: 1") && out.contains("nested: 2"),
            "where semantics changed: {}",
            run.stdout
        );
    }
}
