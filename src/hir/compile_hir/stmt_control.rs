use crate::vm::opcode::{OpCode, MethodKind};
use crate::vm::value::Value;
use crate::compiler::compiler::{FunctionCompiler, CompileContext, LoopFrame};
use crate::compiler::CompileResult;
use crate::error::Span;
use crate::hir::hir::{HirBranch, HirExpr, HirStmt, HirStmtKind, HirLocalDef};
use crate::sema::types::Type;
use super::super::compile_expr::compile_expr;
use super::compile_stmt;

fn compile_branch_condition(
    compiler: &mut FunctionCompiler,
    condition: &HirExpr,
    ctx: &mut CompileContext,
    span: &Span,
) -> CompileResult<usize> {
    let saved_next_local = compiler.next_local;
    let condition_reg = compile_expr(compiler, condition, ctx)?;
    let jump = compiler.bytecode.len();
    compiler.emit(OpCode::JumpIfFalse { src: condition_reg, target: 0 }, span);
    compiler.next_local = saved_next_local;
    Ok(jump)
}

pub(super) fn stmt_if(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::If { group, condition, then_branch, else_ifs, else_branch } = &stmt.kind else { unreachable!() };
    let mut end_jumps = Vec::new();
    let jmp_idx = compile_branch_condition(compiler, condition, ctx, &stmt.span)?;

    compile_branch(compiler, HirBranch { group: *group, arm: 0 }, then_branch, ctx, func_locals)?;

    if !else_ifs.is_empty() || else_branch.is_some() {
        end_jumps.push(compiler.bytecode.len());
        compiler.emit(OpCode::Jump { target: 0 }, &stmt.span);
    }
    let jump_target = compiler.bytecode.len() as u32;
    if let OpCode::JumpIfFalse { ref mut target, .. } = compiler.bytecode[jmp_idx] {
        *target = jump_target;
    }

    for (index, (elif_cond, elif_branch)) in else_ifs.iter().enumerate() {
        let elif_jmp = compile_branch_condition(compiler, elif_cond, ctx, &stmt.span)?;

        compile_branch(compiler, HirBranch { group: *group, arm: index + 1 }, elif_branch, ctx, func_locals)?;
        end_jumps.push(compiler.bytecode.len());
        compiler.emit(OpCode::Jump { target: 0 }, &stmt.span);
        let elif_target = compiler.bytecode.len() as u32;
        if let OpCode::JumpIfFalse { ref mut target, .. } = compiler.bytecode[elif_jmp] {
            *target = elif_target;
        }
    }
    if let Some(branch) = else_branch {
        compile_branch(compiler, HirBranch { group: *group, arm: else_ifs.len() + 1 }, branch, ctx, func_locals)?;
    }
    let final_idx = compiler.bytecode.len() as u32;
    for idx in end_jumps {
        if let OpCode::Jump { ref mut target } = compiler.bytecode[idx] {
            *target = final_idx;
        }
    }
    Ok(())
}

fn compile_branch(
    compiler: &mut FunctionCompiler,
    branch: HirBranch,
    body: &[HirStmt],
    ctx: &mut CompileContext,
    func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let bindings = compiler.hir_branch_bindings[branch.group][branch.arm].clone();
    compiler.scopes.push(bindings);
    let result = body.iter().try_for_each(|stmt| compile_stmt(compiler, stmt, ctx, func_locals));
    compiler.scopes.pop();
    result
}

fn integer_loop_bound(expr: &HirExpr, func_locals: &[HirLocalDef], ctx: &CompileContext) -> bool {
    use crate::hir::hir::{HirBinOp, HirExprKind, HirUnOp};
    match &expr.kind {
        HirExprKind::IntLiteral(_) => true,
        HirExprKind::Local(local) => func_locals.get(*local as usize).is_some_and(|def| def.ty == Type::Int),
        HirExprKind::Global(name) => ctx.global_types.get(name) == Some(&Type::Int),
        HirExprKind::Unary { op: HirUnOp::Neg, right } => integer_loop_bound(right, func_locals, ctx),
        HirExprKind::Binary { left, op, right }
            if matches!(op, HirBinOp::Add | HirBinOp::Sub | HirBinOp::Mul | HirBinOp::Div | HirBinOp::Mod) => {
            integer_loop_bound(left, func_locals, ctx) && integer_loop_bound(right, func_locals, ctx)
        }
        _ => false,
    }
}

