use std::sync::Arc;
use crate::frontend::ast::{Expr, ExprKind};
use crate::compiler::{FunctionCompiler, CompileContext, CompileResult};
use crate::error::Span;
use crate::intern::StringId;
use crate::vm::opcode::{OpCode, MethodKind};
use crate::vm::value::Value;
use crate::vm::object::StringObj;

pub(crate) fn emit_member_access(
    compiler: &mut FunctionCompiler,
    dst: u8,
    receiver: u8,
    member: StringId,
    span: &Span,
    ctx: &mut CompileContext,
) {
    let name = ctx.interner.lookup(member);
    let property_method = match name {
        "len" => Some(MethodKind::Len),
        "count" => Some(MethodKind::Count),
        "size" => Some(MethodKind::Size),
        "ms" => Some(MethodKind::Ms),
        _ => None,
    };
    let instruction = if let Some(kind) = property_method {
        OpCode::MethodCall { dst, kind, base: receiver, arg_count: 0 }
    } else {
        let intrinsic = matches!(name,
            "length" | "year" | "month" | "day" | "hour" | "minute" | "second"
            | "affected" | "insertId" | "status" | "ok" | "error"
        );
        let name = Value::from_string(Arc::new(StringObj::new(name.as_bytes().to_vec())));
        let name_idx = ctx.add_constant(name);
        if intrinsic {
            OpCode::GetMember { dst, container: receiver, name_idx }
        } else {
            OpCode::MethodCallCustom { dst, method_name_idx: name_idx, base: receiver, arg_count: 0 }
        }
    };
    compiler.emit(instruction, span);
}

pub fn compile(fc: &mut FunctionCompiler, expr: &Expr, ctx: &mut CompileContext) -> CompileResult<u8> {
    Ok(match &expr.kind {
        ExprKind::MemberAccess { receiver, member } => {
            let base = fc.register_at(fc.next_local)?;
            let receiver_reg = fc.compile_expr(receiver, ctx)?;
            if receiver_reg != base { fc.emit(OpCode::Move { dst: base, src: receiver_reg }, &expr.span); }
            fc.next_local = usize::from(base) + 1;
            let dst = fc.push_reg()?;
            emit_member_access(fc, dst, base, *member, &expr.span, ctx);
            fc.next_local = usize::from(dst) + 1;
            dst
        }
        ExprKind::Index { receiver, index } => {
            let base = fc.register_at(fc.next_local)?;
            let r_src = fc.compile_expr(receiver, ctx)?;
            if r_src != base { fc.emit(OpCode::Move { dst: base, src: r_src }, &expr.span); }
            fc.next_local = usize::from(base) + 1;
            let i_src = fc.compile_expr(index, ctx)?;
            let i_dst = fc.register_at(usize::from(base) + 1)?;
            if i_src != i_dst { fc.emit(OpCode::Move { dst: i_dst, src: i_src }, &expr.span); }
            fc.next_local = usize::from(i_dst) + 1;
            let dst = fc.push_reg()?;
            fc.emit(OpCode::MethodCall { dst, kind: MethodKind::Get, base, arg_count: 1 }, &expr.span);
            fc.next_local = usize::from(dst) + 1;
            dst
        }
        ExprKind::As { expr: e, name } => {
            let src = fc.compile_expr(e, ctx)?;
            if let Some(slot) = fc.lookup_local(name) {
                fc.emit(OpCode::Move { dst: fc.register_at(slot)?, src }, &expr.span);
                src
            } else if let Some(&idx) = ctx.globals.get(name) {
                fc.emit(OpCode::SetVar { idx: idx as u32, src }, &expr.span);
                src
            } else {
                let slot = src as usize;
                fc.define_local(*name, slot);
                if slot >= fc.next_local {
                    fc.next_local = slot + 1;
                    fc.sync_max_locals()?;
                }
                src
            }
        }
        ExprKind::Tuple(exprs) => {
            let base = fc.register_at(fc.next_local)?;
            for (i, e) in exprs.iter().enumerate() {
                let dst = fc.register_at(usize::from(base) + i)?;
                fc.next_local = dst as usize;
                let src = fc.compile_expr(e, ctx)?;
                if src != dst { fc.emit(OpCode::Move { dst, src }, &expr.span); }
                fc.next_local = usize::from(dst) + 1;
                fc.sync_max_locals()?;
            }
            let dst = base;
            fc.emit(OpCode::ArrayInit { dst, base, count: exprs.len() as u32 }, &expr.span);
            fc.next_local = usize::from(base) + 1;
            fc.sync_max_locals()?;
            dst
        }
        _ => 0,
    })
}
