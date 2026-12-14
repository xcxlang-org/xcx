use serial_test::serial;
use std::path::PathBuf;
use xcx::frontend::parser::Parser;
use xcx::frontend::parser::expander::Expander;
use xcx::sema::Checker;
use xcx::sema::SymbolTable;
use xcx::compiler::Compiler as XCXCompiler;
use xcx::vm::{VM, SharedContext};
use std::sync::Arc;

#[path = "common/http_client_peer.rs"]
mod http_client_peer;
#[path = "common/artifacts.rs"]
mod artifacts;
#[path = "xcx_runner/fixture_process.rs"]
mod fixture_process;
#[path = "xcx_runner/http_server.rs"]
mod http_server;
#[path = "common/http_server_fixture.rs"]
mod http_server_fixture;

fn test_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("rust_harness").join("edge_cases")
}

fn feature_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("rust_harness").join("features")
}

fn random_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("rust_harness").join("random")
}

fn comprehensive_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("rust_harness").join("comprehensive")
}

fn core_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("rust_harness").join("core")
}

fn hardening_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("rust_harness").join("hardening")
}

fn extended_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("rust_harness").join("extended")
}

fn smoke_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("rust_harness").join("smoke")
}

fn sql_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("rust_harness").join("sql")
}

fn test_log(msg: &str) {
    if std::env::var("XCX_TEST_VERBOSE").is_ok() {
        eprintln!("{}", msg);
    }
}

fn run_source(source: &str) -> Arc<VM> {
    run_source_with_dir(source, None)
}

fn run_source_with_dir(source: &str, dir: Option<PathBuf>) -> Arc<VM> {
    run_source_with_dir_opts(source, dir, false)
}

fn run_source_with_dir_opts(source: &str, dir: Option<PathBuf>, disable_jit: bool) -> Arc<VM> {
    let source_with_assert = format!(
        "func assert(b: condition) {{ if (!condition) then halt.error >! \"Assertion failed\"; end }}\n{}",
        source
    );

    test_log("[TEST] Parsing...");
    let mut parser = Parser::new(&source_with_assert);
    let program = parser.parse_program();
    assert!(!parser.has_error, "Syntax errors during parsing");
    let mut interner = parser.into_interner();

    test_log("[TEST] Expanding...");
    let mut expander = Expander::new(&mut interner);
    let current_dir = dir.unwrap_or_else(|| std::env::current_dir().unwrap());
    let mut program = expander.expand(program, &current_dir).expect("Expansion failed");

    test_log("[TEST] Checking...");
    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let errors = checker.check(&mut program, &mut symbols);
    assert!(
        errors.is_empty(),
        "Type-check errors:\n{:#?}",
        errors
    );

    test_log("[TEST] Compiling...");
    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&program, &mut interner);

    test_log("[TEST] Running VM...");
    let vm = Arc::new(VM::new());
    vm.disable_jit.store(disable_jit, std::sync::atomic::Ordering::Release);
    let ctx = SharedContext { constants, functions, http_req: None };
    
    let vm_for_thread = vm.clone();
    let main_chunk_arc = Arc::new(main_chunk);
    
    let handle = std::thread::Builder::new()
        .name("xcx-test-executor".to_string())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            vm_for_thread.run(main_chunk_arc, ctx, &[]);
        })
        .expect("Failed to spawn test VM thread");

    handle.join().expect("Test VM thread panicked");
    test_log("[TEST] VM Done.");

    let errors = vm.error_count.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(errors, 0, "VM encountered {} halt errors during execution", errors);
    
    vm
}

fn run_file(filename: &str) -> Arc<VM> {
    run_file_opts(filename, false)
}

fn run_file_opts(filename: &str, disable_jit: bool) -> Arc<VM> {
    let path = test_dir().join(filename);
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("Cannot read {}: {}", path.display(), e));
    run_source_with_dir_opts(&source, None, disable_jit)
}

fn run_comprehensive_file(filename: &str) -> Arc<VM> {
    let path = comprehensive_dir().join(filename);
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("Cannot read {}: {}", path.display(), e));
    run_source_with_dir(&source, Some(comprehensive_dir()))
}

fn run_core_file(filename: &str) -> Arc<VM> {
    let path = core_dir().join(filename);
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("Cannot read {}: {}", path.display(), e));
    run_source_with_dir(&source, Some(core_dir()))
}

fn run_hardening_file(filename: &str) -> Arc<VM> {
    let path = hardening_dir().join(filename);
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("Cannot read {}: {}", path.display(), e));
    run_source_with_dir(&source, Some(hardening_dir()))
}

