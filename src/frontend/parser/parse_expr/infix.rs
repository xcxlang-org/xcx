use crate::frontend::ast::{Expr, ExprKind};
use crate::frontend::lexer::TokenKind;
use crate::frontend::parser::{Parser, Precedence};

impl<'a> Parser<'a> {
    pub(in crate::frontend::parser) fn parse_infix(&mut self, left: Expr) -> Option<Expr> {
        let op = self.current.kind.clone();
        if op == TokenKind::Dot {
             return self.parse_dot_infix(left);
        }
        if op == TokenKind::LeftBracket {
             return self.parse_index_infix(left);
        }
        if op == TokenKind::Arrow {
             return self.parse_lambda_infix(left);
        }
        if op == TokenKind::As {
            let span = left.span.clone();
            self.advance(); // past 'as'

            let name = if self.current.kind == TokenKind::LeftParen {
                self.advance(); // past '('
                let id = if let TokenKind::Identifier(id) = self.current.kind {
                    id
                } else {
                    self.error("Expected identifier in as(...)");
                    return None;
                };
                self.advance(); // past identifier
                if self.current.kind != TokenKind::RightParen {
                    self.error("Expected ')' after identifier in as(...)");
                    return None;
                }
                self.advance(); // past ')'
                id
            } else if let TokenKind::Identifier(_) = self.current.kind {
                let id = self.parse_identifier_as_string_id(false).unwrap();
                id
            } else {
                self.error("Expected identifier after 'as'");
                return None;
            };

            return Some(Expr {
                kind: ExprKind::As { expr: Box::new(left), name },
                span,
            });
        }

        let span = left.span.clone();
        let precedence = self.current_precedence();

        let next_precedence = if op == TokenKind::Caret {
            match precedence {
                Precedence::Power => Precedence::Sum,
                p => p,
            }
        } else {
            precedence
        };

        self.advance();
        let right = self.parse_expression(next_precedence)?;
        Some(Expr {
            kind: ExprKind::Binary {
                left: Box::new(left),
                op,
                right: Box::new(right),
            },
            span,
        })
    }
}