fn limit_reads_impure(
    expr: &crate::hir::hir::HirExpr,
    locals: &mut std::collections::HashSet<crate::hir::hir::HirLocal>,
    globals: &mut std::collections::HashSet<crate::intern::StringId>,
) -> bool {
    use crate::hir::hir::HirExprKind;
    match &expr.kind {
        HirExprKind::IntLiteral(_)
        | HirExprKind::FloatLiteral(_)
        | HirExprKind::StringLiteral(_)
        | HirExprKind::BoolLiteral(_) => false,
        HirExprKind::Local(l) => {
            locals.insert(*l);
            false
        }
        HirExprKind::Global(g) => {
            globals.insert(*g);
            false
        }
        HirExprKind::Binary { left, right, .. } => {
            limit_reads_impure(left, locals, globals)
                || limit_reads_impure(right, locals, globals)
        }
        HirExprKind::Unary { right, .. } => limit_reads_impure(right, locals, globals),
        HirExprKind::ArrayLiteral { elements }
        | HirExprKind::ArrayOrSetLiteral { elements } => {
            elements.iter().any(|e| limit_reads_impure(e, locals, globals))
        }
        _ => true,
    }
}


fn stmts_touch_limit_vars(
    stmts: &[HirStmt],
    locals: &std::collections::HashSet<crate::hir::hir::HirLocal>,
    globals: &std::collections::HashSet<crate::intern::StringId>,
) -> bool {
    for s in stmts {
        let hit = match &s.kind {
            HirStmtKind::Assign { local, .. }
            | HirStmtKind::Input(local, _)
            | HirStmtKind::JsonBind { target: local, .. }
            | HirStmtKind::FiberDecl { target: local, .. }
            | HirStmtKind::NetRequestStmt { target: local, .. }
            | HirStmtKind::VarDecl { local, .. } => locals.contains(local),
            HirStmtKind::AssignGlobal { name, .. } => globals.contains(name),
            HirStmtKind::If { then_branch, else_ifs, else_branch, .. } => {
                stmts_touch_limit_vars(then_branch, locals, globals)
                    || else_ifs
                        .iter()
                        .any(|(_, b)| stmts_touch_limit_vars(b, locals, globals))
                    || else_branch
                        .iter()
                        .any(|b| stmts_touch_limit_vars(b, locals, globals))
            }

            HirStmtKind::For { local, body, .. } => {
                locals.contains(local) || stmts_touch_limit_vars(body, locals, globals)
            }
            HirStmtKind::While { body, .. }
            | HirStmtKind::InlineBlock { stmts: body, .. } => {
                stmts_touch_limit_vars(body, locals, globals)
            }
            _ => false,
        };
        if hit {
            return true;
        }
    }
    false
}

