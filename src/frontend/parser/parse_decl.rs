use crate::frontend::lexer::TokenKind;
use crate::frontend::ast::{Stmt, StmtKind, Expr, ExprKind, Type, SetRange};
use crate::error::Span;
use crate::intern::StringId;
use super::parser::Parser;
use super::precedence::Precedence;

impl<'a> Parser<'a> {
    pub fn parse_var_decl(&mut self, strict_type: bool) -> Option<Stmt> {
        let span = self.current.span.clone();
        let mut is_const = false;
        if self.current.kind == TokenKind::Const {
            is_const = true;
            self.advance();
        }

        let is_var_inferred = if let TokenKind::Identifier(id) = self.current.kind {
            self.interner.lookup(id) == "var"
        } else {
            false
        };

        let mut ty = if is_var_inferred {
            self.advance();
            if self.current.kind == TokenKind::Colon { self.advance(); }
            Type::Unknown
        } else {
            let ty_opt = self.parse_type();
            if ty_opt.is_none() {
                if is_const {
                    self.error("Type required for const.");
                } else if strict_type {
                    let tok = match &self.current.kind {
                        TokenKind::Identifier(id) => self.interner.lookup(*id).to_string(),
                        _ => String::new(),
                    };
                    if tok.is_empty() {
                        self.error("Unknown type in variable declaration. Valid types: i, f, s, b, date, json, array:<type>, set:<kind>, map:<type>, db, fiber:<type>.");
                    } else {
                        self.error(&format!("Unknown type '{}' in variable declaration. Valid types: i, f, s, b, date, json, array:<type>, set:<kind>, map:<type>, db, fiber:<type>.", tok));
                    }
                }
                return None;
            }
            ty_opt.unwrap()
        };

        let is_map = matches!(ty, Type::Map(_, _));
        let is_table = matches!(ty, Type::Table(_));
        let is_database = matches!(ty, Type::Database);

        if self.current.kind == TokenKind::Colon { self.advance(); }

        if ty == Type::Mail {
            let name = self.parse_identifier_as_string_id(true)?;
            if self.current.kind == TokenKind::Equal { self.advance(); }
            let value = if self.current.kind == TokenKind::LeftBrace {
                Some(Box::new(self.parse_mail_literal()?))
            } else if self.current.kind == TokenKind::Semicolon {
                self.advance();
                None
            } else {
                let value = self.parse_expression(Precedence::Lowest)?;
                self.expect_semicolon();
                Some(Box::new(value))
            };
            return Some(Stmt { kind: StmtKind::VarDecl { is_const, ty: Box::new(ty), name, value }, span });
        }

        if is_map || is_table || is_database {
            let name = self.parse_identifier_as_string_id(true)?;
            let value = if is_map {
                if self.current.kind == TokenKind::Equal { self.advance(); }
                if self.current.kind == TokenKind::LeftBrace || self.current.kind == TokenKind::Map {
                    let map_lit = self.parse_map_literal()?;
                    if let ExprKind::MapLiteral { ref key_type, ref value_type, .. } = map_lit.kind {
                        ty = Type::Map(key_type.clone(), value_type.clone());
                    }
                    self.advance();
                    self.reject_block_semicolon("the map declaration's closing '}'");
                    Some(map_lit)
                } else {
                    let val = self.parse_expression(Precedence::Lowest)?;
                    self.expect_semicolon();
                    Some(val)
                }
            } else if is_table {
                if self.current.kind == TokenKind::Equal { self.advance(); }
                if self.current.kind == TokenKind::LeftBrace || self.current.kind == TokenKind::Table {
                    let table_lit = self.parse_table_literal()?;
                    if let ExprKind::TableLiteral { ref columns, .. } = table_lit.kind {
                        ty = Type::Table(columns.clone().into());
                    }

                    self.advance();
                    self.reject_block_semicolon("the table declaration's closing '}'");
                    Some(table_lit)
                } else {
                    let val = self.parse_expression(Precedence::Lowest)?;
                    self.expect_semicolon();
                    Some(val)
                }
            } else {
                if self.current.kind == TokenKind::Equal { self.advance(); }
                if self.current.kind == TokenKind::LeftBrace || self.current.kind == TokenKind::Database {
                    let db_lit = self.parse_database_literal()?;
                    self.advance();
                    self.reject_block_semicolon("the database declaration's closing '}'");
                    Some(db_lit)
                } else {
                    let val = self.parse_expression(Precedence::Lowest)?;
                    self.expect_semicolon();
                    Some(val)
                }
            };

            return Some(Stmt {
                kind: StmtKind::VarDecl { is_const, ty: Box::new(ty), name, value: value.map(Box::new) },
                span,
            });
        }

        let mut decls = Vec::new();
        let mut ends_with_brace_literal;
        loop {
            let decl_span = self.current.span.clone();
            let name = self.parse_identifier_as_string_id(true)?;
            ends_with_brace_literal = false;
            let value = if self.current.kind == TokenKind::Equal || matches!(self.current.kind, TokenKind::RawBlock(_)) {
                if self.current.kind == TokenKind::Equal { self.advance(); }
                if self.current.kind == TokenKind::Match {
                    return self.parse_match_decl_rhs(span, is_const, ty, name);
                }

                Some(self.parse_expression(Precedence::Lowest)?)
            } else if self.current.kind == TokenKind::LeftBrace {
                ends_with_brace_literal = true;
                let lit_span = self.current.span.clone();
                self.advance(); 
                if let Type::Set(st) = &ty {
                    let st = st.clone();
                    let mut elements = Vec::new();
                    let mut range = None;
                    if self.current.kind != TokenKind::RightBrace && self.current.kind != TokenKind::EOF {
                        let first_expr = self.parse_expression(Precedence::Lowest)?;
                        if self.current.kind == TokenKind::DoubleComma {
                            self.advance();
                            let end_expr = self.parse_expression(Precedence::Lowest)?;
                            let mut step_expr = None;
                            if self.current.kind == TokenKind::AtStep {
                                self.advance();
                                let s_expr = self.parse_expression(Precedence::Lowest)?;
                                step_expr = Some(Box::new(s_expr));
                            }
                            range = Some(SetRange { start: Box::new(first_expr), end: Box::new(end_expr), step: step_expr });
                        } else {
                            elements.push(first_expr);
                            if self.current.kind == TokenKind::Comma { self.advance(); }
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
                                if self.current.kind == TokenKind::Comma { self.advance(); }
                            }
                        }
                    }
                    if self.current.kind == TokenKind::RightBrace { self.advance(); }
                    Some(Expr { kind: ExprKind::SetLiteral { set_type: st, elements, range }, span: lit_span })
                } else {
                    let mut elements = Vec::new();
                    while self.current.kind != TokenKind::RightBrace && self.current.kind != TokenKind::EOF {
                        match self.parse_expression(Precedence::Lowest) {
                            Some(expr) => elements.push(expr),
                            None => {
                                if !self.has_error {
                                    self.error("Invalid element in array literal.");
                                }
                                if self.current.kind == TokenKind::RightBrace || self.current.kind == TokenKind::EOF {
                                    break;
                                }
                                self.advance();
                            }
                        }
                        if self.current.kind == TokenKind::Comma { self.advance(); }
                    }
                    if self.current.kind == TokenKind::RightBrace { self.advance(); }
                    Some(Expr { kind: ExprKind::ArrayLiteral { elements }, span: lit_span })
                }
            } else {
                None
            };

            decls.push(Stmt {
                kind: StmtKind::VarDecl {
                    is_const,
                    ty: Box::new(ty.clone()),
                    name,
                    value: value.map(Box::new),
                },
                span: decl_span,
            });

            if self.current.kind == TokenKind::Comma {
                self.advance();
            } else {
                break;
            }
        }

