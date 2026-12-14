use std::sync::Arc;
use crate::intern::StringId;
use crate::error::Span;
use crate::hir::hir::{HirExpr, HirExprKind, HirArgument};
use crate::vm::opcode::{OpCode, MethodKind, TypeTag, Chunk};
use crate::vm::value::Value;
use crate::vm::object::StringObj;
use crate::compiler::{FunctionCompiler, CompileContext, CompileResult};
use super::{compile_expr, collect_captures_hir, HIR_CAPTURE_MAP};

pub(crate) fn compile_special_function_call(
    fc: &mut FunctionCompiler,
    name: StringId,
    args: &[HirArgument],
    expr_span: &Span,
    ctx: &mut CompileContext,
) -> CompileResult<Option<u8>> {
    let name_str = ctx.interner.lookup(name).to_string();
    if name_str == "terminal.input" {
        let dst = fc.push_reg()?;
        fc.emit(OpCode::Input { dst, ty: TypeTag::Unknown }, expr_span);
        return Ok(Some(dst));
    }
    if args.len() != 1 { return Ok(None); }
    let cast_instruction: fn(u8, u8) -> OpCode = match name_str.as_str() {
        "i" => |dst, src| OpCode::CastInt { dst, src },
        "f" => |dst, src| OpCode::CastFloat { dst, src },
        "s" => |dst, src| OpCode::CastString { dst, src },
        "b" => |dst, src| OpCode::CastBool { dst, src },
        _ => return Ok(None),
    };
    let src = compile_expr(fc, args[0].expr(), ctx)?;
    let is_v_local = fc.local_regs.contains(&(src as usize));
    let dst = if !is_v_local { src } else { fc.push_reg()? };
    fc.emit(cast_instruction(dst, src), expr_span);
    Ok(Some(dst))
}

