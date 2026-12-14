#[cfg(test)]
mod arith;
#[cfg(test)]
mod strings;
#[cfg(test)]
mod jit_http;
#[cfg(test)]
mod collections;
#[cfg(test)]
mod cow;
#[cfg(test)]
mod hardening_ffi;

#[cfg(test)]
use crate::frontend::parser::Parser;
#[cfg(test)]
use crate::sema::{Checker, SymbolTable};
#[cfg(test)]
use crate::compiler::compiler::Compiler as XCXCompiler;
#[cfg(test)]
use crate::vm::core::vm::{VM, SharedContext};
#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
fn run(source: &str) -> Arc<VM> {
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();

    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let errors = checker.check(&mut program, &mut symbols);
    assert!(
        errors.is_empty(),
        "Type-check errors in test source:\n{:?}",
        errors
    );

    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&program, &mut interner);

    let vm = Arc::new(VM::new());
    let ctx = SharedContext {
        constants,
        functions,
        http_req: None
    };
    vm.clone().run(Arc::new(main_chunk), ctx, &[]);
    vm
}

#[cfg(test)]
fn assert_int(vm: &Arc<VM>, idx: usize, expected: i64, msg: &str) {
    let v = vm.get_global(idx);
    if v.is_int() {
        assert_eq!(v.as_i64(), expected, "{}", msg);
    } else {
        panic!("{}: expected Int({}), got {:?}", msg, expected, v);
    }
}

#[cfg(test)]
fn assert_bool(vm: &Arc<VM>, idx: usize, expected: bool, msg: &str) {
    let v = vm.get_global(idx);
    if v.is_bool() {
        assert_eq!(v.as_bool(), expected, "{}", msg);
    } else {
        panic!("{}: expected Bool({}), got {:?}", msg, expected, v);
    }
}

#[cfg(test)]
fn assert_float(vm: &Arc<VM>, idx: usize, expected: f64, msg: &str) {
    let v = vm.get_global(idx);
    if v.is_float() {
        assert!((v.as_f64() - expected).abs() < 1e-9, "{}: expected {}, got {}", msg, expected, v.as_f64());
    } else {
        panic!("{}: expected Float({}), got {:?}", msg, expected, v);
    }
}
