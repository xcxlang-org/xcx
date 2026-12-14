use crate::frontend::ast::Argument;
use crate::frontend::lexer::TokenKind;
use crate::frontend::parser::{Parser, Precedence};

impl<'a> Parser<'a> {
    pub(in crate::frontend::parser) fn parse_arguments(&mut self) -> Vec<Argument> {
        let mut args = Vec::new();
        while self.current.kind != TokenKind::RightParen && self.current.kind != TokenKind::EOF {
            if matches!(self.current.kind, TokenKind::Identifier(_)) && self.peek.kind == TokenKind::Equal {
                let name = if let TokenKind::Identifier(id) = self.current.kind { id } else { unreachable!() };
                self.advance(); // past identifier
                self.advance(); // past '='
                if let Some(expr) = self.parse_expression(Precedence::Lowest) {
                    args.push(Argument::Named(name, expr));
                } else {
                    break;
                }
            } else {
                if let Some(expr) = self.parse_expression(Precedence::Lowest) {
                    args.push(Argument::Positional(expr));
                } else {
                    break;
                }
            }

            if self.current.kind == TokenKind::Comma {
                self.advance();
            }
        }
        args
    }
}
