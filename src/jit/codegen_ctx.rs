use cranelift::prelude::*;
use std::collections::{BTreeMap, HashSet, HashMap};
use crate::jit::nan_ops::{VALUE_BITS_OFFSET, VALUE_SIZE, VALUE_TAG_OFFSET};
use crate::vm::core::executor::{Executor, NO_NATIVE_SPAN};


#[derive(Clone, Copy)]
pub struct SlotVars {
    pub bits_var: Variable,
    pub tag_var:  Variable,
}

pub fn executor_field_offsets() -> (u32, u32, u32, u32) {
    (
        std::mem::offset_of!(Executor, call_depth) as u32,
        std::mem::offset_of!(Executor, stack_ptr) as u32,
        std::mem::offset_of!(Executor, halt_pending) as u32,
        std::mem::offset_of!(Executor, jit_span_info) as u32,
    )
}


pub struct LoopPromotion {
    pub span: (usize, usize),
    pub writeback: bool,
    pub vars: BTreeMap<u32, (Variable, Variable)>,
}

pub struct CodegenCtx<'a, 'b> {
    pub b: &'a mut cranelift_frontend::FunctionBuilder<'b>,

    pub out_ptr: Value,
    pub locals_ptr: Value,
    pub globals_ptr: Value,
    pub consts_ptr: Value,
    pub vm_ptr: Value,
    pub executor_ptr: Value,
    pub shutdown_ptr: Value,

    pub start_ip: usize,
    pub max_locals: usize,

    slots: [Option<SlotVars>; 256],

    pub reg_types_per_ip: Vec<[crate::vm::opcode::TypeTag; 256]>,
    pub reg_types: [crate::vm::opcode::TypeTag; 256],

    pub used_registers: [u64; 4],
    pub dirty_registers: [u64; 4],
    pub live_locals: Vec<[u64; 4]>,
    local_memory_invalidated: bool,

    pub created_blocks: Vec<Block>,
    pub global_int_regs: HashSet<u32>,
    pub bc_blocks: HashMap<usize, Block>,

    pub promo_stack: Vec<LoopPromotion>,

    pub span_entry_blocks: HashMap<usize, Block>,

    pub self_func_idx: u32,
    pub self_func_ref: Option<cranelift::codegen::ir::FuncRef>,
    pub arity: usize,
    pub uses_heap: bool,
    pub current_ip: usize,
    pub register_const: [Option<i64>; 256],
    pub remainder_zero_tests: [Option<(Value, i64)>; 256],
    pub known_types: [crate::vm::opcode::TypeTag; 256],
    pub is_inner_func: bool,
    pub call_depth_offset: u32,
    pub stack_ptr_offset: u32,
    pub halt_pending_offset: u32,
    jit_span_info_offset: u32,
    chunk_spans: &'a [crate::error::Span],
    pub is_main: bool,
    pub can_halt: bool,
    pub functions: Option<&'a [std::sync::Arc<crate::vm::opcode::Chunk>]>,
    pub global_accesses: Option<&'a [Option<HashSet<u32>>]>,
    pub direct_callees: HashMap<u32, cranelift::codegen::ir::FuncRef>,
    pub may_contain_ptr: Vec<[u64; 4]>,
    pub scalar_locals: [bool; 256],
    pub scalar_lifetimes: Vec<[u64; 4]>,
    pub defined_locals: [bool; 256],
    pub read_locals: [bool; 256],
    pub read_locals_known: bool,
    pub unowned_recv_regs: [bool; 256],
    pub chunk_touches_executor_stack: bool,
    pub nonnegative_remainders: Vec<bool>,
}


