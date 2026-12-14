use std::sync::Arc;
use crate::vm::opcode::OpCode;
use crate::vm::value::Value;
use crate::compiler::{FunctionCompiler, CompileContext, CompileResult};
use crate::hir::hir::{HirExpr, HirExprKind};
use super::compile_expr;

pub(super) fn expr_int_literal(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::IntLiteral(val) = &expr.kind else { unreachable!() };
    let idx = ctx.add_constant(Value::from_i64(*val));
    let dst = compiler.push_reg()?;
    compiler.emit(OpCode::LoadConst { dst, idx }, &expr.span);
    Ok(dst)
}

pub(super) fn expr_float_literal(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::FloatLiteral(val) = &expr.kind else { unreachable!() };
    let idx = ctx.add_constant(Value::from_f64(*val));
    let dst = compiler.push_reg()?;
    compiler.emit(OpCode::LoadConst { dst, idx }, &expr.span);
    Ok(dst)
}

pub(super) fn expr_bool_literal(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::BoolLiteral(val) = &expr.kind else { unreachable!() };
    let idx = ctx.add_constant(Value::from_bool(*val));
    let dst = compiler.push_reg()?;
    compiler.emit(OpCode::LoadConst { dst, idx }, &expr.span);
    Ok(dst)
}

pub(super) fn expr_string_literal(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::StringLiteral(val) = &expr.kind else { unreachable!() };
    let s_obj = crate::vm::object::StringObj::new(ctx.interner.lookup(*val).to_string().into_bytes());
    let idx = ctx.add_constant(Value::from_string(Arc::new(s_obj)));
    let dst = compiler.push_reg()?;
    compiler.emit(OpCode::LoadConst { dst, idx }, &expr.span);
    Ok(dst)
}

pub(super) fn expr_tag(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::Tag(name) = &expr.kind else { unreachable!() };
    let idx = ctx.add_constant(Value::from_string(Arc::new(crate::vm::object::StringObj::new(ctx.interner.lookup(*name).to_string().into_bytes()))));
    let dst = compiler.push_reg()?;
    compiler.emit(OpCode::LoadConst { dst, idx }, &expr.span);
    Ok(dst)
}

pub(super) fn expr_raw_block(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::RawBlock(id) = &expr.kind else { unreachable!() };
    let s = ctx.interner.lookup(*id).to_string();
    let s_obj = crate::vm::object::StringObj::new(s.clone().into_bytes());
    let idx = ctx.add_constant(Value::from_string(Arc::new(s_obj)));
    let dst = compiler.push_reg()?;
    compiler.emit(OpCode::LoadConst { dst, idx }, &expr.span);
    if crate::runtime::builtin::json::parse::is_parseable_json(&s) {
        compiler.emit(OpCode::JsonParse { dst, src: dst }, &expr.span);
    }
    Ok(dst)
}

pub(super) fn expr_date_literal(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::DateLiteral { date_string, format } = &expr.kind else { unreachable!() };
    let date_str = ctx.interner.lookup(*date_string).to_string();
    let fmt = format.map(|f| ctx.interner.lookup(f).to_string());
    let ts = crate::runtime::builtin::date::ops::date_string_to_millis(&date_str, fmt.as_deref())
        .expect("sema rejects invalid date literal");
    let i = ctx.add_constant(Value::from_date(ts));
    let dst = compiler.push_reg()?;
    compiler.emit(OpCode::LoadConst { dst, idx: i }, &expr.span);
    Ok(dst)
}

