use cranelift::prelude::*;
use crate::vm::opcode::{OpCode, TypeTag};
use crate::vm::value::Value as VMValue;
use crate::jit::codegen_ctx::CodegenCtx;
use crate::jit::symbols::ImportedSymbols;
use crate::jit::analysis::getvar_inc_elidable;
use crate::jit::emit_load_store::*;
use crate::jit::emit_object::*;

pub(super) fn op_load_const(
    ctx: &mut CodegenCtx,
    symbols: &ImportedSymbols,
    dst: u8,
    idx: u32,
    constants: &[VMValue],
) {
    emit_load_const(ctx, symbols, dst, idx, constants);
    let val = constants[idx as usize];
    if val.is_int() {
        ctx.register_const[dst as usize] = Some(val.as_i64());
    } else {
        ctx.register_const[dst as usize] = None;
    }
}

pub(super) fn op_move(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src: u8) {
    emit_move(ctx, symbols, dst, src);
}

pub(super) fn op_get_var(
    ctx: &mut CodegenCtx,
    symbols: &ImportedSymbols,
    dst: u8,
    idx: u32,
    bytecode: &[OpCode],
    inferred_types: &[[TypeTag; 256]],
    ip: usize,
) {
    let elide = getvar_inc_elidable(bytecode, inferred_types, ip);
    emit_get_var(ctx, symbols, dst, idx, elide);
}

pub(super) fn op_set_var(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, idx: u32, src: u8) {
    emit_set_var(ctx, symbols, idx, src);
}

pub(super) fn op_str_append_var(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, var_idx: u32, src: u8) {
    ctx.flush_promotions_to_memory();
    let idx_val = ctx.b.ins().iconst(types::I32, var_idx as i64);
    let (s_bits, s_tag) = ctx.use_local(src);
    ctx.b.ins().call(symbols.xcx_jit_str_append_var, &[
        ctx.vm_ptr,
        idx_val,
        s_bits,
        s_tag,
    ]);
}

pub(super) fn op_str_append_local(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, local_idx: u8, src: u8) {
    ctx.spill_all();
    let idx_val = ctx.b.ins().iconst(types::I32, local_idx as i64);
    let (s_bits, s_tag) = ctx.use_local(src);
    ctx.b.ins().call(symbols.xcx_jit_str_append_local, &[
        ctx.locals_ptr,
        idx_val,
        s_bits,
        s_tag,
    ]);
    ctx.reload_local(local_idx);
}

pub(super) fn op_inc_local(ctx: &mut CodegenCtx, reg: u8) {
    emit_inc_local(ctx, reg);
}

pub(super) fn op_dec_local(ctx: &mut CodegenCtx, reg: u8) {
    emit_dec_local(ctx, reg);
}

pub(super) fn op_inc_var(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, idx: u32) {
    emit_inc_var(ctx, symbols, idx);
}

pub(super) fn op_dec_var(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, idx: u32) {
    emit_dec_var(ctx, symbols, idx);
}

pub(super) fn op_get_member(
    ctx: &mut CodegenCtx,
    symbols: &ImportedSymbols,
    dst: u8,
    container: u8,
    name_idx: u32,
    constants: &[VMValue],
) {
    emit_get_member(ctx, symbols, dst, container, name_idx, constants);
}

pub(super) fn op_set_member(
    ctx: &mut CodegenCtx,
    symbols: &ImportedSymbols,
    container: u8,
    name_idx: u32,
    src: u8,
    constants: &[VMValue],
) {
    emit_set_member(ctx, symbols, container, name_idx, src, constants);
}

pub(super) fn op_str_append_member(
    ctx: &mut CodegenCtx,
    symbols: &ImportedSymbols,
    container: u8,
    name_idx: u32,
    src: u8,
    constants: &[VMValue],
) {
    emit_str_append_member(ctx, symbols, container, name_idx, src, constants);
}

pub(super) fn op_str_append_element(
    ctx: &mut CodegenCtx,
    symbols: &ImportedSymbols,
    container: u8,
    index: u8,
    src: u8,
) {
    emit_str_append_element(ctx, symbols, container, index, src);
}