impl<'a, 'b> CodegenCtx<'a, 'b> {
    pub fn new(
        b: &'a mut cranelift_frontend::FunctionBuilder<'b>,
        out_ptr: Value,
        locals_ptr: Value,
        globals_ptr: Value,
        consts_ptr: Value,
        vm_ptr: Value,
        executor_ptr: Value,
        shutdown_ptr: Value,
        start_ip: usize,
        max_locals: usize,
        bc_blocks: HashMap<usize, Block>,
        self_func_idx: u32,
        self_func_ref: Option<cranelift::codegen::ir::FuncRef>,
        call_depth_offset: u32,
        stack_ptr_offset: u32,
        halt_pending_offset: u32,
        jit_span_info_offset: u32,
        chunk_spans: &'a [crate::error::Span],
    ) -> Self {
        let mut slots: [Option<SlotVars>; 256] = [None; 256];
        for i in 0..max_locals.min(256) {
            let bits_var = b.declare_var(types::I64);
            let tag_var  = b.declare_var(types::I64);
            slots[i] = Some(SlotVars { bits_var, tag_var });
        }

        Self {
            b,
            out_ptr,
            locals_ptr,
            globals_ptr,
            consts_ptr,
            vm_ptr,
            executor_ptr,
            shutdown_ptr,
            start_ip,
            max_locals,
            slots,
            reg_types_per_ip: Vec::new(),
            reg_types: [crate::vm::opcode::TypeTag::Unknown; 256],
            known_types: [crate::vm::opcode::TypeTag::Unknown; 256],
            used_registers: [0; 4],
            dirty_registers: [0; 4],
            live_locals: Vec::new(),
            local_memory_invalidated: false,
            created_blocks: Vec::new(),
            global_int_regs: HashSet::new(),
            bc_blocks,
            promo_stack: Vec::new(),
            span_entry_blocks: HashMap::new(),
            self_func_idx,
            self_func_ref,
            arity: 0,
            uses_heap: false,
            current_ip: start_ip,
            register_const: [None; 256],
            remainder_zero_tests: [None; 256],
            is_inner_func: false,
            call_depth_offset,
            stack_ptr_offset,
            halt_pending_offset,
            jit_span_info_offset,
            chunk_spans,
            is_main: self_func_idx == u32::MAX,
            can_halt: true,
            functions: None,
            global_accesses: None,
            direct_callees: HashMap::new(),
            may_contain_ptr: Vec::new(),
            scalar_locals: [false; 256],
            scalar_lifetimes: Vec::new(),
            defined_locals: [false; 256],
            read_locals: [false; 256],
            read_locals_known: false,
            unowned_recv_regs: [false; 256],
            chunk_touches_executor_stack: true,
            nonnegative_remainders: Vec::new(),
        }
    }


    pub fn set_functions(&mut self, functions: &'a [std::sync::Arc<crate::vm::opcode::Chunk>]) {
        self.functions = Some(functions);
    }

    pub fn set_read_locals(&mut self, reads: &[u8]) {
        for &reg in reads {
            if (reg as usize) < 256 {
                self.read_locals[reg as usize] = true;
            }
        }
        self.read_locals_known = true;
    }

    pub fn create_cold_block(&mut self) -> Block {
        let blk = self.b.create_block();
        self.b.set_cold_block(blk);
        self.created_blocks.push(blk);
        blk
    }
    pub fn create_block(&mut self) -> Block {
        let blk = self.b.create_block();
        self.created_blocks.push(blk);
        blk
    }

    pub fn set_reg_types_per_ip(&mut self, types: Vec<[crate::vm::opcode::TypeTag; 256]>) {
        self.reg_types_per_ip = types;
        if self.start_ip < self.reg_types_per_ip.len() {
            self.reg_types = self.reg_types_per_ip[self.start_ip];
        }
    }

    pub fn update_current_reg_types(&mut self, ip: usize) {
        self.current_ip = ip;
        let types = self.reg_types_per_ip.get(ip).copied()
            .unwrap_or([crate::vm::opcode::TypeTag::Unknown; 256]);
        self.reg_types = types;
        self.known_types = types;
    }

    pub fn set_global_int_regs(&mut self, ints: HashSet<u32>) {
        self.global_int_regs = ints;
    }

