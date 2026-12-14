use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use xcx::compiler::compiler::compile_function_helper;
use xcx::compiler::{CompileContext, Compiler};
use xcx::frontend::ast::StmtKind;
use xcx::frontend::parser::Parser;
use xcx::sema::{Checker, SymbolTable};
use xcx::vm::opcode::OpCode;
use xcx::vm::{SharedContext, VM};

pub mod common;

const SOURCE: &str = include_str!("fixtures/runtime/fractional_while_conditions.xcx");
const EXPECTED: &[i64] = &[2, 3, 2, 3, 8, 3, 3, 2, 4, 4];

#[test]
fn fractional_and_mixed_while_conditions_preserve_the_original_comparison() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/runtime/fractional_while_conditions.xcx");
    for flags in [
        vec!["--threshold=1"],
        vec!["--no-jit"],
        vec!["--threshold=1", "--no-inline"],
        vec!["--no-jit", "--no-inline"],
    ] {
        let output = common::run_file(&fixture, &flags);
        assert_eq!(output.code, Some(0), "{flags:?}: {}\n{}", output.stdout, output.stderr);
        assert!(output.stderr.is_empty(), "{flags:?}: {}", output.stderr);
        let actual: Vec<i64> = output.stdout.lines().map(|line| line.trim().parse().unwrap()).collect();
        assert_eq!(actual, EXPECTED, "{flags:?}");
    }
}

#[test]
fn ast_compilation_preserves_fractional_bounds_and_integer_loop_fusion() {
    let mut parser = Parser::new(SOURCE);
    let mut program = parser.parse_program();
    assert!(!parser.has_error);
    let mut interner = parser.into_interner();
    let errors = Checker::new(&interner).check(&mut program, &mut SymbolTable::new());
    assert!(errors.is_empty(), "{errors:?}");
    let mut expected = EXPECTED.iter();
    for statement in &program.stmts {
        let StmtKind::FunctionDef { name, params, body, .. } = &statement.kind else { continue };
        let name = interner.lookup(*name).to_string();
        let reference = *expected.next().unwrap();
        for disable_jit in [true, false] {
            let mut constants = Vec::new();
            let mut string_constants = HashMap::new();
            let mut numeric_constants = HashMap::new();
            let mut functions = Vec::new();
            let indices = HashMap::new();
            let globals = HashMap::new();
            let global_types = HashMap::new();
            let mut context = CompileContext {
                constants: &mut constants,
                string_constants: &mut string_constants,
                numeric_constants: &mut numeric_constants,
                functions: &mut functions,
                func_indices: &indices,
                globals: &globals,
                global_types: &global_types,
                interner: &mut interner,
            };
            let chunk = compile_function_helper(params, body, false, &mut context, name.clone()).unwrap();
            assert_integer_fusion(&name, &chunk.bytecode);
            let mut runtime = VM::new();
            runtime.jit_threshold = 1;
            runtime.disable_jit.store(disable_jit, Ordering::Release);
            let vm = Arc::new(runtime);
            let value = vm.run(Arc::new(chunk), SharedContext {
                constants: Arc::new(constants), functions: Arc::new(functions), http_req: None,
            }, &[]).expect("numeric loop result");
            assert_eq!(vm.error_count.load(Ordering::Acquire), 0, "{name}");
            assert!(value.is_int(), "{name}");
            assert_eq!(value.as_i64(), reference, "{name}: disable_jit={disable_jit}");
        }
    }
    assert!(expected.next().is_none());
}

fn assert_integer_fusion(name: &str, bytecode: &[OpCode]) {
    let ascending = bytecode.iter().any(|op| matches!(op, OpCode::LoopNext { .. }));
    let descending = bytecode.iter().any(|op| matches!(op, OpCode::LoopPrev { .. }));
    assert_eq!(ascending, name == "integer_ascending", "{name}: {bytecode:?}");
    assert_eq!(descending, name == "integer_descending", "{name}: {bytecode:?}");
}

#[test]
fn hir_compilation_retains_integer_loop_fusion_only_for_integer_operands() {
    let mut parser = Parser::new(SOURCE);
    let mut program = parser.parse_program();
    assert!(!parser.has_error);
    let mut interner = parser.into_interner();
    let errors = Checker::new(&interner).check(&mut program, &mut SymbolTable::new());
    assert!(errors.is_empty(), "{errors:?}");
    let mut compiler = Compiler::new();
    compiler.disable_inline = true;
    let compiled = compiler.try_compile_owned(&program, &mut interner).unwrap();
    assert_eq!(compiled.functions().len(), EXPECTED.len());
    for chunk in compiled.functions() {
        assert_integer_fusion(&chunk.name, &chunk.bytecode);
    }
}
