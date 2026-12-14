use std::sync::Arc;
use crate::vm::opcode::{OpCode, Chunk, MethodKind};
use crate::vm::value::Value;
use crate::compiler::{FunctionCompiler, CompileContext, CompileResult};
use crate::hir::hir::{HirExpr, HirExprKind};
use super::compile_expr;
use super::collect_captures_hir;
use super::HIR_CAPTURE_MAP;
use super::helpers::lambda_outer_names;

pub(super) fn expr_local(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    _ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::Local(local) = &expr.kind else { unreachable!() };
    if compiler.hir_locals.get(*local as usize).is_some() {
        return compiler.hir_register(*local);
    }
    let name = HIR_CAPTURE_MAP.with(|c| c.borrow().get(local).cloned());
    if let Some(name_id) = name {
        if let Some(slot) = compiler.lookup_local(&name_id) {
            compiler.register_at(slot)
        } else {
            compiler.register_at(*local as usize)
        }
    } else {
        compiler.register_at(*local as usize)
    }
}

pub(super) fn expr_global(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let name = match &expr.kind {
        HirExprKind::Global(name) | HirExprKind::UnresolvedName(name) => name,
        _ => unreachable!(),
    };
    if compiler.is_table_lambda {
        if matches!(expr.kind, HirExprKind::Global(_)) {
            if let Some(slot) = compiler.lookup_local(name) {
                return compiler.register_at(slot);
            }
        }
    }
    let dst = compiler.push_reg()?;
    if compiler.is_table_lambda && matches!(expr.kind, HirExprKind::UnresolvedName(_)) {
        let s = ctx.interner.lookup(*name).to_string();
        let mi = ctx.add_constant(Value::from_string(Arc::new(crate::vm::object::StringObj::new(s.into_bytes()))));
        compiler.emit(OpCode::MethodCallCustom { dst, method_name_idx: mi, base: 0, arg_count: 0 }, &expr.span);
    } else {
        let idx = ctx.globals.get(name).copied().unwrap_or(0);
        compiler.emit(OpCode::GetVar { dst, idx: idx as u32 }, &expr.span);
    }
    Ok(dst)
}

pub(super) fn expr_random_int(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::RandomInt { min, max, step } = &expr.kind else { unreachable!() };
    let min_reg = compile_expr(compiler, min, ctx)?;
    let max_reg = compile_expr(compiler, max, ctx)?;
    let (step_reg, has_step_reg) = if let Some(s) = step {
        let s_reg = compile_expr(compiler, s, ctx)?;
        let h_idx = ctx.add_constant(Value::from_bool(true));
        let h_reg = compiler.push_reg()?;
        compiler.emit(OpCode::LoadConst { dst: h_reg, idx: h_idx }, &expr.span);
        (s_reg, h_reg)
    } else {
        let dummy_idx = ctx.add_constant(Value::from_bool(false));
        let dummy = compiler.push_reg()?;
        compiler.emit(OpCode::LoadConst { dst: dummy, idx: dummy_idx }, &expr.span);
        let f_idx = ctx.add_constant(Value::from_bool(false));
        let f_reg = compiler.push_reg()?;
        compiler.emit(OpCode::LoadConst { dst: f_reg, idx: f_idx }, &expr.span);
        (dummy, f_reg)
    };
    let dst = min_reg;
    compiler.emit(
        OpCode::RandomInt {
            dst,
            min: min_reg,
            max: max_reg,
            step: step_reg,
            has_step: has_step_reg,
        },
        &expr.span,
    );
    compiler.next_local = usize::from(dst) + 1;
    compiler.sync_max_locals()?;
    Ok(dst)
}

