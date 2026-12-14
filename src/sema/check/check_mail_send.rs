use std::sync::Arc;
use crate::error::Span;
use crate::frontend::ast::{Expr, ExprKind, Type, mail::MessageField};
use crate::mail::{contract::{ALLOW_DOMAIN_LIMIT, MailFieldKind, MessageFieldKind as Field}, policy};
use crate::runtime::builtin::mail::address::Mailbox;
use crate::sema::error::{error_kind::TypeErrorKind, type_error::TypeError};
use crate::sema::symbol::symbol_table::SymbolTable;
use super::check_mail_config::{accepts_field_type, text};
use super::checker::Checker;

fn diagnostic(errors: &mut Vec<TypeError>, span: Span, message: impl Into<String>) {
    errors.push(TypeError { kind: TypeErrorKind::Other(message.into()), span });
}

fn elements(expr: &Expr) -> Option<&[Expr]> {
    match &expr.kind {
        ExprKind::ArrayLiteral { elements } | ExprKind::ArrayOrSetLiteral { elements } => Some(elements),
        _ => None,
    }
}

impl Checker<'_> {
    pub(super) fn known_mail_domains(&self, expr: &Expr, symbols: &SymbolTable<'_>) -> Option<Arc<[String]>> {
        match &expr.kind {
            ExprKind::Identifier(name) => symbols.mail_domains(self.interner.lookup(*name)),
            ExprKind::MailLiteral(declaration) => {
                let field = declaration.fields.iter().find(|field| field.kind == Some(MailFieldKind::Allow))?;
                let values = elements(&field.value)?;
                if values.is_empty() || values.len() > ALLOW_DOMAIN_LIMIT { return None; }
                let domains = values.iter().map(|expr| {
                    Some(policy::domain(text(expr, self.interner)?).ok()?.to_ascii_lowercase())
                }).collect::<Option<Vec<_>>>()?;
                Some(domains.into())
            }
            _ => None,
        }
    }

    pub(super) fn check_mail_send(
        &mut self,
        receiver: &Expr,
        fields: &[MessageField],
        symbols: &mut SymbolTable<'_>,
        errors: &mut Vec<TypeError>,
        span: Span,
    ) -> Type {
        let actual = self.check_expr(receiver, symbols, errors);
        if !matches!(actual, Type::Mail | Type::Unknown) {
            errors.push(TypeError { kind: TypeErrorKind::TypeMismatch { expected: Type::Mail, actual }, span: receiver.span });
        }
        if self.is_fiber_context && !self.in_yield_expr {
            diagnostic(errors, span, "[S505] Mail send in a fiber requires yield");
        }
        let domains = self.known_mail_domains(receiver, symbols);
        let mut seen = 0;
        for field in fields {
            let Some(kind) = field.kind else {
                self.check_expr(&field.value, symbols, errors);
                diagnostic(errors, field.span, format!("[S504] Unknown mail message field '{}'", self.interner.lookup(field.name)));
                continue;
            };
            if seen & kind.mask() != 0 {
                diagnostic(errors, field.span, format!("[S504] Duplicate mail message field '{}'", kind.name()));
            }
            seen |= kind.mask();
            let expected = match kind {
                Field::To | Field::Cc | Field::Bcc | Field::Attachments => Type::Array(Box::new(Type::String)),
                _ => Type::String,
            };
            let actual = self.check_expr_with_context(&field.value, symbols, errors, Some(expected.clone()));
            if !accepts_field_type(&expected, &actual) {
                errors.push(TypeError { kind: TypeErrorKind::TypeMismatch { expected, actual }, span: field.value.span });
            }
            if let Some(values) = elements(&field.value)
                && matches!(kind, Field::To | Field::Cc | Field::Bcc) {
                if kind == Field::To && values.is_empty() {
                    diagnostic(errors, field.value.span, "[S504] Mail send requires at least one recipient");
                }
                let Some(domains) = &domains else { continue; };
                for value in values {
                    if let Some(address) = text(value, self.interner)
                        && let Ok(mailbox) = Mailbox::parse(address)
                        && mailbox.check_allowed(domains).is_err()
                    {
                        diagnostic(errors, value.span, "[S502] Literal recipient domain is outside the mailer's allowlist");
                    }
                }
            }
        }
        for field in [Field::To, Field::Subject] {
            if seen & field.mask() == 0 {
                diagnostic(errors, span, format!("[S504] Mail send requires '{}'", field.name()));
            }
        }
        if seen & (Field::Text.mask() | Field::Html.mask()) == 0 {
            diagnostic(errors, span, "[S503] Mail send requires text or html");
        }
        Type::Json
    }
}
