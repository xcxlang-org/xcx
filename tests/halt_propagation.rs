use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use xcx::compiler::Compiler;
use xcx::frontend::parser::Parser;
use xcx::sema::{Checker, SymbolTable};
use xcx::vm::VM;

pub mod common;

const MODES: &[&[&str]] = &[
    &["--threshold=1"],
    &["--no-jit"],
    &["--threshold=1", "--no-inline"],
    &["--no-jit", "--no-inline"],
];

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/runtime").join(name)
}

fn assert_uncaught(name: &str, expected_stdout: &str, message: &str) {
    for flags in MODES {
        let output = common::run_file(&fixture(name), flags);
        assert_eq!(output.code, Some(1), "{flags:?}: {}\n{}", output.stdout, output.stderr);
        assert_eq!(common::normalize(&output.stdout).replace('\r', ""), expected_stdout, "{flags:?}");
        assert!(output.stderr.contains(message), "{flags:?}: {}", output.stderr);
        assert!(output.stderr.contains("Process failed with 1 errors."), "{flags:?}: {}", output.stderr);
        assert!(!output.stderr.contains("Falling back to the interpreter"), "{flags:?}: {}", output.stderr);
    }
}

#[test]
fn uncaught_user_halts_abort_every_calling_frame() {
    assert_uncaught("halt_propagation_user.xcx", "BEFORE\n", "explicit failure");
}

#[test]
fn uncaught_builtin_halts_abort_every_calling_frame() {
    assert_uncaught("halt_propagation_builtin.xcx", "BEFORE\n", "R303:");
}

#[test]
fn an_uncaught_reraise_is_counted_once_and_stops_the_script() {
    assert_uncaught("halt_propagation_reraise.xcx", "CAUGHT=explicit failure\n", "reraised: explicit failure");
}

#[test]
fn explicit_recovery_can_suspend_and_resume_without_failing_the_script() {
    for flags in MODES {
        let output = common::run_file(&fixture("halt_propagation_recovery.xcx"), flags);
        assert_eq!(output.code, Some(0), "{flags:?}: {}\n{}", output.stdout, output.stderr);
        assert_eq!(common::normalize(&output.stdout).replace('\r', ""),
            "CAUGHT=explicit failure\nSUSPENDED\nVALUE=7\nCOMPLETE\n", "{flags:?}");
        assert!(!output.stderr.contains("Process failed"), "{flags:?}: {}", output.stderr);
    }
}

#[test]
fn an_outer_recovery_arm_handles_an_inner_reraise() {
    for flags in MODES {
        let output = common::run_file(&fixture("halt_propagation_nested_recovery.xcx"), flags);
        assert_eq!(output.code, Some(0), "{flags:?}: {}\n{}", output.stdout, output.stderr);
        assert_eq!(common::normalize(&output.stdout).replace('\r', ""),
            "CAUGHT=wrapped: explicit failure\nVALUE=7\nCOMPLETE\n", "{flags:?}");
        assert!(!output.stderr.contains("Process failed"), "{flags:?}: {}", output.stderr);
    }
}

#[test]
fn unwinding_releases_owned_values_without_assigning_a_default_result() {
    for disable_jit in [false, true] {
        let source = std::fs::read_to_string(fixture("halt_propagation_ownership.xcx")).unwrap();
        let mut parser = Parser::new(&source);
        let mut program = parser.parse_program();
        assert!(!parser.has_error);
        let mut interner = parser.into_interner();
        let errors = Checker::new(&interner).check(&mut program, &mut SymbolTable::new());
        assert!(errors.is_empty(), "{errors:?}");
        let mut compiler = Compiler::new();
        compiler.disable_inline = true;
        let compiled = compiler.try_compile_owned(&program, &mut interner).unwrap();
        let input_slot = compiler.globals[&interner.intern("shared_payload")];
        let result_slot = compiler.globals[&interner.intern("failed_result")];
        let unreachable_slot = compiler.globals[&interner.intern("unreachable_result")];
        let mut runtime = VM::new();
        runtime.jit_threshold = 1;
        runtime.disable_jit.store(disable_jit, Ordering::Release);
        let vm = Arc::new(runtime);
        assert!(vm.run_compiled(compiled).is_none());
        assert_eq!(vm.error_count.load(Ordering::Acquire), 1);
        assert!(vm.get_global(result_slot).is_bool_false());
        assert!(vm.get_global(unreachable_slot).is_bool_false());
        let input = vm.get_global(input_slot).as_string();
        assert_eq!(input.data, b"shared payload");
        let observed = Arc::downgrade(&input);
        drop(input);
        drop(vm);
        assert!(observed.upgrade().is_none(), "unwinding retained its input: disable_jit={disable_jit}");
    }
}
