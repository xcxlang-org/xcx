mod expr;
mod stmt;

use crate::frontend::ast::{Argument, Expr, Program, Stmt};
use crate::error::Span;
use crate::intern::{Interner, StringId};
use crate::mail::contract::TemplateOperation;
use crate::sema::error::error_kind::TypeErrorKind;
use crate::sema::error::type_error::TypeError;
use std::collections::HashSet;

pub(crate) fn resolve(
    program: &mut Program,
    interner: &Interner,
    mut mail_bound: bool,
    assignments: &mut HashSet<StringId>,
) -> Vec<TypeError> {
    let mut errors = Vec::new();
    let mail = interner.get_id("mail");
    let track_assignments = interner.get_id("send").is_some();
    if mail.is_some() || track_assignments {
        Resolver { mail, interner, errors: &mut errors, assignments: track_assignments.then_some(assignments) }
            .statements(&mut program.stmts, &mut mail_bound);
    }
    errors
}

struct Resolver<'a> {
    mail: Option<StringId>,
    interner: &'a Interner,
    errors: &'a mut Vec<TypeError>,
    assignments: Option<&'a mut HashSet<StringId>>,
}

impl Resolver<'_> {
    fn validate_call(&mut self, method: StringId, arguments: &[Argument], span: Span) {
        let name = self.interner.lookup(method);
        let Some(operation) = TemplateOperation::from_name(name) else {
            self.errors.push(TypeError {
                kind: TypeErrorKind::Other(format!("[S110] Unknown mail operation: {name}")), span,
            });
            return;
        };
        let expected = if operation == TemplateOperation::Escape { 1 } else { 2 };
        if arguments.len() != expected {
            self.errors.push(TypeError {
                kind: TypeErrorKind::InvalidArgumentCount { expected, actual: arguments.len() }, span,
            });
        }
    }

    fn bind(&self, name: StringId, mail_bound: &mut bool) {
        *mail_bound |= Some(name) == self.mail;
    }

    fn assign(&mut self, name: StringId) {
        if let Some(assignments) = &mut self.assignments { assignments.insert(name); }
    }

    fn statements(&mut self, statements: &mut [Stmt], mail_bound: &mut bool) {
        for statement in statements {
            self.statement(statement, mail_bound);
        }
    }

    fn scope(&mut self, statements: &mut [Stmt], mut mail_bound: bool) {
        self.statements(statements, &mut mail_bound);
    }

    fn optional(&mut self, value: &mut Option<Box<Expr>>, mail_bound: &mut bool) {
        if let Some(value) = value {
            self.expression(value, mail_bound);
        }
    }

    fn arguments(&mut self, arguments: &mut [Argument], mail_bound: &mut bool) {
        for argument in arguments {
            self.expression(argument.expr_mut(), mail_bound);
        }
    }
}
