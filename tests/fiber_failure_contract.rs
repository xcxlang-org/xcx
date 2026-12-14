use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use xcx::compiler::Compiler;
use xcx::frontend::parser::Parser;
use xcx::sema::{Checker, SymbolTable};
use xcx::vm::{SharedContext, VM};

pub mod common;

const MODES: &[&[&str]] = &[
    &[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"],
];

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn error_count(name: &str, disable_jit: bool) -> usize {
    let source = std::fs::read_to_string(fixture(name)).unwrap();
    std::thread::Builder::new().stack_size(64 * 1024 * 1024).spawn(move || {
        let mut parser = Parser::new(&source);
        let mut program = parser.parse_program();
        assert!(!parser.has_error);
        let mut interner = parser.into_interner();
        let mut checker = Checker::new(&interner);
        let errors = checker.check(&mut program, &mut SymbolTable::new());
        assert!(errors.is_empty(), "{errors:?}");
        let (chunk, constants, functions) = Compiler::new().compile(&program, &mut interner);
        let vm = Arc::new(VM::new());
        vm.disable_jit.store(disable_jit, Ordering::Release);
        vm.run(Arc::new(chunk), SharedContext { constants, functions, http_req: None }, &[]);
        vm.error_count.load(Ordering::SeqCst)
    }).unwrap().join().unwrap()
}

#[test]
fn void_fibers_reject_value_yields_in_statements_and_expressions() {
    for flags in MODES {
        let mut arguments = flags.to_vec();
        arguments.push("--check");
        let output = common::run_file(&fixture("diagnostics/void_fiber_value_yields.xcx"), &arguments);
        assert_eq!(output.code, Some(1), "{}\n{}", output.stdout, output.stderr);
        assert_eq!(output.stdout.matches("[S209]").count(), 4, "{}\n{}", output.stdout, output.stderr);
    }
}

#[test]
fn uncaught_fiber_halts_count_once_and_fail_the_process() {
    for disable_jit in [false, true] {
        assert_eq!(error_count("runtime/fiber_unhandled_error.xcx", disable_jit), 1);
    }
    for flags in MODES {
        let output = common::run_file(&fixture("runtime/fiber_unhandled_error.xcx"), flags);
        assert_eq!(output.code, Some(1), "{flags:?}: {}\n{}", output.stdout, output.stderr);
        assert!(output.stdout.contains("RESUMED"), "{}", output.stdout);
        assert!(!output.stdout.contains("UNREACHABLE"), "{}", output.stdout);
        assert_eq!(output.stderr.matches("unhandled fiber failure").count(), 1, "{}", output.stderr);
    }
}

#[test]
fn suspended_recovery_arms_clear_explicit_and_builtin_error_tallies() {
    for disable_jit in [false, true] {
        assert_eq!(error_count("runtime/fiber_recovered_errors.xcx", disable_jit), 0);
    }
    for flags in MODES {
        let output = common::run_file(&fixture("runtime/fiber_recovered_errors.xcx"), flags);
        assert!(output.ok(), "{flags:?}: {}\n{}", output.stdout, output.stderr);
        for expected in ["EXPLICIT=explicit failure", "EXPLICIT_RESUMED", "BUILTIN=Map key not found", "BUILTIN_RESUMED", "COMPLETE"] {
            assert!(output.stdout.contains(expected), "{flags:?}: {}", output.stdout);
        }
        assert!(!output.stdout.contains("UNREACHABLE"), "{}", output.stdout);
    }
}
