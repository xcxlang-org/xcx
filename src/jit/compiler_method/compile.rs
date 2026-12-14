use std::collections::HashMap;

use cranelift::prelude::*;
use cranelift_module::{Linkage, Module};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};

use crate::vm::opcode::{OpCode, Chunk};
use crate::vm::value::Value as VMValue;

use crate::jit::jit::JIT;
use super::ALIGN_ATTEMPTS;

pub(crate) enum CompileOutcome {
    Defined(*const std::ffi::c_void),
    Retry(HashMap<usize, u32>),
}

impl JIT {
    fn compile_outer_wrapper(
        &mut self,
        func_id_idx: usize,
        self_func_idx: u32,
        chunk: &Chunk,
        inner_func_id: cranelift_module::FuncId,
    ) -> Result<*const std::ffi::c_void, String> {
        self.module.clear_context(&mut self.ctx);

        let arity = chunk.arity;
        let mut sig = self.module.make_signature();
        let ptr_type = self.module.target_config().pointer_type();
        for _ in 0..7 {
            sig.params.push(AbiParam::new(ptr_type));
        }
        sig.returns.push(AbiParam::new(types::I32));

        let func_id = self.module.declare_function(
            &format!("method_{}", func_id_idx),
            Linkage::Export,
            &sig,
        ).map_err(|e| e.to_string())?;

        self.ctx.func.signature = sig;

        let inner_ref = self.module.declare_func_in_func(inner_func_id, &mut self.ctx.func);
        let registry = self.symbols.get_or_insert_with(|| crate::jit::symbols::SymbolRegistry::new(&mut self.module));
        let symbols = registry.import_in_func(&mut self.module, &mut self.ctx.func);

        let mut builder_ctx = FunctionBuilderContext::new();
        let mut b = FunctionBuilder::new(&mut self.ctx.func, &mut builder_ctx);

        let entry_block = b.create_block();
        b.append_block_params_for_function_params(entry_block);
        b.switch_to_block(entry_block);

        let arg_vals = b.block_params(entry_block).to_vec();
        let out_ptr      = arg_vals[0];
        let locals_ptr   = arg_vals[1];
        let globals_ptr  = arg_vals[2];
        let consts_ptr   = arg_vals[3];
        let vm_ptr       = arg_vals[4];
        let executor_ptr = arg_vals[5];
        let shutdown_ptr = arg_vals[6];

        let mut call_args = Vec::new();
        for i in 0..arity {
            let offset = (i as i32) * 16;
            let bits = b.ins().load(types::I64, crate::jit::abi::trusted(), locals_ptr, offset);
            let tag  = b.ins().load(types::I64, crate::jit::abi::trusted(), locals_ptr, offset + 8);
            call_args.push(bits);
            call_args.push(tag);
        }

        if let Some(fits) = crate::jit::argument_tags::guard(&mut b, chunk, call_args.chunks_exact(2).map(|pair| pair[1])) {
            let specialized = b.create_block();
            let untyped = b.create_block();
            b.set_cold_block(untyped);
            b.ins().brif(fits, specialized, &[], untyped, &[]);
            b.switch_to_block(untyped);
            let index = b.ins().iconst(types::I64, i64::from(self_func_idx));
            let call = b.ins().call(symbols.xcx_jit_interpret_call, &[out_ptr, locals_ptr, index, executor_ptr]);
            let status = b.inst_results(call)[0];
            b.ins().return_(&[status]);
            b.seal_block(untyped);
            b.switch_to_block(specialized);
            b.seal_block(specialized);
        }

        call_args.push(out_ptr);
        call_args.push(locals_ptr);
        call_args.push(globals_ptr);
        call_args.push(consts_ptr);
        call_args.push(vm_ptr);
        call_args.push(executor_ptr);
        call_args.push(shutdown_ptr);

        let inst = b.ins().call(inner_ref, &call_args);
        let status = b.func.dfg.inst_results(inst)[0];

        b.ins().return_(&[status]);

        b.seal_block(entry_block);
        b.finalize();

        if let Err(e) = self.module.define_function(func_id, &mut self.ctx) {
            eprintln!("[JIT] Error defining wrapper function: {:?}", e);
            return Err(e.to_string());
        }
        self.module.clear_context(&mut self.ctx);
        if let Err(e) = self.module.finalize_definitions() {
            eprintln!("[JIT] Error finalizing wrapper definitions: {:?}", e);
            return Err(e.to_string());
        }



        Ok(self.module.get_finalized_function(func_id) as *const std::ffi::c_void)
    }

