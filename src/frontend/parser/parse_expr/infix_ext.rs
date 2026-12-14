use crate::frontend::ast::{Expr, ExprKind, Type};
use crate::frontend::lexer::TokenKind;
use crate::error::Span;
use crate::intern::StringId;
use super::super::parser::Parser;
use super::super::precedence::Precedence;

impl<'a> Parser<'a> {
    pub(super) fn parse_dot_infix(&mut self, receiver: Expr) -> Option<Expr> {
        let span = receiver.span.clone();
        self.advance(); // past '.'

        if self.current.kind == TokenKind::LeftBracket {
            self.advance(); // past '['
            let index = self.parse_expression(Precedence::Lowest)?;
            if self.current.kind != TokenKind::RightBracket { return None; }
            self.advance(); // past ']'
            return Some(Expr {
                kind: ExprKind::Index {
                    receiver: Box::new(receiver),
                    index: Box::new(index),
                },
                span,
            });
        }

        let member = if let Some(id) = self.parse_identifier_as_string_id(false) {
            id
        } else {
            return None;
        };

        let member_str = self.interner.lookup(member).to_string();
        if member_str == "send" && self.current.kind == TokenKind::LeftBrace {
            return self.parse_mail_send(receiver);
        }
        if member_str == "choice" && self.current.kind == TokenKind::From {
            self.advance(); // past 'from'
            let set = self.parse_expression(Precedence::Lowest)?;
            return Some(Expr {
                kind: ExprKind::RandomChoice { set: Box::new(set) },
                span,
            });
        }

        if self.current.kind == TokenKind::LeftParen {
            self.advance(); // past '('
            let args = self.parse_arguments();
            if self.current.kind == TokenKind::RightParen {
                self.advance();
            }

            let mut wait_after = false;
            if self.current.kind == TokenKind::AtWait {
                self.advance(); // past '@wait'
                wait_after = true;
            }

            Some(Expr {
                kind: ExprKind::MethodCall {
                    receiver: Box::new(receiver),
                    method: member,
                    args,
                    wait_after,
                },
                span,
            })
        } else {
            Some(Expr {
                kind: ExprKind::MemberAccess {
                    receiver: Box::new(receiver),
                    member,
                },
                span,
            })
        }
    }


    pub(super) fn parse_index_infix(&mut self, receiver: Expr) -> Option<Expr> {
        let span = receiver.span.clone();
        self.advance(); // past '['
        let index = self.parse_expression(Precedence::Lowest)?;

        if self.current.kind != TokenKind::RightBracket { return None; }
        self.advance(); // past ']'
        Some(Expr {
            kind: ExprKind::Index {
                receiver: Box::new(receiver),
                index: Box::new(index),
            },
            span,
        })
    }


    pub(super) fn parse_lambda_infix(&mut self, left: Expr) -> Option<Expr> {
        let span = left.span.clone();
        self.advance(); // past '->'

        let params: Vec<(Type, StringId)> = match left.kind {
            ExprKind::Identifier(id) => {
                vec![(Type::Unknown, id)]
            }
            ExprKind::Tuple(exprs) => {
                let mut ids = Vec::new();
                for e in exprs {
                    if let ExprKind::Identifier(id) = e.kind {
                        ids.push((Type::Unknown, id));
                    } else {
                        return None;
                    }
                }
                ids
            }
            _ => return None,
        };

        let body = self.parse_expression(Precedence::Lowest)?;

        Some(Expr {
            kind: ExprKind::Lambda {
                params,
                return_type: None,
                body: Box::new(body),
            },
            span,
        })
    }


    pub(in crate::frontend::parser) fn parse_terminal_expression(&mut self) -> Option<Expr> {
        let span = self.current.span.clone();
        self.advance(); // past '.'
        self.advance(); // past 'terminal'

        if self.current.kind == TokenKind::Bang {
            self.advance(); // past '!'
        }

        if let Some(cmd_id) = self.parse_identifier_as_string_id(false) {
            let cmd_str = self.interner.lookup(cmd_id).to_string();

            let cmd_id_u = cmd_id;

            if cmd_str == "write" {
                if let Some(expr) = self.parse_expression(Precedence::Lowest) {
                    return Some(Expr {
                        kind: ExprKind::TerminalCommand(cmd_id_u, vec![expr]),
                        span,
                    });
                }
            } else {
                let mut args = Vec::new();
                if self.current.kind != TokenKind::Semicolon && self.current.kind != TokenKind::EOF && self.current.kind != TokenKind::RightParen && self.current.kind != TokenKind::RightBracket {
                    while self.current.kind != TokenKind::Semicolon && self.current.kind != TokenKind::EOF && self.current.kind != TokenKind::RightParen && self.current.kind != TokenKind::RightBracket {
                        match self.parse_expression(Precedence::Lowest) {
                            Some(expr) => args.push(expr),
                            None => {
                                if !self.has_error {
                                    self.error("Invalid argument in .terminal directive.");
                                }
                                if matches!(self.current.kind, TokenKind::Semicolon | TokenKind::EOF | TokenKind::RightParen | TokenKind::RightBracket) {
                                    break;
                                }
                                self.advance();
                                continue;
                            }
                        }
                        if self.current.kind == TokenKind::Comma {
                            self.advance();
                        } else if matches!(self.current.kind, TokenKind::Semicolon | TokenKind::EOF | TokenKind::RightParen | TokenKind::RightBracket) {
                            break;
                        }
                    }
                }

                return Some(Expr {
                    kind: ExprKind::TerminalCommand(cmd_id_u, args),
                    span,
                });
            }
        }
        None
    }

    pub(super) fn parse_module_call(&mut self, module: TokenKind, span: Span) -> Option<Expr> {
        self.advance(); // past module keyword
        if self.current.kind != TokenKind::Dot {
            self.error(&format!("Expected '.' after '{:?}'.", module));
            return None;
        }
        self.advance(); // past '.'

        let method_id = if let TokenKind::Identifier(id) = self.current.kind { id } else {
            self.error("Expected method name after module prefix.");
            return None;
        };
        self.advance(); // past method name

        let mut args = Vec::new();
        if self.current.kind == TokenKind::LeftParen {
            self.advance(); // past '('
            while self.current.kind != TokenKind::RightParen && self.current.kind != TokenKind::EOF {
                if let Some(arg_expr) = self.parse_expression(Precedence::Lowest) {
                    args.push(crate::frontend::ast::Argument::Positional(arg_expr));
                } else {
                    return None;
                }
                if self.current.kind == TokenKind::Comma {
                    self.advance();
                } else if self.current.kind != TokenKind::RightParen {
                    self.error("Expected ',' or ')' in module call.");
                    return None;
                }
            }
            if self.current.kind != TokenKind::RightParen {
                self.error("Expected ')' at end of module call.");
                return None;
            }
            self.advance(); // past ')'
        }

        Some(Expr {
            kind: ExprKind::ModuleCall {
                module,
                method: method_id,
                args,
            },
            span,
        })
    }
}
