use std::sync::Arc;
use crate::vm::value::Value;
use crate::vm::object::StringObj;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_string_upper(out: *mut Value, bits: u64, _tag: u64) {
    let s_arc: Arc<StringObj> = crate::vm::value::heap_object::as_string(&Value { bits, tag: _tag });
    let s_str = String::from_utf8_lossy(&s_arc.data);
    let res_arc = Arc::new(StringObj::new(s_str.to_uppercase().into_bytes()));
    unsafe { *out = Value::from_string(res_arc); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_string_lower(out: *mut Value, bits: u64, _tag: u64) {
    let s_arc: Arc<StringObj> = crate::vm::value::heap_object::as_string(&Value { bits, tag: _tag });
    let s_str = String::from_utf8_lossy(&s_arc.data);
    let res_arc = Arc::new(StringObj::new(s_str.to_lowercase().into_bytes()));
    unsafe { *out = Value::from_string(res_arc); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_string_trim(out: *mut Value, bits: u64, _tag: u64) {
    let s_arc: Arc<StringObj> = crate::vm::value::heap_object::as_string(&Value { bits, tag: _tag });
    let s_str = String::from_utf8_lossy(&s_arc.data);
    let res_arc = Arc::new(StringObj::new(s_str.trim().to_string().into_bytes()));
    unsafe { *out = Value::from_string(res_arc); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_string_slice(out: *mut Value, bits: u64, _tag: u64, start: i64, end: i64) {
    let s_arc: Arc<StringObj> = crate::vm::value::heap_object::as_string(&Value { bits, tag: _tag });
    let s_str = String::from_utf8_lossy(&s_arc.data);
    let chars: Vec<char> = s_str.chars().collect();
    let len = chars.len() as i64;
    
    if start < 0 || end > len || start > end {
        crate::vm::core::executor::Executor::raise_runtime_error_active(
            format!("R303: String.slice out of bounds [{}, {}] for len {}", start, end, len),
        );
        unsafe { *out = Value::from_i64(0); }
        return;
    }
    
    let res_str: String = chars[start as usize..end as usize].iter().collect();
    let res_arc = Arc::new(StringObj::new(res_str.into_bytes()));
    unsafe { *out = Value::from_string(res_arc); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_string_replace(out: *mut Value, bits: u64, _tag: u64, f_bits: u64, f_tag: u64, t_bits: u64, t_tag: u64) {
    let s_arc: Arc<StringObj> = crate::vm::value::heap_object::as_string(&Value { bits, tag: _tag });
    let f_ext = crate::vm::value::heap_object::as_string(&Value { bits: f_bits, tag: f_tag });
    let t_ext = crate::vm::value::heap_object::as_string(&Value { bits: t_bits, tag: t_tag });
    
    let base = String::from_utf8_lossy(&s_arc.data);
    let from = String::from_utf8_lossy(&f_ext.data);
    let to   = String::from_utf8_lossy(&t_ext.data);

    if from.is_empty() {
        crate::vm::core::executor::Executor::raise_runtime_error_active("R307: .replace() called with empty 'from'".to_string());
        unsafe { *out = Value::from_i64(0); }
        return;
    }

    let res_arc = Arc::new(StringObj::new(base.replace(from.as_ref(), to.as_ref()).into_bytes()));
    unsafe { *out = Value::from_string(res_arc); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_string_index_of(bits: u64, _tag: u64, f_bits: u64, f_tag: u64) -> i64 {
    string_search(Value { bits, tag: _tag }, Value { bits: f_bits, tag: f_tag }, false)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_string_last_index_of(bits: u64, _tag: u64, f_bits: u64, f_tag: u64) -> i64 {
    string_search(Value { bits, tag: _tag }, Value { bits: f_bits, tag: f_tag }, true)
}

fn string_search(receiver: Value, needle: Value, reverse: bool) -> i64 {
    if !receiver.is_string() || !needle.is_string() {
        return -1;
    }
    crate::runtime::builtin::string::search::search_index(&receiver.as_string(), &needle.as_string(), reverse)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_string_to_int(bits: u64, _tag: u64, exec_ptr: *mut crate::vm::core::executor::Executor) -> i64 {
    let s_arc: Arc<StringObj> = crate::vm::value::heap_object::as_string(&Value { bits, tag: _tag });
    let s_str = String::from_utf8_lossy(&s_arc.data);
    match s_str.trim().parse::<i64>() {
        Ok(v) => v,
        Err(_) => {
            if !exec_ptr.is_null() {
                let exec = unsafe { &mut *exec_ptr };
                exec.raise_runtime_error(format!("halt.error: Cannot convert \"{}\" to Integer", s_str), 0);
            }
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_string_to_float(bits: u64, _tag: u64, exec_ptr: *mut crate::vm::core::executor::Executor) -> f64 {
    let s_arc: Arc<StringObj> = crate::vm::value::heap_object::as_string(&Value { bits, tag: _tag });
    let s_str = String::from_utf8_lossy(&s_arc.data);
    match s_str.trim().parse::<f64>() {
        Ok(v) => v,
        Err(_) => {
            if !exec_ptr.is_null() {
                let exec = unsafe { &mut *exec_ptr };
                exec.raise_runtime_error(format!("halt.error: Cannot convert \"{}\" to Float", s_str), 0);
            }
            0.0
        }
    }
}



#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_string_starts_with(
    str_bits: u64,
    str_tag: u64,
    pattern_bits: u64,
    pattern_tag: u64,
) -> i8 {
    let s_val = Value { bits: str_bits, tag: str_tag };
    let p_val = Value { bits: pattern_bits, tag: pattern_tag };
    if !s_val.is_string() || !p_val.is_string() { return 0; }

    let s_bytes = s_val.as_string();
    let p_bytes = p_val.as_string();
    if s_bytes.data.starts_with(&p_bytes.data) { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_string_ends_with(
    str_bits: u64,
    str_tag: u64,
    pattern_bits: u64,
    pattern_tag: u64,
) -> i8 {
    let s_val = Value { bits: str_bits, tag: str_tag };
    let p_val = Value { bits: pattern_bits, tag: pattern_tag };
    if !s_val.is_string() || !p_val.is_string() { return 0; }

    let s_bytes = s_val.as_string();
    let p_bytes = p_val.as_string();
    if s_bytes.data.ends_with(&p_bytes.data) { 1 } else { 0 }
}
