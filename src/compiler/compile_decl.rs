use crate::frontend::ast::{Stmt, StmtKind, Expr, ExprKind};
use crate::intern::StringId;
use crate::vm::opcode::OpCode;
use crate::compiler::{FunctionCompiler, CompileContext, CompileResult};

impl FunctionCompiler {
    pub fn compile_var_decl(&mut self, stmt: &Stmt, ctx: &mut CompileContext) -> CompileResult<()> {
        if let StmtKind::VarDecl { name, value, ty, is_const: _is_const } = &stmt.kind {
            let src = if let Some(v) = value {
                if let ExprKind::TableLiteral { .. } = &v.kind {
                    let name_str = ctx.interner.lookup(*name).to_string();
                    self.compile_table_literal(v, ctx, Some(name_str))?
                } else {
                    self.compile_expr(v, ctx)?
                }
            } else {
                let def = self.get_default_value(ty, ctx);
                let idx = ctx.add_constant(def);
                let dst = self.push_reg()?;
                self.emit(OpCode::LoadConst { dst, idx }, &stmt.span);
                dst
            };

            if self.is_main && self.scopes.len() == 1 && ctx.globals.contains_key(name) {
                let idx = *ctx.globals.get(name).unwrap();
                self.emit(OpCode::SetVar { idx: idx as u32, src }, &stmt.span);
                self.pop_reg();
            } else {
                let slot = if let Some(&s) = self.scopes.last().and_then(|scope| scope.get(name)) {
                    s 
                } else {
                    let s = src as usize;
                    self.define_local(*name, s);
                    if s >= self.next_local {
                        self.next_local = s + 1;
                        self.sync_max_locals()?;
                    }
                    s
                };
                self.local_types.insert(*name, ty.as_ref().clone());
                let destination = self.register_at(slot)?;
                if destination != src {
                    self.emit(OpCode::Move { dst: destination, src }, &stmt.span);
                }
            }
        }
        Ok(())
    }

    pub fn compile_database_decl(&mut self, name: &StringId, fields: &[(StringId, Box<Expr>)], ctx: &mut CompileContext, span: &crate::error::Span) -> CompileResult<()> {
        let previous = self.lookup_local(name);
        let source = compile_database_fields(self, fields.iter().map(|(name, value)| (*name, value.as_ref())), ctx, span, Self::compile_expr)?;
        let dst = if let Some(previous) = previous {
            let dst = self.register_at(previous)?;
            self.emit(OpCode::Move { dst, src: source }, span);
            self.pop_reg();
            dst
        } else {
            self.define_local(*name, source as usize);
            source
        };
        if self.is_main {
            if let Some(&idx) = ctx.globals.get(name) {
                self.emit(OpCode::SetVar { idx: idx as u32, src: dst }, span);
            }
        }
        Ok(())
    }
}

pub(crate) fn compile_database_fields<'a, E: 'a>(
    compiler: &mut FunctionCompiler,
    fields: impl Iterator<Item = (StringId, &'a E)> + Clone,
    ctx: &mut CompileContext,
    span: &crate::error::Span,
    emit_expression: impl Fn(&mut FunctionCompiler, &E, &mut CompileContext) -> CompileResult<u8>,
) -> CompileResult<u8> {
    use crate::vm::value::Value;
    let is_option = |name: &str| matches!(name, "engine" | "path" | "readonly" | "timeout");
    let table_count = fields.clone().filter(|(name, _)| !is_option(ctx.interner.lookup(*name))).count();
    let window = compiler.reserve_registers(4 + table_count)?;
    for (slot, value) in [
        Value::from_bool(false),
        Value::from_bool(false),
        Value::from_bool(false),
        Value::from_i64(crate::vm::object::database_obj::DEFAULT_BUSY_TIMEOUT_MS),
    ].into_iter().enumerate() {
        let dst = window.register(slot)?;
        let idx = ctx.add_constant(value);
        compiler.emit(OpCode::LoadConst { dst, idx }, span);
    }
    let mut next_table = 4;
    let saved_floor = compiler.reg_floor;
    compiler.reg_floor = saved_floor.max(window.end());
    let result = fields.into_iter().try_for_each(|(name, expression)| {
        let slot = match ctx.interner.lookup(name) {
            "engine" => 0,
            "path" => 1,
            "readonly" => 2,
            "timeout" => 3,
            _ => {
                let slot = next_table;
                next_table += 1;
                slot
            }
        };
        let dst = window.register(slot)?;
        let src = emit_expression(compiler, expression, ctx)?;
        if src != dst {
            compiler.emit(OpCode::Move { dst, src }, span);
        }
        compiler.next_local = window.end();
        Ok::<_, crate::compiler::CompileError>(())
    });
    compiler.reg_floor = saved_floor;
    result?;
    let dst = window.base();
    compiler.emit(OpCode::DatabaseInit {
        dst,
        engine_src: dst,
        path_src: window.register(1)?,
        options_base_reg: window.register(2)?,
        table_count: table_count as u32,
    }, span);
    compiler.next_local = usize::from(dst) + 1;
    Ok(dst)
}
