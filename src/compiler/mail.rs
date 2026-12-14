use crate::error::Span;
use crate::mail::contract::{MailFieldKind, MessageFieldKind, MAIL_FIELD_COUNT, MESSAGE_FIELD_COUNT};
use crate::vm::opcode::OpCode;
use super::{CompileContext, CompileResult, FunctionCompiler};

pub(crate) fn compile_fields<'a, T: 'a>(
    compiler: &mut FunctionCompiler,
    identity: u32,
    fields: impl IntoIterator<Item = (MailFieldKind, &'a T)>,
    span: &Span,
    context: &mut CompileContext,
    mut expression: impl FnMut(&mut FunctionCompiler, &'a T, &mut CompileContext) -> CompileResult<u8>,
) -> CompileResult<u8> {
    let window = compiler.reserve_registers(MAIL_FIELD_COUNT)?;
    let mut mask = 0;
    for (kind, value) in fields {
        mask |= kind.mask();
        let source = expression(compiler, value, context)?;
        let target = window.register(kind as usize)?;
        if source != target { compiler.emit(OpCode::Move { dst: target, src: source }, span); }
        compiler.next_local = window.end();
    }
    let base = window.base();
    compiler.emit(OpCode::MailInit { dst: base, base, fields: mask, declaration: identity }, span);
    compiler.next_local = usize::from(base) + 1;
    Ok(base)
}

pub(crate) fn compile_send<'a, T: 'a>(
    compiler: &mut FunctionCompiler,
    receiver: &'a T,
    fields: impl IntoIterator<Item = (MessageFieldKind, &'a T)>,
    span: &Span,
    context: &mut CompileContext,
    mut expression: impl FnMut(&mut FunctionCompiler, &'a T, &mut CompileContext) -> CompileResult<u8>,
) -> CompileResult<u8> {
    let dst = compiler.push_reg()?;
    let source = expression(compiler, receiver, context)?;
    if source != dst { compiler.emit(OpCode::Move { dst, src: source }, span); }
    compiler.next_local = usize::from(dst) + 1;
    let window = compiler.reserve_registers(MESSAGE_FIELD_COUNT)?;
    let mut mask = 0;
    for (kind, value) in fields {
        mask |= kind.mask();
        let source = expression(compiler, value, context)?;
        let target = window.register(kind as usize)?;
        if source != target { compiler.emit(OpCode::Move { dst: target, src: source }, span); }
        compiler.next_local = window.end();
    }
    compiler.emit(OpCode::MailSend { dst, receiver: dst, base: window.base(), fields: mask }, span);
    compiler.next_local = usize::from(dst) + 1;
    Ok(dst)
}
