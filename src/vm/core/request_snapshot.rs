use std::collections::HashMap;
use std::sync::Arc;
use parking_lot::RwLock;
use crate::vm::object::{ArrayObj, BoolArrayObj, FiberObj, JsonObj, JsonVal, MapObj, RowObj, SetObj, TableObj};
use crate::vm::value::{Value, TAG_ARR, TAG_BOOL_ARR, TAG_FIB, TAG_JSON, TAG_MAP, TAG_ROW, TAG_SET, TAG_TBL};

#[derive(Default)]
struct SnapshotBuilder {
    values: HashMap<(u64, u64), Value>,
    json: HashMap<(u8, usize), JsonVal>,
    pending_values: Vec<(Value, Value)>,
    pending_json: Vec<(JsonVal, JsonVal)>,
}

pub(super) fn clone_globals(globals: &[Value]) -> Vec<Value> {
    let mut builder = SnapshotBuilder::default();
    let values = globals.iter().map(|value| builder.value(*value)).collect();
    builder.populate();
    values
}

impl SnapshotBuilder {
    fn value(&mut self, source: Value) -> Value {
        if !matches!(source.tag, TAG_ARR | TAG_BOOL_ARR | TAG_FIB | TAG_JSON | TAG_MAP | TAG_ROW | TAG_SET | TAG_TBL) {
            unsafe { source.inc_ref(); }
            return source;
        }
        if let Some(value) = self.values.get(&(source.tag, source.bits)) {
            unsafe { value.inc_ref(); }
            return *value;
        }
        let target = match source.tag {
            TAG_ARR => Value::from_array(Arc::new(RwLock::new(ArrayObj::new(Vec::new())))),
            TAG_BOOL_ARR => Value::from_bool_array(Arc::new(RwLock::new(BoolArrayObj::new(source.as_bool_array().read().data.clone())))),
            TAG_SET => Value::from_set(Arc::new(RwLock::new(SetObj::new(Default::default())))),
            TAG_MAP => Value::from_map(Arc::new(RwLock::new(MapObj::new(Vec::new())))),
            TAG_JSON => Value::from_json(Arc::new(JsonObj::new(self.json_value(&source.as_json().root)))),
            TAG_TBL => {
                let table = source.as_table();
                let table = table.read();
                Value::from_table(Arc::new(RwLock::new(TableObj {
                    table_name: table.table_name.clone(), columns: table.columns.clone(), rows: Vec::new(),
                    sql_binding: table.sql_binding.clone(), sql_where: table.sql_where.clone(), pending_op: table.pending_op,
                })))
            }
            TAG_FIB => {
                let fiber = source.as_fiber();
                let fiber = fiber.read();
                Value::from_fiber(Arc::new(RwLock::new(FiberObj {
                    func_id: fiber.func_id, ip: fiber.ip, locals: Vec::new(), status: fiber.status,
                    is_done: fiber.is_done, yielded_value: None, trace_revision: fiber.trace_revision,
                    saved_halt: fiber.saved_halt.clone(),
                })))
            }
            TAG_ROW => {
                let row = source.as_row();
                let table = Value { bits: Arc::as_ptr(&row.table) as u64, tag: TAG_TBL };
                let cloned_table = self.value(table);
                let target = Value::from_row(Arc::new(RowObj { table: cloned_table.as_table(), row_idx: row.row_idx }));
                unsafe { cloned_table.dec_ref(); }
                target
            }
            _ => {
                unsafe { source.inc_ref(); }
                return source;
            }
        };
        self.values.insert((source.tag, source.bits), target);
        if matches!(source.tag, TAG_ARR | TAG_SET | TAG_MAP | TAG_TBL | TAG_FIB) {
            self.pending_values.push((source, target));
        }
        target
    }

    fn json_value(&mut self, source: &JsonVal) -> JsonVal {
        let key = match source {
            JsonVal::Array(array) => (0, Arc::as_ptr(array) as usize),
            JsonVal::Object(object) => (1, Arc::as_ptr(object) as usize),
            _ => return source.clone(),
        };
        if let Some(target) = self.json.get(&key) { return target.clone(); }
        let target = match source {
            JsonVal::Array(_) => JsonVal::Array(Arc::new(RwLock::new(Vec::new()))),
            JsonVal::Object(_) => JsonVal::Object(Arc::new(RwLock::new(Vec::new()))),
            _ => unreachable!(),
        };
        self.json.insert(key, target.clone());
        self.pending_json.push((source.clone(), target.clone()));
        target
    }

    fn populate(&mut self) {
        while let Some((source, target)) = self.pending_values.pop() {
            match source.tag {
                TAG_ARR => {
                    let source = source.as_array();
                    let elements = source.read().elements.iter().map(|value| self.value(*value)).collect();
                    target.as_array().write().elements = elements;
                }
                TAG_SET => {
                    let source = source.as_set();
                    let elements = source.read().elements.iter().map(|value| self.value(*value)).collect();
                    target.as_set().write().elements = elements;
                }
                TAG_MAP => {
                    let source = source.as_map();
                    let elements = source.read().elements.iter().map(|(key, value)| (self.value(*key), self.value(*value))).collect();
                    target.as_map().write().elements = elements;
                }
                TAG_TBL => {
                    let source = source.as_table();
                    let rows = source.read().rows.iter().map(|value| self.value(*value)).collect();
                    target.as_table().write().rows = rows;
                }
                TAG_FIB => {
                    let source = source.as_fiber();
                    let source = source.read();
                    let locals = source.locals.iter().map(|value| self.value(*value)).collect();
                    let yielded = source.yielded_value.map(|value| self.value(value));
                    let target = target.as_fiber();
                    let mut target = target.write();
                    target.locals = locals;
                    target.yielded_value = yielded;
                }
                _ => unreachable!(),
            }
        }
        while let Some((source, target)) = self.pending_json.pop() {
            match (source, target) {
                (JsonVal::Array(source), JsonVal::Array(target)) => {
                    let elements = source.read().iter().map(|value| self.json_value(value)).collect();
                    *target.write() = elements;
                }
                (JsonVal::Object(source), JsonVal::Object(target)) => {
                    let fields = source.read().iter().map(|(key, value)| (Arc::clone(key), self.json_value(value))).collect();
                    *target.write() = fields;
                }
                _ => unreachable!(),
            }
        }
    }
}
