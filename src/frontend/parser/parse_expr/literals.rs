use crate::frontend::ast::{Expr, ExprKind, SetType, SetRange, Type};
use crate::frontend::lexer::TokenKind;
use crate::error::Span;
use super::super::parser::Parser;
use super::super::precedence::Precedence;

impl<'a> Parser<'a> {
    pub(super) fn parse_array_or_set_literal_elements(&mut self, end_kind: TokenKind) -> Vec<Expr> {
        let mut elements = Vec::new();
        while self.current.kind != end_kind && self.current.kind != TokenKind::EOF {
            if let Some(expr) = self.parse_expression(Precedence::Lowest) {
                elements.push(expr);
            } else {
                break;
            }
            if self.current.kind == TokenKind::Comma {
                self.advance();
            }
        }
        elements
    }

    pub(super) fn parse_set_literal_content(&mut self, st: SetType, lit_span: Span) -> Option<Expr> {
        let mut elements = Vec::new();
        let mut is_range = false;
        let mut range = None;

        if self.current.kind != TokenKind::RightBrace && self.current.kind != TokenKind::EOF {
            let first_expr = self.parse_expression(Precedence::Lowest)?;

            if self.current.kind == TokenKind::DoubleComma {
                is_range = true;
                self.advance();
                let end_expr = self.parse_expression(Precedence::Lowest)?;

                let mut step_expr = None;
                if self.current.kind == TokenKind::AtStep {
                    self.advance();
                    let s_expr = self.parse_expression(Precedence::Lowest)?;

                    step_expr = Some(Box::new(s_expr));
                }

                range = Some(SetRange {
                    start: Box::new(first_expr),
                    end: Box::new(end_expr),
                    step: step_expr,
                });
            } else {
                elements.push(first_expr);
                if self.current.kind == TokenKind::Comma {
                    self.advance();
                }
                while self.current.kind != TokenKind::RightBrace && self.current.kind != TokenKind::EOF {
                    match self.parse_expression(Precedence::Lowest) {
                        Some(expr) => elements.push(expr),
                        None => {
                            if !self.has_error {
                                self.error("Invalid element in set literal.");
                            }
                            if self.current.kind == TokenKind::RightBrace || self.current.kind == TokenKind::EOF {
                                break;
                            }
                            self.advance();
                        }
                    }
                    if self.current.kind == TokenKind::Comma {
                        self.advance();
                    }
                }
            }
        }

        if is_range {
            Some(Expr {
                kind: ExprKind::SetLiteral {
                    set_type: st,
                    elements: Vec::new(),
                    range,
                },
                span: lit_span,
            })
        } else {
            Some(Expr {
                kind: ExprKind::SetLiteral {
                    set_type: st,
                    elements,
                    range: None,
                },
                span: lit_span,
            })
        }
    }

    pub(in crate::frontend::parser) fn parse_map_literal(&mut self) -> Option<Expr> {
        let span = self.current.span.clone();
        if self.current.kind == TokenKind::Map {
            self.advance();
        }
        if self.current.kind != TokenKind::LeftBrace { return None; }
        self.advance(); // past '{'

        if self.current.kind != TokenKind::Schema { return None; }
        self.advance();
        if self.current.kind != TokenKind::Equal { return None; }
        self.advance();
        if self.current.kind != TokenKind::LeftBracket { return None; }
        self.advance();

        let k_ty = match self.current.kind {
            TokenKind::TypeI => Type::Int,
            TokenKind::TypeF => Type::Float,
            TokenKind::TypeS => Type::String,
            TokenKind::TypeB => Type::Bool,
            _ => return None,
        };
        self.advance();
        if self.current.kind != TokenKind::Bridge { return None; }
        self.advance();
        let v_ty = match self.current.kind {
            TokenKind::TypeI => Type::Int,
            TokenKind::TypeF => Type::Float,
            TokenKind::TypeS => Type::String,
            TokenKind::TypeB => Type::Bool,
            _ => return None,
        };
        self.advance();
        if self.current.kind != TokenKind::RightBracket { return None; }
        self.advance();

        if self.current.kind != TokenKind::Data { return None; }
        self.advance();
        if self.current.kind != TokenKind::Equal { return None; }
        self.advance();
        if self.current.kind != TokenKind::LeftBracket { return None; }
        self.advance();

        let mut elements = Vec::new();
        if self.current.kind == TokenKind::Empty {
            self.advance();
            if self.current.kind != TokenKind::RightBracket { return None; }
            self.advance();
        } else {
            while self.current.kind != TokenKind::RightBracket && self.current.kind != TokenKind::EOF {
                let key_expr = self.parse_expression(Precedence::Concatenation)?;

                if self.current.kind != TokenKind::DoubleColon { return None; }
                self.advance();

                let val_expr = self.parse_expression(Precedence::Lowest)?;
                elements.push((key_expr, val_expr));

                if self.current.kind == TokenKind::Comma {
                    self.advance();
                }
            }
            if self.current.kind == TokenKind::RightBracket {
                self.advance();
            }
        }

        if self.current.kind != TokenKind::RightBrace { return None; }

        Some(Expr {
            kind: ExprKind::MapLiteral {
                key_type: Box::new(k_ty),
                value_type: Box::new(v_ty),
                elements,
            },
            span,
        })
    }

