use crate::vm::opcode::{OpCode, TypeTag};
use crate::vm::value::Value;
use crate::compiler::{FunctionCompiler, CompileContext, CompileResult};
use crate::hir::hir::{HirStmt, HirStmtKind, HirLocalDef};
use crate::sema::types::Type;
use super::super::compile_expr::compile_expr;
use super::concat_collect::{
    collect_hir_concat_global, collect_hir_concat_local, hir_expr_contains_global,
    hir_expr_contains_local,
};

pub(super) fn stmt_var_decl(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::VarDecl { local, value } = &stmt.kind else { unreachable!() };
    if let Some(val) = value {
        let src = compile_expr(compiler, val, ctx)?;
        let dst = compiler.hir_register(*local)?;
        if src != dst {
            compiler.emit(OpCode::Move { dst, src }, &stmt.span);
        }
        compiler.pop_reg();
    } else {
        let local_def = &func_locals[*local as usize];
        let dst = compiler.hir_register(*local)?;
        match &local_def.ty {
            Type::Array(elem_ty) => {
                if **elem_ty == Type::Bool {
                    compiler.emit(OpCode::BoolArrayInit { dst }, &stmt.span);
                } else {
                    compiler.emit(OpCode::ArrayInit { dst, base: dst, count: 0 }, &stmt.span);
                }
            }
            Type::Set(_) => {
                compiler.emit(OpCode::SetInit { dst, base: dst, count: 0 }, &stmt.span);
            }
            Type::Map(_, _) => {
                compiler.emit(OpCode::MapInit { dst, base: dst, count: 0 }, &stmt.span);
            }
            Type::Table(cols) => {
                let vm_cols = cols.iter().map(|c| crate::vm::object::VMColumn {
                    name: ctx.interner.lookup(c.name).to_string(),
                    ty: c.ty.clone(),
                    is_auto: c.is_auto,
                    is_pk: c.is_pk,
                    is_unique: c.is_unique,
                    default_sql: c.default_const.as_ref().map(|d| d.to_sql_literal(|id| ctx.interner.lookup(id).to_string())),
                    default_const: c.default_const.as_ref().filter(|d| !matches!(d, crate::frontend::ast::DefaultConst::Str(_))).cloned(),
                    default_str: match &c.default_const {
                        Some(crate::frontend::ast::DefaultConst::Str(id)) => Some(ctx.interner.lookup(*id).to_string()),
                        _ => None,
                    },
                    foreign_key: None,
                }).collect();
                let skeleton_idx = ctx.add_constant(Value::from_table(std::sync::Arc::new(parking_lot::RwLock::new(
                    crate::vm::object::TableObj {
                        table_name: String::new(),
                        columns: vm_cols,
                        rows: Vec::new(),
                        sql_binding: None,
                        sql_where: None,
                        pending_op: None
                    }
                ))));
                compiler.emit(OpCode::TableInit { dst, skeleton_idx, base: dst, row_count: 0, col_count: cols.len() as u32 }, &stmt.span);
            }
            _ => {
                let def = compiler.get_default_value(&local_def.ty, ctx);
                let idx = ctx.add_constant(def);
                compiler.emit(OpCode::LoadConst { dst, idx }, &stmt.span);
            }
        }
    }
    Ok(())
}

pub(super) fn stmt_print(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::Print(expr) = &stmt.kind else { unreachable!() };
    let src = compile_expr(compiler, expr, ctx)?;
    compiler.emit(OpCode::Print { src }, &stmt.span);
    compiler.pop_reg();
    Ok(())
}

pub(super) fn stmt_terminal_write(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::TerminalWrite(expr) = &stmt.kind else { unreachable!() };
    let src = compile_expr(compiler, expr, ctx)?;
    let dst = compiler.push_reg()?;
    compiler.emit(OpCode::TerminalWrite { dst, src }, &stmt.span);
    compiler.pop_reg();
    compiler.pop_reg();
    Ok(())
}