pub(crate) fn compile_special_method_call(
    fc: &mut FunctionCompiler,
    receiver: &HirExpr,
    method_name: &str,
    args: &[HirArgument],
    expr_span: &Span,
    wait_after: bool,
    ctx: &mut CompileContext,
) -> CompileResult<Option<u8>> {
    if let HirExprKind::Global(rid) | HirExprKind::UnresolvedName(rid) = &receiver.kind {
        let is_input = ctx.interner.lookup(*rid) == "input";
        if is_input {
            if method_name == "key" {
                let wait = wait_after || (if let Some(arg) = args.get(0) {
                    if let HirExprKind::Tag(t) = &arg.expr().kind {
                        ctx.interner.lookup(*t) == "wait"
                    } else { false }
                } else { false });
                let dst = fc.push_reg()?;
                if wait {
                    fc.emit(OpCode::InputKeyWait { dst }, expr_span);
                } else {
                    fc.emit(OpCode::InputKey { dst }, expr_span);
                }
                return Ok(Some(dst));
            }
            if method_name == "ready" {
                let dst = fc.push_reg()?;
                fc.emit(OpCode::InputReady { dst }, expr_span);
                return Ok(Some(dst));
            }
        }
        let is_terminal = ctx.interner.lookup(*rid) == "terminal";
        if is_terminal {
            match method_name {
                "write" => {
                    if let Some(arg) = args.first() {
                        let dst = fc.push_reg()?;
                        let src = compile_expr(fc, arg.expr(), ctx)?;
                        fc.emit(OpCode::TerminalWrite { dst, src }, expr_span);
                        fc.pop_reg();
                        return Ok(Some(dst));
                    }
                }
                "clear" => {
                    let dst = fc.push_reg()?;
                    fc.emit(OpCode::TerminalClear { dst }, expr_span);
                    return Ok(Some(dst));
                }
                "raw" => {
                    let dst = fc.push_reg()?;
                    fc.emit(OpCode::TerminalRaw { dst }, expr_span);
                    return Ok(Some(dst));
                }
                "normal" | "cooked" => {
                    let dst = fc.push_reg()?;
                    fc.emit(OpCode::TerminalNormal { dst }, expr_span);
                    return Ok(Some(dst));
                }
                "cursor" => {
                    if let Some(arg) = args.first() {
                        let val_str = match &arg.expr().kind {
                            HirExprKind::Tag(id) => ctx.interner.lookup(*id),
                            HirExprKind::StringLiteral(id) => ctx.interner.lookup(*id),
                            _ => "",
                        };
                        let on = val_str == "on";
                        let dst = fc.push_reg()?;
                        fc.emit(OpCode::TerminalCursor { dst, on }, expr_span);
                        return Ok(Some(dst));
                    }
                }
                "move" => {
                    if args.len() >= 2 {
                        let dst = fc.push_reg()?;
                        let x_src = compile_expr(fc, args[0].expr(), ctx)?;
                        let y_src = compile_expr(fc, args[1].expr(), ctx)?;
                        fc.emit(OpCode::TerminalMove { dst, x_src, y_src }, expr_span);
                        fc.pop_reg();
                        fc.pop_reg();
                        return Ok(Some(dst));
                    }
                }
                "exit" => {
                    let dst = fc.push_reg()?;
                    fc.emit(OpCode::TerminalExit { dst }, expr_span);
                    return Ok(Some(dst));
                }
                "run" => {
                    if let Some(arg) = args.first() {
                        let dst = fc.push_reg()?;
                        let cmd_src = compile_expr(fc, arg.expr(), ctx)?;
                        fc.emit(OpCode::TerminalRun { dst, cmd_src }, expr_span);
                        fc.pop_reg();
                        return Ok(Some(dst));
                    }
                }
                _ => {}
            }
        }
    }


    if method_name == "push" && args.len() == 1 {
        if let HirExprKind::MethodCall { receiver: get_recv, method: get_method, args: get_args, .. } = &receiver.kind {
            let is_get = ctx.interner.lookup(*get_method) == "get";
            if is_get && get_args.len() == 1 {
                let json_src = compile_expr(fc, get_recv, ctx)?;
                let path_src = compile_expr(fc, get_args[0].expr(), ctx)?;
                let val_src = compile_expr(fc, args[0].expr(), ctx)?;
                
                let dst = fc.push_reg()?;
                fc.emit(OpCode::JsonFastGetPush { json_src, path_src, val_src }, expr_span);
                fc.pop_reg();
                return Ok(Some(dst));
            }
        }
    }


    let mut is_date = false;
    let mut is_json = false;
    let mut is_env = false;
    let mut is_crypto = false;
    let mut is_net = false;
    let mut is_perf = false;

    if let HirExprKind::Global(rid) | HirExprKind::UnresolvedName(rid) = &receiver.kind {
        let rname = ctx.interner.lookup(*rid);
        is_date = rname == "date";
        is_json = rname == "json";
        is_env = rname == "env";
        is_crypto = rname == "crypto";
        is_net = rname == "net";
        is_perf = rname == "perf";
    }

    if is_net {
        if method_name == "serve" {
            let mut port_src = 255u8;
            let mut host_src = 255u8;
            let mut workers_src = 255u8;
            let mut max_body_src = 255u8;
            let mut routes_src = 255u8;
            for arg in args {
                let arg_name = match arg {
                    HirArgument::Named(id, _) => Some(ctx.interner.lookup(*id).to_string()),
                    HirArgument::Positional(_) => None,
                };
                match arg_name.as_deref() {
                    Some("port") => port_src = compile_expr(fc, arg.expr(), ctx)?,
                    Some("host") => host_src = compile_expr(fc, arg.expr(), ctx)?,
                    Some("workers") => workers_src = compile_expr(fc, arg.expr(), ctx)?,
                    Some("max_body") => max_body_src = compile_expr(fc, arg.expr(), ctx)?,
                    Some("routes") => routes_src = compile_expr(fc, arg.expr(), ctx)?,
                    _ => {}
                }
            }
            let p = if port_src == 255 {
                let i = ctx.add_constant(Value::from_i64(8080));
                let r = fc.push_reg()?;
                fc.emit(OpCode::LoadConst { dst: r, idx: i }, expr_span);
                r
            } else { port_src };
            let h = if host_src == 255 {
                let i = ctx.add_constant(Value::from_string(Arc::new(StringObj::new(b"0.0.0.0".to_vec()))));
                let r = fc.push_reg()?;
                fc.emit(OpCode::LoadConst { dst: r, idx: i }, expr_span);
                r
            } else { host_src };
            let w = if workers_src == 255 {
                let i = ctx.add_constant(Value::from_i64(4));
                let r = fc.push_reg()?;
                fc.emit(OpCode::LoadConst { dst: r, idx: i }, expr_span);
                r
            } else { workers_src };
            let mb = if max_body_src == 255 {
                let i = ctx.add_constant(Value::from_bool(false));
                let r = fc.push_reg()?;
                fc.emit(OpCode::LoadConst { dst: r, idx: i }, expr_span);
                r
            } else { max_body_src };
            let r = if routes_src == 255 {
                let i = ctx.add_constant(Value::from_bool(false));
                let reg = fc.push_reg()?;
                fc.emit(OpCode::LoadConst { dst: reg, idx: i }, expr_span);
                reg
            } else { routes_src };
            let hk = {
                let i = ctx.add_constant(Value::from_bool(false));
                let reg = fc.push_reg()?;
                fc.emit(OpCode::LoadConst { dst: reg, idx: i }, expr_span);
                reg
            };
            fc.emit(OpCode::HttpServe { func_idx: 0, port_src: p, host_src: h, workers_src: w, max_body_src: mb, routes_src: r, hooks_src: hk }, expr_span);
            return Ok(Some(p));
        }
        if method_name == "respond" && args.len() >= 2 {
            let status_src = compile_expr(fc, args[0].expr(), ctx)?;
            let body_src = compile_expr(fc, args[1].expr(), ctx)?;
            let headers_src = if let Some(arg) = args.get(2) {
                compile_expr(fc, arg.expr(), ctx)?
            } else {
                let f = ctx.add_constant(Value::from_bool(false));
                let r = fc.push_reg()?;
                fc.emit(OpCode::LoadConst { dst: r, idx: f }, expr_span);
                r
            };
            let dst = fc.push_reg()?;
            fc.emit(OpCode::HttpRespond { dst, status_src, body_src, headers_src }, expr_span);
            return Ok(Some(dst));
        }
    }

    if is_date && method_name == "now" {
        let dst = fc.push_reg()?;
        fc.emit(OpCode::DateNow { dst }, expr_span);
        return Ok(Some(dst));
    }

    if is_perf {
        let dst = fc.push_reg()?;
        match method_name {
            "focus" | "ms" => fc.emit(OpCode::PerfMs { dst }, expr_span),
            "us" => fc.emit(OpCode::PerfUs { dst }, expr_span),
            "ns" => fc.emit(OpCode::PerfNs { dst }, expr_span),
            _ => {}
        }
        return Ok(Some(dst));
    }

    if is_json && method_name == "parse" && !args.is_empty() {
        let src = compile_expr(fc, args[0].expr(), ctx)?;
        let dst = src;
        fc.emit(OpCode::JsonParse { dst, src }, expr_span);
        return Ok(Some(dst));
    }

    if is_env {
        let dst = fc.push_reg()?;
        if method_name == "get" {
            if let Some(arg_node) = args.first() {
                let src = compile_expr(fc, arg_node.expr(), ctx)?;
                fc.emit(OpCode::EnvGet { dst, src }, expr_span);
                fc.pop_reg();
            }
        } else if method_name == "args" {
            fc.emit(OpCode::EnvArgs { dst }, expr_span);
        }
        return Ok(Some(dst));
    }

    if is_crypto {
        let base = fc.register_at(fc.next_local)?;
        let mut arg_count = 0u8;
        for arg in args {
            let arg_reg = fc.register_at(usize::from(base) + usize::from(arg_count))?;
            fc.next_local = arg_reg as usize;
            let src = compile_expr(fc, arg.expr(), ctx)?;
            if src != arg_reg { fc.emit(OpCode::Move { dst: arg_reg, src }, expr_span); }
            arg_count += 1;
        }
        let dst = base;
        match method_name {
            "hash" => fc.emit(OpCode::CryptoHash { dst, pass_src: base, alg_src: fc.register_at(usize::from(base) + 1)? }, expr_span),
            "verify" => fc.emit(OpCode::CryptoVerify { dst, pass_src: base, hash_src: fc.register_at(usize::from(base) + 1)?, alg_src: fc.register_at(usize::from(base) + 2)? }, expr_span),
            "token"  => fc.emit(OpCode::CryptoToken { dst, len_src: base }, expr_span),
            _ => {}
        }
        return Ok(Some(dst));
    }


    if method_name == "where" {
        let base = fc.register_at(fc.next_local)?;
        let receiver_reg = compile_expr(fc, receiver, ctx)?;
        if receiver_reg != base {
            fc.emit(OpCode::Move { dst: base, src: receiver_reg }, expr_span);
        }
        fc.next_local = usize::from(base) + 1;
        fc.sync_max_locals()?;
        if let Some(dst) = compile_query_where_hir(fc, expr_span, base, args, ctx)? {
            return Ok(Some(dst));
        }
    }

    Ok(None)
}

