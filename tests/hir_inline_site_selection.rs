use xcx::compiler::Compiler;
use xcx::frontend::parser::Parser;
use xcx::sema::{Checker, SymbolTable};
use xcx::vm::opcode::OpCode;

const SOURCE: &str = include_str!("fixtures/runtime/inline_call_site_selection.xcx");

fn ordinary_calls(disable_inline: bool) -> Vec<String> {
    let mut parser = Parser::new(SOURCE);
    let mut program = parser.parse_program();
    assert!(!parser.has_error);
    let mut interner = parser.into_interner();
    let errors = Checker::new(&interner).check(&mut program, &mut SymbolTable::new());
    assert!(errors.is_empty(), "{errors:?}");

    let mut compiler = Compiler::new();
    compiler.disable_inline = disable_inline;
    let compiled = compiler.try_compile_owned(&program, &mut interner).unwrap();
    let functions = compiled.functions();
    let chooser = functions.iter().find(|function| function.name == "choose_order").unwrap();
    chooser.bytecode.iter().filter_map(|instruction| match instruction {
        OpCode::Call { func_idx, .. } => Some(functions[*func_idx as usize].name.clone()),
        _ => None,
    }).collect()
}

#[test]
fn a_rejected_inline_site_does_not_block_a_fitting_site_in_either_order() {
    assert_eq!(ordinary_calls(true), ["wide", "small", "small", "wide"]);
    assert_eq!(ordinary_calls(false), ["wide", "wide"]);
}
