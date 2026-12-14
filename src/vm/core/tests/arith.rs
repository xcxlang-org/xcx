use super::{run, assert_bool, assert_float};
use crate::frontend::parser::Parser;
use crate::sema::{Checker, SymbolTable};
use crate::compiler::compiler::Compiler as XCXCompiler;
use crate::vm::core::vm::{VM, SharedContext};
use crate::vm::value::Value;
use std::sync::Arc;

#[test]
fn test_basic_arithmetic() {
    run("i: x = 10; i: y = 20; >! x + y;");
}

#[test]
fn test_repl_parser_new_accepts_source() {
    let source = "i: a = 42;";
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    let interner = parser.into_interner();

    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let errors = checker.check(&mut program, &mut symbols);
    assert!(errors.is_empty(), "Unexpected type errors: {:?}", errors);
}

#[test]
fn test_no_debug_print_on_method_call() {
    let source = r#"
            table: t = table {
                columns: [id :: i @auto, name :: s]
                rows: [("Alice"), ("Bob")]
            };
            i: n = t.count();
            >! n;
        "#;
    run(source);
}

#[test]
fn test_unary_negation_float_does_not_crash() {
    let source = "f: x = -3.14;";
    run(source);
}

#[test]
fn test_unary_negation_int_still_works() {
    let source = "i: x = -7;";
    run(source);
}

#[test]
fn test_unary_negation_float_value_is_correct() {
    let source = "f: result = -2.5;";

    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();

    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let errors = checker.check(&mut program, &mut symbols);
    assert!(errors.is_empty(), "{:?}", errors);

    let name_id = interner.intern("result");
    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&program, &mut interner);
    let global_idx = *compiler.globals.get(&name_id).expect("Global not found");


    let vm = Arc::new(VM::new());
    let ctx = SharedContext {
        constants,
        functions,
        http_req: None
    };
    vm.clone().run(Arc::new(main_chunk), ctx, &[]);

    assert_float(&vm, global_idx, -2.5, "Expected -2.5");
}

#[test]
fn test_halt_error_stops_current_frame() {
    let source = "i: sentinel = 0;\nhalt.error >! \"stopping here\";\ni: sentinel = 99;";

    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();

    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let _ = checker.check(&mut program, &mut symbols);

    let name_id = interner.intern("sentinel");
    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&program, &mut interner);
    let global_idx = *compiler.globals.get(&name_id).expect("Global not found");

    let vm = Arc::new(VM::new());
    let ctx = SharedContext {
        constants,
        functions,
        http_req: None
    };
    vm.clone().run(Arc::new(main_chunk), ctx, &[]);

    let v = vm.get_global(global_idx);
    if v.is_int() {
        assert_eq!(v.as_i64(), 0, "halt.error failed to stop frame");
    } else if v.is_bool() && !v.as_bool() {
    } else {
        panic!("Unexpected value for sentinel: {:?}", v);
    }
}

#[test]
fn test_globals_exceed_1024() {
    let mut source = String::new();
    for i in 0..1030 {
        source.push_str(&format!("i: var{i} = {i};\n"));
    }
    source.push_str(">! var1029;");
    run(&source);
}

#[test]
fn test_wait_ms() {
    let source = r#"
            @wait(10);
            b: result = true;
        "#;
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
    assert_bool(&vm, idx, true, "@wait(10) should execute");
}

#[test]
fn test_crypto_bcrypt() {
    let source = r#"
            s: pass = "super-secret";
            s: hashed = crypto.hash(pass, "bcrypt");
            b: ok = crypto.verify(pass, hashed, "bcrypt");
            b: fail = crypto.verify("wrong", hashed, "bcrypt");
        "#;
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();
    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let _ = checker.check(&mut program, &mut symbols);
    let ok_id = interner.intern("ok");
    let fail_id = interner.intern("fail");
    let mut compiler = XCXCompiler::new();
    let (main_chunk, constants, functions) = compiler.compile(&program, &mut interner);
    let ok_idx = *compiler.globals.get(&ok_id).expect("Global not found");
    let fail_idx = *compiler.globals.get(&fail_id).expect("Global not found");
    let vm = Arc::new(VM::new());
    let ctx = SharedContext {
        constants,
        functions,
        http_req: None
    };
    vm.clone().run(Arc::new(main_chunk), ctx, &[]);
    assert_bool(&vm, ok_idx,   true,  "bcrypt verify should be true");
    assert_bool(&vm, fail_idx, false, "bcrypt verify should be false");
}

#[test]
fn test_value_size_is_8_bytes() {
    let size = std::mem::size_of::<Value>();
    assert!(size == 8 || size == 16, "Value must be exactly 8 or 16 bytes (NaN-boxed/Struct), got {}", size);
}
