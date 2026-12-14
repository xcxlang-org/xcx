use crate::frontend::ast::{Expr, Type};
use crate::sema::symbol::symbol_table::SymbolTable;
use crate::sema::error::type_error::TypeError;
use crate::sema::error::error_kind::TypeErrorKind;
use crate::intern::StringId;
use super::checker::Checker;

impl<'a> Checker<'a> {
    pub(crate) fn check_net_request_stmt(
        &mut self,
        method: &mut Expr,
        url: &mut Expr,
        headers: &mut Option<Box<Expr>>,
        body: &mut Option<Box<Expr>>,
        timeout: &mut Option<Box<Expr>>,
        binary: &mut Option<Box<Expr>>,
        target: StringId,
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
    ) {
        self.check_expr(method, symbols, errors);
        self.check_expr(url, symbols, errors);
        if let Some(h) = headers { self.check_expr(h, symbols, errors); }
        if let Some(b) = body { self.check_expr(b, symbols, errors); }
        if let Some(t) = timeout { self.check_expr(t, symbols, errors); }
        if let Some(binary) = binary {
            let binary_type = self.check_expr(binary, symbols, errors);
            if binary_type != Type::Bool {
                errors.push(TypeError {
                    kind: TypeErrorKind::Other("'binary' must be a boolean".to_string()),
                    span: binary.span.clone(),
                });
            }
        }
        let name_str = self.interner.lookup(target).trim().to_string();
        symbols.define(name_str, Type::Json, false);
    }

    pub(crate) fn check_serve(
        &mut self,
        port: &mut Expr,
        host: &mut Option<Box<Expr>>,
        workers: &mut Option<Box<Expr>>,
        routes: &mut Expr,
        before: &mut Option<Box<Expr>>,
        route_hooks: &[(String, Vec<crate::intern::StringId>)],
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
    ) {
        self.check_expr(port, symbols, errors);
        if let Some(h) = host { self.check_expr(h, symbols, errors); }
        if let Some(w) = workers { self.check_expr(w, symbols, errors); }
        self.check_routes_expr(routes, symbols, errors);
        if let Some(b) = before.as_mut() {
            self.check_hooks_expr(b, symbols, errors);
        }
        for (_, hooks) in route_hooks {
            for hook in hooks {
                self.check_hook_name(*hook, symbols, errors);
            }
        }
    }

    fn check_hooks_expr(
        &mut self,
        expr: &mut Expr,
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
    ) {
        match &expr.kind {
            crate::frontend::ast::ExprKind::ArrayLiteral { elements } => {
                for elem in elements {
                    match &elem.kind {
                        crate::frontend::ast::ExprKind::Identifier(id) => {
                            self.check_hook_name(*id, symbols, errors);
                        }
                        _ => {
                            errors.push(TypeError {
                                kind: TypeErrorKind::Other(
                                    "'before' must be a list of hook fiber names".to_string(),
                                ),
                                span: elem.span.clone(),
                            });
                        }
                    }
                }
            }
            crate::frontend::ast::ExprKind::Identifier(_) => {
                self.check_routes_expr(expr, symbols, errors);
            }
            _ => {
                errors.push(TypeError {
                    kind: TypeErrorKind::Other(
                        "'before' must be a list of hook fiber names".to_string(),
                    ),
                    span: expr.span.clone(),
                });
            }
        }
    }

    fn check_hook_name(
        &mut self,
        id: crate::intern::StringId,
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
    ) {
        let name = self.interner.lookup(id).trim();
        if self.functions.get(name).is_none() && !symbols.has(name) {
            errors.push(TypeError {
                kind: TypeErrorKind::UndefinedVariable(name.to_string()),
                span: crate::error::Span::default(),
            });
        }
    }
}
