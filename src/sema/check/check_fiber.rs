use crate::frontend::ast::{Stmt, Type, Expr, ExprKind, Argument, DatabaseOpKind};
use crate::frontend::lexer::TokenKind;
use crate::sema::symbol::symbol_table::SymbolTable;
use crate::sema::error::type_error::TypeError;
use crate::sema::error::error_kind::{TypeErrorKind, D401_MESSAGE};
use crate::intern::StringId;
use crate::error::span::Span;
use super::checker::{Checker, FunctionSignature};

impl<'a> Checker<'a> {
    fn check_void_yield_value(&self, expr: &Expr, errors: &mut Vec<TypeError>, span: &Span) {
        if self.is_fiber_context
            && self.fiber_context == Some(None)
            && !self.fiber_has_halt_arms
            && !self.last_expr_was_db_io
            && !Self::is_network_yield(expr)
            && !Self::is_mail_yield(expr)
        {
            errors.push(TypeError { kind: TypeErrorKind::FiberTypeMismatch, span: span.clone() });
        }
    }

    fn is_mail_yield(expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::MailSend { .. } => true,
            ExprKind::As { expr, .. } => Self::is_mail_yield(expr),
            _ => false,
        }
    }

    fn is_network_yield(expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::ModuleCall { module: TokenKind::Net, .. } => true,
            ExprKind::MethodCall { receiver, .. }
            | ExprKind::MemberAccess { receiver, .. }
            | ExprKind::Index { receiver, .. } => Self::is_network_yield(receiver),
            ExprKind::As { expr, .. } => Self::is_network_yield(expr),
            _ => false,
        }
    }

    pub(crate) fn check_fiber_def(
        &mut self,
        name: &StringId,
        params: &mut Vec<(Type, StringId)>,
        return_type: &mut Option<Box<Type>>,
        body: &mut Vec<Stmt>,
        arms: &mut Vec<crate::frontend::ast::HaltArm>,
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
        span: &Span,
    ) {
        let name_str = self.interner.lookup(*name).trim().to_string();
        let var_type = Type::Fiber(return_type.clone());
        if !symbols.has(&name_str) {
            symbols.define(name_str.clone(), var_type.clone(), false);
        }

        if self.def_depth > 0 {
            errors.push(TypeError {
                kind: TypeErrorKind::NestedDefinition(name_str),
                span: span.clone(),
            });
            return;
        }

        let prev_fiber_ctx = self.fiber_context.take();
        let prev_has_yield = self.fiber_has_yield;
        let prev_is_fib = self.is_fiber_context;
        let prev_halt_arms = self.fiber_has_halt_arms;

        self.fiber_has_yield = false;
        self.fiber_context = Some(return_type.as_ref().map(|t| *t.clone()));
        self.is_fiber_context = true;
        self.fiber_has_halt_arms = !arms.is_empty();

        let mut child = SymbolTable::new_with_parent(symbols);
        child.enter_scope();
        child.define(name_str, var_type, false);

        for (ty, pname) in params {
            let pname_str = self.interner.lookup(*pname).trim().to_string();
            child.define(pname_str, ty.clone(), false);
        }
        let prev_loop = self.loop_depth;
        self.loop_depth = 0;
        self.def_depth += 1;
        for s in &mut *body {
            self.check_stmt(s, &mut child, errors);
        }
        self.def_depth -= 1;
        self.loop_depth = prev_loop;

        let mut seen_error_arm = false;
        let mut seen_fatal_arm = false;
        for arm in arms {
            let dup = match arm.level {
                crate::frontend::ast::HaltLevel::Error => {
                    let dup = seen_error_arm;
                    seen_error_arm = true;
                    dup
                }
                crate::frontend::ast::HaltLevel::Fatal => {
                    let dup = seen_fatal_arm;
                    seen_fatal_arm = true;
                    dup
                }
                crate::frontend::ast::HaltLevel::Alert => {
                    errors.push(TypeError {
                        kind: TypeErrorKind::Other(
                            "'on halt.alert' is not valid: halt.alert never aborts execution, so there is nothing to recover from.".to_string(),
                        ),
                        span: arm.span.clone(),
                    });
                    continue;
                }
            };
            if dup {
                errors.push(TypeError {
                    kind: TypeErrorKind::Other(format!(
                        "duplicate 'on halt.{}' arm in one fiber",
                        match arm.level {
                            crate::frontend::ast::HaltLevel::Error => "error",
                            _ => "fatal",
                        }
                    )),
                    span: arm.span.clone(),
                });
            }

            let mut arm_scope = SymbolTable::new_with_parent(&child);
            arm_scope.enter_scope();
            if let Some(bid) = &arm.binding {
                let bname = self.interner.lookup(*bid).trim().to_string();
                if arm_scope.has(&bname) {
                    errors.push(TypeError {
                        kind: TypeErrorKind::RedefinedVariable(bname),
                        span: arm.span.clone(),
                    });
                } else {
                    arm_scope.define(bname, Type::String, false);
                }
            }

            reject_return_in_stmts(&arm.body, errors);
            let arm_prev_loop = self.loop_depth;
            self.loop_depth = 0;
            for s in &mut arm.body {
                self.check_stmt(s, &mut arm_scope, errors);
            }
            self.loop_depth = arm_prev_loop;
        }

        if return_type.is_some() && super::return_flow::can_reach_body_end(body) {
            errors.push(TypeError {
                kind: TypeErrorKind::FiberMayEndWithoutReturn,
                span: span.clone(),
            });
        }

        self.fiber_context = prev_fiber_ctx;
        self.fiber_has_yield = prev_has_yield;
        self.is_fiber_context = prev_is_fib;
        self.fiber_has_halt_arms = prev_halt_arms;
    }

    pub(crate) fn check_fiber_decl(
        &mut self,
        inner_type: &mut Option<Box<Type>>,
        name: &StringId,
        fiber_name: &StringId,
        args: &mut Vec<Argument>,
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
        span: &Span,
    ) {
        let fiber_name_str = self.interner.lookup(*fiber_name).trim().to_string();

        self.check_argument_list(args, symbols, errors, false);

        let resolved_sig: Option<FunctionSignature> = if let Some(sig) = self.functions.get(&fiber_name_str).cloned() {
            Some(sig)
        } else if let Some(ty) = symbols.lookup(&fiber_name_str) {
            match ty {
                Type::Fiber(inner_ret) => {
                    Some(FunctionSignature {
                        params: vec![Type::Unknown; args.len()],
                        return_type: inner_ret.map(|t| *t),
                        is_fiber: true,
                    })
                }
                _ => None,
            }
        } else {
            None
        };

        if let Some(sig) = resolved_sig {
            if !sig.is_fiber {
                errors.push(TypeError {
                    kind: TypeErrorKind::UndefinedVariable(format!("{} is a func, not a fiber", fiber_name_str)),
                    span: span.clone(),
                });
            }
        } else {
            errors.push(TypeError {
                kind: TypeErrorKind::UndefinedVariable(format!("fiber '{}' not defined", fiber_name_str)),
                span: span.clone(),
            });
        }

        let name_str = self.interner.lookup(*name).trim().to_string();
        if symbols.has_in_current_scope(&name_str) {
            errors.push(TypeError { kind: TypeErrorKind::RedefinedVariable(name_str.clone()), span: span.clone() });
        }
        let var_type = Type::Fiber(inner_type.clone());
        symbols.define(name_str, var_type, false);
    }

    pub(crate) fn check_yield_stmt_with_target(
        &mut self,
        expr: &mut Expr,
        target: Option<&StringId>,
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
        span: &Span,
    ) {
        self.fiber_has_yield = true;
        let context = self.fiber_context.clone();
        

        let mut _yielded_ty = Type::Unknown;


        if context.is_none() {
             let prev_yield = self.in_yield_expr;
             self.in_yield_expr = true;
             self.last_expr_was_db_io = false;
             _yielded_ty = self.check_expr(expr, symbols, errors);
             self.in_yield_expr = prev_yield;
             
             if let Type::DatabaseOperation(DatabaseOpKind::Remove, _) = _yielded_ty {
                  errors.push(TypeError { 
                      kind: TypeErrorKind::Other(format!("{} before yielding", D401_MESSAGE)),
                      span: expr.span.clone() 
                  });
             }
        }

        match context {
            None => {}
            Some(None) => {
                let prev_yield = self.in_yield_expr;
                self.in_yield_expr = true;
                self.last_expr_was_db_io = false;
                _yielded_ty = self.check_expr(expr, symbols, errors);
                self.in_yield_expr = prev_yield;
                
                if let Type::DatabaseOperation(DatabaseOpKind::Remove, _) = _yielded_ty {
                    errors.push(TypeError { 
                        kind: TypeErrorKind::Other(format!("{} before yielding", D401_MESSAGE)),
                        span: expr.span.clone() 
                    });
                }
            }
            Some(Some(expected_yield_ty)) => {
                let prev_yield = self.in_yield_expr;
                self.in_yield_expr = true;
                self.last_expr_was_db_io = false;
                _yielded_ty = self.check_expr(expr, symbols, errors);
                self.in_yield_expr = prev_yield;
                
                if let Type::DatabaseOperation(DatabaseOpKind::Remove, _) = _yielded_ty {
                    errors.push(TypeError { 
                        kind: TypeErrorKind::Other(format!("{} before yielding", D401_MESSAGE)),
                        span: expr.span.clone() 
                    });
                }
                if _yielded_ty != Type::Unknown && !self.is_compatible(&expected_yield_ty, &_yielded_ty) {
                    if !self.last_expr_was_db_io {
                        errors.push(TypeError {
                            kind: TypeErrorKind::TypeMismatch { expected: expected_yield_ty.clone(), actual: _yielded_ty.clone() },
                            span: expr.span.clone(),
                        });
                    }
                }
            }
        }

        self.check_void_yield_value(expr, errors, span);

        if let Some(t_id) = target {
            let t_name = self.interner.lookup(*t_id).trim().to_string();
            symbols.define(t_name, _yielded_ty.clone(), false);
        }

        if !self.is_fiber_context && (self.def_depth > 0 || !self.last_expr_was_db_io) {
            errors.push(TypeError { kind: TypeErrorKind::YieldOutsideFiber, span: span.clone() });
        }
    }

    pub(crate) fn check_yield_expr(
        &mut self,
        expr: &Expr,
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
        span: &Span,
        sqlite_query: &mut bool,
    ) -> Type {
        self.fiber_has_yield = true;
        let prev_yield = self.in_yield_expr;
        self.in_yield_expr = true;
        self.last_expr_was_db_io = false;
        let ty = self.check_expr_with_origin(expr, symbols, errors, None, sqlite_query);
        self.in_yield_expr = prev_yield;
        self.check_void_yield_value(expr, errors, span);
        
        if !self.is_fiber_context && (self.def_depth > 0 || !self.last_expr_was_db_io) {
            errors.push(TypeError { kind: TypeErrorKind::YieldOutsideFiber, span: span.clone() });
        }
        ty
    }

    pub(crate) fn check_yield_from(
        &mut self,
        expr: &mut Expr,
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
        span: &Span,
    ) {
        self.fiber_has_yield = true;
        if !self.is_fiber_context {
            errors.push(TypeError { kind: TypeErrorKind::YieldOutsideFiber, span: span.clone() });
        }
        let expr_ty = self.check_expr(expr, symbols, errors);
        match &expr_ty {
            Type::Fiber(_) | Type::Unknown => {}
            _ => {
                errors.push(TypeError {
                    kind: TypeErrorKind::Other("'yield from' expects a fiber expression".to_string()),
                    span: expr.span.clone(),
                });
            }
        }
    }

    pub(crate) fn check_yield_void(&mut self, errors: &mut Vec<TypeError>, span: &Span) {
        if !self.is_fiber_context {
            errors.push(TypeError { kind: TypeErrorKind::YieldOutsideFiber, span: span.clone() });
        } else if matches!(self.fiber_context, Some(Some(_))) {
            errors.push(TypeError { kind: TypeErrorKind::MissingTypedFiberYieldValue, span: span.clone() });
        }
    }
    pub(crate) fn check_return(
        &mut self,
        expr: &mut Option<Box<Expr>>,
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
        span: &Span,
    ) {
        let context = self.fiber_context.clone();
        match context {
            Some(Some(expected)) => {
                if let Some(e) = expr {
                    let actual = self.check_expr(e, symbols, errors);
                    if let Type::DatabaseOperation(crate::frontend::ast::DatabaseOpKind::Remove, _) = actual {
                        errors.push(TypeError { 
                            kind: TypeErrorKind::Other(format!("{} before returning", D401_MESSAGE)),
                            span: e.span.clone() 
                        });
                    }
                    if actual != Type::Unknown && !self.is_compatible(&expected, &actual) {
                        errors.push(TypeError {
                            kind: TypeErrorKind::TypeMismatch { expected, actual },
                            span: e.span.clone(),
                        });
                    }
                } else {
                    errors.push(TypeError {
                        kind: TypeErrorKind::ReturnTypeMismatchInFiber,
                        span: span.clone(),
                    });
                }
            }
            Some(None) => {
                if let Some(e) = expr {
                    errors.push(TypeError {
                        kind: TypeErrorKind::Other("Void fiber cannot return a value".to_string()),
                        span: e.span.clone(),
                    });
                    let _ = self.check_expr(e, symbols, errors);
                }
            }
            None => {
                if let Some(e) = expr {
                    self.check_expr(e, symbols, errors);
                }
            }
        }
    }
}


fn reject_return_in_stmts(stmts: &[Stmt], errors: &mut Vec<TypeError>) {
    for s in stmts {
        let span = s.span.clone();
        match &s.kind {
            crate::frontend::ast::StmtKind::Return(_) => {
                errors.push(TypeError {
                    kind: TypeErrorKind::Other(
                        "'return' is not allowed inside an 'on halt.level' arm — the arm's terminator is implicit".to_string(),
                    ),
                    span,
                });
            }
            crate::frontend::ast::StmtKind::If { then_branch, else_ifs, else_branch, .. } => {
                reject_return_in_stmts(then_branch, errors);
                for (_, branch) in else_ifs.iter() {
                    reject_return_in_stmts(branch, errors);
                }
                if let Some(branch) = else_branch {
                    reject_return_in_stmts(branch, errors);
                }
            }
            crate::frontend::ast::StmtKind::While { body, .. } | crate::frontend::ast::StmtKind::For { body, .. } => {
                reject_return_in_stmts(body, errors);
            }
            _ => {}
        }
    }
}
