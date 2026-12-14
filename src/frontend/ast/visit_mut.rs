use super::{Argument, Expr, ExprKind, MatchArm, MatchPattern, MatchValue, Stmt, StmtKind};

pub(crate) trait VisitorMut {
    fn visit_stmt(&mut self, stmt: &mut Stmt) {
        walk_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &mut Expr) {
        walk_expr(self, expr);
    }

    fn visit_match_arm(&mut self, arm: &mut MatchArm) {
        walk_match_arm(self, arm);
    }
}

fn statements(visitor: &mut (impl VisitorMut + ?Sized), body: &mut [Stmt]) {
    for stmt in body {
        visitor.visit_stmt(stmt);
    }
}

fn optional_expr(visitor: &mut (impl VisitorMut + ?Sized), expr: &mut Option<Box<Expr>>) {
    if let Some(expr) = expr {
        visitor.visit_expr(expr);
    }
}

fn arguments(visitor: &mut (impl VisitorMut + ?Sized), args: &mut [Argument]) {
    for arg in args {
        visitor.visit_expr(arg.expr_mut());
    }
}

pub(crate) fn walk_stmt(visitor: &mut (impl VisitorMut + ?Sized), stmt: &mut Stmt) {
    match &mut stmt.kind {
        StmtKind::VarDecl { value, .. } | StmtKind::Return(value) => optional_expr(visitor, value),
        StmtKind::Assign { value, .. } | StmtKind::Print(value) | StmtKind::TerminalWrite(value)
        | StmtKind::ExprStmt(value) | StmtKind::Yield { value, .. } | StmtKind::YieldFrom(value)
        | StmtKind::Wait(value) => visitor.visit_expr(value),
        StmtKind::FunctionDef { body, .. } | StmtKind::MultiVarDecl(body) => statements(visitor, body),
        StmtKind::FiberDef { body, halt_arms, .. } => {
            statements(visitor, body);
            for arm in halt_arms {
                statements(visitor, &mut arm.body);
            }
        }
        StmtKind::FunctionCallStmt { args, .. } | StmtKind::FiberDecl { args, .. } => arguments(visitor, args),
        StmtKind::If { condition, then_branch, else_ifs, else_branch } => {
            visitor.visit_expr(condition);
            statements(visitor, then_branch);
            for (condition, body) in else_ifs {
                visitor.visit_expr(condition);
                statements(visitor, body);
            }
            if let Some(body) = else_branch {
                statements(visitor, body);
            }
        }
        StmtKind::Match { value, arms, else_arm, .. } => {
            visitor.visit_expr(value);
            for arm in arms {
                visitor.visit_match_arm(arm);
            }
            if let Some(body) = else_arm {
                statements(visitor, body);
            }
        }
        StmtKind::While { condition, body } => {
            visitor.visit_expr(condition);
            statements(visitor, body);
        }
        StmtKind::For { start, end, step, body, .. } => {
            visitor.visit_expr(start);
            visitor.visit_expr(end);
            optional_expr(visitor, step);
            statements(visitor, body);
        }
        StmtKind::JsonBind { json, path, .. } | StmtKind::JsonInject { json, mapping: path, .. } => {
            visitor.visit_expr(json);
            visitor.visit_expr(path);
        }
        StmtKind::NetRequestStmt { method, url, headers, body, timeout, binary, .. } => {
            visitor.visit_expr(method);
            visitor.visit_expr(url);
            optional_expr(visitor, headers);
            optional_expr(visitor, body);
            optional_expr(visitor, timeout);
            optional_expr(visitor, binary);
        }
        StmtKind::Serve { port, host, workers, max_body, routes, before, .. } => {
            visitor.visit_expr(port);
            optional_expr(visitor, host);
            optional_expr(visitor, workers);
            optional_expr(visitor, max_body);
            visitor.visit_expr(routes);
            optional_expr(visitor, before);
        }
        StmtKind::Halt { message, code, .. } => {
            visitor.visit_expr(message);
            optional_expr(visitor, code);
        }
        StmtKind::DatabaseDecl { fields, .. } => {
            for (_, value) in fields {
                visitor.visit_expr(value);
            }
        }
        StmtKind::Input(..) | StmtKind::Include { .. } | StmtKind::Break | StmtKind::Continue | StmtKind::YieldVoid => {}
    }
}

