use crate::error::Span;
use super::token_kind::TokenKind;

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
    pub end_line: usize,
    pub end_col: usize,
}

impl Token {
    pub fn new(kind: TokenKind, line: usize, col: usize, len: usize) -> Self {
        Self {
            kind,
            span: Span { file: 0, line, col, len },
            end_line: line,
            end_col: col + len,
        }
    }
}
