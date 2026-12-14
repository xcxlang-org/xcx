use crate::frontend::ast::{Stmt, StmtKind, HaltLevel};
use crate::vm::opcode::{OpCode, MethodKind};
use crate::vm::opcode::chunk::{HALT_LEVEL_ERROR, HALT_LEVEL_FATAL};
use crate::compiler::{FunctionCompiler, CompileContext, CompileResult};

impl FunctionCompiler {
    pub(crate) fn compile_fiber_def(&mut self, stmt: &Stmt, ctx: &mut CompileContext) -> CompileResult<()> {
        if let StmtKind::FiberDef { name, params, body, halt_arms, .. } = &stmt.kind {
            let mut fc = self.nested(None);
            for (i, (ty, pname)) in params.iter().enumerate() {
                fc.define_local(*pname, i);
                fc.local_types.insert(*pname, ty.clone());
            }
            fc.next_local = params.len();
            fc.sync_max_locals()?;
            for s in body { fc.compile_stmt(s, ctx)?; }
            if fc.bytecode.is_empty() || !matches!(fc.bytecode.last(), Some(OpCode::Return { .. }) | Some(OpCode::ReturnVoid)) {
                fc.emit(OpCode::ReturnVoid, &stmt.span);
            }

            let mut halt_pads: Vec<(u8, usize)> = Vec::new();
            for arm in halt_arms {
                let level = match arm.level {
                    HaltLevel::Error => HALT_LEVEL_ERROR,
                    HaltLevel::Fatal => HALT_LEVEL_FATAL,
                    HaltLevel::Alert => continue,
                };
                let off = fc.bytecode.len();
                halt_pads.push((level, off));

                if let Some(bid) = &arm.binding {
                    let slot = fc.next_local;
                    fc.define_local(*bid, slot);
                    fc.local_types.insert(*bid, crate::frontend::ast::Type::String);
                    fc.next_local += 1;
                    fc.sync_max_locals()?;
                    fc.emit(OpCode::LoadHaltPayload { dst: fc.register_at(slot)? }, &arm.span);
                }

                for s in &arm.body { fc.compile_stmt(s, ctx)?; }
                match arm.level {
                    HaltLevel::Fatal => {
                        fc.emit(OpCode::HaltTerminate, &arm.span);
                    }
                    _ => {
                        fc.emit(OpCode::HaltRecover, &arm.span);
                        fc.emit(OpCode::ReturnVoid, &arm.span);
                    }
                }
            }

            let name_str = ctx.interner.lookup(*name).to_string();
            let parameters = params.iter().map(|(ty, _)| ty).enumerate();
            let chunk = fc.finish_callable(name_str, true, params.len(), parameters, None, halt_pads);
            let fid = ctx.func_indices.get(name).copied().unwrap_or(0);
            ctx.functions[fid] = std::sync::Arc::new(chunk);
        }
        Ok(())
    }

    pub(crate) fn compile_fiber_decl(&mut self, stmt: &Stmt, ctx: &mut CompileContext) -> CompileResult<()> {
        if let StmtKind::FiberDecl { name, fiber_name, args, .. } = &stmt.kind {
            let base = self.register_at(self.next_local)?;
            for (i, arg) in args.iter().enumerate() {
                let dst = self.register_at(usize::from(base) + i)?;
                let src = self.compile_expr(arg.expr(), ctx)?;
                if src != dst { self.emit(OpCode::Move { dst, src }, &stmt.span); }
                self.next_local = usize::from(dst) + 1;
                self.sync_max_locals()?;
            }
            let f_idx = ctx.func_indices.get(fiber_name).copied().unwrap_or(0);
            let dst = match self.lookup_local(name) {
                Some(slot) => self.register_at(slot)?,
                None => self.push_reg()?,
            };
            self.emit(OpCode::FiberCreate { dst, func_idx: f_idx as u32, base, arg_count: args.len() as u8 }, &stmt.span);
            if let Some(&idx) = ctx.globals.get(name).filter(|_| self.is_main && self.scopes.len() == 1) {
                self.emit(OpCode::SetVar { idx: idx as u32, src: dst }, &stmt.span);
                self.next_local = usize::from(base);
            } else {
                self.define_local(*name, usize::from(dst));
                self.next_local = usize::from(dst) + 1;
                self.sync_max_locals()?;
            }
        }
        Ok(())
    }

    pub(crate) fn compile_yield(&mut self, stmt: &Stmt, ctx: &mut CompileContext) -> CompileResult<()> {
        if let StmtKind::Yield { value, target } = &stmt.kind {
            let src = self.compile_expr(value, ctx)?;
            if let Some(t_id) = target {
                let dst = if let Some(slot) = self.lookup_local(t_id) { self.register_at(slot)? } else {
                    let slot = self.push_reg()?;
                    self.define_local(*t_id, slot as usize);
                    slot
                };
                self.emit(OpCode::YieldWithTarget { dst, src }, &stmt.span);
                self.next_local = usize::from(dst) + 1;
            } else {
                self.emit(OpCode::Yield { src }, &stmt.span);
                self.pop_reg();
            }
        }
        Ok(())
    }

    pub(crate) fn compile_yield_from(&mut self, stmt: &Stmt, ctx: &mut CompileContext) -> CompileResult<()> {
        if let StmtKind::YieldFrom(expr) = &stmt.kind {
            let fiber_reg = self.compile_expr(expr, ctx)?;
            let start_label = self.bytecode.len();
            let test_reg = self.push_reg()?;
            self.emit(OpCode::MethodCall { dst: test_reg, kind: MethodKind::IsDone, base: fiber_reg, arg_count: 0 }, &stmt.span);
            let exit_jmp = self.bytecode.len();
            self.emit(OpCode::JumpIfTrue { src: test_reg, target: 0 }, &stmt.span);
            self.pop_reg();
            let val_reg = self.push_reg()?;
            self.emit(OpCode::MethodCall { dst: val_reg, kind: MethodKind::Next, base: fiber_reg, arg_count: 0 }, &stmt.span);
            let test_reg2 = self.push_reg()?;
            self.emit(OpCode::MethodCall { dst: test_reg2, kind: MethodKind::IsDone, base: fiber_reg, arg_count: 0 }, &stmt.span);
            let skip_jmp = self.bytecode.len();
            self.emit(OpCode::JumpIfTrue { src: test_reg2, target: 0 }, &stmt.span);
            self.pop_reg(); 
            self.emit(OpCode::Yield { src: val_reg }, &stmt.span);
            let skip_target = self.bytecode.len() as u32;
            if let OpCode::JumpIfTrue { ref mut target, .. } = self.bytecode[skip_jmp] { *target = skip_target; }
            self.pop_reg(); 
            self.emit(OpCode::Jump { target: start_label as u32 }, &stmt.span);
            let end_label = self.bytecode.len() as u32;
            if let OpCode::JumpIfTrue { ref mut target, .. } = self.bytecode[exit_jmp] { *target = end_label; }
            self.next_local = fiber_reg as usize;
        }
        Ok(())
    }

    pub(crate) fn compile_yield_void(&mut self, stmt: &Stmt) {
        self.emit(OpCode::YieldVoid, &stmt.span);
    }
}
