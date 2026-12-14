use cranelift::prelude::*;
use super::codegen_ctx::CodegenCtx;
use super::symbols::ImportedSymbols;
use crate::vm::opcode::{MethodCallWindow, MethodKind};

fn emit_method_arguments(ctx: &mut CodegenCtx, base: u8, arg_count: u8) -> (Value, Value) {
    let window = MethodCallWindow::new(base, usize::from(arg_count)).expect("validated method argument window");
    let args = window.arguments();
    let ptr = if args.is_empty() {
        ctx.b.ins().iconst(types::I64, 0)
    } else {
        let offset = args.start * std::mem::size_of::<crate::vm::value::Value>();
        ctx.b.ins().iadd_imm(ctx.locals_ptr, offset as i64)
    };
    let count = ctx.b.ins().iconst(types::I8, args.len() as i64);
    (ptr, count)
}

pub fn emit_method_call(
    ctx: &mut CodegenCtx,
    symbols: &ImportedSymbols,
    dst: u8,
    kind: MethodKind,
    base: u8,
    arg_count: u8,
) {
    let (recv_bits, recv_tag) = ctx.use_local(base);

    match kind {
        MethodKind::Get if arg_count == 1 && (ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Array || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::BoolArray || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Json || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Map) => {
            let (idx_bits, idx_tag) = ctx.use_local(base + 1);
            let kind_ty = ctx.get_reg_type(base as usize);

            if kind_ty == crate::vm::opcode::TypeTag::Array {
                if ctx.get_reg_type(dst as usize) == crate::vm::opcode::TypeTag::Int {
                    let elements_ptr = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), recv_bits, 16);
                    let len = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), recv_bits, 24);
                    let is_in_bounds = ctx.b.ins().icmp(IntCC::UnsignedLessThan, idx_bits, len);

                    let fast_blk = ctx.create_block();
                    let slow_blk = ctx.create_block();
                    let join_blk = ctx.create_block();
                    let res_val = ctx.b.declare_var(types::I64);

                    ctx.b.ins().brif(is_in_bounds, fast_blk, &[], slow_blk, &[]);

                    ctx.b.switch_to_block(fast_blk);
                    let idx_offset = ctx.b.ins().imul_imm(idx_bits, 16);
                    let elem_addr = ctx.b.ins().iadd(elements_ptr, idx_offset);
                    let raw_val = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), elem_addr, 0);
                    ctx.b.def_var(res_val, raw_val);
                    ctx.b.ins().jump(join_blk, &[]);

                    ctx.b.switch_to_block(slow_blk);
                    ctx.mark_jit_ip();
                    let call = ctx.b.ins().call(symbols.xcx_jit_array_get_int, &[recv_bits, recv_tag, idx_bits]);
                    ctx.emit_halt_poll(symbols);
                    let r_bits = ctx.b.inst_results(call)[0];
                    ctx.b.def_var(res_val, r_bits);
                    ctx.b.ins().jump(join_blk, &[]);

                    ctx.b.switch_to_block(join_blk);
                    ctx.clear_block_state(false);
                    let final_bits = ctx.b.use_var(res_val);
                    let r_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_INT as i64);
                    ctx.release_local(symbols, dst);
                    ctx.def_local(dst, final_bits, r_tag);
                } else {
                    ctx.mark_jit_ip();
                    let (r_bits, r_tag) = ctx.call_ffi_value(symbols.xcx_jit_array_get, &[recv_bits, recv_tag, idx_bits]);
                    ctx.emit_halt_poll(symbols);
                    ctx.release_local(symbols, dst);
                    ctx.def_local(dst, r_bits, r_tag);
                }
            } else if kind_ty == crate::vm::opcode::TypeTag::BoolArray {
                let res_bits_var = ctx.b.declare_var(types::I64);
                let res_tag_var = ctx.b.declare_var(types::I64);

                let fast_blk = ctx.create_block();
                let slow_blk = ctx.create_block();
                let join_blk = ctx.create_block();

                let elements_ptr = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), recv_bits, 16);
                let len = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), recv_bits, 24);
                let is_in_bounds = ctx.b.ins().icmp(IntCC::UnsignedLessThan, idx_bits, len);
                ctx.b.ins().brif(is_in_bounds, fast_blk, &[], slow_blk, &[]);

                ctx.b.switch_to_block(fast_blk);
                let elem_addr = ctx.b.ins().iadd(elements_ptr, idx_bits);
                let raw_val_i8 = ctx.b.ins().load(types::I8, cranelift_codegen::ir::MemFlags::trusted(), elem_addr, 0);
                let raw_val = ctx.b.ins().uextend(types::I64, raw_val_i8);
                let val_bool = ctx.b.ins().band_imm(raw_val, 1);
                let bool_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
                ctx.b.def_var(res_bits_var, val_bool);
                ctx.b.def_var(res_tag_var, bool_tag);
                ctx.b.ins().jump(join_blk, &[]);

                ctx.b.switch_to_block(slow_blk);
                ctx.mark_jit_ip();
                let call = ctx.b.ins().call(symbols.xcx_jit_array_get_bool, &[recv_bits, recv_tag, idx_bits]);
                ctx.emit_halt_poll(symbols);
                let r_bits = ctx.b.inst_results(call)[0];
                let bool_tag_slow = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
                ctx.b.def_var(res_bits_var, r_bits);
                ctx.b.def_var(res_tag_var, bool_tag_slow);
                ctx.b.ins().jump(join_blk, &[]);

                ctx.b.switch_to_block(join_blk);
                ctx.clear_block_state(false);
                let final_bits = ctx.b.use_var(res_bits_var);
                let final_tag = ctx.b.use_var(res_tag_var);
                ctx.release_local(symbols, dst);
                ctx.def_local(dst, final_bits, final_tag);
            } else if kind_ty == crate::vm::opcode::TypeTag::Json {
                let (r_bits, r_tag) = ctx.call_ffi_value(symbols.xcx_jit_json_get, &[recv_bits, recv_tag, idx_bits, idx_tag]);
                ctx.release_local(symbols, dst);
                ctx.def_local(dst, r_bits, r_tag);
            } else if kind_ty == crate::vm::opcode::TypeTag::Map {
                ctx.mark_jit_ip();
                let (r_bits, r_tag) = ctx.call_ffi_value(symbols.xcx_jit_map_get, &[recv_bits, recv_tag, idx_bits, idx_tag]);
                ctx.emit_halt_poll(symbols);
                ctx.release_local(symbols, dst);
                ctx.def_local(dst, r_bits, r_tag);
            } else {

                let k_val = ctx.b.ins().iconst(types::I32, kind as i64);
                let k_i8  = ctx.b.ins().ireduce(types::I8, k_val);
                let args_ptr = ctx.b.ins().iadd_imm(ctx.locals_ptr, (base as i64 + 1) * 16);
                let a_cnt_i8 = ctx.b.ins().iconst(types::I8, 1);
                ctx.mark_jit_ip();
                let (r_bits, r_tag) = ctx.call_ffi_value(symbols.xcx_jit_method_dispatch, &[
                    recv_bits, recv_tag, k_i8, args_ptr, a_cnt_i8, ctx.executor_ptr
                ]);
                ctx.emit_halt_poll(symbols);
                ctx.release_local(symbols, dst);
                ctx.def_local(dst, r_bits, r_tag);
            }
            return;
        }
        MethodKind::Update | MethodKind::Set if arg_count == 2 && (ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Array || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::BoolArray || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Json || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Map) => {
            let (idx_bits, idx_tag) = ctx.use_local(base + 1);
            let val_reg = base + 2;
            let kind_ty = ctx.get_reg_type(base as usize);

            if kind_ty == crate::vm::opcode::TypeTag::Array {
                if ctx.get_reg_type(val_reg as usize) == crate::vm::opcode::TypeTag::Bool {
                    let (val_bits, _val_tag) = ctx.use_local(val_reg);
                    let elements_ptr = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), recv_bits, 16);
                    let len = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), recv_bits, 24);
                    let is_in_bounds = ctx.b.ins().icmp(IntCC::UnsignedLessThan, idx_bits, len);

                    let fast_blk = ctx.create_block();
                    let slow_blk = ctx.create_block();
                    let join_blk = ctx.create_block();

                    ctx.b.ins().brif(is_in_bounds, fast_blk, &[], slow_blk, &[]);

                    ctx.b.switch_to_block(fast_blk);
                    let idx_offset = ctx.b.ins().imul_imm(idx_bits, 16);
                    let elem_addr = ctx.b.ins().iadd(elements_ptr, idx_offset);
                    let val_norm = ctx.b.ins().band_imm(val_bits, 1);
                    let tag_val = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
                    ctx.b.ins().store(cranelift_codegen::ir::MemFlags::trusted(), val_norm, elem_addr, 0);
                    ctx.b.ins().store(cranelift_codegen::ir::MemFlags::trusted(), tag_val, elem_addr, 8);
                    ctx.b.ins().jump(join_blk, &[]);

                    ctx.b.switch_to_block(slow_blk);
                    let val_bool_i8 = ctx.b.ins().ireduce(types::I8, val_bits);
                    ctx.mark_jit_ip();
                    ctx.b.ins().call(symbols.xcx_jit_array_set_bool, &[recv_bits, recv_tag, idx_bits, val_bool_i8]);
                    ctx.emit_halt_poll(symbols);
                    ctx.b.ins().jump(join_blk, &[]);

                    ctx.b.switch_to_block(join_blk);
                    ctx.clear_block_state(false);
                } else if ctx.get_reg_type(val_reg as usize) == crate::vm::opcode::TypeTag::Int {
                    let (val_bits, _val_tag) = ctx.use_local(val_reg);
                    let elements_ptr = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), recv_bits, 16);
                    let len = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), recv_bits, 24);
                    let is_in_bounds = ctx.b.ins().icmp(IntCC::UnsignedLessThan, idx_bits, len);

                    let fast_blk = ctx.create_block();
                    let slow_blk = ctx.create_block();
                    let join_blk = ctx.create_block();

                    ctx.b.ins().brif(is_in_bounds, fast_blk, &[], slow_blk, &[]);

                    ctx.b.switch_to_block(fast_blk);
                    let idx_offset = ctx.b.ins().imul_imm(idx_bits, 16);
                    let elem_addr = ctx.b.ins().iadd(elements_ptr, idx_offset);
                    let tag_val = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_INT as i64);
                    ctx.b.ins().store(cranelift_codegen::ir::MemFlags::trusted(), val_bits, elem_addr, 0);
                    ctx.b.ins().store(cranelift_codegen::ir::MemFlags::trusted(), tag_val, elem_addr, 8);
                    ctx.b.ins().jump(join_blk, &[]);

                    ctx.b.switch_to_block(slow_blk);
                    ctx.mark_jit_ip();
                    ctx.b.ins().call(symbols.xcx_jit_array_set_int, &[recv_bits, recv_tag, idx_bits, val_bits]);
                    ctx.emit_halt_poll(symbols);
                    ctx.b.ins().jump(join_blk, &[]);

                    ctx.b.switch_to_block(join_blk);
                    ctx.clear_block_state(false);
                } else {
                    let (val_bits, val_tag) = ctx.use_local(val_reg);
                    ctx.mark_jit_ip();
                    ctx.b.ins().call(symbols.xcx_jit_array_update, &[recv_bits, recv_tag, idx_bits, val_bits, val_tag]);
                    ctx.emit_halt_poll(symbols);
                }
                let t_bits = ctx.b.ins().iconst(types::I64, 1);
                let t_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
                ctx.release_local(symbols, dst);
                ctx.def_local(dst, t_bits, t_tag);
            } else if kind_ty == crate::vm::opcode::TypeTag::BoolArray {

                let (val_bits, _val_tag) = ctx.use_local(val_reg);
                let unpacked_bool = if ctx.get_reg_type(val_reg as usize) == crate::vm::opcode::TypeTag::Bool {
                    val_bits
                } else {
                    super::nan_ops::unpack_bool(ctx.b, val_bits)
                };

                let join_blk = ctx.create_block();

                let elements_ptr = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), recv_bits, 16);
                let len = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), recv_bits, 24);
                let is_in_bounds = ctx.b.ins().icmp(IntCC::UnsignedLessThan, idx_bits, len);

                let fast_blk = ctx.create_block();
                let slow_blk = ctx.create_block();

                ctx.b.ins().brif(is_in_bounds, fast_blk, &[], slow_blk, &[]);

                ctx.b.switch_to_block(fast_blk);
                let elem_addr = ctx.b.ins().iadd(elements_ptr, idx_bits);
                let val_norm = ctx.b.ins().band_imm(unpacked_bool, 1);
                let val_bool_i8 = ctx.b.ins().ireduce(types::I8, val_norm);
                ctx.b.ins().store(cranelift_codegen::ir::MemFlags::trusted(), val_bool_i8, elem_addr, 0);
                ctx.b.ins().jump(join_blk, &[]);

                ctx.b.switch_to_block(slow_blk);
                let val_bool_i8_slow = ctx.b.ins().ireduce(types::I8, unpacked_bool);
                ctx.mark_jit_ip();
                ctx.b.ins().call(symbols.xcx_jit_array_set_bool, &[recv_bits, recv_tag, idx_bits, val_bool_i8_slow]);
                ctx.emit_halt_poll(symbols);
                ctx.b.ins().jump(join_blk, &[]);

                ctx.b.switch_to_block(join_blk);
                ctx.clear_block_state(false);

                let t_bits = ctx.b.ins().iconst(types::I64, 1);
                let t_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
                ctx.release_local(symbols, dst);
                ctx.def_local(dst, t_bits, t_tag);
            } else if kind_ty == crate::vm::opcode::TypeTag::Json {
                let (v_bits, v_tag) = ctx.use_local(base + 2);
                ctx.b.ins().call(symbols.xcx_jit_json_set, &[recv_bits, recv_tag, idx_bits, idx_tag, v_bits, v_tag]);
                if kind == MethodKind::Set {
                    super::nan_ops::emit_conditional_inc_ref(ctx, symbols, recv_bits, recv_tag);
                    ctx.release_local(symbols, dst);
                    ctx.def_local(dst, recv_bits, recv_tag);
                } else {
                    let t_bits = ctx.b.ins().iconst(types::I64, 1);
                    let t_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
                    ctx.release_local(symbols, dst);
                    ctx.def_local(dst, t_bits, t_tag);
                }
            } else if kind_ty == crate::vm::opcode::TypeTag::Map {
                let (v_bits, v_tag) = ctx.use_local(base + 2);
                ctx.b.ins().call(symbols.xcx_jit_map_insert, &[recv_bits, recv_tag, idx_bits, idx_tag, v_bits, v_tag]);

                let t_bits = ctx.b.ins().iconst(types::I64, 1);
                let t_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
                ctx.release_local(symbols, dst);
                ctx.def_local(dst, t_bits, t_tag);
            } else {

                let k_val = ctx.b.ins().iconst(types::I32, kind as i64);
                let k_i8  = ctx.b.ins().ireduce(types::I8, k_val);
                let args_ptr = ctx.b.ins().iadd_imm(ctx.locals_ptr, (base as i64 + 1) * 16);
                let a_cnt_i8 = ctx.b.ins().iconst(types::I8, 2);
                ctx.spill_all();
                ctx.mark_jit_ip();
                let (r_bits, r_tag) = ctx.call_ffi_value(symbols.xcx_jit_method_dispatch, &[
                    recv_bits, recv_tag, k_i8, args_ptr, a_cnt_i8, ctx.executor_ptr
                ]);
                ctx.emit_halt_poll(symbols);
                ctx.release_local(symbols, dst);
                ctx.def_local(dst, r_bits, r_tag);
            }
            return;
        }
        MethodKind::Push if arg_count == 1 && (ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Array || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::BoolArray || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Json) => {
            let (v_bits, v_tag) = ctx.use_local(base + 1);
            let base_ty = ctx.get_reg_type(base as usize);
            if base_ty == crate::vm::opcode::TypeTag::Array || base_ty == crate::vm::opcode::TypeTag::BoolArray {

                let val_ty = ctx.get_reg_type((base + 1) as usize);
                let inline_shape = if base_ty == crate::vm::opcode::TypeTag::BoolArray && val_ty == crate::vm::opcode::TypeTag::Bool {
                    0
                } else if val_ty == crate::vm::opcode::TypeTag::Int {
                    1
                } else if val_ty == crate::vm::opcode::TypeTag::Bool {
                    2
                } else {
                    3
                };
                if inline_shape < 3 {
                    let len = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), recv_bits, 24);
                    let cap = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), recv_bits, 8);
                    let has_room = ctx.b.ins().icmp(IntCC::UnsignedLessThan, len, cap);

                    let fast_blk = ctx.create_block();
                    let slow_blk = ctx.create_block();
                    let join_blk = ctx.create_block();
                    ctx.b.ins().brif(has_room, fast_blk, &[], slow_blk, &[]);

                    ctx.b.switch_to_block(fast_blk);
                    let ptr = ctx.b.ins().load(types::I64, cranelift_codegen::ir::MemFlags::trusted(), recv_bits, 16);
                    let slot = if inline_shape == 0 {
                        ctx.b.ins().iadd(ptr, len)
                    } else {
                        let offset = ctx.b.ins().imul_imm(len, 16);
                        ctx.b.ins().iadd(ptr, offset)
                    };
                    if inline_shape == 0 {
                        let val_norm = ctx.b.ins().band_imm(v_bits, 1);
                        let val_i8 = ctx.b.ins().ireduce(types::I8, val_norm);
                        ctx.b.ins().store(cranelift_codegen::ir::MemFlags::trusted(), val_i8, slot, 0);
                    } else {
                        let tag_val = ctx.b.ins().iconst(types::I64, if inline_shape == 1 {
                            crate::vm::value::TAG_INT as i64
                        } else {
                            crate::vm::value::TAG_BOOL as i64
                        });
                        let val_norm = if inline_shape == 2 {
                            ctx.b.ins().band_imm(v_bits, 1)
                        } else {
                            v_bits
                        };
                        ctx.b.ins().store(cranelift_codegen::ir::MemFlags::trusted(), val_norm, slot, 0);
                        ctx.b.ins().store(cranelift_codegen::ir::MemFlags::trusted(), tag_val, slot, 8);
                    }
                    let new_len = ctx.b.ins().iadd_imm(len, 1);
                    ctx.b.ins().store(cranelift_codegen::ir::MemFlags::trusted(), new_len, recv_bits, 24);
                    ctx.b.ins().jump(join_blk, &[]);

                    ctx.b.switch_to_block(slow_blk);
                    ctx.b.ins().call(symbols.xcx_jit_array_push, &[recv_bits, recv_tag, v_bits, v_tag]);
                    ctx.b.ins().jump(join_blk, &[]);

                    ctx.b.switch_to_block(join_blk);
                    ctx.clear_block_state(false);
                } else {
                    ctx.b.ins().call(symbols.xcx_jit_array_push, &[recv_bits, recv_tag, v_bits, v_tag]);
                }
            } else {
                ctx.mark_jit_ip();
                ctx.b.ins().call(symbols.xcx_jit_json_push, &[recv_bits, recv_tag, v_bits, v_tag]);
                ctx.emit_halt_poll(symbols);
            }
            let t_bits = ctx.b.ins().iconst(types::I64, 1);
            let t_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, t_bits, t_tag);
            return;
        }
        MethodKind::Pop if arg_count == 0 && (ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Array || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::BoolArray) => {
            ctx.mark_jit_ip();
            let (r_bits, r_tag) = ctx.call_ffi_value(symbols.xcx_jit_array_pop, &[recv_bits, recv_tag]);
            ctx.emit_halt_poll(symbols);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, r_tag);
            return;
        }
        MethodKind::Clear if arg_count == 0 && (ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Array || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::BoolArray) => {
            ctx.b.ins().call(symbols.xcx_jit_array_clear, &[recv_bits, recv_tag]);
            let t_bits = ctx.b.ins().iconst(types::I64, 1);
            let t_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, t_bits, t_tag);
            return;
        }
        MethodKind::Run if arg_count == 0 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Fiber => {
            ctx.spill_all();
            ctx.mark_jit_ip();
            let call = ctx.b.ins().call(symbols.xcx_jit_fiber_run, &[recv_bits, recv_tag, ctx.executor_ptr]);
            ctx.emit_halt_poll(symbols);
            let r_bits_i8 = ctx.b.inst_results(call)[0];
            let r_bits = ctx.b.ins().uextend(types::I64, r_bits_i8);
            let bool_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, bool_tag);
            return;
        }
        MethodKind::IsDone if arg_count == 0 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Fiber => {
            let call = ctx.b.ins().call(symbols.xcx_jit_fiber_is_done, &[recv_bits, recv_tag]);
            let r_bits_i8 = ctx.b.inst_results(call)[0];
            let r_bits = ctx.b.ins().uextend(types::I64, r_bits_i8);
            let bool_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, bool_tag);
            return;
        }
        MethodKind::IsEmpty if arg_count == 0 && (ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Array || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::BoolArray) => {
            let call = ctx.b.ins().call(symbols.xcx_jit_array_is_empty, &[recv_bits, recv_tag]);
            let r_bits = ctx.b.inst_results(call)[0];
            let bool_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, bool_tag);
            return;
        }
        MethodKind::Contains if arg_count == 1 && (ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Array || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::BoolArray) => {
            let (v_bits, v_tag) = ctx.use_local(base + 1);
            let call = ctx.b.ins().call(symbols.xcx_jit_array_contains, &[recv_bits, recv_tag, v_bits, v_tag]);
            let r_bits = ctx.b.inst_results(call)[0];
            let bool_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, bool_tag);
            return;
        }
        MethodKind::Find if arg_count == 1 && (ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Array || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::BoolArray) => {
            let (v_bits, v_tag) = ctx.use_local(base + 1);
            let (r_bits, r_tag) = ctx.call_ffi_value(symbols.xcx_jit_array_find, &[recv_bits, recv_tag, v_bits, v_tag]);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, r_tag);
            return;
        }
        MethodKind::Insert if arg_count == 2 && (ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Array || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::BoolArray) => {
            let (idx_bits, _idx_tag) = ctx.use_local(base + 1);
            let (v_bits, v_tag) = ctx.use_local(base + 2);
            ctx.mark_jit_ip();
            ctx.b.ins().call(symbols.xcx_jit_array_insert, &[recv_bits, recv_tag, idx_bits, v_bits, v_tag]);
            ctx.emit_halt_poll(symbols);
            let t_bits = ctx.b.ins().iconst(types::I64, 1);
            let t_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, t_bits, t_tag);
            return;
        }
        MethodKind::Delete | MethodKind::Remove if arg_count == 1 && (ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Array || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::BoolArray) => {
            let (idx_bits, _idx_tag) = ctx.use_local(base + 1);
            ctx.mark_jit_ip();
            ctx.b.ins().call(symbols.xcx_jit_array_delete, &[recv_bits, recv_tag, idx_bits]);
            ctx.emit_halt_poll(symbols);
            let t_bits = ctx.b.ins().iconst(types::I64, 1);
            let t_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, t_bits, t_tag);
            return;
        }
        MethodKind::Sort if arg_count == 0 && (ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Array || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::BoolArray) => {
            ctx.b.ins().call(symbols.xcx_jit_array_sort, &[recv_bits, recv_tag]);
            let t_bits = ctx.b.ins().iconst(types::I64, 1);
            let t_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, t_bits, t_tag);
            return;
        }
        MethodKind::Reverse if arg_count == 0 && (ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Array || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::BoolArray) => {
            ctx.b.ins().call(symbols.xcx_jit_array_reverse, &[recv_bits, recv_tag]);
            let t_bits = ctx.b.ins().iconst(types::I64, 1);
            let t_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, t_bits, t_tag);
            return;
        }
        MethodKind::Size | MethodKind::Len | MethodKind::Count if arg_count == 0 && (ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Array || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::BoolArray || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Json || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Map) => {
            let (r_bits, r_tag) = if ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Array || ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::BoolArray {
                // Direct layout load: Vec len is at offset 24 from RwLock<ArrayObj> pointer.
                let s_bits = ctx.b.ins().load(types::I64, MemFlags::trusted(), recv_bits, 24);
                let s_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_INT as i64);
                (s_bits, s_tag)
            } else if ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Map {
                // Direct layout load: Vec len is at offset 8 from RwLock<MapObj> pointer.
                let s_bits = ctx.b.ins().load(types::I64, MemFlags::trusted(), recv_bits, 8);
                let s_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_INT as i64);
                (s_bits, s_tag)
            } else {

                let k_val = ctx.b.ins().iconst(types::I32, kind as i64);
                let k_i8  = ctx.b.ins().ireduce(types::I8, k_val);
                let args_ptr = ctx.b.ins().iconst(types::I64, 0);
                let a_cnt_i8 = ctx.b.ins().iconst(types::I8, 0);
                ctx.flush_promotions_to_memory();

                ctx.mark_jit_ip();
                let (r_bits, r_tag) = ctx.call_ffi_value(symbols.xcx_jit_method_dispatch, &[
                    recv_bits, recv_tag, k_i8, args_ptr, a_cnt_i8, ctx.executor_ptr
                ]);
                ctx.emit_halt_poll(symbols);
                (r_bits, r_tag)
            };
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, r_tag);
            return;
        }
        MethodKind::Type if arg_count == 0 => {
            let (r_bits, r_tag) = ctx.call_ffi_value(symbols.xcx_jit_typeof, &[recv_bits, recv_tag]);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, r_tag);
            return;
        }
        MethodKind::ToStr if arg_count == 0 => {

            let json_blk = ctx.create_block();
            let other_blk = ctx.create_block();
            let next_blk = ctx.create_block();
            let res_bits_var = ctx.b.declare_var(types::I64);
            let res_tag_var = ctx.b.declare_var(types::I64);

            let is_json = ctx.b.ins().icmp_imm(IntCC::Equal, recv_tag, crate::vm::value::TAG_JSON as i64);
            ctx.b.ins().brif(is_json, json_blk, &[], other_blk, &[]);

            ctx.b.switch_to_block(json_blk);
            let (j_bits, j_tag) = ctx.call_ffi_value(symbols.xcx_jit_json_to_str, &[recv_bits, recv_tag]);
            ctx.b.def_var(res_bits_var, j_bits);
            ctx.b.def_var(res_tag_var, j_tag);
            ctx.b.ins().jump(next_blk, &[]);

            ctx.b.switch_to_block(other_blk);
            let k_val = ctx.b.ins().iconst(types::I32, kind as i64);
            let k_i8  = ctx.b.ins().ireduce(types::I8, k_val);
            let args_ptr = ctx.b.ins().iconst(types::I64, 0);
            let a_cnt_i8 = ctx.b.ins().iconst(types::I8, 0);
            ctx.flush_promotions_to_memory();
            let (s_bits, s_tag) = ctx.call_ffi_value(symbols.xcx_jit_method_dispatch, &[
                recv_bits, recv_tag, k_i8, args_ptr, a_cnt_i8, ctx.executor_ptr
            ]);
            ctx.emit_halt_poll(symbols);
            ctx.b.def_var(res_bits_var, s_bits);
            ctx.b.def_var(res_tag_var, s_tag);
            ctx.b.ins().jump(next_blk, &[]);

            ctx.b.switch_to_block(next_blk);
            let r_bits = ctx.b.use_var(res_bits_var);
            let r_tag = ctx.b.use_var(res_tag_var);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, r_tag);
            ctx.clear_block_state(true);
            return;
        }
        MethodKind::StartsWith if arg_count == 1 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::String => {
            let (pattern_bits, pattern_tag) = ctx.use_local(base + 1);
            let call = ctx.b.ins().call(symbols.xcx_jit_string_starts_with, &[recv_bits, recv_tag, pattern_bits, pattern_tag]);
            let r_bits = ctx.b.inst_results(call)[0];
            let r_i64 = ctx.b.ins().uextend(types::I64, r_bits);
            let bool_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_i64, bool_tag);
            return;
        }
        MethodKind::EndsWith if arg_count == 1 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::String => {
            let (pattern_bits, pattern_tag) = ctx.use_local(base + 1);
            let call = ctx.b.ins().call(symbols.xcx_jit_string_ends_with, &[recv_bits, recv_tag, pattern_bits, pattern_tag]);
            let r_bits = ctx.b.inst_results(call)[0];
            let r_i64 = ctx.b.ins().uextend(types::I64, r_bits);
            let bool_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_i64, bool_tag);
            return;
        }
        MethodKind::Year | MethodKind::Month | MethodKind::Day | MethodKind::Hour | MethodKind::Minute | MethodKind::Second | MethodKind::Ms if arg_count == 0 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Date => {
            let kind_raw = match kind {
                MethodKind::Year => 1,
                MethodKind::Month => 2,
                MethodKind::Day => 3,
                MethodKind::Hour => 4,
                MethodKind::Minute => 5,
                MethodKind::Second => 6,
                MethodKind::Ms => 7,
                _ => 0,
            };
            let kind_val = ctx.b.ins().iconst(types::I64, kind_raw);
            let call = ctx.b.ins().call(symbols.xcx_jit_date_field, &[recv_bits, recv_tag, kind_val]);
            let r_bits = ctx.b.inst_results(call)[0];
            let r_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_INT as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, r_tag);
            return;
        }
        MethodKind::Upper if arg_count == 0 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::String => {
            let (r_bits, r_tag) = ctx.call_ffi_value(symbols.xcx_jit_string_upper, &[recv_bits, recv_tag]);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, r_tag);
            return;
        }
        MethodKind::Lower if arg_count == 0 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::String => {
            let (r_bits, r_tag) = ctx.call_ffi_value(symbols.xcx_jit_string_lower, &[recv_bits, recv_tag]);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, r_tag);
            return;
        }
        MethodKind::Trim if arg_count == 0 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::String => {
            let (r_bits, r_tag) = ctx.call_ffi_value(symbols.xcx_jit_string_trim, &[recv_bits, recv_tag]);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, r_tag);
            return;
        }
        MethodKind::Slice if arg_count == 2 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::String => {
            let (start_bits, _start_tag) = ctx.use_local(base + 1);
            let (end_bits, _end_tag) = ctx.use_local(base + 2);
            ctx.mark_jit_ip();
            let (r_bits, r_tag) = ctx.call_ffi_value(symbols.xcx_jit_string_slice, &[recv_bits, recv_tag, start_bits, end_bits]);
            ctx.emit_halt_poll(symbols);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, r_tag);
            return;
        }
        MethodKind::Replace if arg_count == 2 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::String => {
            let (f_bits, f_tag) = ctx.use_local(base + 1);
            let (t_bits, t_tag) = ctx.use_local(base + 2);
            ctx.mark_jit_ip();
            let (r_bits, r_tag) = ctx.call_ffi_value(symbols.xcx_jit_string_replace, &[recv_bits, recv_tag, f_bits, f_tag, t_bits, t_tag]);
            ctx.emit_halt_poll(symbols);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, r_tag);
            return;
        }
        MethodKind::IndexOf if arg_count == 1 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::String => {
            let (pat_bits, pat_tag) = ctx.use_local(base + 1);
            let call = ctx.b.ins().call(symbols.xcx_jit_string_index_of, &[recv_bits, recv_tag, pat_bits, pat_tag]);
            let r_bits = ctx.b.inst_results(call)[0];
            let r_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_INT as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, r_tag);
            return;
        }
        MethodKind::LastIndexOf if arg_count == 1 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::String => {
            let (pat_bits, pat_tag) = ctx.use_local(base + 1);
            let call = ctx.b.ins().call(symbols.xcx_jit_string_last_index_of, &[recv_bits, recv_tag, pat_bits, pat_tag]);
            let r_bits = ctx.b.inst_results(call)[0];
            let r_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_INT as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, r_tag);
            return;
        }
        MethodKind::ToInt if arg_count == 0 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::String => {
            let call = ctx.b.ins().call(symbols.xcx_jit_string_to_int, &[recv_bits, recv_tag, ctx.executor_ptr]);
            ctx.emit_halt_poll(symbols);
            let r_bits = ctx.b.inst_results(call)[0];
            let r_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_INT as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, r_tag);
            return;
        }
        MethodKind::ToFloat if arg_count == 0 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::String => {
            let call = ctx.b.ins().call(symbols.xcx_jit_string_to_float, &[recv_bits, recv_tag, ctx.executor_ptr]);
            ctx.emit_halt_poll(symbols);
            let r_val = ctx.b.inst_results(call)[0];
            let r_bits = ctx.b.ins().bitcast(types::I64, MemFlags::new(), r_val);
            let r_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_FLOAT as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, r_tag);
            return;
        }
        MethodKind::Contains if arg_count == 1 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Map => {
            let (key_bits, key_tag) = ctx.use_local(base + 1);
            let call = ctx.b.ins().call(symbols.xcx_jit_map_contains, &[recv_bits, recv_tag, key_bits, key_tag]);
            let r_bits = ctx.b.inst_results(call)[0];
            let r_i64 = ctx.b.ins().uextend(types::I64, r_bits);
            let bool_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_i64, bool_tag);
            return;
        }
        MethodKind::Remove | MethodKind::Delete if arg_count == 1 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Map => {
            let (key_bits, key_tag) = ctx.use_local(base + 1);
            let call = ctx.b.ins().call(symbols.xcx_jit_map_remove, &[recv_bits, recv_tag, key_bits, key_tag]);
            let r_bits = ctx.b.inst_results(call)[0];
            let r_i64 = ctx.b.ins().uextend(types::I64, r_bits);
            let bool_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_i64, bool_tag);
            return;
        }
        MethodKind::Clear if arg_count == 0 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Map => {
            ctx.b.ins().call(symbols.xcx_jit_map_clear, &[recv_bits, recv_tag]);
            let t_bits = ctx.b.ins().iconst(types::I64, 1);
            let t_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, t_bits, t_tag);
            return;
        }
        MethodKind::Keys if arg_count == 0 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Map => {
            let (r_bits, r_tag) = ctx.call_ffi_value(symbols.xcx_jit_map_keys, &[recv_bits, recv_tag]);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, r_tag);
            return;
        }
        MethodKind::Values if arg_count == 0 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Map => {
            let (r_bits, r_tag) = ctx.call_ffi_value(symbols.xcx_jit_map_values, &[recv_bits, recv_tag]);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, r_tag);
            return;
        }
        MethodKind::Values if arg_count == 0 && ctx.get_reg_type(base as usize) == crate::vm::opcode::TypeTag::Set => {
            let (r_bits, r_tag) = ctx.call_ffi_value(symbols.xcx_jit_set_values, &[recv_bits, recv_tag]);
            ctx.release_local(symbols, dst);
            ctx.def_local(dst, r_bits, r_tag);
            return;
        }
        _ => {}
    }


    let kind_val = ctx.b.ins().iconst(types::I32, kind as i64);
    let kind_i8  = ctx.b.ins().ireduce(types::I8, kind_val);
    let (args_ptr, arg_cnt_i8) = emit_method_arguments(ctx, base, arg_count);

    ctx.spill_all();
    ctx.mark_jit_ip();
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_method_dispatch, &[
        recv_bits, recv_tag, kind_i8, args_ptr, arg_cnt_i8, ctx.executor_ptr
    ]);
    ctx.emit_halt_poll(symbols);

    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}