pub(super) fn expr_random_float(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::RandomFloat { min, max, step } = &expr.kind else { unreachable!() };
    let min_reg = compile_expr(compiler, min, ctx)?;
    let max_reg = compile_expr(compiler, max, ctx)?;
    let (step_reg, has_step_reg) = if let Some(s) = step {
        let s_reg = compile_expr(compiler, s, ctx)?;
        let h_idx = ctx.add_constant(Value::from_bool(true));
        let h_reg = compiler.push_reg()?;
        compiler.emit(OpCode::LoadConst { dst: h_reg, idx: h_idx }, &expr.span);
        (s_reg, h_reg)
    } else {
        let dummy_idx = ctx.add_constant(Value::from_bool(false));
        let dummy = compiler.push_reg()?;
        compiler.emit(OpCode::LoadConst { dst: dummy, idx: dummy_idx }, &expr.span);
        let f_idx = ctx.add_constant(Value::from_bool(false));
        let f_reg = compiler.push_reg()?;
        compiler.emit(OpCode::LoadConst { dst: f_reg, idx: f_idx }, &expr.span);
        (dummy, f_reg)
    };
    let dst = min_reg;
    compiler.emit(
        OpCode::RandomFloat {
            dst,
            min: min_reg,
            max: max_reg,
            step: step_reg,
            has_step: has_step_reg,
        },
        &expr.span,
    );
    compiler.next_local = usize::from(dst) + 1;
    compiler.sync_max_locals()?;
    Ok(dst)
}

pub(super) fn expr_random_choice(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::RandomChoice { set } = &expr.kind else { unreachable!() };
    let src = compile_expr(compiler, set, ctx)?;
    let dst = compiler.push_reg()?;
    compiler.emit(OpCode::RandomChoice { dst, src }, &expr.span);
    compiler.next_local = usize::from(dst) + 1;
    compiler.sync_max_locals()?;
    Ok(dst)
}

pub(super) fn expr_as(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::As { expr: inner, name } = &expr.kind else { unreachable!() };
    let src = compile_expr(compiler, inner, ctx)?;
    if let Some(slot) = compiler.lookup_local(name) {
        compiler.emit(OpCode::Move { dst: compiler.register_at(slot)?, src }, &expr.span);
        Ok(src)
    } else if let Some(&idx) = ctx.globals.get(name) {
        compiler.emit(OpCode::SetVar { idx: idx as u32, src }, &expr.span);
        Ok(src)
    } else {
        let slot = src as usize;
        compiler.define_local(*name, slot);
        if slot >= compiler.next_local {
            compiler.next_local = slot + 1;
            compiler.sync_max_locals()?;
        }
        Ok(src)
    }
}