fn run_extended_file(filename: &str) -> Arc<VM> {
    let path = extended_dir().join(filename);
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("Cannot read {}: {}", path.display(), e));
    run_source_with_dir(&source, Some(extended_dir()))
}

fn run_feature_file(filename: &str) -> Arc<VM> {
    let path = feature_dir().join(filename);
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("Cannot read {}: {}", path.display(), e));
    run_source_with_dir(&source, Some(feature_dir()))
}

fn run_random_file(filename: &str) -> Arc<VM> {
    let path = random_dir().join(filename);
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("Cannot read {}: {}", path.display(), e));
    run_source_with_dir(&source, Some(random_dir()))
}

fn run_smoke_file(filename: &str) -> Arc<VM> {
    let path = smoke_dir().join(filename);
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("Cannot read {}: {}", path.display(), e));
    run_source_with_dir(&source, Some(smoke_dir()))
}

fn run_sql_file(filename: &str) {
    let path = sql_dir().join(filename);
    let artifacts = artifacts::ArtifactDirectory::new("sql_fixture");
    let output = fixture_process::FixtureProcess::spawn(fixture_process::xcx(&path), &artifacts, "sql").wait();
    let name = path.file_stem().unwrap().to_str().unwrap();
    let expected = format!("=== {name}: ALL TESTS PASSED ===");
    assert!(output.status.success() && output.stderr.is_empty(), "{filename}: {output:?}");
    assert!(!output.stdout.lines().any(|line| line.starts_with("FAIL:")), "{filename}: {output:?}");
    assert_eq!(output.stdout.lines().last(), Some(expected.as_str()), "{filename}: {output:?}");
    artifacts.complete();
}

fn expect_type_error(source: &str, diagnostic: &str) {
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    assert!(!parser.has_error, "Expected valid syntax before semantic checking:\n{source}");
    let interner = parser.into_interner();
    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let errors = checker.check(&mut program, &mut symbols);
    assert!(errors.iter().any(|error| error.kind.to_diagnostic_message().starts_with(diagnostic)),
        "Expected {diagnostic}, got {errors:?} for:\n{source}");
}