    pub fn set_may_contain_ptr(&mut self, states: Vec<[u64; 4]>) {
        self.may_contain_ptr = states;
    }

    pub fn mark_jit_ip(&mut self) {
        let address = self.chunk_spans.get(self.current_ip)
            .map_or(NO_NATIVE_SPAN, |span| std::ptr::from_ref(span) as usize);
        let pointer_type = self.b.func.dfg.value_type(self.executor_ptr);
        let span = self.b.ins().iconst(pointer_type, address as i64);
        self.b.ins().store(
            MemFlags::trusted(),
            span,
            self.executor_ptr,
            self.jit_span_info_offset as i32,
        );
    }

    pub(crate) fn emit_halt_return(&mut self, symbols: &super::symbols::ImportedSymbols) {
        self.flush_promotions_to_memory();
        self.cleanup_all(symbols);
        self.release_unused_args(symbols);
        let status = self.b.ins().iconst(types::I32, 1);
        self.b.ins().return_(&[status]);
    }

    pub fn emit_halt_poll(&mut self, symbols: &super::symbols::ImportedSymbols) {
        if !self.can_halt {
            return;
        }
        let pending = self.b.ins().load(
            cranelift::prelude::types::I64,
            MemFlags::trusted(),
            self.executor_ptr,
            self.halt_pending_offset as i32,
        );
        let none = self.b.ins().iconst(cranelift::prelude::types::I64, -1);
        let has_pending = self.b.ins().icmp(
            cranelift::prelude::IntCC::NotEqual,
            pending,
            none,
        );

        let halt_blk = self.create_block();
        let next_blk = self.create_block();
        self.b.ins().brif(has_pending, halt_blk, &[], next_blk, &[]);

        self.b.switch_to_block(halt_blk);
        self.emit_halt_return(symbols);

        self.b.switch_to_block(next_blk);
    }

    pub fn global_is_int(&self, idx: u32) -> bool {
        self.global_int_regs.contains(&idx)
    }

    pub fn get_reg_type(&self, r: usize) -> crate::vm::opcode::TypeTag {
        let ty = self.known_types[r];
        if ty != crate::vm::opcode::TypeTag::Unknown {
            ty
        } else {
            self.reg_types[r]
        }
    }

    pub fn get_def_reg_type(&self, r: usize) -> crate::vm::opcode::TypeTag {
        let next_ip = self.current_ip + 1;
        if self.reg_types_per_ip.is_empty() {
            crate::vm::opcode::TypeTag::Unknown
        } else if next_ip < self.reg_types_per_ip.len() {
            self.reg_types_per_ip[next_ip][r.min(255)]
        } else {
            crate::vm::opcode::TypeTag::Unknown
        }
    }

    pub fn use_local(&mut self, reg: u8) -> (Value, Value) {
        let r = reg as usize;
        self.mark_used(r);
        self.use_slot(r, self.locals_ptr, (r as i64) * (VALUE_SIZE as i64))
    }

    pub fn def_local(&mut self, reg: u8, bits: Value, tag: Value) {
        let r = reg as usize;
        self.mark_used(r);
        self.mark_dirty(r);
        self.defined_locals[r] = true;
        self.unowned_recv_regs[r] = false;
        let slots = self.ensure_slot(r);

        let ty = self.get_def_reg_type(r);

        self.b.def_var(slots.bits_var, bits);
        self.b.def_var(slots.tag_var, tag);
        self.register_const[r] = None;
        self.remainder_zero_tests[r] = None;
        self.known_types[r] = ty;
    }



    pub fn dump_vcode(name: &str, ctx: &cranelift_codegen::Context) {
        if std::env::var_os("XCX_JIT_DUMP_VCODE").is_some() {
            if let Some(cc) = ctx.compiled_code() {

                if let Some(vcode) = &cc.vcode {
                    eprintln!(
                        "===== VCODE BEGIN {} =====\n{}\n===== VCODE END {} =====",
                        name, vcode, name
                    );
                }
            }
        }
    }


