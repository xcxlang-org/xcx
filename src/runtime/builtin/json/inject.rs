use crate::vm::core::vm::OpResult;
use crate::vm::value::Value;

pub fn json_inject_table_impl(executor: &mut crate::vm::core::executor::Executor, table_val: Value, json_val: Value, mapping_val: Value) -> OpResult {
    let res = executor.native_inject_table(&table_val, json_val, &mapping_val);
    unsafe {
        table_val.dec_ref();
        mapping_val.dec_ref();
    }
    res
}

