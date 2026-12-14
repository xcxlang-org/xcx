use crate::compiler::{CompileContext, CompileResult, FunctionCompiler};
use crate::error::Span;
use crate::hir::hir::HirExpr;
use crate::mail::contract::{MailFieldKind, MessageFieldKind};
use super::compile_expr;

pub(super) fn compile(compiler: &mut FunctionCompiler, identity: u32, values: &[(MailFieldKind, HirExpr)], span: &Span, context: &mut CompileContext) -> CompileResult<u8> {
    crate::compiler::mail::compile_fields(compiler, identity, values.iter().map(|(kind, expression)| (*kind, expression)), span, context, compile_expr)
}

pub(super) fn compile_send(compiler: &mut FunctionCompiler, receiver: &HirExpr, fields: &[(MessageFieldKind, HirExpr)], span: &Span, context: &mut CompileContext) -> CompileResult<u8> {
    crate::compiler::mail::compile_send(compiler, receiver, fields.iter().map(|(kind, value)| (*kind, value)), span, context, compile_expr)
}