pub(crate) fn compile_query_where_hir(
    fc: &mut FunctionCompiler,
    expr_span: &Span,
    base: u8,
    args: &[HirArgument],
    ctx: &mut CompileContext,
) -> CompileResult<Option<u8>> {
    if args.len() == 1 {
        let arg_expr = args[0].expr();
        if !matches!(arg_expr.kind, HirExprKind::Lambda { .. }) {
            let bindings = fc.query_bindings(ctx);
            let mut local_idx_to_name = std::collections::HashMap::new();
            HIR_CAPTURE_MAP.with(|c| {
                local_idx_to_name = c.borrow().clone();
            });
            
            let mut captures = Vec::new();
            collect_captures_hir(arg_expr, &bindings, &local_idx_to_name, &mut captures);

            let mut sub = fc.nested(Some(bindings));
            sub.is_table_lambda = true;
            
            for capture in &captures {
                sub.lookup_local(&capture.name);
            }
            sub.next_local = 1 + captures.len(); 
            sub.sync_max_locals()?;
            
            let res = compile_expr(&mut sub, arg_expr, ctx)?;
            sub.emit(OpCode::Return { src: res }, &arg_expr.span);
            
            let captures_to_pass = sub.captures.clone();
            
            let fid = ctx.functions.len();
            let mut chunk = Chunk::new(
                sub.bytecode,
                sub.spans,
                false,
                sub.max_locals_used.max(sub.next_local),
                "query_where".to_string(),
                1,
            );
            chunk.sql_predicate = crate::compiler::compile_query::hir_predicate(
                arg_expr, &captures_to_pass, &local_idx_to_name, ctx.interner,
            ).map(std::sync::Arc::new);
            ctx.functions.push(std::sync::Arc::new(chunk));
            
            let f_val = Value::from_function(fid as u32);
            let f_idx = ctx.add_constant(f_val);
            let f_reg = fc.push_reg()?;
            fc.emit(OpCode::LoadConst { dst: f_reg, idx: f_idx }, &arg_expr.span);
            
            let arg_count = fc.emit_query_captures(&captures_to_pass, ctx, &arg_expr.span, |compiler, name| {
                match captures.iter().find(|capture| capture.name == *name) {
                    Some(capture) => capture.source_in(compiler, 0),
                    None => compiler.lookup_local(name),
                }
            })?;
            
            let dst = base;
            fc.emit(
                OpCode::MethodCall {
                    dst,
                    kind: MethodKind::Where,
                    base,
                    arg_count,
                },
                expr_span,
            );
            fc.next_local = usize::from(base) + 1;
            fc.sync_max_locals()?;
            return Ok(Some(dst));
        }
    }
    Ok(None)
}
