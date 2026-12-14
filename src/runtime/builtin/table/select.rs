use std::sync::Arc;
use parking_lot::RwLock;
use crate::vm::value::Value;
use crate::vm::core::vm::{VM, OpResult};
use crate::vm::object::{TableObj, RowObj, JoinPred};
use crate::vm::object::sql_filter::quote_identifier;
use crate::vm::opcode::MethodKind;
use crate::vm::core::executor::Executor;
use crate::vm::utils;

impl Executor {
    pub fn handle_table_select(&mut self, dst: u8, t_rc: Arc<RwLock<TableObj>>, kind: MethodKind, args: &[Value], ip: usize, locals: &mut [Value], vm_arc: &Arc<VM>) -> OpResult {
        let t = t_rc.read();
        match kind {
            MethodKind::Where => {
                if args.is_empty() {
                    return self.raise_runtime_error("R414: SQL filter requires a predicate".into(), ip);
                }
                let (filter_func, captures) = if args[0].is_func() { (args[0].as_function_idx(), args[1..].to_vec()) }
                else if args[0].is_fiber() {
                    let f_arc = args[0].as_fiber();
                    let f = f_arc.read();
                    (f.func_id as u32, f.locals.clone())
                }
                else { return OpResult::Halt; };

                let sql_where = if let Some(binding) = &t.sql_binding {
                    let predicate = self.ctx.functions.get(filter_func as usize)
                        .and_then(|chunk| chunk.sql_predicate.as_deref())
                        .and_then(|predicate| predicate.bind(&binding.table_name, &t.columns, &captures));
                    let Some(predicate) = predicate else {
                        return self.raise_runtime_error("R414: unsupported SQLite filter predicate".into(), ip);
                    };
                    Some(match t.sql_where.clone() {
                        Some(previous) => previous.and(predicate),
                        None => predicate,
                    })
                } else {
                    None
                };

                if let Some(MethodKind::Remove) = t.pending_op {
                    if let (Some(binding), Some(filter)) = (&t.sql_binding, &sql_where) {
                        let sql = format!("DELETE FROM {} WHERE {}", quote_identifier(&binding.table_name), filter.expression);
                        let connection = match binding.db_conn.open() {
                            Ok(connection) => connection,
                            Err(error) => return self.raise_runtime_error(error, ip),
                        };
                        let affected = match connection.execute(&sql, rusqlite::params_from_iter(&filter.parameters)) {
                            Ok(n) => n,
                            Err(e) => return self.raise_runtime_error(format!("R414: table remove failed: {}", e), ip),
                        };
                        let mut obj = Vec::new();
                        obj.push((std::sync::Arc::new("affected".to_string()), crate::vm::object::JsonVal::Int(affected as i64)));
                        obj.push((std::sync::Arc::new("insertId".to_string()), crate::vm::object::JsonVal::Int(0)));
                        let res = Value::from_json(Arc::new(crate::vm::object::JsonObj::new(crate::vm::object::JsonVal::Object(Arc::new(parking_lot::RwLock::new(obj))))));
                        unsafe { locals[dst as usize].dec_ref(); }
                        locals[dst as usize] = res;
                        return OpResult::Continue;
                    }
                    return self.raise_runtime_error("R414: table removal requires a SQLite filter".into(), ip);
                }

                let row_count = t.len();
                drop(t);
                let mut filtered = Vec::new();

                let key = Arc::as_ptr(&t_rc) as usize;

                for i in 0..row_count {
                    let cache_vec = self.row_cache.entry(key).or_insert_with(|| vec![Value::from_bool(false); row_count]);
                    if cache_vec.len() <= i {
                        *cache_vec = vec![Value::from_bool(false); row_count];
                    }
                    let row_val = if cache_vec[i].is_row() {
                        let v = cache_vec[i];
                        unsafe { v.inc_ref(); }
                        v
                    } else {
                        let v = Value::from_row(Arc::new(RowObj { table: t_rc.clone(), row_idx: i as u32 }));
                        cache_vec[i] = v;
                        let temp = v;
                        unsafe { temp.inc_ref(); }
                        temp
                    };

                    let mut run_args = vec![row_val];
                    for a in &args[1..] { unsafe { a.inc_ref(); } run_args.push(*a); }
                    if let Some(res) = self.run_frame(self.ctx.functions[filter_func as usize].clone(), &run_args, vm_arc) {
                        let res: Value = res;
                        if res.is_bool() && res.as_bool() {
                            let mut row_copy = Vec::new();
                            let guard = t_rc.read();
                            let cols_len = guard.columns.len();
                            let start_idx = i * cols_len;
                            for v in &guard.rows[start_idx..start_idx + cols_len] { unsafe { (v as &Value).inc_ref(); } row_copy.push(*v); }
                            filtered.extend(row_copy);
                        }
                        unsafe { res.dec_ref(); }
                    }
                    unsafe { row_val.dec_ref(); }
                    for a in run_args.into_iter().skip(1) { unsafe { a.dec_ref(); } }
                }
                
                let t_read = t_rc.read();
                let res = Value::from_table(Arc::new(RwLock::new(TableObj {
                    table_name: t_read.table_name.clone(), columns: t_read.columns.clone(), rows: filtered, sql_binding: t_read.sql_binding.clone(), sql_where, pending_op: None,
                })));
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::Join => {
                if args.is_empty() { return OpResult::Halt; }
                let right_rc = args[0].as_table();
                let pred = if args.len() >= 3 {
                    let lk = String::from_utf8_lossy(&args[1].as_string()).into_owned();
                    let rk = String::from_utf8_lossy(&args[2].as_string()).into_owned();
                    JoinPred::Keys(lk, rk)
                } else if args.len() == 2 {
                    if args[1].is_func() { JoinPred::Lambda(args[1].as_function_idx() as usize) }
                    else {
                        let f_arc = args[1].as_fiber();
                        let f = f_arc.read();
                        JoinPred::Closure(f.func_id as usize, f.locals.clone())
                    }
                } else { return OpResult::Halt; };
                let left_data = t.clone();
                let right_data = right_rc.read().clone();
                drop(t);
                let result = utils::table::join_tables(&left_data, &right_data, &pred, "b", self, vm_arc);
                let res = Value::from_table(Arc::new(RwLock::new(result)));
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::Show => {
                println!("{}", t.to_formatted_grid());
                let res = Value::from_bool(true);
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::Count | MethodKind::Len | MethodKind::Size => {
                let res = if let (Some(binding), Some(where_clause)) = (&t.sql_binding, &t.sql_where) {
                    let sql = format!("SELECT COUNT(*) FROM {} WHERE {}", quote_identifier(&binding.table_name), where_clause.expression);
                    let conn = match binding.db_conn.open() {
                        Ok(connection) => connection,
                        Err(error) => return self.raise_runtime_error(error, ip),
                    };
                    let count = match conn.query_row(&sql, rusqlite::params_from_iter(&where_clause.parameters), |row| row.get(0)) {
                        Ok(count) => count,
                        Err(error) => return self.raise_runtime_error(format!("R403: DB query error: {error}"), ip),
                    };
                    Value::from_i64(count)
                } else {
                    Value::from_i64(t.len() as i64)
                };
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = res;
            }
            MethodKind::Find => {
                if args.is_empty() { 
                    return OpResult::Halt; 
                }
                let filter_func = if args[0].is_func() {
                    args[0].as_function_idx()
                } else if args[0].is_fiber() {
                    args[0].as_fiber().read().func_id as u32
                } else {
                    return OpResult::Halt;
                };
                let row_count = t.len();
                drop(t);
                let mut found_idx: i64 = -1;
                for i in 0..row_count {
                    let row_ref = Arc::new(RowObj { table: t_rc.clone(), row_idx: i as u32 });
                    let row_val = Value::from_row(row_ref);
                    let mut run_args = vec![row_val];
                    for a in &args[1..] { unsafe { a.inc_ref(); } run_args.push(*a); }
                    if let Some(res) = self.run_frame(self.ctx.functions[filter_func as usize].clone(), &run_args, vm_arc) {
                        if res.is_bool() && res.as_bool() {
                            found_idx = i as i64;
                            unsafe { res.dec_ref(); }
                            unsafe { row_val.dec_ref(); }
                            for a in run_args.into_iter().skip(1) { unsafe { a.dec_ref(); } }
                            break;
                        }
                        unsafe { res.dec_ref(); }
                    }
                    unsafe { row_val.dec_ref(); }
                    for a in run_args.into_iter().skip(1) { unsafe { a.dec_ref(); } }
                }
                unsafe { locals[dst as usize].dec_ref(); }
                locals[dst as usize] = Value::from_i64(found_idx);
            }
            _ => { return OpResult::Halt; }
        }
        OpResult::Continue
    }

    pub fn handle_table_query<'a>(
        &mut self,
        dst: u8,
        t_rc: Arc<RwLock<TableObj>>,
        kind: MethodKind,
        args: &[Value],
        ip: usize,
        locals: &mut [Value],
    ) -> OpResult {
        let t = t_rc.read();
        let value = if let Some(binding) = &t.sql_binding {
            let (sql, parameters) = if kind == MethodKind::Query && !args.is_empty() {
                (args[0].to_string(), &[][..])
            } else {
                let mut sql = format!("SELECT * FROM {}", quote_identifier(&binding.table_name));
                let parameters = if let Some(filter) = &t.sql_where {
                    sql.push_str(" WHERE ");
                    sql.push_str(&filter.expression);
                    filter.parameters.as_slice()
                } else {
                    &[]
                };
                (sql, parameters)
            };
            let connection = match binding.db_conn.open() {
                Ok(connection) => connection,
                Err(error) => return self.raise_runtime_error(error, ip),
            };
            match crate::runtime::builtin::db::read::select(&connection, &sql, parameters, Some(&t)) {
                Ok(value) => value,
                Err(error) => return self.raise_runtime_error(format!("R403: {error}"), ip),
            }
        } else {
            Value::from_table(Arc::new(RwLock::new(t.clone())))
        };
        unsafe { locals[dst as usize].dec_ref(); }
        locals[dst as usize] = value;
        OpResult::Continue
    }

    pub fn handle_table_to_json<'a>(
        &mut self,
        dst: u8,
        t_rc: Arc<RwLock<TableObj>>,
        locals: &mut [Value],
    ) -> OpResult {
        let json = t_rc.read().to_json();
        let res = Value::from_json(Arc::new(crate::vm::object::JsonObj::new(json)));
        unsafe { locals[dst as usize].dec_ref(); }
        locals[dst as usize] = res;
        OpResult::Continue
    }
}
