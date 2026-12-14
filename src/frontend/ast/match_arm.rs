use crate::intern::StringId;
use crate::error::Span;
use super::expr::Expr;
use super::stmt::Stmt;

#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    pub pattern: MatchPattern,
    pub guard: Option<Box<Expr>>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MatchPattern {
    Values(Vec<MatchValue>),
    Alias(StringId),
}

#[derive(Debug, Clone, PartialEq)]
pub enum MatchValue {
    Literal(Expr),
    Range { start: Box<Expr>, end: Box<Expr> },
}
