use crate::vm::opcode::{OpCode, MethodKind};
use crate::vm::value::Value;
use crate::compiler::compiler::{FunctionCompiler, CompileContext, InlineFrame, InlineResult};
use crate::compiler::CompileResult;
use crate::error::Span;
use crate::hir::hir::{HirStmt, HirStmtKind, HirLocalDef};
use super::super::compile_expr::compile_expr;
use super::compile_stmt;

pub(super) fn stmt_halt(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::Halt { level, message, code } = &stmt.kind else { unreachable!() };
    let src = compile_expr(compiler, message, ctx)?;
    match level {
        crate::frontend::ast::HaltLevel::Alert => compiler.emit(OpCode::HaltAlert { src }, &stmt.span),
        crate::frontend::ast::HaltLevel::Error => compiler.emit(OpCode::HaltError { src }, &stmt.span),
        crate::frontend::ast::HaltLevel::Fatal => {
            let code_src = match code {
                Some(c) => compile_expr(compiler, c, ctx)?,
                None => {
                    let idx = ctx.add_constant(crate::vm::value::Value::from_i64(1));
                    let reg = compiler.push_reg()?;
                    compiler.emit(OpCode::LoadConst { dst: reg, idx }, &stmt.span);
                    reg
                }
            };
            compiler.emit(OpCode::HaltFatal { src, code_src }, &stmt.span);
        }
    }
    compiler.pop_reg();
    Ok(())
}

pub(super) fn stmt_return(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::Return(expr) = &stmt.kind else { unreachable!() };
    if let Some(frame) = compiler.inline_frames.last() {
        let target_reg = frame.result.as_ref().map(|result| result.register);
        if let Some(e) = expr {
            let src = compile_expr(compiler, e, ctx)?;
            if let Some(dst) = target_reg {
                if src != dst {
                    compiler.emit(OpCode::Move { dst, src }, &stmt.span);
                }
            }
            compiler.pop_reg();
        } else if let Some(result) = &frame.result {
            let (dst, idx) = inline_default(result, ctx);
            compiler.emit(OpCode::LoadConst { dst, idx }, &stmt.span);
        }
        let jmp = compiler.bytecode.len();
        compiler.emit(OpCode::Jump { target: 0 }, &stmt.span);
        compiler.inline_frames.last_mut().unwrap().returns.push(jmp);
    } else {
        if let Some(e) = expr {
            let src = compile_expr(compiler, e, ctx)?;
            compiler.emit(OpCode::Return { src }, &stmt.span);
            compiler.pop_reg();
        } else {
            compiler.emit(OpCode::ReturnVoid, &stmt.span);
        }
    }
    Ok(())
}

pub(super) fn stmt_json_bind(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::JsonBind { json, path, target } = &stmt.kind else { unreachable!() };
    let saved_next_local = compiler.next_local;
    let json_src = compile_expr(compiler, json, ctx)?;
    let path_src = compile_expr(compiler, path, ctx)?;
    let dst = compiler.hir_register(*target)?;
    compiler.emit(OpCode::JsonBindLocal { dst, json_src, path_src }, &stmt.span);
    compiler.next_local = saved_next_local;
    Ok(())
}

pub(super) fn stmt_json_bind_global(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::JsonBindGlobal { json, path, target } = &stmt.kind else { unreachable!() };
    let saved_next_local = compiler.next_local;
    let json_src = compile_expr(compiler, json, ctx)?;
    let path_src = compile_expr(compiler, path, ctx)?;
    let idx = ctx.globals.get(target).copied().expect("sema rejects undefined json bind target");
    compiler.emit(OpCode::JsonBind { idx: idx as u32, json_src, path_src }, &stmt.span);
    compiler.next_local = saved_next_local;
    Ok(())
}

pub(super) fn stmt_json_inject(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::JsonInject { json, mapping, table } = &stmt.kind else { unreachable!() };
    let saved_next_local = compiler.next_local;
    let json_src = compile_expr(compiler, json, ctx)?;
    let mapping_src = compile_expr(compiler, mapping, ctx)?;
    let idx = ctx.globals.get(table).copied().expect("sema rejects undefined json inject table");
    compiler.emit(OpCode::JsonInject { table_idx: idx as u32, json_src, mapping_src }, &stmt.span);
    compiler.next_local = saved_next_local;
    Ok(())
}

