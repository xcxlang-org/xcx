use std::path::Path;
use std::process::Command;
use xcx::compiler::Compiler;
use xcx::frontend::parser::Parser;
use xcx::hir::lower::lower_func;
use xcx::frontend::ast::StmtKind;
use xcx::sema::{Checker, SymbolTable};
use xcx::vm::opcode::OpCode;

const FIXTURE: &str = "tests/fixtures/runtime/hir_branch_register_reuse.xcx";
const SOURCE: &str = include_str!("fixtures/runtime/hir_branch_register_reuse.xcx");

#[test]
fn mutually_exclusive_branches_share_slots_after_inlining() {
    let mut parser = Parser::new(SOURCE);
    let mut program = parser.parse_program();
    assert!(!parser.has_error);
    let mut interner = parser.into_interner();
    let errors = Checker::new(&interner).check(&mut program, &mut SymbolTable::new());
    assert!(errors.is_empty(), "{errors:?}");

    for disable_inline in [false, true] {
        let mut compiler = Compiler::new();
        compiler.disable_inline = disable_inline;
        let compiled = compiler.try_compile_owned(&program, &mut interner).unwrap();
        let declaration = program.stmts.iter().find_map(|stmt| match &stmt.kind {
            StmtKind::FunctionDef { name, params, return_type, body } if interner.lookup(*name) == "branch_total" => {
                Some(lower_func(*name, params, return_type.as_deref(), body, false, &compiler.func_indices, &compiler.globals))
            }
            _ => None,
        }).unwrap();
        assert!(declaration.locals.len() > 256);
        let chunk = compiled.functions().iter().find(|chunk| chunk.name == "branch_total").unwrap();
        assert!(chunk.max_locals < 128, "{}", chunk.max_locals);
        let calls = chunk.bytecode.iter().filter(|instruction| matches!(instruction, OpCode::Call { .. })).count();
        assert_eq!(calls, if disable_inline { 3 } else { 0 });
    }

    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join(FIXTURE);
    for flags in [&[][..], &["--no-inline"][..], &["--no-jit"][..], &["--threshold=1"][..]] {
        let output = Command::new(env!("CARGO_BIN_EXE_xcx")).arg(&source).args(flags).output().unwrap();
        assert!(output.status.success() && output.stderr.is_empty(), "{flags:?}: {output:?}");
        assert_eq!(String::from_utf8(output.stdout).unwrap().replace('\r', ""), "123\n114\n121\n", "{flags:?}");
    }
}