pub(super) fn stmt_while(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::While { condition, body } = &stmt.kind else { unreachable!() };
    let mut is_opt_candidate = false;
    let mut loop_counter_local = None;
    let mut limit_expr = None;
    let mut is_less = false;
    let mut is_greater = false;
    let mut is_greater_equal = false;

    if let crate::hir::hir::HirExprKind::Binary { left, op, right } = &condition.kind {
        if *op == crate::hir::hir::HirBinOp::Less || *op == crate::hir::hir::HirBinOp::LessEqual {
            if let crate::hir::hir::HirExprKind::Local(l) = &left.kind {
                loop_counter_local = Some(*l);
                limit_expr = Some(right.as_ref());
                is_less = *op == crate::hir::hir::HirBinOp::Less;
                is_opt_candidate = true;
            }
        } else if *op == crate::hir::hir::HirBinOp::Greater || *op == crate::hir::hir::HirBinOp::GreaterEqual {
            if let crate::hir::hir::HirExprKind::Local(l) = &left.kind {
                loop_counter_local = Some(*l);
                limit_expr = Some(right.as_ref());
                is_greater = *op == crate::hir::hir::HirBinOp::Greater;
                is_greater_equal = *op == crate::hir::hir::HirBinOp::GreaterEqual;
                is_opt_candidate = true;
            }
        }
    }

    compiler.loop_stack.push(LoopFrame { breaks: Vec::new(), continues: Vec::new(), fiber_reg: None });
    let is_downward = is_greater || is_greater_equal;

    if is_opt_candidate {
        let mut reads_locals = std::collections::HashSet::new();
        let mut reads_globals = std::collections::HashSet::new();
        let impure = limit_reads_impure(limit_expr.unwrap(), &mut reads_locals, &mut reads_globals);
        let integer_counter = func_locals.get(loop_counter_local.unwrap() as usize)
            .is_some_and(|def| def.ty == Type::Int);
        if !integer_counter || !integer_loop_bound(limit_expr.unwrap(), func_locals, ctx)
            || impure || stmts_touch_limit_vars(body, &reads_locals, &reads_globals) {
            is_opt_candidate = false;
        }
    }

    if is_opt_candidate {
        let counter_reg = compiler.hir_register(loop_counter_local.unwrap())?;
        let limit_src_reg = compile_expr(compiler, limit_expr.unwrap(), ctx)?;

        let limit_reg = compiler.push_reg()?;
        compiler.emit(OpCode::Move { dst: limit_reg, src: limit_src_reg }, &stmt.span);

        let saved_reg_floor = compiler.reg_floor;
        compiler.reg_floor = limit_reg as usize + 1;
        if is_less {
            let one_idx = ctx.add_constant(Value::from_i64(1));
            let one_reg = compiler.push_reg()?;
            compiler.emit(OpCode::LoadConst { dst: one_reg, idx: one_idx }, &stmt.span);
            compiler.emit(OpCode::Sub { dst: limit_reg, src1: limit_reg, src2: one_reg }, &stmt.span);
            compiler.pop_reg();
        } else if is_greater {
            let one_idx = ctx.add_constant(Value::from_i64(1));
            let one_reg = compiler.push_reg()?;
            compiler.emit(OpCode::LoadConst { dst: one_reg, idx: one_idx }, &stmt.span);
            compiler.emit(OpCode::Add { dst: limit_reg, src1: limit_reg, src2: one_reg }, &stmt.span);
            compiler.pop_reg();
        }
        compiler.next_local = compiler.next_local.max(limit_reg as usize + 1);

        let start_p = compiler.bytecode.len();

        let test_reg = compiler.push_reg()?;
        if is_downward {
            compiler.emit(OpCode::GreaterEqual { dst: test_reg, src1: counter_reg, src2: limit_reg }, &stmt.span);
        } else {
            compiler.emit(OpCode::LessEqual { dst: test_reg, src1: counter_reg, src2: limit_reg }, &stmt.span);
        }
        let exit_jmp = compiler.bytecode.len();
        compiler.emit(OpCode::JumpIfFalse { src: test_reg, target: 0 }, &stmt.span);
        compiler.pop_reg();

        let body_p = compiler.bytecode.len();
        for s in body { compile_stmt(compiler, s, ctx, func_locals)?; }

        let len = compiler.bytecode.len();
        let mut fused = false;
        if len > 0 {
            if !is_downward {
                if let OpCode::IncLocal { reg } = compiler.bytecode[len - 1] {
                    if reg == counter_reg {
                        compiler.bytecode.pop();
                        compiler.spans.pop();
                        compiler.emit(OpCode::LoopNext { reg: counter_reg, limit_reg, target: body_p as u32 }, &stmt.span);
                        fused = true;
                    }
                }
            } else {
                if let OpCode::DecLocal { reg } = compiler.bytecode[len - 1] {
                    if reg == counter_reg {
                        compiler.bytecode.pop();
                        compiler.spans.pop();
                        compiler.emit(OpCode::LoopPrev { reg: counter_reg, limit_reg, target: body_p as u32 }, &stmt.span);
                        fused = true;
                    }
                }
            }
        }

        if !fused {
            compiler.emit(OpCode::Jump { target: start_p as u32 }, &stmt.span);
        }

        let exit_target = compiler.bytecode.len() as u32;
        if let OpCode::JumpIfFalse { ref mut target, .. } = compiler.bytecode[exit_jmp] { *target = exit_target; }

        let frame = compiler.loop_stack.pop().unwrap();
        let breaks = frame.breaks;
        let continues = frame.continues;
        let end_label = compiler.bytecode.len() as u32;
        for b in breaks { if let OpCode::Jump { ref mut target } = compiler.bytecode[b] { *target = end_label; } }
        for c in continues { if let OpCode::Jump { ref mut target } = compiler.bytecode[c] { *target = start_p as u32; } }

        compiler.reg_floor = saved_reg_floor;
        compiler.pop_reg();
    } else {
        let start_p = compiler.bytecode.len();
        let cond_reg = compile_expr(compiler, condition, ctx)?;
        let exit_jmp = compiler.bytecode.len();
        compiler.emit(OpCode::JumpIfFalse { src: cond_reg, target: 0 }, &stmt.span);
        compiler.pop_reg();
        for s in body { compile_stmt(compiler, s, ctx, func_locals)?; }
        compiler.emit(OpCode::Jump { target: start_p as u32 }, &stmt.span);
        let exit_target = compiler.bytecode.len() as u32;
        if let OpCode::JumpIfFalse { ref mut target, .. } = compiler.bytecode[exit_jmp] { *target = exit_target; }
        let frame = compiler.loop_stack.pop().unwrap();
        let breaks = frame.breaks;
        let continues = frame.continues;
        let end_label = compiler.bytecode.len() as u32;
        for b in breaks { if let OpCode::Jump { ref mut target } = compiler.bytecode[b] { *target = end_label; } }
        for c in continues { if let OpCode::Jump { ref mut target } = compiler.bytecode[c] { *target = start_p as u32; } }
    }
    Ok(())
}

