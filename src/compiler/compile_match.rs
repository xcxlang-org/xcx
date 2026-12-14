use crate::compiler::{CompileContext, CompileResult, FunctionCompiler};
use crate::frontend::ast::{MatchPattern, MatchValue, Stmt, StmtKind};
use crate::intern::StringId;
use crate::vm::opcode::OpCode;

impl FunctionCompiler {
    pub(crate) fn compile_match(&mut self, stmt: &Stmt, ctx: &mut CompileContext) -> CompileResult<()> {
        let StmtKind::Match { value, arms, else_arm, target, value_ty } = &stmt.kind else {
            unreachable!();
        };

        let local_target = match target {
            Some((_, _, name)) if !(self.is_main && self.scopes.len() == 1 && ctx.globals.contains_key(name)) => {
                Some(self.push_reg()?)
            }
            _ => None,
        };
        let scratch_start = self.next_local;
        let scrutinee = self.compile_expr(value, ctx)?;
        let after_scrutinee = self.next_local;
        if let Some((is_const, ty, name)) = target {
            if let Some(slot) = local_target {
                self.define_local(*name, usize::from(slot));
                self.local_types.insert(*name, (**ty).clone());
                let default = self.get_default_value(ty, ctx);
                let idx = ctx.add_constant(default);
                self.emit(OpCode::LoadConst { dst: slot, idx }, &stmt.span);
            } else {
                self.compile_var_decl(&Stmt {
                    kind: StmtKind::VarDecl { is_const: *is_const, ty: ty.clone(), name: *name, value: None },
                    span: stmt.span,
                }, ctx)?;
            }
        }

        let target_name = target.as_ref().map(|(_, _, name)| *name);
        let mut end_jumps = Vec::new();
        for arm in arms {
            let mut failure_jumps = Vec::new();
            let scope = self.enter_scope();
            match &arm.pattern {
                MatchPattern::Values(values) => {
                    let mut successes = Vec::with_capacity(values.len());
                    for value in values {
                        let test = match value {
                            MatchValue::Literal(lit) => {
                                let test = self.compile_expr(lit, ctx)?;
                                self.emit(OpCode::Equal { dst: test, src1: scrutinee, src2: test }, &lit.span);
                                test
                            }
                            MatchValue::Range { start, end } => {
                                let lower = self.compile_expr(start, ctx)?;
                                self.emit(OpCode::GreaterEqual { dst: lower, src1: scrutinee, src2: lower }, &start.span);
                                let skip = self.bytecode.len();
                                self.emit(OpCode::JumpIfFalse { src: lower, target: 0 }, &start.span);
                                self.next_local = after_scrutinee;
                                let upper = self.compile_expr(end, ctx)?;
                                self.emit(OpCode::LessEqual { dst: upper, src1: scrutinee, src2: upper }, &end.span);
                                successes.push(self.bytecode.len());
                                self.emit(OpCode::JumpIfTrue { src: upper, target: 0 }, &end.span);
                                self.patch_match_jump(skip);
                                self.next_local = after_scrutinee;
                                continue;
                            }
                        };
                        successes.push(self.bytecode.len());
                        self.emit(OpCode::JumpIfTrue { src: test, target: 0 }, &arm.span);
                        self.next_local = after_scrutinee;
                    }
                    failure_jumps.push(self.bytecode.len());
                    self.emit(OpCode::Jump { target: 0 }, &arm.span);
                    for success in successes {
                        self.patch_match_jump(success);
                    }
                }
                MatchPattern::Alias(name) => {
                    let dst = self.push_reg()?;
                    self.define_local(*name, usize::from(dst));
                    self.local_types.insert(*name, value_ty.clone());
                    self.emit(OpCode::Move { dst, src: scrutinee }, &arm.span);
                }
            }
            if let Some(guard) = &arm.guard {
                let condition = self.compile_expr(guard, ctx)?;
                failure_jumps.push(self.bytecode.len());
                self.emit(OpCode::JumpIfFalse { src: condition, target: 0 }, &guard.span);
                self.pop_reg();
            }
            self.compile_match_body(&arm.body, target_name, ctx)?;
            self.exit_scope(scope);
            end_jumps.push(self.bytecode.len());
            self.emit(OpCode::Jump { target: 0 }, &arm.span);
            for failure in failure_jumps {
                self.patch_match_jump(failure);
            }
        }
        if let Some(body) = else_arm {
            let scope = self.enter_scope();
            self.compile_match_body(body, target_name, ctx)?;
            self.exit_scope(scope);
        }
        for jump in end_jumps {
            self.patch_match_jump(jump);
        }
        self.next_local = scratch_start;
        Ok(())
    }

    fn compile_match_body(&mut self, body: &[Stmt], target: Option<StringId>, ctx: &mut CompileContext) -> CompileResult<()> {
        for stmt in body {
            if let (Some(name), StmtKind::ExprStmt(value)) = (target, &stmt.kind) {
                self.compile_stmt(&Stmt {
                    kind: StmtKind::Assign { name, value: value.clone() },
                    span: stmt.span,
                }, ctx)?;
            } else {
                self.compile_stmt(stmt, ctx)?;
            }
        }
        Ok(())
    }

    fn patch_match_jump(&mut self, jump: usize) {
        let destination = self.bytecode.len() as u32;
        match &mut self.bytecode[jump] {
            OpCode::Jump { target } | OpCode::JumpIfTrue { target, .. } | OpCode::JumpIfFalse { target, .. } => {
                *target = destination;
            }
            _ => unreachable!(),
        }
    }
}
