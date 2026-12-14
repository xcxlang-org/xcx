//! Phase-2 hardening: silent fallbacks resolved against documented contracts.
//!
//! Contract:
//! - Invalid date literal fails compilation with `[S116]`; invalid computed
//!   date string raises `R411` at runtime (docs/language/dates.md).
//! - `crypto.hash` with an unknown algorithm or undecodable input raises
//!   `R412`; `crypto.verify` never raises — malformed hash means `false`
//!   (docs/language/library_modules.md).
//! - A failing DB query halts with `R403` instead of printing and returning
//!   `false` (docs/language/database.md: "halt.error is triggered and
//!   execution does not reach the code using the `as` result").
//! - `store.zip` on a source path with no file name returns `false`
//!   (documented `(s, s) → b` contract).

use crate::common;

const DATE_BAD_LITERAL: &str = r#"
date: d = date("not-a-date");
>! "unreachable";
"#;

#[test]
fn invalid_date_literal_fails_compilation_with_s116() {
    let jit = common::run_jit("hard2_date_literal_jit", DATE_BAD_LITERAL);
    let nojit = common::run_nojit("hard2_date_literal_nojit", DATE_BAD_LITERAL);
    for run in [&jit, &nojit] {
        assert!(!run.ok(), "invalid date literal must fail compilation");
        let out = common::normalize(&run.stdout);
        assert!(
            out.contains("S116") && out.contains("not-a-date"),
            "S116 diagnostic missing: {} / {}",
            run.stdout,
            run.stderr
        );
        assert!(!out.contains("unreachable"), "program must not run: {}", run.stdout);
    }
}

const DATE_BAD_RUNTIME: &str = r#"
s: x = "garbage";
date: d = date(x);
>! "unreachable";
"#;

#[test]
fn invalid_computed_date_string_raises_r411() {
    let jit = common::run_jit("hard2_date_runtime_jit", DATE_BAD_RUNTIME);
    let nojit = common::run_nojit("hard2_date_runtime_nojit", DATE_BAD_RUNTIME);
    for run in [&jit, &nojit] {
        assert!(!run.ok(), "invalid computed date must fail the process");
        assert!(
            run.stderr.contains("R411"),
            "R411 missing: {} / {}",
            run.stdout,
            run.stderr
        );
    }
}

const DATE_VALID: &str = r#"
date: d = date("2024-12-25");
>! "year: " + s(d.year);
"#;

#[test]
fn valid_date_construction_unchanged() {
    let jit = common::run_jit("hard2_date_valid_jit", DATE_VALID);
    let nojit = common::run_nojit("hard2_date_valid_nojit", DATE_VALID);
    for run in [&jit, &nojit] {
        assert!(run.ok(), "valid date must compile and run: {}", run.stderr);
        let out = common::normalize(&run.stdout);
        assert!(out.contains("year: 2024"), "wrong date value: {}", run.stdout);
    }
}

const CRYPTO_BAD_ALGO: &str = r#"
s: h = crypto.hash("data", "md5");
>! "unreachable";
"#;

#[test]
fn crypto_unknown_algorithm_raises_r412() {
    let jit = common::run_jit("hard2_crypto_algo_jit", CRYPTO_BAD_ALGO);
    let nojit = common::run_nojit("hard2_crypto_algo_nojit", CRYPTO_BAD_ALGO);
    for run in [&jit, &nojit] {
        assert!(!run.ok(), "unknown crypto algorithm must fail the process");
        assert!(
            run.stderr.contains("R412") && run.stderr.contains("md5"),
            "R412 missing: {} / {}",
            run.stdout,
            run.stderr
        );
    }
}

const CRYPTO_BAD_BASE64: &str = r#"
s: d = crypto.hash("!!!not-base64!!!", "base64_decode");
>! "unreachable";
"#;

#[test]
fn crypto_undecodable_base64_raises_r412() {
    let jit = common::run_jit("hard2_crypto_b64_jit", CRYPTO_BAD_BASE64);
    let nojit = common::run_nojit("hard2_crypto_b64_nojit", CRYPTO_BAD_BASE64);
    for run in [&jit, &nojit] {
        assert!(!run.ok(), "invalid base64 must fail the process");
        assert!(
            run.stderr.contains("R412"),
            "R412 missing: {} / {}",
            run.stdout,
            run.stderr
        );
    }
}

const CRYPTO_VERIFY_CONTRACT: &str = r#"
b: ok = crypto.verify("pw", "not-a-hash", "argon2");
>! "verify: " + s(ok);
s: enc = crypto.hash("abc", "base64_encode");
>! "b64: " + enc;
"#;

#[test]
fn crypto_verify_never_raises_and_encode_works() {
    let jit = common::run_jit("hard2_crypto_verify_jit", CRYPTO_VERIFY_CONTRACT);
    let nojit = common::run_nojit("hard2_crypto_verify_nojit", CRYPTO_VERIFY_CONTRACT);
    for run in [&jit, &nojit] {
        assert!(run.ok(), "verify must not raise: {}", run.stderr);
        let out = common::normalize(&run.stdout);
        assert!(
            out.contains("verify: false") && out.contains("b64: YWJj"),
            "crypto contract changed: {}",
            run.stdout
        );
    }
}

const DB_QUERY_ERROR: &str = r#"
database: db {
    engine = "sqlite",
    path   = "hard2_db.sqlite"
}
table: users {
    columns = [
        id :: i @auto @pk,
        name :: s
    ]
    rows = [EMPTY]
}
fiber run(-> b) {
    b: e = db.has(users);
    >! "has: " + s(e);
    yield db.sync(users);
    yield db.queryRaw("SELECT * FROM no_such_table") as t;
    >! "unreachable";
    return true;
}
run();
"#;

#[test]
fn db_query_error_halts_instead_of_returning_false() {
    let jit = common::run_jit("hard2_db_error_jit", DB_QUERY_ERROR);
    let nojit = common::run_nojit("hard2_db_error_nojit", DB_QUERY_ERROR);
    for run in [&jit, &nojit] {
        assert!(!run.ok(), "failing query must halt the process");
        assert!(
            run.stderr.contains("R403"),
            "R403 missing: {} / {}",
            run.stdout,
            run.stderr
        );
        let out = common::normalize(&run.stdout);
        assert!(
            out.contains("has:") && !out.contains("unreachable"),
            "unexpected db flow: {}",
            run.stdout
        );
    }
}

const ZIP_INVALID_SOURCE: &str = r#"
b: ok = store.zip("", "hard2_probe.zip");
>! "zip: " + s(ok);
"#;

#[test]
fn zip_invalid_source_returns_false_per_documented_bool_contract() {
    let jit = common::run_jit("hard2_zip_jit", ZIP_INVALID_SOURCE);
    let nojit = common::run_nojit("hard2_zip_nojit", ZIP_INVALID_SOURCE);
    for run in [&jit, &nojit] {
        assert!(run.ok(), "zip false must not halt: {}", run.stderr);
        let out = common::normalize(&run.stdout);
        assert!(out.contains("zip: false"), "zip contract changed: {}", run.stdout);
    }
}
