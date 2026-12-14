use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use xcx::compiler::Compiler;
use xcx::frontend::parser::Parser;
use xcx::sema::{Checker, SymbolTable};
use xcx::vm::{SharedContext, VM};

pub mod common;

const MODES: &[&[&str]] = &[&[], &["--no-jit"], &["--no-inline"], &["--no-jit", "--no-inline"]];

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/runtime").join(name)
}

fn tally(name: &str, disable_jit: bool) -> usize {
    let source = std::fs::read_to_string(fixture(name)).unwrap();
    std::thread::Builder::new().stack_size(64 * 1024 * 1024).spawn(move || {
        let mut parser = Parser::new(&source);
        let mut program = parser.parse_program();
        assert!(!parser.has_error);
        let mut interner = parser.into_interner();
        let errors = Checker::new(&interner).check(&mut program, &mut SymbolTable::new());
        assert!(errors.is_empty(), "{errors:?}");
        let (chunk, constants, functions) = Compiler::new().compile(&program, &mut interner);
        let vm = Arc::new(VM::new());
        vm.disable_jit.store(disable_jit, Ordering::Release);
        vm.run(Arc::new(chunk), SharedContext { constants, functions, http_req: None }, &[]);
        vm.error_count.load(Ordering::SeqCst)
    }).unwrap().join().unwrap()
}

#[test]
fn interleaved_suspended_arms_can_call_hot_functions_before_and_after_yield() {
    let expected = concat!(
        "FIRST:CAUGHT=Map key not found in .get()\nFIRST:BEFORE=7\n",
        "SECOND:CAUGHT=Map key not found in .get()\nSECOND:BEFORE=7\n",
        "FIRST:AFTER=7\nSECOND:AFTER=7\nCOMPLETE\n",
    );
    for flags in MODES {
        let result = common::run_file(&fixture("halt_recovery_suspended_calls.xcx"), flags);
        assert_eq!(result.code, Some(0), "{flags:?}: {}\n{}", result.stdout, result.stderr);
        assert_eq!(common::normalize(&result.stdout).replace('\r', ""), expected, "{flags:?}");
        assert_eq!(result.stderr.matches("Map key not found in .get()").count(), 2, "{flags:?}: {}", result.stderr);
        assert!(!result.stderr.contains("Process failed"), "{flags:?}: {}", result.stderr);
    }
}

#[test]
fn a_new_halt_after_a_valid_compiled_call_propagates_without_an_extra_tally() {
    for flags in MODES {
        let result = common::run_file(&fixture("halt_recovery_call_reraise.xcx"), flags);
        assert_eq!(result.code, Some(1), "{flags:?}: {}\n{}", result.stdout, result.stderr);
        assert_eq!(common::normalize(&result.stdout).replace('\r', ""), "VALID=7\n", "{flags:?}");
        assert!(result.stderr.contains("reraised: Map key not found in .get()"), "{flags:?}: {}", result.stderr);
        assert!(result.stderr.contains("Process failed with 1 errors."), "{flags:?}: {}", result.stderr);
    }
}

#[test]
fn recovered_calls_clear_tallies_and_reraises_retain_exactly_one() {
    for disable_jit in [false, true] {
        assert_eq!(tally("halt_recovery_compiled_call.xcx", disable_jit), 0);
        assert_eq!(tally("halt_recovery_suspended_calls.xcx", disable_jit), 0);
        assert_eq!(tally("halt_recovery_call_reraise.xcx", disable_jit), 1);
    }
}

#[test]
fn hot_template_functions_can_be_reused_inside_recovery_arms() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mail/template_hot_recovery_call.xcx");
    for flags in MODES {
        let result = common::run_file(&path, flags);
        assert_eq!(result.code, Some(0), "{flags:?}: {}\n{}", result.stdout, result.stderr);
        assert_eq!(common::normalize(&result.stdout).replace('\r', ""), "CAUGHT=R607: mail template path does not exist\nREUSED=ready\nCOMPLETE\n", "{flags:?}");
        assert!(result.stderr.contains("R607:"), "{flags:?}: {}", result.stderr);
        assert!(!result.stderr.contains("Process failed"), "{flags:?}: {}", result.stderr);
    }
}
