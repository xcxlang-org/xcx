use crate::error::Span;
use crate::vm::opcode::OpCode;
use crate::compiler::{FunctionCompiler, CompileContext, CompileError, CompileResult};
use crate::hir::hir::{HirExpr, HirStmt, HirStmtKind, HirLocalDef};
use crate::sema::types::Type;
use super::super::compile_expr::compile_expr;

pub(super) fn stmt_database_decl(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::DatabaseDecl { name, fields } = &stmt.kind else { unreachable!() };
    let previous = compiler.scopes[0].get(name).copied();
    let source = crate::compiler::compile_decl::compile_database_fields(
        compiler, fields.iter().map(|(name, value)| (*name, value.as_ref())), ctx, &stmt.span, compile_expr,
    )?;
    let dst = if let Some(previous) = previous {
        let dst = compiler.register_at(previous)?;
        compiler.emit(OpCode::Move { dst, src: source }, &stmt.span);
        compiler.pop_reg();
        dst
    } else {
        compiler.scopes[0].insert(*name, source as usize);
        source
    };
    if compiler.is_main {
        if let Some(&idx) = ctx.globals.get(name) {
            compiler.emit(OpCode::SetVar { idx: idx as u32, src: dst }, &stmt.span);
        }
    }
    Ok(())
}

pub(super) fn stmt_net_request_stmt(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::NetRequestStmt { method, url, headers, body, timeout, binary, target } = &stmt.kind else { unreachable!() };
    let mut elements = Vec::new();
    elements.push((
        crate::hir::hir::HirExpr {
            kind: crate::hir::hir::HirExprKind::StringLiteral(ctx.interner.intern("method")),
            span: Span::default(),
            ty: Type::String,
        },
        *method.clone()
    ));
    elements.push((
        crate::hir::hir::HirExpr {
            kind: crate::hir::hir::HirExprKind::StringLiteral(ctx.interner.intern("url")),
            span: Span::default(),
            ty: Type::String,
        },
        *url.clone()
    ));
    if let Some(h) = headers {
        elements.push((
            crate::hir::hir::HirExpr {
                kind: crate::hir::hir::HirExprKind::StringLiteral(ctx.interner.intern("headers")),
                span: Span::default(),
                ty: Type::Json,
            },
            *h.clone()
        ));
    }
    if let Some(b) = body {
        elements.push((
            crate::hir::hir::HirExpr {
                kind: crate::hir::hir::HirExprKind::StringLiteral(ctx.interner.intern("body")),
                span: Span::default(),
                ty: Type::Json,
            },
            *b.clone()
        ));
    }
    if let Some(t) = timeout {
        elements.push((
            crate::hir::hir::HirExpr {
                kind: crate::hir::hir::HirExprKind::StringLiteral(ctx.interner.intern("timeout")),
                span: Span::default(),
                ty: Type::Int,
            },
            *t.clone()
        ));
    }
    append_binary_response_option(ctx, &mut elements, binary.as_deref());
    let map_expr = crate::hir::hir::HirExpr {
        kind: crate::hir::hir::HirExprKind::MapLiteral {
            key_type: Box::new(Type::String),
            value_type: Box::new(Type::Json),
            elements,
        },
        span: Span::default(),
        ty: Type::Json,
    };
    let arg_src = compile_expr(compiler, &map_expr, ctx)?;
    let dst = compiler.hir_register(*target)?;
    compiler.emit(OpCode::HttpRequest { dst, arg_src }, &stmt.span);
    compiler.pop_reg();
    Ok(())
}

pub(super) fn stmt_net_request_stmt_global(
    compiler: &mut FunctionCompiler,
    stmt: &HirStmt,
    ctx: &mut CompileContext,
    _func_locals: &[HirLocalDef],
) -> CompileResult<()> {
    let HirStmtKind::NetRequestStmtGlobal { method, url, headers, body, timeout, binary, target } = &stmt.kind else { unreachable!() };
    let idx = ctx.globals.get(target).copied()
        .ok_or_else(|| CompileError::undefined_variable(ctx.interner.lookup(*target).to_string()).at(stmt.span))?;
    let mut elements = Vec::new();
    elements.push((
        crate::hir::hir::HirExpr {
            kind: crate::hir::hir::HirExprKind::StringLiteral(ctx.interner.intern("method")),
            span: Span::default(),
            ty: Type::String,
        },
        *method.clone()
    ));
    elements.push((
        crate::hir::hir::HirExpr {
            kind: crate::hir::hir::HirExprKind::StringLiteral(ctx.interner.intern("url")),
            span: Span::default(),
            ty: Type::String,
        },
        *url.clone()
    ));
    if let Some(h) = headers {
        elements.push((
            crate::hir::hir::HirExpr {
                kind: crate::hir::hir::HirExprKind::StringLiteral(ctx.interner.intern("headers")),
                span: Span::default(),
                ty: Type::Json,
            },
            *h.clone()
        ));
    }
    if let Some(b) = body {
        elements.push((
            crate::hir::hir::HirExpr {
                kind: crate::hir::hir::HirExprKind::StringLiteral(ctx.interner.intern("body")),
                span: Span::default(),
                ty: Type::Json,
            },
            *b.clone()
        ));
    }
    if let Some(t) = timeout {
        elements.push((
            crate::hir::hir::HirExpr {
                kind: crate::hir::hir::HirExprKind::StringLiteral(ctx.interner.intern("timeout")),
                span: Span::default(),
                ty: Type::Int,
            },
            *t.clone()
        ));
    }
    append_binary_response_option(ctx, &mut elements, binary.as_deref());
    let map_expr = crate::hir::hir::HirExpr {
        kind: crate::hir::hir::HirExprKind::MapLiteral {
            key_type: Box::new(Type::String),
            value_type: Box::new(Type::Json),
            elements,
        },
        span: Span::default(),
        ty: Type::Json,
    };
    let arg_src = compile_expr(compiler, &map_expr, ctx)?;
    let dst = compiler.push_reg()?;
    compiler.emit(OpCode::HttpRequest { dst, arg_src }, &stmt.span);
    compiler.emit(OpCode::SetVar { idx: idx as u32, src: dst }, &stmt.span);
    compiler.pop_reg();
    compiler.pop_reg();
    Ok(())
}

fn append_binary_response_option(
    ctx: &mut CompileContext,
    elements: &mut Vec<(HirExpr, HirExpr)>,
    binary: Option<&HirExpr>,
) {
    if let Some(binary) = binary {
        elements.push((HirExpr {
            kind: crate::hir::hir::HirExprKind::StringLiteral(ctx.interner.intern("binary")),
            span: binary.span.clone(),
            ty: Type::String,
        }, binary.clone()));
    }
}