    pub fn push_promotion(&mut self, span: (usize, usize), writeback: bool) {
        self.promo_stack.push(LoopPromotion { span, writeback, vars: BTreeMap::new() });
    }


    pub fn resolve_branch_target(
        &mut self,
        target_ip: usize,
        blocks: &std::collections::HashMap<usize, Block>,
    ) -> Block {
        let inside_active = self
            .promo_stack
            .iter()
            .any(|p| p.span.0 <= target_ip && target_ip <= p.span.1);
        if inside_active {
            return blocks[&target_ip];
        }
        if let Some(&ph) = self.span_entry_blocks.get(&target_ip) {
            return ph;
        }
        blocks[&target_ip]
    }


    pub fn promote_global(&mut self, idx: u32) {
        let offset = (idx as i64) * (VALUE_SIZE as i64);
        let (bits, tag) = if self.global_is_int(idx) {
            let b = self.b.ins().load(types::I64, MemFlags::trusted(), self.globals_ptr, offset as i32);
            let t = self.b.ins().iconst(types::I64, crate::vm::value::TAG_INT as i64);
            (b, t)
        } else {
            self.load_value_from(self.globals_ptr, offset)
        };
        let bv = self.b.declare_var(types::I64);
        let tv = self.b.declare_var(types::I64);
        self.b.def_var(bv, bits);
        self.b.def_var(tv, tag);
        if let Some(p) = self.promo_stack.last_mut() {
            p.vars.insert(idx, (bv, tv));
        }
    }

    pub fn pop_promotion_storeback(&mut self) {
        let promo = match self.promo_stack.pop() {
            Some(p) => p,
            None => return,
        };
        let outer_vars: BTreeMap<u32, (Variable, Variable)> = self
            .promo_stack
            .last()
            .map(|p| p.vars.clone())
            .unwrap_or_default();
        for (idx, (bv, tv)) in promo.vars {
            if !promo.writeback {
                continue;
            }
            let bits = self.b.use_var(bv);
            let tag = self.b.use_var(tv);
            if let Some(&(obv, otv)) = outer_vars.get(&idx) {
                self.b.def_var(obv, bits);
                if !self.global_is_int(idx) {
                    self.b.def_var(otv, tag);
                }
                continue;
            }
            let offset = (idx as i64) * (VALUE_SIZE as i64);
            self.store_value_to(self.globals_ptr, offset, bits, tag);
        }
    }

    pub fn discard_promotion(&mut self) {
        self.promo_stack.pop();
    }

    pub fn needs_store_back(&self, target_ip: usize) -> bool {
        self.promo_stack.iter().any(|p| {
            !(p.span.0 <= target_ip && target_ip <= p.span.1) && p.writeback && !p.vars.is_empty()
        })
    }


    pub fn store_back_for_branch(&mut self, target_ip: usize) {
        for pos in (0..self.promo_stack.len()).rev() {
            let (writeback, vars) = {
                let p = &self.promo_stack[pos];
                if p.span.0 <= target_ip && target_ip <= p.span.1 {
                    return;
                }
                (p.writeback, p.vars.clone())
            };
            let outer_holds_target = pos > 0 && {
                let o = &self.promo_stack[pos - 1];
                o.span.0 <= target_ip && target_ip <= o.span.1
            };
            if !writeback {
                continue;
            }
            for (idx, (bv, tv)) in vars {
                let bits = self.b.use_var(bv);
                let tag = self.b.use_var(tv);
                if outer_holds_target {
                    if let Some(&(obv, otv)) = self.promo_stack[pos - 1].vars.get(&idx) {
                        self.b.def_var(obv, bits);
                        if !self.global_is_int(idx) {
                    self.b.def_var(otv, tag);
                }
                        continue;
                    }
                }
                let offset = (idx as i64) * (VALUE_SIZE as i64);
                self.store_value_to(self.globals_ptr, offset, bits, tag);
            }
        }
    }

