use std::sync::Arc;

use parking_lot::RwLock;
use rusqlite::types::Value as SqlValue;

use crate::vm::core::executor::Executor;
use crate::vm::core::vm::OpResult;
use crate::vm::object::{JsonObj, JsonVal, StringObj, TableObj, VMColumn};
use crate::vm::object::sql_filter::quote_identifier;
use crate::vm::opcode::MethodKind;
use crate::vm::value::Value;

fn omitted_cell_value(col: &crate::vm::object::VMColumn) -> Value {
    if let Some(s) = &col.default_str {
        return Value::from_string(Arc::new(StringObj::new(s.clone().into_bytes())));
    }
    if let Some(dc) = &col.default_const {
        return match dc {
            crate::frontend::ast::DefaultConst::Int(n) => Value::from_i64(*n),
            crate::frontend::ast::DefaultConst::Float(f) => Value::from_f64(*f),
            crate::frontend::ast::DefaultConst::Bool(b) => Value::from_bool(*b),
            crate::frontend::ast::DefaultConst::Str(_) => {
                Value::from_string(Arc::new(StringObj::new(Vec::new())))
            }
        };
    }
    match col.ty {
        crate::frontend::ast::Type::Int => Value::from_i64(0),
        crate::frontend::ast::Type::Float => Value::from_f64(0.0),
        crate::frontend::ast::Type::Bool => Value::from_bool(false),
        crate::frontend::ast::Type::String => Value::from_string(Arc::new(StringObj::new(Vec::new()))),
        _ => Value::from_bool(false),
    }
}


struct PendingRow(Vec<Value>);

impl Drop for PendingRow {
    fn drop(&mut self) {
        for value in &self.0 {
            unsafe { value.dec_ref(); }
        }
    }
}

fn staged_row(table: &TableObj, args: &[Value], names: Option<&[String]>) -> PendingRow {
    let mut mapped = vec![None; table.columns.len()];
    let mut positional = Vec::new();
    if let Some(names) = names {
        for (name, value) in names.iter().zip(args) {
            if name.is_empty() {
                positional.push(*value);
            } else if let Some(index) = table.columns.iter().position(|column| column.name == *name) {
                mapped[index] = Some(*value);
            }
        }
    } else {
        positional.extend_from_slice(args);
    }
    let mut positional = positional.into_iter();
    PendingRow(table.columns.iter().enumerate().map(|(index, column)| {
        if column.is_auto {
            return Value::from_i64(0);
        }
        match mapped[index].or_else(|| positional.next()) {
            Some(value) => {
                unsafe { value.inc_ref(); }
                value
            }
            None => omitted_cell_value(column),
        }
    }).collect())
}

fn persist(
    connection: &rusqlite::Connection,
    name: &str,
    columns: &[VMColumn],
    row: &[Value],
    save_key: Option<usize>,
) -> rusqlite::Result<(usize, i64)> {
    let mut sql = format!("INSERT INTO {}", quote_identifier(name));
    let written_columns: Vec<_> = columns.iter().enumerate().filter(|(_, column)| !column.is_auto).collect();
    let parameters: Vec<SqlValue> = written_columns.iter().map(|(index, _)| row[*index].to_sql_value()).collect();
    if written_columns.is_empty() {
        sql.push_str(" DEFAULT VALUES");
    } else {
        let names: Vec<_> = written_columns.iter().map(|(_, column)| quote_identifier(&column.name)).collect();
        let placeholders = vec!["?"; names.len()].join(", ");
        sql.push_str(&format!(" ({}) VALUES ({placeholders})", names.join(", ")));
        if let Some(key) = save_key {
            let key_name = quote_identifier(&columns[key].name);
            let assignments: Vec<_> = written_columns.iter().filter(|(index, _)| *index != key)
                .map(|(_, column)| {
                    let name = quote_identifier(&column.name);
                    format!("{name} = excluded.{name}")
                })
                .collect();
            if assignments.is_empty() {
                sql.push_str(&format!(" ON CONFLICT ({key_name}) DO NOTHING"));
            } else {
                sql.push_str(&format!(" ON CONFLICT ({key_name}) DO UPDATE SET {}", assignments.join(", ")));
            }
        }
    }
    let affected = connection.execute(&sql, rusqlite::params_from_iter(&parameters))?;
    Ok((affected, if affected == 0 { 0 } else { connection.last_insert_rowid() }))
}

fn replacement_index(table: &TableObj, key: usize, value: Value) -> Option<usize> {
    table.rows.chunks_exact(table.columns.len()).position(|row| row[key] == value)
}

impl Executor {
    pub fn handle_table_insert(
        &mut self,
        dst: u8,
        table_ref: Arc<RwLock<TableObj>>,
        kind: MethodKind,
        args: &[Value],
        names: Option<&[String]>,
        ip: usize,
        locals: &mut [Value],
    ) -> OpResult {
        let mut table = table_ref.write();
        let mut row = staged_row(&table, args, names);
        let save_key = if kind == MethodKind::Save {
            table.columns.iter().position(|column| column.is_pk && !column.is_auto)
        } else {
            None
        };
        let existing = save_key.and_then(|key| replacement_index(&table, key, row.0[key]));
        let (affected, insert_id) = if let Some(binding) = &table.sql_binding {
            let connection = match binding.db_conn.open() {
                Ok(connection) => connection,
                Err(error) => return self.raise_runtime_error(error, ip),
            };
            match persist(&connection, &binding.table_name, &table.columns, &row.0, save_key) {
                Ok(receipt) => receipt,
                Err(error) => return self.raise_runtime_error(format!("R403: DB write error: {error}"), ip),
            }
        } else {
            (1, 0)
        };

        if affected != 0 {
            for (index, column) in table.columns.iter().enumerate().filter(|(_, column)| column.is_auto) {
                let generated = if table.sql_binding.is_some() {
                    insert_id
                } else {
                    let maximum = table.rows.chunks_exact(table.columns.len()).map(|row| row[index])
                        .filter(Value::is_int).map(|value| value.as_i64()).max().unwrap_or(0).max(0);
                    let Some(generated) = maximum.checked_add(1) else {
                        return self.raise_runtime_error(format!("R403: automatic column '{}' is exhausted", column.name), ip);
                    };
                    generated
                };
                row.0[index] = Value::from_i64(generated);
            }
            if let Some(index) = existing {
                let width = table.columns.len();
                for (target, value) in table.rows[index * width..(index + 1) * width].iter_mut().zip(row.0.drain(..)) {
                    unsafe { target.dec_ref(); }
                    *target = value;
                }
            } else {
                table.rows.append(&mut row.0);
            }
            if let Some(cache) = self.row_cache.remove(&(Arc::as_ptr(&table_ref) as usize)) {
                for value in cache {
                    unsafe { value.dec_ref(); }
                }
            }
        }
        let fields = vec![
            (Arc::new("affected".to_owned()), JsonVal::Int(affected as i64)),
            (Arc::new("insertId".to_owned()), JsonVal::Int(insert_id)),
        ];
        unsafe { locals[dst as usize].dec_ref(); }
        locals[dst as usize] = Value::from_json(Arc::new(JsonObj::new(JsonVal::Object(Arc::new(RwLock::new(fields))))));
        OpResult::Continue
    }
}
