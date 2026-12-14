use crate::vm::value::Value;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_random_choice(out: *mut Value, col_bits: u64, col_tag: u64) {
    let result = crate::runtime::builtin::random::choice(Value { bits: col_bits, tag: col_tag });
    let value = match result {
        Ok(value) => value,
        Err(message) => {
            crate::vm::core::executor::Executor::raise_runtime_error_active(message.into());
            Value::from_bool(false)
        }
    };
    unsafe { *out = value; }
}
