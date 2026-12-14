use crate::error::Span;
use crate::frontend::ast::{Expr, ExprKind, Type};
use crate::frontend::ast::mail::{env_argument, MailDeclaration};
use crate::frontend::lexer::TokenKind;
use crate::mail::contract::{MailError, MailFieldKind as Field, ALLOW_DOMAIN_LIMIT, HEADER_VALUE_LIMIT};
use crate::mail::policy;
use crate::sema::error::{error_kind::TypeErrorKind, type_error::TypeError};
use crate::sema::symbol::symbol_table::SymbolTable;
use super::checker::Checker;

fn diagnostic(errors: &mut Vec<TypeError>, span: Span, reason: impl std::fmt::Display) {
    errors.push(TypeError { kind: TypeErrorKind::Other(format!("[S504] Mail configuration: {reason}")), span });
}

pub(super) fn accepts_field_type(expected: &Type, actual: &Type) -> bool {
    match (expected, actual) {
        (_, Type::Json | Type::Unknown) => true,
        (Type::Array(expected), Type::Array(actual)) => accepts_field_type(expected, actual),
        _ => expected == actual,
    }
}

pub(super) fn text<'a>(expression: &Expr, interner: &'a crate::intern::Interner) -> Option<&'a str> {
    if let ExprKind::StringLiteral(id) = expression.kind { Some(interner.lookup(id)) } else { None }
}

fn number(expression: &Expr) -> Option<i64> {
    match &expression.kind {
        ExprKind::IntLiteral(value) => Some(*value),
        ExprKind::Unary { op: TokenKind::Minus, right } => number(right)?.checked_neg(),
        _ => None,
    }
}

fn flag(declaration: &MailDeclaration, field: Field) -> Option<bool> {
    match declaration.fields.iter().find(|value| value.kind == Some(field)) {
        None => Some(false),
        Some(value) => if let ExprKind::BoolLiteral(value) = value.value.kind { Some(value) } else { None },
    }
}

pub(super) fn returns_handle(body: &[crate::frontend::ast::Stmt]) -> bool {
    use crate::frontend::ast::{HaltLevel, StmtKind};
    body.iter().any(|statement| match &statement.kind {
        StmtKind::Return(Some(_)) | StmtKind::Halt { level: HaltLevel::Error | HaltLevel::Fatal, .. } => true,
        StmtKind::If { then_branch, else_ifs, else_branch: Some(else_branch), .. } => {
            returns_handle(then_branch) && else_ifs.iter().all(|(_, body)| returns_handle(body)) && returns_handle(else_branch)
        }
        StmtKind::Match { arms, else_arm: Some(else_arm), .. } => {
            arms.iter().all(|arm| returns_handle(&arm.body)) && returns_handle(else_arm)
        }
        _ => false,
    })
}

impl<'a> Checker<'a> {
    pub(crate) fn check_mail_declaration(&mut self, declaration: &MailDeclaration, symbols: &mut SymbolTable<'_>, errors: &mut Vec<TypeError>, span: Span) -> Type {
        let mut fields = 0u16;
        let plaintext = flag(declaration, Field::AllowPlaintext);
        for field in &declaration.fields {
            let Some(kind) = field.kind else {
                diagnostic(errors, field.span, format!("unsupported field '{}'", self.interner.lookup(field.name)));
                continue;
            };
            if fields & kind.mask() != 0 { diagnostic(errors, field.span, "duplicate field"); }
            fields |= kind.mask();
            if kind.credential() {
                let valid_method = matches!(&field.value.kind, ExprKind::ModuleCall { method, args, .. }
                    if self.interner.lookup(*method) == "get" && args.iter().all(|argument| matches!(argument, crate::frontend::ast::Argument::Positional(_))));
                let key = env_argument(&field.value).filter(|_| valid_method);
                if let Some(key) = key {
                    let actual = self.check_expr(key, symbols, errors);
                    let valid_name = text(key, self.interner).is_none_or(|name| policy::env_name(name).is_ok());
                    if !accepts_field_type(&Type::String, &actual) || !valid_name {
                        errors.push(TypeError { kind: TypeErrorKind::Other("[S501] Mail credential binding requires a valid string environment name".into()), span: field.span });
                    }
                } else {
                    errors.push(TypeError { kind: TypeErrorKind::Other("[S501] Mail credentials must use env.get(...)".into()), span: field.span });
                }
                continue;
            }
            let actual = self.check_expr(&field.value, symbols, errors);
            let expected = match kind {
                Field::Port | Field::Rate | Field::Retries => Type::Int,
                Field::AllowPlaintext | Field::DryRun => Type::Bool,
                Field::Allow => Type::Array(Box::new(Type::String)),
                _ => Type::String,
            };
            if !accepts_field_type(&expected, &actual) {
                errors.push(TypeError { kind: TypeErrorKind::TypeMismatch { expected, actual }, span: field.value.span });
            }
            match kind {
                Field::Port | Field::Rate | Field::Retries => {
                    if let Some(value) = number(&field.value) {
                        let valid = match kind { Field::Port => (1..=65535).contains(&value), Field::Rate => value > 0, _ => (0..=3).contains(&value) };
                        if !valid { diagnostic(errors, field.span, format!("invalid {}", kind.name())); }
                    }
                }
                Field::Tls => {
                    if text(&field.value, self.interner).is_some_and(|value| !matches!(value, "implicit" | "starttls")) {
                        diagnostic(errors, field.span, "TLS must be implicit or starttls");
                    }
                }
                Field::Host => {
                    if let Some(value) = text(&field.value, self.interner) {
                        if let Err(error) = policy::host(value, plaintext) { self.mail_policy_error(error, field.span, errors); }
                    }
                }
                Field::From => {
                    if let Some(value) = text(&field.value, self.interner) {
                        if value.is_empty() || value.len() > HEADER_VALUE_LIMIT || value.bytes().any(|byte| matches!(byte, 0 | b'\r' | b'\n')) {
                            diagnostic(errors, field.span, "invalid sender header");
                        }
                    }
                }
                Field::Allow => {
                    if let ExprKind::ArrayLiteral { elements } | ExprKind::ArrayOrSetLiteral { elements } = &field.value.kind {
                        if elements.is_empty() || elements.len() > ALLOW_DOMAIN_LIMIT { diagnostic(errors, field.span, "allow must contain 1 through 256 domains"); }
                        for element in elements {
                            if let Some(value) = text(element, self.interner) {
                                if let Err(error) = policy::domain(value) { self.mail_policy_error(error, element.span, errors); }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        for kind in [Field::Host, Field::Port, Field::From, Field::Allow] {
            if fields & kind.mask() == 0 { diagnostic(errors, span, format!("missing {}", kind.name())); }
        }
        if let Err(error) = policy::modes(plaintext, flag(declaration, Field::DryRun), fields & Field::Tls.mask() != 0, fields & Field::User.mask() != 0, fields & Field::Pass.mask() != 0) {
            self.mail_policy_error(error, span, errors);
        }
        Type::Mail
    }

    fn mail_policy_error(&self, error: MailError, span: Span, errors: &mut Vec<TypeError>) {
        let reason = match error {
            MailError::Configuration(reason) => reason,
            MailError::Capacity => "exceeds the configured resource bound",
            MailError::HeaderInjection => "invalid header control character",
            MailError::Template(_) => unreachable!("configuration policy returned a template error"),
        };
        diagnostic(errors, span, reason);
    }
}