pub(super) fn expr_date_from(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::DateFrom { value, format } = &expr.kind else { unreachable!() };
    let literal_date = match &value.kind {
        HirExprKind::StringLiteral(sid) => Some(*sid),
        _ => None,
    };
    let literal_fmt = match format.as_deref().map(|f| &f.kind) {
        None => Some(None),
        Some(HirExprKind::StringLiteral(fid)) => Some(Some(*fid)),
        Some(_) => None,
    };
    if let (Some(sid), Some(fmt)) = (literal_date, literal_fmt) {
        let date_str = ctx.interner.lookup(sid).to_string();
        let fmt_str = fmt.map(|f| ctx.interner.lookup(f).to_string());
        let ts = crate::runtime::builtin::date::ops::date_string_to_millis(&date_str, fmt_str.as_deref())
            .expect("sema rejects invalid date literal");
        let idx = ctx.add_constant(Value::from_date(ts));
        let dst = compiler.push_reg()?;
        compiler.emit(OpCode::LoadConst { dst, idx }, &expr.span);
        return Ok(dst);
    }

    let src = compile_expr(compiler, value, ctx)?;
    let (fmt_reg, has_reg) = match format {
        Some(f) => {
            let f_reg = compile_expr(compiler, f, ctx)?;
            let h_idx = ctx.add_constant(Value::from_bool(true));
            let h_reg = compiler.push_reg()?;
            compiler.emit(OpCode::LoadConst { dst: h_reg, idx: h_idx }, &expr.span);
            (f_reg, h_reg)
        }
        None => {
            let d_idx = ctx.add_constant(Value::from_bool(false));
            let d_reg = compiler.push_reg()?;
            compiler.emit(OpCode::LoadConst { dst: d_reg, idx: d_idx }, &expr.span);
            (d_reg, d_reg)
        }
    };
    let dst = compiler.push_reg()?;
    compiler.emit(OpCode::DateFromString { dst, src, fmt_src: fmt_reg, has_fmt: has_reg }, &expr.span);
    compiler.next_local = usize::from(dst) + 1;
    compiler.sync_max_locals()?;
    Ok(dst)
}

pub(super) fn expr_array_literal(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let (HirExprKind::ArrayLiteral { elements } | HirExprKind::ArrayOrSetLiteral { elements }) = &expr.kind else { unreachable!() };
    let base = compiler.register_at(compiler.next_local)?;
    for (i, e) in elements.iter().enumerate() {
        let dst = compiler.register_at(usize::from(base) + i)?;
        compiler.next_local = dst as usize;
        let src = compile_expr(compiler, e, ctx)?;
        if src != dst {
            compiler.emit(OpCode::Move { dst, src }, &expr.span);
        }
        compiler.next_local = usize::from(dst) + 1;
        compiler.sync_max_locals()?;
    }
    let dst = base;
    compiler.emit(OpCode::ArrayInit { dst, base, count: elements.len() as u32 }, &expr.span);
    compiler.next_local = usize::from(base) + 1;
    compiler.sync_max_locals()?;
    Ok(dst)
}

pub(super) fn expr_set_literal(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::SetLiteral { set_type: _, elements, range } = &expr.kind else { unreachable!() };
    if let Some(r) = range {
        let start = compile_expr(compiler, &r.start, ctx)?;
        let end = compile_expr(compiler, &r.end, ctx)?;
        let (step, has_step_reg) = if let Some(s) = &r.step {
            let step_reg = compile_expr(compiler, s, ctx)?;
            let h_idx = ctx.add_constant(Value::from_bool(true));
            let h_reg = compiler.push_reg()?;
            compiler.emit(OpCode::LoadConst { dst: h_reg, idx: h_idx }, &expr.span);
            (step_reg, h_reg)
        } else {
            let dummy_idx = ctx.add_constant(Value::from_bool(false));
            let dummy = compiler.push_reg()?;
            compiler.emit(OpCode::LoadConst { dst: dummy, idx: dummy_idx }, &expr.span);
            let f_idx = ctx.add_constant(Value::from_bool(false));
            let f_reg = compiler.push_reg()?;
            compiler.emit(OpCode::LoadConst { dst: f_reg, idx: f_idx }, &expr.span);
            (dummy, f_reg)
        };
        let dst = start;
        compiler.emit(OpCode::SetRange { dst, start, end, step, has_step: has_step_reg }, &expr.span);
        compiler.next_local = usize::from(dst) + 1;
        compiler.sync_max_locals()?;
        Ok(dst)
    } else {
        let base = compiler.register_at(compiler.next_local)?;
        for (i, e) in elements.iter().enumerate() {
            let dst = compiler.register_at(usize::from(base) + i)?;
            compiler.next_local = dst as usize;
            let src = compile_expr(compiler, e, ctx)?;
            if src != dst {
                compiler.emit(OpCode::Move { dst, src }, &expr.span);
            }
            compiler.next_local = usize::from(dst) + 1;
            compiler.sync_max_locals()?;
        }
        let dst = base;
        compiler.emit(OpCode::SetInit { dst, base, count: elements.len() as u32 }, &expr.span);
        compiler.next_local = usize::from(base) + 1;
        compiler.sync_max_locals()?;
        Ok(dst)
    }
}

