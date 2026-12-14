use cranelift::prelude::*;
use crate::jit::codegen_ctx::CodegenCtx;
use crate::jit::symbols::ImportedSymbols;
use crate::jit::emit_control::*;
use crate::jit::emit_load_store::*;
use crate::jit::emit_object::*;

pub(super) fn op_json_parse(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src: u8) {
    let (sv_bits, sv_tag) = ctx.use_local(src);
    ctx.mark_jit_ip();
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_json_parse, &[sv_bits, sv_tag]);
    ctx.emit_halt_poll(symbols);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_json_fast_get_push(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, json_src: u8, path_src: u8, val_src: u8) {
    let (json_bits, json_tag) = ctx.use_local(json_src);
    let (path_bits, path_tag) = ctx.use_local(path_src);
    let (val_bits, val_tag) = ctx.use_local(val_src);
    ctx.mark_jit_ip();
    ctx.b.ins().call(symbols.xcx_jit_json_get_push, &[json_bits, json_tag, path_bits, path_tag, val_bits, val_tag, ctx.executor_ptr]);
    ctx.emit_halt_poll(symbols);
}

pub(super) fn op_json_bind(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, idx: u32, json_src: u8, path_src: u8) {
    emit_json_bind_global(ctx, symbols, idx, json_src, path_src);
}

pub(super) fn op_json_bind_local(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, json_src: u8, path_src: u8) {
    emit_json_bind_local(ctx, symbols, dst, json_src, path_src);
}

pub(super) fn op_json_inject(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, table_idx: u32, json_src: u8, mapping_src: u8) {
    let (j_bits, j_tag) = ctx.use_local(json_src);
    let (m_bits, m_tag) = ctx.use_local(mapping_src);
    let idx_val = ctx.b.ins().iconst(types::I32, table_idx as i64);
    ctx.mark_jit_ip();
    ctx.b.ins().call(symbols.xcx_jit_json_inject, &[ctx.executor_ptr, ctx.globals_ptr, idx_val, j_bits, j_tag, m_bits, m_tag]);
    ctx.emit_halt_poll(symbols);
}

pub(super) fn op_json_inject_local(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, table_reg: u8, json_src: u8, mapping_src: u8) {
    let (t_bits, t_tag) = ctx.use_local(table_reg);
    let (j_bits, j_tag) = ctx.use_local(json_src);
    let (m_bits, m_tag) = ctx.use_local(mapping_src);
    ctx.mark_jit_ip();
    ctx.b.ins().call(symbols.xcx_jit_json_inject_local, &[ctx.executor_ptr, t_bits, t_tag, j_bits, j_tag, m_bits, m_tag]);
    ctx.emit_halt_poll(symbols);
}

pub(super) fn op_database_init(
    ctx: &mut CodegenCtx,
    symbols: &ImportedSymbols,
    dst: u8,
    engine_src: u8,
    path_src: u8,
    tables_base_reg: u8,
    table_count: u32,
) {
    emit_database_init(ctx, symbols, dst, engine_src, path_src, tables_base_reg, table_count);
}

pub(super) fn op_http_call(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, method_idx: u32, url_src: u8, body_src: u8) {
    ctx.spill_all();
    let m_idx = ctx.b.ins().iconst(types::I64, method_idx as i64);
    let (u_bits, u_tag) = ctx.use_local(url_src);
    let (b_bits, b_tag) = ctx.use_local(body_src);

    ctx.mark_jit_ip();
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_net_call, &[
        m_idx, u_bits, u_tag, b_bits, b_tag, ctx.consts_ptr
    ]);
    ctx.emit_halt_poll(symbols);

    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_http_request(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, arg_src: u8) {
    ctx.spill_all();
    let (a_bits, a_tag) = ctx.use_local(arg_src);

    ctx.mark_jit_ip();
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_net_request, &[
        a_bits, a_tag
    ]);
    ctx.emit_halt_poll(symbols);

    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_http_serve(
    ctx: &mut CodegenCtx,
    symbols: &ImportedSymbols,
    func_idx: u32,
    port_src: u8,
    host_src: u8,
    workers_src: u8,
    max_body_src: u8,
    routes_src: u8,
    hooks_src: u8,
) {
    emit_http_serve(ctx, symbols, func_idx, port_src, host_src, workers_src, max_body_src, routes_src, hooks_src);
}

pub(super) fn op_http_respond(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, status_src: u8, body_src: u8, headers_src: u8) {
    emit_http_respond(ctx, symbols, dst, status_src, body_src, headers_src);
}
