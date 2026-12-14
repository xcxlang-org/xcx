use std::sync::atomic::{AtomicU32, Ordering};
use crate::frontend::ast::{Expr, ExprKind};
use crate::frontend::ast::mail::{MailDeclaration, MailField, MessageField};
use crate::frontend::lexer::TokenKind;
use crate::mail::contract::{MailFieldKind, MessageFieldKind};
use super::parser::Parser;
use super::precedence::Precedence;

static NEXT_DECLARATION: AtomicU32 = AtomicU32::new(1);

impl<'a> Parser<'a> {
    pub(super) fn parse_mail_send(&mut self, receiver: Expr) -> Option<Expr> {
        let span = receiver.span;
        self.advance();
        let mut fields = Vec::new();
        while self.current.kind != TokenKind::RightBrace && self.current.kind != TokenKind::EOF {
            let field_span = self.current.span;
            let name = self.parse_identifier_as_string_id(false)?;
            let kind = MessageFieldKind::from_name(self.interner.lookup(name));
            if self.current.kind != TokenKind::Equal {
                self.error("Expected '=' after mail message field");
                return None;
            }
            self.advance();
            let value = self.parse_expression(Precedence::Lowest)?;
            fields.push(MessageField { name, kind, value, span: field_span });
            if self.current.kind == TokenKind::Comma { self.advance(); }
            else if self.current.kind != TokenKind::RightBrace {
                self.error("Expected ',' or '}' after mail message field");
                return None;
            }
        }
        if self.current.kind != TokenKind::RightBrace {
            self.error("Expected '}' after mail message");
            return None;
        }
        self.advance();
        Some(Expr { kind: ExprKind::MailSend { receiver: Box::new(receiver), fields }, span })
    }

    pub(super) fn parse_mail_literal(&mut self) -> Option<Expr> {
        let span = self.current.span;
        if self.current.kind != TokenKind::LeftBrace { return None; }
        let identity = match NEXT_DECLARATION.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| value.checked_add(1)) {
            Ok(identity) => identity,
            Err(_) => { self.error("[S504] Mail declaration identity capacity exhausted"); return None; }
        };
        self.advance();
        let mut fields = Vec::new();
        while self.current.kind != TokenKind::RightBrace && self.current.kind != TokenKind::EOF {
            let field_span = self.current.span;
            let name = self.parse_identifier_as_string_id(false)?;
            let kind = MailFieldKind::from_name(self.interner.lookup(name));
            if self.current.kind != TokenKind::Equal {
                self.error("Expected '=' after mail configuration field");
                return None;
            }
            self.advance();
            let value = self.parse_expression(Precedence::Lowest)?;
            fields.push(MailField { name, kind, value, span: field_span });
            if self.current.kind == TokenKind::Comma { self.advance(); }
            else if self.current.kind != TokenKind::RightBrace {
                self.error("Expected ',' or '}' after mail configuration field");
                return None;
            }
        }
        if self.current.kind != TokenKind::RightBrace {
            self.error("Expected '}' after mail configuration");
            return None;
        }
        self.advance();
        self.reject_block_semicolon("the mail declaration's closing '}'");
        Some(Expr { kind: ExprKind::MailLiteral(MailDeclaration { identity, fields }), span })
    }
}
