use std::sync::Arc;
use parking_lot::RwLock;
use crate::vm::core::vm::OpResult;
use crate::vm::Executor;
use crate::vm::value::Value;
use crate::vm::opcode::MethodKind;
use crate::vm::object::{DatabaseObj, TableObj, VMColumn};
use crate::vm::object::sql_filter::quote_identifier;

impl Executor {
    pub fn handle_database_ddl(&mut self, dst: u8, db_rc: Arc<DatabaseObj>, name: String, ip: usize, locals: &mut [Value]) -> OpResult {
        if let Some(t_val) = db_rc.tables.read().get(&name) {
            let t_rc = t_val.as_table();
            let res = Value::from_table(t_rc);
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = res;
        } else {
            let conn_clone = db_rc.conn.clone();
            let mut cols = Vec::new();
            {
                let conn = match conn_clone.open() {
                    Ok(connection) => connection,
                    Err(error) => return self.raise_runtime_error(error, ip),
                };
                let sql = format!("PRAGMA table_info([{}])", name);
                if let Ok(mut stmt) = conn.prepare(&sql) {
                    if let Ok(rows) = stmt.query_map([], |row| {
                        let cname: String = row.get(1)?;
                        let ctype: String = row.get(2)?;
                        let is_pk: i32 = row.get(5)?;
                        let ty = if ctype.to_uppercase().contains("INT") { crate::frontend::ast::Type::Int }
                                else if ctype.to_uppercase().contains("FLOAT") || ctype.to_uppercase().contains("REAL") { crate::frontend::ast::Type::Float }
                                else if ctype.to_uppercase().contains("BOOL") { crate::frontend::ast::Type::Bool }
                                else { crate::frontend::ast::Type::String };
                        Ok(VMColumn { ty, is_pk: is_pk != 0, is_auto: is_pk != 0 && ctype.to_uppercase().contains("INTEGER"), ..VMColumn::untyped(cname) })
                    }) {
                        for r in rows { if let Ok(info) = r { cols.push(info); } }
                    }
                }
            }
            if !cols.is_empty() {
                let t_rc = Arc::new(RwLock::new(TableObj {
                    table_name: name.clone(),
                    columns: cols,
                    rows: Vec::new(),
                    sql_binding: Some(crate::vm::object::SqlBinding { table_name: name.clone(), db_conn: conn_clone }),
                    sql_where: None,
                    pending_op: None,
                }));
                db_rc.tables.write().insert(name, Value::from_table(t_rc.clone()));
                let res = Value::from_table(t_rc);
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            } else {
                return self.raise_runtime_error(format!("R401: Table not found in database: {}", name), ip);
            }
        }
        OpResult::Continue
    }