pub(super) fn stmt_json_inject_local(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::JsonInjectLocal { json, mapping, table } = &stmt.kind else { unreachable!() };
    let saved_next_local = compiler.next_local;
    let json_src = compile_expr(compiler, json, ctx)?;
    let mapping_src = compile_expr(compiler, mapping, ctx)?;
    let table_reg = compiler.hir_register(*table)?;
    compiler.emit(OpCode::JsonInjectLocal { table_reg, json_src, mapping_src }, &stmt.span);
    compiler.next_local = saved_next_local;
    Ok(())
}

pub(super) fn stmt_wait(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::Wait(expr) = &stmt.kind else { unreachable!() };
    let src = compile_expr(compiler, expr, ctx)?;
    compiler.emit(OpCode::Wait { src }, &stmt.span);
    compiler.pop_reg();
    Ok(())
}

pub(super) fn stmt_inline_block(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::InlineBlock { stmts } = &stmt.kind else { unreachable!() };
    compile_inline_block(compiler, stmts, None, &stmt.span, ctx)
}

pub(crate) fn compile_inline_block(
    compiler: &mut FunctionCompiler,
    stmts: &[HirStmt],
    inline_result: Option<InlineResult>,
    span: &Span,
    ctx: &mut CompileContext,
) -> CompileResult<()> {
    let entry_next_local = compiler.next_local;
    let saved_reg_floor = compiler.reg_floor;
    compiler.reg_floor = saved_reg_floor.max(entry_next_local);
    let func_locals = std::sync::Arc::clone(&compiler.hir_locals);
    compiler.inline_frames.push(InlineFrame {
        result: inline_result,
        returns: Vec::new(),
    });
    let result = stmts.iter().try_for_each(|stmt| compile_stmt(compiler, stmt, ctx, &func_locals));
    compiler.next_local = entry_next_local;
    compiler.reg_floor = saved_reg_floor;
    let frame = compiler.inline_frames.pop().unwrap();
    result?;
    if let Some(inline_result) = &frame.result {
        if !matches!(stmts.last().map(|stmt| &stmt.kind), Some(HirStmtKind::Return(_))) {
            let (dst, idx) = inline_default(inline_result, ctx);
            compiler.emit(OpCode::LoadConst { dst, idx }, span);
        }
    }
    let end_label = compiler.bytecode.len() as u32;
    for jump in frame.returns {
        if let OpCode::Jump { ref mut target } = compiler.bytecode[jump] {
            *target = end_label;
        }
    }
    Ok(())
}

fn inline_default(result: &InlineResult, ctx: &mut CompileContext) -> (u8, u32) {
    let value = result.return_type.as_ref()
        .and_then(crate::compiler::compile_fn::return_default_for_type)
        .unwrap_or_else(|| Value::from_bool(false));
    (result.register, ctx.add_constant(value))
}

pub(super) fn stmt_fiber_decl(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::FiberDecl { inner_type: _, target, fiber_name, args } = &stmt.kind else { unreachable!() };
    let fid = ctx.func_indices.get(fiber_name).copied().expect("sema rejects undefined fiber");
    let base = compiler.register_at(compiler.next_local)?;
    for (i, arg) in args.iter().enumerate() {
        let dst = compiler.register_at(usize::from(base) + i)?;
        let src = compile_expr(compiler, arg.expr(), ctx)?;
        if src != dst {
            compiler.emit(OpCode::Move { dst, src }, &stmt.span);
        }
        compiler.next_local = usize::from(dst) + 1;
        compiler.sync_max_locals()?;
    }
    let dst = compiler.hir_register(*target)?;
    compiler.emit(
        OpCode::FiberCreate {
            dst,
            func_idx: fid as u32,
            base,
            arg_count: args.len() as u8,
        },
        &stmt.span,
    );
    compiler.next_local = base as usize;
    compiler.sync_max_locals()?;
    Ok(())
}

pub(super) fn stmt_yield(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::Yield { value, target } = &stmt.kind else { unreachable!() };
    let src = compile_expr(compiler, value, ctx)?;
    if let Some(t_id) = target {
        let dst = if let Some(slot) = compiler.lookup_local(t_id) {
            compiler.register_at(slot)?
        } else {
            let slot = compiler.push_reg()?;
            compiler.define_local(*t_id, slot as usize);
            slot
        };
        compiler.emit(OpCode::YieldWithTarget { dst, src }, &stmt.span);
        if usize::from(dst) == usize::from(src) + 1 {
            compiler.next_local = usize::from(dst) + 1;
        } else {
            compiler.next_local = src as usize;
        }
    } else {
        compiler.emit(OpCode::Yield { src }, &stmt.span);
        compiler.pop_reg();
    }
    Ok(())
}