pub fn emit_method_call_custom(
    ctx: &mut CodegenCtx,
    symbols: &ImportedSymbols,
    dst: u8,
    method_name_idx: u32,
    base: u8,
    arg_count: u8,
    constants: &[crate::vm::value::Value],
) {
    let (recv_bits, recv_tag) = ctx.use_local(base);

    let name_val: crate::vm::value::Value = constants[method_name_idx as usize];
    let name_str = name_val.as_string();
    let data_ptr = name_str.data.as_ptr() as i64;
    let data_len = name_str.data.len() as i32;

    let name_ptr_val = ctx.b.ins().iconst(types::I64, data_ptr);
    let name_len_val = ctx.b.ins().iconst(types::I32, data_len as i64);

    let (args_ptr, ac_i8) = emit_method_arguments(ctx, base, arg_count);

    ctx.spill_all();
    ctx.mark_jit_ip();
    let (r_bits, r_tag) = ctx.call_ffi_value(symbols.xcx_jit_method_call_custom, &[
        recv_bits, recv_tag, name_ptr_val, name_len_val, args_ptr, ac_i8, ctx.executor_ptr
    ]);
    ctx.emit_halt_poll(symbols);

    ctx.release_local(symbols, dst);
    ctx.def_local(dst, r_bits, r_tag);
}

