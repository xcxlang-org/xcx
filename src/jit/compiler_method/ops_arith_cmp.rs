use cranelift::prelude::*;
use crate::vm::opcode::TypeTag;
use crate::jit::codegen_ctx::CodegenCtx;
use crate::jit::symbols::ImportedSymbols;
use crate::jit::emit_arith::*;

pub(super) fn op_add(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src1: u8, src2: u8) {
    let t1 = ctx.get_reg_type(src1 as usize);
    let t2 = ctx.get_reg_type(src2 as usize);
    if t1 == TypeTag::Int && t2 == TypeTag::Int {
        emit_add_int(ctx, symbols, dst, src1, src2);
    } else if t1 == TypeTag::Float && t2 == TypeTag::Float {
        emit_add_float(ctx, symbols, dst, src1, src2);
    } else {
        emit_add_poly(ctx, symbols, dst, src1, src2);
    }
}

pub(super) fn op_sub(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src1: u8, src2: u8) {
    let t1 = ctx.get_reg_type(src1 as usize);
    let t2 = ctx.get_reg_type(src2 as usize);
    if t1 == TypeTag::Int && t2 == TypeTag::Int {
        emit_sub_int(ctx, symbols, dst, src1, src2);
    } else if t1 == TypeTag::Float && t2 == TypeTag::Float {
        emit_sub_float(ctx, symbols, dst, src1, src2);
    } else {
        emit_sub_poly(ctx, symbols, dst, src1, src2);
    }
}

pub(super) fn op_mul(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src1: u8, src2: u8) {
    let t1 = ctx.get_reg_type(src1 as usize);
    let t2 = ctx.get_reg_type(src2 as usize);
    if t1 == TypeTag::Int && t2 == TypeTag::Int {
        emit_mul_int(ctx, symbols, dst, src1, src2);
    } else if t1 == TypeTag::Float && t2 == TypeTag::Float {
        emit_mul_float(ctx, symbols, dst, src1, src2);
    } else {
        emit_mul_poly(ctx, symbols, dst, src1, src2);
    }
}

pub(super) fn op_div(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src1: u8, src2: u8) {
    let t1 = ctx.get_reg_type(src1 as usize);
    let t2 = ctx.get_reg_type(src2 as usize);
    if t1 == TypeTag::Int && t2 == TypeTag::Int {
        emit_poly_div_mod_fast_path(ctx, symbols, dst, src1, src2, symbols.xcx_jit_div, false);
    } else if t1 == TypeTag::Float && t2 == TypeTag::Float {
        emit_div_float(ctx, symbols, dst, src1, src2);
    } else {
        emit_poly_div_mod_fast_path(ctx, symbols, dst, src1, src2, symbols.xcx_jit_div, false);
    }
}

pub(super) fn op_mod(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src1: u8, src2: u8) {
    let zero_test = if ctx.get_reg_type(src1 as usize) == TypeTag::Int
        && ctx.get_reg_type(src2 as usize) == TypeTag::Int
    {
        ctx.register_const[src2 as usize]
            .filter(|&divisor| divisor > 0 && (divisor & (divisor - 1)) == 0)
            .map(|divisor| (ctx.use_local(src1).0, divisor - 1))
    } else {
        None
    };
    emit_poly_div_mod_fast_path(ctx, symbols, dst, src1, src2, symbols.xcx_jit_mod, true);
    ctx.remainder_zero_tests[dst as usize] = zero_test;
}

pub(super) fn op_pow(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src1: u8, src2: u8) {
    emit_pow_poly(ctx, symbols, dst, src1, src2);
}

pub(super) fn op_unary_neg(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src: u8) {
    let t = ctx.get_reg_type(src as usize);
    if t == TypeTag::Int {
        emit_neg_int(ctx, symbols, dst, src);
    } else if t == TypeTag::Float {
        emit_neg_float(ctx, symbols, dst, src);
    } else {
        emit_neg_poly(ctx, symbols, dst, src);
    }
}

pub(super) fn op_equal(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src1: u8, src2: u8, cc_raw: u8) {
    let t1 = ctx.get_reg_type(src1 as usize);
    let t2 = ctx.get_reg_type(src2 as usize);
    if t1 == TypeTag::Int && t2 == TypeTag::Int {
        emit_cmp_int(ctx, symbols, dst, src1, src2, cc_raw);
    } else if t1 == TypeTag::Float && t2 == TypeTag::Float {
        emit_cmp_float(ctx, symbols, dst, src1, src2, cc_raw);
    } else {
        emit_cmp_poly(ctx, symbols, dst, src1, src2, cc_raw);
    }
}

pub(super) fn op_not_equal(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src1: u8, src2: u8, cc_raw: u8) {
    let t1 = ctx.get_reg_type(src1 as usize);
    let t2 = ctx.get_reg_type(src2 as usize);
    if t1 == TypeTag::Int && t2 == TypeTag::Int {
        emit_cmp_int(ctx, symbols, dst, src1, src2, cc_raw);
    } else if t1 == TypeTag::Float && t2 == TypeTag::Float {
        emit_cmp_float(ctx, symbols, dst, src1, src2, cc_raw);
    } else {
        emit_cmp_poly(ctx, symbols, dst, src1, src2, cc_raw);
    }
}