pub(super) fn stmt_yield_from(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::YieldFrom(expr) = &stmt.kind else { unreachable!() };
    let fiber_reg = compile_expr(compiler, expr, ctx)?;
    let start_label = compiler.bytecode.len();
    let test_reg = compiler.push_reg()?;
    compiler.emit(OpCode::MethodCall { dst: test_reg, kind: MethodKind::IsDone, base: fiber_reg, arg_count: 0 }, &stmt.span);
    let exit_jmp = compiler.bytecode.len();
    compiler.emit(OpCode::JumpIfTrue { src: test_reg, target: 0 }, &stmt.span);
    compiler.pop_reg();

    let val_reg = compiler.push_reg()?;
    compiler.emit(OpCode::MethodCall { dst: val_reg, kind: MethodKind::Next, base: fiber_reg, arg_count: 0 }, &stmt.span);
    let test_reg2 = compiler.push_reg()?;
    compiler.emit(OpCode::MethodCall { dst: test_reg2, kind: MethodKind::IsDone, base: fiber_reg, arg_count: 0 }, &stmt.span);
    let skip_jmp = compiler.bytecode.len();
    compiler.emit(OpCode::JumpIfTrue { src: test_reg2, target: 0 }, &stmt.span);
    compiler.pop_reg();

    compiler.emit(OpCode::Yield { src: val_reg }, &stmt.span);
    let skip_target = compiler.bytecode.len() as u32;
    if let OpCode::JumpIfTrue { ref mut target, .. } = compiler.bytecode[skip_jmp] {
        *target = skip_target;
    }
    compiler.pop_reg();
    compiler.emit(OpCode::Jump { target: start_label as u32 }, &stmt.span);
    let end_label = compiler.bytecode.len() as u32;
    if let OpCode::JumpIfTrue { ref mut target, .. } = compiler.bytecode[exit_jmp] {
        *target = end_label;
    }
    compiler.next_local = fiber_reg as usize;
    Ok(())
}

pub(super) fn stmt_yield_void(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    _ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::YieldVoid = &stmt.kind else { unreachable!() };
    compiler.emit(OpCode::YieldVoid, &stmt.span);
    Ok(())
}

pub(super) fn stmt_serve(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::Serve { name, port, host, workers, max_body, routes, before_funcs, route_hooks } = &stmt.kind else { unreachable!() };
    let saved_next_local = compiler.next_local;
    let port_src = compile_expr(compiler, port, ctx)?;
    let host_src = if let Some(h) = host { compile_expr(compiler, h, ctx)? } else {
        let idx = ctx.add_constant(Value::from_bool(false));
        let r = compiler.push_reg()?;
        compiler.emit(OpCode::LoadConst { dst: r, idx }, &stmt.span);
        r
    };
    let workers_src = if let Some(w) = workers { compile_expr(compiler, w, ctx)? } else {
        let idx = ctx.add_constant(Value::from_bool(false));
        let r = compiler.push_reg()?;
        compiler.emit(OpCode::LoadConst { dst: r, idx }, &stmt.span);
        r
    };
    let max_body_src = if let Some(m) = max_body { compile_expr(compiler, m, ctx)? } else {
        let idx = ctx.add_constant(Value::from_bool(false));
        let r = compiler.push_reg()?;
        compiler.emit(OpCode::LoadConst { dst: r, idx }, &stmt.span);
        r
    };
    let routes_src = compile_expr(compiler, routes, ctx)?;
    let hooks_const = ctx.add_constant(crate::runtime::builtin::net::server::build_hooks_value(before_funcs, route_hooks));
    let hooks_src = compiler.push_reg()?;
    compiler.emit(OpCode::LoadConst { dst: hooks_src, idx: hooks_const }, &stmt.span);
    let func_idx = ctx.func_indices.get(name).copied().expect("sema rejects undefined serve handler");
    compiler.emit(OpCode::HttpServe { func_idx: func_idx as u32, port_src, host_src, workers_src, max_body_src, routes_src, hooks_src }, &stmt.span);
    compiler.next_local = saved_next_local;
    compiler.sync_max_locals()?;
    Ok(())
}