    fn precompile_callees(
        &mut self,
        caller_func_idx: u32,
        chunk: &Chunk,
        constants: &[VMValue],
        functions: &[std::sync::Arc<Chunk>],
    ) {
        for op in chunk.bytecode.iter() {
            if let OpCode::Call { func_idx, .. } = *op {
                let fi = func_idx as usize;
                if fi < functions.len() {
                    let callee = &functions[fi];
                    if callee.jit_ptr.load(std::sync::atomic::Ordering::Acquire).is_null() && fi != caller_func_idx as usize {
                        let callee_id_idx = callee.id;
                        let name = callee.name.clone();
                        match self.compile_method(callee_id_idx, fi as u32, callee, constants, functions, &name) {
                            Ok(ptr) if !ptr.is_null() => {
                                callee.jit_ptr.store(ptr as *mut std::ffi::c_void, std::sync::atomic::Ordering::Release);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    pub fn compile_method(
        &mut self,
        func_id_idx: usize,
        self_func_idx: u32,
        chunk: &Chunk,
        constants: &[VMValue],
        functions: &[std::sync::Arc<Chunk>],
        name: &str,
    ) -> Result<*const std::ffi::c_void, String> {
        if chunk.is_fiber {
            return Ok(std::ptr::null());
        }
        if !self.in_progress.insert(func_id_idx) {
            return Ok(std::ptr::null());
        }

        let mut header_pads: HashMap<usize, u32> = HashMap::new();
        let mut outcome = None;
        for attempt in 0..ALIGN_ATTEMPTS {
            let final_attempt = attempt == ALIGN_ATTEMPTS - 1;
            match self.compile_method_attempt(func_id_idx, self_func_idx, chunk, constants, functions, name, &header_pads, final_attempt) {
                Ok(CompileOutcome::Defined(ptr)) => { outcome = Some(Ok(ptr)); break; }
                Ok(CompileOutcome::Retry(new_pads)) => { header_pads = new_pads; }
                Err(e) => { outcome = Some(Err(e)); break; }
            }
        }
        let result = outcome.unwrap_or_else(|| Err("loop-header alignment failed to converge".to_string()));

        if result.as_ref().is_ok_and(|pointer| !pointer.is_null()) && !chunk.spans.is_empty() {
            self.source_spans.push(std::sync::Arc::clone(&chunk.spans));
        }
        self.in_progress.remove(&func_id_idx);
        result
    }

    fn compile_method_attempt(
        &mut self,
        func_id_idx: usize,
        self_func_idx: u32,
        chunk: &Chunk,
        constants: &[VMValue],
        functions: &[std::sync::Arc<Chunk>],
        name: &str,
        header_pads: &HashMap<usize, u32>,
        final_attempt: bool,
    ) -> Result<CompileOutcome, String> {
        self.precompile_callees(self_func_idx, chunk, constants, functions);

        if self_func_idx == u32::MAX {
            self.compile_method_impl(func_id_idx, self_func_idx, chunk, constants, functions, name, false, None, header_pads, final_attempt)
        } else {
            let ptr_type = self.module.target_config().pointer_type();
            let mut inner_sig = self.module.make_signature();
            for _ in 0..chunk.arity {
                inner_sig.params.push(AbiParam::new(types::I64)); // bits
                inner_sig.params.push(AbiParam::new(types::I64)); // tag
            }
            inner_sig.params.push(AbiParam::new(ptr_type)); // out_ptr
            inner_sig.params.push(AbiParam::new(ptr_type)); // locals_ptr
            inner_sig.params.push(AbiParam::new(ptr_type)); // globals_ptr
            inner_sig.params.push(AbiParam::new(ptr_type)); // consts_ptr
            inner_sig.params.push(AbiParam::new(ptr_type)); // vm_ptr
            inner_sig.params.push(AbiParam::new(ptr_type)); // executor_ptr
            inner_sig.params.push(AbiParam::new(ptr_type)); // shutdown_ptr
            inner_sig.returns.push(AbiParam::new(types::I32)); // status

            let inner_func_id = self.module.declare_function(
                &format!("method_inner_{}", func_id_idx),
                Linkage::Local,
                &inner_sig,
            ).map_err(|e| e.to_string())?;

            match self.compile_method_impl(func_id_idx, self_func_idx, chunk, constants, functions, name, true, Some(inner_func_id), header_pads, final_attempt)? {
                CompileOutcome::Defined(_) => {}
                CompileOutcome::Retry(pads) => return Ok(CompileOutcome::Retry(pads)),
            }
            let ptr = self.compile_outer_wrapper(func_id_idx, self_func_idx, chunk, inner_func_id)?;
            self.inner_functions.insert(func_id_idx, inner_func_id);
            Ok(CompileOutcome::Defined(ptr))
        }
    }
}
