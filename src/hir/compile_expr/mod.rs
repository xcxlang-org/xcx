use crate::compiler::{FunctionCompiler, CompileContext, CompileResult};
use crate::error::Span;
use crate::vm::opcode::OpCode;
use crate::hir::hir::{HirExpr, HirExprKind};

mod expr_binary;
mod expr_calls;
mod expr_literals;
mod expr_special;
mod helpers;
mod builtin_calls;
mod expr_mail;

use self::expr_binary::{expr_binary, expr_unary};
use self::expr_calls::{expr_function_call, expr_index, expr_member_access, expr_method_call};
use self::expr_literals::{
    expr_array_literal, expr_bool_literal, expr_date_from, expr_date_literal, expr_float_literal,
    expr_int_literal, expr_map_literal, expr_raw_block, expr_set_literal, expr_string_literal,
    expr_table_literal, expr_tag, expr_tuple,
};
use self::expr_special::{
    expr_as, expr_database_literal, expr_global, expr_lambda, expr_local, expr_module_call,
    expr_random_choice, expr_random_float, expr_random_int, expr_terminal_command, expr_yield,
};

pub(crate) use helpers::init_capture_map;
use helpers::{collect_captures_hir, HIR_CAPTURE_MAP};

pub fn compile_expr(compiler: &mut FunctionCompiler, expr: &HirExpr, ctx: &mut CompileContext) -> CompileResult<u8> {
    (match &expr.kind {
        HirExprKind::MailLiteral { identity, fields } => expr_mail::compile(compiler, *identity, fields, &expr.span, ctx),
        HirExprKind::MailSend { receiver, fields } => expr_mail::compile_send(compiler, receiver, fields, &expr.span, ctx),
        HirExprKind::IntLiteral(_) => expr_int_literal(compiler, expr, ctx),
        HirExprKind::FloatLiteral(_) => expr_float_literal(compiler, expr, ctx),
        HirExprKind::BoolLiteral(_) => expr_bool_literal(compiler, expr, ctx),
        HirExprKind::StringLiteral(_) => expr_string_literal(compiler, expr, ctx),
        HirExprKind::Local(_) => expr_local(compiler, expr, ctx),
        HirExprKind::Global(_) | HirExprKind::UnresolvedName(_) => expr_global(compiler, expr, ctx),
        HirExprKind::Binary { .. } => expr_binary(compiler, expr, ctx),
        HirExprKind::Unary { .. } => expr_unary(compiler, expr, ctx),
        HirExprKind::ArrayLiteral { .. } | HirExprKind::ArrayOrSetLiteral { .. } => expr_array_literal(compiler, expr, ctx),
        HirExprKind::SetLiteral { .. } => expr_set_literal(compiler, expr, ctx),
        HirExprKind::MethodCall { .. } => expr_method_call(compiler, expr, ctx),
        HirExprKind::FunctionCall { .. } => expr_function_call(compiler, expr, ctx),
        HirExprKind::InlineBlock { stmts, return_type } => {
            let dst = compiler.push_reg().map_err(|error| error.at(expr.span))?;
            let result = crate::compiler::compiler::InlineResult {
                register: dst,
                return_type: return_type.clone(),
            };
            crate::hir::compile_hir::compile_inline_block(compiler, stmts, Some(result), &expr.span, ctx)
                .map(|()| dst)
        }
        HirExprKind::Index { .. } => expr_index(compiler, expr, ctx),
        HirExprKind::MemberAccess { .. } => expr_member_access(compiler, expr, ctx),
        HirExprKind::MapLiteral { .. } => expr_map_literal(compiler, expr, ctx),
        HirExprKind::RandomInt { .. } => expr_random_int(compiler, expr, ctx),
        HirExprKind::RandomFloat { .. } => expr_random_float(compiler, expr, ctx),
        HirExprKind::RandomChoice { .. } => expr_random_choice(compiler, expr, ctx),
        HirExprKind::As { .. } => expr_as(compiler, expr, ctx),
        HirExprKind::ModuleCall { .. } => expr_module_call(compiler, expr, ctx),
        HirExprKind::TerminalCommand(..) => expr_terminal_command(compiler, expr, ctx),
        HirExprKind::Lambda { .. } => expr_lambda(compiler, expr, ctx),
        HirExprKind::Yield(_) => expr_yield(compiler, expr, ctx),
        HirExprKind::Tag(_) => expr_tag(compiler, expr, ctx),
        HirExprKind::HaltPayload => {
            compiler.push_reg().map(|dst| {
                compiler.emit(OpCode::LoadHaltPayload { dst }, &Span::default());
                dst
            })
        }
        HirExprKind::RawBlock(_) => expr_raw_block(compiler, expr, ctx),
        HirExprKind::TableLiteral { .. } => expr_table_literal(compiler, expr, ctx),
        HirExprKind::DatabaseLiteral(_) => expr_database_literal(compiler, expr, ctx),
        HirExprKind::DateLiteral { .. } => expr_date_literal(compiler, expr, ctx),
        HirExprKind::DateFrom { .. } => expr_date_from(compiler, expr, ctx),
        HirExprKind::Tuple(_) => expr_tuple(compiler, expr, ctx),
    }).map_err(|error| error.at(expr.span))
}
