use crate::frontend::ast::{Expr, ExprKind, SetType, Type};
use crate::frontend::lexer::TokenKind;
use crate::frontend::parser::{Parser, Precedence};

impl<'a> Parser<'a> {
    pub(in crate::frontend::parser) fn parse_prefix(&mut self) -> Option<Expr> {
        let span = self.current.span.clone();
        match &self.current.kind {
            TokenKind::Identifier(_) => {
                let id_val = if let Some(id) = self.parse_identifier_as_string_id(false) {
                    id
                } else {
                    return None;
                };
                let id_span = span.clone();
                if self.current.kind == TokenKind::LeftParen {
                    self.advance(); // past '('
                    let args = self.parse_arguments();
                    if self.current.kind == TokenKind::RightParen {
                        self.advance();
                    }
                    Some(Expr {
                        kind: ExprKind::FunctionCall { name: id_val, args },
                        span: id_span,
                    })
                } else {
                    Some(Expr { kind: ExprKind::Identifier(id_val), span })
                }
            }
            TokenKind::TypeI | TokenKind::TypeF | TokenKind::TypeS | TokenKind::TypeB |
            TokenKind::TypeSetN | TokenKind::TypeSetQ | TokenKind::TypeSetZ | TokenKind::TypeSetS | TokenKind::TypeSetB | TokenKind::TypeSetC |
            TokenKind::Choice | TokenKind::Union | TokenKind::Intersection | TokenKind::Difference | TokenKind::SymDifference |
            TokenKind::And | TokenKind::Or | TokenKind::Has | TokenKind::Terminal | TokenKind::Empty |
            TokenKind::Func | TokenKind::Fiber | TokenKind::Return |
            TokenKind::Break | TokenKind::Continue | TokenKind::As | TokenKind::From | TokenKind::To => {
                let text = match self.current.kind {
                    TokenKind::TypeI => "i",
                    TokenKind::TypeF => "f",
                    TokenKind::TypeS => "s",
                    TokenKind::TypeB => "b",
                    TokenKind::TypeSetN => "N",
                    TokenKind::TypeSetQ => "Q",
                    TokenKind::TypeSetZ => "Z",
                    TokenKind::TypeSetS => "S",
                    TokenKind::TypeSetB => "B",
                    TokenKind::TypeSetC => "C",
                    TokenKind::Choice => "choice",
                    TokenKind::Union => "union",
                    TokenKind::Intersection => "intersection",
                    TokenKind::Difference => "difference",
                    TokenKind::SymDifference => "symmetric_difference",
                    TokenKind::And => "AND",
                    TokenKind::Or => "OR",
                    TokenKind::Has => "has",
                    TokenKind::Not => "NOT",
                    TokenKind::Terminal => "terminal",
                    TokenKind::Empty => "EMPTY",
                    TokenKind::Func => "func",
                    TokenKind::Fiber => "fiber",
                    TokenKind::Return => "return",
                    TokenKind::Break => "break",
                    TokenKind::Continue => "continue",
                    TokenKind::As => "as",
                    TokenKind::From => "from",
                    TokenKind::To => "to",
                    _ => unreachable!(),
                };
                let id = self.interner.intern(text);
                let id_span = span.clone();
                self.advance();

                if self.current.kind == TokenKind::LeftParen {
                    self.advance(); // past '('
                    let args = self.parse_arguments();
                    if self.current.kind == TokenKind::RightParen {
                        self.advance();
                    }
                    Some(Expr {
                        kind: ExprKind::FunctionCall { name: id, args },
                        span: id_span,
                    })
                } else {
                    Some(Expr { kind: ExprKind::Identifier(id), span })
                }
            }
            TokenKind::Alert | TokenKind::Error | TokenKind::Fatal | TokenKind::Columns | TokenKind::Rows | TokenKind::Schema | TokenKind::Data => {
                let text = match self.current.kind {
                    TokenKind::Alert => "alert",
                    TokenKind::Error => "error",
                    TokenKind::Fatal => "fatal",
                    TokenKind::Columns => "columns",
                    TokenKind::Rows => "rows",
                    TokenKind::Schema => "schema",
                    TokenKind::Data => "data",
                    _ => unreachable!(),
                };
                let id = self.interner.intern(text);
                self.advance();
                Some(Expr { kind: ExprKind::Identifier(id), span })
            }
            TokenKind::IntLiteral(val) => {
                let v = *val;
                self.advance();
                Some(Expr { kind: ExprKind::IntLiteral(v), span })
            }
            TokenKind::FloatLiteral(val) => {
                let v = *val;
                self.advance();
                Some(Expr { kind: ExprKind::FloatLiteral(v), span })
            }
            TokenKind::StringLiteral(id) => {
                let id = *id;
                self.advance();
                Some(Expr { kind: ExprKind::StringLiteral(id), span })
            }
            TokenKind::RawBlock(id) => {
                let id = *id;
                self.advance();
                Some(Expr { kind: ExprKind::RawBlock(id), span })
            }
            TokenKind::True => {
                self.advance();
                Some(Expr { kind: ExprKind::BoolLiteral(true), span })
            }
            TokenKind::False => {
                self.advance();
                Some(Expr { kind: ExprKind::BoolLiteral(false), span })
            }
            TokenKind::Minus | TokenKind::Bang | TokenKind::Not => {
                let op = self.current.kind.clone();
                self.advance();
                let right = self.parse_expression(Precedence::Prefix)?;
                Some(Expr {
                    kind: ExprKind::Unary {
                        op,
                        right: Box::new(right),
                    },
                    span,
                })
            }
            TokenKind::LeftParen => {
                self.advance(); // past '('
                let mut exprs = Vec::new();
                if self.current.kind != TokenKind::RightParen {
                    loop {
                        if let Some(e) = self.parse_expression(Precedence::Lowest) {
                            exprs.push(e);
                        } else {
                            return None;
                        }
                        if self.current.kind == TokenKind::Comma {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                }
                if self.current.kind != TokenKind::RightParen { return None; }
                self.advance(); // past ')'

                if exprs.len() == 1 {
                    Some(exprs.remove(0))
                } else {
                    Some(Expr { kind: ExprKind::Tuple(exprs), span: span.clone() })
                }
            }
            TokenKind::Set => {
                self.advance(); // past 'set'
                if self.current.kind != TokenKind::Colon {
                    return Some(Expr { kind: ExprKind::Identifier(self.interner.intern("set")), span });
                }
                self.advance(); // past ':'
                let st = match self.current.kind {
                    TokenKind::TypeSetN => SetType::N,
                    TokenKind::TypeSetQ => SetType::Q,
                    TokenKind::TypeSetZ => SetType::Z,
                    TokenKind::TypeSetS => SetType::S,
                    TokenKind::TypeSetB => SetType::B,
                    TokenKind::TypeSetC => SetType::C,
                    _ => return None,
                };
                self.advance(); // past TypeSetX
                if self.current.kind == TokenKind::LeftBrace {
                    self.advance(); // past '{'
                    self.parse_set_literal_content(st, span)
                } else {
                    let name = match st {
                        SetType::N => "set:N",
                        SetType::Q => "set:Q",
                        SetType::Z => "set:Z",
                        SetType::S => "set:S",
                        SetType::B => "set:B",
                        SetType::C => "set:C",
                    };
                    Some(Expr { kind: ExprKind::Identifier(self.interner.intern(name)), span })
                }
            }
            TokenKind::LeftBrace => {
                let lit_span = span.clone();
                if self.peek.kind == TokenKind::Schema {
                    return self.parse_map_literal();
                }

                self.advance(); // past '{'
                let elements = self.parse_array_or_set_literal_elements(TokenKind::RightBrace);
                if self.current.kind == TokenKind::RightBrace {
                    self.advance(); // past '}'
                }
                Some(Expr { kind: ExprKind::ArrayOrSetLiteral { elements }, span: lit_span })
            }
            TokenKind::LeftBracket => {
                let lit_span = span.clone();
                self.advance();

                if self.current.kind == TokenKind::RightBracket {
                    self.advance();
                    return Some(Expr {
                        kind: ExprKind::ArrayLiteral { elements: Vec::new() },
                        span: lit_span,
                    });
                }

                let first_expr = self.parse_expression(Precedence::Lowest)?;

                if self.current.kind == TokenKind::DoubleColon {
                    self.advance(); // past '::'
                    let first_val = self.parse_expression(Precedence::Lowest)?;

                    let mut elements = vec![(first_expr, first_val)];

                    if self.current.kind == TokenKind::Comma {
                        self.advance();
                    }

                    while self.current.kind != TokenKind::RightBracket && self.current.kind != TokenKind::EOF {
                        let k = self.parse_expression(Precedence::Lowest)?;
                        if self.current.kind != TokenKind::DoubleColon {
                             self.error("Expected '::' in map literal.");
                             return None;
                        }
                        self.advance();
                        let v = self.parse_expression(Precedence::Lowest)?;
                        elements.push((k, v));
                        if self.current.kind == TokenKind::Comma {
                            self.advance();
                        }
                    }

                    if self.current.kind == TokenKind::RightBracket {
                        self.advance(); // past ']'
                    }

                    Some(Expr {
                        kind: ExprKind::MapLiteral {
                            key_type: Box::new(Type::String),
                            value_type: Box::new(Type::Unknown),
                            elements,
                        },
                        span: lit_span,
                    })
                } else {
                    let mut elements = vec![first_expr];
                    if self.current.kind == TokenKind::Comma {
                        self.advance();
                    }
                    elements.extend(self.parse_array_or_set_literal_elements(TokenKind::RightBracket));
                    if self.current.kind == TokenKind::RightBracket {
                        self.advance(); // past ']'
                    }
                    Some(Expr {
                        kind: ExprKind::ArrayLiteral { elements },
                        span: lit_span,
                    })
                }
            }
            TokenKind::Random => {
                self.advance(); // past 'random'
                if self.current.kind != TokenKind::Dot { return None; }
                self.advance(); // past '.'

                let method: Option<String> = match self.current.kind {
                    TokenKind::Identifier(id) => Some(self.interner.lookup(id).to_string()),
                    TokenKind::Choice => Some("choice".to_string()),
                    TokenKind::TypeI => Some("int".to_string()),
                    TokenKind::TypeF => Some("float".to_string()),
                    _ => None,
                };

                if let Some(m) = method {
                    match m.as_str() {
                        "int" => {
                            self.advance(); // past 'int'
                            if self.current.kind != TokenKind::LeftParen { return None; }
                            self.advance(); // past '('

                            let min = self.parse_expression(Precedence::Lowest)?;
                            if self.current.kind != TokenKind::Comma { return None; }
                            self.advance();
                            let max = self.parse_expression(Precedence::Lowest)?;

                            let mut step = None;
                            if self.current.kind == TokenKind::AtStep {
                                self.advance();
                                let s = self.parse_expression(Precedence::Lowest)?;
                                step = Some(Box::new(s));
                            }

                            if self.current.kind != TokenKind::RightParen { return None; }
                            self.advance();

                            return Some(Expr {
                                kind: ExprKind::RandomInt {
                                    min: Box::new(min),
                                    max: Box::new(max),
                                    step,
                                },
                                span,
                            });
                        }
                        "float" => {
                            self.advance(); // past 'float'
                            if self.current.kind != TokenKind::LeftParen { return None; }
                            self.advance(); // past '('

                            let min = self.parse_expression(Precedence::Lowest)?;
                            if self.current.kind != TokenKind::Comma { return None; }
                            self.advance();
                            let max = self.parse_expression(Precedence::Lowest)?;

                            let mut step = None;
                            if self.current.kind == TokenKind::AtStep {
                                self.advance();
                                let s = self.parse_expression(Precedence::Lowest)?;
                                step = Some(Box::new(s));
                            }

                            if self.current.kind != TokenKind::RightParen { return None; }
                            self.advance();

                            return Some(Expr {
                                kind: ExprKind::RandomFloat {
                                    min: Box::new(min),
                                    max: Box::new(max),
                                    step,
                                },
                                span,
                            });
                        }
                        "choice" => {
                            self.advance(); // past 'choice'
                            if self.current.kind != TokenKind::From { return None; }
                            self.advance(); // past 'from'

                            let set_expr = self.parse_expression(Precedence::Lowest)?;

                            return Some(Expr {
                                kind: ExprKind::RandomChoice {
                                    set: Box::new(set_expr),
                                },
                                span,
                            });
                        }
                        _ => {}
                    }
                }

                let _ = self.parse_module_call(TokenKind::Random, span);
                None
            }
            TokenKind::Date => {
                let span = self.current.span.clone();
                if self.peek.kind == TokenKind::LeftParen {
                    self.advance(); // past 'date'
                    self.advance(); // past '('
                    let value = self.parse_expression(Precedence::Lowest)?;
                    let format = if self.current.kind == TokenKind::Comma {
                        self.advance();
                        Some(Box::new(self.parse_expression(Precedence::Lowest)?))
                    } else { None };
                    if self.current.kind != TokenKind::RightParen { return None; }
                    self.advance();
                    Some(Expr { kind: ExprKind::DateFrom { value: Box::new(value), format }, span })
                } else {
                    self.parse_module_call(TokenKind::Date, span)
                }
            }
            TokenKind::Net | TokenKind::Json | TokenKind::Crypto | TokenKind::Store | TokenKind::Env | TokenKind::Halt | TokenKind::Perf => {
                let module = self.current.kind.clone();
                self.parse_module_call(module, span)
            }
            TokenKind::Map => self.parse_map_literal(),
            TokenKind::Table => self.parse_table_literal(),
            TokenKind::Database => self.parse_database_literal(),
            TokenKind::Yield => {
                self.advance(); // past 'yield'
                let expr = self.parse_expression(Precedence::Prefix)?;
                Some(Expr {
                    kind: ExprKind::Yield(Box::new(expr)),
                    span,
                })
            }
            TokenKind::Unknown(c) if *c == '@' => {
                self.error("Unexpected '@' - unrecognized prefix command.");
                return None;
            }
            TokenKind::Tag(id) => {
                let id = *id;
                self.advance();
                Some(Expr {
                    kind: ExprKind::Tag(id),
                    span,
                })
            }
            TokenKind::Dot => {
                if self.peek.kind == TokenKind::Terminal {
                    return self.parse_terminal_expression();
                }
                None
            }
            _ => None,
        }
    }
}