pub(super) fn expr_module_call(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::ModuleCall { module, method, args } = &expr.kind else { unreachable!() };
    let method_name = ctx.interner.lookup(*method).to_string();
    Ok(match module {
        crate::frontend::lexer::TokenKind::Identifier(id) if ctx.interner.lookup(*id) == "mail" => {
            let operation = crate::mail::contract::TemplateOperation::from_name(&method_name)
                .expect("checked mail template operation");
            let source = compile_expr(compiler, args[0].expr(), ctx)?;
            let data = if args.len() == 2 { compile_expr(compiler, args[1].expr(), ctx)? } else { source };
            let dst = compiler.push_reg()?;
            compiler.emit(OpCode::MailTemplate { dst, source, data, operation }, &expr.span);
            dst
        }
        crate::frontend::lexer::TokenKind::Net => {
            match method_name.as_str() {
                "get" | "post" | "put" | "delete" | "patch" | "head" | "options" => {
                    let url_src = compile_expr(compiler, args[0].expr(), ctx)?;
                    let body_src = if let Some(arg) = args.get(1) {
                        compile_expr(compiler, arg.expr(), ctx)?
                    } else {
                        let f = ctx.add_constant(Value::from_bool(false));
                        let r = compiler.push_reg()?;
                        compiler.emit(OpCode::LoadConst { dst: r, idx: f }, &expr.span);
                        r
                    };
                    let method_idx = ctx.add_constant(Value::from_string(Arc::new(crate::vm::object::StringObj::new(method_name.into_bytes()))));
                    let dst = url_src;
                    compiler.emit(OpCode::HttpCall { dst, method_idx, url_src, body_src }, &expr.span);
                    compiler.next_local = usize::from(dst) + 1; compiler.sync_max_locals()?;
                    dst
                }
                "respond" => {
                    let status_src = compile_expr(compiler, args[0].expr(), ctx)?;
                    let body_src = compile_expr(compiler, args[1].expr(), ctx)?;
                    let headers_src = if let Some(arg) = args.get(2) {
                        compile_expr(compiler, arg.expr(), ctx)?
                    } else {
                        let f = ctx.add_constant(Value::from_bool(false));
                        let r = compiler.push_reg()?;
                        compiler.emit(OpCode::LoadConst { dst: r, idx: f }, &expr.span);
                        r
                    };
                    let dst = status_src;
                    compiler.emit(OpCode::HttpRespond { dst, status_src, body_src, headers_src }, &expr.span);
                    compiler.next_local = usize::from(dst) + 1;
                    dst
                }
                _ => compiler.push_reg()?
            }
        }
        crate::frontend::lexer::TokenKind::Json => {
            match method_name.as_str() {
                "parse" => {
                    let src = compile_expr(compiler, args[0].expr(), ctx)?;
                    let dst = compiler.push_reg()?;
                    compiler.emit(OpCode::JsonParse { dst, src }, &expr.span);
                    compiler.next_local = usize::from(dst) + 1;
                    compiler.sync_max_locals()?;
                    dst
                }
                "toStr" | "stringify" => {
                    let base = compiler.register_at(compiler.next_local)?;
                    let receiver_reg = compile_expr(compiler, args[0].expr(), ctx)?;
                    if receiver_reg != base { compiler.emit(OpCode::Move { dst: base, src: receiver_reg }, &expr.span); }
                    compiler.next_local = usize::from(base) + 1;
                    let dst = compiler.push_reg()?;
                    compiler.emit(OpCode::MethodCall { dst, kind: MethodKind::ToStr, base, arg_count: 0 }, &expr.span);
                    compiler.next_local = usize::from(dst) + 1;
                    dst
                }
                _ => compiler.push_reg()?
            }
        }
        crate::frontend::lexer::TokenKind::Crypto => {
            match method_name.as_str() {
                "hash" => {
                    let pass_src = compile_expr(compiler, args[0].expr(), ctx)?;
                    let alg_src = if let Some(arg) = args.get(1) {
                        compile_expr(compiler, arg.expr(), ctx)?
                    } else {
                        let s = ctx.add_constant(Value::from_string(Arc::new(crate::vm::object::StringObj::new(b"sha256".to_vec()))));
                        let r = compiler.push_reg()?;
                        compiler.emit(OpCode::LoadConst { dst: r, idx: s }, &expr.span);
                        r
                    };
                    let dst = compiler.push_reg()?;
                    compiler.emit(OpCode::CryptoHash { dst, pass_src, alg_src }, &expr.span);
                    compiler.next_local = usize::from(dst) + 1;
                    compiler.sync_max_locals()?;
                    dst
                }
                "verify" => {
                    let pass_src = compile_expr(compiler, args[0].expr(), ctx)?;
                    let hash_src = compile_expr(compiler, args[1].expr(), ctx)?;
                    let alg_src = if let Some(arg) = args.get(2) {
                        compile_expr(compiler, arg.expr(), ctx)?
                    } else {
                        let s = ctx.add_constant(Value::from_string(Arc::new(crate::vm::object::StringObj::new(b"sha256".to_vec()))));
                        let r = compiler.push_reg()?;
                        compiler.emit(OpCode::LoadConst { dst: r, idx: s }, &expr.span);
                        r
                    };
                    let dst = compiler.push_reg()?;
                    compiler.emit(OpCode::CryptoVerify { dst, pass_src, hash_src, alg_src }, &expr.span);
                    compiler.next_local = usize::from(dst) + 1;
                    compiler.sync_max_locals()?;
                    dst
                }
                "token" => {
                    let len_src = if let Some(arg) = args.get(0) {
                        compile_expr(compiler, arg.expr(), ctx)?
                    } else {
                        let i = ctx.add_constant(Value::from_i64(32));
                        let r = compiler.push_reg()?;
                        compiler.emit(OpCode::LoadConst { dst: r, idx: i }, &expr.span);
                        r
                    };
                    let dst = compiler.push_reg()?;
                    compiler.emit(OpCode::CryptoToken { dst, len_src }, &expr.span);
                    compiler.next_local = usize::from(dst) + 1;
                    compiler.sync_max_locals()?;
                    dst
                }
                _ => compiler.push_reg()?
            }
        }
        crate::frontend::lexer::TokenKind::Env => {
            match method_name.as_str() {
                "get" => {
                    let src = compile_expr(compiler, args[0].expr(), ctx)?;
                    let dst = compiler.push_reg()?;
                    compiler.emit(OpCode::EnvGet { dst, src }, &expr.span);
                    compiler.next_local = usize::from(dst) + 1;
                    compiler.sync_max_locals()?;
                    dst
                }
                "args" => {
                    let dst = compiler.push_reg()?;
                    compiler.emit(OpCode::EnvArgs { dst }, &expr.span);
                    dst
                }
                _ => compiler.push_reg()?
            }
        }
        crate::frontend::lexer::TokenKind::Date => {
            if method_name == "now" {
                let dst = compiler.push_reg()?;
                compiler.emit(OpCode::DateNow { dst }, &expr.span);
                dst
            } else { compiler.push_reg()? }
        }
        crate::frontend::lexer::TokenKind::Perf => {
            let dst = compiler.push_reg()?;
            match method_name.as_str() {
                "ms" => compiler.emit(OpCode::PerfMs { dst }, &expr.span),
                "us" => compiler.emit(OpCode::PerfUs { dst }, &expr.span),
                "ns" => compiler.emit(OpCode::PerfNs { dst }, &expr.span),
                _ => {}
            }
            dst
        }
        crate::frontend::lexer::TokenKind::Store => {
            let base = compiler.register_at(compiler.next_local)?;
            let mut arg_count = 0u8;
            for arg in args {
                let arg_reg = compiler.register_at(usize::from(base) + usize::from(arg_count))?;
                compiler.next_local = arg_reg as usize;
                let src = compile_expr(compiler, arg.expr(), ctx)?;
                if src != arg_reg { compiler.emit(OpCode::Move { dst: arg_reg, src }, &expr.span); }
                arg_count += 1;
            }
            compiler.next_local = usize::from(base) + usize::from(arg_count);
            compiler.sync_max_locals()?;
            let dst = base;
            match method_name.as_str() {
                "write"  => compiler.emit(OpCode::StoreWrite { dst, base }, &expr.span),
                "read"   => compiler.emit(OpCode::StoreRead { dst, base }, &expr.span),
                "append" => compiler.emit(OpCode::StoreAppend { dst, base }, &expr.span),
                "exists" => compiler.emit(OpCode::StoreExists { dst, base }, &expr.span),
                "delete" => compiler.emit(OpCode::StoreDelete { dst, base }, &expr.span),
                "list"   => compiler.emit(OpCode::StoreList { dst, base }, &expr.span),
                "isDir"  => compiler.emit(OpCode::StoreIsDir { dst, base }, &expr.span),
                "size"   => compiler.emit(OpCode::StoreSize { dst, base }, &expr.span),
                "mkdir"  => compiler.emit(OpCode::StoreMkdir { dst, base }, &expr.span),
                "glob"   => compiler.emit(OpCode::StoreGlob { dst, base }, &expr.span),
                "zip"    => compiler.emit(OpCode::StoreZip { dst, base }, &expr.span),
                "zipFiles" => compiler.emit(OpCode::StoreZipFiles { dst, paths: base, target: base + 1 }, &expr.span),
                "unzip"  => compiler.emit(OpCode::StoreUnzip { dst, base }, &expr.span),
                _ => {
                    return compiler.push_reg();
                }
            };
            compiler.next_local = usize::from(dst) + 1;
            dst
        }
        _ => compiler.push_reg()?,
    })
}