pub(crate) fn walk_match_arm(visitor: &mut (impl VisitorMut + ?Sized), arm: &mut MatchArm) {
    if let MatchPattern::Values(patterns) = &mut arm.pattern {
        for pattern in patterns {
            match pattern {
                MatchValue::Literal(value) => visitor.visit_expr(value),
                MatchValue::Range { start, end } => {
                    visitor.visit_expr(start);
                    visitor.visit_expr(end);
                }
            }
        }
    }
    optional_expr(visitor, &mut arm.guard);
    statements(visitor, &mut arm.body);
}

pub(crate) fn walk_expr(visitor: &mut (impl VisitorMut + ?Sized), expr: &mut Expr) {
    match &mut expr.kind {
        ExprKind::Binary { left, right, .. } | ExprKind::Index { receiver: left, index: right } => {
            visitor.visit_expr(left);
            visitor.visit_expr(right);
        }
        ExprKind::Unary { right, .. } | ExprKind::MemberAccess { receiver: right, .. }
        | ExprKind::Lambda { body: right, .. } | ExprKind::RandomChoice { set: right }
        | ExprKind::Yield(right) | ExprKind::As { expr: right, .. } => visitor.visit_expr(right),
        ExprKind::FunctionCall { args, .. } | ExprKind::ModuleCall { args, .. } => arguments(visitor, args),
        ExprKind::MethodCall { receiver, args, .. } => {
            visitor.visit_expr(receiver);
            arguments(visitor, args);
        }
        ExprKind::ArrayLiteral { elements } | ExprKind::ArrayOrSetLiteral { elements }
        | ExprKind::Tuple(elements) | ExprKind::TerminalCommand(_, elements) => {
            for element in elements {
                visitor.visit_expr(element);
            }
        }
        ExprKind::SetLiteral { elements, range, .. } => {
            for element in elements {
                visitor.visit_expr(element);
            }
            if let Some(range) = range {
                visitor.visit_expr(&mut range.start);
                visitor.visit_expr(&mut range.end);
                optional_expr(visitor, &mut range.step);
            }
        }
        ExprKind::RandomInt { min, max, step } | ExprKind::RandomFloat { min, max, step } => {
            visitor.visit_expr(min);
            visitor.visit_expr(max);
            optional_expr(visitor, step);
        }
        ExprKind::MapLiteral { elements, .. } => {
            for (key, value) in elements {
                visitor.visit_expr(key);
                visitor.visit_expr(value);
            }
        }
        ExprKind::DateFrom { value, format } => {
            visitor.visit_expr(value);
            optional_expr(visitor, format);
        }
        ExprKind::TableLiteral { rows, .. } => {
            for cell in rows.iter_mut().flatten() {
                visitor.visit_expr(cell);
            }
        }
        ExprKind::DatabaseLiteral(fields) => {
            for (_, value) in fields {
                visitor.visit_expr(value);
            }
        }
        ExprKind::MailLiteral(declaration) => {
            for field in &mut declaration.fields {
                visitor.visit_expr(&mut field.value);
            }
        }
        ExprKind::MailSend { receiver, fields } => {
            visitor.visit_expr(receiver);
            for field in fields {
                visitor.visit_expr(&mut field.value);
            }
        }
        ExprKind::IntLiteral(_) | ExprKind::FloatLiteral(_) | ExprKind::StringLiteral(_)
        | ExprKind::BoolLiteral(_) | ExprKind::Identifier(_) | ExprKind::RawBlock(_)
        | ExprKind::DateLiteral { .. } | ExprKind::Tag(_) => {}
    }
}
