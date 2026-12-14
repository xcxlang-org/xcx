use cranelift::prelude::*;
use super::codegen_ctx::CodegenCtx;
use super::symbols::ImportedSymbols;
use super::nan_ops::*;

fn runtime_entry(ctx: &mut CodegenCtx, chunk: &crate::vm::opcode::Chunk) -> Value {
    let address = &*chunk.jit_ptr as *const std::sync::atomic::AtomicPtr<std::ffi::c_void> as usize;
    let pointer = ctx.b.ins().iconst(types::I64, address as i64);
    ctx.b.ins().load(types::I64, MemFlags::trusted(), pointer, 0)
}

fn call_runtime_entry(ctx: &mut CodegenCtx, entry: Value, arguments: &[Value]) -> Value {
    let pointer_type = ctx.b.func.dfg.value_type(ctx.locals_ptr);
    let mut signature = Signature::new(ctx.b.func.signature.call_conv);
    for _ in 0..7 {
        signature.params.push(AbiParam::new(pointer_type));
    }
    signature.returns.push(AbiParam::new(types::I32));
    let signature = ctx.b.import_signature(signature);
    let call = ctx.b.ins().call_indirect(signature, entry, arguments);
    ctx.b.inst_results(call)[0]
}

fn recursive_arguments_are_proven(ctx: &mut CodegenCtx, func_idx: u32, base: u8, count: u8) -> bool {
    let Some(chunk) = ctx.functions.and_then(|functions| functions.get(func_idx as usize)) else { return false };
    if usize::from(count) != chunk.arity { return false; }
    let tags: Vec<_> = (0..count).map(|offset| ctx.use_local(base + offset).1).collect();
    super::argument_tags::proven(ctx.b, chunk, tags)
}

fn complete_call(
    ctx: &mut CodegenCtx,
    symbols: &ImportedSymbols,
    dst: u8,
    status: Value,
    out_ptr: Value,
) {
    let failed = ctx.create_cold_block();
    let succeeded = ctx.create_block();
    ctx.b.ins().brif(status, failed, &[], succeeded, &[]);

    ctx.b.switch_to_block(failed);
    ctx.emit_halt_return(symbols);

    ctx.b.switch_to_block(succeeded);
    ctx.emit_halt_poll(symbols);
    let returned_bits = ctx.b.ins().load(types::I64, MemFlags::trusted(), out_ptr, VALUE_BITS_OFFSET);
    let returned_tag = ctx.b.ins().load(types::I64, MemFlags::trusted(), out_ptr, VALUE_TAG_OFFSET);
    ctx.release_local(symbols, dst);
    ctx.def_local(dst, returned_bits, returned_tag);
}

