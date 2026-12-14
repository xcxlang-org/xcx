use crate::frontend::ast::{Expr, ExprKind};
use crate::compiler::{FunctionCompiler, CompileContext, CompileResult};
use crate::vm::opcode::OpCode;
use crate::vm::value::Value;
use crate::frontend::lexer::TokenKind;

pub fn compile(fc: &mut FunctionCompiler, expr: &Expr, ctx: &mut CompileContext) -> CompileResult<u8> {
    if let ExprKind::Binary { left, op, right } = &expr.kind {
        if matches!(op, TokenKind::And | TokenKind::Or) {
            return compile_short_circuit(fc, expr, left, right, *op == TokenKind::And, ctx);
        }

        let src1 = fc.compile_expr(left, ctx)?;
        let src2 = fc.compile_expr(right, ctx)?;
        let dst = src1;
        match op {
            TokenKind::Plus => fc.emit(OpCode::Add { dst, src1, src2 }, &expr.span),
            TokenKind::Minus => fc.emit(OpCode::Sub { dst, src1, src2 }, &expr.span),
            TokenKind::Star => fc.emit(OpCode::Mul { dst, src1, src2 }, &expr.span),
            TokenKind::Slash => fc.emit(OpCode::Div { dst, src1, src2 }, &expr.span),
            TokenKind::Percent => fc.emit(OpCode::Mod { dst, src1, src2 }, &expr.span),
            TokenKind::Caret => fc.emit(OpCode::Pow { dst, src1, src2 }, &expr.span),
            TokenKind::EqualEqual => fc.emit(OpCode::Equal { dst, src1, src2 }, &expr.span),
            TokenKind::BangEqual => fc.emit(OpCode::NotEqual { dst, src1, src2 }, &expr.span),
            TokenKind::Greater => fc.emit(OpCode::Greater { dst, src1, src2 }, &expr.span),
            TokenKind::Less => fc.emit(OpCode::Less { dst, src1, src2 }, &expr.span),
            TokenKind::GreaterEqual => fc.emit(OpCode::GreaterEqual { dst, src1, src2 }, &expr.span),
            TokenKind::LessEqual => fc.emit(OpCode::LessEqual { dst, src1, src2 }, &expr.span),
            TokenKind::Has => fc.emit(OpCode::Has { dst, src1, src2 }, &expr.span),
            TokenKind::Union => fc.emit(OpCode::SetUnion { dst, src1, src2 }, &expr.span),
            TokenKind::Intersection => fc.emit(OpCode::SetIntersection { dst, src1, src2 }, &expr.span),
            TokenKind::Difference => fc.emit(OpCode::SetDifference { dst, src1, src2 }, &expr.span),
            TokenKind::SymDifference => fc.emit(OpCode::SetSymDifference { dst, src1, src2 }, &expr.span),
            TokenKind::PlusPlus => fc.emit(OpCode::IntConcat { dst, src1, src2 }, &expr.span),
            TokenKind::DoubleColon => {
                let window = fc.reserve_registers(2)?;
                let base = window.base();
                fc.emit(OpCode::Move { dst: window.register(1)?, src: src2 }, &expr.span);
                fc.emit(OpCode::Move { dst: base, src: src1 }, &expr.span);
                fc.emit(OpCode::MapInit { dst, base, count: 1 }, &expr.span);
            }
            _ => {}
        }
        fc.next_local = usize::from(dst) + 1;
        fc.sync_max_locals()?;
        return Ok(dst);
    }
    Ok(0)
}

fn compile_short_circuit(
    fc: &mut FunctionCompiler,
    expr: &Expr,
    left: &Expr,
    right: &Expr,
    is_and: bool,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let src1 = fc.compile_expr(left, ctx)?;
    let dst = src1;

    let decide_idx = fc.bytecode.len();
    fc.emit(OpCode::JumpIfFalse { src: src1, target: 0 }, &expr.span);

    if is_and {
        let src2 = fc.compile_expr(right, ctx)?;
        fc.emit(OpCode::Move { dst, src: src2 }, &expr.span);
        let end_idx = fc.bytecode.len();
        fc.emit(OpCode::Jump { target: 0 }, &expr.span);
        let false_idx = fc.bytecode.len();
        let idx = ctx.add_constant(Value::from_bool(false));
        fc.emit(OpCode::LoadConst { dst, idx }, &expr.span);
        let end_target = fc.bytecode.len() as u32;
        if let OpCode::JumpIfFalse { target, .. } = &mut fc.bytecode[decide_idx] {
            *target = false_idx as u32;
        }
        if let OpCode::Jump { target } = &mut fc.bytecode[end_idx] {
            *target = end_target;
        }
    } else {
        let true_idx = ctx.add_constant(Value::from_bool(true));
        fc.emit(OpCode::LoadConst { dst, idx: true_idx }, &expr.span);
        let end_idx = fc.bytecode.len();
        fc.emit(OpCode::Jump { target: 0 }, &expr.span);
        let right_idx = fc.bytecode.len();
        if let OpCode::JumpIfFalse { target, .. } = &mut fc.bytecode[decide_idx] {
            *target = right_idx as u32;
        }
        let src2 = fc.compile_expr(right, ctx)?;
        fc.emit(OpCode::Move { dst, src: src2 }, &expr.span);
        let end_target = fc.bytecode.len() as u32;
        if let OpCode::Jump { target } = &mut fc.bytecode[end_idx] {
            *target = end_target;
        }
    }

    fc.next_local = usize::from(dst) + 1;
    fc.sync_max_locals()?;
    Ok(dst)
}