pub(super) fn stmt_for(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::For { local, value_local, start, end, step, body, iter_type } = &stmt.kind else { unreachable!() };
    let saved_next_local = compiler.next_local;
    match iter_type {
        crate::frontend::ast::stmt::ForIterType::KeyValue => {
            let iterable_reg_raw = compile_expr(compiler, start, ctx)?;
            compiler.next_local = saved_next_local;
            let receiver_reg = compiler.push_reg()?;
            compiler.emit(OpCode::Move { dst: receiver_reg, src: iterable_reg_raw }, &stmt.span);
            let pad_reg = compiler.push_reg()?;
            let keys_reg = compiler.push_reg()?;
            compiler.emit(OpCode::MethodCall { dst: keys_reg, kind: MethodKind::Keys, base: receiver_reg, arg_count: 0 }, &stmt.span);
            let arg_reg = compiler.push_reg()?;
            let size_reg = compiler.push_reg()?;
            let index_reg = compiler.push_reg()?;
            compiler.emit(OpCode::MethodCall { dst: size_reg, kind: MethodKind::Size, base: keys_reg, arg_count: 0 }, &stmt.span);
            let zero_idx = ctx.add_constant(Value::from_i64(0));
            compiler.emit(OpCode::LoadConst { dst: index_reg, idx: zero_idx }, &stmt.span);
            let key_reg = compiler.hir_register(*local)?;
            let value_reg = value_local.map(|v| compiler.hir_register(v)).transpose()?.unwrap_or(key_reg);
            compiler.loop_stack.push(LoopFrame { breaks: Vec::new(), continues: Vec::new(), fiber_reg: None });
            let test_reg = compiler.push_reg()?;
            compiler.emit(OpCode::Less { dst: test_reg, src1: index_reg, src2: size_reg }, &stmt.span);
            let exit_jmp = compiler.bytecode.len();
            compiler.emit(OpCode::JumpIfFalse { src: test_reg, target: 0 }, &stmt.span);
            compiler.pop_reg();
            let body_start = compiler.bytecode.len();
            compiler.emit(OpCode::Move { dst: arg_reg, src: index_reg }, &stmt.span);
            compiler.emit(OpCode::MethodCall { dst: key_reg, kind: MethodKind::Get, base: keys_reg, arg_count: 1 }, &stmt.span);
            compiler.emit(OpCode::Move { dst: pad_reg, src: key_reg }, &stmt.span);
            compiler.emit(OpCode::MethodCall { dst: value_reg, kind: MethodKind::Get, base: receiver_reg, arg_count: 1 }, &stmt.span);
            for s in body {
                compile_stmt(compiler, s, ctx, func_locals)?;
            }
            let cont_label = compiler.bytecode.len();
            compiler.emit(OpCode::ArrayLoopNext { idx_reg: index_reg, size_reg, target: body_start as u32 }, &stmt.span);
            let end_label = compiler.bytecode.len() as u32;
            if let OpCode::JumpIfFalse { ref mut target, .. } = compiler.bytecode[exit_jmp] {
                *target = end_label;
            }
            let frame = compiler.loop_stack.pop().unwrap();
            let breaks = frame.breaks;
            let continues = frame.continues;
            for b in breaks {
                if let OpCode::Jump { ref mut target } = compiler.bytecode[b] {
                    *target = end_label;
                }
            }
            for c in continues {
                if let OpCode::Jump { ref mut target } = compiler.bytecode[c] {
                    *target = cont_label as u32;
                }
            }
            compiler.pop_reg();
        }
        crate::frontend::ast::stmt::ForIterType::Range => {
            let start_reg_raw = compile_expr(compiler, start, ctx)?;
            let loop_var_reg = compiler.hir_register(*local)?;
            compiler.emit(OpCode::Move { dst: loop_var_reg, src: start_reg_raw }, &stmt.span);
            compiler.next_local = saved_next_local;

            let limit_reg = compile_expr(compiler, end, ctx)?;
            compiler.next_local = compiler.next_local.max(limit_reg as usize + 1);
            compiler.loop_stack.push(LoopFrame { breaks: Vec::new(), continues: Vec::new(), fiber_reg: None });
            let start_p = compiler.bytecode.len();
            let saved_next_local = compiler.next_local;
            let test_reg = compiler.push_reg()?;
            compiler.emit(OpCode::LessEqual { dst: test_reg, src1: loop_var_reg, src2: limit_reg }, &stmt.span);
            let exit_jmp = compiler.bytecode.len();
            compiler.emit(OpCode::JumpIfFalse { src: test_reg, target: 0 }, &stmt.span);
            compiler.pop_reg();

            let body_p = compiler.bytecode.len();
            let mut last_stmt_start = body_p;
            let body_len = body.len();
            for (i, s) in body.iter().enumerate() {
                if i == body_len - 1 { last_stmt_start = compiler.bytecode.len(); }
                compile_stmt(compiler, s, ctx, func_locals)?;
            }
            compiler.next_local = saved_next_local;
            let mut cont_label = compiler.bytecode.len();
            if step.is_none() {
                let len = compiler.bytecode.len();
                let mut fused = false;
                let has_continues = if let Some(l) = compiler.loop_stack.last() {
                    !l.continues.is_empty()
                } else {
                    false
                };
                if len == last_stmt_start + 1 && !has_continues {
                    match compiler.bytecode[len - 1] {
                        OpCode::IncVar { idx } => {
                            compiler.bytecode.pop(); compiler.spans.pop();
                            cont_label = compiler.bytecode.len();
                            compiler.emit(OpCode::IncVarLoopNext { g_idx: idx, reg: loop_var_reg, limit_reg, target: body_p as u32 }, &stmt.span);
                            fused = true;
                        }
                        OpCode::IncLocal { reg } => {
                            compiler.bytecode.pop(); compiler.spans.pop();
                            cont_label = compiler.bytecode.len();
                            compiler.emit(OpCode::IncLocalLoopNext { inc_reg: reg, reg: loop_var_reg, limit_reg, target: body_p as u32 }, &stmt.span);
                            fused = true;
                        }
                        _ => {}
                    }
                }
                if !fused { compiler.emit(OpCode::LoopNext { reg: loop_var_reg, limit_reg, target: body_p as u32 }, &stmt.span); }
            } else {
                let step_reg = compile_expr(compiler, step.as_ref().unwrap(), ctx)?;
                compiler.emit(OpCode::Add { dst: loop_var_reg, src1: loop_var_reg, src2: step_reg }, &stmt.span);
                compiler.emit(OpCode::Jump { target: start_p as u32 }, &stmt.span);
                compiler.pop_reg();
            }
            let end_label = compiler.bytecode.len() as u32;
            if let OpCode::JumpIfFalse { ref mut target, .. } = compiler.bytecode[exit_jmp] {
                *target = end_label;
            }
            let frame = compiler.loop_stack.pop().unwrap();
            let breaks = frame.breaks;
            let continues = frame.continues;
            for b in breaks {
                if let OpCode::Jump { ref mut target } = compiler.bytecode[b] {
                    *target = end_label;
                }
            }
            for c in continues {
                if let OpCode::Jump { ref mut target } = compiler.bytecode[c] {
                    *target = cont_label as u32;
                }
            }
            compiler.pop_reg();
        }
        crate::frontend::ast::stmt::ForIterType::Array | crate::frontend::ast::stmt::ForIterType::Set => {
            let source_reg_raw = compile_expr(compiler, start, ctx)?;
            compiler.next_local = saved_next_local;
            let receiver_reg = compiler.push_reg()?;
            if *iter_type == crate::frontend::ast::stmt::ForIterType::Set {
                compiler.emit(OpCode::MethodCall { dst: receiver_reg, kind: MethodKind::Values, base: source_reg_raw, arg_count: 0 }, &stmt.span);
            } else {
                compiler.emit(OpCode::Move { dst: receiver_reg, src: source_reg_raw }, &stmt.span);
            }
            let arg_reg = compiler.push_reg()?;
            let size_reg = compiler.push_reg()?;
            let index_reg = compiler.push_reg()?;
            compiler.emit(OpCode::MethodCall { dst: size_reg, kind: MethodKind::Size, base: receiver_reg, arg_count: 0 }, &stmt.span);
            let zero_idx = ctx.add_constant(Value::from_i64(0));
            compiler.emit(OpCode::LoadConst { dst: index_reg, idx: zero_idx }, &stmt.span);
            let loop_var_reg = compiler.hir_register(*local)?;
            compiler.loop_stack.push(LoopFrame { breaks: Vec::new(), continues: Vec::new(), fiber_reg: None });
            let test_reg = compiler.push_reg()?;
            compiler.emit(OpCode::Less { dst: test_reg, src1: index_reg, src2: size_reg }, &stmt.span);
            let exit_jmp = compiler.bytecode.len();
            compiler.emit(OpCode::JumpIfFalse { src: test_reg, target: 0 }, &stmt.span);
            compiler.pop_reg();
            let body_start = compiler.bytecode.len();
            compiler.emit(OpCode::Move { dst: arg_reg, src: index_reg }, &stmt.span);
            if *iter_type == crate::frontend::ast::stmt::ForIterType::Set {
                compiler.emit(OpCode::GetIndex { dst: loop_var_reg, container: receiver_reg, index: arg_reg }, &stmt.span);
            } else {
                compiler.emit(OpCode::MethodCall { dst: loop_var_reg, kind: MethodKind::Get, base: receiver_reg, arg_count: 1 }, &stmt.span);
            }
            for s in body {
                compile_stmt(compiler, s, ctx, func_locals)?;
            }
            let cont_label = compiler.bytecode.len();
            compiler.emit(OpCode::ArrayLoopNext { idx_reg: index_reg, size_reg, target: body_start as u32 }, &stmt.span);
            let end_label = compiler.bytecode.len() as u32;
            if let OpCode::JumpIfFalse { ref mut target, .. } = compiler.bytecode[exit_jmp] {
                *target = end_label;
            }
            let frame = compiler.loop_stack.pop().unwrap();
            let breaks = frame.breaks;
            let continues = frame.continues;
            for b in breaks {
                if let OpCode::Jump { ref mut target } = compiler.bytecode[b] {
                    *target = end_label;
                }
            }
            for c in continues {
                if let OpCode::Jump { ref mut target } = compiler.bytecode[c] {
                    *target = cont_label as u32;
                }
            }
        }
        crate::frontend::ast::stmt::ForIterType::Fiber => {
            let fiber_reg = compile_expr(compiler, start, ctx)?;
            let loop_var_reg = compiler.hir_register(*local)?;
            compiler.loop_stack.push(LoopFrame { breaks: Vec::new(), continues: Vec::new(), fiber_reg: Some(fiber_reg as usize) });
            let start_label = compiler.bytecode.len();
            let saved_next_local = compiler.next_local;
            let test_reg = compiler.push_reg()?;
            compiler.emit(OpCode::MethodCall { dst: test_reg, kind: MethodKind::IsDone, base: fiber_reg, arg_count: 0 }, &stmt.span);
            let exit_jmp = compiler.bytecode.len();
            compiler.emit(OpCode::JumpIfTrue { src: test_reg, target: 0 }, &stmt.span);
            compiler.pop_reg();
            compiler.emit(OpCode::MethodCall { dst: loop_var_reg, kind: MethodKind::Next, base: fiber_reg, arg_count: 0 }, &stmt.span);
            compiler.emit(OpCode::MethodCall { dst: test_reg, kind: MethodKind::IsDone, base: fiber_reg, arg_count: 0 }, &stmt.span);
            let completed_jmp = compiler.bytecode.len();
            compiler.emit(OpCode::JumpIfTrue { src: test_reg, target: 0 }, &stmt.span);
            for s in body {
                compile_stmt(compiler, s, ctx, func_locals)?;
            }
            compiler.next_local = saved_next_local;
            let cont_label = compiler.bytecode.len();
            compiler.emit(OpCode::Jump { target: start_label as u32 }, &stmt.span);
            let end_label = compiler.bytecode.len() as u32;
            if let OpCode::JumpIfTrue { ref mut target, .. } = compiler.bytecode[exit_jmp] {
                *target = end_label;
            }
            if let OpCode::JumpIfTrue { ref mut target, .. } = compiler.bytecode[completed_jmp] {
                *target = end_label;
            }
            let frame = compiler.loop_stack.pop().unwrap();
            let breaks = frame.breaks;
            let continues = frame.continues;
            for b in breaks {
                if let OpCode::Jump { ref mut target } = compiler.bytecode[b] {
                    *target = end_label;
                }
            }
            for c in continues {
                if let OpCode::Jump { ref mut target } = compiler.bytecode[c] {
                    *target = cont_label as u32;
                }
            }

        }
    }
    Ok(())
}

pub(super) fn stmt_break(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    _ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::Break = &stmt.kind else { unreachable!() };
    if let Some(&LoopFrame { fiber_reg: Some(fiber_reg_idx), .. }) = compiler.loop_stack.last() {
        let tmp = compiler.push_reg()?;
        compiler.emit(OpCode::MethodCall { dst: tmp, kind: MethodKind::Close, base: compiler.register_at(fiber_reg_idx)?, arg_count: 0 }, &stmt.span);
        compiler.pop_reg();
    }
    let jmp = compiler.bytecode.len();
    compiler.emit(OpCode::Jump { target: 0 }, &stmt.span);
    if let Some(l) = compiler.loop_stack.last_mut() {
        l.breaks.push(jmp);
    }
    Ok(())
}

pub(super) fn stmt_continue(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    _ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::Continue = &stmt.kind else { unreachable!() };
    let jmp = compiler.bytecode.len();
    compiler.emit(OpCode::Jump { target: 0 }, &stmt.span);
    if let Some(l) = compiler.loop_stack.last_mut() {
        l.continues.push(jmp);
    }
    Ok(())
}
