use super::{assert_int, assert_bool, assert_float};
use crate::frontend::parser::Parser;
use crate::sema::{Checker, SymbolTable};
use crate::compiler::compiler::Compiler as XCXCompiler;
use crate::vm::core::vm::{VM, SharedContext};
use std::sync::Arc;

#[test]
fn test_string_starts_with_true() {
    let source = r#"b: result = "admin@xcx.pl".startsWith("admin");"#;
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();
    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let _ = checker.check(&mut program, &mut symbols);
    let id = interner.intern("result");
    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&program, &mut interner);
    let idx = *compiler.globals.get(&id).expect("Global not found");
    let vm = Arc::new(VM::new());
    let ctx = SharedContext {
        constants,
        functions,
        http_req: None
    };
    vm.clone().run(Arc::new(main_chunk), ctx, &[]);
    assert_bool(&vm, idx, true, "startsWith(\"admin\") should be true");
}

#[test]
fn test_string_starts_with_false() {
    let source = r#"b: result = "xcx@xcx.pl".startsWith("admin");"#;
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();
    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let _ = checker.check(&mut program, &mut symbols);
    let id = interner.intern("result");
    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&program, &mut interner);
    let idx = *compiler.globals.get(&id).expect("Global not found");
    let vm = Arc::new(VM::new());
    let ctx = SharedContext {
        constants,
        functions,
        http_req: None
    };
    vm.clone().run(Arc::new(main_chunk), ctx, &[]);
    assert_bool(&vm, idx, false, "startsWith(\"admin\") should be false");
}

#[test]
fn test_string_ends_with_true() {
    let source = r#"b: result = "main.xcx".endsWith(".xcx");"#;
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();
    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let _ = checker.check(&mut program, &mut symbols);
    let id = interner.intern("result");
    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&program, &mut interner);
    let idx = *compiler.globals.get(&id).expect("Global not found");
    let vm = Arc::new(VM::new());
    let ctx = SharedContext {
        constants,
        functions,
        http_req: None
    };
    vm.clone().run(Arc::new(main_chunk), ctx, &[]);
    assert_bool(&vm, idx, true, "endsWith(\".xcx\") should be true");
}

#[test]
fn test_string_ends_with_false() {
    let source = r#"b: result = "main.xcx".endsWith(".rs");"#;
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();
    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let _ = checker.check(&mut program, &mut symbols);
    let id = interner.intern("result");
    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&program, &mut interner);
    let idx = *compiler.globals.get(&id).expect("Global not found");
    let vm = Arc::new(VM::new());
    let ctx = SharedContext {
        constants,
        functions,
        http_req: None
    };
    vm.clone().run(Arc::new(main_chunk), ctx, &[]);
    assert_bool(&vm, idx, false, "endsWith(\".rs\") should be false");
}

#[test]
fn test_string_to_int_valid() {
    let source = r#"i: result = "42".toInt();"#;
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();
    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let _ = checker.check(&mut program, &mut symbols);
    let id = interner.intern("result");
    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&program, &mut interner);
    let idx = *compiler.globals.get(&id).expect("Global not found");
    let vm = Arc::new(VM::new());
    let ctx = SharedContext {
        constants,
        functions,
        http_req: None
    };
    vm.clone().run(Arc::new(main_chunk), ctx, &[]);
    assert_int(&vm, idx, 42, ".toInt() should return 42");
}

#[test]
fn test_string_to_float_valid() {
    let source = r#"f: result = "3.14".toFloat();"#;
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();
    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let _ = checker.check(&mut program, &mut symbols);
    let id = interner.intern("result");
    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&program, &mut interner);
    let idx = *compiler.globals.get(&id).expect("Global not found");
    let vm = Arc::new(VM::new());
    let ctx = SharedContext {
        constants,
        functions,
        http_req: None
    };
    vm.clone().run(Arc::new(main_chunk), ctx, &[]);
    assert_float(&vm, idx, 3.14, ".toFloat() expected 3.14");
}
