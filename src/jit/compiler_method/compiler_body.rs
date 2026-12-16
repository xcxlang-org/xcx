use std::collections::HashMap;

use cranelift::prelude::*;
use cranelift_module::{Linkage, Module};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};

use crate::vm::opcode::{OpCode, Chunk, TypeTag, MethodKind, MethodCallWindow};
use crate::vm::value::Value as VMValue;

use crate::jit::codegen_ctx::CodegenCtx;
use crate::jit::symbols::SymbolRegistry;
use crate::jit::type_inference::analyze_chunk_types;
use crate::jit::analysis::*;
use crate::jit::jit::JIT;
use crate::jit::FUNCTION_ALIGN_BYTES;
use cranelift_codegen as codegen;

use super::CompileOutcome;
use super::PAD_UNIT_BYTES;
use super::ops_arith_cmp::{
    op_add, op_and, op_cast_bool, op_cast_float, op_cast_int, op_cast_string, op_div, op_equal,
    op_greater, op_greater_equal, op_has, op_int_concat, op_less, op_less_equal, op_mod, op_mul,
    op_not, op_not_equal, op_or, op_pow, op_sub, op_unary_neg,
};
use super::ops_collections::{
    op_array_init, op_bool_array_init, op_fiber_create, op_get_index, op_map_init, op_row_get,
    op_set_index, op_set_init, op_set_intersection, op_set_range, op_set_sym_difference,
    op_set_difference, op_set_union, op_table_begin, op_table_init, op_table_init_row,
    op_table_push_row,
};
use super::ops_control::{
    op_array_loop_next, op_call, op_dec_local_loop_prev, op_dec_var_loop_prev, op_halt_alert,
    op_halt_error, op_halt_fatal, op_halt_recover, op_halt_terminate,
    op_inc_local_loop_next, op_inc_var_loop_next, op_jump, op_load_halt_payload,
    op_jump_if, op_loop_next, op_loop_prev, op_method_call, op_method_call_custom,
    op_method_call_named, op_return, op_table_iter, op_wait, op_yield, op_yield_void,
    op_yield_with_target,
};
use super::ops_input::{op_input, op_input_key, op_input_key_wait, op_input_ready};
use super::ops_json_net::{
    op_database_init, op_http_call, op_http_request, op_http_respond, op_http_serve,
    op_json_bind, op_json_bind_local, op_json_fast_get_push, op_json_inject,
    op_json_inject_local, op_json_parse,
};
use super::ops_load_store::{
    op_dec_local, op_dec_var, op_get_member, op_get_var, op_inc_local, op_inc_var, op_load_const,
    op_move, op_set_member, op_set_var, op_str_append_element, op_str_append_local,
    op_str_append_member, op_str_append_var,
};
use super::ops_terminal::{
    op_crypto_hash, op_crypto_token, op_crypto_verify, op_date_from_string, op_date_now, op_env_args, op_env_get,
    op_perf_ms, op_perf_ns, op_perf_us, op_print, op_random_choice, op_random_float, op_random_int,
    op_store_append, op_store_delete, op_store_exists, op_store_glob, op_store_is_dir, op_store_list,
    op_store_mkdir, op_store_read, op_store_size, op_store_unzip, op_store_zip, op_store_zip_files, op_store_write,
    op_terminal_clear, op_terminal_cursor, op_terminal_exit, op_terminal_move, op_terminal_normal,
    op_terminal_raw, op_terminal_run, op_terminal_write, op_typeof,
};