        if ends_with_brace_literal {
            self.reject_block_semicolon("the declaration's closing '}'");
        } else {
            self.expect_semicolon();
        }

        if decls.len() == 1 {
            Some(decls.pop().unwrap())
        } else {
            Some(Stmt {
                kind: StmtKind::MultiVarDecl(decls),
                span,
            })
        }
    }

    pub fn parse_include_stmt(&mut self) -> Option<Stmt> {
        let span = self.current.span.clone();
        self.advance(); // past 'include'

        let path = if let TokenKind::StringLiteral(id) = self.current.kind {
            id
        } else {
            self.error("Expected a string literal path after 'include'.");
            return None;
        };
        self.advance(); // past path string

        let mut alias = None;
        if self.current.kind == TokenKind::As {
            self.advance(); // past 'as'
            if let TokenKind::Identifier(id) = self.current.kind {
                alias = Some(id);
                self.advance();
            } else {
                self.error("Expected an identifier after 'as' in 'include'.");
                return None;
            }
        }

        self.expect_semicolon();

        Some(Stmt {
            kind: StmtKind::Include { path, alias },
            span,
        })
    }

    pub fn parse_serve_stmt(&mut self) -> Option<Stmt> {
        let span = self.current.span.clone();
        self.advance(); // past 'serve'
        self.parse_serve_stmt_headless(span)
    }

    pub fn parse_serve_stmt_headless(&mut self, span: Span) -> Option<Stmt> {
        if self.current.kind != TokenKind::Colon { 
            self.error("Expected ':' after 'serve'.");
            return None; 
        }
        self.advance(); // past ':'
        let name = self.parse_identifier_as_string_id(true)?;
        if self.current.kind != TokenKind::LeftBrace { 
            self.error("Expected '{' for serve configuration.");
            return None; 
        }
        self.advance(); // past '{'
        let mut port = None;
        let mut host = None;
        let mut workers = None;
        let mut max_body = None;
        let mut routes = None;
        let mut before = None;
        let mut route_hooks: Vec<(String, Vec<StringId>)> = Vec::new();
        while self.current.kind != TokenKind::RightBrace && self.current.kind != TokenKind::EOF {
             let field_id = self.parse_identifier_as_string_id(false)?;
             let field = self.interner.lookup(field_id).to_string();

             if self.current.kind != TokenKind::Equal {
                 self.error(&format!("Expected '=' after field '{}' in serve.", field));
                 break;
             }
             self.advance(); // past '='


             if field == "routes" && self.current.kind == TokenKind::LeftBracket {
                 let arr = self.parse_serve_route_list(&mut route_hooks)?;
                 routes = Some(Box::new(arr));
             } else {
                 let val = self.parse_expression(Precedence::Lowest)?;
                 match field.as_str() {
                     "port"    => port    = Some(Box::new(val)),
                     "host"    => host    = Some(Box::new(val)),
                     "workers" => workers = Some(Box::new(val)),
                     "max_body" => max_body = Some(Box::new(val)),
                     "routes"  => routes  = Some(Box::new(val)),
                     "before"  => before  = Some(Box::new(val)),
                     _ => {}
                 }
             }
             if self.current.kind == TokenKind::Comma { self.advance(); }
        }
        if self.current.kind != TokenKind::RightBrace {
            self.error("Expected '}' at end of serve configuration.");
            return None;
        }
        self.advance(); // past '}'
        self.reject_block_semicolon("the serve configuration's closing '}'");
        if routes.is_none() {
            self.error("Property 'routes' is required in serve configuration.");
            return None;
        }
        Some(Stmt {
            kind: StmtKind::Serve {
                name,
                port: port.unwrap_or_else(|| Box::new(Expr { kind: ExprKind::IntLiteral(8080), span: span.clone() })),
                host,
                workers,
                max_body,
                routes: routes.unwrap(),
                before,
                route_hooks,
            },
            span,
        })
    }


    fn parse_serve_route_list(
        &mut self,
        route_hooks: &mut Vec<(String, Vec<StringId>)>,
    ) -> Option<Expr> {
        let span = self.current.span.clone();
        self.advance(); // past '['
        let mut elements: Vec<Expr> = Vec::new();
        while self.current.kind != TokenKind::RightBracket && self.current.kind != TokenKind::EOF {
            let entry = self.parse_expression(Precedence::Lowest)?;
            if self.current.kind == TokenKind::AtBefore {
                self.advance(); // past '@before'
                if self.current.kind != TokenKind::LeftParen {
                    self.error("Expected '(' after '@before' on a route entry.");
                    return None;
                }
                self.advance(); // past '('
                let mut hooks: Vec<StringId> = Vec::new();
                loop {
                    if let TokenKind::Identifier(id) = self.current.kind {
                        hooks.push(id);
                        self.advance(); // past the hook name
                    } else {
                        self.error("Expected a hook fiber name inside '@before(...).'");
                        return None;
                    }
                    if self.current.kind == TokenKind::Comma {
                        self.advance(); // past ','
                    } else {
                        break;
                    }
                }
                if self.current.kind != TokenKind::RightParen {
                    self.error("Expected ')' to close '@before(...).'");
                    return None;
                }
                self.advance(); // past ')'

                let key = match &entry.kind {
                    ExprKind::Binary { left, op: TokenKind::DoubleColon, .. } => {
                        match &left.kind {
                            ExprKind::StringLiteral(sid) => {
                                let raw = self.interner.lookup(*sid).to_string();
                                Some(raw.split_whitespace().collect::<Vec<&str>>().join(" "))
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                };
                let key = match key {
                    Some(k) => k,
                    None => {
                        self.error("'@before(...)' requires a literal 'METHOD /path' route key.");
                        return None;
                    }
                };
                route_hooks.push((key, hooks));
            }
            elements.push(entry);
            if self.current.kind == TokenKind::Comma {
                self.advance(); // past ','
            } else {
                break;
            }
        }
        if self.current.kind != TokenKind::RightBracket {
            self.error("Expected ']' at the end of the routes list.");
            return None;
        }
        self.advance(); // past ']'
        Some(Expr {
            kind: ExprKind::ArrayLiteral { elements },
            span,
        })
    }

    pub fn parse_database_decl(&mut self) -> Option<Stmt> {
        let span = self.current.span.clone();
        self.advance(); // past 'database'
        
        if self.current.kind != TokenKind::Colon {
             self.error("Expected ':' after 'database'.");
             return None;
        }
        self.advance(); // past ':'
        
        let name = self.parse_identifier_as_string_id(true)?;
        
        if self.current.kind != TokenKind::LeftBrace {
            self.error("Expected '{' for database declaration.");
            return None;
        }
        self.advance(); // past '{'
        
        let mut fields = Vec::new();
        while self.current.kind != TokenKind::RightBrace && self.current.kind != TokenKind::EOF {
             let field_id = self.parse_identifier_as_string_id(false)?;
             if self.current.kind != TokenKind::Equal && self.current.kind != TokenKind::Colon {
                 self.error("Expected '=' or ':' in database declaration.");
                 break;
             }
             self.advance();
             let val = self.parse_expression(Precedence::Lowest)?;
             fields.push((field_id, Box::new(val)));
             
             if self.current.kind == TokenKind::Comma {
                 self.advance();
             }
        }
        
        if self.current.kind != TokenKind::RightBrace {
            self.error("Expected '}' at end of database declaration.");
            return None;
        }
        self.advance(); // past '}'
        self.reject_block_semicolon("the database declaration's closing '}'");

        Some(Stmt {
            kind: StmtKind::DatabaseDecl { name, fields },
            span,
        })
    }
}
