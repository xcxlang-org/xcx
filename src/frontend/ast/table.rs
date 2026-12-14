use crate::intern::StringId;
use super::expr::Expr;
use crate::sema::types::Type;

#[derive(Debug, Clone, PartialEq)]
pub enum ColumnAttribute {
    Auto,
    PrimaryKey,
    Unique,
    Optional,
    Default(Expr),
    ForeignKey(StringId, StringId), // Table, Column
}

#[derive(Debug, Clone, PartialEq)]
pub enum DefaultConst {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(StringId),
}

impl DefaultConst {
    pub fn to_sql_literal(&self, lookup: impl Fn(StringId) -> String) -> String {
        match self {
            DefaultConst::Int(n) => n.to_string(),
            DefaultConst::Float(v) => v.to_string(),
            DefaultConst::Bool(b) => if *b { "1".to_string() } else { "0".to_string() },
            DefaultConst::Str(id) => format!("'{}'", lookup(*id).replace('\'', "''")),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ColumnDef {
    pub name: StringId,
    pub ty: Type,
    pub attributes: Vec<ColumnAttribute>,
}

impl ColumnDef {
    pub fn is_auto(&self) -> bool {
        self.attributes.iter().any(|a| matches!(a, ColumnAttribute::Auto))
    }

    pub fn is_pk(&self) -> bool {
        self.attributes.iter().any(|a| matches!(a, ColumnAttribute::PrimaryKey))
    }

    pub fn is_unique(&self) -> bool {
        self.attributes.iter().any(|a| matches!(a, ColumnAttribute::Unique))
    }

    pub fn default_const(&self) -> Option<DefaultConst> {
        self.attributes.iter().find_map(|a| match a {
            ColumnAttribute::Default(expr) => match &expr.kind {
                crate::frontend::ast::expr::ExprKind::IntLiteral(n) => Some(DefaultConst::Int(*n)),
                crate::frontend::ast::expr::ExprKind::FloatLiteral(v) => Some(DefaultConst::Float(*v)),
                crate::frontend::ast::expr::ExprKind::BoolLiteral(b) => Some(DefaultConst::Bool(*b)),
                crate::frontend::ast::expr::ExprKind::StringLiteral(id) => Some(DefaultConst::Str(*id)),
                _ => None,
            },
            _ => None,
        })
    }
}
