use rusqlite::types::Value as SqlValue;

use super::VMColumn;
use crate::vm::value::Value;

#[derive(Clone, Copy)]
pub(crate) enum FilterOp {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    And,
    Or,
}

#[derive(Clone)]
pub(crate) enum SqlPredicate {
    Column(String),
    Boolean(bool),
    Literal(SqlValue),
    Capture(usize),
    Binary(FilterOp, Box<Self>, Box<Self>),
    Not(Box<Self>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct SqlFilter {
    pub(crate) expression: String,
    pub(crate) parameters: Vec<SqlValue>,
}

pub(crate) fn quote_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

impl SqlPredicate {
    pub(crate) fn bind(&self, table: &str, columns: &[VMColumn], captures: &[Value]) -> Option<SqlFilter> {
        let mut filter = SqlFilter { expression: String::new(), parameters: Vec::new() };
        filter.expression = self.render(table, columns, captures, &mut filter.parameters, true)?;
        Some(filter)
    }

    fn render(
        &self,
        table: &str,
        columns: &[VMColumn],
        captures: &[Value],
        parameters: &mut Vec<SqlValue>,
        expect_boolean: bool,
    ) -> Option<String> {
        match self {
            Self::Column(name) => {
                let column = columns.iter().find(|column| column.name == *name)?;
                if expect_boolean && column.ty != crate::frontend::ast::Type::Bool {
                    return None;
                }
                Some(format!("{}.{}", quote_identifier(table), quote_identifier(&column.name)))
            }
            Self::Boolean(value) => {
                parameters.push(SqlValue::Integer(i64::from(*value)));
                Some("?".into())
            }
            Self::Literal(value) => {
                if expect_boolean { return None; }
                parameters.push(value.clone());
                Some("?".into())
            }
            Self::Capture(index) => {
                let value = captures.get(*index)?;
                if expect_boolean && !value.is_bool() { return None; }
                if !(value.is_int() || value.is_float() || value.is_bool()
                    || value.is_string() || value.is_date() || value.is_null())
                {
                    return None;
                }
                parameters.push(value.to_sql_value());
                Some("?".into())
            }
            Self::Binary(op, left, right) => {
                let logical = matches!(op, FilterOp::And | FilterOp::Or);
                let op = match op {
                    FilterOp::Equal => "=",
                    FilterOp::NotEqual => "<>",
                    FilterOp::Less => "<",
                    FilterOp::LessEqual => "<=",
                    FilterOp::Greater => ">",
                    FilterOp::GreaterEqual => ">=",
                    FilterOp::And => "AND",
                    FilterOp::Or => "OR",
                };
                let left = left.render(table, columns, captures, parameters, logical)?;
                let right = right.render(table, columns, captures, parameters, logical)?;
                Some(format!("({left} {op} {right})"))
            }
            Self::Not(inner) => Some(format!("(NOT {})", inner.render(table, columns, captures, parameters, true)?)),
        }
    }
}

impl SqlFilter {
    pub(crate) fn and(self, next: Self) -> Self {
        let mut parameters = self.parameters;
        parameters.extend(next.parameters);
        Self { expression: format!("({}) AND ({})", self.expression, next.expression), parameters }
    }
}