pub(super) fn expr_map_literal(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::MapLiteral { key_type: _, value_type: _, elements } = &expr.kind else { unreachable!() };
    let base = compiler.register_at(compiler.next_local)?;
    for (i, (k, v)) in elements.iter().enumerate() {
        let k_dst = compiler.register_at(usize::from(base) + i * 2)?;
        compiler.next_local = k_dst as usize;
        let k_src = compile_expr(compiler, k, ctx)?;
        if k_src != k_dst {
            compiler.emit(OpCode::Move { dst: k_dst, src: k_src }, &expr.span);
        }
        compiler.next_local = usize::from(k_dst) + 1;
        compiler.sync_max_locals()?;

        let v_dst = compiler.register_at(usize::from(k_dst) + 1)?;
        compiler.next_local = v_dst as usize;
        let v_src = compile_expr(compiler, v, ctx)?;
        if v_src != v_dst {
            compiler.emit(OpCode::Move { dst: v_dst, src: v_src }, &expr.span);
        }
        compiler.next_local = usize::from(v_dst) + 1;
        compiler.sync_max_locals()?;
    }
    let dst = base;
    compiler.emit(OpCode::MapInit { dst, base, count: elements.len() as u32 }, &expr.span);
    compiler.next_local = usize::from(base) + 1;
    compiler.sync_max_locals()?;
    Ok(dst)
}

pub(super) fn expr_table_literal(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::TableLiteral { columns, rows } = &expr.kind else { unreachable!() };
    let vm_cols = columns.iter()
        .map(|column| crate::vm::object::VMColumn::from_definition(column, ctx.interner))
        .collect();
    let skeleton = Value::from_table(Arc::new(parking_lot::RwLock::new(
        crate::vm::object::TableObj {
            table_name: String::new(),
            columns: vm_cols,
            rows: Vec::new(),
            sql_binding: None,
            sql_where: None,
            pending_op: None,
        }
    )));
    let ncol = columns.iter().filter(|c| !c.is_auto()).count();
    let ci = ctx.add_constant(skeleton);
    let base = compiler.register_at(compiler.next_local)?;

    if rows.len() * ncol > 200 {
        compiler.emit(OpCode::TableBegin { dst: base, skeleton_idx: ci }, &expr.span);
        let row_base = compiler.register_at(usize::from(base) + 1)?;
        for row in rows {
            let mut col_idx = 0;
            compiler.next_local = row_base as usize;
            for val in row {
                let dst = compiler.register_at(usize::from(row_base) + col_idx)?;
                let src = compile_expr(compiler, val, ctx)?;
                if src != dst {
                    compiler.emit(OpCode::Move { dst, src }, &expr.span);
                }
                compiler.next_local = usize::from(dst) + 1;
                compiler.sync_max_locals()?;
                col_idx += 1;
            }
            compiler.emit(OpCode::TableInitRow { tbl_dst: base, base: row_base, col_count: ncol as u8 }, &expr.span);
        }
        compiler.next_local = usize::from(base) + 1;
        compiler.sync_max_locals()?;
        Ok(base)
    } else {
        let mut current_idx = 0;
        for row in rows {
            for val in row {
                let dst = compiler.register_at(usize::from(base) + current_idx)?;
                let src = compile_expr(compiler, val, ctx)?;
                if src != dst {
                    compiler.emit(OpCode::Move { dst, src }, &expr.span);
                }
                compiler.next_local = usize::from(dst) + 1;
                compiler.sync_max_locals()?;
                current_idx += 1;
            }
        }
        compiler.emit(OpCode::TableInit { dst: base, skeleton_idx: ci, base, row_count: rows.len() as u32, col_count: ncol as u32 }, &expr.span);
        compiler.next_local = usize::from(base) + 1;
        compiler.sync_max_locals()?;
        Ok(base)
    }
}

pub(super) fn expr_tuple(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::Tuple(exprs) = &expr.kind else { unreachable!() };
    let base = compiler.register_at(compiler.next_local)?;
    for (i, e) in exprs.iter().enumerate() {
        let dst = compiler.register_at(usize::from(base) + i)?;
        compiler.next_local = dst as usize;
        let src = compile_expr(compiler, e, ctx)?;
        if src != dst {
            compiler.emit(OpCode::Move { dst, src }, &expr.span);
        }
        compiler.next_local = usize::from(dst) + 1;
        compiler.sync_max_locals()?;
    }
    let dst = base;
    compiler.emit(OpCode::ArrayInit { dst, base, count: exprs.len() as u32 }, &expr.span);
    compiler.next_local = usize::from(base) + 1;
    compiler.sync_max_locals()?;
    Ok(dst)
}
