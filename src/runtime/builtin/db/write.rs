use std::sync::Arc;
use crate::frontend::ast::Type;
use crate::vm::core::vm::OpResult;
use crate::vm::Executor;
use crate::vm::value::Value;
use crate::vm::object::{DatabaseObj, JsonObj};
use crate::vm::object::sql_filter::quote_identifier;
use crate::vm::opcode::MethodKind;

fn sqlite_rowid_expression(conn: &rusqlite::Connection, table: &str) -> rusqlite::Result<String> {
    conn.query_row(
        "WITH target AS (
            SELECT tables.schema, tables.wr
            FROM pragma_table_list AS tables
            JOIN pragma_database_list AS db ON db.name = tables.schema
            WHERE tables.name = ?1 COLLATE NOCASE
            ORDER BY tables.schema <> 'temp', db.seq
            LIMIT 1
        ), aliases(name) AS (VALUES ('rowid'), ('_rowid_'), ('oid'))
        SELECT coalesce((
            SELECT aliases.name FROM target, aliases
            WHERE target.wr = 0 AND NOT EXISTS (
                SELECT 1 FROM pragma_table_xinfo(?1, target.schema) AS cols
                WHERE cols.name = aliases.name COLLATE NOCASE
            ) LIMIT 1
        ), 'NULL')",
        [table],
        |row| row.get(0),
    )
}

fn execute_save(
    conn: &rusqlite::Connection,
    sql: &str,
    params: Vec<Box<dyn rusqlite::ToSql>>,
) -> rusqlite::Result<(usize, i64)> {
    let mut statement = conn.prepare(sql)?;
    let mut rows = statement.query(rusqlite::params_from_iter(params))?;
    let mut affected = 0;
    let mut row_id = 0;
    while let Some(row) = rows.next()? {
        affected += 1;
        row_id = row.get::<_, Option<i64>>(0)?.unwrap_or(0);
    }
    Ok((affected, row_id))
}