impl JIT {
    pub(super) fn compile_method_impl(
        &mut self,
        func_id_idx: usize,
        self_func_idx: u32,
        chunk: &Chunk,
        constants: &[VMValue],
        functions: &[std::sync::Arc<Chunk>],
        _name: &str,
        is_inner_func: bool,
        inner_func_id: Option<cranelift_module::FuncId>,
        header_pads: &HashMap<usize, u32>,
        final_attempt: bool,
    ) -> Result<CompileOutcome, String> {
        for (ip, op) in chunk.bytecode.iter().enumerate() {
            let (dst, base, arg_count) = match *op {
                OpCode::MethodCall { dst, base, arg_count, .. }
                | OpCode::MethodCallNamed { dst, base, arg_count, .. }
                | OpCode::MethodCallCustom { dst, base, arg_count, .. } => (dst, base, arg_count),
                _ => continue,
            };
            let window = MethodCallWindow::new(base, usize::from(arg_count));
            if window.is_none_or(|window| !window.fits(dst, chunk.max_locals)) {
                return Err(format!("Invalid method argument window at instruction {ip}"));
            }
        }
        self.module.clear_context(&mut self.ctx);

        let mut sig = self.module.make_signature();
        let ptr_type = self.module.target_config().pointer_type();
        if is_inner_func {
            for _ in 0..chunk.arity {
                sig.params.push(AbiParam::new(types::I64));
                sig.params.push(AbiParam::new(types::I64));
            }
            sig.params.push(AbiParam::new(ptr_type));
            sig.params.push(AbiParam::new(ptr_type));
            sig.params.push(AbiParam::new(ptr_type));
            sig.params.push(AbiParam::new(ptr_type));
            sig.params.push(AbiParam::new(ptr_type));
            sig.params.push(AbiParam::new(ptr_type));
            sig.params.push(AbiParam::new(ptr_type));
            sig.returns.push(AbiParam::new(types::I32));
        } else {
            sig.params.push(AbiParam::new(ptr_type));
            sig.params.push(AbiParam::new(ptr_type));
            sig.params.push(AbiParam::new(ptr_type));
            sig.params.push(AbiParam::new(ptr_type));
            sig.params.push(AbiParam::new(ptr_type));
            sig.params.push(AbiParam::new(ptr_type));
            sig.params.push(AbiParam::new(ptr_type));
            sig.returns.push(AbiParam::new(types::I32));
        }

        let func_id = if is_inner_func {
            inner_func_id.unwrap()
        } else {
            self.module.declare_function(
                &format!("method_{}", func_id_idx),
                Linkage::Export,
                &sig,
            ).map_err(|e: cranelift_module::ModuleError| e.to_string())?
        };

        self.ctx.func.signature = sig;

        let local_callee = if let Some(fid) = inner_func_id {
            Some(self.module.declare_func_in_func(fid, &mut self.ctx.func))
        } else if self_func_idx != u32::MAX {
            Some(self.module.declare_func_in_func(func_id, &mut self.ctx.func))
        } else {
            None
        };
        let mut direct_callees = HashMap::new();
        for op in chunk.bytecode.iter() {
            if let OpCode::Call { func_idx, .. } = *op {
                if direct_callees.contains_key(&func_idx) {
                    continue;
                }
                if let Some(callee) = functions.get(func_idx as usize) {
                    let callee_id = callee.id;
                    if let Some(&inner_id) = self.inner_functions.get(&callee_id) {
                        let callee_ref = self.module.declare_func_in_func(inner_id, &mut self.ctx.func);
                        direct_callees.insert(func_idx, callee_ref);
                    }
                }
            }
        }
        let registry = self.symbols.get_or_insert_with(|| SymbolRegistry::new(&mut self.module));
        let symbols = registry.import_in_func(&mut self.module, &mut self.ctx.func);

        let mut builder_ctx = FunctionBuilderContext::new();
        let mut b = FunctionBuilder::new(&mut self.ctx.func, &mut builder_ctx);

        let mut blocks: HashMap<usize, Block> = HashMap::new();
        let mut has_backward = false;

        let entry_block = b.create_block();
        blocks.insert(0, entry_block);

        for (ip, op) in chunk.bytecode.iter().enumerate() {
            let _ = ip;
            match op {
                OpCode::Jump { target } => {
                    if (*target as usize) < ip { has_backward = true; }
                    blocks.entry(*target as usize).or_insert_with(|| b.create_block());
                }
                OpCode::JumpIfFalse { target, .. } | OpCode::JumpIfTrue { target, .. } => {
                    if (*target as usize) < ip { has_backward = true; }
                    blocks.entry(*target as usize).or_insert_with(|| b.create_block());
                }
                OpCode::LoopNext { target, .. } | OpCode::LoopPrev { target, .. } | OpCode::IncLocalLoopNext { target, .. } |
                OpCode::DecLocalLoopPrev { target, .. } |
                OpCode::IncVarLoopNext { target, .. } | OpCode::DecVarLoopPrev { target, .. } | OpCode::ArrayLoopNext { target, .. } |
                OpCode::TableIter { target, .. } => {
                    if (*target as usize) < ip { has_backward = true; }
                    blocks.entry(*target as usize).or_insert_with(|| b.create_block());
                }
                _ => {}
            }
        }

        b.append_block_params_for_function_params(entry_block);
        b.switch_to_block(entry_block);

        let mut backedges: Vec<(usize, usize)> = Vec::new();
        for (ip, op) in chunk.bytecode.iter().enumerate() {
            let t = match op {
                OpCode::Jump { target }
                | OpCode::JumpIfFalse { target, .. }
                | OpCode::JumpIfTrue { target, .. }
                | OpCode::LoopNext { target, .. }
                | OpCode::LoopPrev { target, .. }
                | OpCode::IncLocalLoopNext { target, .. }
                | OpCode::DecLocalLoopPrev { target, .. }
                | OpCode::IncVarLoopNext { target, .. }
                | OpCode::DecVarLoopPrev { target, .. }
                | OpCode::ArrayLoopNext { target, .. }
                | OpCode::TableIter { target, .. } => *target as usize,
                _ => continue,
            };
            if t < ip {
                backedges.push((t, ip));
            }
        }
        backedges.sort_unstable();
        let mut spans: Vec<(usize, usize)> = Vec::new();
        for &(s, e) in &backedges {
            match spans.last_mut() {
                Some(last) if s <= last.1 => {
                    last.1 = last.1.max(e);
                }
                _ => spans.push((s, e)),
            }
        }

        struct LoopPlan {
            start: usize,
            end: usize,
            writeback: bool,
            globals: Vec<u32>,
        }
        let callee_writes = crate::jit::analysis::analyze_global_slot_writes(functions);
        let callee_accesses = crate::jit::analysis::analyze_global_slot_accesses(functions);
        let mut plans: Vec<LoopPlan> = Vec::new();
        for &(s, e) in &spans {
            let mut pure = true;
            let mut isolated_calls = true;
            let mut reentrant = false;
            let mut unknown_call = false;
            let mut used: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
            let mut defs: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
            let mut call_writes: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
            let mut call_accesses: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
            for ip in s..=e {
                match &chunk.bytecode[ip] {
                    OpCode::Call { func_idx, .. } => {
                        pure = false;
                        match callee_accesses.get(*func_idx as usize).and_then(Option::as_ref) {
                            Some(slots) => call_accesses.extend(slots.iter().copied()),
                            None => isolated_calls = false,
                        }
                        match callee_writes.get(*func_idx as usize) {
                            Some(w) => {
                                call_writes.extend(w.iter().copied());
                            }
                            None => unknown_call = true,
                        }
                    }
                    OpCode::Yield { .. } | OpCode::YieldWithTarget { .. } | OpCode::Wait { .. } => {
                        pure = false;
                        reentrant = true;
                    }
                    OpCode::MethodCall { kind, .. }
                        if matches!(kind, MethodKind::Run | MethodKind::Next) =>
                    {
                        pure = false;
                        reentrant = true;
                    }
                    OpCode::MethodCall { .. } => isolated_calls = false,
                    OpCode::Move { .. }
                    | OpCode::LoadConst { .. }
                    | OpCode::Add { .. }
                    | OpCode::Sub { .. }
                    | OpCode::Mul { .. }
                    | OpCode::Div { .. }
                    | OpCode::Mod { .. }
                    | OpCode::Equal { .. }
                    | OpCode::NotEqual { .. }
                    | OpCode::Greater { .. }
                    | OpCode::Less { .. }
                    | OpCode::GreaterEqual { .. }
                    | OpCode::LessEqual { .. }
                    | OpCode::And { .. }
                    | OpCode::Or { .. }
                    | OpCode::Has { .. }
                    | OpCode::Not { .. }
                    | OpCode::Neg { .. }
                    | OpCode::IntConcat { .. }
                    | OpCode::CastInt { .. }
                    | OpCode::CastFloat { .. }
                    | OpCode::CastBool { .. }
                    | OpCode::Typeof { .. }
                    | OpCode::IncLocal { .. }
                    | OpCode::DecLocal { .. }
                    | OpCode::GetVar { .. }
                    | OpCode::SetVar { .. }
                    | OpCode::IncVar { .. }
                    | OpCode::DecVar { .. }
                    | OpCode::Jump { .. }
                    | OpCode::JumpIfFalse { .. }
                    | OpCode::JumpIfTrue { .. }
                    | OpCode::LoopNext { .. }
                    | OpCode::LoopPrev { .. }
                    | OpCode::IncLocalLoopNext { .. }
                    | OpCode::DecLocalLoopPrev { .. }
                    | OpCode::IncVarLoopNext { .. }
                    | OpCode::DecVarLoopPrev { .. } => {}
                    _ => {
                        pure = false;
                        isolated_calls = false;
                    }
                }
                match &chunk.bytecode[ip] {
                    OpCode::GetVar { idx, .. } => {
                        used.insert(*idx);
                    }
                    OpCode::JsonBind { idx, .. } => {
                        used.insert(*idx);
                        defs.insert(*idx);
                    }
                    OpCode::SetVar { idx, .. }
                    | OpCode::IncVar { idx }
                    | OpCode::DecVar { idx }
                    | OpCode::StrAppendVar { var_idx: idx, .. }
                    | OpCode::IncVarLoopNext { g_idx: idx, .. }
                    | OpCode::DecVarLoopPrev { g_idx: idx, .. } => {
                        used.insert(*idx);
                        defs.insert(*idx);
                    }
                    _ => {}
                }
            }
            if used.is_empty() {
                continue;
            }
            if pure || (isolated_calls && !reentrant && !unknown_call && used.is_disjoint(&call_accesses)) {
                plans.push(LoopPlan {
                    start: s,
                    end: e,
                    writeback: true,
                    globals: used.into_iter().collect(),
                });
            } else if !reentrant && !unknown_call {
                let hoisted: Vec<u32> = used
                    .iter()
                    .copied()
                    .filter(|g| !defs.contains(g) && !call_writes.contains(g))
                    .collect();
                if !hoisted.is_empty() {
                    plans.push(LoopPlan { start: s, end: e, writeback: false, globals: hoisted });
                }
            }
        }
        let mut promo_preheaders: HashMap<usize, Block> = HashMap::new();
        let mut preheader_blocks: Vec<Block> = Vec::new();
        for plan in &plans {
            let ph = b.create_block();
            promo_preheaders.insert(plan.start, ph);
            preheader_blocks.push(ph);
        }

        let arg_vals = b.block_params(entry_block).to_vec();
        let out_ptr = if is_inner_func { arg_vals[chunk.arity * 2] } else { arg_vals[0] };
        let locals_ptr = if is_inner_func { arg_vals[chunk.arity * 2 + 1] } else { arg_vals[1] };
        let globals_ptr = if is_inner_func { arg_vals[chunk.arity * 2 + 2] } else { arg_vals[2] };
        let consts_ptr = if is_inner_func { arg_vals[chunk.arity * 2 + 3] } else { arg_vals[3] };
        let vm_ptr = if is_inner_func { arg_vals[chunk.arity * 2 + 4] } else { arg_vals[4] };
        let executor_ptr = if is_inner_func { arg_vals[chunk.arity * 2 + 5] } else { arg_vals[5] };
        let shutdown_ptr = if is_inner_func { arg_vals[chunk.arity * 2 + 6] } else { arg_vals[6] };

        let mut initial_types = crate::jit::type_inference::infer_param_types(&chunk.bytecode, chunk.arity, constants);
        let seed_arity = chunk.arity.min(initial_types.len());
        initial_types[..seed_arity].fill(TypeTag::Unknown);
        if is_inner_func {
            for (index, &ty) in chunk.param_types.iter().take(seed_arity).enumerate() {
                if crate::jit::type_inference::runtime_value_tag(ty).is_some() {
                    initial_types[index] = ty;
                }
            }
        }

        {
            let (call_depth_offset, stack_ptr_offset, halt_pending_offset, jit_span_info_offset) = crate::jit::codegen_ctx::executor_field_offsets();

            let mut ctx = CodegenCtx::new(
                &mut b, out_ptr, locals_ptr, globals_ptr, consts_ptr,
                vm_ptr, executor_ptr, shutdown_ptr,
                0, chunk.max_locals, blocks.clone(),
                self_func_idx,
                local_callee,
                call_depth_offset,
                stack_ptr_offset,
                halt_pending_offset,
                jit_span_info_offset,
                &chunk.spans,
            );
            ctx.set_functions(functions);
            ctx.global_accesses = Some(&callee_accesses);
            ctx.direct_callees = direct_callees;
            ctx.span_entry_blocks = promo_preheaders.clone();
            ctx.is_inner_func = is_inner_func;
            ctx.arity = chunk.arity;
            ctx.can_halt = compute_can_halt(self_func_idx, &chunk.bytecode, functions);
            ctx.chunk_touches_executor_stack =
                crate::jit::analysis::chunk_touches_executor_stack(&chunk.bytecode, self_func_idx);

            let used_locals = analyze_chunk_locals(&chunk.bytecode);

            let read_locals = analyze_chunk_read_locals(&chunk.bytecode);
            ctx.set_read_locals(&read_locals);
            ctx.live_locals = analyze_live_locals(&chunk.bytecode);

            let bool_array_hints = analyze_bool_array_regs(&chunk.bytecode, constants);

            let self_ret_type = match &chunk.ret_default {
                Some(v) => crate::jit::type_inference::value_tag_to_type_tag(v.tag),
                None => TypeTag::Unknown,
            };
            let (inferred_types, uses_heap) = analyze_chunk_types(&chunk.bytecode, constants, Some(&initial_types), chunk.arity, self_func_idx, self_ret_type, &bool_array_hints);
            ctx.scalar_locals = analyze_scalar_locals(&chunk.bytecode, constants, chunk.arity, &inferred_types);
            ctx.scalar_lifetimes = analyze_scalar_lifetimes(&chunk.bytecode, constants, chunk.arity, &inferred_types);
            if !chunk.is_fiber && chunk.halt_pads.is_empty() {
                ctx.nonnegative_remainders = analyze_nonnegative_remainders(&chunk.bytecode, constants, &inferred_types);
            }

            chunk.uses_heap.store(uses_heap, std::sync::atomic::Ordering::Release);
            let global_ints = analyze_global_int_regs(&chunk.bytecode, constants);
            ctx.set_global_int_regs(global_ints.clone());
            let may_contain_ptr = analyze_heap_capable_regs(&chunk.bytecode, chunk.arity as usize, &global_ints, constants, &inferred_types);
            ctx.set_may_contain_ptr(may_contain_ptr);

            ctx.set_reg_types_per_ip(inferred_types.clone());
            ctx.uses_heap = uses_heap;

            if is_inner_func {
                for i in 0..chunk.arity {
                    let bits = arg_vals[i * 2];
                    let tag = chunk.param_types.get(i)
                        .and_then(|&ty| crate::jit::type_inference::runtime_value_tag(ty))
                        .map(|tag| ctx.b.ins().iconst(types::I64, tag as i64))
                        .unwrap_or(arg_vals[i * 2 + 1]);
                    ctx.def_local(i as u8, bits, tag);
                }
            }

            let mut filtered_locals = Vec::new();
            for &reg in &used_locals {
                if !is_inner_func || (reg as usize) >= chunk.arity {
                    filtered_locals.push(reg);
                }
            }
            let needs_init_vec = analyze_chunk_locals_init(&chunk.bytecode, chunk.arity as u8);
            let mut needs_init: std::collections::HashSet<u8> = needs_init_vec.into_iter().collect();
            if !is_inner_func {
                for i in 0..chunk.arity as u8 {
                    needs_init.insert(i);
                }
            }
            ctx.preload_locals(&filtered_locals, &needs_init);

            let used_globals = analyze_chunk_globals(&chunk.bytecode);

            let mut terminated = false;

            for (ip, op) in chunk.bytecode.iter().enumerate() {
                if ip > 0 {
                    if let Some(&ph) = promo_preheaders.get(&ip) {
                        if !terminated {
                            ctx.leave_spans_before_branch(ip);
                            ctx.emit_alignment_pad(
                                *header_pads.get(&ip).unwrap_or(&0) as usize,
                                &used_globals,
                            );
                            ctx.b.ins().jump(ph, &[]);
                        }
                        ctx.b.switch_to_block(ph);
                        if let Some(plan) = plans.iter().find(|p| p.start == ip) {
                            ctx.push_promotion((plan.start, plan.end), plan.writeback);
                            for &g in &plan.globals {
                                ctx.promote_global(g);
                            }
                        }
                        let header = blocks[&ip];
                        ctx.b.ins().jump(header, &[]);
                        ctx.b.switch_to_block(header);
                        ctx.clear_block_state(false);
                        terminated = false;
                    } else if !terminated {
                        if let Some(&block) = blocks.get(&ip) {
                            ctx.leave_spans_before_branch(ip);
                            ctx.emit_alignment_pad(
                                *header_pads.get(&ip).unwrap_or(&0) as usize,
                                &used_globals,
                            );
                            ctx.b.ins().jump(block, &[]);
                            ctx.b.switch_to_block(block);
                            ctx.clear_block_state(false);
                            terminated = false;
                        }
                    } else if let Some(&block) = blocks.get(&ip) {
                        ctx.b.switch_to_block(block);
                        ctx.leave_spans_before_branch(ip);
                        ctx.clear_block_state(false);
                        terminated = false;
                    }
                }
                if terminated { continue; }
                ctx.update_current_reg_types(ip);
                ctx.current_ip = ip;

                match *op {
                    OpCode::LoadConst { dst, idx } => op_load_const(&mut ctx, &symbols, dst, idx, constants),
                    OpCode::Move { dst, src } => op_move(&mut ctx, &symbols, dst, src),
                    OpCode::Add { dst, src1, src2 } => op_add(&mut ctx, &symbols, dst, src1, src2),
                    OpCode::Sub { dst, src1, src2 } => op_sub(&mut ctx, &symbols, dst, src1, src2),
                    OpCode::Mul { dst, src1, src2 } => op_mul(&mut ctx, &symbols, dst, src1, src2),
                    OpCode::Div { dst, src1, src2 } => op_div(&mut ctx, &symbols, dst, src1, src2),
                    OpCode::Mod { dst, src1, src2 } => op_mod(&mut ctx, &symbols, dst, src1, src2),
                    OpCode::Pow { dst, src1, src2 } => op_pow(&mut ctx, &symbols, dst, src1, src2),
                    OpCode::Neg { dst, src } => op_unary_neg(&mut ctx, &symbols, dst, src),
                    OpCode::IncLocal { reg } => op_inc_local(&mut ctx, reg),
                    OpCode::DecLocal { reg } => op_dec_local(&mut ctx, reg),
                    OpCode::GetVar { dst, idx } => op_get_var(&mut ctx, &symbols, dst, idx, &chunk.bytecode, &inferred_types, ip),
                    OpCode::SetVar { idx, src } => op_set_var(&mut ctx, &symbols, idx, src),
                    OpCode::StrAppendVar { var_idx, src } => op_str_append_var(&mut ctx, &symbols, var_idx, src),
                    OpCode::StrAppendLocal { local_idx, src } => op_str_append_local(&mut ctx, &symbols, local_idx, src),
                    OpCode::Equal { dst, src1, src2 } => op_equal(&mut ctx, &symbols, dst, src1, src2, 0),
                    OpCode::NotEqual { dst, src1, src2 } => op_not_equal(&mut ctx, &symbols, dst, src1, src2, 1),
                    OpCode::Greater { dst, src1, src2 } => op_greater(&mut ctx, &symbols, dst, src1, src2, 2),
                    OpCode::Less { dst, src1, src2 } => op_less(&mut ctx, &symbols, dst, src1, src2, 3),
                    OpCode::GreaterEqual { dst, src1, src2 } => op_greater_equal(&mut ctx, &symbols, dst, src1, src2, 4),
                    OpCode::LessEqual { dst, src1, src2 } => op_less_equal(&mut ctx, &symbols, dst, src1, src2, 5),
                    OpCode::IntConcat { dst, src1, src2 } => op_int_concat(&mut ctx, &symbols, dst, src1, src2),
                    OpCode::CastInt { dst, src } => op_cast_int(&mut ctx, &symbols, dst, src),
                    OpCode::CastFloat { dst, src } => op_cast_float(&mut ctx, &symbols, dst, src),
                    OpCode::CastString { dst, src } => op_cast_string(&mut ctx, &symbols, dst, src),
                    OpCode::Print { src } => op_print(&mut ctx, &symbols, src),
                    OpCode::Jump { target } => op_jump(&mut ctx, &blocks, target, &mut terminated),
                    OpCode::JumpIfFalse { src, target } => op_jump_if(&mut ctx, &symbols, &blocks, src, target, false),
                    OpCode::JumpIfTrue { src, target } => op_jump_if(&mut ctx, &symbols, &blocks, src, target, true),
                    OpCode::Call { dst, func_idx, base, arg_count } => op_call(&mut ctx, &symbols, dst, func_idx, base, arg_count),
                    OpCode::Return { src } => op_return(&mut ctx, &symbols, Some(src), &mut terminated),
                    OpCode::ReturnVoid => op_return(&mut ctx, &symbols, None, &mut terminated),
                    OpCode::Yield { src } => op_yield(&mut ctx, src),
                    OpCode::YieldWithTarget { dst, src } => op_yield_with_target(&mut ctx, &symbols, dst, src),
                    OpCode::YieldVoid => op_yield_void(&mut ctx, &symbols, ip + 1, &mut terminated),
                    OpCode::Wait { src } => op_wait(&mut ctx, &symbols, src),
                    OpCode::MethodCall { dst, kind, base, arg_count } => op_method_call(&mut ctx, &symbols, dst, kind, base, arg_count),
                    OpCode::MethodCallNamed { dst, kind, base, arg_count, names_idx } => op_method_call_named(&mut ctx, &symbols, dst, kind, base, arg_count, names_idx, constants),
                    OpCode::GetIndex { dst, container, index } => op_get_index(&mut ctx, &symbols, dst, container, index),
                    OpCode::SetIndex { container, index, src } => op_set_index(&mut ctx, &symbols, container, index, src),
                    OpCode::JsonParse { dst, src } => op_json_parse(&mut ctx, &symbols, dst, src),
                    OpCode::MailTemplate { dst, source, data, operation } => super::ops_mail::op_mail_template(&mut ctx, &symbols, dst, source, data, operation),
                    OpCode::MailInit { dst, base, fields, declaration } => super::ops_mail::op_mail_init(&mut ctx, &symbols, dst, base, fields, declaration),
                    OpCode::MailSend { dst, receiver, base, fields } => super::ops_mail::op_mail_send(&mut ctx, &symbols, dst, receiver, base, fields),
                    OpCode::JsonFastGetPush { json_src, path_src, val_src } => op_json_fast_get_push(&mut ctx, &symbols, json_src, path_src, val_src),
                    OpCode::JsonBind { idx, json_src, path_src } => op_json_bind(&mut ctx, &symbols, idx, json_src, path_src),
                    OpCode::JsonBindLocal { dst, json_src, path_src } => op_json_bind_local(&mut ctx, &symbols, dst, json_src, path_src),
                    OpCode::DateNow { dst } => op_date_now(&mut ctx, &symbols, dst),
                    OpCode::DateFromString { dst, src, fmt_src, has_fmt } => op_date_from_string(&mut ctx, &symbols, dst, src, fmt_src, has_fmt),
                    OpCode::PerfMs { dst } => op_perf_ms(&mut ctx, &symbols, dst),
                    OpCode::PerfUs { dst } => op_perf_us(&mut ctx, &symbols, dst),
                    OpCode::PerfNs { dst } => op_perf_ns(&mut ctx, &symbols, dst),
                    OpCode::CastBool { dst, src } => op_cast_bool(&mut ctx, &symbols, dst, src),
                    OpCode::LoopNext { reg, limit_reg, target } => op_loop_next(&mut ctx, &symbols, &blocks, reg, limit_reg, target),
                    OpCode::LoopPrev { reg, limit_reg, target } => op_loop_prev(&mut ctx, &symbols, &blocks, reg, limit_reg, target),
                    OpCode::IncLocalLoopNext { inc_reg, reg, limit_reg, target } => op_inc_local_loop_next(&mut ctx, &symbols, &blocks, inc_reg, reg, limit_reg, target),
                    OpCode::DecLocalLoopPrev { dec_reg, reg, limit_reg, target } => op_dec_local_loop_prev(&mut ctx, &symbols, &blocks, dec_reg, reg, limit_reg, target),
                    OpCode::IncVar { idx } => op_inc_var(&mut ctx, &symbols, idx),
                    OpCode::DecVar { idx } => op_dec_var(&mut ctx, &symbols, idx),
                    OpCode::IncVarLoopNext { g_idx, reg, limit_reg, target } => op_inc_var_loop_next(&mut ctx, &symbols, &blocks, g_idx, reg, limit_reg, target),
                    OpCode::DecVarLoopPrev { g_idx, reg, limit_reg, target } => op_dec_var_loop_prev(&mut ctx, &symbols, &blocks, g_idx, reg, limit_reg, target),
                    OpCode::ArrayLoopNext { idx_reg, size_reg, target } => op_array_loop_next(&mut ctx, &symbols, &blocks, idx_reg, size_reg, target),
                    OpCode::TableIter { tbl_reg, idx_reg, row_reg, limit_reg, target } => op_table_iter(&mut ctx, &symbols, &blocks, tbl_reg, idx_reg, row_reg, limit_reg, target),
                    OpCode::HaltAlert { src } => op_halt_alert(&mut ctx, &symbols, src),
                    OpCode::HaltError { src } => op_halt_error(&mut ctx, &symbols, src, &mut terminated),
                    OpCode::HaltFatal { src, code_src } => op_halt_fatal(&mut ctx, &symbols, src, code_src, &mut terminated),
                    OpCode::LoadHaltPayload { dst } => op_load_halt_payload(&mut ctx, &symbols, dst),
                    OpCode::HaltRecover => op_halt_recover(&mut ctx, &symbols),
                    OpCode::HaltTerminate => op_halt_terminate(&mut ctx, &symbols, &mut terminated),
                    OpCode::Typeof { dst, src } => op_typeof(&mut ctx, &symbols, dst, src),
                    OpCode::StoreRead { dst, base } => op_store_read(&mut ctx, &symbols, dst, base),
                    OpCode::StoreWrite { dst, base } => op_store_write(&mut ctx, &symbols, dst, base),
                    OpCode::StoreAppend { dst, base } => op_store_append(&mut ctx, &symbols, dst, base),
                    OpCode::StoreExists { dst, base } => op_store_exists(&mut ctx, &symbols, dst, base),
                    OpCode::StoreDelete { dst, base } => op_store_delete(&mut ctx, &symbols, dst, base),
                    OpCode::StoreList { dst, base } => op_store_list(&mut ctx, &symbols, dst, base),
                    OpCode::StoreIsDir { dst, base } => op_store_is_dir(&mut ctx, &symbols, dst, base),
                    OpCode::StoreSize { dst, base } => op_store_size(&mut ctx, &symbols, dst, base),
                    OpCode::StoreMkdir { dst, base } => op_store_mkdir(&mut ctx, &symbols, dst, base),
                    OpCode::StoreGlob { dst, base } => op_store_glob(&mut ctx, &symbols, dst, base),
                    OpCode::StoreZip { dst, base } => op_store_zip(&mut ctx, &symbols, dst, base),
                    OpCode::StoreZipFiles { dst, paths, target } => op_store_zip_files(&mut ctx, &symbols, dst, paths, target),
                    OpCode::StoreUnzip { dst, base } => op_store_unzip(&mut ctx, &symbols, dst, base),
                    OpCode::Input { dst, ty } => op_input(&mut ctx, &symbols, dst, ty),
                    OpCode::InputKey { dst } => op_input_key(&mut ctx, &symbols, dst),
                    OpCode::InputKeyWait { dst } => op_input_key_wait(&mut ctx, &symbols, dst),
                    OpCode::InputReady { dst } => op_input_ready(&mut ctx, &symbols, dst),
                    OpCode::JsonInject { table_idx, json_src, mapping_src } => op_json_inject(&mut ctx, &symbols, table_idx, json_src, mapping_src),
                    OpCode::JsonInjectLocal { table_reg, json_src, mapping_src } => op_json_inject_local(&mut ctx, &symbols, table_reg, json_src, mapping_src),
                    OpCode::TableBegin { dst, skeleton_idx } => op_table_begin(&mut ctx, &symbols, dst, skeleton_idx),
                    OpCode::TableInitRow { tbl_dst, base, col_count: _ } => op_table_init_row(&mut ctx, &symbols, tbl_dst, base),
                    OpCode::DatabaseInit { dst, engine_src, path_src, options_base_reg, table_count } => op_database_init(&mut ctx, &symbols, dst, engine_src, path_src, options_base_reg, table_count),
                    OpCode::GetMember { dst, container, name_idx } => op_get_member(&mut ctx, &symbols, dst, container, name_idx, constants),
                    OpCode::SetMember { container, name_idx, src } => op_set_member(&mut ctx, &symbols, container, name_idx, src, constants),
                    OpCode::StrAppendMember { container, name_idx, src } => op_str_append_member(&mut ctx, &symbols, container, name_idx, src, constants),
                    OpCode::StrAppendElement { container, index, src } => op_str_append_element(&mut ctx, &symbols, container, index, src),
                    OpCode::TablePushRow { tbl_reg, row_reg } => op_table_push_row(&mut ctx, &symbols, tbl_reg, row_reg),
                    OpCode::RowGet { dst, row_reg, col_idx } => op_row_get(&mut ctx, &symbols, dst, row_reg, col_idx),
                    OpCode::EnvGet { dst, src } => op_env_get(&mut ctx, &symbols, dst, src),
                    OpCode::EnvArgs { dst } => op_env_args(&mut ctx, &symbols, dst),
                    OpCode::CryptoHash { dst, pass_src, alg_src } => op_crypto_hash(&mut ctx, &symbols, dst, pass_src, alg_src),
                    OpCode::CryptoVerify { dst, pass_src, hash_src, alg_src } => op_crypto_verify(&mut ctx, &symbols, dst, pass_src, hash_src, alg_src),
                    OpCode::CryptoToken { dst, len_src } => op_crypto_token(&mut ctx, &symbols, dst, len_src),
                    OpCode::RandomChoice { dst, src } => op_random_choice(&mut ctx, &symbols, dst, src),
                    OpCode::RandomInt { dst, min, max, step, has_step } => op_random_int(&mut ctx, &symbols, dst, min, max, step, has_step),
                    OpCode::RandomFloat { dst, min, max, step, has_step } => op_random_float(&mut ctx, &symbols, dst, min, max, step, has_step),
                    OpCode::SetRange { dst, start, end, step, has_step } => op_set_range(&mut ctx, &symbols, dst, start, end, step, has_step),
                    OpCode::And { dst, src1, src2 } => op_and(&mut ctx, dst, src1, src2),
                    OpCode::Or { dst, src1, src2 } => op_or(&mut ctx, dst, src1, src2),
                    OpCode::Not { dst, src } => op_not(&mut ctx, dst, src),
                    OpCode::Has { dst, src1, src2 } => op_has(&mut ctx, &symbols, dst, src1, src2),
                    OpCode::ArrayInit { dst, base, count } => op_array_init(&mut ctx, &symbols, dst, base, count),
                    OpCode::BoolArrayInit { dst } => op_bool_array_init(&mut ctx, &symbols, dst),
                    OpCode::FiberCreate { dst, func_idx, base, arg_count } => op_fiber_create(&mut ctx, &symbols, dst, func_idx, base, arg_count),
                    OpCode::SetInit { dst, base, count } => op_set_init(&mut ctx, &symbols, dst, base, count),
                    OpCode::SetUnion { dst, src1, src2 } => op_set_union(&mut ctx, &symbols, dst, src1, src2),
                    OpCode::SetIntersection { dst, src1, src2 } => op_set_intersection(&mut ctx, &symbols, dst, src1, src2),
                    OpCode::SetDifference { dst, src1, src2 } => op_set_difference(&mut ctx, &symbols, dst, src1, src2),
                    OpCode::SetSymDifference { dst, src1, src2 } => op_set_sym_difference(&mut ctx, &symbols, dst, src1, src2),
                    OpCode::MapInit { dst, base, count } => op_map_init(&mut ctx, &symbols, dst, base, count),
                    OpCode::TableInit { dst, skeleton_idx, base, row_count, col_count } => op_table_init(&mut ctx, &symbols, dst, skeleton_idx, base, row_count, col_count),
                    OpCode::MethodCallCustom { dst, method_name_idx, base, arg_count } => op_method_call_custom(&mut ctx, &symbols, dst, method_name_idx, base, arg_count, constants),
                    OpCode::HttpCall { dst, method_idx, url_src, body_src } => op_http_call(&mut ctx, &symbols, dst, method_idx, url_src, body_src),
                    OpCode::HttpRequest { dst, arg_src } => op_http_request(&mut ctx, &symbols, dst, arg_src),
                    OpCode::HttpServe { func_idx, port_src, host_src, workers_src, max_body_src, routes_src, hooks_src } => op_http_serve(&mut ctx, &symbols, func_idx, port_src, host_src, workers_src, max_body_src, routes_src, hooks_src),
                    OpCode::HttpRespond { dst, status_src, body_src, headers_src } => op_http_respond(&mut ctx, &symbols, dst, status_src, body_src, headers_src),
                    OpCode::TerminalWrite { dst, src } => op_terminal_write(&mut ctx, &symbols, dst, src),
                    OpCode::TerminalClear { dst } => op_terminal_clear(&mut ctx, &symbols, dst),
                    OpCode::TerminalRaw { dst } => op_terminal_raw(&mut ctx, &symbols, dst),
                    OpCode::TerminalNormal { dst } => op_terminal_normal(&mut ctx, &symbols, dst),
                    OpCode::TerminalCursor { dst, on } => op_terminal_cursor(&mut ctx, &symbols, dst, on),
                    OpCode::TerminalMove { dst, x_src, y_src } => op_terminal_move(&mut ctx, &symbols, dst, x_src, y_src),
                    OpCode::TerminalExit { dst } => op_terminal_exit(&mut ctx, &symbols, dst),
                    OpCode::TerminalRun { dst, cmd_src } => op_terminal_run(&mut ctx, &symbols, dst, cmd_src),
                    _ => {
                        return Err(format!("Unsupported opcode for compile_method: {:?}", op));
                    }
                }

                if plans.iter().any(|p| p.end == ip) {
                    if terminated {
                        ctx.discard_promotion();
                    } else {
                        ctx.pop_promotion_storeback();
                    }
                }
            }

            let end_ip = chunk.bytecode.len();
            if let Some(&block) = blocks.get(&end_ip) {
                if !terminated {
                    ctx.b.ins().jump(block, &[]);
                }
                ctx.b.switch_to_block(block);
                ctx.clear_block_state(false);
                terminated = false;
            }

            if !terminated {
                ctx.update_current_reg_types(end_ip);
                op_return(&mut ctx, &symbols, None, &mut terminated);
            }

            let mut ordered_blocks: Vec<_> = blocks.iter().collect();
            ordered_blocks.sort_unstable_by_key(|(ip, _)| **ip);
            for (_, &block) in ordered_blocks {
                ctx.b.seal_block(block);
            }
            for &block in &ctx.created_blocks {
                ctx.b.seal_block(block);
            }
            for &block in &preheader_blocks {
                ctx.b.seal_block(block);
            }
        };
        b.finalize();

        if has_backward && (!final_attempt || std::env::var_os("XCX_JIT_DUMP_VCODE").is_some()) {
            let preferred_alignment = self.module.isa().function_alignment().preferred as usize;
            let snapshot = self.ctx.func.clone();
            let mut probe = codegen::Context::for_function(snapshot);
            if probe.compile(&*self.probe_isa, &mut Default::default()).is_ok() {
                if let Some(cc) = probe.compiled_code() {
                    let mut bc_headers: Vec<usize> = Vec::new();
                    for (ip, op) in chunk.bytecode.iter().enumerate() {
                        let target = match *op {
                            OpCode::Jump { target }
                            | OpCode::JumpIfFalse { target, .. }
                            | OpCode::JumpIfTrue { target, .. }
                            | OpCode::LoopNext { target, .. }
                            | OpCode::LoopPrev { target, .. }
                            | OpCode::IncLocalLoopNext { target, .. }
                            | OpCode::DecLocalLoopPrev { target, .. }
                            | OpCode::IncVarLoopNext { target, .. }
                            | OpCode::DecVarLoopPrev { target, .. }
                            | OpCode::ArrayLoopNext { target, .. }
                            | OpCode::TableIter { target, .. } => Some(target as usize),
                            _ => None,
                        };
                        if let Some(t) = target {
                            if t <= ip && blocks.contains_key(&t) {
                                bc_headers.push(t);
                            }
                        }
                    }
                    bc_headers.sort_unstable();
                    bc_headers.dedup();
                    let mach_headers = native_loop_headers(&cc.bb_starts, &cc.bb_edges);

                    if std::env::var_os("XCX_JIT_DUMP_VCODE").is_some() {
                        eprintln!("[JIT layout] {} headers={:?} offsets={:?} padding={:?}", _name, bc_headers, mach_headers, header_pads);
                    }

                    if bc_headers.len() == mach_headers.len() {
                        let mut new_pads = header_pads.clone();
                        let mut shift: usize = 0;
                        let mut changed = false;
                        for (&bc_ip, &to_off) in bc_headers.iter().zip(mach_headers.iter()) {
                            let loop_end = backedges.iter()
                                .filter(|&&(start, _)| start == bc_ip)
                                .map(|&(_, end)| end)
                                .max()
                                .unwrap_or(bc_ip);
                            let nested = backedges.iter()
                                .any(|&(start, end)| start < bc_ip && end >= loop_end);
                            let loop_align_bytes = if nested {
                                preferred_alignment.max(FUNCTION_ALIGN_BYTES as usize)
                            } else {
                                preferred_alignment
                            };
                            let phase = (to_off + shift) % loop_align_bytes;
                            let cur = *new_pads.get(&bc_ip).unwrap_or(&0);
                            let tol = if cur == 0 { PAD_UNIT_BYTES } else { loop_align_bytes / 2 };
                            if phase < tol { continue; }
                            if !has_fallthrough_pad_site(&chunk.bytecode, bc_ip) { continue; }
                            let need = loop_align_bytes - phase;
                            let extra = (need + PAD_UNIT_BYTES - 1) / PAD_UNIT_BYTES;
                            new_pads.insert(bc_ip, cur + extra as u32);
                            shift += extra * PAD_UNIT_BYTES;
                            changed = true;
                        }
                        if changed && !final_attempt {
                            return Ok(CompileOutcome::Retry(new_pads));
                        }
                    }
                }
            }
        }

        if std::env::var_os("XCX_JIT_DUMP_VCODE").is_some() {
            self.ctx.set_disasm(true);
        }
        if let Err(errors) = self.module.define_function(func_id, &mut self.ctx) {
            let _ = errors;
            return Err(format!("{:#?}", errors));
        }

        crate::jit::codegen_ctx::CodegenCtx::dump_vcode(
            &format!("method_{}", func_id_idx),
            &self.ctx,
        );
        self.module.clear_context(&mut self.ctx);

        if is_inner_func {
            Ok(CompileOutcome::Defined(std::ptr::null()))
        } else {
            if let Err(e) = self.module.finalize_definitions() {
                eprintln!("[JIT] Error finalizing definitions: {:?}", e);
                return Err(e.to_string());
            }
            Ok(CompileOutcome::Defined(self.module.get_finalized_function(func_id) as *const std::ffi::c_void))
        }
    }
}

