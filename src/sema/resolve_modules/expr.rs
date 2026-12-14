use crate::frontend::ast::{Expr, ExprKind};
use crate::frontend::ast::table::ColumnAttribute;
use crate::frontend::lexer::TokenKind;
use super::Resolver;

impl Resolver<'_> {
    pub(super) fn expression(&mut self, expression: &mut Expr, mail_bound: &mut bool) {
        match &mut expression.kind {
            ExprKind::MailLiteral(declaration) => {
                for field in &mut declaration.fields { self.expression(&mut field.value, mail_bound); }
            }
            ExprKind::MailSend { receiver, fields } => {
                self.expression(receiver, mail_bound);
                for field in fields { self.expression(&mut field.value, mail_bound); }
            }
            ExprKind::MethodCall { receiver, method, args, .. } => {
                let module = self.mail.filter(|mail| !*mail_bound
                    && matches!(receiver.kind, ExprKind::Identifier(id) if id == *mail));
                self.expression(receiver, mail_bound);
                self.arguments(args, mail_bound);
                if let Some(module) = module {
                    self.validate_call(*method, args, expression.span);
                    expression.kind = ExprKind::ModuleCall {
                        module: TokenKind::Identifier(module),
                        method: *method,
                        args: std::mem::take(args),
                    };
                }
            }
            ExprKind::ModuleCall { module, method, args } => {
                if matches!(module, TokenKind::Identifier(id) if Some(*id) == self.mail) {
                    self.validate_call(*method, args, expression.span);
                }
                self.arguments(args, mail_bound);
            }
            ExprKind::FunctionCall { args, .. } => {
                self.arguments(args, mail_bound);
            }
            ExprKind::ArrayLiteral { elements } | ExprKind::ArrayOrSetLiteral { elements }
            | ExprKind::Tuple(elements) | ExprKind::TerminalCommand(_, elements) => {
                for element in elements { self.expression(element, mail_bound); }
            }
            ExprKind::Binary { left, right, .. } => {
                self.expression(left, mail_bound);
                self.expression(right, mail_bound);
            }
            ExprKind::Unary { right, .. } => self.expression(right, mail_bound),
            ExprKind::Yield(value) => self.expression(value, mail_bound),
            ExprKind::SetLiteral { elements, range, .. } => {
                for element in elements { self.expression(element, mail_bound); }
                if let Some(range) = range {
                    self.expression(&mut range.start, mail_bound);
                    self.expression(&mut range.end, mail_bound);
                    self.optional(&mut range.step, mail_bound);
                }
            }
            ExprKind::RandomChoice { set } => self.expression(set, mail_bound),
            ExprKind::RandomInt { min, max, step } | ExprKind::RandomFloat { min, max, step } => {
                self.expression(min, mail_bound);
                self.expression(max, mail_bound);
                self.optional(step, mail_bound);
            }
            ExprKind::MapLiteral { elements, .. } => {
                for (key, value) in elements {
                    self.expression(key, mail_bound);
                    self.expression(value, mail_bound);
                }
            }
            ExprKind::DateFrom { value, format } => {
                self.expression(value, mail_bound);
                self.optional(format, mail_bound);
            }
            ExprKind::TableLiteral { columns, rows } => {
                for column in columns {
                    for attribute in &mut column.attributes {
                        if let ColumnAttribute::Default(value) = attribute {
                            self.expression(value, mail_bound);
                        }
                    }
                }
                for row in rows {
                    for value in row { self.expression(value, mail_bound); }
                }
            }
            ExprKind::DatabaseLiteral(fields) => {
                for (_, value) in fields { self.expression(value, mail_bound); }
            }
            ExprKind::Index { receiver, index } => {
                self.expression(receiver, mail_bound);
                self.expression(index, mail_bound);
            }
            ExprKind::MemberAccess { receiver, .. } => self.expression(receiver, mail_bound),
            ExprKind::Lambda { params, body, .. } => {
                let mut local_bound = *mail_bound;
                for (_, name) in params { self.bind(*name, &mut local_bound); }
                self.expression(body, &mut local_bound);
            }
            ExprKind::As { expr, name } => {
                self.expression(expr, mail_bound);
                self.bind(*name, mail_bound);
            }
            ExprKind::IntLiteral(_) | ExprKind::FloatLiteral(_) | ExprKind::StringLiteral(_)
            | ExprKind::BoolLiteral(_) | ExprKind::Identifier(_) | ExprKind::RawBlock(_)
            | ExprKind::DateLiteral { .. } | ExprKind::Tag(_) => {}
        }
    }
}
