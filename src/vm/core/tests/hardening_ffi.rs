use crate::frontend::parser::Parser;
use crate::sema::{Checker, SymbolTable};
use crate::compiler::compiler::Compiler as XCXCompiler;
use crate::vm::core::vm::{VM, SharedContext};
use crate::vm::core::executor::Executor;
use crate::vm::value::Value;
use crate::vm::object::TableObj;
use crate::vm::opcode::MethodKind;
use parking_lot::RwLock;
use std::sync::Arc;

#[test]
fn dispatch_failure_without_raise_leaves_diagnosed_halt() {
    let source = "i: x = 1;";
    let mut parser = Parser::new(source);
    let mut program = parser.parse_program();
    let mut interner = parser.into_interner();
    let mut checker = Checker::new(&interner);
    let mut symbols = SymbolTable::new();
    let errors = checker.check(&mut program, &mut symbols);
    assert!(errors.is_empty(), "fixture source must type-check: {:?}", errors);
    let mut compiler = XCXCompiler::new();
    let (_main_chunk, constants, functions) = compiler.compile(&program, &mut interner);
    let vm = Arc::new(VM::new());
    let ctx = Arc::new(SharedContext { constants, functions, http_req: None });
    let mut exec = Executor::new(vm.clone(), ctx);

    let table = Value::from_table(Arc::new(RwLock::new(TableObj {
        table_name: "t".to_string(),
        columns: Vec::new(),
        rows: Vec::new(),
        sql_binding: None,
        sql_where: None,
        pending_op: None,
    })));
    let join_kind = MethodKind::Join as u8;
    let result = unsafe { exec.dispatch_method(table, join_kind, &[], None) };
    assert!(result.is_err(), "join with no args must fail dispatch");
    assert!(
        exec.halt_state.is_some(),
        "a dispatch failure must always leave a diagnosed halt"
    );
}