fn has_fallthrough_pad_site(bytecode: &[OpCode], ip: usize) -> bool {
    if ip == 0 || ip >= bytecode.len() {
        return false;
    }
    !matches!(
        bytecode[ip - 1],
        OpCode::Jump { .. }
            | OpCode::Return { .. }
            | OpCode::ReturnVoid
            | OpCode::HaltError { .. }
            | OpCode::HaltFatal { .. }
            | OpCode::HaltTerminate
    )
}

fn compute_can_halt(
    self_func_idx: u32,
    bytecode: &[OpCode],
    functions: &[std::sync::Arc<Chunk>],
) -> bool {
    fn scan_local(
        bytecode: &[OpCode],
        call_targets: &mut Vec<u32>,
        _functions: &[std::sync::Arc<Chunk>],
    ) -> bool {
        for op in bytecode {
            match op {
                OpCode::HaltError { .. } | OpCode::HaltFatal { .. } => return true,
                OpCode::MethodCall { .. }
                | OpCode::MethodCallNamed { .. }
                | OpCode::MethodCallCustom { .. }
                | OpCode::GetMember { .. } => return true,
                OpCode::Div { .. } | OpCode::Mod { .. } => return true,
                OpCode::JsonFastGetPush { .. } | OpCode::DatabaseInit { .. } => return true,
                OpCode::JsonBind { .. } | OpCode::JsonBindLocal { .. } => return true,
                OpCode::JsonParse { .. }
                | OpCode::MailTemplate { .. }
                | OpCode::MailInit { .. }
                | OpCode::MailSend { .. }
                | OpCode::HttpCall { .. }
                | OpCode::HttpRequest { .. } => return true,
                OpCode::EnvGet { .. } => return true,
                OpCode::TerminalRaw { .. } | OpCode::TerminalMove { .. } => return true,
                OpCode::StoreRead { .. }
                | OpCode::StoreWrite { .. }
                | OpCode::StoreAppend { .. }
                | OpCode::StoreExists { .. }
                | OpCode::StoreZipFiles { .. }
                | OpCode::StoreDelete { .. } => return true,
                OpCode::Call { func_idx, .. } => call_targets.push(*func_idx),
                _ => {}
            }
        }
        false
    }

    let mut call_targets: Vec<u32> = Vec::new();
    if scan_local(bytecode, &mut call_targets, functions) {
        return true;
    }

    let mut visited = vec![false; functions.len().max(1)];
    let mut work = call_targets;
    while let Some(f) = work.pop() {
        let f = f as usize;
        if f >= functions.len() || visited[f] {
            continue;
        }
        visited[f] = true;
        let mut targets: Vec<u32> = Vec::new();
        if scan_local(&functions[f].bytecode, &mut targets, functions) {
            return true;
        }
        work.extend(targets);
    }
    let _ = self_func_idx;
    false
}