pub(super) fn stmt_input(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    _ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::Input(local, ty) = &stmt.kind else { unreachable!() };
    let dst = compiler.hir_register(*local)?;
    let type_tag = match **ty {
        Type::Int => TypeTag::Int,
        Type::Float => TypeTag::Float,
        Type::String => TypeTag::String,
        Type::Bool => TypeTag::Bool,
        Type::Array(_) |
        Type::Set(_) |
        Type::Map(_, _) |
        Type::Date |
        Type::Table(_) |
        Type::Database |
        Type::Mail |
        Type::DatabaseOperation(_, _) |
        Type::Json |
        Type::Builtin(_) |
        Type::Fiber(_) |
        Type::Unknown => TypeTag::Unknown,
    };
    compiler.emit(OpCode::Input { dst, ty: type_tag }, &stmt.span);
    Ok(())
}

pub(super) fn stmt_expr_stmt(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::ExprStmt(expr) = &stmt.kind else { unreachable!() };
    let mut optimized = false;
    if let crate::hir::hir::HirExprKind::MethodCall { receiver, method, args, wait_after } = &expr.kind {
        let method_name = ctx.interner.lookup(*method);
        if method_name == "set" && args.len() == 2 && !*wait_after {
            let key_expr = match &args[0] {
                crate::hir::hir::HirArgument::Positional(e) => e,
                crate::hir::hir::HirArgument::Named(_, e) => e,
            };
            let val_expr = match &args[1] {
                crate::hir::hir::HirArgument::Positional(e) => e,
                crate::hir::hir::HirArgument::Named(_, e) => e,
            };
            if let crate::hir::hir::HirExprKind::StringLiteral(key_id) = &key_expr.kind {
                if let crate::hir::hir::HirExprKind::Binary { left, op: crate::hir::hir::HirBinOp::Add, right } = &val_expr.kind {
                    if let crate::hir::hir::HirExprKind::MethodCall { receiver: get_recv, method: get_method, args: get_args, wait_after: false } = &left.kind {
                        if ctx.interner.lookup(*get_method) == "get" && get_args.len() == 1 {
                            let get_key_expr = match &get_args[0] {
                                crate::hir::hir::HirArgument::Positional(e) => e,
                                crate::hir::hir::HirArgument::Named(_, e) => e,
                            };
                            if let crate::hir::hir::HirExprKind::StringLiteral(get_key_id) = &get_key_expr.kind {
                                if get_key_id == key_id {
                                    let same_receiver = match (&receiver.kind, &get_recv.kind) {
                                        (crate::hir::hir::HirExprKind::Local(l1), crate::hir::hir::HirExprKind::Local(l2)) => l1 == l2,
                                        (crate::hir::hir::HirExprKind::Global(g1), crate::hir::hir::HirExprKind::Global(g2)) => g1 == g2,
                                        _ => false,
                                    };
                                    if same_receiver && receiver.ty == Type::Json {
                                        let saved_next_local = compiler.next_local;
                                        let container_reg = compile_expr(compiler, receiver, ctx)?;
                                        let rhs_reg = compile_expr(compiler, right, ctx)?;
                                        let key_str = ctx.interner.lookup(*key_id).to_string();
                                        let name_idx = ctx.add_constant(Value::from_string(std::sync::Arc::new(
                                            crate::vm::object::StringObj::new(key_str.into_bytes())
                                        )));
                                        compiler.emit(OpCode::StrAppendMember {
                                            container: container_reg,
                                            name_idx,
                                            src: rhs_reg,
                                        }, &stmt.span);
                                        compiler.next_local = saved_next_local;
                                        compiler.sync_max_locals()?;
                                        optimized = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        } else if method_name == "update" && args.len() == 2 && !*wait_after {
            let idx_expr = match &args[0] {
                crate::hir::hir::HirArgument::Positional(e) => e,
                crate::hir::hir::HirArgument::Named(_, e) => e,
            };
            let val_expr = match &args[1] {
                crate::hir::hir::HirArgument::Positional(e) => e,
                crate::hir::hir::HirArgument::Named(_, e) => e,
            };
            if let crate::hir::hir::HirExprKind::Binary { left, op: crate::hir::hir::HirBinOp::Add, right } = &val_expr.kind {
                if let crate::hir::hir::HirExprKind::MethodCall { receiver: get_recv, method: get_method, args: get_args, wait_after: false } = &left.kind {
                    if ctx.interner.lookup(*get_method) == "get" && get_args.len() == 1 {
                        let get_idx_expr = match &get_args[0] {
                            crate::hir::hir::HirArgument::Positional(e) => e,
                            crate::hir::hir::HirArgument::Named(_, e) => e,
                        };
                        let idx_match = match (&idx_expr.kind, &get_idx_expr.kind) {
                            (crate::hir::hir::HirExprKind::Local(l1), crate::hir::hir::HirExprKind::Local(l2)) => l1 == l2,
                            (crate::hir::hir::HirExprKind::Global(g1), crate::hir::hir::HirExprKind::Global(g2)) => g1 == g2,
                            (crate::hir::hir::HirExprKind::IntLiteral(n1), crate::hir::hir::HirExprKind::IntLiteral(n2)) => n1 == n2,
                            _ => false,
                        };
                        if idx_match {
                            let same_receiver = match (&receiver.kind, &get_recv.kind) {
                                (crate::hir::hir::HirExprKind::Local(l1), crate::hir::hir::HirExprKind::Local(l2)) => l1 == l2,
                                (crate::hir::hir::HirExprKind::Global(g1), crate::hir::hir::HirExprKind::Global(g2)) => g1 == g2,
                                _ => false,
                            };
                            let is_string_array = match &receiver.ty {
                                Type::Array(inner) => matches!(**inner, Type::String),
                                _ => false,
                            };
                            if same_receiver && is_string_array {
                                let saved_next_local = compiler.next_local;
                                let container_reg = compile_expr(compiler, receiver, ctx)?;
                                let index_reg = compile_expr(compiler, idx_expr, ctx)?;
                                let rhs_reg = compile_expr(compiler, right, ctx)?;
                                compiler.emit(OpCode::StrAppendElement {
                                    container: container_reg,
                                    index: index_reg,
                                    src: rhs_reg,
                                }, &stmt.span);
                                compiler.next_local = saved_next_local;
                                compiler.sync_max_locals()?;
                                optimized = true;
                            }
                        }
                    }
                }
            }
        }
    }
    if !optimized {
        compile_expr(compiler, expr, ctx)?;
        compiler.pop_reg();
    }
    Ok(())
}

pub(super) fn stmt_assign(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::Assign { local, value } = &stmt.kind else { unreachable!() };
    let mut optimized = false;
    let dst = compiler.hir_register(*local)?;
    if let crate::hir::hir::HirExprKind::Binary { left, op, right } = &value.kind {
        if *op == crate::hir::hir::HirBinOp::Add {
            let is_inc = match (&left.kind, &right.kind) {
                (crate::hir::hir::HirExprKind::Local(l), crate::hir::hir::HirExprKind::IntLiteral(1)) if *l == *local => true,
                (crate::hir::hir::HirExprKind::IntLiteral(1), crate::hir::hir::HirExprKind::Local(l)) if *l == *local => true,
                _ => false,
            };
            if is_inc {
                compiler.emit(OpCode::IncLocal { reg: dst }, &stmt.span);
                optimized = true;
            } else {
                let mut chain = Vec::new();
                let is_str_append = collect_hir_concat_local(value, *local, &mut chain);
                if is_str_append && !chain.iter().any(|e| hir_expr_contains_local(e, *local)) {
                    let local_def = &func_locals[*local as usize];
                    if local_def.ty == Type::String {
                        chain.reverse();
                        for right_expr in chain {
                            let src = compile_expr(compiler, right_expr, ctx)?;
                            compiler.emit(OpCode::StrAppendLocal { local_idx: dst, src }, &stmt.span);
                            compiler.pop_reg();
                        }
                        optimized = true;
                    }
                }
            }
        } else if *op == crate::hir::hir::HirBinOp::Sub {
            let is_dec = match (&left.kind, &right.kind) {
                (crate::hir::hir::HirExprKind::Local(l), crate::hir::hir::HirExprKind::IntLiteral(1)) if *l == *local => true,
                _ => false,
            };
            if is_dec {
                compiler.emit(OpCode::DecLocal { reg: dst }, &stmt.span);
                optimized = true;
            }
        }
    }
    if !optimized {
        let src = compile_expr(compiler, value, ctx)?;
        if src != dst {
            compiler.emit(OpCode::Move { dst, src }, &stmt.span);
        }
        compiler.pop_reg();
    }
    Ok(())
}

pub(super) fn stmt_assign_global(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::AssignGlobal { name, value } = &stmt.kind else { unreachable!() };
    let mut optimized = false;
    let idx = ctx.globals.get(name).copied().unwrap_or(0);
    if let crate::hir::hir::HirExprKind::Binary { left, op, right } = &value.kind {
        if *op == crate::hir::hir::HirBinOp::Add {
            let is_inc = match (&left.kind, &right.kind) {
                (crate::hir::hir::HirExprKind::Global(n), crate::hir::hir::HirExprKind::IntLiteral(1)) if n == name => true,
                (crate::hir::hir::HirExprKind::IntLiteral(1), crate::hir::hir::HirExprKind::Global(n)) if n == name => true,
                _ => false,
            };
            if is_inc {
                compiler.emit(OpCode::IncVar { idx: idx as u32 }, &stmt.span);
                optimized = true;
            } else {
                let mut chain = Vec::new();
                let is_str_append = collect_hir_concat_global(value, *name, &mut chain);
                if is_str_append && !chain.iter().any(|e| hir_expr_contains_global(e, *name)) {
                    if let Some(Type::String) = ctx.global_types.get(name) {
                        chain.reverse();
                        for right_expr in chain {
                            let src = compile_expr(compiler, right_expr, ctx)?;
                            compiler.emit(OpCode::StrAppendVar { var_idx: idx as u32, src }, &stmt.span);
                            compiler.pop_reg();
                        }
                        optimized = true;
                    }
                }
            }
        } else if *op == crate::hir::hir::HirBinOp::Sub {
            let is_dec = match (&left.kind, &right.kind) {
                (crate::hir::hir::HirExprKind::Global(n), crate::hir::hir::HirExprKind::IntLiteral(1)) if n == name => true,
                _ => false,
            };
            if is_dec {
                compiler.emit(OpCode::DecVar { idx: idx as u32 }, &stmt.span);
                optimized = true;
            }
        }
    }
    if !optimized {
        let src = compile_expr(compiler, value, ctx)?;
        compiler.emit(OpCode::SetVar { idx: idx as u32, src }, &stmt.span);
        compiler.pop_reg();
    }
    Ok(())
}

pub(super) fn stmt_function_call_stmt(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::FunctionCallStmt { name, args } = &stmt.kind else { unreachable!() };
    let base = compiler.register_at(compiler.next_local)?;
    for (i, arg) in args.iter().enumerate() {
        let dst = compiler.register_at(usize::from(base) + i)?;
        let src = compile_expr(compiler, arg.expr(), ctx)?;
        if src != dst {
            compiler.emit(OpCode::Move { dst, src }, &stmt.span);
        }
        compiler.next_local = dst as usize + 1;
        compiler.sync_max_locals()?;
    }
    if let Some(&func_id) = ctx.func_indices.get(name) {
        let dst = base;
        compiler.emit(OpCode::Call { dst, func_idx: func_id as u32, base, arg_count: args.len() as u8 }, &stmt.span);
    }
    compiler.next_local = base as usize;
    Ok(())
}
