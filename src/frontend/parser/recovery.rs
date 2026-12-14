use crate::error::Span;
use crate::frontend::ast::{Expr, ExprKind};
use crate::frontend::lexer::TokenKind;
use super::parser::Parser;

const BRACE_EXPRESSION_SEMICOLON_HINT: &str =
    "This '}' closes an expression, not a code block, so it needs ';'.";

impl<'a> Parser<'a> {
    pub fn error(&mut self, message: &str) {
        self.error_at(self.current.span, message);
    }

    pub fn error_at(&mut self, span: Span, message: &str) {
        self.error_at_with_hint(span, message, None);
    }

    pub fn error_at_with_hint(&mut self, span: Span, message: &str, hint: Option<&'static str>) {
        if let Some(diagnostics) = &self.diagnostics {
            diagnostics.emit_with_hint("Source syntax validation failed", span, hint);
        } else {
            let mut reporter = crate::error::Reporter::new(self.source);
            reporter.error_with_hint(span.line, span.col, span.len, message, hint);
        }
        self.has_error = true;
    }

    pub fn synchronize(&mut self) {
        while self.current.kind != TokenKind::EOF {
            if self.current.kind == TokenKind::Semicolon {
                self.advance();
                return;
            }

            match self.current.kind {
                TokenKind::Func | TokenKind::Fiber | TokenKind::Const | TokenKind::If | TokenKind::While | TokenKind::For | TokenKind::Return | TokenKind::GreaterBang => return,
                _ => {}
            }

            self.advance();
        }
    }

    pub fn expect(&mut self, kind: TokenKind, message: &str) -> bool {
        if self.current.kind == kind {
            self.advance();
            true
        } else {
            self.error(message);
            false
        }
    }

    pub(super) fn expr_ended_with_brace(expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::MailSend { .. }
            | ExprKind::ArrayOrSetLiteral { .. }
            | ExprKind::SetLiteral { .. }
            | ExprKind::MapLiteral { .. }
            | ExprKind::TableLiteral { .. }
            | ExprKind::DatabaseLiteral(_)
            | ExprKind::MailLiteral(_) => true,
            ExprKind::As { expr, .. } | ExprKind::Yield(expr) => Self::expr_ended_with_brace(expr),
            ExprKind::Binary { right, .. } | ExprKind::Unary { right, .. } => Self::expr_ended_with_brace(right),
            ExprKind::Lambda { body, .. } => Self::expr_ended_with_brace(body),
            ExprKind::RandomChoice { set } => Self::expr_ended_with_brace(set),
            _ => false,
        }
    }

    pub fn expect_semicolon(&mut self) -> bool {
        let ended_with_brace = std::mem::take(&mut self.brace_expr_ended)
            || self.previous.kind == TokenKind::RightBrace;
        if self.current.kind == TokenKind::Semicolon {
            self.advance();
            true
        } else {
            let span = Span {
                file: self.previous.span.file,
                line: self.previous.end_line,
                col: self.previous.end_col,
                len: 1,
            };
            let hint = ended_with_brace.then_some(BRACE_EXPRESSION_SEMICOLON_HINT);
            self.error_at_with_hint(span, "Expected ';' at the end of the statement.", hint);
            false
        }
    }

    pub(super) fn finish_definition(&mut self, definition: &str) -> bool {
        if self.current.kind != TokenKind::RightBrace {
            self.error(&format!("Expected '}}' to close the {definition} definition."));
            return false;
        }
        self.advance();
        if self.current.kind == TokenKind::Semicolon {
            self.reject_block_semicolon(&format!("the {definition} definition's closing '}}'"));
        }
        true
    }

    pub fn reject_block_semicolon(&mut self, after: &str) {
        if self.current.kind == TokenKind::Semicolon {
            self.error(&format!(
                "[S112] Block keywords take no semicolon: remove the ';' after {}. Statement semicolons are unchanged.",
                after
            ));
            self.advance();
        }
    }
}
