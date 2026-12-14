use std::sync::Arc;
use crate::vm::opcode::{OpCode, MethodKind};
use crate::vm::value::Value;
use crate::compiler::{FunctionCompiler, CompileContext, CompileResult};
use crate::compiler::compile_expr::access::emit_member_access;
use crate::hir::hir::{HirExpr, HirExprKind, LAMBDA_LOCAL_OFFSET};
use super::compile_expr;
use super::collect_captures_hir;
use super::helpers::lambda_outer_names;

pub(super) fn expr_method_call(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::MethodCall { receiver, method, args, wait_after } = &expr.kind else { unreachable!() };
    let method_name = ctx.interner.lookup(*method).to_string();
    if let Some(dst) = super::builtin_calls::compile_special_method_call(
        compiler,
        receiver,
        &method_name,
        args,
        &expr.span,
        *wait_after,
        ctx,
    )? {
        return Ok(dst);
    }

    let base = compiler.register_at(compiler.next_local)?;
    let receiver_reg = compile_expr(compiler, receiver, ctx)?;
    if receiver_reg != base {
        compiler.emit(OpCode::Move { dst: base, src: receiver_reg }, &expr.span);
    }
    compiler.next_local = usize::from(base) + 1;
    compiler.sync_max_locals()?;
    let mut arg_count = 0u8;
    let mut arg_names = Vec::new();
    let mut has_named = false;

    for a in args {
        let arg_reg = crate::compiler::registers::method_argument_register(base, arg_count)?;
        compiler.next_local = arg_reg as usize;
        let src = compile_expr(compiler, a.expr(), ctx)?;
        if src != arg_reg {
            compiler.emit(OpCode::Move { dst: arg_reg, src }, &a.expr().span);
        }
        arg_count += 1;

        if let crate::hir::hir::HirArgument::Named(id, _) = a {
            has_named = true;
            arg_names.push(ctx.interner.lookup(*id).to_string());
        } else {
            arg_names.push(String::new());
        }

        if let HirExprKind::Lambda { body, .. } = &a.expr().kind {
            let names = lambda_outer_names();
            let flat_locals = compiler.convert_to_flat_locals();
            let mut lambda_captures = Vec::new();
            collect_captures_hir(body, &flat_locals, &names, &mut lambda_captures);
            for capture in lambda_captures {
                if let Some(slot) = capture.source_in(compiler, LAMBDA_LOCAL_OFFSET) {
                    let r_cap = crate::compiler::registers::method_argument_register(base, arg_count)?;
                    compiler.next_local = r_cap as usize;
                    compiler.emit(OpCode::Move { dst: r_cap, src: compiler.register_at(slot)? }, &a.expr().span);
                    arg_count += 1;
                }
            }
        }
    }
    let dst = base;

    let is_builtin_property = match method_name.as_str() {
        "length" | "year" | "month" | "day" | "hour" | "minute" | "second" | "size" | "count" | "len" | "status" | "ok" | "error" => true,
        _ => false
    };

    if is_builtin_property && args.is_empty() {
        let name_idx = ctx.add_constant(Value::from_string(Arc::new(crate::vm::object::StringObj::new(method_name.into_bytes()))));
        compiler.emit(OpCode::GetMember { dst, container: base, name_idx }, &expr.span);
    } else if let Some(method_kind) = compiler.map_method_kind(&method_name) {
        if has_named {
            let names_val = Value::from_string_array(Arc::new(arg_names));
            let names_idx = ctx.add_constant(names_val);
            compiler.emit(
                OpCode::MethodCallNamed {
                    dst,
                    kind: method_kind,
                    base,
                    arg_count,
                    names_idx,
                },
                &expr.span,
            );
        } else {
            compiler.emit(
                OpCode::MethodCall {
                    dst,
                    kind: method_kind,
                    base,
                    arg_count,
                },
                &expr.span,
            );
        }
    } else {
        let mi = ctx.add_constant(Value::from_string(Arc::new(crate::vm::object::StringObj::new(method_name.into_bytes()))));
        compiler.emit(OpCode::MethodCallCustom { dst, method_name_idx: mi, base, arg_count }, &expr.span);
    }

    if *wait_after {
        compiler.emit(OpCode::Wait { src: dst }, &expr.span);
    }
    compiler.next_local = usize::from(base) + 1 + usize::from(arg_count);
    compiler.sync_max_locals()?;
    compiler.next_local = base as usize + 1;
    compiler.sync_max_locals()?;
    Ok(dst)
}

pub(super) fn expr_function_call(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::FunctionCall { name, args } = &expr.kind else { unreachable!() };
    if let Some(dst) = super::builtin_calls::compile_special_function_call(
        compiler,
        *name,
        args,
        &expr.span,
        ctx,
    )? {
        return Ok(dst);
    }
    let base = compiler.register_at(compiler.next_local)?;
    for (i, arg) in args.iter().enumerate() {
        let dst = compiler.register_at(usize::from(base) + i)?;
        let src = compile_expr(compiler, arg.expr(), ctx)?;
        if src != dst {
            compiler.emit(OpCode::Move { dst, src }, &expr.span);
        }
        compiler.next_local = dst as usize + 1;
        compiler.sync_max_locals()?;
    }
    let dst = base;
    if let Some(&func_id) = ctx.func_indices.get(name) {
        if ctx.functions[func_id].is_fiber {
            compiler.emit(OpCode::FiberCreate { dst, func_idx: func_id as u32, base, arg_count: args.len() as u8 }, &expr.span);
        } else {
            compiler.emit(OpCode::Call { dst, func_idx: func_id as u32, base, arg_count: args.len() as u8 }, &expr.span);
        }
    } else {
        compiler.emit(OpCode::Halt, &expr.span);
    }
    compiler.next_local = base as usize + 1;
    compiler.sync_max_locals()?;
    Ok(dst)
}

pub(super) fn expr_index(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::Index { receiver, index } = &expr.kind else { unreachable!() };
    let base = compiler.register_at(compiler.next_local)?;
    let r_src = compile_expr(compiler, receiver, ctx)?;
    if r_src != base {
        compiler.emit(OpCode::Move { dst: base, src: r_src }, &expr.span);
    }
    compiler.next_local = usize::from(base) + 1;
    let i_src = compile_expr(compiler, index, ctx)?;
    let i_dst = compiler.register_at(usize::from(base) + 1)?;
    if i_src != i_dst {
        compiler.emit(OpCode::Move { dst: i_dst, src: i_src }, &expr.span);
    }
    compiler.next_local = usize::from(i_dst) + 1;
    let dst = compiler.push_reg()?;
    compiler.emit(OpCode::MethodCall { dst, kind: MethodKind::Get, base, arg_count: 1 }, &expr.span);
    compiler.next_local = usize::from(dst) + 1;
    compiler.sync_max_locals()?;
    Ok(dst)
}

pub(super) fn expr_member_access(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::MemberAccess { receiver, member } = &expr.kind else { unreachable!() };
    let base = compiler.register_at(compiler.next_local)?;
    let receiver_reg = compile_expr(compiler, receiver, ctx)?;
    if receiver_reg != base {
        compiler.emit(OpCode::Move { dst: base, src: receiver_reg }, &expr.span);
    }
    compiler.next_local = usize::from(base) + 1;
    let dst = compiler.push_reg()?;
    emit_member_access(compiler, dst, base, *member, &expr.span, ctx);
    compiler.next_local = usize::from(dst) + 1;
    compiler.sync_max_locals()?;
    Ok(dst)
}