pub(super) fn expr_terminal_command(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::TerminalCommand(cmd_id, args) = &expr.kind else { unreachable!() };
    let cmd = ctx.interner.lookup(*cmd_id);
    let dst = compiler.push_reg()?;
    if cmd == "exit" { compiler.emit(OpCode::TerminalExit { dst }, &expr.span); }
    else if cmd == "clear" { compiler.emit(OpCode::TerminalClear { dst }, &expr.span); }
    else if cmd == "run" {
        if let Some(a) = args.get(0) {
            let cmd_src = compile_expr(compiler, a, ctx)?;
            compiler.emit(OpCode::TerminalRun { dst, cmd_src }, &expr.span);
            compiler.next_local = usize::from(dst) + 1;
        }
    } else if cmd == "raw" { compiler.emit(OpCode::TerminalRaw { dst }, &expr.span); }
    else if cmd == "normal" || cmd == "cooked" { compiler.emit(OpCode::TerminalNormal { dst }, &expr.span); }
    else if cmd == "cursor" {
        if let Some(a) = args.get(0) {
            let val_str = match &a.kind {
                HirExprKind::Tag(id) => ctx.interner.lookup(*id),
                _ => "",
            };
            if val_str == "on" { compiler.emit(OpCode::TerminalCursor { dst, on: true }, &expr.span); }
            else if val_str == "off" { compiler.emit(OpCode::TerminalCursor { dst, on: false }, &expr.span); }
        }
    } else if cmd == "move" {
        if args.len() >= 2 {
            let x_src = compile_expr(compiler, &args[0], ctx)?;
            let y_src = compile_expr(compiler, &args[1], ctx)?;
            compiler.emit(OpCode::TerminalMove { dst, x_src, y_src }, &expr.span);
            compiler.next_local = usize::from(dst) + 1;
        }
    } else if cmd == "write" {
        if let Some(a) = args.get(0) {
            let src = compile_expr(compiler, a, ctx)?;
            compiler.emit(OpCode::TerminalWrite { dst, src }, &expr.span);
            compiler.next_local = usize::from(dst) + 1;
        }
    }
    compiler.sync_max_locals()?;
    Ok(dst)
}

