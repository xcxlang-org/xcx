use std::collections::HashMap;
use crate::error::Span;
use crate::vm::opcode::{OpCode, Chunk, TypeTag};
use crate::compiler::{FunctionCompiler, CompileContext, CompileResult};
use crate::hir::hir::{HirFunc, HirStmt, HirStmtKind, HirLocalDef};
use crate::hir::pass::InlinePlan;
use crate::sema::types::Type;

use super::stmt_assign::{
    stmt_assign, stmt_assign_global, stmt_expr_stmt, stmt_function_call_stmt,
    stmt_input, stmt_print, stmt_terminal_write, stmt_var_decl,
};
use super::stmt_control::{stmt_break, stmt_continue, stmt_for, stmt_if, stmt_while};
use super::stmt_json_fiber::{
    stmt_fiber_decl, stmt_halt, stmt_inline_block, stmt_json_bind, stmt_json_bind_global,
    stmt_json_inject, stmt_json_inject_local, stmt_return, stmt_serve, stmt_wait,
    stmt_yield, stmt_yield_from, stmt_yield_void,
};
use super::stmt_net_db::{
    stmt_database_decl, stmt_net_request_stmt, stmt_net_request_stmt_global,
};

pub fn compile_hir_to_chunk(
    func: &HirFunc,
    is_fiber: bool,
    ctx: &mut CompileContext,
    name: String,
    param_count: usize,
) -> CompileResult<Chunk> {
    Ok(emit_hir(func, ctx)?.finish(func, is_fiber, name, param_count))
}

pub(crate) fn compile_inlined_hir(
    plan: &InlinePlan<'_>,
    id: u32,
    original: &HirFunc,
    ctx: &mut CompileContext,
    name: String,
    param_count: usize,
) -> CompileResult<Chunk> {
    let Some(candidate) = plan.full(id) else {
        return compile_hir_to_chunk(original, false, ctx, name, param_count);
    };

    let checkpoint = ctx.emission_checkpoint();
    match emit_hir(candidate, ctx) {
        Ok(emission) => return Ok(emission.finish(candidate, false, name, param_count)),
        Err(error) if error.is_register_capacity() => ctx.discard_emission(checkpoint),
        Err(error) => return Err(error),
    }

    let accepted = plan.select_fitting_sites(id, |candidate| {
        let result = emit_hir(candidate, ctx);
        ctx.discard_emission(checkpoint);
        match result {
            Ok(_) => Ok(true),
            Err(error) if error.is_register_capacity() => Ok(false),
            Err(error) => Err(error),
        }
    })?;
    compile_hir_to_chunk(&accepted, false, ctx, name, param_count)
}

struct HirEmission {
    compiler: FunctionCompiler,
    halt_pads: Vec<(u8, usize)>,
}

impl HirEmission {
    fn finish(self, func: &HirFunc, is_fiber: bool, name: String, param_count: usize) -> Chunk {
        let parameters = func.params.iter().map(|parameter| (parameter.local as usize, &parameter.ty));
        self.compiler.finish_callable(name, is_fiber, param_count, parameters, func.return_type.as_ref(), self.halt_pads)
    }
}

fn emit_hir(func: &HirFunc, ctx: &mut CompileContext) -> CompileResult<HirEmission> {
    let mut compiler = FunctionCompiler::new(false, None);
    let (width, slots) = super::register_layout::allocate_locals(func);
    compiler.next_local = width;
    compiler.sync_max_locals()?;
    compiler.reg_floor = width;
    compiler.hir_registers = slots;
    compiler.hir_locals = func.locals.clone().into();
    compiler.local_regs.extend(0..width);
    compiler.hir_branch_bindings = func.branch_groups.iter().map(|group| {
        vec![HashMap::new(); group.arm_count]
    }).collect();

    for (i, def) in func.locals.iter().enumerate() {
        let slot = compiler.hir_slot(i as u32);
        match def.branch {
            Some(branch) => { compiler.hir_branch_bindings[branch.group][branch.arm].insert(def.name, slot); }
            None => compiler.define_local(def.name, slot),
        }
    }

    crate::hir::compile_expr::init_capture_map(&compiler);

    for stmt in &func.body {
        compile_stmt(&mut compiler, stmt, ctx, &func.locals)?;
    }

    if !compiler.bytecode.last().map_or(false, |op| {
        matches!(op, OpCode::Return { .. } | OpCode::ReturnVoid)
    }) {
        compiler.emit(OpCode::ReturnVoid, &Span::default());
    }

    let mut halt_pads: Vec<(u8, usize)> = Vec::new();
    for (level, arm_stmts) in &func.halt_arms {
        let off = compiler.bytecode.len();
        halt_pads.push((*level, off));
        for stmt in arm_stmts {
            compile_stmt(&mut compiler, stmt, ctx, &func.locals)?;
        }
        if !compiler.bytecode.last().map_or(false, |op| {
            matches!(op, OpCode::Return { .. } | OpCode::ReturnVoid | OpCode::HaltTerminate)
        }) {
            compiler.emit(OpCode::ReturnVoid, &Span::default());
        }
    }

    Ok(HirEmission { compiler, halt_pads })
}