pub(super) fn op_greater(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src1: u8, src2: u8, cc_raw: u8) {
    let t1 = ctx.get_reg_type(src1 as usize);
    let t2 = ctx.get_reg_type(src2 as usize);
    if t1 == TypeTag::Int && t2 == TypeTag::Int {
        emit_cmp_int(ctx, symbols, dst, src1, src2, cc_raw);
    } else if t1 == TypeTag::Float && t2 == TypeTag::Float {
        emit_cmp_float(ctx, symbols, dst, src1, src2, cc_raw);
    } else {
        emit_cmp_poly(ctx, symbols, dst, src1, src2, cc_raw);
    }
}

pub(super) fn op_less(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src1: u8, src2: u8, cc_raw: u8) {
    let t1 = ctx.get_reg_type(src1 as usize);
    let t2 = ctx.get_reg_type(src2 as usize);
    if t1 == TypeTag::Int && t2 == TypeTag::Int {
        emit_cmp_int(ctx, symbols, dst, src1, src2, cc_raw);
    } else if t1 == TypeTag::Float && t2 == TypeTag::Float {
        emit_cmp_float(ctx, symbols, dst, src1, src2, cc_raw);
    } else {
        emit_cmp_poly(ctx, symbols, dst, src1, src2, cc_raw);
    }
}

pub(super) fn op_greater_equal(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src1: u8, src2: u8, cc_raw: u8) {
    let t1 = ctx.get_reg_type(src1 as usize);
    let t2 = ctx.get_reg_type(src2 as usize);
    if t1 == TypeTag::Int && t2 == TypeTag::Int {
        emit_cmp_int(ctx, symbols, dst, src1, src2, cc_raw);
    } else if t1 == TypeTag::Float && t2 == TypeTag::Float {
        emit_cmp_float(ctx, symbols, dst, src1, src2, cc_raw);
    } else {
        emit_cmp_poly(ctx, symbols, dst, src1, src2, cc_raw);
    }
}

pub(super) fn op_less_equal(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src1: u8, src2: u8, cc_raw: u8) {
    let t1 = ctx.get_reg_type(src1 as usize);
    let t2 = ctx.get_reg_type(src2 as usize);
    if t1 == TypeTag::Int && t2 == TypeTag::Int {
        emit_cmp_int(ctx, symbols, dst, src1, src2, cc_raw);
    } else if t1 == TypeTag::Float && t2 == TypeTag::Float {
        emit_cmp_float(ctx, symbols, dst, src1, src2, cc_raw);
    } else {
        emit_cmp_poly(ctx, symbols, dst, src1, src2, cc_raw);
    }
}

pub(super) fn op_int_concat(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src1: u8, src2: u8) {
    emit_int_concat(ctx, symbols, dst, src1, src2);
}

pub(super) fn op_cast_int(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src: u8) {
    emit_cast_to_int(ctx, symbols, dst, src);
}

pub(super) fn op_cast_float(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src: u8) {
    emit_cast_to_float(ctx, symbols, dst, src);
}

pub(super) fn op_cast_string(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src: u8) {
    let (v_bits, v_tag) = ctx.use_local(src);
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_cast_string, &[v_bits, v_tag]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_cast_bool(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src: u8) {
    let (sv_bits, sv_tag) = ctx.use_local(src);
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_cast_bool, &[sv_bits, sv_tag]);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_and(ctx: &mut CodegenCtx, dst: u8, src1: u8, src2: u8) {
    let (b1, _t1) = ctx.use_local(src1);
    let (b2, _t2) = ctx.use_local(src2);
    let res_bits = ctx.b.ins().band(b1, b2);
    let res_tag = ctx.b.ins().iconst(types::I64, 2); // TAG_BOOL
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_or(ctx: &mut CodegenCtx, dst: u8, src1: u8, src2: u8) {
    let (b1, _t1) = ctx.use_local(src1);
    let (b2, _t2) = ctx.use_local(src2);
    let res_bits = ctx.b.ins().bor(b1, b2);
    let res_tag = ctx.b.ins().iconst(types::I64, 2); // TAG_BOOL
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_not(ctx: &mut CodegenCtx, dst: u8, src: u8) {
    let (b, _t) = ctx.use_local(src);
    let res_bits = ctx.b.ins().bxor_imm(b, 1);
    let res_tag = ctx.b.ins().iconst(types::I64, 2); // TAG_BOOL
    ctx.def_local(dst, res_bits, res_tag);
}

pub(super) fn op_has(ctx: &mut CodegenCtx, symbols: &ImportedSymbols, dst: u8, src1: u8, src2: u8) {
    let (b1, t1) = ctx.use_local(src1);
    let (b2, t2) = ctx.use_local(src2);
    let call = ctx.b.ins().call(symbols.xcx_jit_has, &[b1, t1, b2, t2]);
    let res_i8 = ctx.b.inst_results(call)[0];
    let res_bits = ctx.b.ins().uextend(types::I64, res_i8);
    let res_tag = ctx.b.ins().iconst(types::I64, 2); // TAG_BOOL
    ctx.def_local(dst, res_bits, res_tag);
}
