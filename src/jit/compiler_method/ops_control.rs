use std::collections::HashMap;

use cranelift::prelude::*;
use crate::vm::value::Value as VMValue;
use crate::vm::opcode::MethodKind;
use crate::jit::codegen_ctx::CodegenCtx;
use crate::jit::symbols::ImportedSymbols;
use crate::jit::emit_control::*;
use crate::jit::emit_load_store::*;
use crate::jit::emit_call::*;
use crate::jit::emit_halt::*;
use crate::jit::emit_method_call::{emit_method_call, emit_method_call_custom, emit_method_call_named};

pub(super) fn op_jump(ctx: &mut CodegenCtx, blocks: &HashMap<usize, Block>, target: u32, terminated: &mut bool) {
    emit_jump(ctx, blocks, target, terminated);
}

pub(super) fn op_jump_if(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, blocks: &HashMap<usize, Block>, src: u8, target: u32, if_true: bool) {
    emit_jump_if(ctx, symbols, blocks, src, target, if_true);
}

pub(super) fn op_call(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, func_idx: u32, base: u8, arg_count: u8) {
    emit_call(ctx, symbols, dst, func_idx, base, arg_count);
}

pub(super) fn op_return(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, src: Option<u8>, terminated: &mut bool) {
    emit_return(ctx, symbols, src, terminated);
}

pub(super) fn op_yield(ctx: &mut CodegenCtx, src: u8) {
    let _ = ctx.use_local(src);
}

pub(super) fn op_yield_with_target(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src: u8) {
    emit_move(ctx, symbols, dst, src);
}

pub(super) fn op_yield_void(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, next_ip: usize, terminated: &mut bool) {
    emit_method_yield_void(ctx, symbols, next_ip, terminated);
}

pub(super) fn op_wait(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, src: u8) {
    let (v_bits, _v_tag) = ctx.use_local(src);
    let ms = ctx.b.ins().band_imm(v_bits, 0x0000_FFFF_FFFF_FFFF_i64);
    ctx.b.ins().call(symbols.xcx_jit_wait, &[ms]);
}

pub(super) fn op_method_call(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, kind: MethodKind, base: u8, arg_count: u8) {
    emit_method_call(ctx, symbols, dst, kind, base, arg_count);
}

pub(super) fn op_method_call_named(
    ctx: &mut CodegenCtx,
    symbols: &ImportedSymbols,
    dst: u8,
    kind: MethodKind,
    base: u8,
    arg_count: u8,
    names_idx: u32,
    constants: &[VMValue],
) {
    emit_method_call_named(ctx, symbols, dst, kind, base, arg_count, names_idx, constants);
}

pub(super) fn op_method_call_custom(
    ctx: &mut CodegenCtx,
    symbols: &ImportedSymbols,
    dst: u8,
    method_name_idx: u32,
    base: u8,
    arg_count: u8,
    constants: &[VMValue],
) {
    emit_method_call_custom(ctx, symbols, dst, method_name_idx, base, arg_count, constants);
}

pub(super) fn op_halt_alert(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, src: u8) {
    emit_halt_alert(ctx, symbols, src);
}

pub(super) fn op_halt_error(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, src: u8, terminated: &mut bool) {
    emit_halt_error(ctx, symbols, src, terminated);
}

pub(super) fn op_halt_fatal(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, src: u8, code: u8, terminated: &mut bool) {
    emit_halt_fatal(ctx, symbols, src, code, terminated);
}

pub(super) fn op_load_halt_payload(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8) {
    ctx.spill_all();
    let slot = ctx.b.create_sized_stack_slot(cranelift_codegen::ir::StackSlotData::new(
        cranelift_codegen::ir::StackSlotKind::ExplicitSlot,
        16,
        8,
    ));
    let out_ptr = ctx.b.ins().stack_addr(cranelift::prelude::types::I64, slot, 0);
    ctx.b.ins().call(symbols.xcx_jit_load_halt_payload, &[ctx.executor_ptr, out_ptr]);
    let bits = ctx.b.ins().load(cranelift::prelude::types::I64, cranelift_codegen::ir::MemFlags::trusted(), out_ptr, 0);
    let tag = ctx.b.ins().load(cranelift::prelude::types::I64, cranelift_codegen::ir::MemFlags::trusted(), out_ptr, 8);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, bits, tag);
}

pub(super) fn op_halt_recover(ctx: &mut CodegenCtx, symbols: &ImportedSymbols) {
    ctx.b.ins().call(symbols.xcx_jit_halt_recover, &[ctx.executor_ptr]);
}

pub(super) fn op_halt_terminate(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, terminated: &mut bool) {
    ctx.b.ins().call(symbols.xcx_jit_halt_terminate, &[ctx.executor_ptr]);
    *terminated = true;
}

pub(super) fn op_loop_next(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, blocks: &HashMap<usize, Block>, reg: u8, limit_reg: u8, target: u32) {
    emit_loop_next(ctx, symbols, blocks, reg, limit_reg, target);
}

pub(super) fn op_loop_prev(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, blocks: &HashMap<usize, Block>, reg: u8, limit_reg: u8, target: u32) {
    emit_loop_prev(ctx, symbols, blocks, reg, limit_reg, target);
}

pub(super) fn op_inc_local_loop_next(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, blocks: &HashMap<usize, Block>, inc_reg: u8, reg: u8, limit_reg: u8, target: u32) {
    emit_inc_local_loop_next_opcode(ctx, symbols, blocks, inc_reg, reg, limit_reg, target);
}

pub(super) fn op_dec_local_loop_prev(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, blocks: &HashMap<usize, Block>, dec_reg: u8, reg: u8, limit_reg: u8, target: u32) {
    emit_dec_local_loop_prev_opcode(ctx, symbols, blocks, dec_reg, reg, limit_reg, target);
}

pub(super) fn op_inc_var_loop_next(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, blocks: &HashMap<usize, Block>, g_idx: u32, reg: u8, limit_reg: u8, target: u32) {
    emit_inc_var_loop_next_opcode(ctx, symbols, blocks, g_idx, reg, limit_reg, target);
}

pub(super) fn op_dec_var_loop_prev(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, blocks: &HashMap<usize, Block>, g_idx: u32, reg: u8, limit_reg: u8, target: u32) {
    emit_dec_var_loop_prev_opcode(ctx, symbols, blocks, g_idx, reg, limit_reg, target);
}

pub(super) fn op_array_loop_next(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, blocks: &HashMap<usize, Block>, idx_reg: u8, size_reg: u8, target: u32) {
    emit_array_loop_next_opcode(ctx, symbols, blocks, idx_reg, size_reg, target);
}

pub(super) fn op_table_iter(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, blocks: &HashMap<usize, Block>, tbl_reg: u8, idx_reg: u8, row_reg: u8, limit_reg: u8, target: u32) {
    emit_table_iter_opcode(ctx, symbols, blocks, tbl_reg, idx_reg, row_reg, limit_reg, target);
}
