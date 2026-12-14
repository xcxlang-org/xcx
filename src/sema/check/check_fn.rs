use crate::frontend::ast::{Stmt, Type};
use crate::sema::symbol::symbol_table::SymbolTable;
use crate::sema::error::type_error::TypeError;
use crate::sema::error::error_kind::TypeErrorKind;
use crate::error::Span;
use crate::intern::StringId;
use super::checker::Checker;

impl<'a> Checker<'a> {
    pub(crate) fn check_reserved_cast_name(&mut self, name: &StringId, errors: &mut Vec<TypeError>, span: &Span) {
        let name_str = self.interner.lookup(*name).trim().to_string();
        if matches!(name_str.as_str(), "i" | "f" | "s" | "b") {
            errors.push(TypeError {
                kind: TypeErrorKind::ReservedCastName(name_str),
                span: span.clone(),
            });
        }
    }

    pub(crate) fn check_func_def(
        &mut self,
        name: &StringId,
        params: &mut Vec<(Type, StringId)>,
        return_type: &mut Option<Box<Type>>,
        body: &mut Vec<Stmt>,
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
        span: &Span,
    ) {
        let name_str = self.interner.lookup(*name).trim().to_string();
        if !symbols.has(&name_str) {
            symbols.define(name_str.clone(), Type::Unknown, false);
        }

        if self.def_depth > 0 {
            errors.push(TypeError {
                kind: TypeErrorKind::NestedDefinition(name_str),
                span: span.clone(),
            });
            return;
        }

        let mut func_symbols = SymbolTable::new_with_parent(symbols);
        let prev_ctx = self.fiber_context.take();
        let prev_is_fib = self.is_fiber_context;

        self.fiber_context = Some(return_type.as_ref().map(|t| *t.clone()));
        self.is_fiber_context = false;

        func_symbols.enter_scope();

        for (ty, param_name) in params {
            let param_name = self.interner.lookup(*param_name).trim().to_string();
            if func_symbols.has_in_current_scope(&param_name) {
                errors.push(TypeError {
                    kind: TypeErrorKind::RedefinedVariable(param_name),
                    span: *span,
                });
            } else {
                func_symbols.define(param_name, ty.clone(), false);
            }
        }
        if !func_symbols.has_in_current_scope(&name_str) {
            func_symbols.define(name_str, Type::Unknown, false);
        }
        self.def_depth += 1;
        for s in body.iter_mut() {
            self.check_stmt(s, &mut func_symbols, errors);
        }
        if return_type.as_deref() == Some(&Type::Mail) && !super::check_mail_config::returns_handle(body) {
            errors.push(TypeError { kind: TypeErrorKind::Other("[S103] A mail-returning function must return a handle on every path".into()), span: *span });
        }
        self.def_depth -= 1;
        self.fiber_context = prev_ctx;
        self.is_fiber_context = prev_is_fib;
    }
}
