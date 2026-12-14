use std::sync::Arc;
use std::collections::HashMap;
use parking_lot::RwLock;
use crate::vm::value::{Value, TAG_STR, TAG_FLOAT, TAG_INT, TAG_BOOL, TAG_DATE};
use crate::vm::object::{TableObj, RowObj, VMColumn, JoinPred};
use crate::vm::core::executor::Executor;
use crate::vm::core::vm::VM;

#[derive(Clone, Copy)]
pub struct HashableValue(pub Value);

impl PartialEq for HashableValue {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl Eq for HashableValue {}

impl std::hash::Hash for HashableValue {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        state.write_u64(self.0.tag);
        match self.0.tag {
            TAG_STR => {
                let val_str = self.0.as_string();
                std::hash::Hash::hash(&*val_str, state);
            }
            TAG_INT | TAG_BOOL | TAG_DATE | TAG_FLOAT => {
                state.write_u64(self.0.bits);
            }
            crate::vm::value::TAG_JSON if self.0.is_null() => state.write_u64(0),
            _ => {
                state.write_u64(self.0.bits);
            }
        }
    }
}

pub fn join_tables(
    left: &TableObj,
    right: &TableObj,
    pred: &JoinPred,
    right_name: &str,
    executor: &mut Executor,
    vm_arc: &Arc<VM>,
) -> TableObj {
    let right_key_name: Option<&str> = match pred {
        JoinPred::Keys(_, rk) => Some(rk.as_str()),
        JoinPred::Lambda(_) => None,
        JoinPred::Closure(_, _) => None,
    };
    let left_col_names: std::collections::HashSet<&str> =
        left.columns.iter().map(|c| c.name.as_str()).collect();
    let mut out_cols: Vec<VMColumn> = left.columns.clone();
    let mut right_col_map: Vec<Option<usize>> = Vec::new();
    for (_ci, col) in right.columns.iter().enumerate() {
        if right_key_name == Some(col.name.as_str()) {
            right_col_map.push(None);
            continue;
        }
        let out_name = if left_col_names.contains(col.name.as_str()) {
            format!("{}_{}", right_name, col.name)
        } else {
            col.name.clone()
        };
        right_col_map.push(Some(out_cols.len()));
        let mut column = col.clone();
        column.name = out_name;
        out_cols.push(column);
    }
    let left_rc  = Arc::new(RwLock::new(left.clone()));
    let right_rc = Arc::new(RwLock::new(right.clone()));
    let mut out_rows: Vec<Value> = Vec::new();
    match pred {
        JoinPred::Keys(lk, rk) => {
            let lc = left.columns.iter().position(|c| &c.name == lk);
            let rc = right.columns.iter().position(|c| &c.name == rk);
            if let (Some(lci), Some(rci)) = (lc, rc) {
                let right_len = right.len();
                let left_len = left.len();
                let right_cols = right.columns.len();
                let left_cols = left.columns.len();
                let mut right_hash: HashMap<HashableValue, Vec<usize>> = HashMap::with_capacity(right_len);
                for ri in 0..right_len {
                    let key = HashableValue(right.rows[ri * right_cols + rci]);
                    right_hash.entry(key).or_default().push(ri);
                }
                for li in 0..left_len {
                    let left_key = HashableValue(left.rows[li * left_cols + lci]);
                    if let Some(right_indices) = right_hash.get(&left_key) {
                        for &ri in right_indices {
                            let mut row = Vec::with_capacity(out_cols.len());
                            let start_l = li * left_cols;
                            for v in &left.rows[start_l..start_l + left_cols] { unsafe { v.inc_ref(); } row.push(*v); }
                            for (r_col_idx, out_idx) in right_col_map.iter().enumerate() {
                                if let Some(_oi) = out_idx {
                                    let v = right.rows[ri * right_cols + r_col_idx];
                                    unsafe { v.inc_ref(); }
                                    row.push(v);
                                }
                            }
                            out_rows.extend(row);
                        }
                    }
                }
            }
        }
        JoinPred::Lambda(fid) => {
            let left_len = left.len();
            let right_len = right.len();
            let left_cols = left.columns.len();
            let right_cols = right.columns.len();
            for li in 0..left_len {
                for ri in 0..right_len {
                    let row_a = Value::from_row(Arc::new(RowObj { table: left_rc.clone(), row_idx: li as u32 }));
                    let row_b = Value::from_row(Arc::new(RowObj { table: right_rc.clone(), row_idx: ri as u32 }));
                    let m = matches!(executor.run_frame(executor.ctx.functions[*fid].clone(), &[row_a, row_b], vm_arc), Some(res) if res.is_bool() && res.as_bool());
                    unsafe { row_a.dec_ref(); row_b.dec_ref(); }
                    if m {
                        let mut row = Vec::with_capacity(out_cols.len());
                        let start_l = li * left_cols;
                        for v in &left.rows[start_l..start_l + left_cols] { unsafe { v.inc_ref(); } row.push(*v); }
                        for (rci, out_idx) in right_col_map.iter().enumerate() {
                            if let Some(_oi) = out_idx {
                                let v = right.rows[ri * right_cols + rci];
                                unsafe { v.inc_ref(); }
                                row.push(v);
                            }
                        }
                        out_rows.extend(row);
                    }
                }
            }
        }
        JoinPred::Closure(fid, captures) => {
            let left_len = left.len();
            let right_len = right.len();
            let left_cols = left.columns.len();
            let right_cols = right.columns.len();
            for li in 0..left_len {
                for ri in 0..right_len {
                    let row_a = Value::from_row(Arc::new(RowObj { table: left_rc.clone(), row_idx: li as u32 }));
                    let row_b = Value::from_row(Arc::new(RowObj { table: right_rc.clone(), row_idx: ri as u32 }));
                    let mut run_args = vec![row_a, row_b];
                    for v in captures { unsafe { v.inc_ref(); } run_args.push(*v); }
                    let m = matches!(executor.run_frame(executor.ctx.functions[*fid].clone(), &run_args, vm_arc), Some(res) if res.is_bool() && res.as_bool());
                    for v in run_args { unsafe { v.dec_ref(); } }
                    if m {
                        let mut row = Vec::with_capacity(out_cols.len());
                        let start_l = li * left_cols;
                        for v in &left.rows[start_l..start_l + left_cols] { unsafe { v.inc_ref(); } row.push(*v); }
                        for (rci, out_idx) in right_col_map.iter().enumerate() {
                            if let Some(_oi) = out_idx {
                                let v = right.rows[ri * right_cols + rci];
                                unsafe { v.inc_ref(); }
                                row.push(v);
                            }
                        }
                        out_rows.extend(row);
                    }
                }
            }
        }
    }
    TableObj { table_name: String::new(), columns: out_cols, rows: out_rows, sql_binding: None, sql_where: None, pending_op: None }
}


