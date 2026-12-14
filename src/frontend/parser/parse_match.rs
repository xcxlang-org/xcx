use crate::frontend::lexer::TokenKind;
use crate::frontend::ast::{Expr, ExprKind, Stmt, StmtKind, MatchArm, MatchPattern, MatchValue, Type};
use crate::intern::StringId;
use super::parser::Parser;
use super::precedence::Precedence;

impl<'a> Parser<'a> {

    pub fn parse_match_statement(&mut self) -> Option<Stmt> {
        let span = self.current.span.clone();
        self.advance(); // past 'match'

        let value = self.parse_expression(Precedence::Lowest)?;
        if self.current.kind == TokenKind::Semicolon {
            self.reject_block_semicolon("'match'");
        }
        if self.current.kind != TokenKind::When {
            self.error("Expected 'when' to open the first match arm.");
            return None;
        }

        let (arms, else_arm) = self.parse_match_arms(false)?;

        Some(Stmt {
            kind: StmtKind::Match {
                value: Box::new(value),
                arms,
                else_arm,
                target: None,
                value_ty: Type::Unknown,
            },
            span,
        })
    }


    pub(super) fn parse_match_decl_rhs(
        &mut self,
        decl_span: crate::error::Span,
        is_const: bool,
        ty: Type,
        name: StringId,
    ) -> Option<Stmt> {
        self.advance(); // past 'match'

        let value = self.parse_expression(Precedence::Lowest)?;
        if self.current.kind == TokenKind::Semicolon {
            self.reject_block_semicolon("'match'");
        }
        if self.current.kind != TokenKind::When {
            self.error("Expected 'when' to open the first match arm.");
            return None;
        }

        let (arms, else_arm) = self.parse_match_arms(true)?;

        Some(Stmt {
            kind: StmtKind::Match {
                value: Box::new(value),
                arms,
                else_arm,
                target: Some((is_const, Box::new(ty), name)),
                value_ty: Type::Unknown,
            },
            span: decl_span,
        })
    }


    fn parse_match_arms(&mut self, expression_form: bool) -> Option<(Vec<MatchArm>, Option<Vec<Stmt>>)> {
        let mut arms = Vec::new();
        while self.current.kind == TokenKind::When {
            let arm_span = self.current.span.clone();
            self.advance(); // past 'when'

            let pattern = self.parse_match_pattern()?;
            self.reject_block_semicolon("'when'");

            let mut guard = None;
            let mut speculative_if = true;
            if self.current.kind == TokenKind::If {
                let saved_lexer = self.lexer.clone();
                let saved_current = self.current.clone();
                let saved_peek = self.peek.clone();
                let saved_previous = self.previous.clone();

                self.advance(); // past 'if'
                if self.current.kind == TokenKind::LeftParen {
                    self.advance(); // past '('
                    if let Some(cond) = self.parse_expression(Precedence::Lowest) {
                        if self.current.kind == TokenKind::RightParen {
                            self.advance(); // past ')'
                            if self.current.kind == TokenKind::Then {

                            } else {
                                guard = Some(Box::new(cond));
                                speculative_if = false;
                            }
                        } else {
                            speculative_if = true;
                        }
                    } else {
                        speculative_if = true;
                    }
                }

                if speculative_if {
                    self.lexer = saved_lexer;
                    self.current = saved_current;
                    self.peek = saved_peek;
                    self.previous = saved_previous;
                }
            }
            let body = if expression_form {
                let expr = self.parse_expression(Precedence::Lowest)?;
                let expr_span = expr.span.clone();
                self.expect_semicolon();
                vec![Stmt {
                    kind: StmtKind::ExprStmt(Box::new(expr)),
                    span: expr_span,
                }]
            } else {
                let mut body = Vec::new();
                while !matches!(self.current.kind, TokenKind::When | TokenKind::Else | TokenKind::End | TokenKind::EOF) {
                    if let Some(stmt) = self.parse_statement() {
                        body.push(stmt);
                    } else {
                        self.advance();
                    }
                }
                body
            };

            arms.push(MatchArm { pattern, guard, body, span: arm_span });
        }

        if arms.is_empty() {
            self.error("Expected 'when' to open the first match arm.");
            return None;
        }

        let mut else_arm = None;
        if self.current.kind == TokenKind::Else {
            self.advance(); // past 'else'
            self.reject_block_semicolon("'else'");
            if expression_form {
                let expr = self.parse_expression(Precedence::Lowest)?;
                let expr_span = expr.span.clone();
                self.expect_semicolon();
                else_arm = Some(vec![Stmt {
                    kind: StmtKind::ExprStmt(Box::new(expr)),
                    span: expr_span,
                }]);
            } else {
                let mut body = Vec::new();
                while !matches!(self.current.kind, TokenKind::End | TokenKind::EOF) {
                    if let Some(stmt) = self.parse_statement() {
                        body.push(stmt);
                    } else {
                        self.advance();
                    }
                }
                else_arm = Some(body);
            }
        }

        if self.current.kind == TokenKind::End {
            self.advance();
            self.reject_block_semicolon("'end'");
        }

        Some((arms, else_arm))
    }


    fn parse_match_pattern(&mut self) -> Option<MatchPattern> {
        if let TokenKind::Identifier(id) = self.current.kind {
            self.advance(); // past the alias identifier
            return Some(MatchPattern::Alias(id));
        }

        let mut values = vec![self.parse_match_value()?];
        while self.current.kind == TokenKind::Pipe {
            self.advance(); // past '|'
            values.push(self.parse_match_value()?);
        }
        Some(MatchPattern::Values(values))
    }


    fn parse_match_value(&mut self) -> Option<MatchValue> {
        let start_expr = self.parse_match_literal()?;
        if self.current.kind == TokenKind::DoubleComma {
            self.advance(); // past ',,'
            let end_expr = self.parse_match_literal()?;
            return Some(MatchValue::Range {
                start: Box::new(start_expr),
                end: Box::new(end_expr),
            });
        }
        Some(MatchValue::Literal(start_expr))
    }

    fn parse_match_literal(&mut self) -> Option<Expr> {
        let span = self.current.span.clone();
        let kind = match self.current.kind {
            TokenKind::Minus => {
                self.advance(); // past '-'
                match self.current.kind {
                    TokenKind::IntLiteral(n) => {
                        self.advance();
                        ExprKind::IntLiteral(-n)
                    }
                    TokenKind::FloatLiteral(f) => {
                        self.advance();
                        ExprKind::FloatLiteral(-f)
                    }
                    _ => {
                        self.error("Expected a numeric literal after '-' in match pattern.");
                        return None;
                    }
                }
            }
            TokenKind::IntLiteral(n) => {
                self.advance();
                ExprKind::IntLiteral(n)
            }
            TokenKind::FloatLiteral(f) => {
                self.advance();
                ExprKind::FloatLiteral(f)
            }
            TokenKind::StringLiteral(id) => {
                self.advance();
                ExprKind::StringLiteral(id)
            }
            TokenKind::True => {
                self.advance();
                ExprKind::BoolLiteral(true)
            }
            TokenKind::False => {
                self.advance();
                ExprKind::BoolLiteral(false)
            }
            _ => {
                self.error("Expected a literal value in match pattern.");
                return None;
            }
        };
        Some(Expr { kind, span })
    }
}
