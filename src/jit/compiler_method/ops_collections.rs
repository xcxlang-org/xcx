use cranelift::prelude::*;
use crate::vm::opcode::TypeTag;
use crate::vm::value::TAG_BOOL;
use crate::jit::codegen_ctx::CodegenCtx;
use crate::jit::symbols::ImportedSymbols;
use crate::jit::emit_load_store::*;

pub(super) fn op_get_index(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, container: u8, index: u8) {
    let (cv_bits, cv_tag) = ctx.use_local(container);
    let (iv_bits, _iv_tag) = ctx.use_local(index);
    let container_ty = ctx.get_reg_type(container as usize);
    if container_ty == TypeTag::BoolArray {
        let elements_ptr = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), cv_bits, 16);
        let len = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), cv_bits, 24);
        let is_in_bounds = ctx.b.ins().icmp(IntCC::UnsignedLessThan, iv_bits, len);

        let fast_blk = ctx.create_block();
        let slow_blk = ctx.create_block();
        let join_blk = ctx.create_block();
        let res_val = ctx.b.declare_var(types::I64);

        ctx.b.ins().brif(is_in_bounds, fast_blk, &[], slow_blk, &[]);

        ctx.b.switch_to_block(fast_blk);
        let elem_addr = ctx.b.ins().iadd(elements_ptr, iv_bits);
        let raw_val_i8 = ctx.b.ins().load(types::I8, cranelift_codegen::ir::MemFlags::trusted(), elem_addr, 0);
        let raw_val = ctx.b.ins().uextend(types::I64, raw_val_i8);
        let val_bool = ctx.b.ins().band_imm(raw_val, 1);
        ctx.b.def_var(res_val, val_bool);
        ctx.b.ins().jump(join_blk, &[]);

        ctx.b.switch_to_block(slow_blk);
        ctx.mark_jit_ip();
        let call = ctx.b.ins().call(symbols.xcx_jit_array_get_bool, &[cv_bits, cv_tag, iv_bits]);
        ctx.emit_halt_poll(symbols);
        let r_bits = ctx.b.inst_results(call)[0];
        ctx.b.def_var(res_val, r_bits);
        ctx.b.ins().jump(join_blk, &[]);

        ctx.b.switch_to_block(join_blk);
        ctx.clear_block_state(false);
        let final_bits = ctx.b.use_var(res_val);
        ctx.release_local(symbols, dst);
        let bool_tag = ctx.b.ins().iconst(types::I64, TAG_BOOL as i64);
        ctx.def_local(dst, final_bits, bool_tag);
    } else if container_ty == TypeTag::Table {
        ctx.mark_jit_ip();
        let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_table_get_row, &[cv_bits, cv_tag, iv_bits]);
        ctx.emit_halt_poll(symbols);
        ctx.release_local(symbols, dst);
        ctx.def_local(dst, res_bits, res_tag);
    } else {
        ctx.mark_jit_ip();
        let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_array_get, &[cv_bits, cv_tag, iv_bits]);
        ctx.emit_halt_poll(symbols);
        ctx.release_local(symbols, dst);
        ctx.def_local(dst, res_bits, res_tag);
    }
}

pub(super) fn op_set_index(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, container: u8, index: u8, src: u8) {
    let (cv_bits, cv_tag) = ctx.use_local(container);
    let (iv_bits, _iv_tag) = ctx.use_local(index);
    let (sv_bits, sv_tag) = ctx.use_local(src);
    if ctx.get_reg_type(container as usize) == TypeTag::BoolArray {
        let unpacked_bool = if ctx.get_reg_type(src as usize) == TypeTag::Bool {
            sv_bits
        } else {
            crate::jit::nan_ops::unpack_bool(ctx.b, sv_bits)
        };

        let elements_ptr = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), cv_bits, 16);
        let len = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), cv_bits, 24);
        let is_in_bounds = ctx.b.ins().icmp(IntCC::UnsignedLessThan, iv_bits, len);

        let fast_blk = ctx.create_block();
        let slow_blk = ctx.create_block();
        let join_blk = ctx.create_block();

        ctx.b.ins().brif(is_in_bounds, fast_blk, &[], slow_blk, &[]);

        ctx.b.switch_to_block(fast_blk);
        let elem_addr = ctx.b.ins().iadd(elements_ptr, iv_bits);
        let val_norm = ctx.b.ins().band_imm(unpacked_bool, 1);
        let val_bool_i8 = ctx.b.ins().ireduce(types::I8, val_norm);
        ctx.b.ins().store(cranelift_codegen::ir::MemFlags::trusted(), val_bool_i8, elem_addr, 0);
        ctx.b.ins().jump(join_blk, &[]);

        ctx.b.switch_to_block(slow_blk);
        let sv_bits_i8 = ctx.b.ins().ireduce(types::I8, unpacked_bool);
        ctx.mark_jit_ip();
        ctx.b.ins().call(symbols.xcx_jit_array_set_bool, &[cv_bits, cv_tag, iv_bits, sv_bits_i8]);
        ctx.emit_halt_poll(symbols);
        ctx.b.ins().jump(join_blk, &[]);

        ctx.b.switch_to_block(join_blk);
        ctx.clear_block_state(false);
    } else {
        ctx.mark_jit_ip();
        ctx.b.ins().call(symbols.xcx_jit_array_update, &[cv_bits, cv_tag, iv_bits, sv_bits, sv_tag]);
        ctx.emit_halt_poll(symbols);
    }
}

