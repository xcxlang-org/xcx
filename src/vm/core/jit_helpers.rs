use crate::vm::value::{Value, comparison};
use crate::vm::VM;
use crate::vm::core::executor::Executor;
use crate::vm::OpResult;
use std::sync::Arc;
use std::sync::atomic::Ordering;

pub use crate::runtime::ffi_helpers::{
    array_ffi::*, set_ffi::*, random_ffi::*, math_ffi::*, method_ffi::*, fiber_ffi::*
};

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_inc_ref(bits: u64, tag: u64) {
    let v = Value { bits, tag };
    unsafe { v.inc_ref(); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_dec_ref(bits: u64, tag: u64) {
    let v = Value { bits, tag };
    unsafe { v.dec_ref(); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_str_append_var(
    vm_ptr: *mut VM,
    var_idx: u32,
    src_bits: u64,
    src_tag: u64,
) {
    let vm = unsafe { &*vm_ptr };
    let rhs_val = Value { bits: src_bits, tag: src_tag };
    let rhs_bytes = if rhs_val.tag == crate::vm::value::nan_boxing::TAG_STR {
        let arc = crate::vm::value::heap_object::as_string(&rhs_val);
        arc.data.clone()
    } else {
        rhs_val.to_string().into_bytes()
    };

    let raw = vm.get_global(var_idx as usize);
    if raw.tag == crate::vm::value::nan_boxing::TAG_STR {
        let ptr = raw.bits as *const crate::vm::object::StringObj;
        let arc = unsafe { Arc::from_raw(ptr) };

        // Sole-owner threshold 1 (Arc::from_raw transfers the slot's own reference).
        let sc = Arc::strong_count(&arc);
        let wc = Arc::weak_count(&arc);
        if sc == 1 && wc == 0 {
            let obj_ptr = ptr as *mut crate::vm::object::StringObj;
            unsafe {
                (*obj_ptr).hash = None;
                (*obj_ptr).data.reserve(rhs_bytes.len());
                (*obj_ptr).data.extend_from_slice(&rhs_bytes);
            }
            let bits = Arc::into_raw(arc) as u64;
            let new_val = Value { bits, tag: crate::vm::value::nan_boxing::TAG_STR };
            vm.set_global(var_idx as usize, new_val);
        } else {
            let mut combined = Vec::with_capacity(arc.data.len() + rhs_bytes.len());
            combined.extend_from_slice(&arc.data);
            combined.extend_from_slice(&rhs_bytes);
            std::mem::forget(arc);
            let new_arc = Arc::new(crate::vm::object::StringObj::new(combined));
            let new_val = crate::vm::value::heap_object::from_string(new_arc);
            vm.set_global(var_idx as usize, new_val);

            unsafe { new_val.dec_ref(); }
        }
    } else {
        let s1 = raw.to_string();
        let suffix = String::from_utf8_lossy(&rhs_bytes).into_owned();
        let combined = s1 + &suffix;
        let new_val = Value::from_string(Arc::new(crate::vm::object::StringObj::new(combined.into_bytes())));
        vm.set_global(var_idx as usize, new_val);
        unsafe { new_val.dec_ref(); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_str_append_local(
    locals_ptr: *mut Value,
    local_idx: u32,
    src_bits: u64,
    src_tag: u64,
) {
    let locals = unsafe { std::slice::from_raw_parts_mut(locals_ptr, (local_idx + 1) as usize) };
    let rhs_val = Value { bits: src_bits, tag: src_tag };
    let rhs_bytes = if rhs_val.tag == crate::vm::value::nan_boxing::TAG_STR {
        let arc = crate::vm::value::heap_object::as_string(&rhs_val);
        arc.data.clone()
    } else {
        rhs_val.to_string().into_bytes()
    };

    let raw = locals[local_idx as usize];

    if raw.tag == crate::vm::value::nan_boxing::TAG_STR {
        let ptr = raw.bits as *const crate::vm::object::StringObj;
        let arc = unsafe { Arc::from_raw(ptr) };

        let sc = Arc::strong_count(&arc);
        let wc = Arc::weak_count(&arc);
        if sc <= 1 && wc == 0 {
            let obj_ptr = ptr as *mut crate::vm::object::StringObj;
            unsafe {
                (*obj_ptr).hash = None;
                (*obj_ptr).data.extend_from_slice(&rhs_bytes);
            }
            let bits = Arc::into_raw(arc) as u64;
            let new_val = Value { bits, tag: crate::vm::value::nan_boxing::TAG_STR };
            locals[local_idx as usize] = new_val;
        } else {
            let mut combined = Vec::with_capacity(arc.data.len() + rhs_bytes.len());
            combined.extend_from_slice(&arc.data);
            combined.extend_from_slice(&rhs_bytes);
            std::mem::forget(arc);
            let new_arc = Arc::new(crate::vm::object::StringObj::new(combined));
            let new_val = crate::vm::value::heap_object::from_string(new_arc);
            unsafe { new_val.replace_at(&mut locals[local_idx as usize]); }
        }
    } else {
        let s1 = raw.to_string();
        let suffix = String::from_utf8_lossy(&rhs_bytes).into_owned();
        let combined = s1 + &suffix;
        let new_val = Value::from_string(Arc::new(crate::vm::object::StringObj::new(combined.into_bytes())));
        unsafe { new_val.replace_at(&mut locals[local_idx as usize]); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_check_recursion(exec_ptr: *mut Executor) -> u32 {
    let executor = unsafe { &mut *exec_ptr };
    if executor.call_depth >= crate::vm::core::executor::RECURSION_LIMIT {
        executor.raise_runtime_error(
            format!("ERROR halt: Recursion limit exceeded ({} frames)", crate::vm::core::executor::RECURSION_LIMIT),
            0,
        );
        return 1;
    }
    executor.call_depth += 1;
    return 0;
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_dec_recursion(exec_ptr: *mut Executor) {
    let executor = unsafe { &mut *exec_ptr };
    executor.call_depth -= 1;
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_interpret_call(
    out: *mut Value,
    locals: *mut Value,
    func_idx: u64,
    exec_ptr: *mut Executor,
) -> u32 {
    let executor = unsafe { &mut *exec_ptr };
    let chunk = executor.ctx.functions[func_idx as usize].clone();
    let value = match executor.interpret_prepared_call(&chunk, locals) {
        OpResult::Halt => return 1,
        OpResult::Return(Some(value)) => value,
        _ => {
            let default = chunk.ret_default.unwrap_or_else(|| Value::from_bool(false));
            unsafe { default.inc_ref(); }
            default
        }
    };
    unsafe { *out = value; }
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_call_recursive(
    out: *mut Value,
    func_idx: u64,
    args_ptr: *const Value,
    arg_count: u8,
    exec_ptr: *mut Executor,
) -> u32 {
    let executor = unsafe { &mut *exec_ptr };

    let (chunk_max_locals, jit_ptr, uses_heap) = {
        let f = &executor.ctx.functions[func_idx as usize];
        let mut jp = f.jit_ptr.load(Ordering::Acquire);

        if !executor.vm.disable_jit.load(Ordering::Acquire) && jp.is_null() {
            let count = f.call_count.fetch_add(1, Ordering::Relaxed) + 1;
            if count >= 5 {
                let mut jit = executor.vm.jit.lock();
                let func_id_idx = f.id;
                let name = f.name.clone();
                match jit.compile_method(func_id_idx, func_idx as u32, f, &executor.ctx.constants, &executor.ctx.functions, &name) {
                    Ok(ptr) => {
                        jp = ptr as *mut std::ffi::c_void;
                        f.jit_ptr.store(jp, Ordering::Release);
                    },
                    Err(e) => {
                        eprintln!("[XCX] JIT disabled: code finalization failed for `{name}`: {e}. Falling back to the interpreter.");
                        executor.vm.disable_jit.store(true, Ordering::Release);
                    }
                }
            }
        }
        (f.max_locals, jp, f.uses_heap.load(Ordering::Acquire))
    };

    let old_stack_ptr = executor.stack_ptr;
    let locals_start = executor.stack_ptr;
    executor.stack_ptr += chunk_max_locals;

    if executor.call_depth >= crate::vm::core::executor::RECURSION_LIMIT {
        executor.raise_runtime_error(
            format!("ERROR halt: Recursion limit exceeded ({} frames)", crate::vm::core::executor::RECURSION_LIMIT),
            0,
        );
        executor.stack_ptr = old_stack_ptr;
        return 1;
    }
    executor.call_depth += 1;

    let f_chunk = executor.ctx.functions[func_idx as usize].clone();
    let old_spans = executor.current_spans.replace(f_chunk.spans.clone());
    let old_bytecode_ptr = std::mem::replace(
        &mut executor.current_bytecode_ptr,
        f_chunk.bytecode.as_ptr() as usize,
    );

    if !jit_ptr.is_null() {
        let locals_ptr = unsafe { executor.stack.as_mut_ptr().add(locals_start) };
        if uses_heap {
            let f = &executor.ctx.functions[func_idx as usize];
            for &i in f.used_locals.iter() {
                if (i as usize) < chunk_max_locals {
                    unsafe { *locals_ptr.add(i as usize) = Value::from_bool(false); }
                }
            }
        }
        if !uses_heap {
            if arg_count > 0 {
                unsafe { std::ptr::copy_nonoverlapping(args_ptr as *const Value, locals_ptr, arg_count as usize); }
            }
        } else {
            for i in 0..arg_count as usize {
                let arg = unsafe { *(args_ptr as *const Value).add(i) };
                if arg.is_ptr() { unsafe { arg.inc_ref(); } }
                unsafe { *locals_ptr.add(i) = arg; }
            }
        }

        let globals_ptr = executor.globals_raw;
        let consts_ptr = executor.ctx.constants.as_ptr() as *const Value;
        let vm_ptr = Arc::as_ptr(&executor.vm) as *mut VM;
        let shutdown_ptr = &crate::vm::core::executor::SHUTDOWN as *const std::sync::atomic::AtomicBool as *const bool;

        let mut out_val = Value { bits: 0, tag: 0 };
        let tmp_out = &mut out_val as *mut Value;

        let jit_fn: crate::jit::abi::JITFunction = unsafe { std::mem::transmute(jit_ptr) };
        let status = unsafe { jit_fn(tmp_out, locals_ptr, globals_ptr, consts_ptr, vm_ptr, executor, shutdown_ptr) };

        if status == 0 {
            unsafe { *out = out_val; }
        }

        executor.stack_ptr = old_stack_ptr;
        executor.call_depth -= 1;
        executor.current_spans = old_spans;
        executor.current_bytecode_ptr = old_bytecode_ptr;
        return status as u32;
    }

    let args = if args_ptr.is_null() {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(args_ptr as *const Value, arg_count as usize) }
    };

    let vm_arc = executor.vm.clone();
    let ores: OpResult = {
        let (f_max_locals, f_bytecode, f_used_locals, f_halt_pads) = {
            let f = &executor.ctx.functions[func_idx as usize];
            (f.max_locals, f.bytecode.clone(), f.used_locals.clone(), f.halt_pads.clone())
        };

        let l_ptr = executor.stack.as_mut_ptr();
        let locals = unsafe { std::slice::from_raw_parts_mut(l_ptr.add(locals_start), f_max_locals) };

        for &i in f_used_locals.iter() {
            if (i as usize) < f_max_locals {
                locals[i as usize] = Value::from_bool(false);
            }
        }

        for (i, arg) in args.iter().enumerate() {
            if i < f_max_locals {
                let v = *arg;
                if v.is_ptr() { unsafe { v.inc_ref(); } }
                locals[i] = v;
            }
        }


        executor.jit_span_info = 0;

        let res = executor.execute_bytecode_inner(&f_bytecode, &mut 0, locals, &vm_arc, f_halt_pads);

        if let OpResult::Return(Some(v)) = &res {
            if v.is_ptr() { unsafe { v.inc_ref(); } }
        }

        for v in locals { unsafe { v.dec_ref(); } }
        res
    };

    executor.stack_ptr = old_stack_ptr;
    executor.call_depth -= 1;
    executor.current_spans = old_spans;
    executor.current_bytecode_ptr = old_bytecode_ptr;

    match ores {
        OpResult::Return(Some(v)) => {
            unsafe { *out = v; }
            0
        }
        OpResult::Halt => 1,
        _ => {
            unsafe { *out = Value::from_i64(0); }
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_has(col_bits: u64, col_tag: u64, item_bits: u64, item_tag: u64) -> bool {
    Value { bits: col_bits, tag: col_tag }.has(Value { bits: item_bits, tag: item_tag })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_int_concat(out: *mut Value, a: i64, b: i64) {

    let combined = format!("{}{}", a, b).parse::<i64>().unwrap_or(0);
    unsafe { *out = Value::from_i64(combined); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_add(out: *mut Value, a_bits: u64, a_tag: u64, b_bits: u64, b_tag: u64) {
    let a = Value { bits: a_bits, tag: a_tag };
    let b = Value { bits: b_bits, tag: b_tag };
    let res = a.add(b);
    unsafe { *out = res; }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_add_consume(out: *mut Value, a_bits: u64, a_tag: u64, b_bits: u64, b_tag: u64, old_bits: u64, old_tag: u64) {
    let a = Value { bits: a_bits, tag: a_tag };
    let b = Value { bits: b_bits, tag: b_tag };
    let res = a.add(b);
    let old = Value { bits: old_bits, tag: old_tag };
    if old.is_ptr() {
        unsafe { old.dec_ref(); }
    }
    unsafe { *out = res; }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_sub(out: *mut Value, a_bits: u64, a_tag: u64, b_bits: u64, b_tag: u64) {
    unsafe { *out = Value { bits: a_bits, tag: a_tag }.sub(Value { bits: b_bits, tag: b_tag }); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_mul(out: *mut Value, a_bits: u64, a_tag: u64, b_bits: u64, b_tag: u64) {
    unsafe { *out = Value { bits: a_bits, tag: a_tag }.mul(Value { bits: b_bits, tag: b_tag }); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_div(out: *mut Value, a_bits: u64, a_tag: u64, b_bits: u64, b_tag: u64, exec_ptr: *mut Executor) {
    match (Value { bits: a_bits, tag: a_tag }).div(Value { bits: b_bits, tag: b_tag }) {
        Ok(res) => unsafe { *out = res; },
        Err(_) => {
            if !exec_ptr.is_null() {
                let exec = unsafe { &mut *exec_ptr };
                exec.raise_runtime_error("ERROR halt: division by zero".to_string(), 0);
            }
            unsafe { *out = Value::from_i64(0); }
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_abort_div(exec_ptr: *mut Executor) {
    if !exec_ptr.is_null() {
        let exec = unsafe { &mut *exec_ptr };
        exec.raise_runtime_error("ERROR halt: division by zero".to_string(), 0);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_mod(out: *mut Value, a_bits: u64, a_tag: u64, b_bits: u64, b_tag: u64, exec_ptr: *mut Executor) {
    match (Value { bits: a_bits, tag: a_tag }).rem(Value { bits: b_bits, tag: b_tag }) {
        Ok(res) => unsafe { *out = res; },
        Err(_) => {
            if !exec_ptr.is_null() {
                let exec = unsafe { &mut *exec_ptr };
                exec.raise_runtime_error("ERROR halt: modulo by zero".to_string(), 0);
            }
            unsafe { *out = Value::from_i64(0); }
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_neg(out: *mut Value, a_bits: u64, a_tag: u64) {
    unsafe { *out = Value { bits: a_bits, tag: a_tag }.neg(); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_eq(out: *mut Value, a_bits: u64, a_tag: u64, b_bits: u64, b_tag: u64) {
    let cmp = comparison::equal(Value { bits: a_bits, tag: a_tag }, Value { bits: b_bits, tag: b_tag });
    unsafe { *out = Value::from_bool(cmp); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_ne(out: *mut Value, a_bits: u64, a_tag: u64, b_bits: u64, b_tag: u64) {
    let cmp = !comparison::equal(Value { bits: a_bits, tag: a_tag }, Value { bits: b_bits, tag: b_tag });
    unsafe { *out = Value::from_bool(cmp); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_gt(out: *mut Value, a_bits: u64, a_tag: u64, b_bits: u64, b_tag: u64) {
    let left = Value { bits: a_bits, tag: a_tag };
    let right = Value { bits: b_bits, tag: b_tag };
    let cmp = comparison::partial_cmp(left, right) == Some(std::cmp::Ordering::Greater);
    unsafe { *out = Value::from_bool(cmp); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_lt(out: *mut Value, a_bits: u64, a_tag: u64, b_bits: u64, b_tag: u64) {
    let left = Value { bits: a_bits, tag: a_tag };
    let right = Value { bits: b_bits, tag: b_tag };
    let cmp = comparison::partial_cmp(left, right) == Some(std::cmp::Ordering::Less);
    unsafe { *out = Value::from_bool(cmp); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_ge(out: *mut Value, a_bits: u64, a_tag: u64, b_bits: u64, b_tag: u64) {
    let left = Value { bits: a_bits, tag: a_tag };
    let right = Value { bits: b_bits, tag: b_tag };
    let cmp = matches!(comparison::partial_cmp(left, right), Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal));
    unsafe { *out = Value::from_bool(cmp); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_le(out: *mut Value, a_bits: u64, a_tag: u64, b_bits: u64, b_tag: u64) {
    let left = Value { bits: a_bits, tag: a_tag };
    let right = Value { bits: b_bits, tag: b_tag };
    let cmp = matches!(comparison::partial_cmp(left, right), Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal));
    unsafe { *out = Value::from_bool(cmp); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_cast_string(out: *mut Value, val_bits: u64, val_tag: u64) {
    let v = Value { bits: val_bits, tag: val_tag };
    if v.is_string() {
        unsafe {
            v.inc_ref();
            *out = v;
        }
    } else {
        let s = v.as_string_lossy();
        unsafe { *out = Value::from_string(std::sync::Arc::new(crate::vm::object::StringObj::new(s.into_bytes()))); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_cast_int(out: *mut Value, val_bits: u64, val_tag: u64) {
    let v = Value { bits: val_bits, tag: val_tag };
    unsafe { *out = Value::from_i64(v.cast_int()); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_cast_float(out: *mut Value, val_bits: u64, val_tag: u64) {
    let v = Value { bits: val_bits, tag: val_tag };
    unsafe { *out = Value::from_f64(v.cast_float()); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_cast_bool(out: *mut Value, val_bits: u64, val_tag: u64) {
    let v = Value { bits: val_bits, tag: val_tag };
    unsafe { *out = Value::from_bool(!v.is_bool_false()); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_row_get(out: *mut Value, row_bits: u64, row_tag: u64, col_idx: u32) {
    let v = Value { bits: row_bits, tag: row_tag };
    if !v.is_row() { unsafe { *out = Value::from_i64(0); return; } }
    let row = v.as_row();
    let table = row.table.read();
    if (col_idx as usize) < table.columns.len() {
        let idx = row.row_idx as usize * table.columns.len() + col_idx as usize;
        let val = table.rows[idx];
        unsafe { val.inc_ref(); }
        unsafe { *out = val; }
    } else {
        unsafe { *out = Value::from_i64(0); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_table_size(table_bits: u64, table_tag: u64) -> i64 {
    let v = Value { bits: table_bits, tag: table_tag };
    if !v.is_table() { return 0; }
    v.as_table().read().len() as i64
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_table_get_row(out: *mut Value, table_bits: u64, table_tag: u64, row_idx: i64) {
    let v = Value { bits: table_bits, tag: table_tag };
    if !v.is_table() { unsafe { *out = Value::from_i64(0); return; } }
    let t_rc = v.as_table();

    let len = t_rc.read().len();
    if row_idx < 0 || row_idx >= len as i64 {
        crate::vm::core::executor::Executor::raise_runtime_error_active(format!("R303: Table index out of bounds: {} (Table length: {})", row_idx, len));
        return;
    }
    unsafe { *out = Value::from_row(std::sync::Arc::new(crate::vm::object::RowObj {
        table: t_rc.clone(),
        row_idx: row_idx as u32,
    })); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_table_push_row(table_bits: u64, table_tag: u64, row_bits: u64, row_tag: u64) {
    let t_val = Value { bits: table_bits, tag: table_tag };
    let r_val = Value { bits: row_bits, tag: row_tag };
    if !t_val.is_table() || !r_val.is_row() { return; }
    
    let t_rc = t_val.as_table();
    let r_obj = r_val.as_row();
    
    let mut table = t_rc.write();
    let r_table = r_obj.table.read();
    let cols_len = r_table.columns.len();
    let start_idx = r_obj.row_idx as usize * cols_len;
    let row_data = &r_table.rows[start_idx..start_idx + cols_len];
    
    let mut row_copy = Vec::with_capacity(row_data.len());
    for v in row_data {
        unsafe { v.inc_ref(); }
        row_copy.push(*v);
    }
    table.rows.extend(row_copy);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_json_bind(out: *mut Value, json_bits: u64, json_tag: u64, path_bits: u64, path_tag: u64) {
    let json = Value { bits: json_bits, tag: json_tag };
    let path_val = Value { bits: path_bits, tag: path_tag };
    if !path_val.is_string() { unsafe { *out = Value::from_i64(0); return; } }
    let path = path_val.as_string_lossy();
    if let Some(val) = crate::runtime::builtin::json::access::get_path_value_xcx(json, &path) {
        unsafe { *out = val; }
    } else {
        Executor::raise_runtime_error_active(format!("R404: JSON path '{}' not found for .bind()", path));
        unsafe { *out = Value::from_i64(0); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_json_bind_const(out: *mut Value, json_bits: u64, json_tag: u64, path_ptr: *const u8, path_len: u64) {
    let json = Value { bits: json_bits, tag: json_tag };
    let path_bytes = unsafe { std::slice::from_raw_parts(path_ptr, path_len as usize) };
    let path = String::from_utf8_lossy(path_bytes);
    if let Some(val) = crate::runtime::builtin::json::access::get_path_value_xcx(json, &path) {
        unsafe { *out = val; }
    } else {
        Executor::raise_runtime_error_active(format!("R404: JSON path '{}' not found for .bind()", path));
        unsafe { *out = Value::from_i64(0); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_get_member(out: *mut Value, obj_bits: u64, obj_tag: u64, name_ptr: *const u8, name_len: u64) {
    let obj = Value { bits: obj_bits, tag: obj_tag };
    let name_bytes = unsafe { std::slice::from_raw_parts(name_ptr, name_len as usize) };
    let name = String::from_utf8_lossy(name_bytes);
    match crate::vm::core::runtime_ops::RuntimeOps::get_member(obj, &name) {
        Ok(res) => unsafe { *out = res; },

        Err(()) => {
            crate::vm::core::executor::Executor::raise_runtime_error_active(
                format!("R308: '.{}' does not exist on a json scalar value", name),
            );
            unsafe { *out = Value::from_i64(0); }
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_set_fiber_state(exec_ptr: *mut Executor, next_ip: u64, is_yield: u32) {
    let ex = unsafe { &mut *exec_ptr };
    ex.fiber_next_ip = next_ip as usize;
    ex.fiber_yielded = is_yield != 0;
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_wait(ms: u64) {
    crate::runtime::builtin::io::flush_buffered();
    std::thread::sleep(std::time::Duration::from_millis(ms));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_dec_ref_range(ptr: *mut Value, count: u32) {
    let slice = unsafe { std::slice::from_raw_parts(ptr, count as usize) };
    for v in slice {
        unsafe { v.dec_ref(); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_string_length(bits: u64, tag: u64) -> i64 {
    let v = Value { bits, tag: tag };
    if v.is_string() {
        v.as_string().data.len() as i64
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_json_parse(out: *mut Value, bits: u64, tag: u64) {
    let v = Value { bits, tag };
    if v.is_json() {
        unsafe { v.inc_ref(); }
        unsafe { *out = v; }
        return;
    }
    if !v.is_string() { unsafe { *out = Value::from_i64(0); return; } }

    let string_ptr = v.unpack_ptr::<crate::vm::object::StringObj>();
    let bytes = unsafe { &(*string_ptr).data };
    match std::str::from_utf8(bytes) {
        Ok(s) => unsafe { *out = crate::runtime::builtin::json::parse::handle_json_parse(s); },
        Err(_) => {
            let lossy = String::from_utf8_lossy(bytes).into_owned();
            unsafe { *out = crate::runtime::builtin::json::parse::handle_json_parse(&lossy); }
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_date_now(out: *mut Value) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    unsafe { *out = Value::from_date(now); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_date_from_string(
    out: *mut Value,
    s_bits: u64,
    s_tag: u64,
    f_bits: u64,
    f_tag: u64,
    has_fmt: bool,
) {
    let s = Value { bits: s_bits, tag: s_tag };
    let f = Value { bits: f_bits, tag: f_tag };
    let text = s.to_string();
    let fmt = if has_fmt { Some(f.to_string()) } else { None };
    let ts = match crate::runtime::builtin::date::ops::date_string_to_millis(&text, fmt.as_deref()) {
        Some(ts) => ts,
        None => {
            Executor::raise_runtime_error_active(format!("R411: cannot parse date string '{}' against the expected format", text));
            0
        }
    };
    unsafe { *out = Value::from_date(ts); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_perf_ms(out: *mut Value, vm_ptr: *mut VM) {
    let vm = unsafe { &*vm_ptr };
    let elapsed = vm.start_instant.elapsed().as_millis() as i64;
    unsafe { *out = Value::from_i64(elapsed); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_perf_us(out: *mut Value, vm_ptr: *mut VM) {
    let vm = unsafe { &*vm_ptr };
    let elapsed = vm.start_instant.elapsed().as_micros() as i64;
    unsafe { *out = Value::from_i64(elapsed); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_perf_ns(out: *mut Value, vm_ptr: *mut VM) {
    let vm = unsafe { &*vm_ptr };
    let elapsed = vm.start_instant.elapsed().as_nanos() as i64;
    unsafe { *out = Value::from_i64(elapsed); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_print(bits: u64, tag: u64) {
    let v = Value { bits, tag: tag };

    crate::runtime::builtin::io::write_line_buffered(&v.to_string());
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_halt_alert(bits: u64, tag: u64) {
    let v = Value { bits: bits, tag: tag };
    crate::runtime::builtin::io::eprint_buffered(&format!("XCX Alert: {}", v.to_string()));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_halt_error(exec_ptr: *mut Executor, bits: u64, tag: u64) {
    let v = Value { bits, tag: tag };
    let msg = v.to_string();
    crate::runtime::builtin::io::eprint_buffered(&format!("XCX Error: {}", msg));
    if !exec_ptr.is_null() {
        let exec = unsafe { &mut *exec_ptr };
        exec.halt_state = Some((crate::vm::opcode::chunk::HALT_LEVEL_ERROR, msg));
        exec.halt_pending = crate::vm::opcode::chunk::HALT_LEVEL_ERROR as i64;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_halt_fatal_store(exec_ptr: *mut Executor, bits: u64, tag: u64, code: i64) {
    let v = Value { bits, tag: tag };
    if !exec_ptr.is_null() {
        unsafe { (*exec_ptr).raise_fatal_silent(v.to_string(), code); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_halt_recover(exec_ptr: *mut Executor) {
    if !exec_ptr.is_null() {
        let exec = unsafe { &mut *exec_ptr };
        exec.halt_state = None;
        exec.halt_pending = -1;
        exec.halt_exit_code = 1;
        if exec.halt_tallied {
            exec.vm.error_count.fetch_sub(1, Ordering::SeqCst);
            exec.halt_tallied = false;
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_load_halt_payload(exec_ptr: *mut Executor, out: *mut Value) {
    let payload = unsafe { &mut *exec_ptr }
        .halt_state
        .as_ref()
        .map(|(_, msg)| Value::from_string(std::sync::Arc::new(crate::vm::object::StringObj::new(msg.clone().into_bytes()))))
        .unwrap_or_else(|| Value::from_bool(false));
    unsafe { *out = payload; }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_halt_terminate(exec_ptr: *mut Executor) {
    if !exec_ptr.is_null() {
        let exec = unsafe { &mut *exec_ptr };
        if let Some((_, msg)) = exec.halt_state.as_ref() {
            if !msg.is_empty() {
                eprintln!("XCX Fatal: {}", msg);
            }
        }
        if crate::vm::core::vm::request_scope_active() {
            crate::vm::core::vm::note_request_fatal();
            exec.halt_state = None;
            exec.halt_pending = -1;
            exec.halt_exit_code = 1;
            return;
        }
        std::process::exit(exec.halt_exit_code as i32);
    }
    std::process::exit(1);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_typeof(out: *mut Value, bits: u64, tag: u64) {
    let v = Value { bits, tag: tag };
    let type_name = v.type_name();
    unsafe { *out = Value::from_string(std::sync::Arc::new(crate::vm::object::StringObj::new(type_name.as_bytes().to_vec()))); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_store_read(out: *mut Value, bits: u64, tag: u64) {
    let path = Value { bits, tag };
    let contents = crate::runtime::builtin::store::read_write::read_file(path, 0);
    unsafe { *out = contents.unwrap_or_else(|| Value::from_bool(false)); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_store_write(out: *mut Value, k_bits: u64, k_tag: u64, v_bits: u64, v_tag: u64) {
    let path = Value { bits: k_bits, tag: k_tag };
    let contents = Value { bits: v_bits, tag: v_tag };
    let written = crate::runtime::builtin::store::read_write::write_file(path, contents, 0);
    unsafe { *out = Value::from_bool(written.unwrap_or(false)); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_store_append(out: *mut Value, k_bits: u64, k_tag: u64, v_bits: u64, v_tag: u64) {
    let key = Value { bits: k_bits, tag: k_tag };
    let val = Value { bits: v_bits, tag: v_tag };
    let path = key.to_string();
    if !crate::runtime::builtin::store::fs_ops::validate_path_safety(&path, 0) {
        unsafe { *out = Value::from_bool(false); }
        return;
    }
    use std::io::Write as _;
    let content = val.as_string();
    let ok = if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(path) {
        f.write_all(&content.data).is_ok()
    } else { false };
    unsafe { *out = Value::from_bool(ok); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_store_exists(out: *mut Value, bits: u64, tag: u64) {
    let key = Value { bits, tag: tag };
    let path = key.to_string();
    if !crate::runtime::builtin::store::fs_ops::validate_path_safety(&path, 0) {
        unsafe { *out = Value::from_bool(false); }
        return;
    }
    let res = std::path::Path::new(&path).exists();
    unsafe { *out = Value::from_bool(res); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_store_delete(out: *mut Value, bits: u64, tag: u64) {
    let key = Value { bits, tag: tag };
    let path = key.to_string();
    if !crate::runtime::builtin::store::fs_ops::validate_path_safety(&path, 0) {
        unsafe { *out = Value::from_bool(false); }
        return;
    }
    let path_obj = std::path::Path::new(&path);
    let res = if path_obj.is_dir() {
        std::fs::remove_dir_all(path_obj).is_ok()
    } else {
        std::fs::remove_file(path_obj).is_ok()
    };
    unsafe { *out = Value::from_bool(res); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_set_member(obj_bits: u64, obj_tag: u64, name_ptr: *const u8, name_len: u64, val_bits: u64, val_tag: u64) {
    let obj = Value { bits: obj_bits, tag: obj_tag };
    let val = Value { bits: val_bits, tag: val_tag };
    let name_bytes = unsafe { std::slice::from_raw_parts(name_ptr, name_len as usize) };
    let name = String::from_utf8_lossy(name_bytes);
    crate::vm::core::runtime_ops::RuntimeOps::set_member(obj, &name, val);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_str_append_member(obj_bits: u64, obj_tag: u64, name_ptr: *const u8, name_len: u64, val_bits: u64, val_tag: u64) {
    let obj = Value { bits: obj_bits, tag: obj_tag };
    let val = Value { bits: val_bits, tag: val_tag };
    let name_bytes = unsafe { std::slice::from_raw_parts(name_ptr, name_len as usize) };
    let name = String::from_utf8_lossy(name_bytes);
    crate::vm::core::runtime_ops::RuntimeOps::str_append_member(obj, &name, val);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_str_append_element(
    arr_bits: u64,
    arr_tag: u64,
    idx: i64,
    val_bits: u64,
    val_tag: u64,
) -> u32 {
    let arr = Value { bits: arr_bits, tag: arr_tag };
    let val = Value { bits: val_bits, tag: val_tag };
    crate::vm::core::runtime_ops::RuntimeOps::str_append_element(arr, idx as usize, val);
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_env_get(out: *mut Value, bits: u64, tag: u64) {
    let key = Value { bits, tag: tag };
    let key_s = key.to_string();
    match std::env::var(&key_s) {
        Ok(val) => unsafe {
            *out = Value::from_string(std::sync::Arc::new(crate::vm::object::StringObj::new(val.into_bytes())));
        },

        Err(_) => {
            crate::vm::core::executor::Executor::raise_runtime_error_active(
                format!("HALT.ERROR: environment variable '{}' is not set", key_s),
            );
            unsafe { *out = Value::from_i64(0); }
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_env_args(out: *mut Value, vm_ptr: *const VM) {
    unsafe { *out = (*vm_ptr).arguments_value(); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_crypto_hash(out: *mut Value, bits1: u64, tag1: u64, bits2: u64, tag2: u64) {
    let data = Value { bits: bits1, tag: tag1 };
    let salt = Value { bits: bits2, tag: tag2 };
    let data_bytes = if data.is_string() {
        data.as_string().data.clone()
    } else {
        data.to_string().into_bytes()
    };
    let res = match crate::runtime::builtin::crypto::hash::hash_impl(data_bytes, salt.to_string()) {
        Ok(v) => v,
        Err(e) => {
            Executor::raise_runtime_error_active(format!("R412: crypto.hash: {}", e));
            Value::from_bool(false)
        }
    };
    unsafe { *out = res; }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_crypto_verify(bits1: u64, tag1: u64, bits2: u64, tag2: u64, bits3: u64, tag3: u64) -> i32 {
    let data = Value { bits: bits1, tag: tag1 };
    let salt = Value { bits: bits2, tag: tag2 };
    let hash = Value { bits: bits3, tag: tag3 };
    if crate::runtime::builtin::crypto::hash::verify_impl(data.to_string(), salt.to_string(), hash.to_string()) { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_crypto_token(out: *mut Value, bits: u64, tag: u64) {
    let len = Value { bits, tag: tag }.as_i64() as usize;
    let res = crate::runtime::builtin::crypto::token::token_impl(len);
    unsafe { *out = res; }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_map_init(
    out: *mut Value,
    _exec: *mut Executor,
    elements_ptr: *const Value,
    count: u32, 
) {
    let mut elements = Vec::with_capacity(count as usize);
    if !elements_ptr.is_null() && count > 0 {
        let slice = unsafe { std::slice::from_raw_parts(elements_ptr, (count * 2) as usize) };
        for chunk in slice.chunks_exact(2) {
            let key = chunk[0];
            let val = chunk[1];
            unsafe { key.inc_ref(); val.inc_ref(); }
            elements.push((key, val));
        }
    }
    unsafe { *out = Value::from_map(std::sync::Arc::new(parking_lot::RwLock::new(crate::vm::object::MapObj::new(elements)))); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_table_init(
    out: *mut Value,
    skeleton_idx: u32,
    base: u32,
    row_count: u32,
    col_count: u32,
    locals_ptr: *const Value,
    constants_ptr: *const Value,
) {
    let skeleton_val = unsafe { *constants_ptr.add(skeleton_idx as usize) };
    let total_vals = (row_count as usize) * (col_count as usize);
    let values = unsafe { std::slice::from_raw_parts(locals_ptr.add(base as usize), total_vals) };
    match crate::vm::core::runtime_ops::RuntimeOps::table_init(skeleton_val, row_count, values) {
        Ok(res) => {
            unsafe { *out = res; }
        }
        Err(e) => {
            eprintln!("XCX JIT TableInit Error: {}", e);
            unsafe { *out = Value::from_bool(false); }
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_database_init(
    out: *mut Value,
    engine_bits: u64, engine_tag: u64,
    path_bits: u64, path_tag: u64,
    locals_ptr: *mut Value,
    options_base_reg: u32,
    table_count: u32,
    executor_ptr: *mut Executor,
) {
    let engine_val = Value { bits: engine_bits, tag: engine_tag };
    let path_val = Value { bits: path_bits, tag: path_tag };
    let exec = unsafe { &mut *executor_ptr };
    
    let options = unsafe { std::slice::from_raw_parts(locals_ptr.add(options_base_reg as usize), 2 + table_count as usize) };
    let value = exec.database_value(engine_val, path_val, options, 0)
        .unwrap_or_else(|_| Value::from_bool(false));
    unsafe { *out = value; }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_pow(out: *mut Value, a_bits: u64, a_tag: u64, b_bits: u64, b_tag: u64) {
    unsafe { *out = Value { bits: a_bits, tag: a_tag }.pow(Value { bits: b_bits, tag: b_tag }); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_store_list(out: *mut Value, bits: u64, tag: u64) {
    let path = Value { bits, tag: tag }.to_string();
    if !crate::runtime::builtin::store::fs_ops::validate_path_safety(&path, 0) {
        unsafe { *out = Value::from_bool(false); }
        return;
    }
    let mut files = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&path) {
        for entry in entries.flatten() {
            if let Ok(name) = entry.file_name().into_string() {
                files.push(Value::from_string(Arc::new(crate::vm::object::StringObj::new(name.into_bytes()))));
            }
        }
    }
    unsafe { *out = Value::from_array(Arc::new(parking_lot::RwLock::new(crate::vm::object::ArrayObj::new(files)))); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_store_is_dir(out: *mut Value, bits: u64, tag: u64) {
    let path = Value { bits, tag: tag }.to_string();
    if !crate::runtime::builtin::store::fs_ops::validate_path_safety(&path, 0) {
        unsafe { *out = Value::from_bool(false); }
        return;
    }
    let res = std::path::Path::new(&path).is_dir();
    unsafe { *out = Value::from_bool(res); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_store_size(out: *mut Value, bits: u64, tag: u64) {
    let path = Value { bits, tag: tag }.to_string();
    if !crate::runtime::builtin::store::fs_ops::validate_path_safety(&path, 0) {
        unsafe { *out = Value::from_bool(false); }
        return;
    }
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    unsafe { *out = Value::from_i64(size as i64); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_store_mkdir(out: *mut Value, bits: u64, tag: u64) {
    let path = Value { bits, tag: tag }.to_string();
    if !crate::runtime::builtin::store::fs_ops::validate_path_safety(&path, 0) {
        unsafe { *out = Value::from_bool(false); }
        return;
    }
    let ok = std::fs::create_dir_all(&path).is_ok();
    unsafe { *out = Value::from_bool(ok); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_store_glob(out: *mut Value, bits: u64, tag: u64) {
    let pattern = Value { bits, tag: tag }.to_string();
    if !crate::runtime::builtin::store::fs_ops::validate_path_safety(&pattern, 0) {
        unsafe { *out = Value::from_bool(false); }
        return;
    }
    let mut results = Vec::new();
    if let Ok(paths) = glob::glob(&pattern) {
        for entry in paths.flatten() {
            if let Some(s) = entry.to_str() {
                results.push(Value::from_string(Arc::new(crate::vm::object::StringObj::new(s.to_string().into_bytes()))));
            }
        }
    }
    unsafe { *out = Value::from_array(Arc::new(parking_lot::RwLock::new(crate::vm::object::ArrayObj::new(results)))); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_store_zip(out: *mut Value, src_bits: u64, src_tag: u64, dst_bits: u64, dst_tag: u64) {
    let source = Value { bits: src_bits, tag: src_tag }.to_string();
    let target = Value { bits: dst_bits, tag: dst_tag }.to_string();
    if !crate::runtime::builtin::store::fs_ops::validate_path_safety(&source, 0)
        || !crate::runtime::builtin::store::fs_ops::validate_path_safety(&target, 0)
    {
        unsafe { *out = Value::from_bool(false); }
        return;
    }
    let ok = crate::vm::utils::archive::zip_folder(&source, &target).is_ok();
    unsafe { *out = Value::from_bool(ok); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_store_zip_files(out: *mut Value, paths_bits: u64, paths_tag: u64, target_bits: u64, target_tag: u64) {
    let paths = Value { bits: paths_bits, tag: paths_tag };
    let target = Value { bits: target_bits, tag: target_tag };
    let written = crate::runtime::builtin::store::zip_files::zip_files_value(paths, target, 0);
    unsafe { *out = Value::from_bool(written.unwrap_or(false)); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_store_unzip(out: *mut Value, src_bits: u64, src_tag: u64, dst_bits: u64, dst_tag: u64) {
    let zip_file = Value { bits: src_bits, tag: src_tag }.to_string();
    let dest_dir = Value { bits: dst_bits, tag: dst_tag }.to_string();
    if !crate::runtime::builtin::store::fs_ops::validate_path_safety(&zip_file, 0)
        || !crate::runtime::builtin::store::fs_ops::validate_path_safety(&dest_dir, 0)
    {
        unsafe { *out = Value::from_bool(false); }
        return;
    }
    let ok = crate::vm::utils::archive::unzip_archive(&zip_file, &dest_dir).is_ok();
    unsafe { *out = Value::from_bool(ok); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_input(out: *mut Value, ty: u8, executor_ptr: *mut Executor) {
    let exec = unsafe { &mut *executor_ptr };
    let ty_tag = match ty {
        0 => crate::vm::opcode::TypeTag::Int,
        1 => crate::vm::opcode::TypeTag::Float,
        2 => crate::vm::opcode::TypeTag::String,
        3 => crate::vm::opcode::TypeTag::Bool,
        _ => crate::vm::opcode::TypeTag::Unknown,
    };
    let mut scratch = [Value { bits: 0, tag: crate::vm::value::TAG_INT }];
    let _ = crate::runtime::builtin::io::input(0, ty_tag, &mut scratch, exec);
    unsafe { *out = scratch[0]; }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_input_key(out: *mut Value, executor_ptr: *mut Executor) {
    let exec = unsafe { &*executor_ptr };
    let mut scratch = [Value { bits: 0, tag: crate::vm::value::TAG_INT }];
    let _ = crate::runtime::builtin::io::input::read_key(0, &mut scratch, exec);
    unsafe { *out = scratch[0]; }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_input_wait_key(out: *mut Value, executor_ptr: *mut Executor) {
    let exec = unsafe { &*executor_ptr };
    let mut scratch = [Value { bits: 0, tag: crate::vm::value::TAG_INT }];
    let _ = crate::runtime::builtin::io::input::wait_key(0, &mut scratch, exec);
    unsafe { *out = scratch[0]; }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_input_ready(out: *mut Value) {
    let mut scratch = [Value { bits: 0, tag: crate::vm::value::TAG_INT }];
    let _ = crate::runtime::builtin::io::input::is_ready(0, &mut scratch);
    unsafe { *out = scratch[0]; }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_json_inject(
    executor_ptr: *mut Executor,
    globals_ptr: *const Value,
    table_idx: u32,
    json_bits: u64, json_tag: u64,
    mapping_bits: u64, mapping_tag: u64,
) {
    let exec = unsafe { &mut *executor_ptr };
    let table = if table_idx < 65536 {
        unsafe { *globals_ptr.add(table_idx as usize) }
    } else {
        Value::from_bool(false)
    };
    let json_val = Value { bits: json_bits, tag: json_tag };
    let mapping_val = Value { bits: mapping_bits, tag: mapping_tag };
    unsafe { table.inc_ref(); json_val.inc_ref(); mapping_val.inc_ref(); }
    let _ = crate::runtime::builtin::json::inject::json_inject_table_impl(exec, table, json_val, mapping_val);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_json_inject_local(
    executor_ptr: *mut Executor,
    table_bits: u64, table_tag: u64,
    json_bits: u64, json_tag: u64,
    mapping_bits: u64, mapping_tag: u64,
) {
    let exec = unsafe { &mut *executor_ptr };
    let table = Value { bits: table_bits, tag: table_tag };
    let json_val = Value { bits: json_bits, tag: json_tag };
    let mapping_val = Value { bits: mapping_bits, tag: mapping_tag };
    unsafe { table.inc_ref(); json_val.inc_ref(); mapping_val.inc_ref(); }
    let _ = crate::runtime::builtin::json::inject::json_inject_table_impl(exec, table, json_val, mapping_val);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_table_begin(out: *mut Value, constants_ptr: *const Value, skeleton_idx: u32) {
    let skeleton = unsafe { *constants_ptr.add(skeleton_idx as usize) };
    let mut scratch = [Value { bits: 0, tag: crate::vm::value::TAG_INT }];
    let _ = crate::vm::core::step::collection::table_begin(0, skeleton, &mut scratch);
    unsafe { *out = scratch[0]; }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_table_init_row(locals_ptr: *mut Value, tbl_dst: u8, base: u8) {
    let locals = unsafe { std::slice::from_raw_parts_mut(locals_ptr, 256) };
    let _ = crate::vm::core::step::collection::table_init_row(tbl_dst, base, locals);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_yield(
    exec_ptr: *mut Executor,
    val_bits: u64, val_tag: u64,
    next_ip: u64,
    out_ptr: *mut Value,
) -> u32 {
    let ex = unsafe { &mut *exec_ptr };
    if ex.in_fiber {
        let val = Value { bits: val_bits, tag: val_tag };
        unsafe { val.inc_ref(); }
        ex.fiber_next_ip = next_ip as usize;
        ex.fiber_yielded = true;
        unsafe { *out_ptr = val; }
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_http_serve(
    func_idx: u32,
    port_bits: u64, port_tag: u64,
    host_bits: u64, host_tag: u64,
    workers_bits: u64, workers_tag: u64,
    max_body_bits: u64, max_body_tag: u64,
    routes_bits: u64, routes_tag: u64,
    hooks_bits: u64, hooks_tag: u64,
    exec_ptr: *mut Executor,
) -> u32 {
    let exec = unsafe { &mut *exec_ptr };
    let port = Value { bits: port_bits, tag: port_tag }.as_i64() as u16;
    let host = Value { bits: host_bits, tag: host_tag }.to_string();
    let workers = match crate::runtime::builtin::net::server::resolve_workers(&Value { bits: workers_bits, tag: workers_tag }) {
        Ok(w) => w,
        Err(()) => {
            exec.raise_runtime_fatal("'workers' must be an integer in range 1..=256".to_string(), 0);
            return 1;
        }
    };
    let max_body = match crate::runtime::builtin::net::server::resolve_max_body(&Value { bits: max_body_bits, tag: max_body_tag }) {
        Ok(m) => m,
        Err(()) => {
            exec.raise_runtime_fatal("'max_body' must be a positive integer byte count".to_string(), 0);
            return 1;
        }
    };
    let routes = Value { bits: routes_bits, tag: routes_tag };
    let hooks = Value { bits: hooks_bits, tag: hooks_tag };
    let vm_arc = exec.vm.clone();

    match crate::runtime::builtin::net::server::serve_impl(func_idx, port, host, max_body, workers, routes, hooks, &exec.ctx, &vm_arc) {
        OpResult::Halt => 1,
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn xcx_jit_http_respond(
    out: *mut Value,
    status_bits: u64, status_tag: u64,
    body_bits: u64, body_tag: u64,
    headers_bits: u64, headers_tag: u64,
    exec_ptr: *mut Executor,
) -> u32 {
    let exec = unsafe { &mut *exec_ptr };
    let status = Value { bits: status_bits, tag: status_tag }.as_i64() as u32;
    let body = Value { bits: body_bits, tag: body_tag };
    let headers = Value { bits: headers_bits, tag: headers_tag };
    
    match crate::runtime::builtin::net::respond::respond_impl(status, body, headers, exec.ctx.http_req.clone()) {
        OpResult::Halt => {
            unsafe { *out = Value::from_bool(false); }
            1
        }
        _ => {
            unsafe { *out = Value::from_bool(true); }
            0
        }
    }
}

