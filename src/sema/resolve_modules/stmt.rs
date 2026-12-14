use crate::frontend::ast::{MatchPattern, MatchValue, Stmt, StmtKind};
use super::Resolver;

impl Resolver<'_> {
    pub(super) fn statement(&mut self, statement: &mut Stmt, mail_bound: &mut bool) {
        match &mut statement.kind {
            StmtKind::VarDecl { name, value, .. } => {
                self.optional(value, mail_bound);
                self.bind(*name, mail_bound);
            }
            StmtKind::Print(value) | StmtKind::TerminalWrite(value) | StmtKind::ExprStmt(value)
            | StmtKind::YieldFrom(value) | StmtKind::Wait(value) => {
                self.expression(value, mail_bound);
            }
            StmtKind::Assign { name, value } => {
                self.assign(*name);
                self.expression(value, mail_bound);
            }
            StmtKind::If { condition, then_branch, else_ifs, else_branch } => {
                self.expression(condition, mail_bound);
                self.scope(then_branch, *mail_bound);
                for (condition, branch) in else_ifs {
                    self.expression(condition, mail_bound);
                    self.scope(branch, *mail_bound);
                }
                if let Some(branch) = else_branch { self.scope(branch, *mail_bound); }
            }
            StmtKind::Match { value, arms, else_arm, target, .. } => {
                self.expression(value, mail_bound);
                for arm in arms {
                    let mut local_bound = *mail_bound;
                    match &mut arm.pattern {
                        MatchPattern::Alias(name) => self.bind(*name, &mut local_bound),
                        MatchPattern::Values(values) => {
                            for value in values {
                                match value {
                                    MatchValue::Literal(value) => self.expression(value, &mut local_bound),
                                    MatchValue::Range { start, end } => {
                                        self.expression(start, &mut local_bound);
                                        self.expression(end, &mut local_bound);
                                    }
                                }
                            }
                        }
                    }
                    self.optional(&mut arm.guard, &mut local_bound);
                    self.statements(&mut arm.body, &mut local_bound);
                }
                if let Some(branch) = else_arm { self.scope(branch, *mail_bound); }
                if let Some((_, _, name)) = target { self.bind(*name, mail_bound); }
            }
            StmtKind::While { condition, body } => {
                self.expression(condition, mail_bound);
                self.scope(body, *mail_bound);
            }
            StmtKind::For { var_name, value_name, start, end, step, body, .. } => {
                self.expression(start, mail_bound);
                self.expression(end, mail_bound);
                self.optional(step, mail_bound);
                let mut local_bound = *mail_bound;
                self.bind(*var_name, &mut local_bound);
                if let Some(name) = value_name { self.bind(*name, &mut local_bound); }
                self.scope(body, local_bound);
            }
            StmtKind::Halt { message, code, .. } => {
                self.expression(message, mail_bound);
                self.optional(code, mail_bound);
            }
            StmtKind::FunctionDef { params, body, .. } => {
                let mut local_bound = *mail_bound;
                for (_, name) in params { self.bind(*name, &mut local_bound); }
                self.scope(body, local_bound);
            }
            StmtKind::FiberDef { params, body, halt_arms, .. } => {
                let mut local_bound = *mail_bound;
                for (_, name) in params { self.bind(*name, &mut local_bound); }
                self.statements(body, &mut local_bound);
                for arm in halt_arms {
                    let mut arm_bound = local_bound;
                    if let Some(name) = arm.binding { self.bind(name, &mut arm_bound); }
                    self.scope(&mut arm.body, arm_bound);
                }
            }
            StmtKind::Return(value) => self.optional(value, mail_bound),
            StmtKind::FunctionCallStmt { args, .. } => self.arguments(args, mail_bound),
            StmtKind::JsonBind { json, path, target } => {
                self.assign(*target);
                self.expression(json, mail_bound);
                self.expression(path, mail_bound);
            }
            StmtKind::JsonInject { json, mapping, .. } => {
                self.expression(json, mail_bound);
                self.expression(mapping, mail_bound);
            }
            StmtKind::FiberDecl { name, args, .. } => {
                self.arguments(args, mail_bound);
                self.bind(*name, mail_bound);
            }
            StmtKind::Yield { value, target } => {
                self.expression(value, mail_bound);
                if let Some(name) = target {
                    self.assign(*name);
                    self.bind(*name, mail_bound);
                }
            }
            StmtKind::DatabaseDecl { name, fields } => {
                self.bind(*name, mail_bound);
                for (_, value) in fields { self.expression(value, mail_bound); }
            }
            StmtKind::NetRequestStmt { method, url, headers, body, timeout, binary, target } => {
                self.expression(method, mail_bound);
                self.expression(url, mail_bound);
                self.optional(headers, mail_bound);
                self.optional(body, mail_bound);
                self.optional(timeout, mail_bound);
                self.optional(binary, mail_bound);
                self.bind(*target, mail_bound);
            }
            StmtKind::Serve { port, host, workers, max_body, routes, before, .. } => {
                self.expression(port, mail_bound);
                self.optional(host, mail_bound);
                self.optional(workers, mail_bound);
                self.optional(max_body, mail_bound);
                self.expression(routes, mail_bound);
                self.optional(before, mail_bound);
            }
            StmtKind::MultiVarDecl(statements) => self.statements(statements, mail_bound),
            StmtKind::Input(_, _) | StmtKind::Break | StmtKind::Continue
            | StmtKind::Include { .. } | StmtKind::YieldVoid => {}
        }
    }
}