    /// Pops and stores back spans the branch genuinely leaves; branch emitters must use `store_back_for_branch` instead.
    pub fn leave_spans_before_branch(&mut self, target_ip: usize) {
        loop {
            let in_span = self
                .promo_stack
                .last()
                .map(|p| p.span.0 <= target_ip && target_ip <= p.span.1)
                .unwrap_or(true);
            if in_span {
                return;
            }
            let pos = self.promo_stack.len() - 1;
            let (writeback, vars) = {
                let p = &self.promo_stack[pos];
                (p.writeback, p.vars.clone())
            };
            let outer_holds_target = pos > 0 && {
                let o = &self.promo_stack[pos - 1];
                o.span.0 <= target_ip && target_ip <= o.span.1
            };
            let outer_vars: BTreeMap<u32, (Variable, Variable)> = if outer_holds_target {
                self.promo_stack[pos - 1].vars.clone()
            } else {
                BTreeMap::new()
            };
            self.promo_stack.pop();
            if !writeback {
                continue;
            }
            for (idx, (bv, tv)) in vars {
                let bits = self.b.use_var(bv);
                let tag = self.b.use_var(tv);
                if outer_holds_target {
                    if let Some(&(obv, otv)) = outer_vars.get(&idx) {
                        self.b.def_var(obv, bits);
                        if !self.global_is_int(idx) {
                    self.b.def_var(otv, tag);
                }
                        continue;
                    }
                }
                let offset = (idx as i64) * (VALUE_SIZE as i64);
                self.store_value_to(self.globals_ptr, offset, bits, tag);
            }
        }
    }

    pub fn flush_promotions_to_memory(&mut self) {
        self.flush_promotions_filtered(None);
    }

    fn flush_promotions_filtered(&mut self, filter: Option<&HashSet<u32>>) {
        let mut flushed: HashMap<u32, ()> = HashMap::new();
        let mut to_store: Vec<(u32, Variable, Variable)> = Vec::new();
        for p in self.promo_stack.iter().rev() {
            if !p.writeback {
                continue;
            }
            for (idx, (bv, tv)) in p.vars.iter() {
                if filter.is_some_and(|slots| !slots.contains(idx)) {
                    continue;
                }
                if flushed.contains_key(idx) {
                    continue;
                }
                flushed.insert(*idx, ());
                to_store.push((*idx, *bv, *tv));
            }
        }
        for (idx, bv, tv) in to_store {
            let bits = self.b.use_var(bv);
            let tag = self.b.use_var(tv);
            let offset = (idx as i64) * (VALUE_SIZE as i64);
            self.store_value_to(self.globals_ptr, offset, bits, tag);
        }
    }

    pub fn use_global(&mut self, idx: u32) -> (Value, Value) {
        for p in self.promo_stack.iter().rev() {
            if let Some(&(bv, tv)) = p.vars.get(&idx) {
                return (self.b.use_var(bv), self.b.use_var(tv));
            }
        }
        let offset = (idx as i64) * (VALUE_SIZE as i64);
        let (bits, tag) = if self.global_is_int(idx) {
            let b = self.b.ins().load(types::I64, MemFlags::trusted(), self.globals_ptr, offset as i32);
            let t = self.b.ins().iconst(types::I64, crate::vm::value::TAG_INT as i64);
            (b, t)
        } else {
            self.load_value_from(self.globals_ptr, offset)
        };
        if self.global_is_int(idx) {
            use crate::vm::value::TAG_INT;
            let int_tag = self.b.ins().iconst(types::I64, TAG_INT as i64);
            (bits, int_tag)
        } else {
            (bits, tag)
        }
    }

