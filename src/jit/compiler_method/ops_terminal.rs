use cranelift::prelude::*;
use crate::jit::codegen_ctx::CodegenCtx;
use crate::jit::symbols::ImportedSymbols;
use crate::jit::emit_object::*;

pub(super) fn op_print(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, src: u8) {
    let (v_bits, v_tag) = ctx.use_local(src);
    ctx.b.ins().call(symbols.xcx_jit_print, &[v_bits, v_tag]);
}

pub(super) fn op_date_now(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8) {
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_date_now, &[]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_date_from_string(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src: u8, fmt_src: u8, has_fmt: u8) {
    let (s_bits, s_tag) = ctx.use_local(src);
    let (f_bits, f_tag) = ctx.use_local(fmt_src);
    let (h_bits, _h_tag) = ctx.use_local(has_fmt);
    let has = ctx.b.ins().ireduce(types::I8, h_bits);
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_date_from_string, &[s_bits, s_tag, f_bits, f_tag, has]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_perf_ms(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8) {
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_perf_ms, &[ctx.vm_ptr]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_perf_us(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8) {
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_perf_us, &[ctx.vm_ptr]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_perf_ns(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8) {
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_perf_ns, &[ctx.vm_ptr]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_typeof(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src: u8) {
    let (sv_bits, sv_tag) = ctx.use_local(src);
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_typeof, &[sv_bits, sv_tag]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_store_read(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, base: u8) {
    emit_store_read(ctx, symbols, dst, base);
}

pub(super) fn op_store_write(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, base: u8) {
    emit_store_write(ctx, symbols, dst, base);
}

pub(super) fn op_store_append(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, base: u8) {
    emit_store_append(ctx, symbols, dst, base);
}

pub(super) fn op_store_exists(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, base: u8) {
    emit_store_exists(ctx, symbols, dst, base);
}

pub(super) fn op_store_delete(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, base: u8) {
    emit_store_delete(ctx, symbols, dst, base);
}

pub(super) fn op_store_list(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, base: u8) {
    emit_store_list(ctx, symbols, dst, base);
}

pub(super) fn op_store_is_dir(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, base: u8) {
    emit_store_is_dir(ctx, symbols, dst, base);
}

pub(super) fn op_store_size(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, base: u8) {
    emit_store_size(ctx, symbols, dst, base);
}

pub(super) fn op_store_mkdir(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, base: u8) {
    emit_store_mkdir(ctx, symbols, dst, base);
}

pub(super) fn op_store_glob(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, base: u8) {
    emit_store_glob(ctx, symbols, dst, base);
}

pub(super) fn op_store_zip(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, base: u8) {
    emit_store_zip(ctx, symbols, dst, base);
}

pub(super) fn op_store_zip_files(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, paths: u8, target: u8) {
    let (paths_bits, paths_tag) = ctx.use_local(paths);
    let (target_bits, target_tag) = ctx.use_local(target);
    ctx.mark_jit_ip();
    let (bits, tag) = ctx.call_ffi_value(symbols.xcx_jit_store_zip_files, &[paths_bits, paths_tag, target_bits, target_tag]);
    ctx.emit_halt_poll(symbols);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, bits, tag);
}

pub(super) fn op_store_unzip(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, base: u8) {
    emit_store_unzip(ctx, symbols, dst, base);
}

pub(super) fn op_env_get(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src: u8) {
    let (v_bits, v_tag) = ctx.use_local(src);
    ctx.mark_jit_ip();
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_env_get, &[v_bits, v_tag]);
    ctx.emit_halt_poll(symbols);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_env_args(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8) {
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_env_args, &[ctx.vm_ptr]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_crypto_hash(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, pass_src: u8, alg_src: u8) {
    let (p_bits, p_tag) = ctx.use_local(pass_src);
    let (a_bits, a_tag) = ctx.use_local(alg_src);
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_crypto_hash, &[p_bits, p_tag, a_bits, a_tag]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_crypto_verify(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, pass_src: u8, hash_src: u8, alg_src: u8) {
     let (p_bits, p_tag) = ctx.use_local(pass_src);
     let (h_bits, h_tag) = ctx.use_local(hash_src);
     let (a_bits, a_tag) = ctx.use_local(alg_src);
     let call = ctx.b.ins().call(symbols.xcx_jit_crypto_verify, &[p_bits, p_tag, h_bits, h_tag, a_bits, a_tag]);
     let res_i32 = ctx.b.inst_results(call)[0];
     let res_bits = ctx.b.ins().uextend(types::I64, res_i32);
     let res_tag = ctx.b.ins().iconst(types::I64, 2); // TAG_BOOL
     ctx.release_local(symbols, dst);
     ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_crypto_token(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, len_src: u8) {
    let (l_bits, l_tag) = ctx.use_local(len_src);
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_crypto_token, &[l_bits, l_tag]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_random_choice(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src: u8) {
    let (v_bits, v_tag) = ctx.use_local(src);
    ctx.mark_jit_ip();
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_random_choice, &[v_bits, v_tag]);
    ctx.emit_halt_poll(symbols);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_random_int(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, min: u8, max: u8, step: u8, has_step: u8) {
    let (min_bits, min_tag) = ctx.use_local(min);
    let (max_bits, max_tag) = ctx.use_local(max);
    let (step_bits, step_tag) = ctx.use_local(step);
    let (hs_bits, _hs_tag) = ctx.use_local(has_step);
    let hs = ctx.b.ins().ireduce(types::I8, hs_bits);
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_random_int, &[min_bits, min_tag, max_bits, max_tag, step_bits, step_tag, hs]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_random_float(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, min: u8, max: u8, step: u8, has_step: u8) {
    let (min_bits, min_tag) = ctx.use_local(min);
    let (max_bits, max_tag) = ctx.use_local(max);
    let (step_bits, step_tag) = ctx.use_local(step);
    let (hs_bits, _hs_tag) = ctx.use_local(has_step);
    let hs = ctx.b.ins().ireduce(types::I8, hs_bits);
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_random_float, &[min_bits, min_tag, max_bits, max_tag, step_bits, step_tag, hs]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_terminal_write(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src: u8) {
    let (v_bits, v_tag) = ctx.use_local(src);
    ctx.b.ins().call(symbols.xcx_jit_terminal_write, &[v_bits, v_tag]);
    let true_bits = ctx.b.ins().iconst(types::I64, 1);
    let true_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, true_bits, true_tag);
}

pub(super) fn op_terminal_clear(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8) {
    ctx.spill_all();
    ctx.b.ins().call(symbols.xcx_jit_terminal_clear, &[]);
    ctx.release_local(symbols, dst);
    let b_val = ctx.b.ins().iconst(types::I64, 1);
    let t_val = ctx.b.ins().iconst(types::I64, 2);
    ctx.def_local(dst, b_val, t_val);
}

pub(super) fn op_terminal_raw(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8) {
    ctx.spill_all();
    ctx.mark_jit_ip();
    ctx.b.ins().call(symbols.xcx_jit_terminal_raw, &[ctx.executor_ptr]);
    ctx.emit_halt_poll(symbols);
    ctx.release_local(symbols, dst);
    let b_val = ctx.b.ins().iconst(types::I64, 1);
    let t_val = ctx.b.ins().iconst(types::I64, 2);
    ctx.def_local(dst, b_val, t_val);
}

pub(super) fn op_terminal_normal(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8) {
    ctx.spill_all();
    ctx.mark_jit_ip();
    ctx.b.ins().call(symbols.xcx_jit_terminal_normal, &[ctx.executor_ptr]);
    ctx.emit_halt_poll(symbols);
    ctx.release_local(symbols, dst);
    let b_val = ctx.b.ins().iconst(types::I64, 1);
    let t_val = ctx.b.ins().iconst(types::I64, 2);
    ctx.def_local(dst, b_val, t_val);
}

pub(super) fn op_terminal_cursor(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, on: bool) {
    ctx.spill_all();
    let on_val = ctx.b.ins().iconst(types::I8, on as i64);
    ctx.b.ins().call(symbols.xcx_jit_terminal_cursor, &[on_val]);
    ctx.release_local(symbols, dst);
    let b_val = ctx.b.ins().iconst(types::I64, 1);
    let t_val = ctx.b.ins().iconst(types::I64, 2);
    ctx.def_local(dst, b_val, t_val);
}

pub(super) fn op_terminal_move(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, x_src: u8, y_src: u8) {
    ctx.spill_all();
    let (x_bits, x_tag) = ctx.use_local(x_src);
    let (y_bits, y_tag) = ctx.use_local(y_src);
    ctx.mark_jit_ip();
    ctx.b.ins().call(symbols.xcx_jit_terminal_move, &[ctx.executor_ptr, x_bits, x_tag, y_bits, y_tag]);
    ctx.emit_halt_poll(symbols);
    ctx.release_local(symbols, dst);
    let b_val = ctx.b.ins().iconst(types::I64, 1);
    let t_val = ctx.b.ins().iconst(types::I64, 2);
    ctx.def_local(dst, b_val, t_val);
}

pub(super) fn op_terminal_exit(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8) {
    ctx.spill_all();
    ctx.b.ins().call(symbols.xcx_jit_terminal_exit, &[]);
    ctx.release_local(symbols, dst);
    let b_val = ctx.b.ins().iconst(types::I64, 1);
    let t_val = ctx.b.ins().iconst(types::I64, 2);
    ctx.def_local(dst, b_val, t_val);
}

pub(super) fn op_terminal_run(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, cmd_src: u8) {
    ctx.spill_all();
    let (c_bits, c_tag) = ctx.use_local(cmd_src);
    let out_slot = ctx.b.create_sized_stack_slot(cranelift_codegen::ir::StackSlotData::new(
        cranelift_codegen::ir::StackSlotKind::ExplicitSlot,
        16,
        4,
    ));
    let out_ptr = ctx.b.ins().stack_addr(types::I64, out_slot, 0);

    ctx.b.ins().call(symbols.xcx_jit_terminal_run, &[
        out_ptr,
        c_bits,
        c_tag,
    ]);

    let res_bits = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), out_ptr, 0);
    let res_tag  = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), out_ptr, 8);

    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}
