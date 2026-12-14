use crate::frontend::ast::{Stmt, Expr, MatchPattern, MatchValue, Type};
use crate::sema::symbol::symbol_table::SymbolTable;
use crate::sema::error::type_error::TypeError;
use crate::sema::error::error_kind::TypeErrorKind;
use super::checker::Checker;

impl<'a> Checker<'a> {

    pub(crate) fn check_match(
        &mut self,
        value: &mut Expr,
        arms: &mut Vec<crate::frontend::ast::MatchArm>,
        else_arm: &mut Option<Vec<Stmt>>,
        target: &mut Option<(bool, Box<Type>, crate::intern::StringId)>,
        value_ty: &mut Type,
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
    ) {
        let ty = self.check_expr(value, symbols, errors);
        *value_ty = ty.clone();

        if let Some((_, _, name)) = target.as_ref() {
            let raw = self.interner.lookup(*name);
            let name_str = raw.trim().to_string();
            if symbols.has(&name_str) {
                errors.push(TypeError {
                    kind: TypeErrorKind::RedefinedVariable(name_str.clone()),
                    span: value.span.clone(),
                });
            }
        }

        let target_name = target.as_ref().map(|(_, _, name)| *name);

        for arm in arms.iter_mut() {
            symbols.enter_scope();
            match &mut arm.pattern {
                MatchPattern::Values(values) => {
                    for v in values.iter_mut() {
                        match v {
                            MatchValue::Literal(lit) => {
                                let lit_ty = self.check_expr(lit, symbols, errors);

                                let cross_numeric = matches!((&ty, &lit_ty), (Type::Int, Type::Float) | (Type::Float, Type::Int));
                                if ty != Type::Unknown && lit_ty != Type::Unknown
                                    && !cross_numeric && !self.is_compatible(&ty, &lit_ty)
                                {
                                    errors.push(TypeError {
                                        kind: TypeErrorKind::TypeMismatch { expected: ty.clone(), actual: lit_ty },
                                        span: lit.span.clone(),
                                    });
                                }
                            }
                            MatchValue::Range { start, end } => {
                                let start_ty = self.check_expr(start, symbols, errors);
                                if start_ty != Type::Int && start_ty != Type::Unknown {
                                    errors.push(TypeError {
                                        kind: TypeErrorKind::TypeMismatch { expected: Type::Int, actual: start_ty },
                                        span: start.span.clone(),
                                    });
                                }
                                let end_ty = self.check_expr(end, symbols, errors);
                                if end_ty != Type::Int && end_ty != Type::Unknown {
                                    errors.push(TypeError {
                                        kind: TypeErrorKind::TypeMismatch { expected: Type::Int, actual: end_ty },
                                        span: end.span.clone(),
                                    });
                                }
                                if ty != Type::Int && ty != Type::Unknown {
                                    errors.push(TypeError {
                                        kind: TypeErrorKind::TypeMismatch { expected: Type::Int, actual: ty.clone() },
                                        span: end.span.clone(),
                                    });
                                }
                            }
                        }
                    }
                }
                MatchPattern::Alias(name) => {
                    let raw = self.interner.lookup(*name);
                    let name_str = raw.trim().to_string();

                    if symbols.has(&name_str) || target_name == Some(*name) {
                        errors.push(TypeError {
                            kind: TypeErrorKind::RedefinedVariable(name_str),
                            span: arm.span.clone(),
                        });
                    } else {
                        symbols.define(name_str, ty.clone(), false);
                    }
                }
            }

            if let Some(guard) = arm.guard.as_mut() {
                let guard_ty = self.check_expr(guard, symbols, errors);
                if guard_ty != Type::Bool && guard_ty != Type::Unknown {
                    errors.push(TypeError {
                        kind: TypeErrorKind::TypeMismatch { expected: Type::Bool, actual: guard_ty },
                        span: guard.span.clone(),
                    });
                }
            }

            self.check_match_body(arm.body.as_mut(), target.as_ref().map(|(_, ty, _)| ty.as_ref()), symbols, errors);
            symbols.exit_scope();
        }

        if let Some(branch) = else_arm.as_mut() {
            symbols.enter_scope();
            self.check_match_body(branch, target.as_ref().map(|(_, ty, _)| ty.as_ref()), symbols, errors);
            symbols.exit_scope();
        }


        if target.is_some() {
            if else_arm.is_none()
                && !arms.iter().any(|arm| matches!(arm.pattern, MatchPattern::Alias(_)) && arm.guard.is_none())
            {
                errors.push(TypeError {
                    kind: TypeErrorKind::MatchIndefiniteValue,
                    span: value.span.clone(),
                });
            }
        }


        if let Some((is_const, decl_ty, name)) = target.as_ref() {
            let raw = self.interner.lookup(*name);
            let name_str = raw.trim().to_string();
            symbols.define(name_str, (**decl_ty).clone(), *is_const);
        }
    }


    fn check_match_body(
        &mut self,
        body: &mut Vec<Stmt>,
        target_ty: Option<&Type>,
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
    ) {
        if let Some(decl_ty) = target_ty {
            for stmt in body.iter_mut() {
                if let Stmt { kind: crate::frontend::ast::StmtKind::ExprStmt(expr), span } = stmt {
                    let expr_ty = self.check_expr(expr, symbols, errors);
                    if *decl_ty != Type::Unknown && expr_ty != Type::Unknown && !self.is_compatible(decl_ty, &expr_ty) {
                        errors.push(TypeError {
                            kind: TypeErrorKind::TypeMismatch { expected: decl_ty.clone(), actual: expr_ty },
                            span: span.clone(),
                        });
                    }
                } else {
                    self.check_stmt(stmt, symbols, errors);
                }
            }
        } else {
            for stmt in body.iter_mut() {
                self.check_stmt(stmt, symbols, errors);
            }
        }
    }
}