    pub fn def_global(&mut self, idx: u32, bits: Value, tag: Value) {
        for p in self.promo_stack.iter_mut().rev() {
            if let Some(&(bv, tv)) = p.vars.get(&idx) {
                if p.writeback {
                    self.b.def_var(bv, bits);
                    if !self.global_is_int(idx) {
                        self.b.def_var(tv, tag);
                    }
                }
                return;
            }
        }
        let offset = (idx as i64) * (VALUE_SIZE as i64);
        self.store_value_to(self.globals_ptr, offset, bits, tag);
    }

    pub fn load_const(&mut self, idx: u32) -> (Value, Value) {
        let offset = (idx as i64) * (VALUE_SIZE as i64);
        self.load_value_from(self.consts_ptr, offset)
    }


    pub fn emit_alignment_pad(&mut self, units: usize, used_globals: &[u32]) {
        if units == 0 {
            return;
        }
        let mut slot: u32 = 65535;


        let zero = self.b.ins().iconst(types::I64, 0);

        for _ in 0..units {
            while used_globals.contains(&slot) && slot > 0 {
                slot -= 1;
            }
            let off = (slot as i64) * (VALUE_SIZE as i64);
            self.b.ins().store(MemFlags::trusted(), zero, self.globals_ptr, off as i32);
            slot = slot.saturating_sub(1);



        }
    }

    pub fn preload_locals(&mut self, locals_to_load: &[u8], needs_init: &HashSet<u8>) {
        for &reg in locals_to_load {
            let r = reg as usize;
            if r >= self.max_locals { continue; }
            if !needs_init.contains(&reg) {

                continue;
            }
            self.mark_used(r);
            self.defined_locals[r] = true;
            
            let (bits, tag) = if self.is_inner_func && r >= self.arity {
                let bits = self.b.ins().iconst(types::I64, 0);
                let tag = self.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
                (bits, tag)
            } else {
                let offset = (r as i64) * (VALUE_SIZE as i64);
                self.load_value_from(self.locals_ptr, offset)
            };
            
            let slots = self.ensure_slot(r);
            self.b.def_var(slots.bits_var, bits);
            self.b.def_var(slots.tag_var, tag);
        }
    }



    pub fn spill_all(&mut self) {
        self.flush_promotions_to_memory();
        self.spill_locals();
    }

    pub fn flush_promotions_for_call(&mut self, callee: u32) {
        let filter = self.global_accesses
            .and_then(|sets| sets.get(callee as usize))
            .and_then(Option::as_ref);
        self.flush_promotions_filtered(filter);
    }

    pub fn spill_for_call(&mut self, callee: u32) {
        self.flush_promotions_for_call(callee);
        self.spill_locals();
    }

    fn spill_locals(&mut self) {
        if self.local_memory_invalidated {
            if let Some(live) = self.live_locals.get(self.current_ip) {
                for word in 0..4 {
                    self.dirty_registers[word] |= live[word];
                }
            }
            self.local_memory_invalidated = false;
        }
        for i_idx in 0..4usize {

            let mut bits = self.dirty_registers[i_idx];
            while bits != 0 {
                let bit = bits.trailing_zeros() as usize;
                let r = i_idx * 64 + bit;
                bits &= !(1 << bit);
                if r >= self.max_locals { continue; }
                if let Some(slot) = self.slots[r] {

                    let ty = self.get_reg_type(r);
                    let scalar = matches!(
                        ty,
                        crate::vm::opcode::TypeTag::Int
                            | crate::vm::opcode::TypeTag::Float
                            | crate::vm::opcode::TypeTag::Bool
                    );
                    if self.read_locals_known
                        && scalar
                        && !self.read_locals[r]
                        && !self.unowned_recv_regs[r]
                    {
                        continue;
                    }
                    let bits = self.b.use_var(slot.bits_var);
                    let tag  = self.b.use_var(slot.tag_var);
                    let ty = self.get_reg_type(r);
                    let (bv, tv) = match ty {
                        crate::vm::opcode::TypeTag::Int => {
                            let t = self.b.ins().iconst(types::I64, crate::vm::value::TAG_INT as i64);
                            (bits, t)
                        }
                        crate::vm::opcode::TypeTag::Bool => {
                            let t = self.b.ins().iconst(types::I64, crate::vm::value::TAG_BOOL as i64);
                            (bits, t)
                        }
                        crate::vm::opcode::TypeTag::Float => {
                            let t = self.b.ins().iconst(types::I64, crate::vm::value::TAG_FLOAT as i64);
                            (bits, t)
                        }
                        _ => (bits, tag)
                    };
                    let offset = (r as i64) * (VALUE_SIZE as i64);
                    self.store_value_to(self.locals_ptr, offset, bv, tv);

                }
            }
            self.dirty_registers[i_idx] = 0;
        }
    }

