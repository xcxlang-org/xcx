use crate::compiler::{CompileContext, CompileResult, FunctionCompiler};
use crate::error::Span;
use crate::frontend::ast::{Expr, mail::{env_argument, MailDeclaration, MessageField}};

pub fn compile(compiler: &mut FunctionCompiler, declaration: &MailDeclaration, span: &Span, context: &mut CompileContext) -> CompileResult<u8> {
    let fields = declaration.fields.iter().map(|field| {
        let kind = field.kind.expect("checked mail configuration field");
        let expression = if kind.credential() { env_argument(&field.value).expect("checked credential binding") } else { &field.value };
        (kind, expression)
    });
    crate::compiler::mail::compile_fields(compiler, declaration.identity, fields, span, context, FunctionCompiler::compile_expr)
}

pub fn compile_send(compiler: &mut FunctionCompiler, receiver: &Expr, fields: &[MessageField], span: &Span, context: &mut CompileContext) -> CompileResult<u8> {
    crate::compiler::mail::compile_send(compiler, receiver, fields.iter().map(|field| {
        (field.kind.expect("checked mail message field"), &field.value)
    }), span, context, FunctionCompiler::compile_expr)
}
