use crate::frontend::lexer::TokenKind;
use crate::frontend::ast::{Stmt, StmtKind, Type, HaltArm, HaltLevel};
use crate::intern::StringId;
use crate::error::Span;
use super::parser::Parser;

impl<'a> Parser<'a> {
    pub fn parse_fiber_statement(&mut self) -> Option<Stmt> {
        if self.peek.kind == TokenKind::Colon { self.parse_fiber_decl() } else { self.parse_fiber_def() }
    }

    pub fn parse_fiber_def(&mut self) -> Option<Stmt> {
        let start_span = self.current.span.clone();
        self.advance();
        let name = self.parse_identifier_as_string_id(true)?;
        self.finish_fiber_def(start_span, name, None)
    }

    pub fn finish_fiber_def(&mut self, start_span: Span, name: StringId, return_type: Option<Type>) -> Option<Stmt> {
        if self.current.kind != TokenKind::LeftParen { return None; }
        self.advance();
        let mut params = Vec::new();
        let mut return_type = return_type;
        while self.current.kind != TokenKind::RightParen && self.current.kind != TokenKind::EOF {
            if self.current.kind == TokenKind::Arrow {
                self.advance();
                return_type = match self.parse_type() {
                    Some(t) => Some(t),
                    None => {
                        self.error("Unknown return type. Valid types: i, f, s, b, date, json, array:<type>, set:<kind>, map:<type>, db, fiber:<type>.");
                        return None;
                    }
                };
                break;
            }
            let ty = match self.parse_type() {
                Some(t) => t,
                None => {
                    self.error("Unknown parameter type. Parameters must be declared as 'type: name' (e.g. 'i: x'); valid types: i, f, s, b, date, json, array:<type>, set:<kind>, map:<type>, db, fiber:<type>.");
                    return None;
                }
            };
            if self.current.kind != TokenKind::Colon {
                self.error("Parameter declarations must use 'type: name' (e.g. 'i: x').");
                return None;
            }
            self.advance();
            let param_name = self.parse_identifier_as_string_id(false)?;
            params.push((ty, param_name));
            if self.current.kind == TokenKind::Comma { self.advance(); }
        }
        if self.current.kind == TokenKind::RightParen { self.advance(); }
        if self.current.kind != TokenKind::LeftBrace { return None; }
        self.advance();
        let mut body = Vec::new();
        let mut halt_arms: Vec<HaltArm> = Vec::new();
        while self.current.kind != TokenKind::RightBrace && self.current.kind != TokenKind::EOF {
            if Self::at_halt_arm(self.current.kind.clone(), self.peek.kind.clone(), &self.interner) {
                if let Some(arm) = self.parse_halt_arm()? {
                    halt_arms.push(arm);
                }
                continue;
            }
            if let Some(stmt) = self.parse_statement() { body.push(stmt); } else { self.advance(); }
        }
        if !self.finish_definition("fiber") {
            return None;
        }
        Some(Stmt { kind: StmtKind::FiberDef { name, params, return_type: return_type.map(Box::new), body, halt_arms }, span: start_span })
    }

    fn at_halt_arm(current: TokenKind, peek: TokenKind, interner: &crate::intern::Interner) -> bool {
        match current {
            TokenKind::Identifier(id) => {
                interner.lookup(id) == "on" && peek == TokenKind::Halt
            }
            _ => false,
        }
    }

    fn parse_halt_arm(&mut self) -> Option<Option<HaltArm>> {
        let span = self.current.span.clone();
        self.advance(); // past 'on'
        self.advance(); // past 'halt'
        if self.current.kind != TokenKind::Dot {
            self.error("Expected '.' after 'halt' in an 'on halt.level;' arm.");
            return None;
        }
        self.advance(); // past '.'
        let level = match self.current.kind {
            TokenKind::Error => { self.advance(); HaltLevel::Error }
            TokenKind::Fatal => { self.advance(); HaltLevel::Fatal }
            TokenKind::Alert => {
                self.error("'on halt.alert' is not valid: halt.alert never aborts execution, so there is nothing to recover from.");
                return None;
            }
            _ => {
                self.error("Expected 'error' or 'fatal' after 'halt' in an 'on halt.level;' arm.");
                return None;
            }
        };

        let mut binding = None;
        if self.current.kind == TokenKind::As {
            self.advance(); // past 'as'
            if let TokenKind::Identifier(id) = self.current.kind {
                binding = Some(id);
                self.advance(); // past the binding name
            } else {
                self.error("Expected a name after 'as' in an 'on halt.level;' arm.");
                return None;
            }
        }
        self.expect_semicolon();

        let mut body = Vec::new();
        while self.current.kind != TokenKind::End && self.current.kind != TokenKind::EOF {
            if Self::at_halt_arm(self.current.kind.clone(), self.peek.kind.clone(), &self.interner) {
                break;
            }
            if let Some(stmt) = self.parse_statement() { body.push(stmt); } else { self.advance(); }
        }
        if self.current.kind != TokenKind::End {
            self.error("Expected 'end' to close the 'on halt.level;' arm.");
            return None;
        }
        self.advance(); // past 'end'
        self.reject_block_semicolon("'end'");
        Some(Some(HaltArm { level, binding, body, span }))
    }

    pub fn parse_fiber_decl(&mut self) -> Option<Stmt> {
        let start_span = self.current.span.clone();
        self.advance(); 
        self.advance(); 
        let inner_type = if self.peek.kind == TokenKind::Equal {
            None
        } else {
            let ty = self.parse_type();
            if self.current.kind == TokenKind::Colon { self.advance(); }
            ty
        };
        let name = self.parse_identifier_as_string_id(true)?;
        if self.current.kind == TokenKind::LeftParen { return self.finish_fiber_def(start_span, name, inner_type); }
        if self.current.kind != TokenKind::Equal { return None; }
        self.advance(); 
        let fiber_name = self.parse_identifier_as_string_id(true)?;
        if self.current.kind != TokenKind::LeftParen { return None; }
        self.advance(); 
        let args = self.parse_arguments();
        if self.current.kind == TokenKind::RightParen { self.advance(); }
        self.expect_semicolon();
        Some(Stmt { kind: StmtKind::FiberDecl { inner_type: inner_type.map(Box::new), name, fiber_name, args }, span: start_span })
    }
}