pub fn emit_call(
    ctx: &mut CodegenCtx,
    symbols: &ImportedSymbols,
    dst: u8,
    func_idx: u32,
    base: u8,
    arg_count: u8,
) {
    let recursive = func_idx == ctx.self_func_idx && ctx.self_func_ref.is_some();
    let specialized_recursion = recursive && (!ctx.is_inner_func || recursive_arguments_are_proven(ctx, func_idx, base, arg_count));
    if specialized_recursion {
        if ctx.is_inner_func {
            ctx.flush_promotions_for_call(func_idx);
            let offset = (ctx.max_locals as i64) * 16;
            let new_locals_ptr = ctx.b.ins().iadd_imm(ctx.locals_ptr, offset);

            if ctx.uses_heap {
                for i in 0..ctx.max_locals {
                    let addr = ctx.b.ins().iadd_imm(new_locals_ptr, (i as i64) * 16);
                    let false_bits = ctx.b.ins().iconst(types::I64, 0);
                    let false_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
                    ctx.b.ins().store(MemFlags::trusted(), false_bits, addr, 0);
                    ctx.b.ins().store(MemFlags::trusted(), false_tag, addr, 8);
                }
            }

            let mut call_args = Vec::new();
            for i in 0..arg_count as usize {
                let arg_reg = base + i as u8;
                let (a_bits, a_tag) = ctx.use_local(arg_reg);
                call_args.push(a_bits);
                call_args.push(a_tag);
            }

            let out_slot = ctx.b.create_sized_stack_slot(cranelift_codegen::ir::StackSlotData::new(
                cranelift_codegen::ir::StackSlotKind::ExplicitSlot,
                16,
                4,
            ));
            let out_ptr = ctx.b.ins().stack_addr(cranelift_codegen::ir::types::I64, out_slot, 0);

            call_args.push(out_ptr);
            call_args.push(new_locals_ptr);
            call_args.push(ctx.globals_ptr);
            call_args.push(ctx.consts_ptr);
            call_args.push(ctx.vm_ptr);
            call_args.push(ctx.executor_ptr);
            call_args.push(ctx.shutdown_ptr);

            let cur_depth = ctx.b.ins().load(types::I64, MemFlags::trusted(), ctx.executor_ptr, ctx.call_depth_offset as i32);
            let limit = ctx.b.ins().iconst(types::I64, crate::vm::core::executor::RECURSION_LIMIT as i64);
            let is_overflow = ctx.b.ins().icmp(IntCC::SignedGreaterThanOrEqual, cur_depth, limit);
            
            let overflow_blk = ctx.create_block();
            let run_blk = ctx.create_block();
            ctx.b.ins().brif(is_overflow, overflow_blk, &[], run_blk, &[]);

            ctx.b.switch_to_block(overflow_blk);
            ctx.mark_jit_ip();
            ctx.b.ins().call(symbols.xcx_jit_check_recursion, &[ctx.executor_ptr]);
            ctx.emit_halt_return(symbols);

            ctx.b.switch_to_block(run_blk);
            for pair in call_args[..2 * usize::from(arg_count)].chunks_exact(2) {
                emit_conditional_inc_ref(ctx, symbols, pair[0], pair[1]);
            }
            let new_depth = ctx.b.ins().iadd_imm(cur_depth, 1);
            ctx.b.ins().store(MemFlags::trusted(), new_depth, ctx.executor_ptr, ctx.call_depth_offset as i32);

            let cur_stack_ptr = if ctx.chunk_touches_executor_stack {
                let cur = ctx.b.ins().load(types::I64, MemFlags::trusted(), ctx.executor_ptr, ctx.stack_ptr_offset as i32);
                let new_stack_ptr = ctx.b.ins().iadd_imm(cur, ctx.max_locals as i64);
                ctx.b.ins().store(MemFlags::trusted(), new_stack_ptr, ctx.executor_ptr, ctx.stack_ptr_offset as i32);
                Some(cur)
            } else {
                None
            };

            let self_ref = ctx.self_func_ref.unwrap();
            let inst = ctx.b.ins().call(self_ref, &call_args);
            if let Some(cur_stack_ptr) = cur_stack_ptr {
                ctx.b.ins().store(MemFlags::trusted(), cur_stack_ptr, ctx.executor_ptr, ctx.stack_ptr_offset as i32);
            }
            ctx.b.ins().store(MemFlags::trusted(), cur_depth, ctx.executor_ptr, ctx.call_depth_offset as i32);

            let status = ctx.b.func.dfg.inst_results(inst)[0];
            complete_call(ctx, symbols, dst, status, out_ptr);
            return;
        }

        ctx.spill_for_call(func_idx);

        let offset = (ctx.max_locals as i64) * 16;
        let new_locals_ptr = ctx.b.ins().iadd_imm(ctx.locals_ptr, offset);

        if ctx.uses_heap {
            for i in 0..ctx.max_locals {
                let addr = ctx.b.ins().iadd_imm(new_locals_ptr, (i as i64) * 16);
                let false_bits = ctx.b.ins().iconst(types::I64, 0);
                let false_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
                ctx.b.ins().store(MemFlags::trusted(), false_bits, addr, 0);
                ctx.b.ins().store(MemFlags::trusted(), false_tag, addr, 8);
            }
        }

        let mut arg_vals = Vec::new();
        for i in 0..arg_count as usize {
            let arg_reg = base + i as u8;
            let (a_bits, a_tag) = ctx.use_local(arg_reg);
            arg_vals.push((a_bits, a_tag));
        }

        for (i, (bits, tag)) in arg_vals.iter().enumerate() {
            let offset_bytes = (i as i32) * 16;
            ctx.b.ins().store(MemFlags::trusted(), *bits, new_locals_ptr, offset_bytes);
            ctx.b.ins().store(MemFlags::trusted(), *tag,  new_locals_ptr, offset_bytes + 8);
        }

        let out_slot = ctx.b.create_sized_stack_slot(cranelift_codegen::ir::StackSlotData::new(
            cranelift_codegen::ir::StackSlotKind::ExplicitSlot,
            16,
            4,
        ));
        let out_ptr = ctx.b.ins().stack_addr(cranelift_codegen::ir::types::I64, out_slot, 0);

        let mut call_args = Vec::new();
        for (bits, tag) in arg_vals.iter() {
            call_args.push(*bits);
            call_args.push(*tag);
        }
        call_args.push(out_ptr);
        call_args.push(new_locals_ptr);
        call_args.push(ctx.globals_ptr);
        call_args.push(ctx.consts_ptr);
        call_args.push(ctx.vm_ptr);
        call_args.push(ctx.executor_ptr);
        call_args.push(ctx.shutdown_ptr);

        let cur_depth = ctx.b.ins().load(types::I64, MemFlags::trusted(), ctx.executor_ptr, ctx.call_depth_offset as i32);
        let limit = ctx.b.ins().iconst(types::I64, crate::vm::core::executor::RECURSION_LIMIT as i64);
        let is_overflow = ctx.b.ins().icmp(IntCC::SignedGreaterThanOrEqual, cur_depth, limit);

        let overflow_blk = ctx.create_block();
        let run_blk = ctx.create_block();
        ctx.b.ins().brif(is_overflow, overflow_blk, &[], run_blk, &[]);

        ctx.b.switch_to_block(overflow_blk);
        ctx.mark_jit_ip();
        ctx.b.ins().call(symbols.xcx_jit_check_recursion, &[ctx.executor_ptr]);
        ctx.emit_halt_return(symbols);

        ctx.b.switch_to_block(run_blk);
        for &(bits, tag) in &arg_vals {
            emit_conditional_inc_ref(ctx, symbols, bits, tag);
        }
        let new_depth = ctx.b.ins().iadd_imm(cur_depth, 1);
        ctx.b.ins().store(MemFlags::trusted(), new_depth, ctx.executor_ptr, ctx.call_depth_offset as i32);

        let self_ref = ctx.self_func_ref.unwrap();
        let inst = ctx.b.ins().call(self_ref, &call_args);
        ctx.b.ins().store(MemFlags::trusted(), cur_depth, ctx.executor_ptr, ctx.call_depth_offset as i32);

        let status = ctx.b.func.dfg.inst_results(inst)[0];
        complete_call(ctx, symbols, dst, status, out_ptr);
    } else if let Some(funcs) = ctx.functions {
        let callee_chunk = &funcs[func_idx as usize];
        let callee_uses_heap = callee_chunk.uses_heap.load(std::sync::atomic::Ordering::Relaxed);
        let direct_callee = ctx.direct_callees.get(&func_idx).copied()
            .or_else(|| if recursive && ctx.is_inner_func { ctx.self_func_ref } else { None })
            .filter(|_| arg_count as usize == callee_chunk.arity);
        if direct_callee.is_some() {
            ctx.flush_promotions_for_call(func_idx);
        } else {
            ctx.spill_for_call(func_idx);
        }

        let slot_data = cranelift_codegen::ir::StackSlotData::new(cranelift_codegen::ir::StackSlotKind::ExplicitSlot, 16, 8);
        let slot = ctx.b.create_sized_stack_slot(slot_data);
        let out_ptr = ctx.b.ins().stack_addr(types::I64, slot, 0);

        let fast_blk = ctx.create_block();
        let join_blk = ctx.create_block();
        let status_var = ctx.b.declare_var(types::I32);
        let callee_jit_fn = if direct_callee.is_none() {
            let jit_fn = runtime_entry(ctx, callee_chunk);
            let zero_ptr = ctx.b.ins().iconst(types::I64, 0);
            let is_null = ctx.b.ins().icmp(IntCC::Equal, jit_fn, zero_ptr);
            let slow_blk = ctx.create_cold_block();
            ctx.b.ins().brif(is_null, slow_blk, &[], fast_blk, &[]);

            ctx.b.switch_to_block(slow_blk);
            let f_idx = ctx.b.ins().iconst(types::I64, func_idx as i64);
            let a_ptr = ctx.b.ins().iadd_imm(ctx.locals_ptr, (base as i64) * 16);
            let a_cnt = ctx.b.ins().iconst(types::I8, arg_count as i64);
            let call_args = [out_ptr, f_idx, a_ptr, a_cnt, ctx.executor_ptr];
            ctx.mark_jit_ip();
            let call_inst = ctx.b.ins().call(symbols.xcx_jit_call_recursive, &call_args);
            let slow_status = ctx.b.func.dfg.inst_results(call_inst)[0];
            ctx.b.def_var(status_var, slow_status);
            ctx.b.ins().jump(join_blk, &[]);
            Some(jit_fn)
        } else {
            ctx.b.ins().jump(fast_blk, &[]);
            None
        };

        ctx.b.switch_to_block(fast_blk);

        let offset = (ctx.max_locals as i64) * 16;
        let new_locals_ptr = ctx.b.ins().iadd_imm(ctx.locals_ptr, offset);

        let callee_uses_heap = callee_uses_heap;
        if callee_uses_heap {
            for i in 0..callee_chunk.max_locals {
                let addr = ctx.b.ins().iadd_imm(new_locals_ptr, (i as i64) * 16);
                let false_bits = ctx.b.ins().iconst(types::I64, 0);
                let false_tag = ctx.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
                ctx.b.ins().store(MemFlags::trusted(), false_bits, addr, 0);
                ctx.b.ins().store(MemFlags::trusted(), false_tag, addr, 8);
            }
        }

        let mut arg_vals = Vec::new();
        for i in 0..arg_count as usize {
            let arg_reg = base + i as u8;
            let (a_bits, a_tag) = ctx.use_local(arg_reg);
            arg_vals.push((a_bits, a_tag));
        }

        if direct_callee.is_none() {
            for (i, (bits, tag)) in arg_vals.iter().enumerate() {
                let offset_bytes = (i as i32) * 16;
                ctx.b.ins().store(MemFlags::trusted(), *bits, new_locals_ptr, offset_bytes);
                ctx.b.ins().store(MemFlags::trusted(), *tag, new_locals_ptr, offset_bytes + 8);
            }
        }

        let cur_depth = ctx.b.ins().load(types::I64, MemFlags::trusted(), ctx.executor_ptr, ctx.call_depth_offset as i32);
        let limit = ctx.b.ins().iconst(types::I64, crate::vm::core::executor::RECURSION_LIMIT as i64);
        let is_overflow = ctx.b.ins().icmp(IntCC::SignedGreaterThanOrEqual, cur_depth, limit);

        let fast_halt_blk = ctx.create_block();
        let fast_run_blk = ctx.create_block();

        ctx.b.ins().brif(is_overflow, fast_halt_blk, &[], fast_run_blk, &[]);

        ctx.b.switch_to_block(fast_halt_blk);
        ctx.mark_jit_ip();
        let check_call = ctx.b.ins().call(symbols.xcx_jit_check_recursion, &[ctx.executor_ptr]);
        let err_status = ctx.b.inst_results(check_call)[0];
        ctx.b.def_var(status_var, err_status);
        ctx.b.ins().jump(join_blk, &[]);

        ctx.b.switch_to_block(fast_run_blk);
        for &(bits, tag) in &arg_vals {
            emit_conditional_inc_ref(ctx, symbols, bits, tag);
        }
        let new_depth = ctx.b.ins().iadd_imm(cur_depth, 1);
        ctx.b.ins().store(MemFlags::trusted(), new_depth, ctx.executor_ptr, ctx.call_depth_offset as i32);

        let cur_stack_ptr = ctx.b.ins().load(types::I64, MemFlags::trusted(), ctx.executor_ptr, ctx.stack_ptr_offset as i32);
        let new_stack_ptr = ctx.b.ins().iadd_imm(cur_stack_ptr, callee_chunk.max_locals as i64);
        ctx.b.ins().store(MemFlags::trusted(), new_stack_ptr, ctx.executor_ptr, ctx.stack_ptr_offset as i32);

        let mut fast_call_args = Vec::new();
        if direct_callee.is_some() {
            for &(bits, tag) in &arg_vals {
                fast_call_args.push(bits);
                fast_call_args.push(tag);
            }
        }
        fast_call_args.push(out_ptr);
        fast_call_args.push(new_locals_ptr);
        fast_call_args.push(ctx.globals_ptr);
        fast_call_args.push(ctx.consts_ptr);
        fast_call_args.push(ctx.vm_ptr);
        fast_call_args.push(ctx.executor_ptr);
        fast_call_args.push(ctx.shutdown_ptr);

        let fast_status = if let Some(callee_ref) = direct_callee {
            let guard = super::argument_tags::guard(ctx.b, callee_chunk, arg_vals.iter().map(|&(_, tag)| tag));
            if let Some(fits) = guard {
                let specialized = ctx.create_block();
                let generic = ctx.create_cold_block();
                let returned = ctx.create_block();
                let result = ctx.b.declare_var(types::I32);
                ctx.b.ins().brif(fits, specialized, &[], generic, &[]);

                ctx.b.switch_to_block(specialized);
                let call = ctx.b.ins().call(callee_ref, &fast_call_args);
                let status = ctx.b.inst_results(call)[0];
                ctx.b.def_var(result, status);
                ctx.b.ins().jump(returned, &[]);

                ctx.b.switch_to_block(generic);
                for (index, &(bits, tag)) in arg_vals.iter().enumerate() {
                    let offset = (index as i32) * 16;
                    ctx.b.ins().store(MemFlags::trusted(), bits, new_locals_ptr, offset);
                    ctx.b.ins().store(MemFlags::trusted(), tag, new_locals_ptr, offset + 8);
                }
                let entry = runtime_entry(ctx, callee_chunk);
                let arguments = [out_ptr, new_locals_ptr, ctx.globals_ptr, ctx.consts_ptr, ctx.vm_ptr, ctx.executor_ptr, ctx.shutdown_ptr];
                let status = call_runtime_entry(ctx, entry, &arguments);
                ctx.b.def_var(result, status);
                ctx.b.ins().jump(returned, &[]);

                ctx.b.switch_to_block(returned);
                ctx.b.use_var(result)
            } else {
                let call = ctx.b.ins().call(callee_ref, &fast_call_args);
                ctx.b.inst_results(call)[0]
            }
        } else {
            call_runtime_entry(ctx, callee_jit_fn.expect("unresolved direct callee must have a runtime entry"), &fast_call_args)
        };

        ctx.b.ins().store(MemFlags::trusted(), cur_depth, ctx.executor_ptr, ctx.call_depth_offset as i32);
        ctx.b.ins().store(MemFlags::trusted(), cur_stack_ptr, ctx.executor_ptr, ctx.stack_ptr_offset as i32);

        ctx.b.def_var(status_var, fast_status);
        ctx.b.ins().jump(join_blk, &[]);

        ctx.b.switch_to_block(join_blk);
        let status = ctx.b.use_var(status_var);
        complete_call(ctx, symbols, dst, status, out_ptr);
    } else {
        let f_idx = ctx.b.ins().iconst(types::I64, func_idx as i64);
        let a_ptr = ctx.b.ins().iadd_imm(ctx.locals_ptr, (base as i64) * 16);
        let a_cnt = ctx.b.ins().iconst(types::I8, arg_count as i64);
        
        let slot_data = cranelift_codegen::ir::StackSlotData::new(cranelift_codegen::ir::StackSlotKind::ExplicitSlot, 16, 8);
        let slot = ctx.b.create_sized_stack_slot(slot_data);
        let out_ptr = ctx.b.ins().stack_addr(types::I64, slot, 0);

        let mut call_args = Vec::new();
        call_args.push(out_ptr);
        call_args.push(f_idx);
        call_args.push(a_ptr);
        call_args.push(a_cnt);
        call_args.push(ctx.executor_ptr);

        ctx.spill_for_call(func_idx);
        ctx.mark_jit_ip();
        let call_inst = ctx.b.ins().call(symbols.xcx_jit_call_recursive, &call_args);
        let status = ctx.b.func.dfg.inst_results(call_inst)[0];
        complete_call(ctx, symbols, dst, status, out_ptr);
    }
}
