use crate::vm::opcode::OpCode;
use crate::vm::value::Value;
use crate::compiler::{FunctionCompiler, CompileContext, CompileResult};
use crate::hir::hir::{HirExpr, HirExprKind};
use super::compile_expr;

pub(super) fn expr_binary(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::Binary { left, op, right } = &expr.kind else { unreachable!() };

    if matches!(
        op,
        crate::hir::hir::HirBinOp::And | crate::hir::hir::HirBinOp::Or
    ) {
        return expr_short_circuit(
            compiler,
            left,
            right,
            matches!(op, crate::hir::hir::HirBinOp::And),
            expr,
            ctx,
        );
    }

    let src1 = compile_expr(compiler, left, ctx)?;
    let src2 = compile_expr(compiler, right, ctx)?;

    let is_v1_local = compiler.local_regs.contains(&(src1 as usize));
    let is_v2_local = compiler.local_regs.contains(&(src2 as usize));

    let dst = if !is_v1_local {
        src1
    } else if !is_v2_local {
        src2
    } else {
        compiler.push_reg()?
    };

    match op {
        crate::hir::hir::HirBinOp::Add => compiler.emit(OpCode::Add { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::Sub => compiler.emit(OpCode::Sub { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::Mul => compiler.emit(OpCode::Mul { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::Div => compiler.emit(OpCode::Div { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::Mod => compiler.emit(OpCode::Mod { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::Pow => compiler.emit(OpCode::Pow { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::Equal => compiler.emit(OpCode::Equal { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::NotEqual => compiler.emit(OpCode::NotEqual { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::Less => compiler.emit(OpCode::Less { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::LessEqual => compiler.emit(OpCode::LessEqual { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::Greater => compiler.emit(OpCode::Greater { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::GreaterEqual => compiler.emit(OpCode::GreaterEqual { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::And => compiler.emit(OpCode::And { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::Or => compiler.emit(OpCode::Or { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::SetUnion => compiler.emit(OpCode::SetUnion { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::SetIntersection => compiler.emit(OpCode::SetIntersection { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::SetDifference => compiler.emit(OpCode::SetDifference { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::SetSymDifference => compiler.emit(OpCode::SetSymDifference { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::Has => compiler.emit(OpCode::Has { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::IntConcat => compiler.emit(OpCode::IntConcat { dst, src1, src2 }, &expr.span),
        crate::hir::hir::HirBinOp::MapConcat => {
            let window = compiler.reserve_registers(2)?;
            let base = window.base();
            compiler.emit(OpCode::Move { dst: window.register(1)?, src: src2 }, &expr.span);
            compiler.emit(OpCode::Move { dst: base, src: src1 }, &expr.span);
            compiler.emit(OpCode::MapInit { dst, base, count: 1 }, &expr.span);
        }
    }
    compiler.next_local = usize::from(dst) + 1;
    compiler.sync_max_locals()?;
    Ok(dst)
}

fn expr_short_circuit(
    compiler: &mut FunctionCompiler,
    left: &HirExpr,
    right: &HirExpr,
    is_and: bool,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let src1 = compile_expr(compiler, left, ctx)?;
    let dst = if compiler.local_regs.contains(&(src1 as usize)) {
        compiler.push_reg()?
    } else {
        src1
    };

    let decide_idx = compiler.bytecode.len();
    compiler.emit(OpCode::JumpIfFalse { src: src1, target: 0 }, &expr.span);

    if is_and {
        let src2 = compile_expr(compiler, right, ctx)?;
        compiler.emit(OpCode::Move { dst, src: src2 }, &expr.span);
        let end_idx = compiler.bytecode.len();
        compiler.emit(OpCode::Jump { target: 0 }, &expr.span);
        let false_idx = compiler.bytecode.len();
        let idx = ctx.add_constant(Value::from_bool(false));
        compiler.emit(OpCode::LoadConst { dst, idx }, &expr.span);
        let end_target = compiler.bytecode.len() as u32;
        if let OpCode::JumpIfFalse { target, .. } = &mut compiler.bytecode[decide_idx] {
            *target = false_idx as u32;
        }
        if let OpCode::Jump { target } = &mut compiler.bytecode[end_idx] {
            *target = end_target;
        }
    } else {
        let true_idx = ctx.add_constant(Value::from_bool(true));
        compiler.emit(OpCode::LoadConst { dst, idx: true_idx }, &expr.span);
        let end_idx = compiler.bytecode.len();
        compiler.emit(OpCode::Jump { target: 0 }, &expr.span);
        let right_idx = compiler.bytecode.len();
        if let OpCode::JumpIfFalse { target, .. } = &mut compiler.bytecode[decide_idx] {
            *target = right_idx as u32;
        }
        let src2 = compile_expr(compiler, right, ctx)?;
        compiler.emit(OpCode::Move { dst, src: src2 }, &expr.span);
        let end_target = compiler.bytecode.len() as u32;
        if let OpCode::Jump { target } = &mut compiler.bytecode[end_idx] {
            *target = end_target;
        }
    }

    compiler.next_local = usize::from(dst) + 1;
    compiler.sync_max_locals()?;
    Ok(dst)
}

pub(super) fn expr_unary(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::Unary { op, right } = &expr.kind else { unreachable!() };
    let src = compile_expr(compiler, right, ctx)?;
    let is_v_local = compiler.local_regs.contains(&(src as usize));
    let dst = if !is_v_local { src } else { compiler.push_reg()? };
    match op {
        crate::hir::hir::HirUnOp::Neg => compiler.emit(OpCode::Neg { dst, src }, &expr.span),
        crate::hir::hir::HirUnOp::Not => compiler.emit(OpCode::Not { dst, src }, &expr.span),
    }
    compiler.next_local = usize::from(dst) + 1;
    compiler.sync_max_locals()?;
    Ok(dst)
}
