use crate::frontend::ast::{Type, Expr, ExprKind};
use crate::sema::symbol::symbol_table::SymbolTable;
use crate::sema::error::type_error::TypeError;
use crate::sema::error::error_kind::TypeErrorKind;
use crate::error::span::Span;
use crate::intern::StringId;
use super::checker::Checker;

impl<'a> Checker<'a> {

    pub(crate) fn check_var_decl(
        &mut self,
        is_const: bool,
        ty: &mut Box<Type>,
        name: &StringId,
        value: &mut Option<Box<Expr>>,
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
        span: &Span,
    ) {
        let name_str_raw = self.interner.lookup(*name);
        let name_str = name_str_raw.trim().to_string();
        if **ty == Type::Mail && value.is_none() {
            errors.push(TypeError {
                kind: TypeErrorKind::Other("[S504] A mail handle requires an initializer".into()), span: *span,
            });
        }
        if symbols.has(&name_str) {
            errors.push(TypeError {
                kind: TypeErrorKind::RedefinedVariable(name_str.clone()),
                span: span.clone(),
            });
        }
        if let Some(val) = value {
            let val_ty = self.check_expr_with_context(val, symbols, errors, Some(*ty.clone()));
            if **ty != Type::Unknown && val_ty != Type::Unknown {
                if !self.is_compatible(ty, &val_ty) {
                    errors.push(TypeError {
                        kind: TypeErrorKind::TypeMismatch {
                            expected: (**ty).clone(),
                            actual: val_ty.clone(),
                        },
                        span: val.span.clone(),
                    });
                }
                if let (Type::Table(e_cols), Type::Table(a_cols)) = (&**ty, &val_ty) {
                    if e_cols.is_empty() && !a_cols.is_empty() {
                        **ty = val_ty.clone();
                    }
                }
                if let (Type::Map(expected_key, expected_value), Type::Map(actual_key, actual_value)) = (&**ty, &val_ty) {
                    let key = if **expected_key == Type::Unknown { actual_key.clone() } else { expected_key.clone() };
                    let value = if **expected_value == Type::Unknown { actual_value.clone() } else { expected_value.clone() };
                    **ty = Type::Map(key, value);
                }
            }
            if **ty == Type::Unknown {
                **ty = val_ty;
            }
        }
        let var_ty = *ty.clone();
        let domains = if var_ty == Type::Mail && !self.assignments.contains(name) {
            value.as_deref().and_then(|value| self.known_mail_domains(value, symbols))
        } else { None };
        if let Some(domains) = domains { symbols.set_mail_domains(name_str.clone(), domains); }
        symbols.define(name_str, var_ty, is_const);
    }

    pub(crate) fn check_routes_expr(&mut self, expr: &Expr, symbols: &mut SymbolTable<'_>, errors: &mut Vec<TypeError>) {
        match &expr.kind {
            ExprKind::ArrayLiteral { elements } | ExprKind::Tuple(elements) => {
                for elem in elements {
                    self.check_routes_expr(elem, symbols, errors);
                }
            }
            ExprKind::Binary { right, .. } => {
                self.check_routes_expr(right, symbols, errors);
            }
            ExprKind::Identifier(id) => {
                let name = self.interner.lookup(*id).trim();
                if self.functions.get(name).is_none() && !symbols.has(name) {
                    if name != "*" && name != "_" {
                        errors.push(TypeError {
                            kind: TypeErrorKind::UndefinedVariable(name.to_string()),
                            span: expr.span.clone(),
                        });
                    }
                }
            }
            ExprKind::StringLiteral(_) => {}
            _ => {}
        }
    }
    pub(crate) fn check_database_decl(
        &mut self,
        name: &StringId,
        fields: &mut Vec<(StringId, Box<Expr>)>,
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
        _span: &Span,
    ) {
        let name_str = self.interner.lookup(*name).trim().to_string();
        symbols.define(name_str, Type::Database, false);

        for (_, val) in fields {
            self.check_expr(val, symbols, errors);
        }
    }
}
