use xcx::compiler::{CompileContext, Compiler, FunctionCompiler};
use xcx::compiler::compiler::compile_function_helper;
use xcx::frontend::ast::StmtKind;
use xcx::frontend::parser::Parser;
use xcx::hir::compile_hir::compile_hir_to_chunk;
use xcx::hir::lower::lower_func;
use xcx::intern::Interner;
use xcx::sema::{Checker, SymbolTable};
use xcx::vm::opcode::OpCode;

fn context<'a>(compiler: &'a mut Compiler, interner: &'a mut Interner) -> CompileContext<'a> {
    CompileContext {
        constants: &mut compiler.constants,
        string_constants: &mut compiler.string_constants,
        numeric_constants: &mut compiler.numeric_constants,
        functions: &mut compiler.functions,
        func_indices: &compiler.func_indices,
        globals: &compiler.globals,
        global_types: &compiler.global_types,
        interner,
    }
}

#[test]
fn ast_request_bindings_preserve_locals_and_store_registered_globals() {
    let mut parser = Parser::new(r#"
        net.request { url = "http://127.0.0.1/root" } as root_result;
        func ast_pair() {
            net.request { url = "http://127.0.0.1/first" } as first_result;
            net.request { url = "http://127.0.0.1/second" } as second_result;
            >! first_result.body;
            >! second_result.body;
        }
    "#);
    let mut program = parser.parse_program();
    assert!(!parser.has_error);
    let mut interner = parser.into_interner();
    let errors = Checker::new(&interner).check(&mut program, &mut SymbolTable::new());
    assert!(errors.is_empty(), "{errors:?}");
    let mut compiler = Compiler::new();
    let root = interner.intern("root_result");
    compiler.globals.insert(root, 9);
    let mut entry = FunctionCompiler::new(true, None);
    entry.compile_stmt(&program.stmts[0], &mut context(&mut compiler, &mut interner)).unwrap();
    assert!(entry.bytecode.iter().any(|opcode| matches!(opcode, OpCode::SetVar { idx: 9, .. })));
    assert!(!entry.scopes[0].contains_key(&root));
    assert_eq!(entry.next_local, 0);
    let StmtKind::FunctionDef { params, body, .. } = &program.stmts[1].kind else { panic!("function fixture") };
    let chunk = compile_function_helper(params, body, false, &mut context(&mut compiler, &mut interner), "ast_pair".into()).unwrap();
    let destinations = chunk.bytecode.iter().filter_map(|opcode| match opcode {
        OpCode::HttpRequest { dst, .. } => Some(*dst), _ => None,
    }).collect::<Vec<_>>();
    assert_eq!(destinations.len(), 2);
    assert_ne!(destinations[0], destinations[1]);
    assert!(!chunk.bytecode.iter().any(|opcode| matches!(opcode, OpCode::SetVar { .. })));
}

#[test]
fn request_global_visibility_follows_source_order() {
    let mut parser = Parser::new(r#"
        func before_binding() {
            net.request { url = "http://127.0.0.1/local" } as scoped_response;
            >! scoped_response.body;
        }
        net.request { url = "http://127.0.0.1/global" } as scoped_response;
        func after_binding() {
            >! scoped_response.body;
        }
    "#);
    let mut program = parser.parse_program();
    assert!(!parser.has_error);
    let mut interner = parser.into_interner();
    let errors = Checker::new(&interner).check(&mut program, &mut SymbolTable::new());
    assert!(errors.is_empty(), "{errors:?}");
    let mut compiler = Compiler::new();
    compiler.disable_inline = true;
    let (entry, _, functions) = compiler.try_compile(&program, &mut interner).unwrap();
    let name = interner.intern("scoped_response");
    let slot = compiler.globals[&name] as u32;
    assert_ne!(slot, 0);
    assert!(entry.bytecode.iter().any(|opcode| matches!(opcode, OpCode::SetVar { idx, .. } if *idx == slot)));
    let before = functions.iter().find(|chunk| chunk.name == "before_binding").unwrap();
    assert!(!before.bytecode.iter().any(|opcode| matches!(opcode, OpCode::GetVar { .. } | OpCode::SetVar { .. })));
    let after = functions.iter().find(|chunk| chunk.name == "after_binding").unwrap();
    assert!(after.bytecode.iter().any(|opcode| matches!(opcode, OpCode::GetVar { idx, .. } if *idx == slot)));
}

#[test]
fn missing_global_request_target_is_a_diagnostic_instead_of_slot_zero() {
    let mut parser = Parser::new(r#"
        func store_response() {
            net.request { url = "http://127.0.0.1/" } as shared_response;
        }
    "#);
    let program = parser.parse_program();
    assert!(!parser.has_error);
    let mut interner = parser.into_interner();
    let mut compiler = Compiler::new();
    let target = interner.intern("shared_response");
    compiler.globals.insert(target, 7);
    let StmtKind::FunctionDef { name, params, body, .. } = &program.stmts[0].kind else { panic!("function fixture") };
    let hir = lower_func(*name, params, None, body, false, &compiler.func_indices, &compiler.globals);
    compiler.globals.remove(&target);
    let error = match compile_hir_to_chunk(&hir, false, &mut context(&mut compiler, &mut interner), "store_response".into(), 0) {
        Ok(_) => panic!("missing global request target compiled successfully"),
        Err(error) => error,
    };
    assert_eq!(error.to_string(), "[S101] Undefined variable: shared_response");
    assert_eq!(error.span, Some(body[0].span));
}
