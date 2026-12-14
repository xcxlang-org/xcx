use crate::error::Span;
use crate::frontend::lexer::TokenKind;
use crate::intern::StringId;
use crate::mail::contract::{MailFieldKind, MessageFieldKind};
use super::{Expr, ExprKind};

#[derive(Debug, Clone, PartialEq)]
pub struct MailField {
    pub name: StringId,
    pub kind: Option<MailFieldKind>,
    pub value: Expr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MailDeclaration {
    pub identity: u32,
    pub fields: Vec<MailField>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MessageField {
    pub name: StringId,
    pub kind: Option<MessageFieldKind>,
    pub value: Expr,
    pub span: Span,
}

pub fn env_argument(expression: &Expr) -> Option<&Expr> {
    match &expression.kind {
        ExprKind::ModuleCall { module: TokenKind::Env, args, .. } if args.len() == 1 => Some(args[0].expr()),
        _ => None,
    }
}