impl Executor {
    pub fn handle_database_write(&mut self, dst: u8, db_rc: Arc<DatabaseObj>, kind: crate::vm::opcode::MethodKind, args: &[Value], names: Option<&[String]>, ip: usize, locals: &mut [Value]) -> OpResult {
        if args.is_empty() { return OpResult::Continue; }
        
        let mut sqls = Vec::new();
        let mut params_list = Vec::new();
        let mut save_rowid_table = None;
        
        match kind {
            crate::vm::opcode::MethodKind::Insert => {
                if !args[0].is_table() {
                    return self.raise_runtime_error("R409: Insert expects a table as first argument".to_string(), ip);
                }
                let table_rc = args[0].as_table();
                let table = table_rc.read();
                
                let mut col_names = Vec::new();
                let mut placeholders = Vec::new();
                let mut params = Vec::new();
                
                let bindable_cols: Vec<&crate::vm::object::VMColumn> = table.columns.iter().filter(|c| !c.is_auto).collect();
                let mut next_positional_col_idx = 0;
                
                for arg_idx in 1..args.len() {
                    let arg_val = &args[arg_idx];
                    let named_col = if let Some(arg_names) = names {
                        if let Some(name) = arg_names.get(arg_idx) {
                            if !name.is_empty() {
                                bindable_cols.iter().find(|col| col.name == *name).copied()
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    
                    let col = if let Some(col) = named_col {
                        col
                    } else {
                        if next_positional_col_idx < bindable_cols.len() {
                            let col = bindable_cols[next_positional_col_idx];
                            next_positional_col_idx += 1;
                            col
                        } else {
                            continue;
                        }
                    };
                    
                    col_names.push(format!("[{}]", col.name));
                    placeholders.push("?".to_string());
                    params.push(Box::new(arg_val.to_sql_value()) as Box<dyn rusqlite::ToSql>);
                }
                
                let sql = format!("INSERT INTO [{}] ({}) VALUES ({})", table.table_name, col_names.join(", "), placeholders.join(", "));
                sqls.push(sql);
                params_list.push(params);
            }
            crate::vm::opcode::MethodKind::Truncate => {
                let table_name = if args[0].is_table() {
                    args[0].as_table().read().table_name.clone()
                } else {
                    args[0].to_string()
                };
                sqls.push(format!("DELETE FROM [{}]", table_name));
                params_list.push(Vec::new());
            }
            crate::vm::opcode::MethodKind::Push => {
                if !args[0].is_table() { return OpResult::Halt; }
                let table_rc = args[0].as_table();
                let table = table_rc.read();
                
                let mut col_names = Vec::new();
                let mut placeholders = Vec::new();
                let mut col_indices = Vec::new();
                for (i, col) in table.columns.iter().enumerate() {
                    if col.is_auto { continue; }
                    col_names.push(format!("[{}]", col.name));
                    placeholders.push("?".to_string());
                    col_indices.push(i);
                }
                
                let sql = format!("INSERT INTO [{}] ({}) VALUES ({})", table.table_name, col_names.join(", "), placeholders.join(", "));
                let num_cols = table.columns.len();
                let num_rows = table.len();
                for r_idx in 0..num_rows {
                    let mut params = Vec::new();
                    for &col_idx in &col_indices {
                        let cell_idx = r_idx * num_cols + col_idx;
                        params.push(Box::new(table.rows[cell_idx].to_sql_value()) as Box<dyn rusqlite::ToSql>);
                    }
                    sqls.push(sql.clone());
                    params_list.push(params);
                }
            }
            MethodKind::Save => {
                if !args[0].is_table() { return OpResult::Halt; }
                let table_rc = args[0].as_table();
                let table = table_rc.read();
                
                let Some(pk_col) = table.columns.iter().find(|c| c.is_pk) else {
                    return self.raise_runtime_error("R410: Save (upsert) requires a primary key in table schema".to_string(), ip);
                };
                let table_name = quote_identifier(&table.table_name);
                let pk_name = quote_identifier(&pk_col.name);
                
                let mut col_names = Vec::new();
                let mut placeholders = Vec::new();
                let mut col_indices = Vec::new();
                let mut updates = Vec::new();
                for (i, col) in table.columns.iter().enumerate() {
                    if col.is_auto { continue; }
                    let col_name = quote_identifier(&col.name);
                    if !col.is_pk {
                        updates.push(format!("{col_name} = excluded.{col_name}"));
                    }
                    col_names.push(col_name);
                    placeholders.push("?".to_string());
                    col_indices.push(i);
                }
                
                let mut sql = format!("INSERT INTO {table_name} ({}) VALUES ({}) ON CONFLICT({pk_name}) DO UPDATE SET {}",
                    col_names.join(", "), placeholders.join(", "), updates.join(", "));
                if matches!(pk_col.ty, Type::Int | Type::Bool) {
                    sql.push_str(" RETURNING ");
                    sql.push_str(&pk_name);
                } else {
                    save_rowid_table = Some(table.table_name.clone());
                }
                
                let num_cols = table.columns.len();
                let num_rows = table.len();
                for r_idx in 0..num_rows {
                    let mut params = Vec::new();
                    for &col_idx in &col_indices {
                        let cell_idx = r_idx * num_cols + col_idx;
                        params.push(Box::new(table.rows[cell_idx].to_sql_value()) as Box<dyn rusqlite::ToSql>);
                    }
                    sqls.push(sql.clone());
                    params_list.push(params);
                }
            }
            _ => {

                sqls.push(args[0].to_string());
                let mut params = Vec::new();
                if args.len() > 1 {
                    let values = match super::parameters::bind(&args[1]) {
                        Ok(values) => values,
                        Err(message) => return self.raise_runtime_error(message, ip),
                    };
                    params = values.into_iter().map(|value| Box::new(value) as Box<dyn rusqlite::ToSql>).collect();
                }
                params_list.push(params);
            }
        }

        let mut affected = 0;
        let mut last_id = 0;
        let conn = match db_rc.conn.open() {
            Ok(connection) => connection,
            Err(error) => return self.raise_runtime_error(error, ip),
        };

        let mut save_rowid = None::<String>;
        for (mut sql, params) in sqls.into_iter().zip(params_list) {
            let result = if kind == MethodKind::Save {
                (|| {
                    if let Some(table) = &save_rowid_table {
                        let expression = match &save_rowid {
                            Some(expression) => expression,
                            None => save_rowid.insert(sqlite_rowid_expression(&conn, table)?),
                        };
                        sql.push_str(" RETURNING ");
                        sql.push_str(expression);
                    }
                    execute_save(&conn, &sql, params)
                })()
            } else {
                conn.execute(&sql, rusqlite::params_from_iter(params))
                    .map(|affected| (affected, conn.last_insert_rowid()))
            };
            match result {
                Ok((n, row_id)) => {
                    affected += n;
                    if n != 0 || kind != MethodKind::Save {
                        last_id = row_id;
                    }
                }
                Err(e) => {
                    let message = format!("R403: DB write error: {} in SQL: {}", e, sql);
                    if !conn.is_autocommit() {
                        if let Err(rollback_error) = conn.execute("ROLLBACK", []) {
                            return self.raise_runtime_error(
                                format!("{}; rollback failed: {}", message, rollback_error),
                                ip,
                            );
                        }
                    }
                    return self.raise_runtime_error(message, ip);
                }
            }
        }

        let mut obj = Vec::new();
        obj.push((std::sync::Arc::new("affected".to_string()), crate::vm::object::JsonVal::Int(affected as i64)));
        obj.push((std::sync::Arc::new("insertId".to_string()), crate::vm::object::JsonVal::Int(last_id as i64)));
        let res = Value::from_json(Arc::new(JsonObj::new(crate::vm::object::JsonVal::Object(Arc::new(parking_lot::RwLock::new(obj))))));
        
        
        unsafe { locals[dst as usize].dec_ref(); }
        locals[dst as usize] = res;
        OpResult::Continue
    }
}
