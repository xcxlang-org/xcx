use std::sync::Arc;
use std::sync::atomic::Ordering;
use xcx::compiler::Compiler;
use xcx::frontend::parser::Parser;
use xcx::sema::{Checker, SymbolTable};
use xcx::vm::VM;

#[test]
fn ast_compilation_excludes_completion_values_with_and_without_native_execution() {
    for disable_jit in [true, false] {
        let mut parser = Parser::new(include_str!("fixtures/runtime/fiber_iteration_completion.xcx"));
        let mut program = parser.parse_program();
        assert!(!parser.has_error);
        let mut interner = parser.into_interner();
        let errors = Checker::new(&interner).check(&mut program, &mut SymbolTable::new());
        assert!(errors.is_empty(), "{errors:?}");
        let mut compiler = Compiler::new();
        let compiled = compiler.try_compile_owned(&program, &mut interner).unwrap();
        let lookup = |name: &str| *compiler.globals.iter()
            .find(|(symbol, _)| interner.lookup(**symbol) == name).expect("compiled global").1;
        let collected = lookup("collected");
        let delegated = lookup("delegated_items");
        let visits = lookup("visits");
        let mut runtime = VM::new();
        runtime.jit_threshold = 1;
        runtime.disable_jit.store(disable_jit, Ordering::Release);
        let vm = Arc::new(runtime);
        let result = vm.run_compiled(compiled);
        if let Some(value) = result { unsafe { value.dec_ref(); } }
        assert_eq!(vm.error_count.load(Ordering::Acquire), 0);
        assert_eq!(vm.get_global(visits).as_i64(), 0);
        for index in [collected, delegated] {
            let array = vm.get_global(index).as_array();
            let values: Vec<_> = array.read().elements.iter().map(|value| value.as_i64()).collect();
            assert_eq!(values, [0, 7]);
        }
    }
}
