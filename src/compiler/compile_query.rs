use crate::frontend::ast::{Expr, ExprKind};
use crate::vm::opcode::{OpCode, MethodKind};
use crate::vm::value::Value;
use crate::vm::opcode::Chunk;
use crate::compiler::{FunctionCompiler, CompileContext, CompileResult};
use crate::frontend::lexer::TokenKind;
use crate::hir::hir::{HirBinOp, HirExpr, HirExprKind, HirUnOp};
use crate::intern::{Interner, StringId};
use crate::vm::object::sql_filter::{FilterOp, SqlPredicate};
use rusqlite::types::Value as SqlValue;

impl FunctionCompiler {
    pub(crate) fn query_bindings(&self, ctx: &CompileContext) -> std::collections::HashMap<StringId, usize> {
        let mut bindings = self.convert_to_flat_locals();
        for (&name, &slot) in ctx.globals {
            if self.query_global_is_visible(&name) {
                bindings.entry(name).or_insert(slot);
            }
        }
        bindings
    }

    pub(crate) fn query_global_is_visible(&self, name: &StringId) -> bool {
        self.query_globals.as_ref().is_none_or(|globals| globals.contains(name))
    }

    pub(crate) fn emit_query_captures(
        &mut self,
        captures: &[StringId],
        ctx: &CompileContext,
        span: &crate::error::Span,
        mut local_slot: impl FnMut(&mut Self, &StringId) -> Option<usize>,
    ) -> CompileResult<u8> {
        let arg_count = u8::try_from(1 + captures.len())
            .map_err(|_| crate::compiler::CompileError::register_capacity().at(*span))?;
        for name in captures {
            let source = local_slot(self, name);
            let dst = self.push_reg()?;
            let op = match source {
                Some(slot) => OpCode::Move { dst, src: self.register_at(slot)? },
                None => OpCode::GetVar { dst, idx: ctx.globals[name] as u32 },
            };
            self.emit(op, span);
        }
        Ok(arg_count)
    }

    pub(crate) fn compile_query_where(&mut self, expr: &Expr, base: u8, args: &[crate::frontend::ast::Argument], ctx: &mut CompileContext) -> CompileResult<Option<u8>> {
        if args.len() == 1 {
            if !matches!(args[0].expr().kind, ExprKind::Lambda { .. }) {
                let bindings = self.query_bindings(ctx);
                let mut captures = Vec::new();
                self.collect_captures(args[0].expr(), &bindings, &mut captures);

                let mut sub = self.nested(Some(bindings));
                sub.is_table_lambda = true;
                
                for id in &captures { sub.lookup_local(id); }
                sub.next_local = 1 + captures.len(); 
                sub.sync_max_locals()?;
                
                let res = sub.compile_expr(args[0].expr(), ctx)?;
                sub.emit(OpCode::Return { src: res }, &args[0].expr().span);
                
                let captures_to_pass = sub.captures.clone();
                
                let fid = ctx.functions.len();
                let mut chunk = Chunk::new(sub.bytecode, sub.spans, false, sub.max_locals_used.max(sub.next_local), "query_where".to_string(), 1);
                chunk.sql_predicate = ast_predicate(args[0].expr(), &captures_to_pass, ctx.interner).map(std::sync::Arc::new);
                ctx.functions.push(std::sync::Arc::new(chunk));
                
                let f_val = Value::from_function(fid as u32);
                let f_idx = ctx.add_constant(f_val);
                let f_reg = self.push_reg()?;
                self.emit(OpCode::LoadConst { dst: f_reg, idx: f_idx }, &args[0].expr().span);
                
                let arg_count = self.emit_query_captures(&captures_to_pass, ctx, &args[0].expr().span, Self::lookup_local)?;
                
                let dst = base;
                self.emit(OpCode::MethodCall { dst, kind: MethodKind::Where, base, arg_count }, &expr.span);
                self.next_local = usize::from(base) + 1;
                self.sync_max_locals()?;
                return Ok(Some(dst));
            }
        }
        Ok(None)
    }
}

fn identifier(name: StringId, captures: &[StringId], interner: &Interner) -> SqlPredicate {
    match captures.iter().position(|capture| *capture == name) {
        Some(index) => SqlPredicate::Capture(index),
        None => SqlPredicate::Column(interner.lookup(name).to_owned()),
    }
}

