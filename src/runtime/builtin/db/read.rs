use std::sync::Arc;

use parking_lot::RwLock;
use rusqlite::types::{Value as SqlValue, ValueRef};

use crate::frontend::ast::Type;
use crate::vm::Executor;
use crate::vm::core::vm::OpResult;
use crate::vm::object::{DatabaseObj, JsonObj, JsonVal, StringObj, TableObj, VMColumn};
use crate::vm::object::sql_filter::quote_identifier;
use crate::vm::value::Value;

impl Executor {
    pub fn handle_database_read(&mut self, dst: u8, db: Arc<DatabaseObj>, args: &[Value], ip: usize, locals: &mut [Value]) -> OpResult {
        let (schema, statement, arguments) = match args {
            [schema] if schema.is_table() => (Some(schema.as_table()), None, None),
            [schema, statement, rest @ ..] if schema.is_table() && rest.len() <= 1 => {
                (Some(schema.as_table()), Some(statement.to_string()), rest.first())
            }
            [statement, rest @ ..] if rest.len() <= 1 => (None, Some(statement.to_string()), rest.first()),
            _ => return self.raise_runtime_error("R403: invalid database read arguments".into(), ip),
        };
        let mut parameters = match arguments.map(super::parameters::bind).transpose() {
            Ok(parameters) => parameters.unwrap_or_default(),
            Err(error) => return self.raise_runtime_error(error, ip),
        };
        let schema = schema.as_ref().map(|schema| schema.read());
        let sql = match statement {
            Some(sql) => sql,
            None => {
                let schema = schema.as_deref().unwrap();
                let mut sql = format!("SELECT * FROM {}", quote_identifier(&schema.table_name));
                if let Some(filter) = &schema.sql_where {
                    sql.push_str(" WHERE ");
                    sql.push_str(&filter.expression);
                    parameters.extend(filter.parameters.iter().cloned());
                }
                sql
            }
        };
        let connection = match db.conn.open() {
            Ok(connection) => connection,
            Err(error) => return self.raise_runtime_error(error, ip),
        };
        match select(&connection, &sql, &parameters, schema.as_deref()) {
            Ok(value) => {
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = value;
                OpResult::Continue
            }
            Err(error) => self.raise_runtime_error(format!("R403: {error}"), ip),
        }
    }
}

pub(crate) fn select(
    connection: &rusqlite::Connection,
    sql: &str,
    parameters: &[SqlValue],
    schema: Option<&TableObj>,
) -> Result<Value, String> {
    let mut statement = connection.prepare(sql).map_err(|error| format!("DB query prepare error: {error}"))?;
    let names = statement.column_names().into_iter().map(str::to_owned).collect::<Vec<_>>();
    let mut rows = statement.query(rusqlite::params_from_iter(parameters)).map_err(query_error)?;
    if let Some(schema) = schema {
        let columns = names.into_iter().map(|name| {
            schema.columns.iter().find(|column| column.name.eq_ignore_ascii_case(&name))
                .cloned()
                .unwrap_or_else(|| VMColumn::untyped(name.clone()))
        }).collect();
        let mut table = TableObj {
            table_name: schema.table_name.clone(),
            columns,
            rows: Vec::new(),
            sql_binding: schema.sql_binding.clone(),
            sql_where: schema.sql_where.clone(),
            pending_op: None,
        };
        while let Some(row) = rows.next().map_err(query_error)? {
            for (index, column) in table.columns.iter().enumerate() {
                table.rows.push(typed_value(row, index, column)?);
            }
        }
        Ok(Value::from_table(Arc::new(RwLock::new(table))))
    } else {
        let names: Vec<_> = names.into_iter().map(Arc::new).collect();
        let mut result = Vec::new();
        while let Some(row) = rows.next().map_err(query_error)? {
            let mut fields = Vec::with_capacity(names.len());
            for (index, name) in names.iter().enumerate() {
                let value = match row.get_ref(index).map_err(query_error)? {
                    ValueRef::Null | ValueRef::Blob(_) => JsonVal::Null,
                    ValueRef::Integer(value) => JsonVal::Int(value),
                    ValueRef::Real(value) => JsonVal::Float(value),
                    ValueRef::Text(value) => JsonVal::String(Arc::new(StringObj::new(value.to_vec()))),
                };
                fields.push((Arc::clone(name), value));
            }
            result.push(JsonVal::Object(Arc::new(RwLock::new(fields))));
        }
        Ok(Value::from_json(Arc::new(JsonObj::new(JsonVal::Array(Arc::new(RwLock::new(result)))))))
    }
}

fn query_error(error: rusqlite::Error) -> String {
    format!("DB query error: {error}")
}

fn typed_value(row: &rusqlite::Row<'_>, index: usize, column: &VMColumn) -> Result<Value, String> {
    let raw = row.get_ref(index).map_err(query_error)?;
    if raw == ValueRef::Null {
        return Ok(match column.ty {
            Type::Int => Value::from_i64(0),
            Type::Float => Value::from_f64(0.0),
            Type::String => Value::from_string(Arc::new(StringObj::new(Vec::new()))),
            Type::Date => Value::from_date(0),
            _ => Value::from_bool(false),
        });
    }
    let value = match column.ty {
        Type::Int => row.get::<_, i64>(index).map(Value::from_i64),
        Type::Float => row.get::<_, f64>(index).map(Value::from_f64),
        Type::Bool => row.get::<_, i64>(index).map(|value| Value::from_bool(value != 0)),
        Type::String => row.get::<_, String>(index)
            .map(|value| Value::from_string(Arc::new(StringObj::new(value.into_bytes())))),
        Type::Date => {
            return row.get::<_, String>(index).map_err(|error| error.to_string())
                .and_then(|value| crate::runtime::builtin::date::sql::parse_date(&value)
                    .ok_or_else(|| "unparseable date text".to_owned()))
                .map(Value::from_date)
                .map_err(|error| format!("invalid SQL date in column '{}': {error}", column.name));
        }
        _ => Ok(match raw {
            ValueRef::Integer(value) => Value::from_i64(value),
            ValueRef::Real(value) => Value::from_f64(value),
            ValueRef::Text(value) => Value::from_string(Arc::new(StringObj::new(value.to_vec()))),
            _ => Value::from_bool(false),
        }),
    };
    value.map_err(|error| format!("invalid SQL value in column '{}': {error}", column.name))
}