pub(crate) fn declared_type_tag(ty: &Type) -> TypeTag {
    match ty {
        Type::Int => TypeTag::Int,
        Type::Float => TypeTag::Float,
        Type::String => TypeTag::String,
        Type::Bool => TypeTag::Bool,
        Type::Date => TypeTag::Date,
        Type::Json => TypeTag::Json,
        Type::Array(inner) => {
            if **inner == Type::Bool {
                TypeTag::BoolArray
            } else {
                TypeTag::Array
            }
        }
        Type::Set(_) => TypeTag::Set,
        Type::Map(_, _) => TypeTag::Map,
        Type::Table(_) => TypeTag::Table,
        Type::Database => TypeTag::Database,
        Type::Mail => TypeTag::Mail,
        Type::Fiber(_) => TypeTag::Fiber,
        Type::DatabaseOperation(_, _) | Type::Builtin(_) | Type::Unknown => TypeTag::Unknown,
    }
}

pub(crate) fn compile_stmt(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let entry_next_local = compiler.next_local;
    let result = match &stmt.kind {
        HirStmtKind::VarDecl { .. } => stmt_var_decl(compiler, stmt, ctx, func_locals),
        HirStmtKind::Print(_) => stmt_print(compiler, stmt, ctx, func_locals),
        HirStmtKind::TerminalWrite(_) => stmt_terminal_write(compiler, stmt, ctx, func_locals),
        HirStmtKind::Input(_, _) => stmt_input(compiler, stmt, ctx, func_locals),
        HirStmtKind::ExprStmt(_) => stmt_expr_stmt(compiler, stmt, ctx, func_locals),
        HirStmtKind::Assign { .. } => stmt_assign(compiler, stmt, ctx, func_locals),
        HirStmtKind::AssignGlobal { .. } => stmt_assign_global(compiler, stmt, ctx, func_locals),
        HirStmtKind::Halt { .. } => stmt_halt(compiler, stmt, ctx, func_locals),
        HirStmtKind::Return(_) => stmt_return(compiler, stmt, ctx, func_locals),
        HirStmtKind::FunctionCallStmt { .. } => stmt_function_call_stmt(compiler, stmt, ctx, func_locals),
        HirStmtKind::If { .. } => stmt_if(compiler, stmt, ctx, func_locals),
        HirStmtKind::While { .. } => stmt_while(compiler, stmt, ctx, func_locals),
        HirStmtKind::For { .. } => stmt_for(compiler, stmt, ctx, func_locals),
        HirStmtKind::Break => stmt_break(compiler, stmt, ctx, func_locals),
        HirStmtKind::Continue => stmt_continue(compiler, stmt, ctx, func_locals),
        HirStmtKind::JsonBind { .. } => stmt_json_bind(compiler, stmt, ctx, func_locals),
        HirStmtKind::JsonBindGlobal { .. } => stmt_json_bind_global(compiler, stmt, ctx, func_locals),
        HirStmtKind::JsonInject { .. } => stmt_json_inject(compiler, stmt, ctx, func_locals),
        HirStmtKind::JsonInjectLocal { .. } => stmt_json_inject_local(compiler, stmt, ctx, func_locals),
        HirStmtKind::Wait(_) => stmt_wait(compiler, stmt, ctx, func_locals),
        HirStmtKind::InlineBlock { .. } => stmt_inline_block(compiler, stmt, ctx, func_locals),
        HirStmtKind::FiberDecl { .. } => stmt_fiber_decl(compiler, stmt, ctx, func_locals),
        HirStmtKind::Yield { .. } => stmt_yield(compiler, stmt, ctx, func_locals),
        HirStmtKind::YieldFrom(_) => stmt_yield_from(compiler, stmt, ctx, func_locals),
        HirStmtKind::YieldVoid => stmt_yield_void(compiler, stmt, ctx, func_locals),
        HirStmtKind::DatabaseDecl { .. } => stmt_database_decl(compiler, stmt, ctx, func_locals),
        HirStmtKind::NetRequestStmt { .. } => stmt_net_request_stmt(compiler, stmt, ctx, func_locals),
        HirStmtKind::NetRequestStmtGlobal { .. } => stmt_net_request_stmt_global(compiler, stmt, ctx, func_locals),
        HirStmtKind::Serve { .. } => stmt_serve(compiler, stmt, ctx, func_locals),
        HirStmtKind::HaltRecover => { compiler.emit(OpCode::HaltRecover, &stmt.span); Ok(()) }
        HirStmtKind::HaltTerminate => { compiler.emit(OpCode::HaltTerminate, &stmt.span); Ok(()) }
        _ => Ok(())
    };
    if compiler.next_local < entry_next_local {
        compiler.next_local = entry_next_local;
    }
    result.map_err(|error: crate::compiler::CompileError| error.at(stmt.span))
}
