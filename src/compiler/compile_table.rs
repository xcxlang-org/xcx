use crate::frontend::ast::{Expr, ExprKind};
use crate::vm::opcode::OpCode;
use crate::vm::value::Value;
use crate::compiler::{FunctionCompiler, CompileContext, CompileResult};
use std::sync::Arc;
use parking_lot::RwLock;

impl FunctionCompiler {
    pub(crate) fn compile_table_literal(&mut self, expr: &Expr, ctx: &mut CompileContext, table_name: Option<String>) -> CompileResult<u8> {
        if let ExprKind::TableLiteral { columns, rows } = &expr.kind {
            let vm_cols = columns.iter()
                .map(|column| crate::vm::object::VMColumn::from_definition(column, ctx.interner))
                .collect();
            let t_name = table_name.unwrap_or_default();
            let skeleton = Value::from_table(Arc::new(RwLock::new(
                crate::vm::object::TableObj { table_name: t_name, columns: vm_cols, rows: Vec::new(), sql_binding: None, sql_where: None, pending_op: None }
            )));
            let ncol = columns.iter().filter(|c| !c.is_auto()).count();
            let ci = ctx.add_constant(skeleton);
            let base = self.register_at(self.next_local)?;

            if rows.len() * ncol > 200 {
                self.emit(OpCode::TableBegin { dst: base, skeleton_idx: ci }, &expr.span);
                let row_base = self.register_at(usize::from(base) + 1)?;
                for row in rows {
                    let mut col_idx = 0;
                    self.next_local = row_base as usize;
                    for val in row {
                        let dst = self.register_at(usize::from(row_base) + col_idx)?;
                        let src = self.compile_expr(val, ctx)?;
                        if src != dst { self.emit(OpCode::Move { dst, src }, &expr.span); }
                        self.next_local = usize::from(dst) + 1; self.sync_max_locals()?;
                        col_idx += 1;
                    }
                    self.emit(OpCode::TableInitRow { tbl_dst: base, base: row_base, col_count: ncol as u8 }, &expr.span);
                }
                self.next_local = usize::from(base) + 1;
                self.sync_max_locals()?;
                return Ok(base);
            } else {
                let mut current_idx = 0;
                for row in rows {
                    for val in row {
                        let dst = self.register_at(usize::from(base) + current_idx)?;
                        let src = self.compile_expr(val, ctx)?;
                        if src != dst { self.emit(OpCode::Move { dst, src }, &expr.span); }
                        self.next_local = usize::from(dst) + 1; self.sync_max_locals()?;
                        current_idx += 1;
                    }
                }
                self.emit(OpCode::TableInit { dst: base, skeleton_idx: ci, base, row_count: rows.len() as u32, col_count: ncol as u32 }, &expr.span);
                self.next_local = usize::from(base) + 1;
                self.sync_max_locals()?;
                return Ok(base);
            }
        }
        Ok(0)
    }

    pub(crate) fn compile_database_literal(&mut self, expr: &Expr, ctx: &mut CompileContext) -> CompileResult<u8> {
        let ExprKind::DatabaseLiteral(fields) = &expr.kind else { unreachable!() };
        super::compile_decl::compile_database_fields(
            self, fields.iter().map(|(name, value)| (*name, value)), ctx, &expr.span, Self::compile_expr,
        )
    }
}
