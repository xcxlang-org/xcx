use crate::frontend::ast::{Expr, ExprKind, HaltLevel, Type};
use crate::sema::symbol::symbol_table::SymbolTable;
use crate::sema::error::type_error::TypeError;
use crate::sema::error::error_kind::TypeErrorKind;
use crate::error::span::Span;
use crate::intern::StringId;
use super::checker::Checker;

impl<'a> Checker<'a> {
    pub(crate) fn check_input(
        &mut self,
        name: StringId,
        ty: &mut Box<Type>,
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
        span: &Span,
    ) {
        let name_str = self.interner.lookup(name).trim().to_string();
        if let Some(resolved_ty) = symbols.lookup(&name_str) {
            if resolved_ty == Type::Mail {
                errors.push(TypeError { kind: TypeErrorKind::Other("[S103] Input cannot construct a mail handle".into()), span: *span });
            }
            **ty = resolved_ty;
        } else {
            errors.push(TypeError { kind: TypeErrorKind::UndefinedVariable(name_str), span: span.clone() });
        }
    }

    pub(crate) fn check_io_expr(
        &mut self,
        expr: &mut Expr,
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
    ) {
        self.check_expr(expr, symbols, errors);
    }

    pub(crate) fn check_halt(
        &mut self,
        level: HaltLevel,
        message: &mut Expr,
        mut code: Option<&mut Expr>,
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
        span: &Span,
    ) {
        self.check_expr(message, symbols, errors);
        if code.is_some() && level != HaltLevel::Fatal {
            errors.push(TypeError {
                kind: TypeErrorKind::HaltCodeOnNonFatal,
                span: span.clone(),
            });
        }
        if let Some(code_expr) = code.as_deref_mut() {
            let ty = self.check_expr(code_expr, symbols, errors);
            if ty != Type::Int {
                errors.push(TypeError {
                    kind: TypeErrorKind::TypeMismatch { expected: Type::Int, actual: ty },
                    span: code_expr.span.clone(),
                });
            }
            if let ExprKind::IntLiteral(v) = &code_expr.kind {
                if !(1..=255).contains(v) {
                    errors.push(TypeError {
                        kind: TypeErrorKind::HaltCodeOutOfRange(*v),
                        span: code_expr.span.clone(),
                    });
                }
            }
        }
    }

    pub(crate) fn check_wait(
        &mut self,
        expr: &mut Expr,
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
    ) {
        self.check_expr(expr, symbols, errors);
    }
}