// ─────────────────────────────────────────────────────────────────────────────
// 1. TYPE ERROR TESTS — checker must REJECT these programs
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn multiple_var_declarations() {
    run_source(r#"
        i: a, b = 42, c;
        assert(a == 0);
        assert(b == 42);
        assert(c == 0);
        
        f: x = 1.5, y, z = 3.5;
        assert(x == 1.5);
        assert(y == 0.0);
        assert(z == 3.5);
        
        s: s1, s2 = "test", s3;
        assert(s1 == "");
        assert(s2 == "test");
        assert(s3 == "");
        
        b: b1, b2 = true, b3 = false;
        assert(b1 == false);
        assert(b2 == true);
        assert(b3 == false);
    "#);
}

#[test]
fn type_error_string_assigned_to_int() {
    expect_type_error(r#"i: x = "hello";"#, "[S103] Type mismatch: expected int, got str");
}

#[test]
fn type_error_int_plus_string() {
    expect_type_error(r#"i: a = 5; s: b = "abc"; i: c = a + b;"#, "[S103] Type mismatch: expected int, got str");
}

#[test]
fn type_error_bool_from_int() {
    expect_type_error("b: flag = 10;", "[S103] Type mismatch: expected bool, got int");
}

// ─────────────────────────────────────────────────────────────────────────────
// 2. OVERFLOW / BOUNDARY VALUES
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn overflow_max_int_literal() {
    run_source("i: max_int = 9223372036854775807; >! max_int;");
}

#[test]
fn overflow_large_multiplication() {
    run_source("i: big = 999999 * 999999; >! big;");
}

#[test]
fn overflow_large_float() {
    run_source("f: big_f = 99999999.99; >! big_f;");
}

#[test]
fn overflow_negative_int() {
    run_source("i: neg = -2147483648; >! neg;");
}

#[test]
fn overflow_file() {
    run_file("02_overflow.xcx");
}

// ─────────────────────────────────────────────────────────────────────────────
// 3. COLLECTION ACCESS
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn collections_array_in_bounds() {
    run_source(r#"
        array:i: nums {10, 20, 30}
        i: v = nums.get(2);
        >! v;
    "#);
}

#[test]
fn collections_array_size() {
    run_source(r#"
        array:s: words {"apple", "banana", "cherry"}
        i: sz = words.size();
        >! sz;
    "#);
}

#[test]
fn collections_array_contains() {
    run_source(r#"
        array:i: vals {1, 2, 3}
        b: yes = vals.contains(2);
        b: no = vals.contains(99);
        >! yes;
        >! no;
    "#);
}

#[test]
fn collections_set_contains() {
    run_source(r#"
        set:N: primes {2, 3, 5, 7, 11}
        b: has5 = primes.contains(5);
        b: has4 = primes.contains(4);
        >! has5;
        >! has4;
    "#);
}

#[test]
fn collections_map_get_existing() {
    run_source(r#"
        map: ages {
            schema = [s <-> i]
            data = ["alice" :: 30, "bob" :: 25]
        }
        i: a = ages.get("alice");
        >! a;
    "#);
}

#[test]
fn collections_map_contains() {
    run_source(r#"
        map: ages {
            schema = [s <-> i]
            data = ["alice" :: 30]
        }
        b: yes = ages.contains("alice");
        b: no = ages.contains("charlie");
        >! yes;
        >! no;
    "#);
}

#[test]
fn collections_file() {
    run_file("03_collections_access.xcx");
}

// ─────────────────────────────────────────────────────────────────────────────
// 4. MAP UPDATE (insert overwrites existing key)
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn map_update_overwrites_existing_key() {
    let source = r#"
        map: ages {
            schema = [s <-> i]
            data = ["alice" :: 30]
        }
        ages.insert("alice", 35);
        i: result = ages.get("alice");
        >! result;
    "#;

    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();
    let result_id = interner.intern("result");

    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let _ = checker.check(&mut program, &mut symbols);

    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&program, &mut interner);
    let global_idx = *compiler.globals.get(&result_id).unwrap();

    let vm = Arc::new(VM::new());
    let ctx = SharedContext { constants, functions, http_req: None };
    vm.clone().run(Arc::new(main_chunk), ctx, &[]);

    let v = vm.get_global(global_idx);
    if v.is_int() {
        assert_eq!(v.as_i64(), 35, "Expected 35 after update, got {}", v.as_i64());
    } else {
        panic!("Expected Int(35), got {:?}", v);
    }
}

#[test]
fn map_update_adds_new_key() {
    run_source(r#"
        map: ages {
            schema = [s <-> i]
            data = ["alice" :: 30]
        }
        ages.insert("carol", 22);
        b: has = ages.contains("carol");
        >! has;
    "#);
}

#[test]
fn map_update_size_after_insert() {
    run_source(r#"
        map: ages {
            schema = [s <-> i]
            data = ["alice" :: 30, "bob" :: 25]
        }
        ages.insert("carol", 22);
        i: sz = ages.size();
        >! sz;
    "#);
}

#[test]
fn map_update_file() {
    run_file("04_map_update.xcx");
}

// ─────────────────────────────────────────────────────────────────────────────
// 5. FIBONACCI (recursion correctness, NOT performance)
// ─────────────────────────────────────────────────────────────────────────────

fn fib_source(n: u32) -> String {
    format!(r#"
        func fib(i: n -> i) {{
            if (n <= 1) then
                return n;
            end
            return fib(n - 1) + fib(n - 2);
        }}
        i: result = fib({n});
    "#, n = n)
}

fn run_fib(n: u32) -> i64 {
    let source = fib_source(n);
    let mut parser = Parser::new(&source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();
    let result_id = interner.intern("result");

    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let _ = checker.check(&mut program, &mut symbols);

    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&program, &mut interner);
    let idx = *compiler.globals.get(&result_id).unwrap();

    let vm = Arc::new(VM::new());
    let ctx = SharedContext { constants, functions, http_req: None };
    vm.clone().run(Arc::new(main_chunk), ctx, &[]);

    let v = vm.get_global(idx);
    if v.is_int() {
        v.as_i64()
    } else {
        panic!("Expected Int, got {:?}", v);
    }
}

#[test] fn fib_0() { assert_eq!(run_fib(0), 0); }
#[test] fn fib_1() { assert_eq!(run_fib(1), 1); }
#[test] fn fib_5() { assert_eq!(run_fib(5), 5); }
#[test] fn fib_10() { assert_eq!(run_fib(10), 55); }
#[test] fn fib_15() { assert_eq!(run_fib(15), 610); }
#[test] fn fib_20() { assert_eq!(run_fib(20), 6765); }

#[test]
fn fibonacci_file() {
    run_file("05_fibonacci.xcx");
}

// ─────────────────────────────────────────────────────────────────────────────
// 6. DATES — edge cases
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn date_iso_format() {
    run_source(r#"date: d = date("2024-03-15"); >! d.format();"#);
}

#[test]
fn date_leap_year_feb29_valid() {
    run_source(r#"date: leap = date("2024-02-29"); >! leap.format();"#);
}

#[test]
fn date_non_leap_year_feb28() {
    run_source(r#"date: d = date("2023-02-28"); >! d.format();"#);
}

#[test]
fn date_arithmetic_add_days() {
    run_source(r#"
        date: d = date("2024-01-01");
        date: next = d + 7;
        >! next.format();
    "#);
}

#[test]
fn date_arithmetic_diff() {
    run_source(r#"
        date: da = date("2024-03-15");
        date: db = date("2024-03-01");
        i: diff = da - db;
        >! diff;
    "#);
}

#[test]
fn date_comparison() {
    run_source(r#"
        date: da = date("2024-12-25");
        date: db = date("2024-01-01");
        b: is_later = (da > db);
        >! is_later;
    "#);
}

#[test]
fn date_custom_format() {
    run_source(r#"date: d = date("25/12/2024", "DD/MM/YYYY"); >! d.format();"#);
}

// ─────────────────────────────────────────────────────────────────────────────
// 7. RECURSION DEPTH (stack safety)
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn recursion_depth_100() {
    let result = std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024) // 8 MB
        .spawn(|| {
            run_source(r#"
                func countdown(i: n -> i) {
                    if (n <= 0) then
                        return 0;
                    end
                    return countdown(n - 1);
                }
                i: result = countdown(100);
                >! result;
            "#);
        })
        .unwrap()
        .join();
    result.expect("recursion_depth_100 panicked");
}

#[test]
fn recursion_depth_500() {
    let result = std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024) 
        .spawn(|| {
            run_source(r#"
                func countdown(i: n -> i) {
                    if (n <= 0) then
                        return 0;
                    end
                    return countdown(n - 1);
                }
                i: result = countdown(500);
                >! result;
            "#);
        })
        .unwrap()
        .join();
    result.expect("recursion_depth_500 panicked");
}

#[test]
fn recursion_depth_file() {
    run_file("07_recursion_depth.xcx");
}

// ─────────────────────────────────────────────────────────────────────────────
// 8. EDGE ARITHMETIC
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn arithmetic_unary_neg_int() {
    run_source("i: v = -42; >! v;");
}

#[test]
fn arithmetic_unary_neg_float() {
    run_source("f: v = -3.14; >! v;");
}

#[test]
fn arithmetic_modulo() {
    run_source("i: v = 10 % 3; >! v;");
}

#[test]
fn arithmetic_power_int() {
    run_source("i: v = 2 ^ 10; >! v;");
}

#[test]
fn arithmetic_power_zero() {
    run_source("i: v = 3 ^ 0; >! v;");
}

#[test]
fn arithmetic_mixed_int_float_add() {
    run_source("f: v = 3.0 + 1.5; >! v;");
}

#[test]
fn arithmetic_mixed_comparison_gt() {
    run_source("b: v = 3.0 > 2.5; >! v;");
}

#[test]
fn arithmetic_int_concat() {
    run_source("i: v = 48 ++ 12345; >! v;");
}

#[test]
fn arithmetic_string_has_operator() {
    run_source(r#"b: v = "user@email.com" HAS "@"; >! v;"#);
}

#[test]
fn arithmetic_edge_file() {
    run_file("08_edge_arithmetic.xcx");
}

#[test]
fn edge_div_zero() {
    expect_runtime_error_file(&test_dir().join("div_zero_halt.xcx"), "ERROR halt: division by zero", None);
}

// ─────────────────────────────────────────────────────────────────────────────
// 9. FIBERS
// ─────────────────────────────────────────────────────────────────────────────

fn expect_type_error_file(filename: &str, diagnostic: &str) {
    let path = test_dir().join(filename);
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("Cannot read {}: {}", path.display(), e));
    expect_type_error(&source, diagnostic);
}

fn expect_runtime_error_file(path: &std::path::Path, diagnostic: &str, forbidden_output: Option<&str>) {
    for mode in ["--threshold=1", "--no-jit"] {
        let artifacts = artifacts::ArtifactDirectory::new("runtime_error_fixture");
        let mut command = fixture_process::xcx(path);
        command.arg(mode);
        let output = fixture_process::FixtureProcess::spawn(command, &artifacts, "runtime-error").wait();
        assert_eq!(output.status.code(), Some(1), "{path:?}, {mode}: {output:?}");
        assert!(output.stderr.lines().any(|line| line.starts_with(diagnostic)), "{path:?}, {mode}: expected {diagnostic}, got {output:?}");
        assert_eq!(output.stderr.lines().last(), Some("[XCX] Process failed with 1 errors."), "{path:?}, {mode}: {output:?}");
        if let Some(forbidden) = forbidden_output {
            assert!(!output.stdout.contains(forbidden), "{path:?}, {mode}: {output:?}");
        }
        artifacts.complete();
    }
}

#[test] fn fiber_basic() { run_file("fiber_basic.xcx"); }
#[test] fn fiber_void() { run_file("fiber_void.xcx"); }
#[test] fn fiber_return() { run_file("fiber_return.xcx"); }
#[test] fn fiber_for() { run_file("fiber_for.xcx"); }
#[test] fn fiber_nested() { run_file("fiber_nested.xcx"); }
#[test]
fn fiber_halt() {
    expect_runtime_error_file(
        &test_dir().join("fiber_halt.xcx"), "XCX Error: HALTING FROM FIBER", Some("This won't happen"),
    );
}
#[test] fn fiber_edges() { run_file("fiber_edges.xcx"); }
#[test] fn fiber_pass() { run_file("fiber_pass.xcx"); }
#[test] fn fiber_complex_types() { run_file("fiber_complex_types.xcx"); }
#[test] fn fiber_yield_fiber() { run_file("fiber_yield_fiber.xcx"); }
#[test] fn fiber_mutation() { run_file("fiber_mutation.xcx"); }

#[test] fn fiber_err_s208() { expect_type_error_file("fiber_err_s208.xcx", "[S208]"); }
#[test] fn fiber_err_s209() { expect_type_error_file("fiber_err_s209.xcx", "[S209]"); }
#[test] fn fiber_err_s210() { expect_type_error_file("fiber_err_s210.xcx", "[S210]"); }

#[test]
fn fiber_err_r306() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/cli_tests/error_suite/RUN-003_r306_invalid_fiber_run.xcx");
    for mode in ["--no-jit", "--threshold=1"] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_xcx"))
            .arg(mode)
            .arg(&fixture)
            .env_remove("XCX_IN_TEST_HARNESS")
            .output()
            .expect("run exhausted fiber fixture");
        let stderr = String::from_utf8(output.stderr).expect("UTF-8 diagnostic");
        assert_eq!(output.status.code(), Some(1), "{mode}: {stderr}");
        assert!(stderr.contains("R306: Calling .next()/.run() on finished fiber"), "{mode}: {stderr}");
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 10. STRING METHODS
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn string_methods_length() {
    run_source(r#"
        s: s1 = "zażółć";
        assert(s1.length == 6);
        s: s2 = "";
        assert(s2.length == 0);
    "#);
}

#[test]
fn string_methods_case() {
    run_source(r#"
        s: s1 = "Hello";
        assert(s1.upper() == "HELLO");
        assert(s1.lower() == "hello");
    "#);
}

#[test]
fn string_methods_trim() {
    run_source(r#"
        s: s1 = "  hi  ";
        assert(s1.trim() == "hi");
    "#);
}

#[test]
fn string_methods_replace() {
    run_source(r#"
        s: s1 = "hello world";
        assert(s1.replace("hello", "hi") == "hi world");
    "#);
}

#[test]
fn string_methods_slice() {
    run_source(r#"
        s: s1 = "Programming";
        assert(s1.slice(0, 4) == "Prog");
        assert(s1.slice(7, 11) == "ming");
    "#);
}

#[test]
fn string_methods_chaining() {
    run_source(r#"
        s: result = "  Hello, World!  ".trim().lower().replace("hello", "hi");
        assert(result == "hi, world!");
    "#);
}

#[test]
fn string_methods_unicode() {
    run_source(r#"
        s: p = "zażółć";
        assert(p.slice(0, 2) == "za");
        assert(p.slice(2, 6) == "żółć");
    "#);
}

// ─────────────────────────────────────────────────────────────────────────────
// 11. COMPREHENSIVE SUITE (spec_validation)
// ─────────────────────────────────────────────────────────────────────────────

mod comprehensive_suite {
    use super::*;

    #[test] fn comp_01_comments_and_primitives() { run_comprehensive_file("01_comments_and_primitives.xcx"); }
    #[test] fn comp_02_math_and_logic_aliases() { run_comprehensive_file("02_math_and_logic_aliases.xcx"); }
    #[test] fn comp_03_string_advanced() { run_comprehensive_file("03_string_advanced.xcx"); }
    #[test] fn comp_04_control_flow_aliases() { run_comprehensive_file("04_control_flow_aliases.xcx"); }
    #[test] fn comp_05_loops_and_breaks() { run_comprehensive_file("05_loops_and_breaks.xcx"); }
    #[test] fn comp_06_functions_and_recursion() { run_comprehensive_file("06_functions_and_recursion.xcx"); }
    #[test] fn comp_07_arrays_exhaustive() { run_comprehensive_file("07_arrays_exhaustive.xcx"); }
    #[test] fn comp_08_sets_and_math_symbols() { run_comprehensive_file("08_sets_and_math_symbols.xcx"); }
    #[test] fn comp_09_maps_and_schemas() { run_comprehensive_file("09_maps_and_schemas.xcx"); }
    #[test] fn comp_10_halt_and_terminal() { run_comprehensive_file("10_halt_and_terminal.xcx"); }
    #[test] fn comp_11_modules_and_namespaces() { run_comprehensive_file("11_modules_and_namespaces.xcx"); }
    #[test] fn comp_12_store_and_security() { run_comprehensive_file("12_store_and_security.xcx"); }
    #[test] fn comp_13_date_time_full() { run_comprehensive_file("13_date_time_full.xcx"); }
    #[test] fn comp_14_tables_crud_and_relational() { run_comprehensive_file("14_tables_crud_and_relational.xcx"); }
    #[test] fn comp_15_json_raw_and_binding() { run_comprehensive_file("15_json_raw_and_binding.xcx"); }
    #[test] fn comp_16_fibers_and_yield_logic() { run_comprehensive_file("16_fibers_and_yield_logic.xcx"); }
    #[test] fn comp_17_lib_spec() { run_comprehensive_file("lib_spec.xcx"); }
}

// ─────────────────────────────────────────────────────────────────────────────
// 12. CORE SUITE
// ─────────────────────────────────────────────────────────────────────────────

mod core_suite {
    use super::*;

    #[test] fn core_01_primitives() { run_core_file("01_primitives.xcx"); }
    #[test] fn core_02_operators() { run_core_file("02_operators.xcx"); }
    #[test] fn core_03_control_flow() { run_core_file("03_control_flow.xcx"); }
    #[test] fn core_04_functions() { run_core_file("04_functions.xcx"); }
    #[test] fn core_05_arrays() { run_core_file("05_arrays.xcx"); }
    #[test] fn core_06_sets() { run_core_file("06_sets.xcx"); }
    #[test] fn core_07_maps() { run_core_file("07_maps.xcx"); }
    #[test] fn core_08_halt_system() { run_core_file("08_halt_system.xcx"); }
    #[test] fn core_09_store_module() { run_core_file("09_store_module.xcx"); }
    #[test] fn core_10_date_time() { run_core_file("10_date_time.xcx"); }
    #[test] fn core_11_tables() { run_core_file("11_tables.xcx"); }
    #[test] fn core_12_json() { run_core_file("12_json.xcx"); }
    #[test] fn core_13_fibers() { run_core_file("13_fibers.xcx"); }
}

// ─────────────────────────────────────────────────────────────────────────────
// 12. HARDENING SUITE
// ─────────────────────────────────────────────────────────────────────────────

mod hardening_suite {
    use super::*;

    #[test] fn hard_01_complex_binding() { run_hardening_file("test_complex_binding.xcx"); }

    #[test]
    fn hard_02_deep_delegation() {
        std::thread::Builder::new()
            .stack_size(128 * 1024 * 1024)
            .spawn(|| run_hardening_file("test_deep_delegation.xcx"))
            .unwrap()
            .join()
            .expect("hard_02_deep_delegation panicked");
    }

    #[test]
    fn hard_03_scope_integrity() {
        std::thread::Builder::new()
            .stack_size(128 * 1024 * 1024)
            .spawn(|| run_hardening_file("test_scope_integrity.xcx"))
            .unwrap()
            .join()
            .expect("hard_03_scope_integrity panicked");
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 13. EXTENDED SUITE
// ─────────────────────────────────────────────────────────────────────────────

mod extended_suite {
    use super::*;

    #[test] fn ext_01_fiber_generator() { run_extended_file("ult_01_fiber_generator.xcx"); }
    #[test] fn ext_02_fiber_isdone() { run_extended_file("ult_02_fiber_isdone.xcx"); }
    #[test] fn ext_03_fiber_drain() { run_extended_file("ult_03_fiber_drain.xcx"); }
    #[test] fn ext_04_fiber_nested() { run_extended_file("ult_04_fiber_nested.xcx"); }
    #[test] fn ext_05_table_where() { run_extended_file("ult_05_table_where.xcx"); }
    #[test] fn ext_06_table_relational() { run_extended_file("ult_06_table_relational.xcx"); }
    #[test] fn ext_07_json_binding() { run_extended_file("ult_07_json_binding.xcx"); }
    #[test] fn ext_08_recursion() { run_extended_file("ult_08_recursion.xcx"); }
    #[test] fn ext_09_loops() { run_extended_file("ult_09_loops.xcx"); }
    #[test] fn ext_10_errors() { run_extended_file("ult_10_errors.xcx"); }
    #[test] fn ext_11_modules() { run_extended_file("ult_11_modules.xcx"); }
    #[test] fn ext_12_namespaces() { run_extended_file("ult_12_namespaces.xcx"); }
    #[test] fn ext_13_date_time() { run_extended_file("ult_13_date_time.xcx"); }
    #[test] fn ext_14_store() { run_extended_file("ult_14_store.xcx"); }
    #[test] fn ext_15_json_raw() { run_extended_file("ult_15_json_raw.xcx"); }
    #[test] fn ext_16_math() { run_extended_file("ult_16_math.xcx"); }
    #[test] fn ext_17_math_comprehensive() { run_extended_file("ult_17_math_comprehensive.xcx"); }
}

// ─────────────────────────────────────────────────────────────────────────────
// 14. FEATURE SUITE — Core language features
// ─────────────────────────────────────────────────────────────────────────────

mod feature_suite {
    use super::*;

    #[test] fn feat_basics() { run_feature_file("test_basics.xcx"); }
    #[test] fn feat_collections() { run_feature_file("test_collections.xcx"); }
    #[test] fn feat_control_flow() { run_feature_file("test_control_flow.xcx"); }
    #[test] fn feat_functions() { run_feature_file("test_functions.xcx"); }
    #[test] fn feat_operators() { run_feature_file("test_operators.xcx"); }
    #[test] fn feat_std_lib() { run_feature_file("test_std_lib.xcx"); }
    #[test] fn feat_io() { run_feature_file("test_io.xcx"); }
    #[test] #[serial] fn feat_json_http() {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", server.server_addr().to_ip().unwrap());
        unsafe { std::env::set_var("XCX_TEST_HTTP_ORIGIN", &origin); }
        let worker = std::thread::spawn(move || {
            let json_header = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();

            let request = server.recv_timeout(std::time::Duration::from_secs(10)).unwrap().unwrap();
            assert!(request.url().starts_with("/get") && request.url().contains("msg=hello"));
            request.respond(tiny_http::Response::from_string(
                r#"{"args": {"msg": "hello"}, "headers": {}}"#,
            ).with_header(json_header.clone())).unwrap();

            let mut request = server.recv_timeout(std::time::Duration::from_secs(10)).unwrap().unwrap();
            assert_eq!(request.url(), "/post");
            let mut body = Vec::new();
            request.as_reader().read_to_end(&mut body).unwrap();
            assert!(!body.is_empty());
            request.respond(tiny_http::Response::from_string(
                r#"{"args": {}, "headers": {}}"#,
            ).with_header(json_header.clone())).unwrap();

            let request = server.recv_timeout(std::time::Duration::from_secs(10)).unwrap().unwrap();
            assert_eq!(request.url(), "/headers");
            let mut custom = None;
            for header in request.headers() {
                if header.field.equiv("X-Test") { custom = Some(header.value.as_str().to_string()); }
            }
            assert_eq!(custom.as_deref(), Some("Value"));
            let payload = serde_json::json!({ "args": {}, "headers": { "X-Test": custom } }).to_string();
            request.respond(tiny_http::Response::from_string(payload).with_header(json_header)).unwrap();

            assert!(server.recv_timeout(std::time::Duration::from_millis(50)).unwrap().is_none());
        });
        run_feature_file("test_json_http.xcx");
        worker.join().unwrap();
        unsafe { std::env::remove_var("XCX_TEST_HTTP_ORIGIN"); }
    }
    #[test] fn feat_fibers() { run_feature_file("test_fibers.xcx"); }
    #[test] fn feat_fiber_global_mutation() { run_feature_file("fiber_test.xcx"); }
    #[test]
    #[serial]
    fn feat_all_elements() {
        let artifacts = artifacts::ArtifactDirectory::new("feat_all_elements");
        let peer = http_client_peer::HttpClientPeer::start();
        let mut command = fixture_process::xcx(&feature_dir().join("test_all_elements.xcx"));
        command.env("XCX_HTTP_ALL_ELEMENTS_ORIGIN", &peer.base);
        let result = fixture_process::FixtureProcess::spawn(command, &artifacts, "feature").wait();

        assert!(result.status.success(), "{result:?}");
        assert!(!result.stdout.contains("FAIL:") && !result.stderr.contains("FAIL:"), "{result:?}");
        assert!(result.stdout.lines().any(|line| line.trim() == "ALL ELEMENT TESTS PASSED"), "{result:?}");
        artifacts.complete();
    }
    #[test] fn feat_settest() { run_feature_file("settest.xcx"); }
    #[test] fn feat_map_to_json() { run_feature_file("test_map_to_json.xcx"); }
    #[test] fn feat_random_array() { run_feature_file("test_random_array.xcx"); }
    #[test] fn feat_to_json() { run_feature_file("test_to_json.xcx"); }
    #[test] fn feat_string_split() { run_feature_file("test_string_split.xcx"); }
    #[test] fn feat_empty_set() { run_feature_file("test_empty_set.xcx"); }
    #[test] fn feat_store_extension() { run_feature_file("store_extension.xcx"); }
    #[test] fn feat_perf() { run_feature_file("test_perf.xcx"); }
}


// ─────────────────────────────────────────────────────────────────────────────
// 15. RANDOM SUITE — Random number generation
// ─────────────────────────────────────────────────────────────────────────────

mod random_suite {
    use super::*;

    #[test] fn rand_basics() { run_random_file("01_basics.xcx"); }
    #[test] fn rand_assertions() { run_random_file("02_assertions.xcx"); }
}

mod smoke_suite {
    use super::*;

    #[test] fn collections_smoke() { run_smoke_file("collections_smoke.xcx"); }
}

#[test]
#[serial]
fn http_client_basic() {
    let artifacts = artifacts::ArtifactDirectory::new("http_client_basic");
    for (mode, flag) in [("jit", "--threshold=1"), ("interpreter", "--no-jit")] {
        let peer = http_client_peer::HttpClientPeer::start();
        let mut command = fixture_process::xcx(&test_dir().join("23_http_client.xcx"));
        command.arg(flag).env("XCX_HTTP_BASIC_ORIGIN", &peer.base);
        let result = fixture_process::FixtureProcess::spawn(command, &artifacts, mode).wait();
        assert!(result.status.success(), "{mode}: {result:?}");
        assert!(result.stderr.is_empty(), "{mode}: {result:?}");
        assert_eq!(result.stdout.trim(), "HTTP client checks passed", "{mode}");
    }
    artifacts.complete();
}

#[test]
fn http_server_syntax() {
    let path = test_dir().join("23_http_server.xcx");
    let source = std::fs::read_to_string(&path).unwrap();
    let mut parser = Parser::new(&source);
    let program = parser.parse_program();
    assert!(!parser.has_error);
    let mut interner = parser.into_interner();
    let mut expander = Expander::new(&mut interner);
    let mut program = expander.expand(program, &test_dir()).unwrap();
    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let errors = checker.check(&mut program, &mut symbols);
    assert!(errors.is_empty());
}

#[test]
#[serial]
fn http_client_suite() {
    let path = test_dir().join("http_client_suite.xcx");
    let fixture = std::fs::read_to_string(path).unwrap();
    for disable_jit in [false, true] {
        let peer = http_client_peer::HttpClientPeer::start();
        let source = format!("s: http_suite_base = {}; s: http_disconnected_base = {}; s: http_disconnected_localhost = {};\n{}",
            serde_json::to_string(&peer.base).unwrap(),
            serde_json::to_string(&peer.disconnected).unwrap(),
            serde_json::to_string(&peer.disconnected_localhost).unwrap(), fixture);
        run_source_with_dir_opts(&source, None, disable_jit);
        peer.assert_received_requests();
    }
}

#[test]
fn http_server_suite() {
    http_server::exercise(&test_dir());
}

#[test] fn edge_cases() { run_file("edge_cases.xcx"); }
#[test] fn jit_multi_return_with_jit() { run_file_opts("jit_multi_return.xcx", false); }
#[test] fn jit_multi_return_without_jit() { run_file_opts("jit_multi_return.xcx", true); }

#[test] fn recent_features() { run_file("recent_features.xcx"); }
#[test] fn terminal_run() { run_file("terminal_run.xcx"); }

// ─────────────────────────────────────────────────────────────────────────────
// 16. SQL SUITE — Database operations and cleanup
// ─────────────────────────────────────────────────────────────────────────────

mod sql_suite {
    use super::*;

    #[test] fn sql_basic() { run_sql_file("sql_basic.xcx"); }
    #[test] fn sql_exec() { run_sql_file("sql_exec.xcx"); }
    #[test] fn sql_queryraw() { run_sql_file("sql_queryraw.xcx"); }
    #[test] fn sql_schema() { run_sql_file("sql_schema.xcx"); }
    #[test] fn sql_tojson() { run_sql_file("sql_tojson.xcx"); }
    #[test] fn sql_transactions() { run_sql_file("sql_transactions.xcx"); }
    #[test] fn sql_where_advanced() { run_sql_file("sql_where_advanced.xcx"); }
    #[test] fn sql_push() { run_sql_file("sql_push.xcx"); }
    #[test] fn sql_save() { run_sql_file("sql_save.xcx"); }
    #[test]
    fn sql_save_missing_pk_error() {
        expect_runtime_error_file(&sql_dir().join("sql_save_no_pk.xcx"), "R410: Save (upsert) requires a primary key", None);
    }
}

