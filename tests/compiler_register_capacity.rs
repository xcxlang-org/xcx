use std::fmt::Write;
use std::sync::Arc;
use xcx::compiler::{Compiler, FunctionCompiler};
use xcx::compiler::registers::{RegisterWindow, REGISTER_LIMIT};
use xcx::frontend::parser::Parser;
use xcx::sema::{Checker, SymbolTable};
use xcx::vm::object::StringObj;
use xcx::vm::opcode::Chunk;
use xcx::vm::value::Value;

fn program(source: &str) -> (xcx::frontend::ast::Program, xcx::intern::Interner) {
    let mut parser = Parser::new(source);
    let mut syntax = parser.parse_program();
    assert!(!parser.has_error);
    let interner = parser.into_interner();
    let errors = Checker::new(&interner).check(&mut syntax, &mut SymbolTable::new());
    assert!(errors.is_empty(), "{errors:?}");
    (syntax, interner)
}

fn local_function(count: usize) -> String {
    let mut source = String::from("func dense_locals(-> i) {\n");
    for index in 0..count { writeln!(source, "i: local_{index} = {index};").unwrap(); }
    source.push_str("return local_0;\n}\n>! dense_locals();\n");
    source
}

#[test]
fn scalar_allocation_covers_every_register_and_rejects_exhaustion_without_mutation() {
    let mut compiler = FunctionCompiler::new(false, None);
    for slot in 0..REGISTER_LIMIT { assert_eq!(usize::from(compiler.push_reg().unwrap()), slot); }
    assert_eq!(compiler.next_local, REGISTER_LIMIT);
    assert_eq!(compiler.max_locals_used, REGISTER_LIMIT);
    let error = compiler.push_reg().unwrap_err();
    assert!(error.to_string().contains("[S119]"));
    assert_eq!(compiler.next_local, REGISTER_LIMIT);
    assert_eq!(compiler.max_locals_used, REGISTER_LIMIT);
    assert!(compiler.register_at(REGISTER_LIMIT).is_err());
    assert!(compiler.register_at(usize::MAX).is_err());
}

#[test]
fn complete_mail_window_and_expression_scratch_use_the_same_checked_capacity() {
    let mut compiler = FunctionCompiler::new(false, None);
    compiler.next_local = 245;
    let window = compiler.reserve_registers(11).unwrap();
    assert_eq!((window.base(), window.end()), (245, 256));
    assert_eq!(window.register(10).unwrap(), 255);
    assert!(window.register(11).is_err());
    assert!(compiler.push_reg().is_err());
    compiler.next_local = 246;
    assert!(compiler.reserve_registers(11).is_err());
    assert_eq!(compiler.next_local, 246);
    assert!(RegisterWindow::new(usize::MAX, 11).is_err());
    assert!(RegisterWindow::new(0, 0).is_err());
}

#[test]
fn checked_compilation_rejects_unrepresentable_frames_with_a_source_position() {
    for nested in [false, true] {
        let source = local_function(257);
        let source = if nested { format!("if (true) then\n{source}end\n") } else { source };
        let (syntax, mut interner) = program(&source);
        let mut compiler = Compiler::new();
        let error = match compiler.try_compile(&syntax, &mut interner) {
            Err(error) => error,
            Ok(_) => panic!("unrepresentable frame was compiled"),
        };
        assert!(error.to_string().contains("[S119]"));
        assert!(error.span.is_some_and(|span| span.line > 0));
        assert!(compiler.constants.is_empty());
        assert!(compiler.functions.is_empty());
    }
}

#[test]
fn failed_compilation_releases_owned_constants_and_function_defaults() {
    let constant = Arc::new(StringObj::new(b"owned_constant".to_vec()));
    let default = Arc::new(StringObj::new(b"owned_default".to_vec()));
    let (syntax, mut interner) = program(&local_function(257));
    let mut compiler = Compiler::new();
    for _ in 0..32 {
        compiler.constants.push(Value::from_string(Arc::clone(&constant)));
        let mut function = Chunk::new(Vec::new(), Vec::new(), false, 0, "owned_default".into(), 0);
        function.ret_default = Some(Value::from_string(Arc::clone(&default)));
        compiler.functions.push(Arc::new(function));
        assert!(compiler.try_compile(&syntax, &mut interner).is_err());
        assert_eq!(Arc::strong_count(&constant), 1);
        assert_eq!(Arc::strong_count(&default), 1);
        assert!(compiler.constants.is_empty());
        assert!(compiler.functions.is_empty());
        assert!(compiler.globals.is_empty());
        assert!(compiler.func_indices.is_empty());
    }
}

#[test]
fn a_compiler_can_compile_valid_input_after_a_capacity_failure() {
    let mut compiler = Compiler::new();
    let (invalid, mut invalid_interner) = program(&local_function(257));
    assert!(compiler.try_compile(&invalid, &mut invalid_interner).is_err());
    let (valid, mut valid_interner) = program(&local_function(243));
    let (entry, constants, functions) = compiler.try_compile(&valid, &mut valid_interner).unwrap();
    assert!(entry.max_locals <= REGISTER_LIMIT);
    assert!(functions.iter().all(|chunk| chunk.max_locals <= REGISTER_LIMIT));
    for value in constants.iter() { unsafe { value.dec_ref(); } }
    for function in functions.iter() {
        if let Some(value) = function.ret_default { unsafe { value.dec_ref(); } }
    }
}