fn negate(value: SqlPredicate) -> Option<SqlPredicate> {
    Some(SqlPredicate::Literal(match value {
        SqlPredicate::Literal(SqlValue::Integer(value)) => SqlValue::Integer(value.checked_neg()?),
        SqlPredicate::Literal(SqlValue::Real(value)) => SqlValue::Real(-value),
        _ => return None,
    }))
}

fn ast_predicate(expr: &Expr, captures: &[StringId], interner: &Interner) -> Option<SqlPredicate> {
    let lower = |expr| ast_predicate(expr, captures, interner).map(Box::new);
    Some(match &expr.kind {
        ExprKind::Identifier(name) => identifier(*name, captures, interner),
        ExprKind::IntLiteral(value) => SqlPredicate::Literal(SqlValue::Integer(*value)),
        ExprKind::FloatLiteral(value) => SqlPredicate::Literal(SqlValue::Real(*value)),
        ExprKind::BoolLiteral(value) => SqlPredicate::Boolean(*value),
        ExprKind::StringLiteral(value) => SqlPredicate::Literal(SqlValue::Text(interner.lookup(*value).to_owned())),
        ExprKind::Binary { left, op, right } => {
            let op = match op {
                TokenKind::EqualEqual => FilterOp::Equal,
                TokenKind::BangEqual => FilterOp::NotEqual,
                TokenKind::Less => FilterOp::Less,
                TokenKind::LessEqual => FilterOp::LessEqual,
                TokenKind::Greater => FilterOp::Greater,
                TokenKind::GreaterEqual => FilterOp::GreaterEqual,
                TokenKind::And => FilterOp::And,
                TokenKind::Or => FilterOp::Or,
                _ => return None,
            };
            SqlPredicate::Binary(op, lower(left.as_ref())?, lower(right.as_ref())?)
        }
        ExprKind::Unary { op: TokenKind::Bang | TokenKind::Not, right } => SqlPredicate::Not(lower(right.as_ref())?),
        ExprKind::Unary { op: TokenKind::Minus, right } => return negate(*lower(right.as_ref())?),
        _ => return None,
    })
}

pub(crate) fn hir_predicate(
    expr: &HirExpr,
    captures: &[StringId],
    locals: &std::collections::HashMap<u32, StringId>,
    interner: &Interner,
) -> Option<SqlPredicate> {
    let lower = |expr| hir_predicate(expr, captures, locals, interner).map(Box::new);
    Some(match &expr.kind {
        HirExprKind::Local(local) => {
            let name = locals.get(local)?;
            SqlPredicate::Capture(captures.iter().position(|capture| capture == name)?)
        }
        HirExprKind::Global(name) => identifier(*name, captures, interner),
        HirExprKind::UnresolvedName(name) => SqlPredicate::Column(interner.lookup(*name).to_owned()),
        HirExprKind::IntLiteral(value) => SqlPredicate::Literal(SqlValue::Integer(*value)),
        HirExprKind::FloatLiteral(value) => SqlPredicate::Literal(SqlValue::Real(*value)),
        HirExprKind::BoolLiteral(value) => SqlPredicate::Boolean(*value),
        HirExprKind::StringLiteral(value) => SqlPredicate::Literal(SqlValue::Text(interner.lookup(*value).to_owned())),
        HirExprKind::Binary { left, op, right } => {
            let op = match op {
                HirBinOp::Equal => FilterOp::Equal,
                HirBinOp::NotEqual => FilterOp::NotEqual,
                HirBinOp::Less => FilterOp::Less,
                HirBinOp::LessEqual => FilterOp::LessEqual,
                HirBinOp::Greater => FilterOp::Greater,
                HirBinOp::GreaterEqual => FilterOp::GreaterEqual,
                HirBinOp::And => FilterOp::And,
                HirBinOp::Or => FilterOp::Or,
                _ => return None,
            };
            SqlPredicate::Binary(op, lower(left.as_ref())?, lower(right.as_ref())?)
        }
        HirExprKind::Unary { op: HirUnOp::Not, right } => SqlPredicate::Not(lower(right.as_ref())?),
        HirExprKind::Unary { op: HirUnOp::Neg, right } => return negate(*lower(right.as_ref())?),
        _ => return None,
    })
}