    pub fn reload_local(&mut self, reg: u8) {
        let r = reg as usize;
        self.remainder_zero_tests[r] = None;
        self.mark_used(r);
        self.mark_dirty(r);
        self.defined_locals[r] = true;
        self.known_types[r] = crate::vm::opcode::TypeTag::String;
        if let Some(slot) = self.slots[r] {
            let offset = (r as i64) * (VALUE_SIZE as i64);
            let (bits, tag) = self.load_value_from(self.locals_ptr, offset);
            self.b.def_var(slot.bits_var, bits);
            self.b.def_var(slot.tag_var, tag);
        }
    }


    pub fn clear_block_state(&mut self, keep_consts: bool) {
        self.local_memory_invalidated = true;
        self.remainder_zero_tests = [None; 256];
        if !keep_consts {
            self.register_const = [None; 256];
        }
    }

    pub fn cleanup_all(
        &mut self,
        symbols: &super::symbols::ImportedSymbols,
    ) {
        if !self.uses_heap { return; }
        for i_idx in 0..4usize {
            let mut bits = self.used_registers[i_idx];
            while bits != 0 {
                let bit = bits.trailing_zeros() as usize;
                let r = i_idx * 64 + bit;
                bits &= !(1 << bit);
                if r >= self.max_locals { continue; }
                if !self.defined_locals[r] { continue; }

                if self.unowned_recv_regs[r] { continue; }
                if self.scalar_lifetimes.get(self.current_ip).is_some_and(|state| {
                    state[r / 64] & (1_u64 << (r % 64)) != 0
                }) { continue; }
                if self.is_known_non_ptr(r) || self.reg_is_never_ptr(r) { continue; }

                let (bits, tag) = self.use_slot(r, self.locals_ptr, (r as i64) * (VALUE_SIZE as i64));
                if self.is_main {
                    self.b.ins().call(symbols.xcx_jit_dec_ref, &[bits, tag]);
                } else {
                    super::nan_ops::emit_conditional_dec_ref(self, symbols, bits, tag);
                }
            }
        }
    }

    pub fn release_unused_args(
        &mut self,
        symbols: &super::symbols::ImportedSymbols,
    ) {
        if !self.uses_heap || self.is_inner_func { return; }
        for r in 0..self.arity.min(self.max_locals) {
            if self.defined_locals[r] { continue; }
            if self.unowned_recv_regs[r] { continue; }
            if self.is_known_non_ptr(r) || self.reg_is_never_ptr(r) { continue; }
            let (bits, tag) = self.load_value_from(self.locals_ptr, (r as i64) * (VALUE_SIZE as i64));
            super::nan_ops::emit_conditional_dec_ref(self, symbols, bits, tag);
        }
    }

    pub fn release_local(&mut self, symbols: &super::symbols::ImportedSymbols, reg: u8) {
        if !self.uses_heap { return; }
        let r = reg as usize;
        if self.unowned_recv_regs[r] { return; }
        let armed = self.current_ip < self.may_contain_ptr.len()
            && (self.may_contain_ptr[self.current_ip][(r / 64) as usize] & (1u64 << (r % 64))) != 0;
        if !armed { return; }
        let (bits, tag) = self.use_local(reg);
        super::nan_ops::emit_conditional_dec_ref(self, symbols, bits, tag);
    }


