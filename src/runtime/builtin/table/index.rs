use std::sync::Arc;
use parking_lot::RwLock;
use crate::vm::core::vm::OpResult;
use crate::vm::core::executor::Executor;
use crate::vm::opcode::MethodKind;
use crate::vm::value::Value;
use crate::vm::object::{TableObj, RowObj, JsonObj};
use crate::vm::utils::json::value_to_json;

impl Executor {
    pub fn handle_table_index<'a>(
        &mut self,
        dst: u8,
        t_rc: Arc<RwLock<TableObj>>,
        args: &[Value],
        _ip: usize,
        locals: &mut [Value],
        is_first: bool,
    ) -> OpResult {
        let t = t_rc.read();
        if is_first {
            let res = if !t.rows.is_empty() {
                Value::from_row(Arc::new(RowObj {
                    table: t_rc.clone(),
                    row_idx: 0,
                }))
            } else {
                Value::from_bool(false)
            };
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = res;
            return OpResult::Continue;
        }

        let idx = if args[0].is_int() { args[0].as_i64() } else { -1 };
        if idx >= 0 && (idx as usize) < t.len() {
            let res = Value::from_row(Arc::new(RowObj { table: t_rc.clone(), row_idx: idx as u32 }));
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = res;
            OpResult::Continue
        } else {
            self.raise_runtime_error(format!("R303: Table index out of bounds: {} (Table length: {})", idx, t.len()), 0)
        }
    }

    pub fn handle_row_method(
        &mut self,
        dst: u8,
        r: Arc<RowObj>,
        kind: MethodKind,
        args: &[Value],
        _names: Option<&[String]>,
        _ip: usize,
        locals: &mut [Value],
        _vm_arc: &Arc<crate::vm::core::vm::VM>,
    ) -> OpResult {
        match kind {
            MethodKind::Get => {
                let col_name = args[0].to_string();
                let t = r.table.read();
                if let Some(ci) = t.columns.iter().position(|c| c.name == col_name) {
                    let val = t.rows[r.row_idx as usize * t.columns.len() + ci];
                    unsafe { val.inc_ref(); }
                    unsafe { locals[dst as usize].dec_ref(); }
                    locals[dst as usize] = val;
                } else {
                    return self.raise_runtime_error(format!("R404: Column '{}' not found on table '{}'", col_name, t.table_name), _ip);
                }
            }
            MethodKind::Set => {
                let col_name = args[0].to_string();
                let val = args[1];
                let mut t = r.table.write();
                if let Some(ci) = t.columns.iter().position(|c| c.name == col_name) {
                    let cell_idx = r.row_idx as usize * t.columns.len() + ci;
                    let Some(old) = t.rows.get(cell_idx).copied() else {
                        return self.raise_runtime_error("R404: table row no longer exists".into(), _ip);
                    };
                    
                    if let Some(binding) = &t.sql_binding {
                        use crate::vm::object::sql_filter::quote_identifier;
                        let Some(pki) = t.columns.iter().position(|column| column.is_pk) else {
                            return self.raise_runtime_error("R403: updating a SQLite row requires its primary key".into(), _ip);
                        };
                        let pk_val = t.rows[r.row_idx as usize * t.columns.len() + pki];
                        let sql = format!("UPDATE {} SET {} = ? WHERE {} = ?",
                            quote_identifier(&binding.table_name), quote_identifier(&col_name),
                            quote_identifier(&t.columns[pki].name));
                        let connection = match binding.db_conn.open() {
                            Ok(connection) => connection,
                            Err(error) => return self.raise_runtime_error(error, _ip),
                        };
                        match connection.execute(&sql, [val.to_sql_value(), pk_val.to_sql_value()]) {
                            Ok(1) => {}
                            Ok(_) => return self.raise_runtime_error("R403: SQLite row no longer exists".into(), _ip),
                            Err(error) => return self.raise_runtime_error(format!("R403: DB write error: {error}"), _ip),
                        }
                    }
                    unsafe { val.inc_ref(); }
                    t.rows[cell_idx] = val;
                    unsafe { old.dec_ref(); }
                    let res = Value::from_bool(true);
                    unsafe { locals[dst as usize].dec_ref(); }
                    locals[dst as usize] = res;
                } else {
                    return self.raise_runtime_error(format!("R404: Column '{}' not found on table '{}'", col_name, t.table_name), _ip);
                }
            }
            MethodKind::ToJson => {
                let t = r.table.read();
                let mut obj = Vec::new();
                let cols_len = t.columns.len();
                for (i, col) in t.columns.iter().enumerate() {
                    obj.push((crate::vm::object::intern_key(&col.name), value_to_json(&t.rows[r.row_idx as usize * cols_len + i])));
                }
                let res = Value::from_json(Arc::new(JsonObj::new(crate::vm::object::JsonVal::Object(Arc::new(RwLock::new(obj))))));
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::Show => {
                let t = r.table.read();
                let mut s = String::new();
                let cols_len = t.columns.len();
                for (i, col) in t.columns.iter().enumerate() {
                    s.push_str(&format!("{}: {}, ", col.name, t.rows[r.row_idx as usize * cols_len + i].to_string()));
                }
                println!("{}", s);
                let res = Value::from_bool(true);
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            _ => {
                return self.raise_runtime_error(format!("Method {:?} not supported for Row", kind), _ip);
            }
        }
        OpResult::Continue
    }

    pub fn handle_row_custom(
        &mut self,
        dst: u8,
        r: Arc<RowObj>,
        col_name_bytes: &[u8],
        _ip: usize,
        locals: &mut [Value],
        _vm_arc: &Arc<crate::vm::core::vm::VM>,
    ) -> OpResult {
        let col_name = String::from_utf8_lossy(col_name_bytes);
        let t = r.table.read();
        if let Some(ci) = t.columns.iter().position(|c| c.name == col_name) {
            let val = t.rows[r.row_idx as usize * t.columns.len() + ci];
            unsafe { val.inc_ref(); }
            unsafe { locals[dst as usize].dec_ref(); }
            locals[dst as usize] = val;
            OpResult::Continue
        } else {
            self.raise_runtime_error(format!("R404: Column '{}' not found on table '{}'", col_name, t.table_name), 0)
        }
    }
}