pub(super) fn op_array_init(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, base: u8, count: u32) {
    ctx.spill_all();
    let offset = (base as i64) * 16;
    let elem_ptr = ctx.b.ins().iadd_imm(ctx.locals_ptr, offset);
    let count_val = ctx.b.ins().iconst(types::I32, count as i64);
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_array_init, &[ctx.executor_ptr, elem_ptr, count_val]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_bool_array_init(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8) {
    ctx.flush_promotions_to_memory();
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_bool_array_init, &[ctx.executor_ptr]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_fiber_create(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, func_idx: u32, base: u8, arg_count: u8) {
    ctx.spill_all();
    let func_idx_val = ctx.b.ins().iconst(types::I64, func_idx as i64);
    let base_val = ctx.b.ins().iconst(types::I8, base as i64);
    let arg_count_val = ctx.b.ins().iconst(types::I8, arg_count as i64);

    let out_slot = ctx.b.create_sized_stack_slot(cranelift_codegen::ir::StackSlotData::new(
        cranelift_codegen::ir::StackSlotKind::ExplicitSlot,
        16,
        4,
    ));
    let out_ptr = ctx.b.ins().stack_addr(types::I64, out_slot, 0);

    ctx.b.ins().call(symbols.xcx_jit_fiber_create, &[
        out_ptr,
        func_idx_val,
        base_val,
        arg_count_val,
        ctx.executor_ptr,
        ctx.locals_ptr,
    ]);

    let res_bits = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), out_ptr, 0);
    let res_tag  = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), out_ptr, 8);

    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_set_init(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, base: u8, count: u32) {
    ctx.spill_all();
    let offset = (base as i64) * 16;
    let elem_ptr = ctx.b.ins().iadd_imm(ctx.locals_ptr, offset);
    let count_val = ctx.b.ins().iconst(types::I32, count as i64);
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_set_init, &[ctx.executor_ptr, elem_ptr, count_val]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_set_union(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src1: u8, src2: u8) {
    let (s1_bits, s1_tag) = ctx.use_local(src1);
    let (s2_bits, s2_tag) = ctx.use_local(src2);
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_set_union, &[s1_bits, s1_tag, s2_bits, s2_tag]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_set_intersection(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src1: u8, src2: u8) {
    let (s1_bits, s1_tag) = ctx.use_local(src1);
    let (s2_bits, s2_tag) = ctx.use_local(src2);
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_set_intersection, &[s1_bits, s1_tag, s2_bits, s2_tag]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_set_difference(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src1: u8, src2: u8) {
    let (s1_bits, s1_tag) = ctx.use_local(src1);
    let (s2_bits, s2_tag) = ctx.use_local(src2);
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_set_difference, &[s1_bits, s1_tag, s2_bits, s2_tag]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_set_sym_difference(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src1: u8, src2: u8) {
    let (s1_bits, s1_tag) = ctx.use_local(src1);
    let (s2_bits, s2_tag) = ctx.use_local(src2);
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_set_sym_difference, &[s1_bits, s1_tag, s2_bits, s2_tag]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_map_init(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, base: u8, count: u32) {
    ctx.spill_all();
    let offset = (base as i64) * 16;
    let elem_ptr = ctx.b.ins().iadd_imm(ctx.locals_ptr, offset);
    let count_val = ctx.b.ins().iconst(types::I32, count as i64);
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_map_init, &[ctx.executor_ptr, elem_ptr, count_val]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_table_init(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, skeleton_idx: u32, base: u8, row_count: u32, col_count: u32) {
    ctx.spill_all();
    let skel_val = ctx.b.ins().iconst(types::I32, skeleton_idx as i64);
    let base_val = ctx.b.ins().iconst(types::I32, base as i64);
    let rows_val = ctx.b.ins().iconst(types::I32, row_count as i64);
    let cols_val = ctx.b.ins().iconst(types::I32, col_count as i64);
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_table_init, &[
        skel_val, base_val, rows_val, cols_val, ctx.locals_ptr, ctx.consts_ptr
    ]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_set_range(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, start: u8, end: u8, step: u8, has_step: u8) {
    let (start_bits, start_tag) = ctx.use_local(start);
    let (end_bits, end_tag) = ctx.use_local(end);
    let (step_bits, step_tag) = ctx.use_local(step);
    let (hs_bits, _hs_tag) = ctx.use_local(has_step);
    let hs = ctx.b.ins().ireduce(types::I8, hs_bits);
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_set_range, &[start_bits, start_tag, end_bits, end_tag, step_bits, step_tag, hs]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_table_push_row(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, tbl_reg: u8, row_reg: u8) {
    emit_table_push_row(ctx, symbols, tbl_reg, row_reg);
}

pub(super) fn op_table_begin(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, skeleton_idx: u32) {
    let skel_val = ctx.b.ins().iconst(types::I32, skeleton_idx as i64);
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_table_begin, &[skel_val, ctx.consts_ptr]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_table_init_row(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, tbl_dst: u8, base: u8) {
    ctx.spill_all();
    let dst_val = ctx.b.ins().iconst(types::I8, tbl_dst as i64);
    let base_val = ctx.b.ins().iconst(types::I8, base as i64);
    ctx.b.ins().call(symbols.xcx_jit_table_init_row, &[ctx.locals_ptr, dst_val, base_val]);
}

pub(super) fn op_row_get(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, row_reg: u8, col_idx: u16) {
    emit_row_get(ctx, symbols, dst, row_reg, col_idx);
}