    pub(in crate::frontend::parser) fn parse_table_literal(&mut self) -> Option<Expr> {
        let span = self.current.span.clone();
        if self.current.kind == TokenKind::Table {
            self.advance();
        }
        if self.current.kind != TokenKind::LeftBrace { return None; }
        self.advance(); // past '{'

        if self.current.kind != TokenKind::Columns { return None; }
        self.advance();
        if self.current.kind != TokenKind::Colon && self.current.kind != TokenKind::Equal { return None; }
        self.advance();
        if self.current.kind != TokenKind::LeftBracket { return None; }
        self.advance();

        let mut columns = Vec::new();
        while self.current.kind != TokenKind::RightBracket && self.current.kind != TokenKind::EOF {
            let col_name = if let Some(id) = self.parse_identifier_as_string_id(false) {
                id
            } else {
                return None;
            };
            if self.current.kind != TokenKind::DoubleColon { return None; }
            self.advance();

            let col_ty = self.parse_type()?;

            let mut attributes = Vec::new();
            while matches!(self.current.kind, TokenKind::AtAuto | TokenKind::AtPk | TokenKind::AtUnique | TokenKind::AtOptional | TokenKind::AtDefault | TokenKind::AtFk) {
                match self.current.kind {
                    TokenKind::AtAuto => { attributes.push(crate::frontend::ast::table::ColumnAttribute::Auto); self.advance(); }
                    TokenKind::AtPk => { attributes.push(crate::frontend::ast::table::ColumnAttribute::PrimaryKey); self.advance(); }
                    TokenKind::AtUnique => { attributes.push(crate::frontend::ast::table::ColumnAttribute::Unique); self.advance(); }
                    TokenKind::AtOptional => { attributes.push(crate::frontend::ast::table::ColumnAttribute::Optional); self.advance(); }
                    TokenKind::AtDefault => {
                        self.advance(); // past '@default'
                        if self.current.kind != TokenKind::LeftParen { break; }
                        self.advance(); // past '('
                        let val = self.parse_expression(Precedence::Lowest)?;
                        if self.current.kind == TokenKind::RightParen { self.advance(); }
                        attributes.push(crate::frontend::ast::table::ColumnAttribute::Default(val));
                    }
                    TokenKind::AtFk => {
                        self.advance(); // past '@fk'
                        if self.current.kind != TokenKind::LeftParen { break; }
                        self.advance(); // past '('
                        let tbl = if let Some(id) = self.parse_identifier_as_string_id(false) { id } else { break; };
                        if self.current.kind != TokenKind::Dot { break; }
                        self.advance(); // past '.'
                        let col = if let Some(id) = self.parse_identifier_as_string_id(false) { id } else { break; };
                        if self.current.kind == TokenKind::RightParen { self.advance(); }
                        attributes.push(crate::frontend::ast::table::ColumnAttribute::ForeignKey(tbl, col));
                    }
                    _ => break,
                }
            }

            columns.push(crate::frontend::ast::table::ColumnDef {
                name: col_name,
                ty: col_ty,
                attributes,
            });

            if self.current.kind == TokenKind::Comma {
                self.advance();
            }
        }
        if self.current.kind == TokenKind::RightBracket {
            self.advance();
        }

        if self.current.kind == TokenKind::Comma {
            self.advance();
        }

        if self.current.kind != TokenKind::Rows { return None; }
        self.advance();
        if self.current.kind != TokenKind::Colon && self.current.kind != TokenKind::Equal { return None; }
        self.advance();
        if self.current.kind != TokenKind::LeftBracket { return None; }
        self.advance();

        let mut rows = Vec::new();
        if self.current.kind == TokenKind::Empty {
            self.advance();
        } else {
        while self.current.kind != TokenKind::RightBracket && self.current.kind != TokenKind::EOF {
            let mut row_vals = Vec::new();
            if self.current.kind == TokenKind::LeftParen || self.current.kind == TokenKind::LeftBracket {
                let close_kind = if self.current.kind == TokenKind::LeftParen { TokenKind::RightParen } else { TokenKind::RightBracket };
                self.advance();

                while self.current.kind != close_kind && self.current.kind != TokenKind::EOF {
                    match self.parse_expression(Precedence::Lowest) {
                        Some(val) => row_vals.push(val),
                        None => {
                            if !self.has_error {
                                self.error("Invalid value in table row.");
                            }
                            if self.current.kind == close_kind || self.current.kind == TokenKind::EOF {
                                break;
                            }
                            self.advance();
                        }
                    }
                    if self.current.kind == TokenKind::Comma {
                        self.advance();
                    }
                }
                if self.current.kind == close_kind {
                    self.advance();
                }
                rows.push(row_vals);
            } else {
                if !self.has_error {
                    self.error("Expected '(' around table row values.");
                }
                if self.current.kind == TokenKind::RightBracket || self.current.kind == TokenKind::EOF {
                    break;
                }
                self.advance();
            }

            if self.current.kind == TokenKind::Comma {
                self.advance();
            }
        }
        }

        if self.current.kind == TokenKind::RightBracket {
            self.advance();
        }

        Some(Expr {
            kind: ExprKind::TableLiteral { columns, rows },
            span,
        })
    }

    pub(in crate::frontend::parser) fn parse_database_literal(&mut self) -> Option<Expr> {
        let span = self.current.span.clone();
        if self.current.kind == TokenKind::Database {
            self.advance();
        }
        if self.current.kind != TokenKind::LeftBrace { return None; }
        self.advance(); // past '{'

        let mut fields = Vec::new();
        while self.current.kind != TokenKind::RightBrace && self.current.kind != TokenKind::EOF {
             let field = if let Some(id) = self.parse_identifier_as_string_id(false) { id } else { break; };
             if self.current.kind != TokenKind::Equal && self.current.kind != TokenKind::Colon { break; }
             self.advance();
             let val = self.parse_expression(Precedence::Lowest)?;
             fields.push((field, val));

             if self.current.kind == TokenKind::Comma {
                 self.advance();
             }
        }

        Some(Expr {
            kind: ExprKind::DatabaseLiteral(fields),
            span,
        })
    }
}
