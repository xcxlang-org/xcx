use cranelift::prelude::*;
use crate::jit::codegen_ctx::CodegenCtx;
use crate::jit::symbols::ImportedSymbols;

pub(super) fn op_input(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, ty: crate::vm::opcode::TypeTag) {
    let ty_val = ctx.b.ins().iconst(types::I8, ty as u8 as i64);
    ctx.mark_jit_ip();
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_input, &[ty_val, ctx.executor_ptr]);
    ctx.emit_halt_poll(symbols);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_input_key(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8) {
    ctx.mark_jit_ip();
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_input_key, &[ctx.executor_ptr]);
    ctx.emit_halt_poll(symbols);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_input_key_wait(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8) {
    ctx.mark_jit_ip();
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_input_wait_key, &[ctx.executor_ptr]);
    ctx.emit_halt_poll(symbols);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_input_ready(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8) {
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_input_ready, &[]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}
