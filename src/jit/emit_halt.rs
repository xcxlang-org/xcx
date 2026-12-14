use cranelift::prelude::InstBuilder;
use super::codegen_ctx::CodegenCtx;
use super::symbols::ImportedSymbols;

pub fn emit_halt_alert(
    ctx: &mut CodegenCtx,
    symbols: &ImportedSymbols,
    src: u8,
) {
    let (sv_bits, sv_tag) = ctx.use_local(src);
    ctx.b.ins().call(symbols.xcx_jit_halt_alert, &[sv_bits, sv_tag]);
}

pub fn emit_halt_error(
    ctx: &mut CodegenCtx,
    symbols: &ImportedSymbols,
    src: u8,
    terminated: &mut bool,
) {
    let (sv_bits, sv_tag) = ctx.use_local(src);
    ctx.b.ins().call(symbols.xcx_jit_halt_error, &[ctx.executor_ptr, sv_bits, sv_tag]);
    ctx.emit_halt_return(symbols);
    *terminated = true;
}

pub fn emit_halt_fatal(
    ctx: &mut CodegenCtx,
    symbols: &ImportedSymbols,
    src: u8,
    code_src: u8,
    terminated: &mut bool,
) {
    let (sv_bits, sv_tag) = ctx.use_local(src);
    let (cv_bits, _) = ctx.use_local(code_src);
    ctx.b.ins().call(symbols.xcx_jit_halt_fatal_store, &[ctx.executor_ptr, sv_bits, sv_tag, cv_bits]);
    ctx.emit_halt_return(symbols);
    *terminated = true;
}
