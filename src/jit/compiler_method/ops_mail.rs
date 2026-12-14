use cranelift::prelude::*;
use crate::jit::codegen_ctx::CodegenCtx;
use crate::jit::symbols::ImportedSymbols;
use crate::runtime::builtin::mail::TemplateOperation;

pub(super) fn op_mail_init(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, base: u8, fields: u16, declaration: u32) {
    ctx.spill_all();
    let values = ctx.b.ins().iadd_imm(ctx.locals_ptr, i64::from(base) * std::mem::size_of::<crate::vm::value::Value>() as i64);
    let fields = ctx.b.ins().iconst(types::I32, i64::from(fields));
    let declaration = ctx.b.ins().iconst(types::I32, i64::from(declaration));
    ctx.mark_jit_ip();
    let (bits, tag) = ctx.call_ffi_value(symbols.xcx_jit_mail_init, &[values, fields, declaration, ctx.executor_ptr]);
    ctx.emit_halt_poll(symbols);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, bits, tag);
}

pub(super) fn op_mail_template(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, source: u8, data: u8, operation: TemplateOperation) {
    let (source_bits, source_tag) = ctx.use_local(source);
    let (data_bits, data_tag) = ctx.use_local(data);
    let operation = ctx.b.ins().iconst(types::I64, operation as i64);
    ctx.mark_jit_ip();
    let (bits, tag) = ctx.call_ffi_value(symbols.xcx_jit_mail_template, &[source_bits, source_tag, data_bits, data_tag, operation, ctx.executor_ptr]);
    ctx.emit_halt_poll(symbols);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, bits, tag);
}

pub(super) fn op_mail_send(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, receiver: u8, base: u8, fields: u16) {
    ctx.spill_all();
    let stride = size_of::<crate::vm::value::Value>() as i64;
    let receiver = ctx.b.ins().iadd_imm(ctx.locals_ptr, i64::from(receiver) * stride);
    let values = ctx.b.ins().iadd_imm(ctx.locals_ptr, i64::from(base) * stride);
    let fields = ctx.b.ins().iconst(types::I32, i64::from(fields));
    ctx.mark_jit_ip();
    let (bits, tag) = ctx.call_ffi_value(symbols.xcx_jit_mail_send, &[receiver, values, fields, ctx.executor_ptr]);
    ctx.emit_halt_poll(symbols);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, bits, tag);
}