pub fn emit_method_call_named(
    ctx: &mut CodegenCtx,
    symbols: &ImportedSymbols,
    dst: u8,
    kind: MethodKind,
    base: u8,
    arg_count: u8,
    names_idx: u32,
    constants: &[crate::vm::value::Value],
) {
    let (recv_bits, recv_tag) = ctx.use_local(base);


    let kind_val = ctx.b.ins().iconst(types::I32, kind as i64);
    let kind_i8  = ctx.b.ins().ireduce(types::I8, kind_val);
    let (args_ptr, arg_cnt_i8) = emit_method_arguments(ctx, base, arg_count);

    let name_val = constants[names_idx as usize];
    let names_bits_val = ctx.b.ins().iconst(types::I64, name_val.bits as i64);
    let names_tag_val = ctx.b.ins().iconst(types::I64, name_val.tag as i64);

    ctx.spill_all();
    ctx.mark_jit_ip();
    let (res_bits, res_tag) = ctx.call_ffi_value(symbols.xcx_jit_method_dispatch_named, &[
        recv_bits, recv_tag, kind_i8, args_ptr, arg_cnt_i8, names_bits_val, names_tag_val, ctx.executor_ptr
    ]);
    ctx.emit_halt_poll(symbols);

    ctx.release_local(symbols, dst);
    ctx.def_local(dst, res_bits, res_tag);
}
