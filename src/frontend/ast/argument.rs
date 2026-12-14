use crate::intern::StringId;
use super::expr::Expr;

#[derive(Debug, Clone, PartialEq)]
pub enum Argument {
    Positional(Expr),
    Named(StringId, Expr),
}

impl Argument {
    pub fn expr(&self) -> &Expr {
        match self {
            Argument::Positional(e) => e,
            Argument::Named(_, e) => e,
        }
    }

    pub fn expr_mut(&mut self) -> &mut Expr {
        match self {
            Argument::Positional(e) => e,
            Argument::Named(_, e) => e,
        }
    }
}