    pub fn handle_database_sync(&mut self, dst: u8, db_rc: Arc<DatabaseObj>, args: &[Value], ip: usize, locals: &mut [Value]) -> OpResult {
        if args.is_empty() { return OpResult::Continue; }
        let table_val = &args[0];
        if !table_val.is_table() {
            return self.raise_runtime_error("R405: Sync expects a Table object as first argument".to_string(), ip);
        }
        
        let table_rc = table_val.as_table();
        let mut table = table_rc.write();
        
        let mut sql = format!("CREATE TABLE IF NOT EXISTS {} (", quote_identifier(&table.table_name));
        for (i, col) in table.columns.iter().enumerate() {
            if i > 0 { sql.push_str(", "); }
            let ty_str = match col.ty {
                crate::frontend::ast::Type::Int => "INTEGER",
                crate::frontend::ast::Type::Float => "REAL",
                crate::frontend::ast::Type::Bool => "INTEGER",
                _ => "TEXT",
            };
            sql.push_str(&format!("{} {}", quote_identifier(&col.name), ty_str));
            if col.is_pk {
                sql.push_str(" PRIMARY KEY");
                if col.is_auto && col.ty == crate::frontend::ast::Type::Int {
                    sql.push_str(" AUTOINCREMENT");
                }
            }
            if col.is_unique {
                sql.push_str(" UNIQUE");
            }

            if let Some(d) = &col.default_sql {
                sql.push_str(" DEFAULT ");
                sql.push_str(d);
            }
            if let Some((referenced_table, referenced_column)) = &col.foreign_key {
                sql.push_str(&format!(" REFERENCES {}({})",
                    quote_identifier(referenced_table), quote_identifier(referenced_column)));
            }
        }
        sql.push(')');

        let conn = match db_rc.conn.open() {
            Ok(connection) => connection,
            Err(error) => return self.raise_runtime_error(error, ip),
        };
        match conn.execute(&sql, []) {
            Ok(_) => {
                for column in &table.columns {
                    let Some((target, field)) = &column.foreign_key else { continue; };
                    let declared = conn.query_row(
                        "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_list(?1)
                            WHERE \"from\" = ?2 COLLATE NOCASE AND \"table\" = ?3 COLLATE NOCASE
                              AND \"to\" = ?4 COLLATE NOCASE)",
                        [&table.table_name, &column.name, target, field],
                        |row| row.get::<_, bool>(0),
                    );
                    match declared {
                        Ok(true) => {}
                        Ok(false) => return self.raise_runtime_error(
                            format!("R406: existing SQLite table {} lacks the foreign key on {}", table.table_name, column.name), ip),
                        Err(error) => return self.raise_runtime_error(
                            format!("R406: failed to verify SQLite foreign keys: {error}"), ip),
                    }
                }
                table.sql_binding = Some(crate::vm::object::SqlBinding {
                    table_name: table.table_name.clone(),
                    db_conn: db_rc.conn.clone(),
                });
                let tbl_name = table.table_name.clone();
                drop(table);
                drop(conn);
                unsafe { table_val.inc_ref(); }
                if let Some(previous) = db_rc.tables.write().insert(tbl_name, *table_val) {
                    unsafe { previous.dec_ref(); }
                }

                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = Value::from_bool(true);
                OpResult::Continue
            }
            Err(e) => {
                return self.raise_runtime_error(format!("R406: Failed to sync table {}: {}", table.table_name, e), ip);
            }
        }
    }

    pub fn handle_database_maintenance_ddl(&mut self, dst: u8, db_rc: Arc<DatabaseObj>, kind: MethodKind, args: &[Value], ip: usize, locals: &mut [Value]) -> OpResult {
        if args.is_empty() { return OpResult::Continue; }
        let table_name = if args[0].is_string() {
            String::from_utf8_lossy(&args[0].as_string()).into_owned()
        } else if args[0].is_table() {
            args[0].as_table().read().table_name.clone()
        } else {
            return self.raise_runtime_error(format!("R407: Method {:?} expects a table name or table object", kind), ip);
        };

        let conn = match db_rc.conn.open() {
            Ok(connection) => connection,
            Err(error) => return self.raise_runtime_error(error, ip),
        };
        match kind {
            MethodKind::Drop => {
                let sql = format!("DROP TABLE IF EXISTS [{}]", table_name);
                match conn.execute(&sql, []) {
                    Ok(_) => {
                        unsafe { locals[dst as usize].dec_ref(); }
                        locals[dst as usize] = Value::from_bool(true);
                        OpResult::Continue
                    }
                    Err(e) => {
                        return self.raise_runtime_error(format!("R408: Failed to drop table {}: {}", table_name, e), ip);
                    }
                }
            }
            MethodKind::Has => {
                let sql = "SELECT name FROM sqlite_master WHERE type='table' AND name=?";
                let mut stmt = conn.prepare(sql).unwrap();
                let exists = match stmt.exists([&table_name]) {
                    Ok(v) => v,
                    Err(e) => return self.raise_runtime_error(format!("R413: db.has failed: {}", e), ip),
                };
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = Value::from_bool(exists);
                OpResult::Continue
            }
            _ => OpResult::Continue
        }
    }
}