    fn mark_used(&mut self, r: usize) {
        self.used_registers[r / 64] |= 1 << (r % 64);
    }

    fn mark_dirty(&mut self, r: usize) {
        self.dirty_registers[r / 64] |= 1 << (r % 64);
    }

    fn ensure_slot(&mut self, r: usize) -> SlotVars {
        if let Some(s) = self.slots[r] {
            return s;
        }
        let bits_var = self.b.declare_var(types::I64);
        let tag_var  = self.b.declare_var(types::I64);
        let s = SlotVars { bits_var, tag_var };
        self.slots[r] = Some(s);
        s
    }

    fn use_slot(&mut self, r: usize, base_ptr: Value, offset: i64) -> (Value, Value) {
        if let Some(slot) = self.slots[r] {
            return (self.b.use_var(slot.bits_var), self.b.use_var(slot.tag_var));
        }
        let (bits, tag) = self.load_value_from(base_ptr, offset);
        
        let slot = self.ensure_slot(r);
        self.b.def_var(slot.bits_var, bits);
        self.b.def_var(slot.tag_var, tag);
        (bits, tag)
    }

    fn load_value_from(&mut self, base: Value, offset: i64) -> (Value, Value) {
        let bits_offset = (offset + i64::from(VALUE_BITS_OFFSET)) as i32;
        let tag_offset = (offset + i64::from(VALUE_TAG_OFFSET)) as i32;
        let bits = self.b.ins().load(types::I64, MemFlags::trusted(), base, bits_offset);
        let tag = self.b.ins().load(types::I64, MemFlags::trusted(), base, tag_offset);
        (bits, tag)
    }

    fn store_value_to(&mut self, base: Value, offset: i64, bits: Value, tag: Value) {
        let bits_offset = (offset + i64::from(VALUE_BITS_OFFSET)) as i32;
        let tag_offset = (offset + i64::from(VALUE_TAG_OFFSET)) as i32;
        self.b.ins().store(MemFlags::trusted(), bits, base, bits_offset);
        self.b.ins().store(MemFlags::trusted(), tag, base, tag_offset);
    }

    pub fn is_known_non_ptr(&self, r: usize) -> bool {
        use crate::vm::opcode::TypeTag;
        matches!(
            self.reg_types[r.min(255)],
            TypeTag::Int | TypeTag::Float | TypeTag::Bool
        )
    }

    pub fn reg_is_never_ptr(&self, r: usize) -> bool {
        use crate::vm::opcode::TypeTag;
        let reg_idx = r.min(255);
        if self.scalar_locals[reg_idx] {
            return true;
        }
        if self.reg_types_per_ip.is_empty() {
            return false;
        }
        for types_at_ip in &self.reg_types_per_ip {
            match types_at_ip[reg_idx] {
                TypeTag::Int | TypeTag::Float | TypeTag::Bool => {}
                _ => return false,
            }
        }
        true
    }




    pub fn call_ffi_value(&mut self, func: cranelift::codegen::ir::FuncRef, args: &[Value]) -> (Value, Value) {
        let slot_data = cranelift::codegen::ir::StackSlotData::new(cranelift::codegen::ir::StackSlotKind::ExplicitSlot, 16, 8);
        let slot = self.b.create_sized_stack_slot(slot_data);
        let out_ptr = self.b.ins().stack_addr(types::I64, slot, 0);
        
        let mut call_args = Vec::with_capacity(args.len() + 1);
        call_args.push(out_ptr);
        call_args.extend_from_slice(args);
        
        self.b.ins().call(func, &call_args);
        
        let res_bits = self.b.ins().load(types::I64, MemFlags::trusted(), out_ptr, 0);
        let res_tag  = self.b.ins().load(types::I64, MemFlags::trusted(), out_ptr, 8);
        (res_bits, res_tag)
    }
}