pub(super) fn expr_lambda(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::Lambda { params, return_type: _, body, locals: _ } = &expr.kind else { unreachable!() };
    let mut names = lambda_outer_names();
    let flat_locals = compiler.convert_to_flat_locals();
    let mut captures = Vec::new();

    collect_captures_hir(body, &flat_locals, &names, &mut captures);
    let mut sub = FunctionCompiler::new(false, Some(flat_locals));
    for (i, param) in params.iter().enumerate() {
        sub.define_local(param.name, i);
    }
    for capture in &captures { sub.lookup_local(&capture.name); }
    sub.next_local = params.len() + captures.len();
    sub.sync_max_locals()?;

    names.extend(params.iter().map(|param| (param.local, param.name)));
    let old_map = HIR_CAPTURE_MAP.with(|map| map.replace(names));

    let result = compile_expr(&mut sub, body, ctx);

    HIR_CAPTURE_MAP.with(|c| {
        *c.borrow_mut() = old_map;
    });
    let res = result?;
    sub.emit(OpCode::Return { src: res }, &expr.span);

    let fid = ctx.functions.len();
    ctx.functions.push(std::sync::Arc::new(Chunk::new(sub.bytecode, sub.spans, false, sub.max_locals_used.max(sub.next_local), "lambda".to_string(), params.len())));
    let f_val = Value::from_function(fid as u32);
    let f_idx = ctx.add_constant(f_val);
    let dst = compiler.push_reg()?;
    compiler.emit(OpCode::LoadConst { dst, idx: f_idx }, &expr.span);
    Ok(dst)
}

pub(super) fn expr_yield(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::Yield(v) = &expr.kind else { unreachable!() };
    let src = compile_expr(compiler, v, ctx)?;
    compiler.emit(OpCode::Yield { src }, &expr.span);
    Ok(src)
}

pub(super) fn expr_database_literal(
    compiler: &mut FunctionCompiler,
    expr: &HirExpr,
    ctx: &mut CompileContext,
) -> CompileResult<u8> {
    let HirExprKind::DatabaseLiteral(fields) = &expr.kind else { unreachable!() };
    crate::compiler::compile_decl::compile_database_fields(
        compiler, fields.iter().map(|(name, value)| (*name, value)), ctx, &expr.span, compile_expr,
    )
}
